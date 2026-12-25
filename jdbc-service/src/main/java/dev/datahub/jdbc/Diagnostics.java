package dev.datahub.jdbc;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.io.IOException;
import java.sql.*;
import java.util.*;

/** 只查询服务器已提供的统计视图，不修改采样配置，不返回 SQL 正文和计划中的常量。 */
final class Diagnostics {
    private static final String MYSQL_SESSIONS = """
        SELECT ID, DB, COMMAND, STATE, TIME,
               CASE WHEN INFO IS NULL THEN NULL ELSE UPPER(SUBSTRING_INDEX(TRIM(INFO),' ',1)) END
        FROM information_schema.PROCESSLIST
        WHERE ID <> CONNECTION_ID() ORDER BY COMMAND='Sleep', TIME DESC LIMIT 200
        """;
    private static final String PG_SESSIONS = """
        SELECT pid, datname, state, wait_event,
               EXTRACT(epoch FROM now()-state_change)::bigint, upper(split_part(trim(query),' ',1))
        FROM pg_catalog.pg_stat_activity
        WHERE pid <> pg_backend_pid() AND backend_type='client backend'
        ORDER BY state='idle',state_change LIMIT 200
        """;
    private static final String MYSQL_LOCKS = """
        SELECT w.waiting_pid,w.blocking_pid,w.locked_table,w.wait_age_secs
        FROM sys.innodb_lock_waits w ORDER BY w.wait_age_secs DESC LIMIT 200
        """;
    private static final String PG_LOCKS = """
        SELECT a.pid,b.pid,a.datname,extract(epoch FROM now()-a.query_start)::bigint
        FROM pg_catalog.pg_stat_activity a
        CROSS JOIN LATERAL unnest(pg_catalog.pg_blocking_pids(a.pid)) AS b(pid)
        ORDER BY a.query_start LIMIT 200
        """;
    private static final String MYSQL_SLOW = """
        SELECT DIGEST, SCHEMA_NAME, COUNT_STAR, ROUND(AVG_TIMER_WAIT/1000000000,2),
               ROUND(MAX_TIMER_WAIT/1000000000,2), SUM_ROWS_EXAMINED
        FROM performance_schema.events_statements_summary_by_digest
        WHERE DIGEST IS NOT NULL AND COUNT_STAR>0 ORDER BY AVG_TIMER_WAIT DESC LIMIT 100
        """;
    private static final String PG_SLOW = """
        SELECT queryid,current_database(),calls,round(mean_exec_time::numeric,2),
               round(max_exec_time::numeric,2),rows
        FROM public.pg_stat_statements
        WHERE dbid=(SELECT oid FROM pg_catalog.pg_database WHERE datname=current_database())
          AND queryid IS NOT NULL ORDER BY mean_exec_time DESC LIMIT 100
        """;

    static Map<String,Object> read(Connection db,Target target,String action,String text)
            throws SQLException, IOException {
        boolean mysql=target.kind().equals("mysql");
        if (!mysql && !target.kind().equals("postgres")) throw new IllegalArgumentException("数据库暂不支持诊断");
        db.setReadOnly(true);
        db.setAutoCommit(false);
        try (var stmt=db.createStatement()) {
            stmt.setQueryTimeout(8);
            stmt.setMaxRows(200);
            if (action.equals("estimate")) {
                var sql=Queries.checkedSelect(text);
                if (sql.toLowerCase(Locale.ROOT).startsWith("explain"))
                    throw new IllegalArgumentException("请选择原始 SELECT 或 WITH 语句");
                return estimate(stmt,sql,mysql);
            }
            String sql=switch(text) {
                case "sessions" -> mysql ? MYSQL_SESSIONS : PG_SESSIONS;
                case "locks" -> mysql ? MYSQL_LOCKS : PG_LOCKS;
                case "slow" -> mysql ? MYSQL_SLOW : PG_SLOW;
                default -> throw new IllegalArgumentException("未知诊断类型");
            };
            var rows=new ArrayList<List<String>>();
            try(var rs=stmt.executeQuery(sql)) {
                int n=rs.getMetaData().getColumnCount();
                while(rs.next()) {
                    var row=new ArrayList<String>();
                    for(int i=1;i<=n;i++){
                        String value=rs.getString(i);
                        if(text.equals("sessions") && i==6 && value!=null &&
                            !value.matches("SELECT|INSERT|UPDATE|DELETE|BEGIN|WITH|ALTER|CREATE|DROP|COMMIT|ROLLBACK|SHOW"))
                            value=null;
                        row.add(Objects.toString(value,"—"));
                    }
                    rows.add(row);
                }
            }catch(SQLException exception){
                throw new IllegalArgumentException(switch(text) {
                    case "slow" -> mysql?"请检查 performance_schema 语句摘要及读取权限":"请检查 public.pg_stat_statements、版本与读取权限";
                    case "locks" -> mysql?"请检查 sys.innodb_lock_waits 视图及读取权限":"请检查锁等待视图和访问权限";
                    default -> "无法读取会话，请检查数据库版本与权限";
                },exception);
            }
            return Map.of("rows",rows);
        } finally { db.rollback(); }
    }

    private static Map<String,Object> estimate(Statement stmt,String sql,boolean mysql)
            throws SQLException, IOException {
        var rows=new ArrayList<List<String>>();
        try(var rs=stmt.executeQuery((mysql?"EXPLAIN FORMAT=JSON ":"EXPLAIN (FORMAT JSON) ")+sql)){
            if(rs.next()){
                String text=rs.getString(1);
                if(text.length()>1000000)throw new IllegalArgumentException("估算计划过大");
                visit(new ObjectMapper().readTree(text),0,rows);
            }
        }
        return Map.of("rows",rows);
    }

    private static void visit(JsonNode node,int depth,List<List<String>> rows){
        if(!node.isContainerNode()||rows.size()>=200||depth>64)return;
        boolean pg=node.has("Node Type");
        if(pg||node.has("access_type")){
            rows.add(List.of(String.valueOf(depth),node.path(pg?"Node Type":"access_type").asText(),
                    node.path(pg?"Relation Name":"table_name").asText("—"),
                    node.path(pg?"Index Name":"key").asText("—"),
                    node.path(pg?"Plan Rows":"rows_examined_per_scan").asText("—"),
                    (pg?node.path("Total Cost"):node.path("cost_info").path("prefix_cost")).asText("—")));
            depth++;
        }
        for(var child:node)visit(child,depth,rows);
    }
}
