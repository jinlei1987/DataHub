package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.sql.*;
import java.util.*;

final class TableEdit {
    static final ObjectMapper JSON = new ObjectMapper();

    // 只在客户端使用行摘要做乐观并发检查，写入时仍以锁定的数据库原行作准。
    static String version(List<?> row) {
        try {
            return HexFormat.of()
                    .formatHex(
                            MessageDigest.getInstance("SHA-256")
                                    .digest(JSON.writeValueAsBytes(row)));
        } catch (Exception ex) {
            throw new IllegalStateException("无法核对原行");
        }
    }

    static Map<String, Object> execute(Connection db, Target target, JsonNode req)
            throws SQLException {
        Table tab = Table.parse(target, req.path("table").asText());
        boolean preview = req.path("action").asText().equals("edit_preview");
        boolean restore = req.path("action").asText().equals("edit_restore");
        boolean batch = req.path("kind").asText().equals("batch");
        boolean removal = req.path("kind").asText().equals("deleteRows");
        boolean records = removal || req.path("kind").asText().equals("insert");
        boolean cell = records || batch || req.path("kind").asText().equals("cell");
        // MySQL DDL 隐式提交，只允许单条白名单 DDL。行编辑在事务内锁定再比对。
        boolean transactional = !preview && (cell || !tab.mysql());
        if (transactional) db.setAutoCommit(false);
        try {
            if (req.path("kind").asText().equals("design")) {
                if (restore) throw new IllegalArgumentException("不自动删除新增对象");
                var result = DesignEdit.execute(db, target, tab, req, preview);
                if (transactional) db.commit();
                return result;
            }
            if (transactional) {
                try (var s = db.createStatement()) {
                    s.setQueryTimeout(5);
                    if (!cell)
                        s.execute("LOCK TABLE " + tab.sqlName() + " IN ACCESS EXCLUSIVE MODE");
                    else
                        try (var ignored =
                                s.executeQuery("SELECT 1 FROM " + tab.sqlName() + " WHERE 1=0")) {
                            /* 固定表定义 */
                        }
                }
            }
            boolean schema = req.path("kind").asText().equals("schema");
            if (schema && tab.mysql()) SchemaEdit.prepareMysql(db, tab, !preview);
            tab.verify(db, true);
            var fields = ColumnInfo.describe(db, tab);
            if (fields.isEmpty() || fields.size() > 128)
                throw new IllegalArgumentException("无法获取完整表定义");
            if (schema) {
                var change = SchemaEdit.execute(db, tab, fields, req, preview, restore);
                if (transactional) db.commit();
                return change;
            }
            if (!preview) checkDefinition(fields, req, restore && !records);
            if (records) {
                if (restore && !removal) throw new IllegalArgumentException("新增记录不能自动删除");
                var editor = new RecordEdit(db, tab, fields, preview);
                var result = removal ? editor.remove(req, restore) : editor.insert(req);
                if (transactional) db.commit();
                return result;
            }
            var result =
                    batch
                            ? RowEdit.batch(db, tab, fields, req, preview, restore)
                            : cell
                                    ? RowEdit.execute(db, tab, fields, req, preview, restore)
                                    : structure(db, tab, fields, req, preview, restore);
            if (transactional) db.commit();
            return result;
        } catch (Exception ex) {
            if (transactional) {
                try {
                    db.rollback();
                } catch (SQLException failed) {
                    throw new SQLException("unknown", "08007", failed);
                }
            }
            if (ex instanceof SQLException sql) throw sql;
            if (ex instanceof IllegalArgumentException arg
                    && !(arg instanceof NumberFormatException)) throw arg;
            throw new IllegalArgumentException("字段值格式不符合数据库类型");
        }
    }

