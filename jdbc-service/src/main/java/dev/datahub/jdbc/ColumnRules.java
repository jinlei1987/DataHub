package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnSpec.*;

import com.fasterxml.jackson.databind.JsonNode;

import java.math.*;
import java.sql.*;
import java.time.*;
import java.util.*;

final class ColumnRules {
    static void require(boolean ok, String reason) {
        if (!ok) throw new IllegalArgumentException(reason);
    }

    static String quote(String value) {
        require(value.indexOf(0) < 0, "字段文本不能包含空字符");
        // SchemaEdit 在当前独立连接强制标准字符串模式，反斜线没有转义语义。
        return "'" + value.replace("'", "''") + "'";
    }

    static ColumnSpec build(Table t, ColumnSpec old, JsonNode edit) {
        return build(t, old, edit, false);
    }

    static ColumnSpec build(Table t, ColumnSpec old, JsonNode edit, boolean creating) {
        String name = edit.path("name").asText(), type = edit.path("type").asText();
        require((t.mysql() ? MYSQL : PG).contains(type), "请选择支持的字段类型");
        t.quote(name);
        Integer length = null, scale = null;
        if (type.equals("VARCHAR") || type.equals("DECIMAL")) {
            length = edit.path("length").asInt(0);
            int limit =
                    type.equals("VARCHAR")
                            ? (t.mysql() ? 65535 : 10485760)
                            : (t.mysql() ? 65 : 1000);
            require(length > 0 && length <= limit, "字段长度或精度超出范围");
            if (type.equals("DECIMAL")) {
                scale = edit.path("scale").asInt(-1);
                require(scale >= 0 && scale <= length && (!t.mysql() || scale <= 30), "小数位超出范围");
            }
        }
        boolean nullable = edit.path("nullable").asBoolean();
        require(creating || old != null || nullable, "新增字段须允许 NULL");
        boolean primary = old != null && old.primary();
        require(!primary || !nullable, "主键不能允许 NULL");
        String comment = edit.path("comment").asText("");
        String mode = edit.path("defaultMode").asText();
        String value = edit.path("defaultValue").asText("");
        require(
                !ColumnInfo.sensitive(name)
                        && !ColumnInfo.masked(value)
                        && !ColumnInfo.masked(comment),
                "敏感或脱敏字段不可修改");
        require(
                comment.length() <= (t.mysql() ? 1024 : 4096) && value.length() <= 4096,
                "注释或默认值过长");
        String suffix = "", charset = "", collation = "";
        if (old != null) {
            require(old.locked().isEmpty(), "特殊字段仅支持查看");
            if (old.type().equals(type)) suffix = old.suffix();
            else if (old.suffix().contains("UNSIGNED") && integer(type)) suffix = " UNSIGNED";
            if (string(type) && string(old.type())) {
                charset = old.charset();
                collation = old.collation();
            }
        }
        if (mode.equals("null")) {
            require(nullable, "非空字段不可使用 NULL 默认值");
            mode = "none";
        }
        switch (mode) {
            case "none" -> value = "";
            case "now" -> {
                require(temporal(type), "只有时间字段支持 CURRENT_TIMESTAMP");
                if (old != null && old.defaultMode().equals("now") && type.equals(old.type()))
                    value = old.defaultValue();
                else value = "CURRENT_TIMESTAMP";
            }
            case "constant" -> {
                require(!t.mysql() || !type.equals("TEXT"), "MySQL TEXT 暂不支持常量默认值");
                try {
                    if (integer(type) || type.equals("DECIMAL")) {
                        require(value.matches("-?[0-9]+(?:[.][0-9]+)?"), "默认值须为有效数字");
                        value = canonical(type, value);
                    }
                    if (type.equals("BOOLEAN")) {
                        require(value.matches("(?i)true|false"), "布尔值请使用 true 或 false");
                        value = canonical(type, value);
                    }
                    if (type.equals("DATE")) LocalDate.parse(value);
                    if (temporal(type)) {
                        require(
                                value.matches(
                                        "[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}"),
                                "时间默认值格式为 YYYY-MM-DD HH:mm:ss");
                        LocalDateTime.parse(value.replace(' ', 'T'));
                    }
                } catch (DateTimeException | NumberFormatException ex) {
                    throw new IllegalArgumentException("默认值格式与类型不符");
                }
            }
            default -> throw new IllegalArgumentException("不支持该默认值表达式");
        }
        var spec =
                new ColumnSpec(
                        name, type, length, scale, nullable, mode, value, comment, primary, suffix,
                        charset, collation, "");
        checkDefault(spec);
        return spec;
    }

