use crate::{adapters::redis_connection, recycle::check_target, service::Service, vault::Snapshot};
use redis::aio::MultiplexedConnection;
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::State;
type Result<T> = std::result::Result<T, String>;
const READ: &str = r#"
local key=KEYS[1]
local kind=redis.call('TYPE',key).ok
if kind=='none' then return nil end
local size=redis.call('MEMORY','USAGE',key)
local value=''
if kind=='string' and redis.call('STRLEN',key)<=65536 then value=redis.call('GET',key)
else kind=kind..' (只读)' end
return {kind,size,redis.call('PEXPIRETIME',key),redis.call('PTTL',key),value}
"#;
// 对比值与绝对到期时间，在同一条 Lua 指令内完成，禁止覆盖冲突和已过期键。
const SET: &str = r#"
if redis.call('TYPE',KEYS[1]).ok~='string' or redis.call('PEXPIRETIME',KEYS[1])~=tonumber(ARGV[2]) or redis.call('GET',KEYS[1])~=ARGV[1] then return 0 end
local deadline=tonumber(ARGV[4])
if deadline==-1 then redis.call('SET',KEYS[1],ARGV[3],'XX')
else
local t=redis.call('TIME')
if deadline<=t[1]*1000+math.floor(t[2]/1000) then return 0 end
redis.call('SET',KEYS[1],ARGV[3],'XX','PXAT',ARGV[4])
end
return 1
"#;
pub(crate) fn safe(s: &str) -> bool {
    let lower = s.to_lowercase();
    ![
        "pass",
        "secret",
        "credential",
        "apikey",
        "api_key",
        "privatekey",
        "private_key",
        "auth",
        "密文",
        "token",
        "密钥",
        "密码",
        "身份证",
        "手机",
        "****",
    ]
    .iter()
    .any(|v| lower.contains(v))
        && !s
            .split(|c: char| !c.is_ascii_digit())
            .any(|v| v.len() >= 11)
        && !s.contains('\0')
}
type Entry = (String, i64, i64, i64, Vec<u8>);
async fn read(conn: &mut MultiplexedConnection, key: &str) -> Result<Entry> {
    redis::cmd("EVAL")
        .arg(READ)
        .arg(1)
        .arg(key)
        .query_async::<Option<Entry>>(conn)
        .await
        .map_err(|_| "需要 Redis 7 和读取脚本权限")?
        .ok_or("键已过期或不存在".into())
}
// 列表和有序集合按位置读取，哈希和集合复用 Redis SCAN 游标。游标用字符串避免 JS 丢失精度。
const CONTENT: &str = r#"
local k=KEYS[1]
local t=redis.call('TYPE',k).ok
if (redis.call('MEMORY','USAGE',k) or 1048577)>1048576 then return nil end
if t=='hash' then return redis.call('HSCAN',k,ARGV[1],'COUNT',30) end
if t=='set' then return redis.call('SSCAN',k,ARGV[1],'COUNT',30) end
local n=tonumber(ARGV[1])
if t=='list' then return {n+30<redis.call('LLEN',k) and tostring(n+30) or '0',redis.call('LRANGE',k,n,n+29)} end
if t=='zset' then return {n+30<redis.call('ZCARD',k) and tostring(n+30) or '0',redis.call('ZRANGE',k,n,n+29,'WITHSCORES')} end
return nil
"#;
pub(crate) async fn content(
    conn: &mut MultiplexedConnection,
    name: &str,
    cursor: u64,
    kind: &str,
) -> Result<Value> {
    let reply: Option<(String, Vec<Vec<u8>>)> = redis::cmd("EVAL")
        .arg(CONTENT)
        .arg(1)
        .arg(name)
        .arg(cursor)
        .query_async(conn)
        .await
        .map_err(|_| "无法加载键内容")?;
    let Some((next, items)) = reply else {
        return Ok(Value::Null);
    };
    let width = if kind.starts_with("hash") || kind.starts_with("zset") {
        2
    } else {
        1
    };
    let rows = items
        .chunks(width)
        .map(|row| {
            let cells: Option<Vec<&str>> = row
                .iter()
                .map(|v| {
                    std::str::from_utf8(v)
                        .ok()
                        .filter(|s| safe(s) && s.len() <= 4096)
                })
                .collect();
            cells
                .map(|a| a.join(" · "))
                .unwrap_or_else(|| "******".into())
        })
        .collect::<Vec<String>>();
    Ok(json!({"rows":rows,"next":next}))
}
#[tauri::command]
pub async fn redis_detail(
    service: State<'_, Service>,
    id: String,
    name: String,
    cursor: Option<String>,
) -> Result<Value> {
    let (p, saved) = service.db.get(&id)?;
    check_target(&p, &name)?;
    let pass = service.session_secret(&id, saved)?;
    let (mut conn, _lease) = redis_connection(&service, &p, &pass).await?;
    let (kind, size, expiry, ttl, bytes) = read(&mut conn, &name).await?;
    let text = String::from_utf8(bytes)
        .ok()
        .filter(|s| kind == "string" && safe(&name) && safe(s));
    let page = if safe(&name) && size <= 1048576 && kind != "string" {
        let n = cursor
            .unwrap_or_else(|| "0".into())
            .parse::<u64>()
            .map_err(|_| "游标不合法")?;
        content(&mut conn, &name, n, &kind).await?
    } else {
        Value::Null
    };
    Ok(json!({"page":page,"kind":kind,"size":size,"expires":expiry,"ttl":ttl,"value":text}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub name: String,
    pub before: String,
    pub after: String,
    pub expires: i64,
    pub seconds: i64,
}
async fn replace(
    conn: &mut MultiplexedConnection,
    name: &str,
    old: &[u8],
    expected: i64,
    value: &[u8],
    expiry: i64,
) -> Result<()> {
    let n = redis::cmd("EVAL")
        .arg(SET)
        .arg(1)
        .arg(name)
        .arg(old)
        .arg(expected)
        .arg(value)
        .arg(expiry)
        .query_async::<i32>(conn)
        .await
        .map_err(|_| "操作结果待核实，请检查原键及副本")?;
    if n != 1 {
        return Err("键值或到期时间已变化，未覆盖原键".into());
    }
    Ok(())
}
impl Service {
    pub async fn change_string(&self, id: &str, c: Change, password: &str) -> Result<()> {
        let _lock = self.bin.lock.try_lock().map_err(|_| "有操作正在进行")?;
        let (p, saved) = self.db.get(id)?;
        check_target(&p, &c.name)?;
        if password.is_empty() || self.session_secret(id, saved)? != password {
            return Err("连接密码不正确".into());
        }
        if !safe(&c.name)
            || !safe(&c.before)
            || !safe(&c.after)
            || c.after.len() > 65536
            || !(-1..=315360000).contains(&c.seconds)
        {
            return Err("敏感内容、长度或过期参数不支持".into());
        }
        let (mut conn, _lease) = self.verified(&p, password).await?;
        let (kind, _, expires, ttl, old) = read(&mut conn, &c.name).await?;
        if kind != "string" || old != c.before.as_bytes() || expires != c.expires || ttl == 0 {
            return Err("原键已变化".into());
        }
        let expiry = match c.seconds {
            0 => expires,
            -1 => -1,
            s => {
                let (sec, usec): (i64, i64) = redis::cmd("TIME")
                    .query_async(&mut conn)
                    .await
                    .map_err(|_| "无法确认服务器时间")?;
                sec * 1000 + usec / 1000 + s * 1000
            }
        };
        if old == c.after.as_bytes() && expires == expiry {
            return Err("内容没有变化".into());
        }
        let item = uuid::Uuid::new_v4().to_string();
        let identity = format!("{id}:{item}");
        let snap = Snapshot {
            name: c.name,
            value: old,
            ttl,
            edit: Some(
                json!({"kind":"redisValue","after":c.after,"expiry":expiry,"originalExpiry":expires}),
            ),
        };
        let encrypted = self.bin.vault.seal(&identity, &snap)?;
        self.db.stage(&item, id, &encrypted)?;
        let (owner, blob) = self.db.read_copy(&item)?;
        let data = self.bin.vault.open(&identity, blob)?;
        if owner != id
            || snap.edit != data.edit
            || snap.value != data.value
            || snap.name != data.name
            || snap.ttl != data.ttl
        {
            return Err("无法验证备份".into());
        }
        replace(
            &mut conn,
            &snap.name,
            &snap.value,
            expires,
            c.after.as_bytes(),
            expiry,
        )
        .await?;
        self.db.mark_deleted(&item)
    }
    pub async fn restore_string(&self, id: &str, item: &str, snap: Snapshot) -> Result<()> {
        let (p, saved) = self.db.get(id)?;
        check_target(&p, &snap.name)?;
        let (mut conn, _lease) =
            redis_connection(self, &p, &self.session_secret(id, saved)?).await?;
        let meta = snap.edit.ok_or("副本缺失")?;
        let old = meta["after"].as_str().ok_or("副本缺失")?;
        self.db.read_copy(item)?;
        replace(
            &mut conn,
            &snap.name,
            old.as_bytes(),
            meta["expiry"].as_i64().ok_or("副本异常")?,
            &snap.value,
            meta["originalExpiry"].as_i64().ok_or("副本异常")?,
        )
        .await?;
        self.db.finish(item, true)
    }
}
#[tauri::command]
pub async fn redis_update(
    service: State<'_, Service>,
    id: String,
    change: Change,
    password: String,
) -> Result<()> {
    let target = uuid::Uuid::parse_str(&id).map_err(|_| "连接无效")?;
    let result = crate::recycle::bounded(service.change_string(&id, change, &password)).await;
    crate::audit("redis_update", target, result.is_ok());
    result
}
