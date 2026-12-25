package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnRules.*;

import java.sql.*;
import java.util.*;
import java.util.regex.Pattern;

/** 文件内只存声明式目录。恢复时只接受核验后的标识符、类型和默认值，不执行文件中的 SQL。 */
record BackupSchema(
        String name,
        List<Field> fields,
        List<Index> indexes,
        List<Reference> refs,
        String comment,
        String collation) {
    record Field(
            String name,
            String type,
            boolean nullable,
            String mode,
            String value,
            String comment,
            String collation,
            boolean onUpdate) {
        boolean binary() {
            return type.matches("(?:var)?binary.*|(?:tiny|medium|long)?blob|bytea");
        }
    }

    record Index(String name, String kind, List<String> keys) {}

    record Reference(
            String name,
            String parent,
            List<String> keys,
            List<String> targets,
            String updateRule,
            String deleteRule) {}

    private static final Pattern TYPE =
            Pattern.compile(
                    "(?:(?:tinyint|smallint|mediumint|int|integer|bigint|decimal|numeric|float|double|real|double"
                        + " precision)(?:\\(\\d{1,5}(?:,\\d{1,5})?\\))?(?: unsigned)?|(?:character"
                        + " varying|varchar|character|char|binary|varbinary)(?:\\(\\d{1,9}\\))?"
                        + "|(?:tiny|medium|long)?(?:text|blob)|bytea|uuid|jsonb?|boolean|date|(?:datetime|timestamp|time)(?:\\(\\d\\))?(?:"
                        + " with(?:out)? time zone)?)");
    private static final String COMPLEX = "含不支持的字段、分区、约束或索引，请改用原生备份";
    private static final Pattern TIME =
            Pattern.compile("(?i)now\\(\\)|current_(?:date|time|timestamp)(?:\\(\\d?\\))?");
    private static final Pattern LITERAL =
            Pattern.compile("'((?:[^']|'')*)'(?:::[a-z0-9 ]+)?", Pattern.DOTALL);
    private static final Set<String> RULES =
            Set.of("RESTRICT", "CASCADE", "NO ACTION", "SET NULL", "SET DEFAULT");

    static List<String> tables(Connection db, boolean mysql) throws SQLException {
        String sql =
                mysql
                        ? """
SELECT table_name FROM information_schema.tables
WHERE table_schema=database() AND table_type='BASE TABLE' ORDER BY table_name
"""
                        : """
SELECT n.nspname,c.relname FROM pg_catalog.pg_class c
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
WHERE c.relkind IN ('r','p','f') AND n.nspname !~ '^pg_' AND n.nspname<>'information_schema'
ORDER BY 1,2
""";
        var names = new ArrayList<String>();
        try (var statement = db.createStatement();
                var rs = statement.executeQuery(sql)) {
            while (rs.next()) {
                String name = rs.getString(1);
                if (!mysql) name += "." + rs.getString(2);
                names.add(name);
            }
        }
        return names;
    }

    private static List<List<String>> metadata(Connection db, Table t, String sql)
            throws SQLException {
        var rows = new ArrayList<List<String>>();
        try (var ps = db.prepareStatement(sql)) {
            ps.setString(1, t.schema());
            ps.setString(2, t.name());
            try (var rs = ps.executeQuery()) {
                while (rs.next()) {
                    var row = new ArrayList<String>();
                    for (int i = 1; i <= rs.getMetaData().getColumnCount(); i++)
                        row.add(rs.getString(i));
                    rows.add(row);
                }
            }
        }
        return rows;
    }

    static BackupSchema read(Connection db, Target target, String name) throws SQLException {
        Table t = Table.parse(target, name);
        var catalog = DesignCatalog.read(db, t);
        boolean my = t.mysql();
        var info =
                metadata(
                        db,
                        t,
                        my
                                ? """
SELECT column_name, column_default, lower(extra), collation_name
FROM information_schema.columns WHERE table_schema=? AND table_name=? ORDER BY ordinal_position
"""
                                : """
SELECT a.attname,pg_get_expr(d.adbin,d.adrelid),
    CASE WHEN a.attgenerated<>'' THEN 'generated' WHEN a.attidentity='a' THEN 'always'
    WHEN a.attidentity='d' THEN 'identity' ELSE '' END,
    CASE WHEN a.attcollation<>t.typcollation THEN 'custom' ELSE '' END
FROM pg_attribute a JOIN pg_class c ON c.oid=a.attrelid JOIN pg_namespace n ON n.oid=c.relnamespace
JOIN pg_type t ON t.oid=a.atttypid LEFT JOIN pg_attrdef d ON d.adrelid=c.oid AND d.adnum=a.attnum
WHERE n.nspname=? AND c.relname=? AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum
""");
        var cols = new ArrayList<Field>();
        require(info.size() == catalog.fields().size(), COMPLEX);
        for (int i = 0; i < info.size(); i++) {
            var f = catalog.fields().get(i);
            var row = info.get(i);
            String raw = row.get(1), extra = row.get(2), mode = "none", value = "";
            require(row.get(0).equals(f.name()) && TYPE.matcher(f.type()).matches(), COMPLEX);
            boolean update = extra.contains("on update current_timestamp");
            if (my) {
                require(
                        extra.replace("default_generated", "")
                                .replaceAll("on update current_timestamp(?:[(]\\d?[)])?", "")
                                .trim()
                                .matches("auto_increment|"),
                        COMPLEX);
                if (extra.equals("auto_increment")) mode = "auto";
                else if (raw != null) {
                    mode = extra.contains("default_generated") ? "time" : "literal";
                    value = raw;
                }
            } else {
                require(row.get(3).isEmpty() && !extra.equals("generated"), COMPLEX);
                if (!extra.isEmpty()) mode = extra;
                else if (raw != null) {
                    var literal = LITERAL.matcher(raw);
                    if (raw.matches("nextval[(]'[^']+'::regclass[)]")) {
                        var own =
                                metadata(
                                        db,
                                        t,
                                        "SELECT"
                                            + " pg_get_serial_sequence(quote_ident(?)||'.'||quote_ident(?),"
                                                + quote(f.name())
                                                + ")");
                        require(own.get(0).get(0) != null, COMPLEX);
                        mode = "serial";
                    } else if (TIME.matcher(raw).matches()) {
                        mode = "time";
                        value = raw;
                    } else if (literal.matches()) {
                        mode = "literal";
                        value = literal.group(1).replace("''", "'");
                    } else if (raw.matches("true|false|[+-]?[0-9]+(?:[.][0-9]+)?")) {
                        mode = "literal";
                        value = raw;
                    } else throw new IllegalArgumentException(COMPLEX);
                }
            }
            cols.add(
                    new Field(
                            f.name(),
                            f.type(),
                            f.nullable(),
                            mode,
                            value,
                            f.comment(),
                            row.get(3),
                            update));
        }
        if (!my)
            require(
                    metadata(
                                    db,
                                    t,
                                    """
SELECT 1 FROM pg_depend d JOIN pg_sequence s ON s.seqrelid=d.objid
JOIN pg_class c ON c.oid=d.refobjid JOIN pg_namespace n ON n.oid=c.relnamespace
WHERE n.nspname=? AND c.relname=? AND d.classid='pg_class'::regclass
AND d.refclassid='pg_class'::regclass AND d.deptype IN ('a','i')
AND (s.seqincrement<>1 OR s.seqstart<>1 OR s.seqcycle OR s.seqmin<>1 OR s.seqcache<>1
OR s.seqmax<>CASE s.seqtypid WHEN 'int2'::regtype THEN 32767 WHEN 'int4'::regtype THEN 2147483647
ELSE 9223372036854775807 END)
""")
                            .isEmpty(),
                    COMPLEX);
        if (!my)
            require(
                    metadata(
                                    db,
                                    t,
                                    """
SELECT 1 FROM pg_index i JOIN pg_class c ON c.oid=i.indrelid JOIN pg_namespace n ON n.oid=c.relnamespace
JOIN pg_class idx ON idx.oid=i.indexrelid JOIN pg_am am ON am.oid=idx.relam
WHERE n.nspname=? AND c.relname=? AND (i.indpred IS NOT NULL OR i.indexprs IS NOT NULL
OR i.indnatts<>i.indnkeyatts OR am.amname<>'btree' OR NOT i.indisvalid OR NOT i.indimmediate
OR EXISTS(SELECT 1 FROM unnest(i.indclass) op JOIN pg_opclass o ON o.oid=op WHERE NOT o.opcdefault)
OR pg_get_indexdef(i.indexrelid) LIKE '% COLLATE %'
OR EXISTS(SELECT 1 FROM unnest(i.indoption) o WHERE o<>0)
OR pg_get_indexdef(i.indexrelid) LIKE '%NULLS NOT DISTINCT%')
""")
                            .isEmpty(),
                    COMPLEX);
        var grouped = new LinkedHashMap<String, Index>();
        for (var row : catalog.indexes()) {
            String key = row.get(0);
            if (my)
                require(
                        row.get(4).equals("A")
                                && row.get(5).isEmpty()
                                && row.get(6).equals("BTREE")
                                && row.get(7).equals("YES")
                                && row.get(8).isEmpty(),
                        COMPLEX);
            var kind = row.get(1).equals("0") ? "uniqueIndex" : "index";
            for (var rule : catalog.constraints())
                if (rule.get(0).equals(key)) {
                    if (rule.get(1).equals("PRIMARY KEY")) kind = "primary";
                    if (rule.get(1).equals("UNIQUE")) kind = "unique";
                }
            grouped.putIfAbsent(key, new Index(key, kind, new ArrayList<>()));
            grouped.get(key).keys.add(row.get(3));
        }
        var refs = new LinkedHashMap<String, Reference>();
        for (var rule : catalog.constraints()) {
            if (rule.get(1).equals("PRIMARY KEY") || rule.get(1).equals("UNIQUE")) continue;
            require(
                    rule.get(1).equals("FOREIGN KEY") && (!my || rule.get(3).equals(t.schema())),
                    COMPLEX);
            require(
                    my
                            || (!rule.get(6).contains("DEFERRABLE")
                                    && !rule.get(6).contains("MATCH FULL")
                                    && rule.get(7).equals("t")),
                    COMPLEX);
            String key = rule.get(0);
            if (!refs.containsKey(key)) {
                var rules =
                        metadata(
                                db,
                                t,
                                my
                                        ? """
SELECT constraint_name,update_rule,delete_rule FROM information_schema.referential_constraints
WHERE constraint_schema=? AND table_name=?
"""
                                        : """
SELECT r.conname,r.confupdtype,r.confdeltype FROM pg_constraint r
JOIN pg_class c ON c.oid=r.conrelid JOIN pg_namespace n ON n.oid=c.relnamespace
WHERE n.nspname=? AND c.relname=? AND r.contype='f'
""");
                var pair =
                        rules.stream().filter(v -> v.get(0).equals(key)).findFirst().orElseThrow();
                refs.put(
                        key,
                        new Reference(
                                key,
                                my ? rule.get(4) : rule.get(3) + "." + rule.get(4),
                                new ArrayList<>(),
                                new ArrayList<>(),
                                rule(pair.get(1)),
                                rule(pair.get(2))));
            }
            refs.get(key).keys.add(rule.get(2));
            refs.get(key).targets.add(rule.get(5));
        }
        var table =
                metadata(
                                db,
                                t,
                                my
                                        ? "SELECT table_comment,table_collation FROM"
                                              + " information_schema.tables WHERE table_schema=?"
                                              + " AND table_name=?"
                                        : "SELECT obj_description(c.oid,'pg_class'),'' FROM"
                                              + " pg_class c JOIN pg_namespace n ON"
                                              + " n.oid=c.relnamespace WHERE n.nspname=? AND"
                                              + " c.relname=?")
                        .get(0);
        var schema =
                new BackupSchema(
                        name,
                        cols,
                        List.copyOf(grouped.values()),
                        List.copyOf(refs.values()),
                        table.get(0),
                        table.get(1));
        schema.ddl(target);
        return schema;
    }

    private static String rule(String code) {
        return switch (code) {
            case "a" -> "NO ACTION";
            case "r" -> "RESTRICT";
            case "c" -> "CASCADE";
            case "n" -> "SET NULL";
            case "d" -> "SET DEFAULT";
            default -> code;
        };
    }

    static String names(Table t, List<String> keys) {
        require(!keys.isEmpty(), COMPLEX);
        return String.join(",", keys.stream().map(t::quote).toList());
    }

    List<String> ddl(Target target) {
        Table t = Table.parse(target, name);
        boolean my = t.mysql();
        List<String> parts = new ArrayList<>(), statements = new ArrayList<>();
        require(!fields.isEmpty() && fields.size() <= 128, COMPLEX);
        for (var f : fields) {
            require(TYPE.matcher(f.type).matches(), COMPLEX);
            String type = f.type;
            if (f.mode.equals("serial"))
                type =
                        switch (type) {
                            case "integer" -> "serial";
                            case "bigint" -> "bigserial";
                            case "smallint" -> "smallserial";
                            default -> throw new IllegalArgumentException(COMPLEX);
                        };
            String column = t.quote(f.name) + " " + type;
            if (my && f.collation != null) column += " COLLATE " + t.quote(f.collation);
            column +=
                    switch (f.mode) {
                        case "auto" -> " AUTO_INCREMENT";
                        case "identity" -> " GENERATED BY DEFAULT AS IDENTITY";
                        case "always" -> " GENERATED ALWAYS AS IDENTITY";
                        case "literal" -> " DEFAULT " + quote(f.value);
                        case "time" -> {
                            require(TIME.matcher(f.value).matches(), COMPLEX);
                            yield " DEFAULT " + f.value;
                        }
                        case "none", "serial" -> "";
                        default -> throw new IllegalArgumentException(COMPLEX);
                    };
            if (f.onUpdate) {
                require(my && type.matches("(datetime|timestamp)([(][0-6][)])?"), COMPLEX);
                column += " ON UPDATE CURRENT_TIMESTAMP" + type.replaceAll("[a-z]", "");
            }
            if (!f.nullable) column += " NOT NULL";
            else if (my) column += " NULL";
            if (f.comment != null && !f.comment.isEmpty()) {
                if (my) column += " COMMENT " + quote(f.comment);
                else
                    statements.add(
                            "COMMENT ON COLUMN "
                                    + t.sqlName()
                                    + "."
                                    + t.quote(f.name)
                                    + " IS "
                                    + quote(f.comment));
            }
            parts.add(column);
        }
        for (var i : indexes) {
            String keys = " (" + names(t, i.keys) + ")";
            switch (i.kind) {
                case "primary", "unique" ->
                        parts.add(
                                "CONSTRAINT "
                                        + t.quote(i.name)
                                        + (i.kind.equals("primary") ? " PRIMARY KEY" : " UNIQUE")
                                        + keys);
                case "index", "uniqueIndex" ->
                        statements.add(
                                "CREATE "
                                        + (i.kind.equals("index") ? "" : "UNIQUE ")
                                        + "INDEX "
                                        + t.quote(i.name)
                                        + " ON "
                                        + t.sqlName()
                                        + keys);
                default -> throw new IllegalArgumentException(COMPLEX);
            }
        }
        String create = "CREATE TABLE " + t.sqlName() + " (" + String.join(",", parts) + ")";
        if (my)
            create += " ENGINE=InnoDB COLLATE=" + t.quote(collation) + " COMMENT=" + quote(comment);
        else if (comment != null)
            statements.add("COMMENT ON TABLE " + t.sqlName() + " IS " + quote(comment));
        statements.add(0, create);
        return statements;
    }

    List<String> foreignKeys(Target target) {
        Table t = Table.parse(target, name);
        List<String> sql = new ArrayList<>();
        for (var r : refs) {
            require(RULES.contains(r.updateRule) && RULES.contains(r.deleteRule), COMPLEX);
            sql.add(
                    "ALTER TABLE "
                            + t.sqlName()
                            + " ADD CONSTRAINT "
                            + t.quote(r.name)
                            + " FOREIGN KEY ("
                            + names(t, r.keys)
                            + ") REFERENCES "
                            + Table.parse(target, r.parent).sqlName()
                            + " ("
                            + names(t, r.targets)
                            + ") ON UPDATE "
                            + r.updateRule
                            + " ON DELETE "
                            + r.deleteRule);
        }
        return sql;
    }
}
