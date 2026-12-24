package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.JsonNode;

import java.math.BigDecimal;
import java.sql.*;
import java.util.*;
import java.util.stream.Collectors;

/** 只接受由当前表元数据解析的列，值一律通过占位符绑定。 */
final class RecordEdit {
    private final Connection db;
    private final Table table;
    private final List<ColumnInfo> fields;
    private final List<ColumnInfo> keys;
    private final String predicate;
    private final boolean preview;
    private final Set<List<String>> seen = new HashSet<>();

    RecordEdit(Connection db, Table table, List<ColumnInfo> fields, boolean preview) {
        this.db = db;
        this.table = table;
        this.fields = fields;
        this.preview = preview;
        keys = fields.stream().filter(ColumnInfo::primary).toList();
        if (keys.isEmpty()
                || keys.stream().anyMatch(k -> !k.supported() || ColumnInfo.sensitive(k.name())))
            throw new IllegalArgumentException("仅支持有完整、可核对主键的普通表");
        predicate =
                keys.stream()
                        .map(k -> table.quote(k.name()) + " = ?")
                        .collect(Collectors.joining(" AND "));
    }

    private void bindKeys(PreparedStatement ps, List<String> values) throws SQLException {
        ps.setQueryTimeout(8);
        for (int i = 0; i < keys.size(); i++)
            RowEdit.bind(ps, i + 1, keys.get(i), values.get(i), table.mysql());
    }

    private List<String> read(List<String> values) throws SQLException {
        String sql =
                "SELECT * FROM "
                        + table.sqlName()
                        + " WHERE "
                        + predicate
                        + (preview ? "" : " FOR UPDATE");
        try (var ps = db.prepareStatement(sql)) {
            bindKeys(ps, values);
            try (var rs = ps.executeQuery()) {
                if (!rs.next()) return null;
                var meta = rs.getMetaData();
                if (meta.getColumnCount() != fields.size())
                    throw new IllegalArgumentException("无法核对完整行，请刷新表结构");
                var row = new ArrayList<String>();
                for (int i = 0; i < fields.size(); i++) {
                    if (!fields.get(i).name().equals(meta.getColumnName(i + 1)))
                        throw new IllegalArgumentException("字段定义已变化，请刷新表结构");
                    row.add(rs.getString(i + 1));
                }
                if (rs.next()) throw new IllegalArgumentException("主键无法唯一定位");
                return row;
            }
        }
    }

    // 记录默认值与自增属性的摘要，防止预览后默认表达式变化。
    private String defaults(Set<String> optional, Set<String> auto) throws SQLException {
        String sql =
                table.mysql()
                        ? "SELECT column_name,column_default,extra,extra LIKE '%auto_increment%'"
                              + " FROM information_schema.columns WHERE table_schema=? AND"
                              + " table_name=? ORDER BY ordinal_position"
                        : "SELECT column_name,column_default,is_identity,is_identity='YES' OR"
                              + " coalesce(column_default LIKE 'nextval(%',false) FROM"
                              + " information_schema.columns WHERE table_schema=? AND table_name=?"
                              + " ORDER BY ordinal_position";
        var defs = new ArrayList<List<String>>();
        try (var ps = db.prepareStatement(sql)) {
            ps.setQueryTimeout(5);
            ps.setString(1, table.schema());
            ps.setString(2, table.name());
            try (var rs = ps.executeQuery()) {
                while (rs.next()) {
                    var name = rs.getString(1);
                    if (table.mysql()
                            && rs.getString(3)
                                    .toUpperCase(Locale.ROOT)
                                    .matches(".*(VIRTUAL|STORED) GENERATED.*"))
                        throw new IllegalArgumentException("包含计算列，无法核对整行");
                    if (rs.getBoolean(4)) auto.add(name);
                    if (rs.getString(2) != null) optional.add(name);
                    defs.add(Arrays.asList(name, rs.getString(2), rs.getString(3)));
                }
            }
        }
        if (!defs.stream()
                .map(d -> d.get(0))
                .toList()
                .equals(fields.stream().map(ColumnInfo::name).toList()))
            throw new IllegalArgumentException("无法核对默认值或完整表结构");
        return TableEdit.version(defs);
    }