    private static void checkDefinition(List<ColumnInfo> fields, JsonNode req, boolean restore) {
        var current = JSON.valueToTree(fields);
        var expected = req.path("definition").deepCopy();
        if (restore
                && !req.path("kind").asText().equals("cell")
                && !req.path("kind").asText().equals("batch")) {
            for (var f : expected) {
                if (f.path("name").equals(req.path("column"))) {
                    if (req.path("kind").asText().equals("rename")) {
                        ((ObjectNode) f).set("name", req.path("value"));
                        // 改名后可编辑性可能因名称脱敏而改变。
                        ((ObjectNode) f)
                                .put(
                                        "editable",
                                        fields.stream()
                                                .filter(
                                                        v ->
                                                                v.name()
                                                                        .equals(
                                                                                req.path("value")
                                                                                        .asText()))
                                                .anyMatch(ColumnInfo::editable));
                    } else ((ObjectNode) f).set("comment", req.path("value"));
                }
            }
        }
        if (!current.equals(expected)) throw new IllegalArgumentException("字段定义已变化，请刷新后重试");
    }

    static ColumnInfo find(List<ColumnInfo> fields, String column) {
        return fields.stream()
                .filter(f -> f.name().equals(column))
                .findFirst()
                .orElseThrow(() -> new IllegalArgumentException("字段不存在或已被重命名"));
    }

    private static Map<String, Object> structure(
            Connection db,
            Table t,
            List<ColumnInfo> fields,
            JsonNode req,
            boolean preview,
            boolean restore)
            throws SQLException {
        String kind = req.path("kind").asText(), column = req.path("column").asText();
        String value = req.path("value").asText("");
        String base = "ALTER TABLE " + t.sqlName();
        String sql;
        switch (kind) {
            case "add" -> {
                if (restore
                        || !Set.of(
                                        "VARCHAR(255)",
                                        "TEXT",
                                        "INTEGER",
                                        "BIGINT",
                                        "DECIMAL(18,2)",
                                        "DATE")
                                .contains(value))
                    throw new IllegalArgumentException("不允许自动删列或使用自定义类型");
                checkName(fields, column);
                sql = base + " ADD COLUMN " + t.quote(column) + " " + value + " NULL";
            }
            case "rename" -> {
                String from = restore ? value : column, to = restore ? column : value;
                find(fields, from);
                checkName(fields, to);
                sql = base + " RENAME COLUMN " + t.quote(from) + " TO " + t.quote(to);
            }
            case "comment" -> {
                if (t.mysql()) throw new IllegalArgumentException("MySQL 暂不支持无损修改字段注释");
                var old = find(fields, column);
                String comment =
                        restore ? req.path("old").asText(null) : req.path("value").asText(null);
                if (ColumnInfo.masked(comment)
                        || ColumnInfo.masked(old.comment())
                        || Objects.equals(old.comment(), comment)
                        || comment != null
                                && (comment.length() > 512
                                        || comment.indexOf(0) >= 0
                                        || comment.isEmpty()))
                    throw new IllegalArgumentException("注释未变化或超过 512 字，请重新输入");
                // 由服务器生成 PostgreSQL 字符串字面量，避免拼接未经处理的输入。
                String literal;
                try (var ps = db.prepareStatement("SELECT pg_catalog.quote_nullable(?::text)")) {
                    ps.setString(1, comment);
                    try (var rs = ps.executeQuery()) {
                        rs.next();
                        literal = rs.getString(1);
                    }
                }
                sql = "COMMENT ON COLUMN " + t.sqlName() + "." + t.quote(column) + " IS " + literal;
            }
            default -> throw new IllegalArgumentException("禁止此表结构操作");
        }
        if (preview) {
            Map<String, Object> plan = new HashMap<>();
            plan.put("sql", sql);
            plan.put("definition", fields);
            if (kind.equals("comment")) plan.put("old", find(fields, column).comment());
            return plan;
        }
        try (var s = db.createStatement()) {
            s.setQueryTimeout(12);
            s.executeUpdate(sql);
        }
        return Map.of("written", 1);
    }

    static void checkName(List<ColumnInfo> fields, String name) {
        if (!name.matches("[\\p{L}_][\\p{L}_0-9]{0,62}")
                || name.getBytes(StandardCharsets.UTF_8).length > 63
                || fields.stream().anyMatch(f -> f.name().equalsIgnoreCase(name)))
            throw new IllegalArgumentException("字段名重复或无效，允许字母、中文、下划线和非首位数字，最多 63 字节");
    }
}