    static BigInteger[] range(ColumnSpec f) {
        int bits =
                switch (f.type()) {
                    case "TINYINT" -> 8;
                    case "SMALLINT" -> 16;
                    case "MEDIUMINT" -> 24;
                    case "INT", "INTEGER" -> 32;
                    case "BIGINT" -> 64;
                    default -> throw new IllegalArgumentException("不支持该整数类型");
                };
        boolean unsigned = f.suffix().contains("UNSIGNED");
        BigInteger top = BigInteger.ONE.shiftLeft(unsigned ? bits : bits - 1);
        return new BigInteger[] {
            unsigned ? BigInteger.ZERO : top.negate(), top.subtract(BigInteger.ONE)
        };
    }

    static void checkDefault(ColumnSpec f) {
        if (!f.defaultMode().equals("constant")) return;
        String v = f.defaultValue();
        if (f.type().equals("VARCHAR"))
            require(v.codePointCount(0, v.length()) <= f.length(), "默认值超过字段长度");
        if (integer(f.type())) {
            var bounds = range(f);
            var n = new BigInteger(v);
            require(n.compareTo(bounds[0]) >= 0 && n.compareTo(bounds[1]) <= 0, "默认值超出整数范围");
        }
        if (f.type().equals("DECIMAL")) {
            var n = new BigDecimal(v);
            require(
                    n.scale() <= f.scale()
                            && (n.signum() == 0
                                    || n.precision() - n.scale() <= f.length() - f.scale())
                            && (!f.suffix().contains("UNSIGNED") || n.signum() >= 0),
                    "默认值超出精度或小数位");
        }
    }

    static void preflight(Connection db, Table t, ColumnSpec old, ColumnSpec next)
            throws SQLException {
        if (old == null) return;
        String col = t.quote(old.name());
        var failures = new ArrayList<String>();
        if (old.nullable() && !next.nullable()) failures.add(col + " IS NULL");
        if (!old.sqlType().equals(next.sqlType())) {
            require(!old.primary(), "主键字段不允许更改类型或长度");
            if (string(old.type()) && string(next.type())) {
                if (next.type().equals("VARCHAR")
                        && (old.length() == null || old.length() > next.length()))
                    failures.add("CHAR_LENGTH(" + col + ") > " + next.length());
                if (t.mysql() && next.type().equals("TEXT"))
                    failures.add("OCTET_LENGTH(" + col + ") > 65535");
            } else if (integer(old.type()) && integer(next.type())) {
                var r = range(next);
                failures.add(col + " NOT BETWEEN " + r[0] + " AND " + r[1]);
            } else if (old.type().equals("DECIMAL") && next.type().equals("DECIMAL")) {
                if (next.scale() < old.scale())
                    failures.add(col + " <> ROUND(" + col + "," + next.scale() + ")");
                if (next.length() - next.scale() < old.length() - old.scale())
                    failures.add(
                            "ABS(" + col + ") >= 1" + "0".repeat(next.length() - next.scale()));
            } else throw new IllegalArgumentException("仅允许文本、整数各自同类转换或调整小数精度，跨类型转换可能丢失数据");
        }
        if (failures.isEmpty()) return;
        String sql =
                "SELECT 1 FROM "
                        + t.sqlName()
                        + " WHERE "
                        + String.join(" OR ", failures)
                        + " LIMIT 1";
        try (var stmt = db.createStatement()) {
            stmt.setQueryTimeout(5);
            try (var rs = stmt.executeQuery(sql)) {
                require(!rs.next(), "字段 " + old.name() + " 存在 NULL 或超出新范围的数据，已阻止变更");
            }
        }
    }
}
