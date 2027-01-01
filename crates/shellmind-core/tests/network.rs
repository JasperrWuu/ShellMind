use russh::{Channel, ChannelId, Pty, keys::*, server};
use shellmind_core::{Event, Sessions, Target, config::*};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};
struct Echo;
impl server::Handler for Echo {
    type Error = russh::Error;
    async fn auth_password(&mut self, _: &str, pass: &str) -> Result<server::Auth, Self::Error> {
        Ok(if pass == "test-only" {
            server::Auth::Accept
        } else {
            server::Auth::reject()
        })
    }
    async fn auth_publickey(
        &mut self,
        _: &str,
        _: server::VerifiedPublicKey<'_>,
    ) -> Result<server::Auth, Self::Error> {
        Ok(server::Auth::Accept)
    }
    async fn channel_open_session(
        &mut self,
        _: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }
    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: &[(Pty, u32)],
        s: &mut server::Session,
    ) -> Result<(), Self::Error> {
        s.channel_success(id)?;
        Ok(())
    }
    async fn shell_request(
        &mut self,
        id: ChannelId,
        s: &mut server::Session,
    ) -> Result<(), Self::Error> {
        s.data(id, b"banner".to_vec())?;
        s.channel_success(id)?;
        Ok(())
    }
    async fn data(
        &mut self,
        id: ChannelId,
        bytes: &[u8],
        s: &mut server::Session,
    ) -> Result<(), Self::Error> {
        s.data(id, bytes.to_vec())?;
        Ok(())
    }
}
fn events(s: &Sessions, t: Target, c: Config, store: Store) -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    s.connect(t, (80, 24), c, "test-only".into(), store, move |e| {
        tx.send(e).is_ok()
    })
    .unwrap();
    rx
}
fn next(rx: &mpsc::Receiver<Event>) -> Event {
    rx.recv_timeout(Duration::from_secs(10)).unwrap()
}
#[test]
fn ssh_trust_auth_echo_rotation() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store(tmp.path().join("test.db"));
    store.init().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let socket = tokio::net::TcpListener::from_std(listener).unwrap();
                let mut host_key =
                    PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
                for attempt in 1..=4 {
                    if attempt == 4 {
                        host_key = PrivateKey::random(
                            &mut rand::rng(),
                            Algorithm::Ecdsa {
                                curve: EcdsaCurve::NistP256,
                            },
                        )
                        .unwrap()
                    }
                    let mut config = server::Config::default();
                    config.keys = vec![host_key.clone()];
                    // Model endpoints with a single supported KEX and cipher.
                    if attempt == 2 {
                        config.preferred.kex = vec![russh::kex::DH_G14_SHA256].into();
                        config.preferred.cipher = vec![russh::cipher::AES_128_CTR].into();
                    } else if attempt >= 3 {
                        config.preferred.kex = vec![russh::kex::ECDH_SHA2_NISTP256].into();
                        config.preferred.cipher = vec![russh::cipher::AES_128_GCM].into();
                    }
                    let (stream, _) = socket.accept().await.unwrap();
                    if let Ok(running) = server::run_stream(Arc::new(config), stream, Echo).await {
                        let _ = running.await;
                    }
                }
            })
    });
    let sessions = Sessions::default();
    let path = tmp.path().join("id");
    let k = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    std::fs::write(&path, k.to_openssh(Default::default()).unwrap().as_bytes()).unwrap();
    for attempt in 1..=4 {
        if attempt == 3 {
            let encrypted = k.encrypt(&mut rand::rng(), "test-only").unwrap();
            std::fs::write(
                &path,
                encrypted.to_openssh(Default::default()).unwrap().as_bytes(),
            )
            .unwrap();
        }
        let t = Target {
            session: 1,
            attempt,
        };
        let rx = events(
            &sessions,
            t,
            Config::SSH {
                host: "127.0.0.1".into(),
                port,
                user: "test".into(),
                key: matches!(attempt, 2 | 3).then(|| path.display().to_string()),
            },
            store.clone(),
        );
        if attempt == 1 {
            assert!(matches!(next(&rx),Event::Trust(_,fp) if fp.starts_with("SHA256:")));
            sessions.answer(t, true).unwrap();
        }
        if attempt == 4 {
            assert!(matches!(next(&rx),Event::End(Some(e)) if e.contains("密钥已变更")));
            break;
        }
        match next(&rx) {
            Event::Ready => {}
            Event::End(e) => panic!("{e:?}"),
            _ => panic!(),
        }
        assert!(matches!(next(&rx),Event::Bytes(1,b) if b==b"banner"));
        sessions.ack(t, 1).unwrap();
        sessions.input(t, 1, b"hello".to_vec()).unwrap();
        assert!(matches!(next(&rx),Event::Bytes(_,b) if b==b"hello"));
        sessions.stop(t, false).unwrap();
    }
}
#[test]
fn ssh_preserves_early_handshake_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut id = [0; 4];
        stream.read_exact(&mut id).unwrap();
        assert_eq!(&id, b"SSH-");
    });
    let sessions = Sessions::default();
    let t = Target {
        session: 2,
        attempt: 1,
    };
    let rx = events(
        &sessions,
        t,
        Config::SSH {
            host: "127.0.0.1".into(),
            port,
            user: "test".into(),
            key: None,
        },
        Store(Default::default()),
    );
    let Event::End(Some(error)) = next(&rx) else {
        panic!("unexpected successful SSH handshake");
    };
    assert!(
        error.contains("对端") || error.starts_with("SSH 连接失败，"),
        "{error}"
    );
    sessions.stop(t, true).unwrap();
    server.join().unwrap();
}
#[test]
fn telnet_waits_for_last_ack_but_stop_cancels_that_wait() {
    let sessions = Sessions::default();
    for (session, cancel) in [(1, false), (2, true)] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"!").unwrap();
        });
        let t = Target {
            session,
            attempt: 1,
        };
        let rx = events(
            &sessions,
            t,
            Config::Telnet {
                user: String::new(),
                host: "127.0.0.1".into(),
                port,
            },
            Store(Default::default()),
        );
        assert!(matches!(next(&rx), Event::Ready));
        assert!(matches!(next(&rx), Event::Bytes(1, data) if data == b"!"));
        server.join().unwrap();
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        if cancel {
            sessions.stop(t, true).unwrap();
        } else {
            sessions.ack(t, 1).unwrap();
        }
        assert!(matches!(next(&rx), Event::End(None)));
        if !cancel {
            sessions.stop(t, true).unwrap();
        }
    }
}
#[test]
fn telnet_loopback() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.write_all(b"Username: ").unwrap();
        let mut username = [0; 10];
        stream.read_exact(&mut username).unwrap();
        assert_eq!(&username, b"operator\r\n");
        stream.write_all(b"Password: ").unwrap();
        let mut password = [0; 11];
        stream.read_exact(&mut password).unwrap();
        assert_eq!(&password, b"test-only\r\n");
        stream.write_all(&[255, 251, 1, 65]).unwrap();
        let mut buf = [0; 6];
        stream.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [255, 253, 1, 66, 13, 10]);
    });
    let sessions = Sessions::default();
    let t = Target {
        session: 3,
        attempt: 1,
    };
    let rx = events(
        &sessions,
        t,
        Config::Telnet {
            user: "operator".into(),
            host: "127.0.0.1".into(),
            port,
        },
        Store(Default::default()),
    );
    assert!(matches!(next(&rx), Event::Ready));
    let mut output = vec![];
    while !output.ends_with(b"A") {
        let Event::Bytes(seq, b) = next(&rx) else {
            panic!()
        };
        output.extend(b);
        sessions.ack(t, seq).unwrap();
    }
    assert_eq!(output, b"Username: Password: A");
    sessions.input(t, 1, vec![66, 13]).unwrap();
    server.join().unwrap();
    sessions.stop(t, true).unwrap();
}
