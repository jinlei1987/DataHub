package dev.datahub.jdbc;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.*;
import java.util.jar.JarFile;
import java.util.zip.ZipEntry;

/** 检查时只解析归档文件，候选 JAR 不加入 JVM 类路径。 */
final class DriverInfo {
    private static final String SERVICE = "META-INF/services/java.sql.Driver";

    private static String read(JarFile jar, ZipEntry entry) throws IOException {
        if (entry == null) return "";
        try (var in = jar.getInputStream(entry)) {
            byte[] bytes = in.readNBytes(65537);
            if (bytes.length > 65536) throw new IOException();
            return new String(bytes, StandardCharsets.UTF_8);
        }
    }

    // Connector/J 将自己的原始文件名写入索引，复制到摘要目录后文件名会变化。
    private static boolean standaloneIndex(JarFile jar) throws IOException {
        var index = read(jar, jar.getEntry("META-INF/INDEX.LIST"));
        if (index.isEmpty()) return true;
        var jars = index.lines().filter(s -> s.endsWith(".jar")).toList();
        return jars.size() == 1
                && jars.get(0).matches("mysql-connector-j(?:ava)?-[0-9][0-9a-zA-Z._-]*[.]jar")
                && jar.getEntry("com/mysql/cj/jdbc/Driver.class") != null;
    }

    static Map<String, String> inspect(String path) {
        try (var jar = new JarFile(Path.of(path).toFile(), false)) {
            var manifest = read(jar, jar.getJarEntry("META-INF/MANIFEST.MF"));
            var attrs =
                    new java.util.jar.Manifest(
                                    new ByteArrayInputStream(
                                            manifest.getBytes(StandardCharsets.UTF_8)))
                            .getMainAttributes();
            if (!Objects.toString(attrs.getValue("Class-Path"), "").isBlank()
                    || !standaloneIndex(jar))
                throw new IllegalArgumentException("驱动声明了外部依赖，请选择独立 JDBC 驱动包");
            var providers =
                    read(jar, jar.getJarEntry(SERVICE))
                            .lines()
                            .map(s -> s.split("#", 2)[0].strip())
                            .filter(s -> !s.isBlank())
                            .distinct()
                            .toList();
            if (providers.isEmpty()) {
                providers =
                        List.of(
                                        "com.mysql.cj.jdbc.Driver",
                                        "com.mysql.jdbc.Driver",
                                        "org.postgresql.Driver",
                                        "dm.jdbc.driver.DmDriver",
                                        "com.kingbase8.Driver",
                                        "com.gbasedbt.jdbc.Driver",
                                        "com.gbase.jdbc.Driver",
                                        "com.gbase8c.Driver")
                                .stream()
                                .filter(c -> jar.getEntry(c.replace('.', '/') + ".class") != null)
                                .limit(1)
                                .toList();
            }
            if (providers.size() != 1) throw new IllegalArgumentException("请选择只包含一个 JDBC 驱动的 JAR");
            var driver = providers.get(0);
            if (!driver.matches("[a-zA-Z_$][a-zA-Z0-9_.$]{0,199}")
                    || jar.getEntry(driver.replace('.', '/') + ".class") == null)
                throw new IllegalArgumentException("找不到声明的 JDBC 驱动类");
            var name =
                    Objects.toString(
                            attrs.getValue("Implementation-Title"), attrs.getValue("Bundle-Name"));
            var version =
                    Objects.toString(
                            attrs.getValue("Implementation-Version"),
                            attrs.getValue("Bundle-Version"));
            if (name == null || name.isBlank() || name.equals("JDBC")) name = driver;
            if (version == null || version.isBlank()) version = "版本未声明";
            if (name.length() > 200
                    || version.length() > 100
                    || (name + version).chars().anyMatch(Character::isISOControl))
                throw new IllegalArgumentException("驱动清单格式无效");
            return Map.of("driverClass", driver, "version", version, "name", name);
        } catch (IOException | SecurityException ex) {
            throw new IllegalArgumentException("无法读取 JAR，请检查驱动包是否完整");
        }
    }
}
