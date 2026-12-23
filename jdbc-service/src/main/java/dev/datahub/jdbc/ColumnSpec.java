package dev.datahub.jdbc;

import java.math.*;
import java.sql.*;
import java.util.*;
import java.util.regex.*;

/** 结构编辑的规范化定义。与历史行快照中的 ColumnInfo 分开，兼容旧回收记录。 */
record ColumnSpec(
        String name,
        String type,
        Integer length,
        Integer scale,
        boolean nullable,
        String defaultMode,
        String defaultValue,
        String comment,
        boolean primary,
        String suffix,
        String charset,
        String collation,
        String locked) {
    static final String UNSUPPORTED = "当前字段含特殊类型、表达式或自动生成属性";
    static final String SENSITIVE = "敏感字段只读";
    private static final Pattern TYPE =
            Pattern.compile(
                    "^(varchar|character"
                        + " varying|decimal|numeric|tinyint|smallint|mediumint|integer|int|bigint|text|boolean|date|datetime|timestamp)(?:[(]([0-9]+)(?:,([0-9]+))?[)])?("
                        + " unsigned)?(?: without time zone)?$");
    private static final Pattern PG_LITERAL =
            Pattern.compile(
                    "^'((?:[^']|'')*)'(?:::(?:character varying|text|date|timestamp without time"
                            + " zone|numeric|bigint|smallint|integer))?$",
                    Pattern.DOTALL);
    static final List<String> MYSQL =
            List.of(
                    "VARCHAR",
                    "TEXT",
                    "TINYINT",
                    "SMALLINT",
                    "MEDIUMINT",
                    "INT",
                    "BIGINT",
                    "DECIMAL",
                    "DATE",
                    "DATETIME",
                    "TIMESTAMP");
    static final List<String> PG =
            List.of(
                    "VARCHAR",
                    "TEXT",
                    "SMALLINT",
                    "INTEGER",
                    "BIGINT",
                    "DECIMAL",
                    "BOOLEAN",
                    "DATE",
                    "TIMESTAMP");

    static boolean integer(String type) {
        return Set.of("TINYINT", "SMALLINT", "MEDIUMINT", "INT", "INTEGER", "BIGINT")
                .contains(type);
    }

    static boolean string(String type) {
        return type.equals("VARCHAR") || type.equals("TEXT");
    }

    static boolean temporal(String type) {
        return type.equals("TIMESTAMP") || type.equals("DATETIME");
    }

    static String canonical(String type, String value) {
        if (integer(type)) return new BigInteger(value).toString();
        if (type.equals("DECIMAL"))
            return new BigDecimal(value).stripTrailingZeros().toPlainString();
        if (type.equals("BOOLEAN")) return value.toLowerCase(Locale.ROOT);
        return value;
    }

    static List<ColumnSpec> read(Connection db, Table tab, List<ColumnInfo> fields)
            throws SQLException {
        String sql =
                tab.mysql()
                        ? """
SELECT column_name,column_default,extra,character_set_name,collation_name
FROM information_schema.columns WHERE table_schema=? AND table_name=? ORDER BY ordinal_position
"""
                        : """
SELECT a.attname,pg_catalog.pg_get_expr(d.adbin,d.adrelid),
       CASE WHEN a.attidentity<>'' OR a.attgenerated<>'' THEN 'generated' ELSE '' END,
       '',CASE WHEN a.attcollation<>t.typcollation THEN a.attcollation::text ELSE '' END
FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class c ON c.oid=a.attrelid
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace JOIN pg_catalog.pg_type t ON t.oid=a.atttypid
LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid=a.attrelid AND d.adnum=a.attnum
WHERE n.nspname=? AND c.relname=? AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum
""";
        List<ColumnSpec> specs = new ArrayList<>();
        try (var ps = db.prepareStatement(sql)) {
            ps.setQueryTimeout(5);
            ps.setString(1, tab.schema());
            ps.setString(2, tab.name());
            try (var rs = ps.executeQuery()) {
                while (rs.next()) {
                    if (specs.size() >= fields.size()
                            || !fields.get(specs.size()).name().equals(rs.getString(1)))
                        throw new IllegalArgumentException("字段定义已变化，请刷新");
                    specs.add(
                            parse(
                                    fields.get(specs.size()),
                                    tab.mysql(),
                                    rs.getString(2),
                                    rs.getString(3),
                                    Objects.toString(rs.getString(4), ""),
                                    Objects.toString(rs.getString(5), "")));
                }
            }
        }
        if (specs.size() != fields.size()) throw new IllegalArgumentException("未取得完整字段属性");
        return specs;
    }

    private static ColumnSpec parse(
            ColumnInfo field,
            boolean mysql,
            String raw,
            String extra,
            String charset,
            String collation) {
        String locked = "", type = field.type(), suffix = "", mode = "none", value = "";
        var pattern = TYPE.matcher(type.toLowerCase(Locale.ROOT));
        Integer length = null, scale = null;
        if (pattern.matches()) {
            type =
                    switch (pattern.group(1)) {
                        case "character varying" -> "VARCHAR";
                        case "numeric" -> "DECIMAL";
                        default -> pattern.group(1).toUpperCase(Locale.ROOT);
                    };
            if (type.equals("VARCHAR") || type.equals("DECIMAL")) {
                if (pattern.group(2) != null) length = Integer.valueOf(pattern.group(2));
                else locked = UNSUPPORTED;
                if (type.equals("DECIMAL"))
                    scale = pattern.group(3) == null ? 0 : Integer.valueOf(pattern.group(3));
            } else if (pattern.group(2) != null) suffix = "(" + pattern.group(2) + ")";
            if (pattern.group(4) != null) suffix += " UNSIGNED";
        } else locked = UNSUPPORTED;
        if (!extra.isBlank() && !extra.equalsIgnoreCase("DEFAULT_GENERATED")
                || (!mysql && !collation.isEmpty())) locked = UNSUPPORTED;
        if (raw != null) {
            mode = "constant";
            value = raw;
            if (temporal(type)
                    && (raw.matches("(?i)CURRENT_TIMESTAMP(?:[(][0-6]?[)])?")
                            || (!mysql && raw.equals("now()")))) {
                mode = "now";
                value =
                        raw.equals("now()")
                                ? "now()"
                                : raw.toUpperCase(Locale.ROOT).replace("()", "");
            } else if (!mysql) {
                var literal = PG_LITERAL.matcher(raw);
                if (literal.matches()) value = literal.group(1).replace("''", "'");
                else if (raw.matches("NULL(?:::[a-z ]+)?")) {
                    mode = "none";
                    value = "";
                } else if (!raw.matches("(?i)-?[0-9]+(?:[.][0-9]+)?|true|false"))
                    locked = UNSUPPORTED;
            } else if (extra.equalsIgnoreCase("DEFAULT_GENERATED")) locked = UNSUPPORTED;
            if (mode.equals("constant") && locked.isEmpty()) {
                try {
                    value = canonical(type, value);
                } catch (NumberFormatException e) {
                    locked = UNSUPPORTED;
                }
                if (mysql && type.equals("TEXT")) locked = UNSUPPORTED;
            }
        }
        String comment = Objects.toString(field.comment(), "");
        if (ColumnInfo.sensitive(field.name())
                || ColumnInfo.masked(value)
                || ColumnInfo.masked(comment)) {
            locked = SENSITIVE;
            value = raw == null ? "" : "******";
            comment = comment.isEmpty() ? "" : "******";
        } else if (!locked.isEmpty() && raw != null) {
            mode = "special";
            value = "";
        }
        return new ColumnSpec(
                field.name(),
                type,
                length,
                scale,
                field.nullable(),
                mode,
                value,
                comment,
                field.primary(),
                suffix,
                charset,
                collation,
                locked);
    }

    String sqlType() {
        return type
                + (length == null ? "" : "(" + length + (scale == null ? "" : "," + scale) + ")")
                + suffix;
    }
}
