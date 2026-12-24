package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.JsonNode;

import java.sql.*;
import java.util.*;

final class ReadScript {
    // 整个请求复用一个 JDBC 连接。先检查所有语句，任何错误都不返回部分结果。
    static Map<String, Object> run(Connection db, Target target, JsonNode input)
            throws SQLException {
        var sql = input.path("sql");
        var args = input.path("args");
        if (!sql.isArray()
                || sql.isEmpty()
                || sql.size() > 8
                || !args.isArray()
                || args.size() != sql.size())
            throw new IllegalArgumentException("请给每条语句提供一组参数，最多 8 条");
        List<String> queries = new ArrayList<>();
        for (var q : sql) queries.add(Queries.checkedSelect(q.asText()));
        List<Map<String, Object>> results = new ArrayList<>();
        db.setReadOnly(true);
        db.setAutoCommit(false);
        int step = 0;
        try {
            int size = 0;
            for (var q : queries) {
                var values = args.get(step++);
                if (!values.isArray() || values.size() > 128)
                    throw new IllegalArgumentException("参数必须为不超过 128 项的数组");
                try (var s = db.prepareStatement(q)) {
                    s.setQueryTimeout(12);
                    s.setMaxRows(501);
                    int n = 1;
                    for (var v : values) bind(s, n++, v);
                    try (var rs = s.executeQuery()) {
                        var data = Queries.read(db, target, q, rs);
                        data.remove("versions");
                        data.remove("fields");
                        data.remove("design");
                        size += TableEdit.JSON.writeValueAsBytes(data).length;
                        if (size > 2_000_000)
                            throw new IllegalArgumentException("结果总量超过 2 MB，请缩小范围");
                        results.add(data);
                    }
                }
            }
            db.rollback();
            return Map.of("results", results);
        } catch (Exception ex) {
            try {
                db.rollback();
            } catch (SQLException failure) {
                ex.addSuppressed(failure);
                throw new SQLException("只读会话回滚未确认", ex);
            }
            throw new IllegalArgumentException("第 " + step + " 条语句失败，请检查参数数量、类型、权限和查询范围", ex);
        } finally {
            if (!db.isClosed()) db.close();
        }
    }

    private static void bind(PreparedStatement s, int n, JsonNode value) throws SQLException {
        if (value.isNull()) s.setNull(n, Types.NULL);
        else if (value.isTextual()) s.setString(n, value.textValue());
        else if (value.isBoolean()) s.setBoolean(n, value.booleanValue());
        else if (value.isNumber()) s.setBigDecimal(n, value.decimalValue());
        else throw new IllegalArgumentException("仅支持标量参数");
    }
}
