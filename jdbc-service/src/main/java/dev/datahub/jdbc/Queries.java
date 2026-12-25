package dev.datahub.jdbc;

import java.sql.*;
import java.util.*;
import java.util.regex.Pattern;

final class Queries {
    private static final int MAX_ROWS = 500;
    private static final int MAX_COLUMNS = 128;
    private static final int MAX_CHARS = 1_000_000;
    private static final Pattern UNSAFE =
            Pattern.compile(
                    "(?i)(;|/\\*|--|#|\\b(insert|upsert|copy|call|do|into|update|delete|drop|truncate|vacuum|analyze|refresh|commit|rollback|start|prepare|deallocate|discard|listen|notify|unlisten|reset|set|savepoint|checkpoint|reindex|cluster|declare|fetch|move|close|show|values|alter|create|replace|merge|call|execute|grant|revoke|lock|outfile|dumpfile|load_file|nextval|setval|sleep|pg_sleep|benchmark|pg_[a-z0-9_]+|dblink[a-z_]*|lo_[a-z_]+|set_config|sys_exec|get_lock|release_lock|xp_cmdshell)\\b)");

    // 只允许常见内置函数，拒绝显式调用存储过程、用户函数及限定名称。
    private static final Pattern CALL =
            Pattern.compile("(?iu)([\\p{L}\\p{N}_$]+|[\\x22\\x60\\]])\\s*\\(");
    private static final Set<String> ALLOWED =
            Set.of(
                    "select",
                    "from",
                    "in",
                    "and",
                    "or",
                    "not",
                    "exists",
                    "as",
                    "where",
                    "on",
                    "having",
                    "when",
                    "over",
                    "count",
                    "sum",
                    "avg",
                    "min",
                    "max",
                    "distinct",
                    "coalesce",
                    "nullif",
                    "ifnull",
                    "if",
                    "abs",
                    "round",
                    "ceil",
                    "floor",
                    "lower",
                    "upper",
                    "trim",
                    "concat",
                    "length",
                    "char_length",
                    "substring",
                    "substr",
                    "now",
                    "date",
                    "year",
                    "month",
                    "day",
                    "date_format",
                    "current_timestamp",
                    "current_date",
                    "version",
                    "database",
                    "current_database",
                    "cast",
                    "decimal",
                    "numeric",
                    "varchar",
                    "to_char",
                    "row_number",
                    "rank");

    static Map<String, Object> catalog(Connection conn, Target target) throws SQLException {
        var meta = conn.getMetaData();
        String schema = null;
        if (target.kind().equals("dm") && !target.database().isBlank()) schema = target.database();
        else if (!target.kind().equals("mysql")) {
            try {
                schema = conn.getSchema();
            } catch (SQLFeatureNotSupportedException | AbstractMethodError ignored) {
                /* 旧驱动仅支持全量枚举 */
            }
        }
        boolean mysql = target.kind().equals("mysql");
        boolean postgres = target.kind().equals("postgres");
        String database = Objects.toString(conn.getCatalog(), "");
        var result = new HashMap<String, Object>();
        if (mysql || postgres) {
            result.put("database", database);
            result.put(
                    "databases",
                    namespaces(
                            conn,
                            mysql
                                    ? "SHOW DATABASES"
                                    : "SELECT datname FROM pg_catalog.pg_database WHERE"
                                          + " datallowconn AND NOT datistemplate AND"
                                          + " pg_catalog.has_database_privilege(oid,'CONNECT')"
                                          + " ORDER BY datname",
                            database));
            if (postgres) {
                result.put("schema", Objects.toString(schema, ""));
                result.put(
                        "schemas",
                        namespaces(
                                conn,
                                "SELECT nspname FROM pg_catalog.pg_namespace WHERE nspname !~"
                                    + " '^pg_' AND nspname<>'information_schema' AND"
                                    + " pg_catalog.has_schema_privilege(oid,'USAGE') ORDER BY"
                                    + " nspname",
                                schema));
            }
        }
        var names = new ArrayList<String>();
        var views = new ArrayList<String>();
        var otherObjects = new ArrayList<String>();
        // PostgreSQL 的 schemaPattern 将下划线视作通配符，转义并复核每个返回的命名空间。
        String pattern =
                postgres && schema != null
                        ? schema.replace("_", "\\_").replace("%", "\\%")
                        : schema;
        if (!(mysql && database.isBlank()) && !(postgres && schema == null))
            try (var tables =
                    meta.getTables(
                            conn.getCatalog(), pattern, "%", new String[] {"TABLE", "VIEW"})) {
                while (tables.next() && names.size() < 20000) {
                    String name = tables.getString("TABLE_NAME");
                    String owner = tables.getString("TABLE_SCHEM");
                    if (postgres && !Objects.equals(schema, owner)) continue;
                    if (mysql && !database.equals(tables.getString("TABLE_CAT"))) continue;
                    if (owner != null && !owner.isBlank() && !target.kind().equals("mysql"))
                        name = owner + "." + name;
                    names.add(name);
                    String type = tables.getString("TABLE_TYPE");
                    if ("VIEW".equalsIgnoreCase(type)) views.add(name);
                    else if (!"TABLE".equalsIgnoreCase(type)
                            && !"BASE TABLE".equalsIgnoreCase(type)) otherObjects.add(name);
                }
            }
        result.putAll(
                Map.of(
                        "objects",
                        names,
                        "views",
                        views,
                        "otherObjects",
                        otherObjects,
                        "paging",
                        Set.of("mysql", "postgres").contains(target.kind()),
                        "truncated",
                        names.size() == 20000,
                        "version",
                        meta.getDatabaseProductVersion()));
        return result;
    }

