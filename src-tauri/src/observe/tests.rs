use super::*;
#[test]
fn real_loopback_telnet_command_and_manual_sequence() {
    use shellmind_core::config::{Config, Store};
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let h = Hub::default();
    let tap = h.tap(T, false);
    let sessions = Sessions::default();
    let (tx, rx) = std::sync::mpsc::channel();
    sessions
        .connect(
            T,
            (80, 24),
            Config::Telnet {
                host: "127.0.0.1".into(),
                port: server.local_addr().unwrap().port(),
                user: String::new(),
            },
            String::new(),
            Store(Default::default()),
            move |e| {
                tap(&e);
                tx.send(e).is_ok()
            },
        )
        .unwrap();
    let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(next(), Event::Ready));
    let (mut peer, _) = server.accept().unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    let receive = |stream: &mut std::net::TcpStream, bytes: &[u8]| {
        stream.write_all(bytes).unwrap();
        let mut size = 0;
        while size < bytes.len() {
            let Event::Bytes(seq, data) = next() else {
                panic!("unexpected event")
            };
            size += data.len();
            sessions.ack(T, seq).unwrap();
            h.ack(T, seq, "<SW1>".into())
        }
        settle(&h)
    };
    receive(&mut peer, b"<SW1>");
    let id = h
        .execute(request(), 0, false, |bytes, permit| {
            sessions.automation(T, bytes, permit)
        })
        .unwrap();
    let mut sent = [0; 17];
    peer.read_exact(&mut sent).unwrap();
    assert_eq!(&sent, b"display version\r\n");
    receive(&mut peer, b"display version\r\nLabOS 1.0\r\n<SW1>");
    let v = h.poll(id, |_, _| panic!()).unwrap();
    assert_eq!(v["status"], "completed");
    let tape = h.tape(T).unwrap();
    wait(&tape, v["outputRange"]["lastSeq"].as_u64().unwrap() as u32);
    let page = tape
        .page(&Query {
            command_id: Some(id),
            ..Default::default()
        })
        .unwrap();
    assert!(page.to_string().contains("LabOS"));
    h.release("test");
    h.manual(T, || sessions.input(T, 1, b"q".to_vec())).unwrap();
    let mut one = [0];
    peer.read_exact(&mut one).unwrap();
    assert_eq!(&one, b"q");
    sessions.stop(T, true).unwrap()
}
const T: Target = Target {
    session: 17,
    attempt: 1,
};
fn request() -> Request {
    Request {
        run: "test".into(),
        target: T,
        request_id: "once".into(),
        command: "display version".into(),
        timeout_ms: 1000,
        paging: false,
        expected_seq: None,
    }
}
fn wait(t: &Tape, n: u32) {
    for _ in 0..200 {
        if t.high() >= n {
            return;
        }
        std::thread::sleep(Duration::from_millis(5))
    }
    panic!("spool behind");
}
fn settle(h: &Hub) {
    h.0.lock().unwrap().tabs.get_mut(&T).unwrap().changed = Instant::now() - Duration::from_secs(1)
}
#[test]
fn stable_pages_across_clear_and_background_output() {
    let h = Hub::default();
    let tap = h.tap(T, false);
    tap(&Event::Ready);
    let chinese = "交换机".as_bytes();
    tap(&Event::Bytes(1, chinese[..4].to_vec()));
    tap(&Event::Bytes(2, chinese[4..].to_vec()));
    tap(&Event::Bytes(
        3,
        b"\x1b[2J\x1b[8mhidden\x1b[28m\npass".to_vec(),
    ));
    tap(&Event::Bytes(4, b"word=DO_NOT_STORE\r\n<SW1>".to_vec()));
    let tape = h.tape(T).unwrap();
    wait(&tape, 4);
    let mut query = Query {
        limit: 2,
        ..Default::default()
    };
    let a = tape.page(&query).unwrap();
    assert!(
        a["redacted"] == true
            && !a.to_string().contains("hidden")
            && !a.to_string().contains("DO_NOT_STORE")
    );
    assert_eq!(a["entries"][0]["kind"], "redraw");
    tap(&Event::Bytes(5, b"next".to_vec()));
    wait(&tape, 5);
    query.until = Some(4);
    query.cursor = Some(a["nextCursor"].as_u64().unwrap() as u32);
    let b = tape.page(&query).unwrap();
    assert_eq!(
        b["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["text"].as_str().unwrap())
            .collect::<String>(),
        "交换机"
    );
    assert_eq!(b["hasMore"], false);
    let next = tape
        .page(&Query {
            cursor: Some(4),
            forward: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(next["entries"][0]["text"], "next");
    tap(&Event::End(None));
    let other = Target { attempt: 2, ..T };
    h.tap(other, false)(&Event::Ready);
    assert_eq!(h.tape(other).unwrap().high(), 0);
    assert!(h.execute(request(), 1, false, |_, _| panic!()).is_err());
    h.forget(T.session);
    assert!(h.tape(T).is_err());
}
#[test]
fn missing_sequences_are_never_reported_as_complete() {
    let t = Tape::new();
    t.push(1, b"abc", None);
    t.push(4, b"\r\nend", None);
    wait(&t, 4);
    assert_eq!(t.page(&Query::default()).unwrap()["gaps"], json!([[2, 3]]))
}
#[test]
fn lease_idempotency_prompt_and_revoke() {
    let h = Hub::default();
    let tap = h.tap(T, false);
    tap(&Event::Ready);
    tap(&Event::Bytes(1, b"<SW1>".to_vec()));
    h.ack(T, 1, "<SW1>".into());
    settle(&h);
    let id = h
        .execute(request(), 0, false, |b, _| {
            assert_eq!(b, b"display version\r");
            Ok(())
        })
        .unwrap();
    tap(&Event::Bytes(2, b"Error: invalid\r\n<SW1>".to_vec()));
    h.ack(T, 2, "<SW1>".into());
    settle(&h);
    assert_eq!(h.execute(request(), 1, false, |_, _| panic!()).unwrap(), id);
    assert!(
        h.execute(
            Request {
                command: "display clock".into(),
                ..request()
            },
            1,
            true,
            |_, _| panic!()
        )
        .is_err()
    );
    assert!(h.manual(T, || panic!()).is_err());
    let mut result = h.poll(id, |_, _| panic!()).unwrap();
    assert_eq!(result["status"], "completed");
    let tape = h.tape(T).unwrap();
    wait(&tape, 2);
    let page = tape
        .page(&Query {
            command_id: Some(id),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(page["entries"].as_array().unwrap().len(), 1);
    summarize(
        &mut result,
        &page,
        page["entries"][0]["text"].as_str().unwrap(),
        false,
    );
    assert_eq!(result["outcome"], "failed");
    let mut permit = None;
    let next = h
        .execute(
            Request {
                request_id: "next".into(),
                ..request()
            },
            1,
            false,
            |_, valid| {
                permit = Some(valid);
                Ok(())
            },
        )
        .unwrap();
    h.release("test");
    assert!(!permit.unwrap().load(Ordering::Acquire));
    assert_eq!(
        h.poll(next, |_, _| panic!()).unwrap()["status"],
        "cancelled"
    );
    assert!(h.manual(T, || Ok(())).is_ok());
}
#[test]
fn policy_and_interactive_boundaries() {
    assert_eq!(risk(true, "display version"), "review");
    assert_eq!(risk(false, "display version | reboot"), "review");
    assert_eq!(risk(false, "system-view"), "change");
    for s in ["#", "not a prompt >", "password:", "<SW>display version"] {
        assert!(!prompt_ok(s))
    }
    for s in [
        "<SW1>",
        "[SW1-GigabitEthernet0/0/1]",
        "r1(config)#",
        r"PS C:\Test Folder>",
        "user@host:~$",
    ] {
        assert!(prompt_ok(s), "{s}")
    }
    let h = Hub::default();
    let tap = h.tap(T, false);
    tap(&Event::Ready);
    tap(&Event::Bytes(1, b"sw#".to_vec()));
    h.ack(T, 1, "sw#".into());
    settle(&h);
    for cmd in ["reload", "show clock\rreload", "configure terminal"] {
        assert!(
            h.execute(
                Request {
                    command: cmd.into(),
                    ..request()
                },
                0,
                true,
                |_, _| panic!()
            )
            .is_err()
        )
    }
    let id = h
        .execute(
            Request {
                paging: true,
                ..request()
            },
            0,
            false,
            |_, _| Ok(()),
        )
        .unwrap();
    tap(&Event::Bytes(2, b"--More--".to_vec()));
    h.ack(T, 2, "--More--".into());
    settle(&h);
    let mut writes = 0;
    h.poll(id, |_, _| {
        writes += 1;
        Ok(())
    })
    .unwrap();
    h.poll(id, |_, _| panic!()).unwrap();
    assert_eq!(writes, 1);
    tap(&Event::Bytes(3, b"Password:".to_vec()));
    h.ack(T, 3, "Password:".into());
    settle(&h);
    assert_eq!(
        h.poll(id, |_, _| panic!()).unwrap()["status"],
        "waiting_input"
    );
}
