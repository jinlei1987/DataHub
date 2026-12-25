package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnRules.require;

import java.sql.*;
import java.util.*;
import java.util.regex.*;

/** 只允许可核对影响范围的单表语句。字符串先词法隔离，拒绝拼接的脚本和注释。 */
record WriteStatement(
        String verb, Table table, String condition, boolean ddl, int inserts, String qualified) {
    private static final String ID =
            "(?:[\\p{L}_][\\p{L}0-9_$]*|`[\\p{L}0-9_$]+`|\"[\\p{L}0-9_$]+\")";
    private static final String NAME = "(" + ID + "(?:\\." + ID + ")?)";
    private static final String VALUE =
            "(?:'[^']*+(?:''[^']*+)*+'|[+-]?[0-9]+(?:[.][0-9]+)?|true|false|null)";
    private static final String TEST =
            ID
                    + "\\s*(?:(?:=|<>|!=|>=|<=|>|<)\\s*"
                    + VALUE
                    + "|is\\s+(?:not\\s+)?null|in\\s*\\("
                    + list(VALUE)
                    + "\\))";
    private static final String WHERE =
            "\\s+where\\s+(" + TEST + "(?:\\s+(?:and|or)\\s+" + TEST + ")*+)";
    private static final String TYPE =
            "(?:bigint|integer|int|smallint|text|date|timestamp|boolean|varchar\\([0-9]{1,5}\\)|decimal\\([0-9]{1,2},[0-9]{1,2}\\))";
    private static final String COLUMN =
            ID + "\\s+" + TYPE + "(?:\\s+(?:not\\s+null|null|primary\\s+key|unique))?";

    private static String list(String item) {
        return "\\s*" + item + "(?:\\s*,\\s*" + item + ")*+\\s*";
    }

    private static final Map<String, String> TYPES =
            Map.of(
                    "UPDATE",
                            "update\\s+"
                                    + NAME
                                    + "\\s+set"
                                    + "\\s+"
                                    + list(ID + "\\s*=\\s*" + VALUE)
                                    + WHERE,
                    "DELETE", "delete\\s+from\\s+" + NAME + WHERE,
                    "INSERT",
                            "insert\\s+into\\s+"
                                    + NAME
                                    + "\\s*\\("
                                    + list(ID)
                                    + "\\)\\s*values\\s*("
                                    + list("\\(" + list(VALUE) + "\\)")
                                    + ")",
                    "CREATE TABLE", "create\\s+table\\s+" + NAME + "\\s*\\(" + list(COLUMN) + "\\)",
                    "CREATE INDEX",
                            "create\\s+(?:unique\\s+)?index\\s+"
                                    + ID
                                    + "\\s+on\\s+"
                                    + NAME
                                    + "\\s*\\("
                                    + list(ID)
                                    + "\\)",
                    "ALTER TABLE",
                            "alter\\s+table\\s+" + NAME + "\\s+add\\s+(?:column\\s+)?" + COLUMN);

    static WriteStatement parse(Target target, String sql, Connection db) throws SQLException {
        String code = SqlGuard.code(sql);
        require(!code.matches("(?s).*(?:;|--|/[*]|#).*"), "每次只执行一条不带注释的语句");
        for (var e : TYPES.entrySet()) {
            var m = Pattern.compile(e.getValue(), Pattern.CASE_INSENSITIVE).matcher(sql);
            if (!m.matches()) continue;
            String verb = e.getKey();
            var parts = m.group(1).split("\\.");
            for (int i = 0; i < parts.length; i++) {
                if (target.kind().equals("postgres") && !parts[i].startsWith("\""))
                    parts[i] = parts[i].toLowerCase(Locale.ROOT);
                parts[i] = parts[i].replace("`", "").replace("\"", "");
            }
            String name = String.join(".", parts);
            if (parts.length == 1 && target.kind().equals("postgres")) {
                var schema = db.getSchema();
                require(schema != null && !schema.contains("."), "请先选择 Schema");
                name = schema + "." + name;
            }
            var t = Table.parse(target, name);
            require(!code.contains(t.mysql() ? "\"" : "`"), "标识符引号不符合当前数据库");
            boolean insert = verb.equals("INSERT");
            boolean ddl = verb.contains(" ");
            int count =
                    insert
                            ? (int) SqlGuard.code(m.group(2)).chars().filter(c -> c == '(').count()
                            : 0;
            return new WriteStatement(
                    verb,
                    t,
                    ddl || insert ? "" : m.group(2),
                    ddl,
                    count,
                    sql.substring(0, m.start(1)) + t.sqlName() + sql.substring(m.end(1)));
        }
        throw new IllegalArgumentException(
                "支持指定列 INSERT、带 WHERE 的单表 UPDATE 或 DELETE，以及简单建表、建索引、加列。请使用常量条件");
    }

    List<String> versions(Connection db, boolean lock) throws SQLException {
        if (verb.equals("CREATE TABLE")) {
            require(!DesignCatalog.exists(db, table), "目标表已存在");
            return List.of();
        }
        table.verify(db, true);
        if (ddl) return List.of();
        if (inserts > 0) return Collections.nCopies(inserts, "");
        var fields = ColumnInfo.describe(db, table);
        require(fields.stream().anyMatch(ColumnInfo::primary), "更新或删除需要主键");

        if (verb.equals("DELETE") || verb.equals("UPDATE")) {
            for (var key : fields)
                if (key.primary()) {
                    try (var refs =
                            db.getMetaData()
                                    .getExportedKeys(
                                            table.mysql() ? table.schema() : db.getCatalog(),
                                            table.mysql() ? null : table.schema(),
                                            table.name())) {
                        while (refs.next()) {
                            int rule =
                                    refs.getInt(
                                            verb.equals("DELETE") ? "DELETE_RULE" : "UPDATE_RULE");
                            require(
                                    rule == DatabaseMetaData.importedKeyRestrict
                                            || rule == DatabaseMetaData.importedKeyNoAction,
                                    "存在级联约束，请先检查关联表");
                        }
                    }
                    break;
                }
        }
        var hashes = new ArrayList<String>();
        try (var st = db.createStatement()) {
            st.setQueryTimeout(12);
            st.setMaxRows(10001);
            try (var rows =
                    st.executeQuery(
                            "SELECT * FROM "
                                    + table.sqlName()
                                    + " WHERE "
                                    + condition
                                    + " LIMIT 10001"
                                    + (lock ? " FOR UPDATE" : ""))) {
                while (rows.next()) {
                    require(hashes.size() < 10000, "影响超过一万行，请缩小条件");
                    var values = new ArrayList<String>();
                    for (int i = 1; i <= rows.getMetaData().getColumnCount(); i++) {
                        byte[] value = rows.getBytes(i);
                        values.add(
                                value == null ? null : Base64.getEncoder().encodeToString(value));
                    }
                    hashes.add(TableEdit.version(values));
                }
            }
        }
        Collections.sort(hashes);
        return hashes;
    }
}
