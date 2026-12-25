package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.*;

import java.sql.*;
import java.util.*;

public final class Bridge {
    private static final ObjectMapper JSON = new ObjectMapper();

    public static void main(String[] args) throws Exception {
        var output = System.out;
        // 部分厂商驱动会写标准输出，隔离后只允许一个 JSON 响应。
        System.setOut(new java.io.PrintStream(java.io.OutputStream.nullOutputStream()));
        Map<String, Object> response;
        try {
            var request = JSON.readTree(System.in);
            response = execute(request);
        } catch (SQLException ex) {
            String state = Objects.toString(ex.getSQLState(), "");
            String reason =
                    switch (state.length() >= 2 ? state.substring(0, 2) : "") {
                        case "23" -> "目标表存在主键、唯一性或约束冲突，整批已回滚";
                        case "22" -> "字段值无法无损转换或超出范围，整批已回滚";
                        case "28" -> "认证失败，请检查账号与密码";
                        case "42" -> "语法、对象名或访问权限错误";
                        case "08" -> "连接中断，请检查地址、端口和 TLS";
                        case "3D" -> "数据库不存在";
                        default -> "数据库请求失败，请检查连接参数、驱动或 SQL";
                    };
            if (state.equals("08007")) reason = "提交状态未知，请核对目标表，勿直接重试";
            response = Map.of("error", reason + " [" + state + "/" + ex.getErrorCode() + "]");
        } catch (IllegalArgumentException ex) {
            response = Map.of("error", Objects.toString(ex.getMessage(), "参数错误"));
        } catch (Exception | LinkageError ex) {
            response = Map.of("error", "驱动加载或响应解析失败");
        }
        output.write(JSON.writeValueAsBytes(response));
        output.flush();
    }

    static Map<String, Object> execute(JsonNode request) throws SQLException, java.io.IOException {
        String action = request.path("action").asText();
        if (action.equals("inspect"))
            return new java.util.HashMap<>(DriverInfo.inspect(request.path("file").asText()));
        var target = Target.parse(request.get("profile"));
        // 只在信任确认之后，由后端提供已核对摘要的驱动类名，兼容没有 SPI 的旧包。
        if (request.hasNonNull("driverClass")) {
            try {
                Class.forName(request.get("driverClass").asText());
            } catch (ClassNotFoundException ex) {
                throw new IllegalArgumentException("找不到已选驱动类");
            }
        }
        if (action.equals("driver"))
            return Map.of("driver", DriverManager.getDriver(target.url()).getClass().getName());
        if (action.equals("query")) Queries.checkedSelect(request.path("text").asText());
        try (var conn = target.connect(request.path("password").asText())) {
            return switch (action) {
                case "transfer_read", "transfer_verify", "transfer_check", "transfer_apply" ->
                        Transfer.execute(conn, target, request);
                case "edit_preview", "edit_apply", "edit_restore" ->
                        TableEdit.execute(conn, target, request);
                case "test" -> Map.of("version", conn.getMetaData().getDatabaseProductVersion());
                case "diagnostic", "estimate" ->
                        Diagnostics.read(conn, target, action, request.path("text").asText());
                case "catalog" -> Queries.catalog(conn, target);
                case "describe" ->
                        ColumnInfo.structure(conn, target, request.path("text").asText());
                case "script" ->
                        ReadScript.run(
                                conn,
                                target,
                                JSON.reader()
                                        .with(DeserializationFeature.USE_BIG_DECIMAL_FOR_FLOATS)
                                        .readTree(request.path("text").asText()));
                case "browse" ->
                        Browse.page(
                                conn,
                                target,
                                TableEdit.JSON.readTree(request.path("text").asText()));
                case "metadata" -> Browse.metadata(conn, target, request.path("text").asText());
                case "query" -> Queries.select(conn, target, request.path("text").asText());
                default -> throw new IllegalArgumentException("未知操作");
            };
        }
    }
}