    private static List<String> namespaces(Connection conn, String sql, String current) {
        var names = new LinkedHashSet<String>();
        if (current != null && !current.isBlank()) names.add(current);
        try (var st = conn.createStatement()) {
            st.setQueryTimeout(6);
            try (var rs = st.executeQuery(sql)) {
                while (rs.next()) names.add(rs.getString(1));
            }
        } catch (SQLException unavailable) {
            // 部分代理只授权当前库，保留该连接原有功能。
            return current == null || current.isBlank() ? List.of() : List.of(current);
        }
        return List.copyOf(names);
    }

    static String checkedSelect(String sql) {
        var single = sql.strip().replaceFirst(";$", "").strip();
        String code = SqlGuard.code(single);
        if (!code.matches("(?is)^(?:select|with|explain\\s+(?:select|with))\\s+.+")
                || UNSAFE.matcher(code).find())
            throw new IllegalArgumentException("当前仅允许单条 SELECT，不支持内联注释、写入和锁定子句");
        var calls = CALL.matcher(code);
        while (calls.find()) {
            if (!ALLOWED.contains(calls.group(1).toLowerCase(Locale.ROOT))
                    || code.substring(0, calls.start()).stripTrailing().endsWith("."))
                throw new IllegalArgumentException("尚未开放该函数，仅支持常见只读表达式");
        }
        return single;
    }

    static Map<String, Object> select(Connection conn, Target target, String sql)
            throws SQLException {
        var query = checkedSelect(sql);
        // 驱动只读提示不能替代服务端最小权限账号。每个请求独享连接，查询结束一律回滚。
        conn.setReadOnly(true);
        conn.setAutoCommit(false);
        try (var statement = conn.prepareStatement(query)) {
            statement.setMaxRows(MAX_ROWS + 1);
            statement.setQueryTimeout(15);
            try (var result = statement.executeQuery()) {
                var payload = read(conn, target, query, result);
                conn.rollback();
                return payload;
            }
        } catch (SQLException failure) {
            try {
                conn.rollback();
            } catch (SQLException rollback) {
                failure.addSuppressed(rollback);
            }
            throw failure;
        } finally {
            if (!conn.isClosed()) conn.close();
        }
    }

    static Map<String, Object> read(Connection conn, Target target, String query, ResultSet rs)
            throws SQLException {
        return page(conn, target, query, rs, false);
    }

    // 上一批为判断 more 已经移动到下一行。继续读取时不要再次跳行。
    static Map<String, Object> page(Connection conn, Target target, String query, ResultSet rs,
            boolean positioned) throws SQLException {
        var meta = rs.getMetaData();
        var columns = new ArrayList<String>();
        var rows = new ArrayList<List<String>>();
        int count = meta.getColumnCount();
        if (count > MAX_COLUMNS) throw new IllegalArgumentException("列数超过 128，请缩小查询范围");
        for (int i = 1; i <= count; i++) columns.add(meta.getColumnLabel(i));
        int total = 0;
        boolean more = false;
        while (positioned || rs.next()) {
            positioned = false;
            if (rows.size() == MAX_ROWS) {
                more = true;
                break;
            }
            List<String> row = new ArrayList<>();
            for (int i = 1; i <= count; i++) {
                String value = rs.getString(i);
                if (value != null) total += value.length();
                if (total > MAX_CHARS) throw new IllegalArgumentException("返回内容过大，请缩小查询范围");
                row.add(value);
            }
            rows.add(row);
        }
        Map<String, Object> out = new HashMap<>();
        var types = new ArrayList<String>();
        for (int i = 1; i <= count; i++) types.add(meta.getColumnTypeName(i));
        out.put("columnTypes", types);
        out.put("columns", columns);
        out.put("rows", rows);
        out.put("more", more);
        if (query != null) ColumnInfo.attach(conn, target, query, meta, out, rows);
        return out;
    }
}
