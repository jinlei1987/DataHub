package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnRules.*;

import com.fasterxml.jackson.databind.JsonNode;

import java.sql.*;
import java.util.*;
import java.util.stream.Collectors;

/** 只处理用户明确提交的单项新增，客户端没有传入 SQL 的通道。 */
final class DesignEdit {
    private final Table table;
    private final String operation, name;
    private final JsonNode spec;
    private final List<String> columns = new ArrayList<>(), targets = new ArrayList<>();
    private final Table parent;
    private final List<ColumnSpec> created = new ArrayList<>();
    private final List<String> statements = new ArrayList<>();

    private DesignEdit(Target target, Table table, JsonNode req) {
        this.table = table;
        spec = req.path("design");
        operation = spec.path("operation").asText();
        name = req.path("objectName").asText();
        parent =
                operation.equals("foreign")
                        ? Table.parse(target, spec.path("reference").asText())
                        : null;
        if (parent != null) require(!parent.equals(table), "自引用外键请单独核对 SQL");
    }

    static Map<String, Object> execute(
            Connection db, Target target, Table table, JsonNode req, boolean preview)
            throws SQLException {
        return new DesignEdit(target, table, req).run(db, req, preview);
    }

    private void prepare(Connection db, boolean preview) throws SQLException {
        if (table.mysql()) SchemaEdit.prepareMysql(db, table, false);
        try (var st = db.createStatement()) {
            st.setQueryTimeout(6);
            if (!table.mysql()) {
                st.execute("SET standard_conforming_strings=on");
                st.execute("SET lock_timeout='5s'");
            }
            if (preview || operation.equals("create")) return;
            if (table.mysql()) {
                st.execute(
                        "LOCK TABLES "
                                + table.sqlName()
                                + " WRITE"
                                + (parent == null ? "" : ", " + parent.sqlName() + " READ"));
            } else {
                st.execute("LOCK TABLE " + table.sqlName() + " IN ACCESS EXCLUSIVE MODE");
                if (parent != null)
                    st.execute("LOCK TABLE " + parent.sqlName() + " IN SHARE ROW EXCLUSIVE MODE");
            }
        }
    }

    private Map<String, Object> run(Connection db, JsonNode req, boolean preview)
            throws SQLException {
        prepare(db, preview);
        var before = new TreeMap<String, Object>();
        if (operation.equals("create")) {
            require(
                    !DesignCatalog.exists(db, table),
                    preview ? "同名表或对象已存在，未覆盖" : "字段定义已变化，存在同名表，未覆盖");
            before.put("absent", true);
            create();
        } else {
            var original = DesignCatalog.read(db, table);
            before.put("original", original);
            var referenced = parent == null ? null : DesignCatalog.read(db, parent);
            if (referenced != null) before.put("parent", referenced);
            if (!preview)
                require(
                        TableEdit.JSON.valueToTree(before).equals(req.path("definition")),
                        "字段定义已变化，请重新核对结构和 SQL");
            addition(original, referenced);
        }
        var sql = String.join(";\n", statements) + ";";
        var stamp = TableEdit.version(List.of(sql));
        if (preview) return Map.of("definition", before, "sql", sql, "after", stamp);
        require(
                TableEdit.JSON.valueToTree(before).equals(req.path("definition"))
                        && stamp.equals(req.path("after").asText()),
                "字段定义已变化，请重新核对结构和 SQL");
        require(!table.mysql() || statements.size() == 1, "MySQL 仅支持单条结构变更");
        try (var st = db.createStatement()) {
            st.setQueryTimeout(12);
            for (var statement : statements) st.executeUpdate(statement);
        }
        // MySQL DDL 隐式提交，回读异常要保留副本，不能提示已回滚。
        try {
            verify(DesignCatalog.read(db, table));
        } catch (IllegalArgumentException | SQLException ex) {
            if (table.mysql()) throw new IllegalArgumentException("数据库已执行，回读失败，请检查结构和副本，勿重复提交");
            throw new IllegalArgumentException("写后核对失败，已回滚");
        }
        return Map.of("written", 1);
    }

