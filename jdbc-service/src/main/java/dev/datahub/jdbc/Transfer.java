package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.math.BigDecimal;
import java.sql.*;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.util.*;
import java.util.stream.Collectors;

/** 仅对明确选定的基础表做 JDBC 搬运。预检数据留在本机服务内，不经过结果预览或剪贴板。 */
final class Transfer {
    private static final int MAX_ROWS = 10_000;
    private static final int MAX_CELLS = 200_000;
    private static final int MAX_CHARS = 4_000_000;
    private static final ObjectMapper JSON = new ObjectMapper();
    private record Column(String name, String family, String type, int size, int scale) {}
    static Map<String,Object> execute(Connection db, Target target, JsonNode req) throws SQLException {
        var tab = Table.parse(target, req.path("table").asText());
        String action = req.path("action").asText();
        boolean read = action.equals("transfer_read");
        if (read) db.setReadOnly(true);
        if (action.equals("transfer_apply")) return apply(db, tab, req);
        tab.verify(db, !read);
        var fields = columns(db, tab);
        if (read) return read(db, tab, fields);
        return Map.of("mapping", match(fields, req.path("columns")));
    }

    private static List<Column> match(List<Column> fields, JsonNode source) {
        List<Column> mapping = new ArrayList<>();
        for (JsonNode src : source) {
            var match = fields.stream().filter(c -> c.name.equals(src.path("name").asText())).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("目标表缺少同名字段，未执行传输"));
            if (!match.family.equals(src.path("family").asText()))
                throw new IllegalArgumentException("同名字段类型不兼容，请检查目标表");
            mapping.add(match);
        }
        if (mapping.isEmpty() || fields.size() != mapping.size())
            throw new IllegalArgumentException("请使用字段一一对应的表，字段顺序可以不同");
        return mapping;
    }

    private static Map<String,Object> apply(Connection db, Table tab, JsonNode req) throws SQLException {
        db.setAutoCommit(false);
        try {
            // 事务内先访问目标表，避免检查后到写入之间被并发 DDL 替换。
            var mapping = match(columns(db, tab), req.path("columns"));
            tab.verify(db, true);
            if (!JSON.valueToTree(mapping).equals(req.path("mapping")))
                throw new IllegalArgumentException("目标表已变化，请重新预检");
            var result = insert(db, tab, mapping, req.path("rows"));
            db.commit();
            return result;
        } catch (Exception ex) {
            try { db.rollback(); }
            catch (SQLException rollback) { throw new SQLException("unknown","08007",rollback); }
            if (ex instanceof SQLException sql) throw sql;
            if (ex instanceof IllegalArgumentException invalid && !(ex instanceof NumberFormatException)) throw invalid;
            throw new SQLException("conversion","22000",ex);
        }

    }

    private static List<Column> columns(Connection db, Table table) throws SQLException {
        var fields=new ArrayList<Column>();
        try (var ps=db.prepareStatement("SELECT * FROM "+table.sqlName()+" WHERE 1=0")) {
            ps.setQueryTimeout(8);
            try (var rs=ps.executeQuery()) {
                var md=rs.getMetaData();
                if(md.getColumnCount()>128) throw new IllegalArgumentException("传输限制为 128 列");
                for(int i=1;i<=md.getColumnCount();i++){
                    String name=md.getColumnName(i);
                    table.quote(name);
                    String family=switch(md.getColumnType(i)){
                        case Types.TINYINT, Types.SMALLINT, Types.INTEGER, Types.BIGINT, Types.DECIMAL, Types.NUMERIC -> "number";
                        case Types.VARCHAR, Types.NVARCHAR, Types.LONGVARCHAR, Types.CHAR -> "text";
                        case Types.DATE -> "date";
                        case Types.TIMESTAMP -> "datetime";
                        case Types.BOOLEAN, Types.BIT -> "boolean";
                        default -> throw new IllegalArgumentException("存在暂不支持的字段类型，未执行传输");
                    };
                    String type=md.getColumnTypeName(i);
                    if (type.matches("(?i)jsonb?|enum|set|timestamp(tz| with time zone)") || (table.mysql() && type.equalsIgnoreCase("timestamp")) ||
                        (family.equals("boolean") && md.getPrecision(i)>1))
                        throw new IllegalArgumentException("当前不支持该特殊类型或带时区字段");
                    fields.add(new Column(name,family,type,md.getPrecision(i),md.getScale(i)));
                }
            }
        }
        return fields;
    }

    private static Map<String,Object> read(Connection db,Table t,List<Column> fields) throws SQLException {
        int limit=Math.min(MAX_ROWS,MAX_CELLS/fields.size());
        var rows=new ArrayList<List<String>>();
        var projection=fields.stream().map(c->t.quote(c.name)).collect(Collectors.joining(","));
        try(var ps=db.prepareStatement("SELECT "+projection+" FROM "+t.sqlName()+" LIMIT "+(limit+1))){
            ps.setQueryTimeout(20);
            try(var rs=ps.executeQuery()){
                int size=0;
                while(rs.next()){
                    if(rows.size()>=limit) throw new IllegalArgumentException("超过 1 万行或 20 万单元格限制，已停止，未截断传输");
                    var row=new ArrayList<String>();
                    for(int i=1;i<=fields.size();i++){
                        String value=rs.getString(i);
                        if(value!=null){
                            if(fields.get(i-1).family.equals("boolean"))value=Boolean.toString(rs.getBoolean(i));
                            size+=value.length();
                            if(size>MAX_CHARS)throw new IllegalArgumentException("数据超过 400 万字符，已停止传输");
                        }
                        row.add(value);
                    }
                    rows.add(row);
                }
            }
        }
        if(rows.isEmpty())throw new IllegalArgumentException("源表为空，无需传输");
        return Map.of("columns",fields,"rows",rows);
    }

    private static void bind(PreparedStatement ps,int i,Column field,JsonNode cell) throws SQLException {
        if(cell.isNull()){ps.setObject(i,null);return;}
        String v=cell.asText();
        switch(field.family){
            case "number" -> {
                var n=new BigDecimal(v);
                if(n.stripTrailingZeros().scale()>field.scale)throw new SQLException("precision","22003");
                ps.setBigDecimal(i,n);
            }
            case "date" -> ps.setObject(i,LocalDate.parse(v));
            case "datetime" -> ps.setObject(i,LocalDateTime.parse(v.replace(' ','T')));
            case "boolean" -> ps.setBoolean(i,Boolean.parseBoolean(v));
            default -> ps.setString(i,v);
        }
    }

    private static Map<String,Object> insert(Connection db,Table tab,List<Column> mapping,JsonNode rows) throws SQLException {
        if(!rows.isArray() || rows.isEmpty() || rows.size()>MAX_ROWS)throw new IllegalArgumentException("预检数据失效");
        var fields=mapping.stream().map(c->tab.quote(c.name)).collect(Collectors.joining(","));
        var values=String.join(",",Collections.nCopies(mapping.size(),"?"));
        String statement="INSERT INTO "+tab.sqlName()+" ("+fields+") VALUES ("+values+")";
        try(var ps=db.prepareStatement(statement)){
                ps.setQueryTimeout(20);
                int count=0;
                for(var row:rows){
                    if(row.size()!=mapping.size())throw new SQLException("shape","22000");
                    for(int i=0;i<mapping.size();i++)bind(ps,i+1,mapping.get(i),row.get(i));
                    ps.addBatch();
                    if(++count%250==0 || count==rows.size()){
                        for(int result:ps.executeBatch())if(result!=1 && result!=Statement.SUCCESS_NO_INFO) throw new SQLException("batch","22000");
                        if(ps.getWarnings()!=null)throw new SQLException("conversion warning","22000");
                        ps.clearBatch();
                    }
                }
            }
        return Map.of("written",rows.size());
    }
}
