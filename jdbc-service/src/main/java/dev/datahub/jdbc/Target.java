package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.JsonNode;

import java.sql.Connection;
import java.sql.DriverManager;
import java.sql.SQLException;
import java.util.Properties;

record Target(
        String kind,
        String host,
        int port,
        String database,
        String server,
        String username,
        boolean tls,
        String schema) {
    static Target parse(JsonNode json) {
        return new Target(
                json.path("kind").asText(),
                json.path("host").asText(),
                json.path("port").asInt(),
                json.path("database").asText(),
                json.path("server").asText(),
                json.path("username").asText(),
                json.path("tls").asBoolean(),
                json.path("schema").asText());
    }

    String url() {
        if (!host.matches("[a-zA-Z0-9._-]{1,253}")
                || port < 1
                || port > 65535
                || !database.matches("[\\p{L}0-9_.$-]{0,128}")) {
            throw new IllegalArgumentException("请检查地址、端口和数据库名");
        }
        String endpoint = host + ":" + port + "/" + database;
        return switch (kind) {
            case "mysql" -> "jdbc:mysql://" + endpoint;
            case "postgres" -> "jdbc:postgresql://" + endpoint;
            case "dm" -> "jdbc:dm://" + host + ":" + port;
            case "kingbase" -> "jdbc:kingbase8://" + endpoint;
            case "gbase8a" -> "jdbc:gbase://" + endpoint;
            case "gbase8c" -> "jdbc:gbase8c://" + endpoint;
            case "gbase8s" -> {
                if (!server.matches("[A-Za-z0-9_-]{1,128}"))
                    throw new IllegalArgumentException("请填写 8s 实例名");
                yield "jdbc:gbasedbt-sqli://" + endpoint + ":GBASEDBTSERVER=" + server + ";";
            }
            default -> throw new IllegalArgumentException("未知 JDBC 驱动");
        };
    }

    Connection connect(String password) throws SQLException {
        return connect(password, false);
    }

    Connection connect(String password, boolean cursor) throws SQLException {
        var props = new Properties();
        props.setProperty("user", username);
        props.setProperty("password", password);
        if (kind.equals("mysql")) {
            if (cursor) props.setProperty("useCursorFetch", "true");
            props.setProperty("sslMode", tls ? "VERIFY_IDENTITY" : "PREFERRED");
            props.setProperty("connectTimeout", "5000");
            props.setProperty("socketTimeout", "18000");
            props.setProperty("allowLoadLocalInfile", "false");
        } else if (kind.equals("postgres")) {
            props.setProperty("sslmode", tls ? "verify-full" : "prefer");
            props.setProperty("connectTimeout", "5");
            props.setProperty("socketTimeout", "18");
        } else if (tls) {
            throw new IllegalArgumentException("此驱动尚未接入证书验证");
        }
        DriverManager.setLoginTimeout(6);
        Connection connection = DriverManager.getConnection(url(), props);
        if (kind.equals("postgres") && !schema.isEmpty()) {
            // 每次请求都新建 JDBC 连接，未限定对象名也必须使用该标签选定的模式。
            try (var ps =
                    connection.prepareStatement(
                            "SELECT pg_catalog.set_config('search_path',"
                                + " pg_catalog.quote_ident(nspname), false) FROM"
                                + " pg_catalog.pg_namespace WHERE nspname=? AND"
                                + " pg_catalog.has_schema_privilege(oid,'USAGE')")) {
                ps.setString(1, schema);
                try (var rs = ps.executeQuery()) {
                    if (!rs.next()) throw new IllegalArgumentException("模式不存在或无访问权限，请刷新目录");
                }
                if (!schema.equals(connection.getSchema()))
                    throw new IllegalArgumentException("无法切换到指定模式");
            } catch (SQLException | RuntimeException ex) {
                try {
                    connection.close();
                } catch (SQLException close) {
                    ex.addSuppressed(close);
                }
                throw ex;
            }
        }
        return connection;
    }
}