    Map<String, Object> insert(JsonNode req) throws SQLException {
        var records = req.path("records");
        if (!records.isArray() || records.isEmpty() || records.size() > 100)
            throw new IllegalArgumentException("每批新增 1 到 100 行");
        var optional = new HashSet<String>();
        var auto = new HashSet<String>();
        String stamp = defaults(optional, auto);
        if (!preview && !stamp.equals(req.path("after").asText()))
            throw new IllegalArgumentException("字段定义已变化，默认值需重新核对");
        var sql = new LinkedHashSet<String>();
        for (var item : records) sql.add(insertRow(item.path("values"), optional, auto));
        return Map.of(
                "sql",
                String.join(";\n", sql),
                "definition",
                fields,
                "after",
                stamp,
                "written",
                preview ? 0 : records.size());
    }

    private String insertRow(JsonNode row, Set<String> optional, Set<String> auto)
            throws SQLException {
        if (!row.isObject() || row.isEmpty()) throw new IllegalArgumentException("每一行至少填写一个字段");
        var cols = new ArrayList<ColumnInfo>();
        for (var f : fields) {
            var name = f.name();
            if (!row.has(name)) {
                if (!f.nullable()
                        && !f.generated()
                        && !auto.contains(name)
                        && !optional.contains(name))
                    throw new IllegalArgumentException("请填写必填字段 " + name);
                continue;
            }
            if (!f.insertable() || auto.contains(name))
                throw new IllegalArgumentException("自增、生成、敏感或不支持的字段不能直接新增");
            var value = row.get(name);
            if (value.isNull()
                    ? !f.nullable()
                    : !value.isTextual()
                            || ColumnInfo.masked(value.asText())
                            || value.asText().length() > 65536
                            || value.asText().indexOf(0) >= 0)
                throw new IllegalArgumentException("新增字段值不合法或已脱敏");
            if (!value.isNull()
                    && ColumnSpec.integer(f.base().toUpperCase(Locale.ROOT))
                    && !value.asText().matches("-?[0-9]{1,65}"))
                throw new IllegalArgumentException("请填写整数");
            cols.add(f);
        }
        if (cols.size() != row.size()) throw new IllegalArgumentException("新增字段与原表不匹配");
        boolean generated = keys.size() == 1 && auto.contains(keys.get(0).name());
        List<String> identity = keys.stream().map(k -> row.path(k.name()).asText(null)).toList();
        if (!generated
                && (identity.contains(null) || !seen.add(identity) || read(identity) != null))
            throw new IllegalArgumentException("请填写完整主键，主键不能重复或已存在");
        String sql =
                "INSERT INTO "
                        + table.sqlName()
                        + " ("
                        + cols.stream()
                                .map(c -> table.quote(c.name()))
                                .collect(Collectors.joining(", "))
                        + ") VALUES ("
                        + String.join(", ", Collections.nCopies(cols.size(), "?"))
                        + ")";
        try (var ps =
                generated
                        ? db.prepareStatement(sql, new String[] {keys.get(0).name()})
                        : db.prepareStatement(sql)) {
            ps.setQueryTimeout(10);
            int pos = 1;
            for (var f : cols)
                RowEdit.bind(ps, pos++, f, row.get(f.name()).asText(null), table.mysql());
            if (preview) return sql;
            if (ps.executeUpdate() != 1 || ps.getWarnings() != null)
                throw new IllegalArgumentException("新增受影响行数或字段转换异常，整批已回滚");
            if (generated) {
                try (var rs = ps.getGeneratedKeys()) {
                    if (!rs.next() || rs.getString(1) == null)
                        throw new IllegalArgumentException("未取得新主键，整批已回滚");
                    identity = List.of(rs.getString(1));
                }
            }
        }
        var actual = read(identity);
        if (actual == null) throw new IllegalArgumentException("无法核对新增行，整批已回滚");
        for (var f : cols) {
            var value = row.get(f.name()).asText(null);
            if (!equalValue(f, value, actual.get(fields.indexOf(f))))
                throw new IllegalArgumentException("写后值与预览不符，整批已回滚");
        }
        return sql;
    }

