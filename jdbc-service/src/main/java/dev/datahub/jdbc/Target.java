package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.JsonNode;
import java.sql.Connection;
import java.sql.DriverManager;
import java.sql.SQLException;
import java.util.Properties;

record Target(String kind, String host, int port, String database, String server, String username, boolean tls) {
    static Target parse(JsonNode json) {
        return new Target(json.path("kind").asText(), json.path("host").asText(), json.path("port").asInt(),
            json.path("database").asText(), json.path("server").asText(), json.path("username").asText(),
            json.path("tls").asBoolean());
    }

    String url() {
        if (!host.matches("[a-zA-Z0-9._-]{1,253}") || port < 1 || port > 65535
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
                if (!server.matches("[A-Za-z0-9_-]{1,128}")) throw new IllegalArgumentException("请填写 8s 实例名");
                yield "jdbc:gbasedbt-sqli://" + endpoint + ":GBASEDBTSERVER=" + server + ";";
            }
            default -> throw new IllegalArgumentException("未知 JDBC 驱动");
        };
    }

    Connection connect(String password) throws SQLException {
        var props = new Properties();
        props.setProperty("user", username);
        props.setProperty("password", password);
        if (kind.equals("mysql")) {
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
        return DriverManager.getConnection(url(), props);
    }
}
