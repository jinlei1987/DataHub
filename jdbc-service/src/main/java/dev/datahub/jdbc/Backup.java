package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnRules.*;

import com.fasterxml.jackson.databind.*;

import java.io.*;
import java.nio.file.*;
import java.sql.*;
import java.util.*;

/** 一次任务一个进程。stdout 仅发送进度和摘要，不输出原始异常或记录。 */
public final class Backup {
    static final ObjectMapper JSON =
            new ObjectMapper().enable(DeserializationFeature.FAIL_ON_TRAILING_TOKENS);
    private static final PrintStream OUT = System.out;

    record Manifest(
            int version,
            String kind,
            String database,
            String mode,
            long created,
            List<BackupSchema> tables) {}

    record Summary(Manifest header, String digest, long rows) {
        Object result() {
            return Map.of(
                    "database",
                    header.database,
                    "mode",
                    header.mode,
                    "created",
                    header.created,
                    "tables",
                    header.tables.stream().map(BackupSchema::name).toList(),
                    "digest",
                    digest,
                    "rows",
                    rows);
        }
    }

    private final JsonNode request;
    private final Target target;
    private final boolean mysql;
    private final Path path;
    private final String pass;
    private long rows;
    private String problem = "未能连接数据库，请检查驱动、账号及网络";
    private boolean writing;

    private Backup(JsonNode request) {
        this.request = request;
        target = Target.parse(request.path("profile"));
        mysql = target.kind().equals("mysql");
        path = Path.of(request.path("path").asText());
        pass = request.path("passphrase").asText();
    }

    public static void main(String[] args) {
        System.setOut(new PrintStream(OutputStream.nullOutputStream()));
        Backup task = null;
        try {
            var line = new ByteArrayOutputStream();
            for (int c; (c = System.in.read()) != -1 && c != '\n'; ) line.write(c);
            task = new Backup(JSON.readTree(line.toByteArray()));
            emit(Map.of("result", task.run()));
        } catch (Exception ex) {
            String reason = task == null ? "备份请求无效" : task.problem;
            if (task != null && task.writing) reason += "。写入已中断，请核对目标，已建对象不会自动删除";
            emit(Map.of("error", reason));
        }
    }

    private static void emit(Object value) {
        try {
            OUT.println(JSON.writeValueAsString(value));
            OUT.flush();
        } catch (IOException ex) {
            throw new IllegalStateException();
        }
    }

    private void progress(String phase, int done, int total) {
        emit(Map.of("phase", phase, "done", done, "total", total, "rows", rows));
    }

    private Object run() throws Exception {
        String action = request.path("action").asText();
        if (action.equals("native") || action.equals("extract") || action.equals("inspect")) {
            problem = "请检查原生工具输出格式、备份口令和磁盘空间";
            return NativeArchive.process(action, path, pass, request);
        }
        String driver = request.path("driverClass").asText();
        if (!driver.isEmpty()) Class.forName(driver);
        try (Connection db = target.connect(request.path("password").asText());
                Statement st = db.createStatement()) {
            if (mysql) {
                st.execute(
                        "SET SESSION"
                            + " sql_mode='STRICT_ALL_TABLES,NO_BACKSLASH_ESCAPES,NO_AUTO_VALUE_ON_ZERO'");
                st.execute("SET time_zone='+00:00'");
                st.execute("SET innodb_lock_wait_timeout=10");
            } else {
                st.execute("SET search_path=pg_catalog");
                st.execute("SET standard_conforming_strings=on");
                st.execute("SET TIME ZONE 'UTC'");
                st.execute("SET lock_timeout='10s'");
            }
            if (action.equals("list")) return Map.of("tables", BackupSchema.tables(db, mysql));
            if (action.equals("backup")) {
                db.setReadOnly(true);
                db.setTransactionIsolation(Connection.TRANSACTION_REPEATABLE_READ);
                db.setAutoCommit(false);
                return save(db);
            }
            Summary checked = consume(null, null);
            if (action.equals("preview")) {
                checkTarget(db, checked.header, false);
                return checked.result();
            }
            require(
                    action.equals("restore")
                            && checked.digest.equals(request.path("digest").asText()),
                    "文件已变化");
            db.setTransactionIsolation(
                    mysql
                            ? Connection.TRANSACTION_REPEATABLE_READ
                            : Connection.TRANSACTION_READ_COMMITTED);
            db.setAutoCommit(false);
            try {
                checkTarget(db, checked.header, true);
                var restored = consume(db, checked);
                require(restored.equals(checked), "文件已变化");
                db.commit();
                return restored.result();
            } catch (Exception ex) {
                db.rollback();
                throw ex;
            }
        }
    }

    private boolean schemaExists(Connection db, String name) throws SQLException {
        try (var ps = db.prepareStatement("SELECT 1 FROM pg_namespace WHERE nspname=?")) {
            ps.setString(1, name);
            try (var rs = ps.executeQuery()) {
                return rs.next();
            }
        }
    }

