package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.JsonNode;

import java.math.BigDecimal;
import java.sql.*;
import java.time.LocalDate;
import java.util.*;
import java.util.stream.Collectors;

final class RowEdit {
    private static final String CONFLICT = "原行已变化或不存在，未覆盖当前数据，请刷新后重试";

    static Map<String, Object> execute(
            Connection db,
            Table tab,
            List<ColumnInfo> fields,
            JsonNode req,
            boolean preview,
            boolean restore)
            throws SQLException {
        var col = TableEdit.find(fields, req.path("column").asText());
        var keys = fields.stream().filter(ColumnInfo::primary).toList();
        if (!col.editable()
                || keys.isEmpty()
                || !req.path("keys").isObject()
                || req.path("keys").size() != keys.size())
            throw new IllegalArgumentException("无主键、主键列、自动生成或敏感字段不可编辑");
        var values = new ArrayList<String>();
        for (var key : keys) {
            String value = req.path("keys").path(key.name()).asText(null);
            if (value == null || ColumnInfo.masked(value))
                throw new IllegalArgumentException("无法定位原始主键");
            values.add(value);
        }
        int pos = fields.indexOf(col);
        String where =
                keys.stream()
                        .map(k -> tab.quote(k.name()) + " = ?")
                        .collect(Collectors.joining(" AND "));
        String select =
                "SELECT * FROM "
                        + tab.sqlName()
                        + " WHERE "
                        + where
                        + (preview ? "" : " FOR UPDATE");
        String sql =
                "UPDATE " + tab.sqlName() + " SET " + tab.quote(col.name()) + " = ? WHERE " + where;
        var row = read(db, select, keys, values, tab.mysql(), fields.size());
        var old = row.get(pos);
        var change = req.path(restore ? "old" : "value");
        String value = change.isNull() ? null : change.asText();
        if (!change.isTextual() && !change.isNull()
                || value == null && !col.nullable()
                || value != null && (value.length() > 65536 || value.indexOf(0) >= 0)
                || Objects.equals(value, old)
                || ColumnInfo.masked(old)
                || ColumnInfo.masked(value))
            throw new IllegalArgumentException("内容未变化、已脱敏或不符合字段限制");
        if (!TableEdit.version(row).equals(req.path(restore ? "after" : "version").asText()))
            throw new IllegalArgumentException(CONFLICT);
        if (preview) {
            var plan = new HashMap<String, Object>();
            plan.put("old", old);
            plan.put("sql", sql);
            plan.put("definition", fields);
            row.set(pos, value);
            plan.put("after", TableEdit.version(row));
            return plan;
        }
        try (var ps = db.prepareStatement(sql)) {
            ps.setQueryTimeout(10);
            bind(ps, 1, col, value, tab.mysql());
            for (int i = 0; i < keys.size(); i++)
                bind(ps, i + 2, keys.get(i), values.get(i), tab.mysql());
            if (ps.executeUpdate() != 1 || ps.getWarnings() != null)
                throw new IllegalArgumentException(CONFLICT);
        }
        // 主动核对写后值，防止截断、隐式舍入或自动更新其他列，失败时交由上层回滚。
        row.set(pos, value);
        if (!row.equals(read(db, select, keys, values, tab.mysql(), fields.size())))
            throw new IllegalArgumentException("写后结果与预览不同，已回滚，请使用字段原始格式");
        return Map.of("written", 1);
    }

    private static List<String> read(
            Connection db,
            String sql,
            List<ColumnInfo> keys,
            List<String> values,
            boolean mysql,
            int count)
            throws SQLException {
        try (var ps = db.prepareStatement(sql)) {
            ps.setQueryTimeout(8);
            for (int i = 0; i < keys.size(); i++)
                bind(ps, i + 1, keys.get(i), values.get(i), mysql);
            try (var rs = ps.executeQuery()) {
                if (!rs.next() || rs.getMetaData().getColumnCount() != count)
                    throw new IllegalArgumentException(CONFLICT);
                var row = new ArrayList<String>();
                for (int i = 1; i <= count; i++) row.add(rs.getString(i));
                if (rs.next()) throw new IllegalArgumentException(CONFLICT);
                return row;
            }
        }
    }

    private static void bind(
            PreparedStatement ps, int pos, ColumnInfo f, String value, boolean mysql)
            throws SQLException {
        if (value == null) {
            ps.setObject(pos, null);
            return;
        }
        switch (f.base()) {
            case "smallint",
                    "integer",
                    "int",
                    "bigint",
                    "mediumint",
                    "tinyint",
                    "numeric",
                    "decimal" -> {
                if (!value.matches("-?[0-9]{1,65}(\\.[0-9]{1,30})?"))
                    throw new IllegalArgumentException("请输入有效数字");
                ps.setBigDecimal(pos, new BigDecimal(value));
            }
            case "date" -> ps.setObject(pos, LocalDate.parse(value));
            case "boolean" -> {
                if (!Set.of("t", "f", "true", "false").contains(value))
                    throw new IllegalArgumentException("布尔值格式无效");
                ps.setBoolean(pos, value.startsWith("t"));
            }
            default -> {
                if (mysql) ps.setString(pos, value);
                else ps.setObject(pos, value, Types.OTHER);
            }
        }
    }
}
