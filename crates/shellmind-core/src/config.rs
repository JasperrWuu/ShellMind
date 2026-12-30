use crate::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{net::IpAddr, path::PathBuf};
mod credentials;
mod repository;
pub use repository::Repository;

#[derive(Default, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SystemKeys {
    Local,
    #[default]
    Remote,
    Fullscreen,
}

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
        #[serde(default)]
        clipboard: bool,
        #[serde(default, rename = "systemKeys")]
        system_keys: SystemKeys,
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
pub struct SavedProfile {
    #[serde(flatten)]
    pub profile: Profile,
    #[serde(rename = "hasSecret")]
    pub has_secret: bool,
}
#[derive(Deserialize)]
pub struct SavedLogin {
    pub id: i64,
    pub version: i64,
}
#[derive(Serialize)]
pub struct Catalog {
    profiles: Vec<SavedProfile>,
    folders: Vec<(i64, i64, String)>,
}
fn db<T>(v: rusqlite::Result<T>) -> Result<T> {
    v.map_err(|_| "本地数据库不可用或记录冲突".into())
}
impl Store {
    pub fn init(&self) -> Result<()> {
        let c = self.open(rusqlite::OpenFlags::default())?;
        db(c.execute_batch("BEGIN IMMEDIATE;
 CREATE TABLE IF NOT EXISTS folders(id INTEGER PRIMARY KEY AUTOINCREMENT,parent INTEGER REFERENCES folders(id),name TEXT,normalized TEXT,UNIQUE(parent,normalized));
 INSERT OR IGNORE INTO folders VALUES(1,NULL,'Sessions','sessions');
 CREATE TABLE IF NOT EXISTS profiles(id INTEGER PRIMARY KEY AUTOINCREMENT,version INTEGER,folder INTEGER REFERENCES folders(id),name TEXT,options TEXT);
 CREATE TABLE IF NOT EXISTS appearance(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS known_hosts(host TEXT,port INTEGER,key BLOB NOT NULL,PRIMARY KEY(host,port));
 CREATE TABLE IF NOT EXISTS profile_secrets(profile INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,protected BLOB NOT NULL);
 CREATE TABLE IF NOT EXISTS rdp_preferences(profile INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,preferences TEXT NOT NULL);
 CREATE TRIGGER IF NOT EXISTS reset_rdp_preferences AFTER UPDATE OF options ON profiles
 BEGIN DELETE FROM rdp_preferences WHERE profile=NEW.id; END;
 PRAGMA user_version=2;COMMIT;"))
    }
    fn conn(&self) -> Result<Connection> {
        // Only initialization may create a database. A detached volume or
        // renamed file must not turn an ordinary read into a new empty store.
        self.open(rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
    }
    fn open(&self, flags: rusqlite::OpenFlags) -> Result<Connection> {
        let c = db(Connection::open_with_flags(&self.0, flags))?;
        db(c.execute_batch("PRAGMA foreign_keys=ON;"))?;
        let version: i64 = db(c.query_row("PRAGMA user_version", [], |r| r.get(0)))?;
        if version > 2 {
            return Err("数据库来自更高版本".into());
        }
        Ok(c)
    }
    pub fn catalog(&self) -> Result<Catalog> {
        let mut conn = self.conn()?;
        // Read both lists from the same snapshot even when another instance
        // is promoting the contents of a folder at the same time.
        let c = db(conn.transaction())?;
        let mut stmt = db(c.prepare(
            "SELECT id,version,folder,name,options,s.profile IS NOT NULL,p.preferences
             FROM profiles LEFT JOIN profile_secrets s ON s.profile=id
             LEFT JOIN rdp_preferences p ON p.profile=id ORDER BY id",
        ))?;
        let mut rows = db(stmt.query([]))?;
        let mut profiles = vec![];
        while let Some(r) = db(rows.next())? {
            let mut config =
                serde_json::from_str(&db(r.get::<_, String>(4))?).map_err(|_| "配置无效")?;
            if let Config::RDP {
                clipboard,
                system_keys,
                ..
            } = &mut config
                && let Some(value) = db(r.get::<_, Option<String>>(6))?
            {
                (*clipboard, *system_keys) =
                    serde_json::from_str(&value).map_err(|_| "远程桌面设置无效")?;
            }
            profiles.push(SavedProfile {
                has_secret: db(r.get(5))?,
                profile: Profile {
                    id: db(r.get(0))?,
                    version: db(r.get(1))?,
                    folder: db(r.get(2))?,
                    name: db(r.get(3))?,
                    config,
                },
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
    pub fn rename_folder(&self, id: i64, name: String) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err("请填写文件夹名称".into());
        }
        let changed = self
            .conn()?
            .execute(
                "UPDATE folders SET name=?,normalized=? WHERE id=? AND id>1",
                params![name, name.to_lowercase(), id],
            )
            .map_err(|_| "无法重命名，请检查同级重名或存储权限")?;
        if changed == 0 {
            return Err("此文件夹不可修改".into());
        }
        Ok(())
    }
    pub fn delete_folder(&self, id: i64) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = db(conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        let parent: i64 = tx
            .query_row(
                "SELECT parent FROM folders WHERE id=? AND id>1",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| "此文件夹不可删除")?;
        db(tx.execute(
            "UPDATE profiles SET folder=?,version=version+1 WHERE folder=?",
            params![parent, id],
        ))?;
        // Release its name before promoting a child with that same name.
        // A conflict with any other sibling still rolls back the whole move.
        db(tx.execute("UPDATE folders SET parent=NULL WHERE id=?", [id]))?;
        tx.execute(
            "UPDATE folders SET parent=? WHERE parent=?",
            params![parent, id],
        )
        .map_err(|_| "上一级已有同名文件夹，请先重命名子文件夹")?;
        db(tx.execute("DELETE FROM folders WHERE id=?", [id]))?;
        db(tx.commit())
    }
    pub fn appearance(&self) -> Result<Option<String>> {
        db(self
            .conn()?
            .query_row("SELECT json FROM appearance WHERE id=1", [], |r| r.get(0))
            .optional())
    }
    pub fn save_appearance(&self, json: String) -> Result<()> {
        if !serde_json::from_str::<serde_json::Value>(&json).is_ok_and(|value| value.is_object()) {
            return Err("外观配置无效".into());
        }
        db(self
            .conn()?
            .execute("INSERT OR REPLACE INTO appearance VALUES (1,?)", [json]))?;
        Ok(())
    }
    pub fn save(&self, p: Profile) -> Result<Profile> {
        Ok(self.save_with_secret(p, None)?.profile)
    }
    pub fn save_with_secret(&self, mut p: Profile, secret: Option<String>) -> Result<SavedProfile> {
        let secret = secret.map(zeroize::Zeroizing::new);
        p.config.validate()?;
        p.name = p.name.trim().to_string();
        if p.name.is_empty() {
            return Err("请填写会话名称".into());
        }
        let mut conn = self.conn()?;
        let c = db(conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        // Old builds reject unknown fields. Keep the v2 options shape and
        // invalidate opt-ins when an old build rewrites a login target.
        let mut options = serde_json::to_value(&p.config).map_err(|_| "配置无效")?;
        if let Some(fields) = options.as_object_mut() {
            fields.remove("clipboard");
            fields.remove("systemKeys");
        }
        let opts = options.to_string();
        let mut previous = None;
        if p.id == 0 {
            db(c.execute(
                "INSERT INTO profiles(folder,name,options,version) VALUES(?,?,?,1)",
                params![p.folder, p.name, opts],
            ))?;
            p.id = c.last_insert_rowid();
            p.version = 1;
        } else {
            let old: Option<String> = db(c
                .query_row(
                    "SELECT options FROM profiles JOIN profile_secrets ON id=profile WHERE id=?",
                    [p.id],
                    |r| r.get(0),
                )
                .optional())?;
            if let Some(old) = old {
                let config = serde_json::from_str(&old).map_err(|_| "配置无效")?;
                previous = Some(credentials::binding(p.id, &config)?);
            }
            if db(c.execute(
                "UPDATE profiles SET folder=?,name=?,options=?,version=version+1 WHERE id=? AND version=?",
                params![p.folder,p.name,opts,p.id,p.version],
            ))? != 1 {
                return Err("记录已变更，请重新打开".into());
            }
            p.version += 1
        }
        if let Config::RDP {
            clipboard,
            system_keys,
            ..
        } = &p.config
            && (*clipboard || *system_keys != SystemKeys::default())
        {
            let preferences =
                serde_json::to_string(&(clipboard, system_keys)).map_err(|_| "远程桌面设置无效")?;
            db(c.execute(
                "INSERT INTO rdp_preferences(profile,preferences) VALUES(?,?)",
                params![p.id, preferences],
            ))?;
        }
        let context = credentials::binding(p.id, &p.config)?;
        let has_secret = match secret.as_deref().map(String::as_str) {
            None if previous.as_ref() == Some(&context) => true,
            None | Some("") => {
                if previous.is_some() {
                    db(c.execute("DELETE FROM profile_secrets WHERE profile=?", [p.id]))?;
                }
                false
            }
            Some(value) => {
                let protected = credentials::protect(value, &context)?;
                db(c.execute(
                    "INSERT OR REPLACE INTO profile_secrets(profile,protected) VALUES(?,?)",
                    params![p.id, protected],
                ))?;
                true
            }
        };
        db(c.commit())?;
        Ok(SavedProfile {
            profile: p,
            has_secret,
        })
    }
    // The command layer resolves credentials just before connecting. Plaintext
    // never needs to be returned to a WebView.
    pub fn login_secret(
        &self,
        config: &Config,
        secret: Option<String>,
        saved: Option<SavedLogin>,
    ) -> Result<String> {
        if let Some(value) = secret {
            return Ok(value);
        }
        let Some(saved) = saved else {
            return Ok(String::new());
        };
        let data: Option<Vec<u8>> = db(self.conn()?.query_row(
            "SELECT protected FROM profiles JOIN profile_secrets ON id=profile WHERE id=? AND version=?",
            params![saved.id,saved.version], |row| row.get(0),
        ).optional())?;
        let data = data.ok_or("保存的密码已变更，请重新打开会话")?;
        credentials::unprotect(&data, &credentials::binding(saved.id, config)?)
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