    private static boolean equalValue(ColumnInfo f, String expected, String actual) {
        if (Objects.equals(expected, actual)) return true;
        if (expected == null || actual == null) return false;
        return switch (f.base()) {
            case "smallint",
                            "integer",
                            "bigint",
                            "tinyint",
                            "int",
                            "mediumint",
                            "numeric",
                            "decimal" ->
                    new BigDecimal(expected).compareTo(new BigDecimal(actual)) == 0;
            case "boolean" ->
                    (expected.equals("true") && actual.equals("t"))
                            || (expected.equals("false") && actual.equals("f"));
            default -> false;
        };
    }

    // 任何可能联动其他行的删除均不进入执行阶段。恢复只做 INSERT，禁止覆盖同名主键。
    private String deletionGuard() throws SQLException {
        String sql =
                table.mysql()
                        ? """
SELECT t.create_time, EXISTS(
  SELECT 1 FROM information_schema.referential_constraints fk
  WHERE fk.unique_constraint_schema=t.table_schema
    AND fk.referenced_table_name=t.table_name
    AND fk.delete_rule NOT IN ('RESTRICT','NO ACTION'))
FROM information_schema.tables t WHERE t.table_schema=? AND t.table_name=?
"""
                        : """
SELECT t.oid, EXISTS(
  SELECT 1 FROM pg_catalog.pg_constraint fk
  WHERE fk.contype='f' AND fk.confrelid=t.oid AND fk.confdeltype NOT IN ('a','r'))
FROM pg_catalog.pg_class t JOIN pg_catalog.pg_namespace n ON n.oid=t.relnamespace
WHERE n.nspname=? AND t.relname=? AND pg_catalog.has_table_privilege(t.oid,'INSERT')
""";
        try (var ps = db.prepareStatement(sql)) {
            ps.setQueryTimeout(5);
            ps.setString(1, table.schema());
            ps.setString(2, table.name());
            try (var rs = ps.executeQuery()) {
                if (!rs.next() || rs.getString(1) == null)
                    throw new IllegalArgumentException("无法核对原表或缺少恢复所需的新增权限");
                if (rs.getBoolean(2)) throw new IllegalArgumentException("删除可能级联修改其他表，无法完整备份，已阻止");
                return rs.getString(1);
            }
        }
    }

    private boolean restorable(ColumnInfo field, Set<String> auto) {
        if (field.base().equals("timestamp without time zone")) return !field.generated();
        if (field.base().equals("datetime") && table.mysql()) return true;
        return field.supported() && (!field.generated() || auto.contains(field.name()));
    }

