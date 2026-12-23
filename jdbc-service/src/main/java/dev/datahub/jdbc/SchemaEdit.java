package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnRules.*;
import static dev.datahub.jdbc.ColumnSpec.*;

import com.fasterxml.jackson.databind.JsonNode;

import java.sql.*;
import java.util.*;

// 仅服务端按类型白名单生成 DDL。预览、提交、恢复都重新读取定义及校验现有数据。
final class SchemaEdit {
    static void prepareMysql(Connection db, Table tab, boolean writing) throws SQLException {
        try (var st = db.createStatement()) {
            st.setQueryTimeout(8);
            st.execute(
                    "SET SESSION sql_mode ="
                        + " CONCAT_WS(',',NULLIF(@@session.sql_mode,''),'STRICT_ALL_TABLES','NO_BACKSLASH_ESCAPES')");
            st.execute("SET SESSION lock_wait_timeout=5");
            // MySQL DDL 会隐式提交。使用同一短连接的表写锁覆盖检查到单条 ALTER，断开即释放。
            if (writing)
                try {
                    st.execute("LOCK TABLES " + tab.sqlName() + " WRITE");
                } catch (SQLException ex) {
                    if (ex.getErrorCode() == 1142 || ex.getErrorCode() == 1044)
                        throw new IllegalArgumentException(
                                "请确认 MySQL 账号拥有 LOCK TABLES 和 SELECT 权限");
                    throw ex;
                }
        }
    }

    static Map<String, Object> execute(
            Connection db,
            Table t,
            List<ColumnInfo> fields,
            JsonNode req,
            boolean preview,
            boolean restore)
            throws SQLException {
        if (!t.mysql())
            try (var st = db.createStatement()) {
                st.execute("SET standard_conforming_strings=on");
            }
        var before = ColumnSpec.read(db, t, fields);
        var after = new ArrayList<>(before);
        // 可空字段的 DEFAULT NULL 常被系统目录归一为空。SQL 保留用户的明确选择，恢复按实际语义比较。
        var explicitNull = new HashSet<String>();
        if (restore) {
            var expected =
                    Arrays.asList(
                            TableEdit.JSON.convertValue(req.path("after"), ColumnSpec[].class));
            require(matches(before, expected, req.path("definition").size()), "字段定义已变化，无法恢复");
            var previous = req.path("definition");
            require(previous.isArray() && previous.size() <= before.size(), "原定义不可用");
            for (int i = 0; i < previous.size(); i++)
                after.set(i, TableEdit.JSON.convertValue(previous.get(i), ColumnSpec.class));
        } else {
            require(
                    TableEdit.version(before).equals(req.path("version").asText()),
                    "字段定义已变化，请刷新后重试");
            var changes = req.path("edits");
            require(changes.isArray() && !changes.isEmpty() && changes.size() <= 128, "请选择要修改的字段");
            var names = new TreeSet<String>(String.CASE_INSENSITIVE_ORDER);
            var changed = new HashSet<Integer>();
            for (var e : changes) {
                String orig = e.path("original").asText("");
                String name = e.path("name").asText("");
                if (e.path("defaultMode").asText().equals("null")) explicitNull.add(name);
                require(names.add(name), "字段名重复");
                if (!orig.equals(name)) TableEdit.checkName(fields, name);
                if (orig.isEmpty()) {
                    require(after.size() < 128, "字段数超过上限");
                    after.add(build(t, null, e));
                } else {
                    int i = fields.indexOf(TableEdit.find(fields, orig));
                    require(changed.add(i), "同一字段不可重复提交");
                    after.set(i, build(t, before.get(i), e));
                }
            }
        }
        var sql = new ArrayList<String>();
        boolean modified = false;
        for (int i = 0; i < after.size(); i++) {
            var old = i < before.size() ? before.get(i) : null;
            var next = after.get(i);
            if (next.equals(old)) continue;
            require(next.locked().isEmpty() && (old == null || old.locked().isEmpty()), "特殊字段不可更改");
            modified |= old != null;
            preflight(db, t, old, next);
            String defaultClause =
                    explicitNull.contains(next.name()) ? " DEFAULT NULL" : defaultSql(next);
            if (t.mysql()) sql.add(mysql(t, old, next, defaultClause));
            else postgres(sql, t, old, next, defaultClause);
        }
        require(!sql.isEmpty(), explicitNull.isEmpty() ? "内容未变化" : "当前字段已隐式默认为 NULL，无需更改");
        if (t.mysql())
            sql =
                    new ArrayList<>(
                            List.of(
                                    "ALTER TABLE "
                                            + t.sqlName()
                                            + "\n  "
                                            + String.join(",\n  ", sql)));
        if (preview)
            return Map.of(
                    "sql",
                    String.join(";\n", sql) + ";",
                    "definition",
                    before,
                    "after",
                    after,
                    "modified",
                    modified);
        try (var st = db.createStatement()) {
            st.setQueryTimeout(12);
            for (String statement : sql) st.executeUpdate(statement);
        }
        List<ColumnSpec> actual;
        try {
            actual = ColumnSpec.read(db, t, ColumnInfo.describe(db, t));
        } catch (IllegalArgumentException ex) {
            // MySQL 已隐式提交，不能将回读失败误判为提交前的版本冲突并丢弃副本。
            if (t.mysql()) throw new IllegalArgumentException("数据库已执行，回读失败，请核对实际定义与回收副本");
            throw ex;
        }
        require(
                matches(actual, after, before.size()),
                t.mysql() ? "数据库已执行，请核对实际定义与回收副本" : "写入后定义不一致，已回滚");
        return Map.of("written", sql.size());
    }

