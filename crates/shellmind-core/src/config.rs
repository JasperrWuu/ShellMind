use crate::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{net::IpAddr, path::PathBuf};
mod credentials;
mod repository;
pub use repository::Repository;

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
    pub(crate) fn validate_secret(&self, value: &str) -> Result<()> {
        if matches!(self, Self::Telnet { .. }) && value.chars().any(char::is_control) {
            return Err("Telnet 密码不能含控制字符".into());
        }
        Ok(())
    }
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
        if !self.0.try_exists().map_err(|_| "无法检查仓库文件")? {
            // Publish only a fully initialized database. Never initialize a file
            // which appeared between the existence check and publication.
            let temp =
                tempfile::NamedTempFile::new_in(self.directory()).map_err(|_| "无法创建仓库")?;
            {
                let c = Store(temp.path().to_owned()).conn()?;
                db(c.execute_batch("BEGIN IMMEDIATE;
 CREATE TABLE folders(id INTEGER PRIMARY KEY AUTOINCREMENT,parent INTEGER REFERENCES folders(id),name TEXT,normalized TEXT,UNIQUE(parent,normalized));
 INSERT INTO folders VALUES(1,NULL,'Sessions','sessions');
 CREATE TABLE profiles(id INTEGER PRIMARY KEY AUTOINCREMENT,version INTEGER,folder INTEGER REFERENCES folders(id),name TEXT,options TEXT);
 CREATE TABLE appearance(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL);
 CREATE TABLE known_hosts(host TEXT,port INTEGER,key BLOB NOT NULL,PRIMARY KEY(host,port));
 CREATE TABLE profile_secrets(profile INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,protected BLOB NOT NULL);
 PRAGMA user_version=2;COMMIT;"))?;
            }
            temp.persist_noclobber(&self.0)
                .map_err(|_| "无法创建仓库，请检查目录")?;
            return Ok(());
        }
        self.init_existing()
    }

    fn init_existing(&self) -> Result<()> {
        let mut c = self.conn()?;
        if !Self::needs_upgrade(&c)? {
            return Ok(());
        }
        let tx = db(c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        if !Self::needs_upgrade(&tx)? {
            return Ok(());
        }
        // Hold the writer reservation while a separate connection takes the backup.
        let backup = tempfile::Builder::new()
            .prefix("shellmind-pre-upgrade-")
            .suffix(".bak")
            .tempfile_in(self.directory())
            .map_err(|_| "无法创建升级备份")?;
        let path = backup.path().to_str().ok_or("无效的备份路径")?;
        db(self.conn()?.execute("VACUUM INTO ?1", [path]))?;
        backup
            .as_file()
            .sync_all()
            .map_err(|_| "无法保存升级备份")?;
        backup.keep().map_err(|_| "无法保留升级备份")?;
        db(tx.execute_batch("CREATE TABLE IF NOT EXISTS profile_secrets(profile INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,protected BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS appearance(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL);
            PRAGMA user_version=2;"))?;
        if Self::needs_upgrade(&tx)?
            || db(tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
                [],
                |r| r.get::<_, bool>(0),
            ))?
        {
            return Err("升级后仓库校验失败".into());
        }
        db(tx.commit())
    }

    fn directory(&self) -> &std::path::Path {
        self.0
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."))
    }

    fn needs_upgrade(c: &Connection) -> Result<bool> {
        let version: i64 = db(c.query_row("PRAGMA user_version", [], |r| r.get(0)))?;
        let invalid = "仓库结构不完整或不是 ShellMind 数据库，请检查仓库路径和备份";
        if !matches!(version, 1 | 2) {
            return Err(invalid.into());
        }
        // Check the actual columns, including the host trust table. Older v2
        // releases have credentials but do not yet have an appearance row/table.
        c.prepare("SELECT f.id,f.parent,f.name,f.normalized,p.id,p.version,p.folder,p.name,p.options,h.host,h.port,h.key
            FROM folders f,profiles p,known_hosts h LIMIT 0").map_err(|_|invalid)?;
        let (root,secret,appearance,host_key,folder_key):(bool,bool,bool,bool,bool)=db(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM folders WHERE id=1 AND parent IS NULL),
            EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='profile_secrets'),
            EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='appearance'),
            EXISTS(SELECT 1 FROM pragma_index_list('known_hosts') i WHERE i.[unique] AND NOT i.partial AND (SELECT group_concat(name) FROM pragma_index_info(i.name))='host,port'),
            EXISTS(SELECT 1 FROM pragma_index_list('folders') i WHERE i.[unique] AND NOT i.partial AND (SELECT group_concat(name) FROM pragma_index_info(i.name))='parent,normalized')",[],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))))?;
        if !root || !host_key || !folder_key || (version == 2 && !secret) {
            return Err(invalid.into());
        }
        if secret {
            c.prepare("SELECT profile,protected FROM profile_secrets LIMIT 0")
                .map_err(|_| invalid)?;
        }
        if appearance {
            c.prepare("SELECT id,json FROM appearance LIMIT 0")
                .map_err(|_| invalid)?;
        }
        Ok(version == 1 || !appearance)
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
            "SELECT id,version,folder,name,options,profile IS NOT NULL
             FROM profiles LEFT JOIN profile_secrets ON profile=id ORDER BY id",
        ))?;
        let mut rows = db(stmt.query([]))?;
        let mut profiles = vec![];
        while let Some(r) = db(rows.next())? {
            profiles.push(SavedProfile {
                has_secret: db(r.get(5))?,
                profile: Profile {
                    id: db(r.get(0))?,
                    version: db(r.get(1))?,
                    folder: db(r.get(2))?,
                    name: db(r.get(3))?,
                    config: serde_json::from_str(&db(r.get::<_, String>(4))?)
                        .map_err(|_| "配置无效")?,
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
    pub fn rename_folder(&self, id: i64, parent: i64, original: &str, name: String) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err("请填写文件夹名称".into());
        }
        let changed = self
            .conn()?
            .execute(
                "UPDATE folders SET name=?,normalized=? WHERE id=? AND id>1 AND parent=? AND name=?",
                params![name, name.to_lowercase(), id,parent,original],
            )
            .map_err(|_| "无法重命名，请检查同级重名或存储权限")?;
        if changed == 0 {
            return Err("文件夹已变更或不可修改，请刷新后重试".into());
        }
        Ok(())
    }
    pub fn delete_folder(&self, id: i64, expected_parent: i64, original: &str) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = db(conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        let parent: i64 = tx
            .query_row(
                "SELECT parent FROM folders WHERE id=? AND id>1 AND parent=? AND name=?",
                params![id, expected_parent, original],
                |r| r.get(0),
            )
            .map_err(|_| "文件夹已变更或不可删除，请刷新后重试")?;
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
    pub fn save_appearance(&self, expected: Option<&str>, json: String) -> Result<()> {
        if !serde_json::from_str::<serde_json::Value>(&json).is_ok_and(|value| value.is_object()) {
            return Err("外观配置无效".into());
        }
        let mut conn = self.conn()?;
        let tx = db(conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        let current: Option<String> = db(tx
            .query_row("SELECT json FROM appearance WHERE id=1", [], |r| r.get(0))
            .optional())?;
        if current.as_deref() == Some(&json) {
            return Ok(());
        }
        if current.as_deref() != expected {
            return Err("设置已由其他窗口修改，请重新打开应用".into());
        }
        db(tx.execute("INSERT OR REPLACE INTO appearance VALUES (1,?)", [json]))?;
        db(tx.commit())
    }
    pub fn save(&self, p: Profile) -> Result<Profile> {
        Ok(self.save_with_secret(p, None)?.profile)
    }
    pub fn save_with_secret(&self, mut p: Profile, secret: Option<String>) -> Result<SavedProfile> {
        let secret = secret.map(zeroize::Zeroizing::new);
        p.config.validate()?;
        if let Some(value) = secret.as_ref() {
            p.config.validate_secret(value)?;
        }
        p.name = p.name.trim().to_string();
        if p.name.is_empty() {
            return Err("请填写会话名称".into());
        }
        let mut conn = self.conn()?;
        let c = db(conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        let opts = serde_json::to_string(&p.config).map_err(|_| "配置无效")?;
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
