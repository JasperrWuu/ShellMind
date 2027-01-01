use shellmind_core::config::*;

#[cfg(windows)]
#[test]
fn saved_credentials_follow_the_login_and_are_never_serialized() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store(dir.path().join("credentials.db"));
    store.init().unwrap();
    let secret = "test-only-密碼-🚀";
    for config in [
        Config::SSH {
            host: "example".into(),
            port: 22,
            user: "operator".into(),
            key: None,
        },
        Config::SSH {
            host: "example".into(),
            port: 22,
            user: "operator".into(),
            key: Some("key-file".into()),
        },
        Config::Telnet {
            host: "example".into(),
            port: 23,
            user: "operator".into(),
        },
        Config::RDP {
            host: "example".into(),
            port: 3389,
            user: "operator".into(),
            resolution: "auto".into(),
            fullscreen: false,
        },
    ] {
        let profile = Profile {
            id: 0,
            version: 0,
            folder: 1,
            name: "demo".into(),
            config,
        };
        let saved = store
            .save_with_secret(profile, Some(secret.into()))
            .unwrap();
        let snapshot = serde_json::to_value(store.catalog().unwrap()).unwrap();
        assert_eq!(snapshot["profiles"][0]["hasSecret"], true);
        assert_eq!(
            snapshot["profiles"][0],
            serde_json::to_value(&saved).unwrap()
        );
        assert!(!snapshot.to_string().contains(secret));
        let mut p = saved.profile;
        let id = p.id;
        let login = |version| Some(SavedLogin { id, version });
        let bytes = std::fs::read(&store.0).unwrap();
        assert!(!bytes.windows(secret.len()).any(|v| v == secret.as_bytes()));
        store.init().unwrap();
        assert_eq!(
            store.login_secret(&p.config, None, login(1)).unwrap(),
            secret
        );
        if matches!(p.config, Config::Telnet { .. }) {
            let edit = serde_json::from_value(snapshot["profiles"][0].clone()).unwrap();
            assert!(
                store
                    .save_with_secret(edit, Some("bad\tvalue".into()))
                    .is_err()
            );
            assert_eq!(
                store.login_secret(&p.config, None, login(1)).unwrap(),
                secret
            );
        }
        let mut other = p.config.clone();
        match &mut other {
            Config::RDP { host, .. } => *host = "elsewhere".into(),
            Config::SSH { key, .. } if key.is_some() => *key = None,
            Config::SSH { user, .. } => *user = "other".into(),
            Config::Telnet { port, .. } => *port = 2323,
            _ => unreachable!(),
        }
        assert!(store.login_secret(&other, None, login(1)).is_err());
        p.name = "renamed".into();
        if let Config::RDP {
            resolution,
            fullscreen,
            ..
        } = &mut p.config
        {
            *resolution = "1920x1080".into();
            *fullscreen = true;
        }
        let mut p = store.save(p).unwrap();
        assert!(store.login_secret(&p.config, None, login(1)).is_err());
        assert_eq!(
            store.login_secret(&p.config, None, login(2)).unwrap(),
            secret
        );
        p.config = other;
        let changed = store.save_with_secret(p, None).unwrap();
        assert!(!changed.has_secret);
        let p = store
            .save_with_secret(changed.profile, Some("new".into()))
            .unwrap()
            .profile;
        assert_eq!(
            store.login_secret(&p.config, None, login(4)).unwrap(),
            "new"
        );
        let cleared = store.save_with_secret(p, Some(String::new())).unwrap();
        assert!(!cleared.has_secret);
        let p = store
            .save_with_secret(cleared.profile, Some("again".into()))
            .unwrap()
            .profile;
        store.delete(id, p.version).unwrap();
        let db = rusqlite::Connection::open(&store.0).unwrap();
        let count: i64 = db
            .query_row("SELECT count(*) FROM profile_secrets", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[test]
fn migration_keeps_old_profiles_and_invalid_secret_rolls_back_edits() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store(dir.path().join("migration.db"));
    let config = Config::Telnet {
        host: "example".into(),
        port: 23,
        user: "operator".into(),
    };
    let db = rusqlite::Connection::open(&store.0).unwrap();
    db.execute_batch("CREATE TABLE folders(id INTEGER PRIMARY KEY AUTOINCREMENT,parent INTEGER REFERENCES folders(id),name TEXT,normalized TEXT,UNIQUE(parent,normalized));
    INSERT INTO folders VALUES(1,NULL,'Sessions','sessions');
    CREATE TABLE known_hosts(host TEXT,port INTEGER,key BLOB NOT NULL,PRIMARY KEY(host,port));
    CREATE TABLE profiles(id INTEGER PRIMARY KEY AUTOINCREMENT,version INTEGER,folder INTEGER REFERENCES folders(id),name TEXT,options TEXT); PRAGMA user_version=1;").unwrap();
    db.execute(
        "INSERT INTO profiles VALUES (1,1,1,'original',?)",
        [serde_json::to_string(&config).unwrap()],
    )
    .unwrap();
    store.init().unwrap();
    let snapshot = serde_json::to_value(store.catalog().unwrap()).unwrap();
    assert_eq!(snapshot["profiles"][0]["hasSecret"], false);
    let mut p: Profile = serde_json::from_value(snapshot["profiles"][0].clone()).unwrap();
    p.name = "updated".into();
    assert!(store.save_with_secret(p, Some("invalid\0".into())).is_err());
    assert_eq!(
        serde_json::to_value(store.catalog().unwrap()).unwrap(),
        snapshot
    );
    assert_eq!(store.login_secret(&config, None, None).unwrap(), "");
}

#[test]
fn configuration_versions_and_trust_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store(dir.path().join("test.db"));
    store.init().unwrap();
    let folder = store.folder(1, "Office".into()).unwrap();
    assert!(store.folder(1, " OFFICE ".into()).is_err());
    let config = Config::SSH {
        host: "Test.Example".into(),
        port: 22,
        user: "operator".into(),
        key: None,
    };
    let mut p = store
        .save(Profile {
            id: 0,
            version: 0,
            folder,
            name: "demo".into(),
            config,
        })
        .unwrap();
    let id = p.id;
    p.name = "updated".into();
    let p = store.save(p).unwrap();
    assert!(store.delete(id, 1).is_err());
    assert!(
        store
            .trusted("Test.Example", 22, b"original", true)
            .unwrap()
    );
    store.init().unwrap();
    let snapshot = serde_json::to_string(&store.catalog().unwrap()).unwrap();
    assert!(snapshot.contains("updated") && !snapshot.contains("secret"));
    store.delete(id, p.version).unwrap();
    assert!(store.save(p).is_err());
    assert!(
        store
            .trusted("test.example.", 22, b"original", false)
            .unwrap()
    );
    assert!(store.trusted("test.example", 22, b"changed", true).is_err());
    assert!(
        !store
            .trusted("test.example", 2222, b"original", false)
            .unwrap()
    );
}
#[test]
fn reject_secrets_and_invalid_targets() {
    assert!(
        serde_json::from_str::<Config>(
            r#"{"kind":"SSH","host":"demo","port":22,"user":"a","key":null,"password":"bad"}"#
        )
        .is_err()
    );
    for host in ["invalid host", "a:22", "host\nother", "", "a..b"] {
        assert!(canonical(host).is_err())
    }
    assert_eq!(canonical("2001:db8::1").unwrap(), "2001:db8::1");
    let serial = Config::Serial {
        device: "COM3".into(),
        baud: 115200,
        bits: 8,
        stops: 1,
        flow: "None".into(),
        parity: "Even".into(),
    };
    serial.validate().unwrap();
    assert!(shellmind_core::ports().is_ok());
}

#[test]
fn deleting_a_folder_keeps_its_contents_and_rolls_back_name_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store(dir.path().join("folders.db"));
    store.init().unwrap();
    let a = store.folder(1, "A".into()).unwrap();
    let b = store.folder(1, "B".into()).unwrap();
    let child = store.folder(a, "B".into()).unwrap();
    assert!(store.rename_folder(a, 1, "A", " b ".into()).is_err());
    assert!(
        store
            .rename_folder(1, 0, "Sessions", "root".into())
            .is_err()
    );
    assert!(store.delete_folder(1, 0, "Sessions").is_err());
    let profile = store
        .save(Profile {
            id: 0,
            name: "Terminal".into(),
            folder: a,
            version: 0,
            config: Config::Terminal {
                shell: "PowerShell".into(),
                cwd: String::new(),
            },
        })
        .unwrap();
    assert!(store.delete_folder(a, 1, "A").is_err());
    let data = serde_json::to_value(store.catalog().unwrap()).unwrap();
    assert_eq!(data["profiles"][0]["folder"], a);
    store.rename_folder(b, 1, "B", " C ".into()).unwrap();
    assert!(store.delete_folder(b, 1, "B").is_err());
    assert!(store.rename_folder(b, 1, "B", "D".into()).is_err());
    store.delete_folder(a, 1, "A").unwrap();
    let data = serde_json::to_value(store.catalog().unwrap()).unwrap();
    assert_eq!(data["folders"][1], serde_json::json!([b, 1, "C"]));
    assert_eq!(data["folders"][2], serde_json::json!([child, 1, "B"]));
    assert_eq!(data["profiles"][0]["folder"], 1);
    assert!(store.save(profile).is_err());
}