    Map<String, Object> remove(JsonNode req, boolean restore) throws SQLException {
        var records = req.path("records");
        if (!records.isArray() || records.isEmpty() || records.size() > 100)
            throw new IllegalArgumentException("请选中 1 到 100 行");
        var auto = new HashSet<String>();
        String stamp = TableEdit.version(List.of(deletionGuard(), defaults(new HashSet<>(), auto)));
        if (!preview && !stamp.equals(req.path("after").asText()))
            throw new IllegalArgumentException("字段定义已变化，无法核对原表");
        // 仅允许直接按原始文本回写的普通时间列，排除表达式生成列。
        if (fields.stream().anyMatch(f -> !restorable(f, auto)))
            throw new IllegalArgumentException("存在无法无损还原的字段，未执行删除");
        String delete = "DELETE FROM " + table.sqlName() + " WHERE " + predicate;
        String insert =
                "INSERT INTO "
                        + table.sqlName()
                        + " ("
                        + fields.stream()
                                .map(f -> table.quote(f.name()))
                                .collect(Collectors.joining(", "))
                        + ") "
                        + (!table.mysql() && !auto.isEmpty() ? "OVERRIDING SYSTEM VALUE " : "")
                        + "VALUES ("
                        + String.join(", ", Collections.nCopies(fields.size(), "?"))
                        + ")";
        var old = new ArrayList<List<String>>();
        long bytes = 0;
        for (int i = 0; i < records.size(); i++) {
            var item = records.get(i);
            var values = item.path("values");
            var identity = keys.stream().map(k -> values.path(k.name()).asText(null)).toList();
            if (values.size() != keys.size()
                    || identity.contains(null)
                    || identity.stream().anyMatch(ColumnInfo::masked)
                    || !seen.add(identity)) throw new IllegalArgumentException("缺少原始主键或选择了重复的行");
            var row = read(identity);
            if (restore) {
                if (row != null) throw new IllegalArgumentException("主键已存在，未覆盖当前数据，整批恢复已取消");
                var saved = req.path("old").path(i);
                if (!saved.isArray()
                        || saved.size() != fields.size()
                        || !TableEdit.version(savedToRow(saved))
                                .equals(item.path("version").asText()))
                    throw new IllegalArgumentException("无法核对整行副本");
                restoreRow(insert, identity, savedToRow(saved));
                continue;
            }
            if (row == null || !TableEdit.version(row).equals(item.path("version").asText()))
                throw new IllegalArgumentException("原行已变化，未删除任何记录");
            if (preview) {
                for (var v : row)
                    if (v != null)
                        bytes += v.getBytes(java.nio.charset.StandardCharsets.UTF_8).length;
                if (bytes > 1024 * 1024) throw new IllegalArgumentException("回收副本超过 1 MiB，请减少行数");
                verifyInsert(insert, row, i == 0);
                old.add(row);
            } else {
                if (!TableEdit.JSON.valueToTree(row).equals(req.path("old").path(i)))
                    throw new IllegalArgumentException("原行已变化，整批已回滚");
                try (var ps = db.prepareStatement(delete)) {
                    bindKeys(ps, identity);
                    if (ps.executeUpdate() != 1 || ps.getWarnings() != null)
                        throw new IllegalArgumentException("删除结果不一致，整批已回滚");
                }
            }
        }
        return Map.of(
                "sql",
                delete,
                "definition",
                fields,
                "old",
                old,
                "after",
                stamp,
                "written",
                preview ? 0 : records.size());
    }

    private List<String> savedToRow(JsonNode saved) {
        var row = new ArrayList<String>();
        saved.forEach(v -> row.add(v.asText(null)));
        return row;
    }

    private void bindRow(PreparedStatement ps, List<String> row) throws SQLException {
        ps.setQueryTimeout(10);
        for (int j = 0; j < fields.size(); j++)
            RowEdit.bind(ps, j + 1, fields.get(j), row.get(j), table.mysql());
    }

    private void verifyInsert(String sql, List<String> row, boolean first) throws SQLException {
        // 全部行先走恢复时相同的类型绑定，防止后续行存在无法写回的数字或日期。
        try (var ps = db.prepareStatement((first ? "EXPLAIN " : "") + sql)) {
            bindRow(ps, row);
            if (!first) return;
            try (var rs = ps.executeQuery()) {
                if (!rs.next()) throw new IllegalArgumentException("无法确认恢复权限");
            }
        }
    }

    private void restoreRow(String sql, List<String> identity, List<String> row)
            throws SQLException {
        try (var ps = db.prepareStatement(sql)) {
            bindRow(ps, row);
            if (ps.executeUpdate() != 1 || ps.getWarnings() != null || !row.equals(read(identity)))
                throw new IllegalArgumentException("恢复值无法无损写回，整批已回滚");
        }
    }
}