    private static String list(Table t, List<String> names) {
        return names.stream().map(t::quote).collect(Collectors.joining(", ", "(", ")"));
    }

    private static void identifier(String s) {
        require(
                s.matches("[\\p{L}_][\\p{L}0-9_]{0,62}")
                        && s.getBytes(java.nio.charset.StandardCharsets.UTF_8).length <= 63,
                "对象名称无效或过长");
    }

    private void create() {
        identifier(table.name());
        var fields = spec.path("fields");
        require(fields.isArray() && !fields.isEmpty() && fields.size() <= 128, "字段数应为 1 到 128");
        var used = new TreeSet<String>(String.CASE_INSENSITIVE_ORDER);
        var lines = new ArrayList<String>();
        var notes = new ArrayList<String>();
        boolean identity = false;
        for (var input : fields) {
            var f = ColumnRules.build(table, null, input, true);
            identifier(f.name());
            require(used.add(f.name()), "新表字段名称重复");
            boolean primary = input.path("primary").asBoolean();
            boolean generated = input.path("generated").asBoolean();
            if (primary) {
                require(!f.nullable(), "主键不可为空");
                columns.add(f.name());
            }
            String column = table.quote(f.name());
            String line = column + " " + f.sqlType();
            if (generated) {
                require(
                        !identity
                                && primary
                                && columns.size() == 1
                                && ColumnSpec.integer(f.type())
                                && f.defaultMode().equals("none"),
                        "自增只允许一个无默认值的整数主键首列");
                identity = true;
                line += table.mysql() ? " AUTO_INCREMENT" : " GENERATED BY DEFAULT AS IDENTITY";
            }
            line += (f.nullable() ? " NULL" : " NOT NULL") + SchemaEdit.defaultSql(f);
            if (!f.comment().isEmpty()) {
                if (table.mysql()) line += " COMMENT " + quote(f.comment());
                else
                    notes.add(
                            "COMMENT ON COLUMN "
                                    + table.sqlName()
                                    + "."
                                    + column
                                    + " IS "
                                    + quote(f.comment()));
            }
            created.add(f);
            lines.add(line);
        }
        require(!columns.isEmpty() && columns.size() <= 16, "新表需要 1 到 16 个主键字段");
        lines.add("PRIMARY KEY " + list(table, columns));
        statements.add(
                "CREATE TABLE "
                        + table.sqlName()
                        + " (\n  "
                        + String.join(",\n  ", lines)
                        + "\n)"
                        + (table.mysql() ? " ENGINE=InnoDB" : ""));
        statements.addAll(notes);
    }

