use super::{Result, Store, db};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const DATABASE: &str = "shellmind.db";
const LOCATION: &str = "repository.txt";

#[derive(Clone)]
pub enum Repository {
    Fixed(Store),
    Managed(PathBuf),
}

impl From<Store> for Repository {
    fn from(store: Store) -> Self {
        Self::Fixed(store)
    }
}

// All app instances resolve the pointer while holding this lock, including
// SSH workers that may accept a host key after the user moves the repository.
fn lock(base: &Path, exclusive: bool) -> Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(base.join("repository.lock"))
        .map_err(|_| "无法访问仓库设置")?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    loop {
        let attempt = if exclusive {
            file.try_lock()
        } else {
            file.try_lock_shared()
        };
        match attempt {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(15))
            }
            Err(fs::TryLockError::WouldBlock) => return Err("仓库正忙，请稍后重试".into()),
            Err(fs::TryLockError::Error(_)) => return Err("无法锁定仓库设置".into()),
        }
    }
}

fn locate(base: &Path) -> Result<(Store, bool)> {
    match fs::read_to_string(base.join(LOCATION)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok((Store(base.join(DATABASE)), true))
        }
        Ok(value) => {
            let path = PathBuf::from(value).join(DATABASE);
            // A selected repository always came from a complete snapshot.
            // Never initialize an empty placeholder left by a missing drive.
            if !path.is_absolute() || !path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                return Err("找不到已选仓库，请检查存储设备或恢复仓库路径".into());
            }
            Ok((Store(path), false))
        }
        Err(_) => Err("无法读取仓库位置".into()),
    }
}

impl Repository {
    pub fn init(&self) -> Result<()> {
        match self {
            Self::Fixed(s) => s.init(),
            Self::Managed(base) => {
                let _lock = lock(base, true)?;
                let (store, default_location) = locate(base)?;
                if default_location {
                    store.init()
                } else {
                    store.init_existing()
                }
            }
        }
    }
    pub fn with_store<T>(&self, op: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        match self {
            Self::Fixed(store) => op(store),
            Self::Managed(base) => {
                let _lock = lock(base, false)?;
                let (store, _) = locate(base)?;
                op(&store)
            }
        }
    }

    pub fn relocate(&self, folder: &Path) -> Result<()> {
        let Self::Managed(base) = self else {
            return Err("仓库位置固定".into());
        };
        let _lock = lock(base, true)?;
        let (store, _) = locate(base)?;
        let location = folder
            .to_str()
            .filter(|_| folder.is_absolute() && folder.is_dir())
            .ok_or("请选择可用的文件夹")?;
        let dest = folder.join(DATABASE);
        if dest == store.0 {
            return Ok(());
        }
        if ["", "-wal", "-shm", "-journal"]
            .iter()
            .any(|suffix| folder.join(format!("{DATABASE}{suffix}")).exists())
        {
            return Err("该文件夹已有仓库，请选择其他位置。".into());
        }

        let snapshot = NamedTempFile::new_in(folder).map_err(|_| "无法写入所选文件夹")?;
        let path = snapshot.path().to_str().ok_or("无效的仓库路径")?;
        // Older clients do not acquire repository.lock. Wait for any writer
        // already in SQLite, then reserve the write slot through the switch.
        // VACUUM INTO itself requires a separate connection outside a transaction.
        let mut source = store.conn()?;
        let _write_guard =
            db(source.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        db(store.conn()?.execute("VACUUM INTO ?1", [path]))?;
        snapshot
            .as_file()
            .sync_all()
            .map_err(|_| "无法写入仓库数据")?;
        Store(snapshot.path().to_owned()).catalog()?;

        let mut pointer = NamedTempFile::new_in(base).map_err(|_| "无法更新仓库设置")?;
        pointer
            .write_all(location.as_bytes())
            .and_then(|_| pointer.as_file().sync_all())
            .map_err(|_| "无法保存仓库位置")?;
        snapshot
            .persist_noclobber(dest)
            .map_err(|_| "无法创建仓库，目标文件可能已存在")?;
        // Switch only after the new database is durable. Keep the original as a backup.
        pointer
            .persist(base.join(LOCATION))
            .map_err(|_| "已复制数据，但未能切换仓库位置")?;
        Ok(())
    }
}