    private void checkTarget(Connection db, Manifest h, boolean apply) throws Exception {
        boolean data = h.mode.equals("data");
        problem = data ? "仅数据恢复要求同名、结构一致的空表" : "请先选择没有用户表和视图的空数据库";
        try (var st = db.createStatement()) {
            if (!data) {
                String sql =
                        mysql
                                ? "SELECT 1 FROM information_schema.tables WHERE"
                                      + " table_schema=database() LIMIT 1"
                                : "SELECT 1 FROM pg_class c JOIN pg_namespace n ON"
                                      + " n.oid=c.relnamespace WHERE n.nspname !~ '^pg_' AND"
                                      + " n.nspname<>'information_schema' AND c.relkind IN"
                                      + " ('r','p','f','v','m','S') LIMIT 1";
                try (var rs = st.executeQuery(sql)) {
                    require(!rs.next(), problem);
                }
                if (!apply) return;
                writing = true;
                problem = "建表失败，请检查权限、字符集和版本兼容性";
                var schemas = new HashSet<String>();
                for (var s : h.tables) {
                    Table t = Table.parse(target, s.name());
                    if (!mysql && schemas.add(t.schema()) && !schemaExists(db, t.schema()))
                        st.execute("CREATE SCHEMA IF NOT EXISTS " + t.quote(t.schema()));
                    for (String ddl : s.ddl(target)) st.execute(ddl);
                }
                for (var s : h.tables) for (String ddl : s.foreignKeys(target)) st.execute(ddl);
            }
            for (var s : h.tables) {
                Table t = Table.parse(target, s.name());
                // 先核实对象类型，避免在预览阶段误读同名视图。
                t.verify(db, true);
                if (apply && !mysql)
                    st.execute("LOCK TABLE " + t.sqlName() + " IN ACCESS EXCLUSIVE MODE");
                try (var rs =
                        st.executeQuery(
                                "SELECT 1 FROM "
                                        + t.sqlName()
                                        + " LIMIT 1"
                                        + (apply && mysql ? " FOR UPDATE" : ""))) {
                    require(!rs.next(), problem);
                }
                require(BackupSchema.read(db, target, s.name()).equals(s), problem);
            }
            writing = apply;
        }
    }

    private void validate(Manifest h) {
        require(
                h.version == 1
                        && h.kind.equals(target.kind())
                        && Set.of("both", "data", "schema").contains(h.mode)
                        && !h.tables.isEmpty(),
                "不支持的备份");
        Set<String> seen = new HashSet<>();
        for (var s : h.tables) {
            s.ddl(target);
            s.foreignKeys(target);
            for (var r : s.refs()) require(seen.contains(r.parent()), "缺少依赖表");
            require(seen.add(s.name()), "表重复");
        }
    }

    private Object save(Connection db) throws Exception {
        problem = "无法读取普通表，请检查库名、权限和选表范围";
        var all = BackupSchema.tables(db, mysql);
        var selected = new LinkedHashSet<String>();
        request.path("tables").forEach(n -> selected.add(n.asText()));
        if (selected.isEmpty()) selected.addAll(all);
        require(all.containsAll(selected) && !selected.isEmpty(), problem);
        problem = "存在不支持的表定义、复杂索引、触发器或约束，请缩小范围或使用原生导出";
        var pending = new LinkedHashMap<String, BackupSchema>();
        for (String name : selected) {
            progress("读取结构", pending.size(), selected.size());
            pending.put(name, BackupSchema.read(db, target, name));
        }
        problem = "请同时选择外键依赖的父表。循环或自引用外键请使用原生导出";
        List<BackupSchema> tables = new ArrayList<>();
        while (!pending.isEmpty()) {
            var s =
                    pending.values().stream()
                            .filter(
                                    v ->
                                            v.refs().stream()
                                                    .allMatch(
                                                            r -> !pending.containsKey(r.parent())))
                            .findFirst()
                            .orElseThrow();
            pending.remove(s.name());
            tables.add(s);
        }
        var h =
                new Manifest(
                        1,
                        target.kind(),
                        target.database(),
                        request.path("mode").asText(),
                        System.currentTimeMillis(),
                        tables);
        validate(h);
        problem = "备份未完成，请检查读取权限、磁盘空间和单条记录大小（上限 16 MiB）";
        try (var file = new BackupFile(path, pass, true)) {
            file.put(JSON.writeValueAsBytes(h));
            int n = 0;
            for (var s : tables) {
                progress("加密备份", n++, tables.size());
                if (!h.mode.equals("schema")) writeRows(db, file, s, n, tables.size());
                file.put(new byte[] {0});
            }
            file.put(new byte[0]);
        }
        return new Summary(h, "", rows).result();
    }

    private String columns(BackupSchema s, Table t) {
        return BackupSchema.names(t, s.fields().stream().map(BackupSchema.Field::name).toList());
    }

