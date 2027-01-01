use super::*;
use shellmind_core::config::Store;
use std::path::Path;
fn setup() -> (tempfile::TempDir, Logs) {
    let root = tempfile::tempdir().unwrap();
    let logs = Logs::new(Store(root.path().join("shellmind.db")).into()).unwrap();
    (root, logs)
}
fn files(path: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(path)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|s| s == "txt"))
        .collect()
}
fn no_error(_: bool) {
    panic!("unexpected log failure")
}
#[test]
fn filenames_include_local_time_to_the_second() {
    let time = windows_sys::Win32::Foundation::SYSTEMTIME {
        wYear: 2026,
        wMonth: 2,
        wDay: 8,
        wHour: 9,
        wMinute: 5,
        wSecond: 3,
        ..Default::default()
    };
    assert_eq!(log_name("核心:01", &time), "核心_01_2026-02-08_09-05-03");
}
#[test]
fn automatic_and_partial_manual_logs_preserve_utf8_across_frames() {
    let (root, logs) = setup();
    let k = (10, 1);
    logs.begin(k, "交换机:1".into(), true, Box::new(no_error));
    logs.data(k, b"before\r".to_vec());
    logs.data(k, b"\n".to_vec());
    let path = logs.manual(k, true).unwrap().unwrap();
    assert_eq!(Path::new(&path).parent(), Some(root.path()));
    assert!(
        Path::new(&path)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("交换机_1_")
    );
    for b in "中\x1b[31m文\x1b[0m\x1b]0;title\x07\tOK\r\n".bytes() {
        logs.data(k, vec![b]);
    }
    logs.manual(k, false).unwrap();
    logs.data(k, b"after".to_vec());
    logs.end(k);
    assert!(logs.manual(k, true).is_err());
    logs.shutdown();
    let auto = files(&root.path().join("logs"));
    assert_eq!(auto.len(), 1);
    assert_eq!(
        fs::read_to_string(&auto[0]).unwrap(),
        "before\r\n中文\tOK\r\nafter"
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "中文\tOK\r\n");
}
#[test]
fn sessions_are_isolated_and_reconnect_never_truncates_the_same_date() {
    let (root, logs) = setup();
    for k in [(1, 1), (2, 1), (1, 2)] {
        logs.begin(k, "../A\\B:?".into(), true, Box::new(no_error));
        logs.data(k, format!("{k:?}").into_bytes());
        if k == (1, 1) {
            logs.end(k);
        }
    }
    assert!(logs.manual((1, 1), true).is_err());
    logs.shutdown();
    let auto = files(&root.path().join("logs"));
    assert_eq!(auto.len(), 3);
    let mut outputs: Vec<_> = auto
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect();
    outputs.sort();
    assert_eq!(outputs, ["(1, 1)", "(1, 2)", "(2, 1)"]);
    assert_eq!(stem("NUL.txt"), "_NUL.txt");
}
#[test]
fn local_terminal_only_records_explicit_windows_and_follows_repository() {
    let root = tempfile::tempdir().unwrap();
    let repo = Repository::Managed(root.path().to_owned());
    repo.with_store(Store::init).unwrap();
    let logs = Logs::new(repo.clone()).unwrap();
    let (name, auto) = device(
        &Config::Terminal {
            shell: "cmd".into(),
            cwd: String::new(),
        },
        "",
    );
    assert!(!auto);
    logs.begin((1, 1), name, auto, Box::new(no_error));
    logs.data((1, 1), b"earlier".to_vec());
    let first = logs.manual((1, 1), true).unwrap().unwrap();
    logs.data((1, 1), b"first".to_vec());
    logs.manual((1, 1), false).unwrap();
    let dest = tempfile::tempdir().unwrap();
    repo.relocate(dest.path()).unwrap();
    let second = logs.manual((1, 1), true).unwrap().unwrap();
    logs.data((1, 1), b"second".to_vec());
    logs.shutdown();
    assert!(!root.path().join("logs").exists());
    assert_eq!(Path::new(&second).parent(), Some(dest.path()));
    assert_eq!(fs::read_to_string(first).unwrap(), "first");
    assert_eq!(fs::read_to_string(second).unwrap(), "second");
}
#[test]
fn failed_auto_log_does_not_break_manual_or_later_sessions() {
    let (root, logs) = setup();
    fs::write(root.path().join("logs"), "existing file").unwrap();
    let (tx, rx) = mpsc::channel();
    logs.begin(
        (5, 1),
        "FW".into(),
        true,
        Box::new(move |manual| tx.send(manual).unwrap()),
    );
    let path = logs.manual((5, 1), true).unwrap().unwrap();
    assert!(!rx.try_recv().unwrap());
    logs.data((5, 1), b"still running".to_vec());
    logs.shutdown();
    assert_eq!(fs::read_to_string(path).unwrap(), "still running");
}
#[test]
fn high_volume_output_flushes_on_shutdown() {
    let (root, logs) = setup();
    let start = Instant::now();
    let block = "abcd1234".repeat(2048).into_bytes();
    for id in 1..=5 {
        logs.begin((id, 1), format!("FW{id}"), true, Box::new(no_error));
    }
    for _ in 0..256 {
        for id in 1..=5 {
            logs.data((id, 1), block.clone());
        }
    }
    logs.shutdown();
    eprintln!("20 MiB / 5 log files: {:?}", start.elapsed());
    let paths = files(&root.path().join("logs"));
    assert_eq!(paths.len(), 5);
    for p in paths {
        assert_eq!(fs::metadata(p).unwrap().len(), 4 * 1024 * 1024);
    }
}

