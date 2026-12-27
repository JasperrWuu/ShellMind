use shellmind_core::config::*;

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
