package dev.datahub.jdbc;

import java.sql.*;
import java.util.*;
import java.util.regex.Pattern;

/** 用结果列的位置关联元数据，同名列、别名和表达式不会共用标题。 */
record ColumnInfo(
        String name,
        String type,
        String base,
        String comment,
        boolean primary,
        boolean nullable,
        boolean generated,
        boolean editable) {
    private static final Set<String> TYPES =
            Set.of(
                    "varchar",
                    "character varying",
                    "text",
                    "tinytext",
                    "mediumtext",
                    "longtext",
                    "tinyint",
                    "smallint",
                    "mediumint",
                    "int",
                    "integer",
                    "bigint",
                    "decimal",
                    "numeric",
                    "date",
                    "boolean");
    private static final Pattern PRIVATE =
            Pattern.compile(
                    "(?iu)password|passwd|passphrase|token|secret|api_?key|private_?key|credential|口令|密码|密钥|身份证|手机号");

    boolean supported() {
        return TYPES.contains(base);
    }

    boolean insertable() {
        return !generated && !sensitive(name) && supported();
    }

    static boolean sensitive(String name) {
        return PRIVATE.matcher(name).find();
    }

    static boolean masked(String value) {
        return value != null
                && (value.contains("****")
                        || Pattern.compile("(?<!\\d)(?:1[3-9]\\d{9}|\\d{17}[\\dXx])(?!\\d)")
                                .matcher(value)
                                .find());
    }

    static List<ColumnInfo> describe(Connection db, Table table) throws SQLException {
        var keys = new HashSet<String>();
        try (var pk =
                db.getMetaData()
                        .getPrimaryKeys(
                                table.mysql() ? table.schema() : db.getCatalog(),
                                table.mysql() ? null : table.schema(),
                                table.name())) {
            while (pk.next()) keys.add(pk.getString("COLUMN_NAME"));
        }
        String sql =
                table.mysql()
                        ? """
SELECT column_name,column_type,data_type,column_comment,is_nullable='YES',extra<>'',
       EXISTS (SELECT 1 FROM information_schema.key_column_usage k
               WHERE k.referenced_table_schema=f.table_schema AND k.referenced_table_name=f.table_name
               AND k.referenced_column_name=f.column_name)
FROM information_schema.columns f WHERE table_schema=? AND table_name=? ORDER BY ordinal_position
"""
                        : """
SELECT a.attname, pg_catalog.format_type(a.atttypid,a.atttypmod),
       CASE WHEN t.typname='varchar' THEN 'varchar' ELSE pg_catalog.format_type(a.atttypid,NULL) END,
       pg_catalog.col_description(c.oid,a.attnum), NOT a.attnotnull,
       a.attgenerated<>'' OR a.attidentity<>'',
       EXISTS (SELECT 1 FROM pg_catalog.pg_constraint k WHERE k.contype='f'
               AND k.confrelid=c.oid AND a.attnum=ANY(k.confkey))
FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class c ON c.oid=a.attrelid
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
JOIN pg_catalog.pg_type t ON t.oid=a.atttypid
WHERE n.nspname=? AND c.relname=? AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum
""";
        List<ColumnInfo> fields = new ArrayList<>();
        try (var ps = db.prepareStatement(sql)) {
            ps.setQueryTimeout(5);
            ps.setString(1, table.schema());
            ps.setString(2, table.name());
            try (var rs = ps.executeQuery()) {
                while (rs.next()) {
                    String name = rs.getString(1), type = rs.getString(2), base = rs.getString(3);
                    boolean pk = keys.contains(name), generated = rs.getBoolean(6);
                    boolean editable =
                            !pk
                                    && !generated
                                    && (TYPES.contains(base) || base.equals("json") || base.equals("jsonb"))
                                    && !PRIVATE.matcher(name).find()
                                    && !rs.getBoolean(7);
                    fields.add(
                            new ColumnInfo(
                                    name,
                                    type,
                                    base,
                                    rs.getString(4),
                                    pk,
                                    rs.getBoolean(5),
                                    generated,
                                    editable));
                }
            }
        }
        return fields;
    }

    // 设计页只读系统目录，表再宽也无需查询业务行或构造行版本。
    static Map<String, Object> structure(Connection db, Target target, String object)
            throws SQLException {
        Table table = Table.parse(target, object);
        var fields = describe(db, table);
        if (fields.isEmpty()) throw new IllegalArgumentException("没有可见字段，请检查表名和元数据权限");
        boolean design = true;
        try {
            table.verify(db, true);
        } catch (IllegalArgumentException ex) {
            // 视图等对象可查看字段，但不允许变更定义。
            design = false;
        }
        var specs = ColumnSpec.read(db, table, fields);
        return Map.of(
                "definitions",
                specs,
                "schemaVersion",
                TableEdit.version(specs),
                "types",
                table.mysql() ? ColumnSpec.MYSQL : ColumnSpec.PG,
                "object",
                object,
                "fields",
                fields,
                "design",
                design,
                "columns",
                List.of(),
                "rows",
                List.of(),
                "more",
                false);
    }

    private record Origin(String schema, String table, String name) {}

    private static Origin origin(ResultSetMetaData md, String kind, int i)
            throws ReflectiveOperationException, SQLException {
        if (kind.equals("postgres") || kind.equals("kingbase")) {
            // 厂商接口仅在该驱动的子进程中存在，保留 JDBC 桥的独立编译能力。
            var cls = md.getClass();
            return new Origin(
                    (String) cls.getMethod("getBaseSchemaName", int.class).invoke(md, i),
                    (String) cls.getMethod("getBaseTableName", int.class).invoke(md, i),
                    (String) cls.getMethod("getBaseColumnName", int.class).invoke(md, i));
        }
        return new Origin(
                kind.equals("mysql") ? md.getCatalogName(i) : md.getSchemaName(i),
                md.getTableName(i),
                md.getColumnName(i));
    }

    static void attach(
            Connection db,
            Target target,
            String query,
            ResultSetMetaData md,
            Map<String, Object> out,
            List<List<String>> rows) {
        try {
            int count = md.getColumnCount();
            List<String> comments = new ArrayList<>(Collections.nCopies(count, ""));
            List<String> originals = new ArrayList<>(Collections.nCopies(count, ""));
            out.put("comments", comments);
            out.put("originals", originals);
            Map<List<String>, Map<String, String>> cache = new HashMap<>();
            for (int i = 1; i <= count; i++) {
                Origin o = origin(md, target.kind(), i);
                if (o.table() == null
                        || o.table().isBlank()
                        || o.name() == null
                        || o.name().isBlank()) continue;
                originals.set(i - 1, o.name());
                var key = List.of(Objects.toString(o.schema(), ""), o.table());
                if (!cache.containsKey(key) && cache.size() < 12) {
                    var fields = new HashMap<String, String>();
                    cache.put(key, fields);
                    if (key.get(0).isBlank()) continue;
                    boolean mysql = target.kind().equals("mysql");
                    try (var cols =
                            db.getMetaData()
                                    .getColumns(
                                            mysql ? o.schema() : db.getCatalog(),
                                            mysql ? null : o.schema(),
                                            o.table(),
                                            "%")) {
                        while (cols.next()) {
                            if (!o.table().equals(cols.getString("TABLE_NAME"))
                                    || !o.schema()
                                            .equals(
                                                    cols.getString(
                                                            mysql ? "TABLE_CAT" : "TABLE_SCHEM")))
                                continue;
                            fields.put(
                                    cols.getString("COLUMN_NAME"),
                                    Objects.toString(cols.getString("REMARKS"), ""));
                        }
                    }
                }
                comments.set(i - 1, cache.getOrDefault(key, Map.of()).getOrDefault(o.name(), ""));
            }
            if (!Set.of("mysql", "postgres").contains(target.kind())) return;
            Origin o = origin(md, target.kind(), 1);
            String object =
                    target.kind().equals("mysql") ? o.table() : o.schema() + "." + o.table();
            Table tab = Table.parse(target, object);
            String identifier = tab.mysql() ? tab.quote(tab.name()) : tab.sqlName();
            if (!query.equals("SELECT * FROM " + identifier + " LIMIT 100")) return;
            var fields = describe(db, tab);
            if (fields.size() != count
                    || !fields.stream().map(ColumnInfo::name).toList().equals(originals)) return;
            out.put(
                    "comments",
                    fields.stream().map(f -> Objects.toString(f.comment(), "")).toList());
            out.put("fields", fields);
            out.put("object", object);
            tab.verify(db, true);
            out.put("design", true);
            if (fields.stream().noneMatch(ColumnInfo::primary)) return;
            var versions = new ArrayList<String>();
            for (var row : rows) versions.add(TableEdit.version(row));
            out.put("versions", versions);
        } catch (SQLException
                | ReflectiveOperationException
                | RuntimeException
                | AbstractMethodError ignored) {
            // 元数据权限不足、驱动缺失来源或对象不是普通表时保留只读结果。
        }
    }
}
