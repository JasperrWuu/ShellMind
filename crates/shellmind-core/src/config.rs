use crate::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{net::IpAddr, path::PathBuf};

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Config {
    Terminal {
        shell: String,
        cwd: String,
    },
    SSH {
        host: String,
        port: u16,
        user: String,
        key: Option<String>,
    },
    Telnet {
        #[serde(default)]
        user: String,
        host: String,
        port: u16,
    },
    Serial {
        device: String,
        baud: u32,
        bits: u8,
        stops: u8,
        parity: String,
        flow: String,
    },
    RDP {
        host: String,
        port: u16,
        user: String,
        resolution: String,
        fullscreen: bool,
    },
}
pub fn canonical(host: &str) -> Result<String> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(ip.to_string());
    }
    let h = host.strip_suffix('.').unwrap_or(host);
    if h.len() > 253
        || !h.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err("请输入域名、IPv4 或 IPv6 地址".into());
    }
    Ok(h.to_ascii_lowercase())
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        if let Self::Telnet { user, .. } = self
            && (user.chars().any(char::is_control) || user.len() > 256)
        {
            return Err("无效的 Telnet 用户名".into());
        }
        match self {
            Self::Terminal { shell, .. } => {
                if !matches!(shell.as_str(), "PowerShell" | "cmd") {
                    return Err("不支持的终端".into());
                }
            }
            Self::Serial {
                device,
                baud,
                bits,
                stops,
                parity,
                flow,
            } => {
                if !device
                    .strip_prefix("COM")
                    .is_some_and(|n| n.parse::<u16>().is_ok_and(|v| v > 0))
                    || *baud == 0
                    || !(5..=8).contains(bits)
                    || !(1..=2).contains(stops)
                    || !matches!(parity.as_str(), "None" | "Even" | "Odd")
                    || !matches!(flow.as_str(), "None" | "Hardware" | "Software")
                {
                    return Err("串口参数无效".into());
                }
            }
            Self::SSH { host, port, .. }
            | Self::Telnet { host, port, .. }
            | Self::RDP { host, port, .. } => {
                canonical(host)?;
                if *port == 0 {
                    return Err("端口范围为 1–65535".into());
                }
            }
        }
        if let Self::SSH { user, .. } | Self::RDP { user, .. } = self
            && (user.chars().any(char::is_control) || user.len() > 256 || user.trim().is_empty())
        {
            return Err("用户名无效".into());
        }
        if let Self::RDP { resolution, .. } = self
            && !matches!(
                resolution.as_str(),
                "auto" | "1280x720" | "1600x900" | "1920x1080" | "2560x1440"
            )
        {
            return Err("分辨率无效".into());
        }
        Ok(())
    }
}
#[derive(Clone)]
pub struct Store(pub PathBuf);
#[derive(Serialize, Deserialize)]
pub struct Profile {
    pub id: i64,
    pub version: i64,
    pub folder: i64,
    pub name: String,
    pub config: Config,
}
#[derive(Serialize)]
pub struct Catalog {
    profiles: Vec<Profile>,
    folders: Vec<(i64, i64, String)>,
}
fn db<T>(v: rusqlite::Result<T>) -> Result<T> {
    v.map_err(|_| "本地数据库不可用或记录冲突".into())
}
impl Store {
    pub fn init(&self) -> Result<()> {
        let c = self.conn()?;
        db(c.execute_batch("BEGIN IMMEDIATE;
 CREATE TABLE IF NOT EXISTS folders(id INTEGER PRIMARY KEY AUTOINCREMENT,parent INTEGER REFERENCES folders(id),name TEXT,normalized TEXT,UNIQUE(parent,normalized));
 INSERT OR IGNORE INTO folders VALUES(1,NULL,'Sessions','sessions');
 CREATE TABLE IF NOT EXISTS profiles(id INTEGER PRIMARY KEY AUTOINCREMENT,version INTEGER,folder INTEGER REFERENCES folders(id),name TEXT,options TEXT);
 CREATE TABLE IF NOT EXISTS known_hosts(host TEXT,port INTEGER,key BLOB NOT NULL,PRIMARY KEY(host,port));
 PRAGMA user_version=1;COMMIT;"))
    }
    fn conn(&self) -> Result<Connection> {
        let c = db(Connection::open(&self.0))?;
        db(c.execute_batch("PRAGMA foreign_keys=ON;"))?;
        let version: i64 = db(c.query_row("PRAGMA user_version", [], |r| r.get(0)))?;
        if version > 1 {
            return Err("数据库来自更高版本".into());
        }
        Ok(c)
    }
    pub fn catalog(&self) -> Result<Catalog> {
        let c = self.conn()?;
        let mut stmt =
            db(c.prepare("SELECT id,version,folder,name,options FROM profiles ORDER BY id"))?;
        let mut rows = db(stmt.query([]))?;
        let mut profiles = vec![];
        while let Some(r) = db(rows.next())? {
            profiles.push(Profile {
                id: db(r.get(0))?,
                version: db(r.get(1))?,
                folder: db(r.get(2))?,
                name: db(r.get(3))?,
                config: serde_json::from_str(&db(r.get::<_, String>(4))?)
                    .map_err(|_| "配置无效")?,
            })
        }
        let mut stmt = db(c.prepare("SELECT id,coalesce(parent,0),name FROM folders ORDER BY id"))?;
        let folders =
            db(db(stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))))?.collect())?;
        Ok(Catalog { profiles, folders })
    }
    pub fn folder(&self, parent: i64, name: String) -> Result<i64> {
        let c = self.conn()?;
        let name = name.trim();
        if name.is_empty() {
            return Err("请填写文件夹名称".into());
        }
        c.execute(
            "INSERT INTO folders(parent,name,normalized) VALUES(?,?,?)",
            params![parent, name, name.to_lowercase()],
        )
        .map_err(|_| "无法创建目录，请检查同级重名或存储权限")?;
        Ok(c.last_insert_rowid())
    }
    pub fn save(&self, mut p: Profile) -> Result<Profile> {
        p.config.validate()?;
        p.name = p.name.trim().to_string();
        if p.name.is_empty() {
            return Err("请填写会话名称".into());
        }
        let c = self.conn()?;
        let opts = serde_json::to_string(&p.config).map_err(|_| "配置无效")?;
        if p.id == 0 {
            db(c.execute(
                "INSERT INTO profiles(folder,name,options,version) VALUES(?,?,?,1)",
                params![p.folder, p.name, opts],
            ))?;
            p.id = c.last_insert_rowid();
            p.version = 1;
        } else {
            if db(c.execute("UPDATE profiles SET folder=?,name=?,options=?,version=version+1 WHERE id=? AND version=?",params![p.folder,p.name,opts,p.id,p.version]))?!=1{return Err("记录已变更，请重新打开".into())}
            p.version += 1
        }
        Ok(p)
    }
    pub fn delete(&self, id: i64, version: i64) -> Result<()> {
        if db(self.conn()?.execute(
            "DELETE FROM profiles WHERE id=? AND version=?",
            params![id, version],
        ))? == 1
        {
            Ok(())
        } else {
            Err("记录已变更".into())
        }
    }
    pub fn trusted(&self, host: &str, port: u16, key: &[u8], accept: bool) -> Result<bool> {
        let c = self.conn()?;
        let h = canonical(host)?;
        if accept {
            db(c.execute(
                "INSERT OR IGNORE INTO known_hosts VALUES(?,?,?)",
                params![h, port, key],
            ))?;
        }
        let known: Option<Vec<u8>> = db(c
            .query_row(
                "SELECT key FROM known_hosts WHERE host=? AND port=?",
                params![h, port],
                |r| r.get(0),
            )
            .optional())?;
        match known {
            None => Ok(false),
            Some(k) if k == key => Ok(true),
            _ => Err("主机密钥已变更，连接已阻止。请联系管理员核对。".into()),
        }
    }
}
