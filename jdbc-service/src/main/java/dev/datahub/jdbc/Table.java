package dev.datahub.jdbc;

import java.sql.*;
import java.util.*;

record Table(String schema, String name, boolean mysql) {
    static Table parse(Target target, String value) {
        boolean mysql = target.kind().equals("mysql");
        if (!mysql && !target.kind().equals("postgres"))
            throw new IllegalArgumentException("表操作目前只支持 MySQL 和 PostgreSQL");
        String[] parts = value.split("\\.", -1);
        if (parts.length > 2 || (mysql && parts.length != 1))
            throw new IllegalArgumentException("请从列表选择有效的表");
        var schema =
                mysql
                        ? target.database()
                        : parts.length == 2
                                ? parts[0]
                                : target.schema().isEmpty() ? "public" : target.schema();
        var name = parts[parts.length - 1];
        identifier(schema);
        identifier(name);
        if (Set.of("mysql", "information_schema", "performance_schema", "sys", "pg_catalog")
                        .contains(schema.toLowerCase(Locale.ROOT))
                || schema.toLowerCase(Locale.ROOT).startsWith("pg_"))
            throw new IllegalArgumentException("禁止修改系统对象");
        return new Table(schema, name, mysql);
    }

    String quote(String name) {
        identifier(name);
        return mysql ? "`" + name + "`" : "\"" + name + "\"";
    }

    String sqlName() {
        return quote(schema) + "." + quote(name);
    }

    void verify(Connection db, boolean writing) throws SQLException {
        String sql =
                mysql
                        ? "SELECT t.engine, EXISTS(SELECT 1 FROM information_schema.triggers tr"
                              + " WHERE tr.event_object_schema=t.table_schema AND"
                              + " tr.event_object_table=t.table_name) OR t.create_options LIKE"
                              + " '%partitioned%' FROM information_schema.tables t WHERE"
                              + " t.table_schema=? AND t.table_name=? AND t.table_type='BASE TABLE'"
                              + " "
                        : "SELECT 'InnoDB', c.relhasrules OR c.relispartition OR c.relrowsecurity"
                              + " OR c.relhassubclass OR EXISTS(SELECT 1 FROM pg_catalog.pg_trigger"
                              + " tr WHERE tr.tgrelid=c.oid AND NOT tr.tgisinternal) FROM"
                              + " pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON"
                              + " c.relnamespace=n.oid WHERE n.nspname=? AND c.relname=? AND"
                              + " c.relkind='r'";
        try (var ps = db.prepareStatement(sql)) {
            ps.setQueryTimeout(8);
            ps.setString(1, schema);
            ps.setString(2, name);
            try (var rs = ps.executeQuery()) {
                if (!rs.next()
                        || !"InnoDB".equalsIgnoreCase(rs.getString(1))
                        || (writing && rs.getBoolean(2)))
                    throw new IllegalArgumentException("请选择普通事务表，目标不能包含触发器、分区或规则");
            }
        }
    }

    private static void identifier(String name) {
        if (!name.matches("[\\p{L}_0-9$]{1,64}"))
            throw new IllegalArgumentException("表名和字段名仅支持中英文、数字、下划线和 $");
    }
}