#[test]
fn loopback_telnet_records_only_decoded_output_in_both_files() {
    use crate::{Channel, InvokeResponseBody, Sessions, Target, session_channel};
    use std::io::Read;
    let (root, logs) = setup();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let config = Config::Telnet {
        host: "127.0.0.1".into(),
        port,
        user: "".into(),
    };
    let label = device(&config, "出口交换机");
    let (tx, rx) = mpsc::channel();
    let channel = Channel::new(move |body| {
        tx.send(body).unwrap();
        Ok(())
    });
    let sessions = Sessions::default();
    let t = Target {
        session: 8,
        attempt: 1,
    };
    sessions
        .connect(
            t,
            (80, 24),
            config,
            String::new(),
            Store(Default::default()),
            session_channel(channel, logs.clone(), (8, 1), label),
        )
        .unwrap();
    let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(next(),InvokeResponseBody::Json(s) if s.contains("ready")));
    let (mut socket, _) = server.accept().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut exchange = |data: &[u8], expected: &[u8]| {
        socket.write_all(data).unwrap();
        let mut received = Vec::new();
        while received.len() < expected.len() {
            let InvokeResponseBody::Raw(raw) = next() else {
                panic!("expected terminal output")
            };
            sessions
                .ack(t, u32::from_le_bytes(raw[..4].try_into().unwrap()))
                .unwrap();
            received.extend_from_slice(&raw[4..]);
        }
        assert_eq!(received, expected);
    };
    exchange(&[255, 251, 1, b'>'], b">");
    let path = logs.manual((8, 1), true).unwrap().unwrap();
    exchange(b"\x1b[32mready\x1b[0m", b"\x1b[32mready\x1b[0m");
    logs.manual((8, 1), false).unwrap();
    exchange(b"end", b"end");
    sessions.input(t, 1, b"private".to_vec()).unwrap();
    let mut buf = [0; 10];
    socket.read_exact(&mut buf).unwrap();
    assert_eq!(&buf[3..], b"private");
    sessions.stop(t, true).unwrap();
    logs.shutdown();
    let automatic = files(&root.path().join("logs"));
    assert_eq!(automatic.len(), 1);
    assert_eq!(fs::read_to_string(&automatic[0]).unwrap(), ">readyend");
    assert_eq!(fs::read_to_string(path).unwrap(), "ready");
}

#[test]
fn auto_logging_only_applies_to_device_connections() {
    assert_eq!(
        device(
            &Config::Serial {
                device: "COM3".into(),
                baud: 9600,
                bits: 8,
                stops: 1,
                parity: "None".into(),
                flow: "None".into()
            },
            ""
        ),
        ("COM3".into(), true)
    );
    assert_eq!(
        device(
            &Config::SSH {
                host: "fw.test".into(),
                port: 22,
                user: "operator".into(),
                key: None
            },
            ""
        ),
        ("fw.test".into(), true)
    );
    assert!(
        !device(
            &Config::RDP {
                host: "desktop.test".into(),
                port: 3389,
                user: "operator".into(),
                resolution: "auto".into(),
                fullscreen: false
            },
            "RDP"
        )
        .1
    );
}

#[test]
fn blocked_writer_does_not_stall_unrecorded_output_or_exit() {
    let base = tempfile::tempdir().unwrap();
    let repo = Repository::Managed(base.path().to_owned());
    repo.init().unwrap();
    let lock = File::options()
        .read(true)
        .write(true)
        .open(base.path().join("repository.lock"))
        .unwrap();
    lock.lock().unwrap();
    let logs = Logs::new(repo).unwrap();
    logs.begin((1, 1), "local".into(), false, Box::new(no_error));
    let (tx, rx) = mpsc::channel();
    logs.begin(
        (2, 1),
        "remote".into(),
        true,
        Box::new(move |m| tx.send(m).unwrap()),
    );
    let service = logs.clone();
    let (tx, done) = mpsc::channel();
    let task = std::thread::spawn(move || {
        for _ in 0..300 {
            service.data((1, 1), vec![65])
        }
        tx.send(()).unwrap();
        for _ in 0..300 {
            service.data((2, 1), vec![66])
        }
        service.shutdown();
        tx.send(()).unwrap();
    });
    done.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(!rx.recv_timeout(Duration::from_secs(2)).unwrap());
    done.recv_timeout(Duration::from_secs(3)).unwrap();
    lock.unlock().unwrap();
    task.join().unwrap();
    logs.shutdown();
}

#[test]
fn final_flush_failure_clears_only_failed_destination() {
    // A read-only file accepts buffered writes, then rejects flush.
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("readonly.txt");
    fs::write(&path, []).unwrap();
    let good = root.path().join("healthy.txt");
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(Recording {
        auto: AtomicBool::new(true),
        manual: AtomicBool::new(true),
        aborted: AtomicBool::new(false),
        report: Box::new(move |m| tx.send(m).unwrap()),
    });
    let mut cap = Capture {
        name: "FW".into(),
        state: state.clone(),
        parser: vte::Parser::new(),
        plain: Plain::default(),
        files: Files {
            auto: Some(BufWriter::new(File::create(&good).unwrap())),
            manual: Some(BufWriter::new(File::open(&path).unwrap())),
        },
    };
    cap.data(b"first");
    assert!(rx.try_recv().is_err());
    assert!(cap.manual(&Store(path.clone()).into(), false).is_err());
    assert!(rx.try_recv().unwrap());
    assert!(!state.manual.load(Ordering::Acquire));
    cap.data(b"second");
    cap.files.write(None, &state);
    assert_eq!(fs::read(good).unwrap(), b"firstsecond");
    cap.files.auto = Some(BufWriter::new(File::open(path).unwrap()));
    cap.data(b"last");
    cap.files.write(None, &state);
    assert!(!rx.try_recv().unwrap());
    assert!(!state.enabled());
}
