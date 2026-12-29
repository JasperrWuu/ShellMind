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
    db.execute_batch("CREATE TABLE profiles(id INTEGER PRIMARY KEY AUTOINCREMENT,version INTEGER,folder INTEGER,name TEXT,options TEXT); PRAGMA user_version=1;").unwrap();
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