#[test]
fn promoting_a_child_can_reuse_the_deleted_folders_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store(dir.path().join("folders.db"));
    store.init().unwrap();
    let parent = store.folder(1, "Lab".into()).unwrap();
    let child = store.folder(parent, "lab".into()).unwrap();
    store.delete_folder(parent, 1, "Lab").unwrap();
    let snapshot = serde_json::to_value(store.catalog().unwrap()).unwrap();
    assert_eq!(snapshot["folders"][1], serde_json::json!([child, 1, "lab"]));
}

#[test]
fn repository_relocation_includes_preferences_and_trust_without_overwriting() {
    let base = tempfile::tempdir().unwrap();
    let first = Repository::Managed(base.path().to_owned());
    let background = first.clone();
    let dest = base.path().join("新仓库");
    std::fs::create_dir(&dest).unwrap();
    let config = Config::Telnet {
        host: "example.test".into(),
        port: 23,
        user: "test".into(),
    };
    let id = first
        .with_store(|s| {
            s.init()?;
            s.save_appearance(None, r#"{"font":"Consolas"}"#.into())?;
            s.trusted("example.test", 22, b"key", true)?;
            let folder = s.folder(1, "Lab".into())?;
            Ok(s.save_with_secret(
                Profile {
                    id: 0,
                    name: "test".into(),
                    version: 0,
                    folder,
                    config: config.clone(),
                },
                Some("test-only".into()),
            )?
            .profile
            .id)
        })
        .unwrap();
    first.relocate(&dest).unwrap();
    assert!(first.relocate(base.path()).is_err());
    background
        .with_store(|s| {
            assert_eq!(s.0, dest.join("shellmind.db"));
            assert_eq!(s.appearance()?.as_deref(), Some(r#"{"font":"Consolas"}"#));
            assert!(s.trusted("example.test", 22, b"key", false)?);
            assert_eq!(
                s.login_secret(&config, None, Some(SavedLogin { id, version: 1 }))?,
                "test-only"
            );
            s.save_appearance(Some(r#"{"font":"Consolas"}"#), "{}".into())
        })
        .unwrap();
    assert_ne!(
        Store(base.path().join("shellmind.db"))
            .appearance()
            .unwrap()
            .unwrap(),
        "{}"
    );
    let restarted = Repository::Managed(base.path().to_owned());
    assert_eq!(
        restarted.with_store(Store::appearance).unwrap().unwrap(),
        "{}"
    );
    std::fs::rename(dest.join("shellmind.db"), dest.join("offline.db")).unwrap();
    assert!(restarted.with_store(Store::init).is_err());
    assert!(!dest.join("shellmind.db").exists());
    std::fs::write(dest.join("shellmind.db"), []).unwrap();
    assert!(restarted.with_store(Store::init).is_err());
    assert_eq!(
        std::fs::metadata(dest.join("shellmind.db")).unwrap().len(),
        0
    );
}

#[test]
fn relocation_waits_for_a_background_write_and_preserves_the_previous_store() {
    use std::{sync::mpsc, thread, time::Duration};
    let base = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let repo = Repository::Managed(base.path().to_owned());
    repo.with_store(Store::init).unwrap();
    let (tx, ready) = mpsc::channel();
    thread::scope(|scope| {
        repo.with_store(|s| {
            scope.spawn(|| {
                let moved = repo.relocate(dest.path());
                tx.send(moved).unwrap();
            });
            assert!(matches!(
                ready.recv_timeout(Duration::from_millis(100)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            s.save_appearance(None, r#"{"size":18}"#.into())
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    });
    assert_eq!(
        repo.with_store(Store::appearance).unwrap().as_deref(),
        Some(r#"{"size":18}"#)
    );
    repo.with_store(|s| s.save_appearance(Some(r#"{"size":18}"#), "{}".into()))
        .unwrap();
    assert_eq!(
        Store(base.path().join("shellmind.db"))
            .appearance()
            .unwrap()
            .as_deref(),
        Some(r#"{"size":18}"#)
    );
}

#[test]
fn relocation_includes_an_inflight_write_from_a_legacy_connection() {
    use std::{sync::mpsc, thread, time::Duration};
    let base = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let repo = Repository::Managed(base.path().to_owned());
    repo.with_store(Store::init).unwrap();
    // Older processes do not know about repository.lock.
    let mut db = rusqlite::Connection::open(base.path().join("shellmind.db")).unwrap();
    let write = db.transaction().unwrap();
    write
        .execute("INSERT INTO appearance VALUES(1, '{}')", [])
        .unwrap();
    let (tx, ready) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| tx.send(repo.relocate(dest.path())).unwrap());
        let result = ready.recv_timeout(Duration::from_millis(100));
        write.commit().unwrap();
        assert!(matches!(result, Err(mpsc::RecvTimeoutError::Timeout)));
        ready.recv_timeout(Duration::from_secs(6)).unwrap().unwrap();
    });
    assert_eq!(
        repo.with_store(Store::appearance).unwrap().as_deref(),
        Some("{}")
    );
}

#[cfg(windows)]
#[test]
fn failed_pointer_switch_keeps_current_repository_and_new_copy_intact() {
    use std::{fs::File, os::windows::fs::OpenOptionsExt};
    let base = tempfile::tempdir().unwrap();
    let current = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let repo = Repository::Managed(base.path().to_owned());
    repo.with_store(Store::init).unwrap();
    repo.relocate(current.path()).unwrap();
    repo.with_store(|s| s.save_appearance(None, "{}".into()))
        .unwrap();
    // Simulate a second application denying replacement of the pointer file.
    let _held = File::options()
        .read(true)
        .share_mode(1)
        .open(base.path().join("repository.txt"))
        .unwrap();
    assert!(repo.relocate(dest.path()).is_err());
    repo.with_store(|s| {
        assert_eq!(s.0, current.path().join("shellmind.db"));
        assert_eq!(s.appearance()?.as_deref(), Some("{}"));
        Ok(())
    })
    .unwrap();
    assert_eq!(
        Store(dest.path().join("shellmind.db"))
            .appearance()
            .unwrap()
            .as_deref(),
        Some("{}")
    );
}

#[test]
fn startup_rejects_foreign_or_broken_databases_without_writes() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store(temp.path().join("test.db"));
    let db = rusqlite::Connection::open(&store.0).unwrap();
    db.execute_batch("CREATE TABLE other(id INTEGER)").unwrap();
    drop(db);
    let old = std::fs::read(&store.0).unwrap();
    assert!(store.init().is_err());
    assert_eq!(old, std::fs::read(&store.0).unwrap());

    let store = Store(temp.path().join("v2.db"));
    store.init().unwrap();
    let db = rusqlite::Connection::open(&store.0).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    store.init().unwrap(); // A complete schema never takes a write lock.
    db.execute_batch("ROLLBACK; DROP TABLE known_hosts")
        .unwrap();
    assert!(store.init().is_err());
}
#[test]
fn early_v2_adds_preferences_once_and_keeps_backup() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store(temp.path().join("old.db"));
    store.init().unwrap();
    store.trusted("host", 22, b"key", true).unwrap();
    rusqlite::Connection::open(&store.0)
        .unwrap()
        .execute_batch("DROP TABLE appearance")
        .unwrap();
    store.init().unwrap();
    store.init().unwrap();
    assert!(store.trusted("host", 22, b"key", false).unwrap());
    assert_eq!(store.appearance().unwrap(), None);
    let backups: Vec<_> = std::fs::read_dir(temp.path())
        .unwrap()
        .flatten()
        .filter(|p| p.path().extension().is_some_and(|x| x == "bak"))
        .collect();
    assert_eq!(backups.len(), 1);
    assert!(
        Store(backups[0].path())
            .trusted("host", 22, b"key", false)
            .unwrap()
    );
}

#[test]
fn stale_preferences_never_overwrite_another_windows_commands() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store(dir.path().join("prefs.db"));
    s.init().unwrap();
    s.save_appearance(None, "{}".into()).unwrap();
    let a = s.appearance().unwrap();
    let b = s.appearance().unwrap();
    let command = r#"{"commands":[{"name":"one","text":"show"}]}"#;
    s.save_appearance(a.as_deref(), command.into()).unwrap();
    assert!(
        s.save_appearance(b.as_deref(), r#"{"size":17}"#.into())
            .is_err()
    );
    assert!(s.save_appearance(None, "{}".into()).is_err());
    assert_eq!(s.appearance().unwrap().as_deref(), Some(command));
}

#[test]
#[ignore = "manual release timing with a synthetic repository"]
fn init_cost() {
    let d = tempfile::tempdir().unwrap();
    let s = Store(d.path().join("z.db"));
    s.init().unwrap();
    {
        let mut c = rusqlite::Connection::open(&s.0).unwrap();
        let tx = c.transaction().unwrap();
        for i in 2..=201 {
            tx.execute(
                "INSERT INTO folders VALUES(?1,1,?2,?2)",
                rusqlite::params![i, i.to_string()],
            )
            .unwrap();
        }
        for i in 0..2000 {
            tx.execute(
                "INSERT INTO profiles (version,folder,name,options) VALUES (1,1,?1,?2)",
                rusqlite::params![
                    format!("term{i}"),
                    r#"{"kind":"Terminal","shell":"cmd","cwd":""}"#
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    fn bench<T>(label: &str, mut f: impl FnMut() -> T) {
        std::hint::black_box(f());
        let mut ms = vec![];
        for _ in 0..21 {
            let t = std::time::Instant::now();
            std::hint::black_box(f());
            ms.push(t.elapsed().as_micros())
        }
        ms.sort();
        eprintln!(
            "{label} 21x us min p50 p95 max {} {} {} {}",
            ms[0], ms[10], ms[19], ms[20]
        );
    }
    let repo = Repository::Managed(d.path().to_path_buf());
    let store = Store(d.path().join("shellmind.db"));
    std::fs::copy(&s.0, &store.0).unwrap();
    bench("init", || repo.init().unwrap());
    bench("appearance", || repo.with_store(Store::appearance).unwrap());
    bench("catalog+json", || {
        serde_json::to_vec(&repo.with_store(Store::catalog).unwrap()).unwrap()
    });
}
