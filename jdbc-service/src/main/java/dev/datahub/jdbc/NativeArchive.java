package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnRules.require;

import com.fasterxml.jackson.databind.JsonNode;

import java.io.*;
import java.nio.file.*;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.*;

/** 原生导出仅封装、核验和解密，不将任意 SQL 交给 JDBC 执行。 */
final class NativeArchive {
    record Header(int version, String format, long created) {}

    private static OutputStream destination(Path path) throws IOException {
        if (FileSystems.getDefault().supportedFileAttributeViews().contains("posix"))
            Files.createFile(
                    path,
                    PosixFilePermissions.asFileAttribute(
                            PosixFilePermissions.fromString("rw-------")));
        else Files.createFile(path);
        return Files.newOutputStream(path, StandardOpenOption.WRITE, LinkOption.NOFOLLOW_LINKS);
    }

    static Object process(String action, Path path, String pass, JsonNode req) throws Exception {
        boolean save = action.equals("native");
        long size = 0;
        String digest = "";
        Header h;
        try (var file = new BackupFile(path, pass, save)) {
            if (save) {
                h = new Header(1, req.path("format").asText(), System.currentTimeMillis());
                file.put(Backup.JSON.writeValueAsBytes(h));
                while (true) {
                    byte[] data = System.in.readNBytes(262144);
                    if (data.length == 0) break;
                    if (size == 0) {
                        var magic = h.format.equals("dump") ? "PGDMP" : "-- MySQL dump";
                        require(
                                new String(
                                                data,
                                                0,
                                                Math.min(data.length, magic.length()),
                                                java.nio.charset.StandardCharsets.US_ASCII)
                                        .equals(magic),
                                "原生文件头无效");
                    }
                    size += data.length;
                    file.put(java.util.Arrays.copyOf(data, data.length + 1));
                }
                file.put(new byte[] {0});
                file.put(new byte[0]);
            } else {
                h = Backup.JSON.readValue(file.next(), Header.class);
                require(h.version == 1 && Set.of("sql", "dump").contains(h.format), "原生文件不匹配");
                try (var out =
                        action.equals("extract")
                                ? destination(Path.of(req.path("output").asText()))
                                : OutputStream.nullOutputStream()) {
                    while (true) {
                        byte[] data = file.next();
                        if (data.length == 1 && data[0] == 0) break;
                        require(data.length > 1 && data[data.length - 1] == 0, "原生文件不完整");
                        size += data.length - 1;
                        out.write(data, 0, data.length - 1);
                    }
                }
                digest = file.finish();
                if (action.equals("extract"))
                    require(digest.equals(req.path("digest").asText()), "文件已变化");
            }
        }
        require(size > 0, "原生文件为空");
        return Map.of("format", h.format, "bytes", size, "created", h.created, "digest", digest);
    }
}
