use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub kind: String,
    pub env: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub database: String,
    pub server: String,
    pub tls: bool,
}
pub const JDBC: [&str; 7] = [
    "mysql", "postgres", "dm", "kingbase", "gbase8a", "gbase8s", "gbase8c",
];
impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        let valid = |s: &str| s.len() <= 128 && !s.chars().any(char::is_control);
        if !(JDBC.contains(&self.kind.as_str()) || matches!(self.kind.as_str(), "redis" | "mongo"))
            || !matches!(self.env.as_str(), "local" | "dev" | "prod")
            || self.port == 0
            || self.host.is_empty()
            || self.host.len() > 253
            || !self
                .host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            || self.name.trim().is_empty()
            || ![&self.name, &self.username, &self.database, &self.server]
                .iter()
                .all(|s| valid(s))
            || (self.kind == "redis" && self.database.parse::<u16>().is_err())
            || (self.kind == "mongo"
                && (self.database.is_empty() || self.database.contains(['/', '.', '$', ' ', '\\'])))
        {
            return Err("请检查连接名称、地址、端口、数据库和环境".into());
        }
        Ok(())
    }
}