    private void addition(DesignCatalog original, DesignCatalog referenced) {
        identifier(name);
        require(!original.named(name), "已存在同名索引或约束");
        spec.path("columns").forEach(v -> columns.add(v.asText()));
        require(
                !columns.isEmpty()
                        && columns.size() <= 16
                        && new HashSet<>(columns).size() == columns.size(),
                "请选择 1 至 16 个不同的字段");
        for (var col : columns) original.field(col);
        String cols = list(table, columns);
        String alter = "ALTER TABLE " + table.sqlName() + " ADD ";
        String constraint = alter + "CONSTRAINT " + table.quote(name) + " ";
        statements.add(
                switch (operation) {
                    case "index" ->
                            "CREATE INDEX "
                                    + table.quote(name)
                                    + " ON "
                                    + table.sqlName()
                                    + " "
                                    + cols;
                    case "unique" -> constraint + "UNIQUE " + cols;
                    case "primary" -> {
                        require(original.primary().isEmpty(), "已有主键");
                        require(
                                columns.stream().noneMatch(c -> original.field(c).nullable()),
                                "请先将主键字段改为非空");
                        yield (table.mysql() ? alter : constraint) + "PRIMARY KEY " + cols;
                    }
                    case "foreign" -> {
                        spec.path("targets").forEach(v -> targets.add(v.asText()));
                        require(
                                targets.size() == columns.size() && referenced.uniqueKey(targets),
                                "引用字段必须按顺序完整匹配主键或唯一约束");
                        for (int i = 0; i < columns.size(); i++) {
                            var a = original.field(columns.get(i));
                            var b = referenced.field(targets.get(i));
                            require(a.type().equals(b.type()), "外键与引用字段类型不一致");
                        }
                        yield constraint
                                + "FOREIGN KEY "
                                + cols
                                + " REFERENCES "
                                + parent.sqlName()
                                + " "
                                + list(parent, targets)
                                + " ON DELETE RESTRICT ON UPDATE RESTRICT";
                    }
                    case "check" -> {
                        String op = spec.path("comparison").asText(),
                                value = spec.path("bound").asText();
                        require(
                                columns.size() == 1
                                        && Set.of(">=", "<=", ">", "<", "=").contains(op)
                                        && value.matches("-?[0-9]{1,65}(?:[.][0-9]{1,30})?"),
                                "检查条件只接受单列、比较符和数值");
                        String type =
                                original.field(columns.get(0)).base().toUpperCase(Locale.ROOT);
                        require(
                                ColumnSpec.integer(type)
                                        || Set.of("DECIMAL", "NUMERIC").contains(type),
                                "检查约束仅支持数值列");
                        yield constraint
                                + "CHECK ("
                                + table.quote(columns.get(0))
                                + " "
                                + op
                                + " "
                                + value
                                + ")";
                    }
                    default -> throw new IllegalArgumentException("不支持的结构变更");
                });
    }

    private void verify(DesignCatalog actual) {
        String reason = "写后核对失败";
        if (operation.equals("create")) {
            require(
                    actual.primary().equals(columns) && actual.fields().size() == created.size(),
                    reason);
            for (int i = 0; i < created.size(); i++) {
                var f = created.get(i);
                var a = actual.definitions().get(i);
                require(
                        f.name().equals(a.name())
                                && f.sqlType().equals(a.sqlType())
                                && f.nullable() == a.nullable()
                                && f.comment().equals(a.comment())
                                && (!spec.path("fields").get(i).path("generated").asBoolean()
                                        || actual.fields().get(i).generated()),
                        reason);
                if (!f.defaultMode().equals("none")) {
                    require(f.defaultMode().equals(a.defaultMode()), reason);
                    if (f.defaultMode().equals("constant"))
                        require(f.defaultValue().equals(a.defaultValue()), reason);
                }
            }
            return;
        }
        if (operation.equals("index")) {
            var cols =
                    actual.indexes().stream()
                            .filter(r -> r.get(0).equals(name) && r.get(1).equals("1"))
                            .map(r -> r.get(3))
                            .toList();
            require(cols.equals(columns), reason);
            return;
        }
        if (operation.equals("primary")) {
            require(actual.primary().equals(columns), reason);
            return;
        }
        String kind =
                operation.equals("foreign")
                        ? "FOREIGN KEY"
                        : operation.equals("unique") ? "UNIQUE" : "CHECK";
        var rows =
                actual.constraints().stream()
                        .filter(r -> r.get(0).equals(name) && r.get(1).equals(kind))
                        .toList();
        require(
                !rows.isEmpty()
                        && rows.stream()
                                .allMatch(r -> Set.of("t", "YES", "true").contains(r.get(7))),
                reason);
        if (operation.equals("check")) require(!rows.get(0).get(6).isBlank(), reason);
        else require(rows.stream().map(r -> r.get(2)).toList().equals(columns), reason);
        if (parent != null)
            require(
                    rows.stream()
                                    .allMatch(
                                            r ->
                                                    parent.schema().equals(r.get(3))
                                                            && parent.name().equals(r.get(4)))
                            && rows.stream().map(r -> r.get(5)).toList().equals(targets),
                    reason);
    }
}
