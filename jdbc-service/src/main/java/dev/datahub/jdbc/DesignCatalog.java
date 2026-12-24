package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnRules.require;

import java.sql.*;
import java.util.*;

/** 快照只包含有序定义，不记录行数、基数等随业务数据变化的统计量。 */
record DesignCatalog(
        List<ColumnInfo> fields,
        List<ColumnSpec> definitions,
        List<List<String>> identity,
        List<List<String>> indexes,
        List<List<String>> constraints) {
    private static List<List<String>> query(Connection db, String sql, String... args)
            throws SQLException {
        var rows = new ArrayList<List<String>>();
        try (var ps = db.prepareStatement(sql)) {
            ps.setQueryTimeout(6);
            for (int i = 0; i < args.length; i++) ps.setString(i + 1, args[i]);
            try (var rs = ps.executeQuery()) {
                int n = rs.getMetaData().getColumnCount();
                while (rs.next()) {
                    require(rows.size() < 2048, "对象元数据过多，未执行变更");
                    var row = new ArrayList<String>();
                    for (int i = 1; i <= n; i++) row.add(Objects.toString(rs.getString(i), ""));
                    rows.add(row);
                }
            }
        }
        return rows;
    }

    static boolean exists(Connection db, Table t) throws SQLException {
        String sql =
                t.mysql()
                        ? "SELECT 1 FROM information_schema.tables WHERE table_schema=? AND"
                              + " table_name=?"
                        : "SELECT 1 FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON"
                              + " n.oid=c.relnamespace WHERE n.nspname=? AND c.relname=?";
        return !query(db, sql, t.schema(), t.name()).isEmpty();
    }

    static DesignCatalog read(Connection db, Table t) throws SQLException {
        t.verify(db, true);
        var fields = ColumnInfo.describe(db, t);
        require(!fields.isEmpty() && fields.size() <= 128, "无法核对完整字段定义");
        var defs = ColumnSpec.read(db, t, fields);
        String id =
                t.mysql()
                        ? "SELECT create_time,engine,table_collation FROM information_schema.tables"
                              + " WHERE table_schema=? AND table_name=?"
                        : "SELECT c.oid,c.relowner FROM pg_catalog.pg_class c JOIN"
                              + " pg_catalog.pg_namespace n ON n.oid=c.relnamespace WHERE"
                              + " n.nspname=? AND c.relname=?";
        String index =
                t.mysql()
                        ? """
SELECT index_name,non_unique,seq_in_index,column_name,collation,sub_part,index_type,is_visible,expression
FROM information_schema.statistics WHERE table_schema=? AND table_name=? ORDER BY index_name,seq_in_index
"""
                        : """
SELECT ic.relname,CASE WHEN i.indisunique THEN 0 ELSE 1 END, k.pos, a.attname,
       pg_catalog.pg_get_indexdef(i.indexrelid),i.indisvalid
FROM pg_catalog.pg_index i JOIN pg_catalog.pg_class c ON c.oid=i.indrelid
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
JOIN pg_catalog.pg_class ic ON ic.oid=i.indexrelid
CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS k(attnum,pos)
LEFT JOIN pg_catalog.pg_attribute a ON a.attrelid=c.oid AND a.attnum=k.attnum
WHERE n.nspname=? AND c.relname=? ORDER BY ic.relname,k.pos
""";
        String rules =
                t.mysql()
                        ? """
SELECT tc.constraint_name, tc.constraint_type,k.column_name,k.referenced_table_schema,
       k.referenced_table_name,k.referenced_column_name,ck.check_clause,tc.enforced
FROM information_schema.table_constraints tc
LEFT JOIN information_schema.key_column_usage k ON k.constraint_schema=tc.constraint_schema
 AND k.table_name=tc.table_name AND k.constraint_name=tc.constraint_name
LEFT JOIN information_schema.check_constraints ck ON tc.constraint_type='CHECK'
 AND ck.constraint_schema=tc.constraint_schema AND ck.constraint_name=tc.constraint_name
WHERE tc.table_schema=? AND tc.table_name=? ORDER BY tc.constraint_name, k.ordinal_position
"""
                        : """
SELECT r.conname,CASE r.contype WHEN 'p' THEN 'PRIMARY KEY' WHEN 'f' THEN 'FOREIGN KEY'
     WHEN 'c' THEN 'CHECK' WHEN 'u' THEN 'UNIQUE' ELSE 'OTHER' END,
     a.attname,ns.nspname,rc.relname,ra.attname,pg_catalog.pg_get_constraintdef(r.oid),r.convalidated
FROM pg_catalog.pg_constraint r JOIN pg_catalog.pg_class c ON c.oid=r.conrelid
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
LEFT JOIN LATERAL unnest(r.conkey) WITH ORDINALITY AS k(attnum,pos) ON true
LEFT JOIN pg_catalog.pg_attribute a ON a.attrelid=c.oid AND a.attnum=k.attnum
LEFT JOIN pg_catalog.pg_class rc ON rc.oid=r.confrelid
LEFT JOIN pg_catalog.pg_namespace ns ON ns.oid=rc.relnamespace
LEFT JOIN pg_catalog.pg_attribute ra ON ra.attrelid=rc.oid AND ra.attnum=r.confkey[k.pos::int]
WHERE n.nspname=? AND c.relname=? ORDER BY r.conname,k.pos
""";
        return new DesignCatalog(
                fields,
                defs,
                query(db, id, t.schema(), t.name()),
                query(db, index, t.schema(), t.name()),
                query(db, rules, t.schema(), t.name()));
    }

    List<String> primary() {
        return constraints.stream()
                .filter(r -> r.get(1).equals("PRIMARY KEY"))
                .map(r -> r.get(2))
                .toList();
    }

    ColumnInfo field(String name) {
        return fields.stream()
                .filter(f -> f.name().equals(name))
                .findFirst()
                .orElseThrow(() -> new IllegalArgumentException("字段不存在，请刷新后再选择"));
    }

    boolean named(String name) {
        return java.util.stream.Stream.concat(indexes.stream(), constraints.stream())
                .anyMatch(r -> r.get(0).equalsIgnoreCase(name));
    }

    boolean uniqueKey(List<String> cols) {
        var keys = new HashMap<String, List<String>>();
        for (var r : constraints)
            if (Set.of("PRIMARY KEY", "UNIQUE").contains(r.get(1)))
                keys.computeIfAbsent(r.get(0), x -> new ArrayList<>()).add(r.get(2));
        return keys.containsValue(cols);
    }
}
