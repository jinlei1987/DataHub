package dev.datahub.jdbc;

import java.util.regex.Pattern;

final class SqlGuard {
    private static final Pattern DOLLAR = Pattern.compile("\\$[a-zA-Z_0-9]*\\$");

    // 不猜测服务器引号转义模式。标识符保留给函数及写入检查。
    static String code(String sql) {
        if (DOLLAR.matcher(sql).find()) throw new IllegalArgumentException("暂不支持美元引号");
        StringBuilder result = new StringBuilder(sql);
        char quote = 0;
        for (int i = 0; i < sql.length(); i++) {
            char c = sql.charAt(i);
            if (c == '\\' || (c == '\'' && quote != 0 && quote != '\''))
                throw new IllegalArgumentException("请改用标准 SQL 字符串");
            if (quote == '\'' || c == '\'') result.setCharAt(i, ' ');
            if (quote == 0 && (c == '\'' || c == '"' || c == 96)) quote = c;
            else if (c == quote) quote = 0;
        }
        if (quote != 0) throw new IllegalArgumentException("缺少结束引号");
        return result.toString();
    }
}