    // 新增文本列的字符集来自表级默认值，不能提前推断。其他属性必须逐项匹配。
    static boolean matches(List<ColumnSpec> actual, List<ColumnSpec> expected, int existing) {
        if (actual.size() != expected.size()) return false;
        for (int i = 0; i < actual.size(); i++) {
            var a = actual.get(i);
            var b = expected.get(i);
            if (i >= existing && string(b.type()))
                b =
                        new ColumnSpec(
                                b.name(),
                                b.type(),
                                b.length(),
                                b.scale(),
                                b.nullable(),
                                b.defaultMode(),
                                b.defaultValue(),
                                b.comment(),
                                b.primary(),
                                b.suffix(),
                                a.charset(),
                                a.collation(),
                                b.locked());
            if (!a.equals(b)) return false;
        }
        return true;
    }

    private static String defaultSql(ColumnSpec f) {
        return switch (f.defaultMode()) {
            case "none" -> "";
            case "constant" -> " DEFAULT " + quote(f.defaultValue());
            case "now" -> {
                require(
                        f.defaultValue().matches("CURRENT_TIMESTAMP(?:[(][0-6][)])?|now[(][)]"),
                        "时间函数不支持");
                yield " DEFAULT " + f.defaultValue();
            }
            default -> throw new IllegalArgumentException("特殊默认值不能修改");
        };
    }

    private static String mysql(Table t, ColumnSpec old, ColumnSpec f, String defaultClause) {
        String column = t.quote(f.name());
        String action = old == null ? "ADD COLUMN " : "CHANGE COLUMN " + t.quote(old.name()) + " ";
        String charset = "";
        if (!f.charset().isEmpty()) {
            require(
                    f.charset().matches("[a-zA-Z0-9_]+") && f.collation().matches("[a-zA-Z0-9_]+"),
                    "字符集不可用");
            charset = " CHARACTER SET " + f.charset() + " COLLATE " + f.collation();
        }
        return action
                + column
                + " "
                + f.sqlType()
                + charset
                + (f.nullable() ? " NULL" : " NOT NULL")
                + defaultClause
                + " COMMENT "
                + quote(f.comment());
    }

    private static void postgres(
            List<String> sql, Table t, ColumnSpec old, ColumnSpec f, String defaultClause) {
        String base = "ALTER TABLE " + t.sqlName();
        String name = t.quote(f.name());
        if (old == null)
            sql.add(base + " ADD COLUMN " + name + " " + f.sqlType() + " NULL" + defaultClause);
        else {
            if (!old.name().equals(f.name()))
                sql.add(base + " RENAME COLUMN " + t.quote(old.name()) + " TO " + name);
            String alter = base + " ALTER COLUMN " + name;
            boolean type = !old.sqlType().equals(f.sqlType());
            boolean changed =
                    type
                            || !old.defaultMode().equals(f.defaultMode())
                            || !old.defaultValue().equals(f.defaultValue());
            if (changed && !old.defaultMode().equals("none")) sql.add(alter + " DROP DEFAULT");
            if (type) sql.add(alter + " TYPE " + f.sqlType());
            if ((changed || defaultClause.equals(" DEFAULT NULL")) && !defaultClause.isEmpty())
                sql.add(alter + " SET" + defaultClause);
            if (old.nullable() != f.nullable())
                sql.add(alter + (f.nullable() ? " DROP" : " SET") + " NOT NULL");
        }
        if (!Objects.equals(old == null ? "" : old.comment(), f.comment()))
            sql.add(
                    "COMMENT ON COLUMN "
                            + t.sqlName()
                            + "."
                            + name
                            + " IS "
                            + (f.comment().isEmpty() ? "NULL" : quote(f.comment())));
    }
}