    private void writeRows(Connection db, BackupFile file, BackupSchema s, int n, int total)
            throws Exception {
        Table t = Table.parse(target, s.name());
        try (var ps =
                db.prepareStatement(
                        "SELECT " + columns(s, t) + " FROM " + t.sqlName(),
                        ResultSet.TYPE_FORWARD_ONLY,
                        ResultSet.CONCUR_READ_ONLY)) {
            ps.setFetchSize(mysql ? Integer.MIN_VALUE : 512);
            try (var rs = ps.executeQuery()) {
                var batch = new ArrayList<String[]>();
                long size = 0;
                while (rs.next()) {
                    String[] row = new String[s.fields().size()];
                    for (int i = 0; i < row.length; i++) {
                        if (s.fields().get(i).binary()) {
                            byte[] b = rs.getBytes(i + 1);
                            if (b != null) row[i] = Base64.getEncoder().encodeToString(b);
                        } else row[i] = rs.getString(i + 1);
                        if (row[i] != null) size += row[i].length();
                    }
                    batch.add(row);
                    if (++rows % 2000 == 0) progress("加密备份", n - 1, total);
                    if (size >= 262144 || batch.size() >= 250) {
                        file.put(JSON.writeValueAsBytes(batch));
                        batch.clear();
                        size = 0;
                    }
                }
                if (!batch.isEmpty()) file.put(JSON.writeValueAsBytes(batch));
            }
        }
    }

    private Summary consume(Connection db, Summary expected) throws Exception {
        rows = 0;
        problem = db == null ? "请检查备份口令、数据库类型和文件完整性" : "恢复失败，请检查权限、约束和文件完整性";
        try (var file = new BackupFile(path, pass, false)) {
            var h = JSON.readValue(file.next(), Manifest.class);
            validate(h);
            if (expected != null) require(expected.header.equals(h), problem);
            int done = 0;
            String phase = db == null ? "校验文件" : "恢复数据";
            for (var s : h.tables) {
                progress(phase, done, h.tables.size());
                Table t = Table.parse(target, s.name());
                String override =
                        s.fields().stream().anyMatch(f -> f.mode().equals("always"))
                                ? " OVERRIDING SYSTEM VALUE"
                                : "";
                String sql =
                        "INSERT INTO "
                                + t.sqlName()
                                + " ("
                                + columns(s, t)
                                + ")"
                                + override
                                + " VALUES ("
                                + String.join(",", Collections.nCopies(s.fields().size(), "?"))
                                + ")";
                long start = rows;
                try (var ps =
                        db == null || h.mode.equals("schema") ? null : db.prepareStatement(sql)) {
                    while (true) {
                        byte[] data = file.next();
                        if (data.length == 1 && data[0] == 0) break;
                        require(!h.mode.equals("schema"), problem);
                        var batch = JSON.readValue(data, String[][].class);
                        require(batch.length > 0 && batch.length <= 250, problem);
                        for (var row : batch) {
                            require(row.length == s.fields().size(), problem);
                            for (int i = 0; i < row.length; i++) {
                                String v = row[i];
                                if (s.fields().get(i).binary()) {
                                    byte[] bytes = v == null ? null : Base64.getDecoder().decode(v);
                                    if (ps != null) ps.setBytes(i + 1, bytes);
                                } else if (ps != null) {
                                    if (mysql) ps.setString(i + 1, v);
                                    else ps.setObject(i + 1, v, Types.OTHER);
                                }
                            }
                            if (ps != null) ps.addBatch();
                            if (++rows % 2000 == 0) progress(phase, done, h.tables.size());
                        }
                        if (ps != null) {
                            for (int count : ps.executeBatch())
                                require(count == 1 || count == Statement.SUCCESS_NO_INFO, problem);
                            require(ps.getWarnings() == null, problem);
                        }
                    }
                }
                if (db != null && rows > start) verify(db, t, s, rows - start);
                done++;
            }
            return new Summary(h, file.finish(), rows);
        }
    }

    private void verify(Connection db, Table t, BackupSchema s, long expected) throws SQLException {
        try (var st = db.createStatement()) {
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM " + t.sqlName())) {
                require(rs.next() && rs.getLong(1) == expected, problem);
            }
            if (mysql) return;
            for (var f : s.fields())
                if (Set.of("identity", "always", "serial").contains(f.mode())) {
                    String sequence =
                            "pg_get_serial_sequence("
                                    + quote(t.sqlName())
                                    + ","
                                    + quote(f.name())
                                    + ")";
                    String sql =
                            "SELECT n.nspname,c.relname,COALESCE((SELECT max("
                                    + t.quote(f.name())
                                    + ") FROM "
                                    + t.sqlName()
                                    + "),0),p.seqincrement,p.seqstart FROM pg_class c JOIN"
                                    + " pg_namespace n ON n.oid=c.relnamespace JOIN pg_sequence p"
                                    + " ON p.seqrelid=c.oid WHERE c.oid="
                                    + sequence
                                    + "::regclass";
                    String restart;
                    try (var rs = st.executeQuery(sql)) {
                        require(rs.next() && rs.getLong(4) == 1 && rs.getLong(5) == 1, problem);
                        restart =
                                "ALTER SEQUENCE "
                                        + t.quote(rs.getString(1))
                                        + "."
                                        + t.quote(rs.getString(2))
                                        + " RESTART WITH "
                                        + Math.addExact(Math.max(0, rs.getLong(3)), 1);
                    }
                    st.execute(restart);
                }
        }
    }
}
