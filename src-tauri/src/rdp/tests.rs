use super::*;
use ironrdp::connector::DesktopSize;
use ironrdp_server::{
    BitmapUpdate, Credentials, DisplayContext, DisplayUpdate, KeyboardEvent, MouseEvent,
    PixelFormat, RdpServer, RdpServerDisplay, RdpServerDisplayUpdates, RdpServerInputHandler,
    ServerResult, TlsIdentityCtx,
};
use std::{
    num::{NonZeroU16, NonZeroUsize},
    time::Duration,
};
use tokio::time::{sleep, timeout};

struct TestDesktop;
struct Keys(Arc<AtomicU32>);
impl RdpServerInputHandler for Keys {
    fn keyboard(&mut self, event: KeyboardEvent) {
        match event {
            KeyboardEvent::Pressed {
                code: 0x5b,
                extended: true,
                ..
            } => {
                self.0.fetch_or(1, Ordering::Relaxed);
            }
            KeyboardEvent::Released {
                code: 0x5b,
                extended: true,
                ..
            } => {
                self.0.fetch_or(2, Ordering::Relaxed);
            }
            _ => {}
        }
    }
    fn mouse(&mut self, event: MouseEvent) {
        if matches!(event, MouseEvent::Move { x: 120, y: 40 }) {
            self.0.fetch_or(4, Ordering::Relaxed);
        }
    }
}
#[async_trait::async_trait]
impl RdpServerDisplay for TestDesktop {
    async fn size(&mut self) -> DesktopSize {
        DesktopSize {
            width: 800,
            height: 600,
        }
    }
    async fn updates(
        &mut self,
        _: DisplayContext,
    ) -> ServerResult<Box<dyn RdpServerDisplayUpdates>> {
        Ok(Box::new(Self))
    }
}
#[async_trait::async_trait]
impl RdpServerDisplayUpdates for TestDesktop {
    async fn next_update(&mut self) -> ServerResult<Option<DisplayUpdate>> {
        sleep(Duration::from_millis(40)).await;
        let edge = NonZeroU16::new(64).unwrap();
        Ok(Some(DisplayUpdate::Bitmap(BitmapUpdate {
            x: 0,
            y: 0,
            width: edge,
            height: edge,
            format: PixelFormat::BgrA32,
            data: [20, 80, 200, 255].repeat(64 * 64).into(),
            stride: NonZeroUsize::new(256).unwrap(),
        })))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Scenario {
    Connect,
    Reject,
    ChangedCertificate,
    WrongPassword,
    Cancel,
    CancelRetry,
    Retry,
}

#[test]
fn nla_loopback() {
    run_loopback(Scenario::Connect, 1)
}
#[test]
fn untrusted_certificate_rejected_before_auth() {
    run_loopback(Scenario::Reject, 1)
}
#[test]
fn certificate_changed_after_confirmation_is_rejected() {
    run_loopback(Scenario::ChangedCertificate, 1)
}
#[test]
fn wrong_password_stops_without_reconnect() {
    run_loopback(Scenario::WrongPassword, 1)
}
#[test]
fn closing_during_certificate_prompt_cancels_login() {
    run_loopback(Scenario::Cancel, 1)
}
#[test]
#[ignore = "longer loopback lifecycle check"]
fn thirty_nla_sessions() {
    run_loopback(Scenario::Connect, 30)
}
#[test]
fn cancel_during_backoff() {
    run_loopback(Scenario::CancelRetry, 1)
}
#[test]
fn reconnect_does_not_replay_input() {
    run_loopback(Scenario::Retry, 1)
}

fn run_loopback(scenario: Scenario, count: usize) {
    // The stock Rust test thread can be smaller than a debug CredSSP future.
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            tauri::async_runtime::block_on(async {
                for _ in 0..count {
                    timeout(Duration::from_secs(10), exchange(scenario))
                        .await
                        .expect("RDP loopback timed out");
                }
            })
        })
        .unwrap()
        .join()
        .unwrap();
}
async fn exchange(scenario: Scenario) {
    use ironrdp::input::{Database, MousePosition, Operation};
    use sha2::{Digest, Sha256};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let id = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let cert = TlsIdentityCtx {
        certs: vec![id.cert.der().clone()],
        priv_key: id.signing_key.serialize_der().try_into().unwrap(),
        pub_key: id.signing_key.public_key_raw().to_vec(),
    };
    let received = Arc::new(AtomicU32::new(0));
    let make_server = |cert: &TlsIdentityCtx| {
        let mut server = RdpServer::builder()
            .with_addr(addr)
            .with_hybrid(cert.make_acceptor().unwrap(), cert.pub_key.clone())
            .with_input_handler(Keys(received.clone()))
            .with_display_handler(TestDesktop)
            .build();
        server.set_credentials(Some(Credentials {
            username: "test".into(),
            password: "loopback-only".into(),
            domain: None,
        }));
        server
    };
    let mut server = make_server(&cert);
    let login = Login {
        host: addr.ip().to_string(),
        port: addr.port(),
        user: "test".into(),
        secret: Zeroizing::new(
            if scenario == Scenario::WrongPassword {
                "wrong"
            } else {
                "loopback-only"
            }
            .into(),
        ),
        follow: true,
        clipboard: false,
    };
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let (shared, rx) = Shared::new(
        (1, 1),
        Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(json) = body {
                let _ = tx.send(json);
            }
            Ok(())
        }),
        (800, 600),
    );
    let serve = async {
        let (tcp, _) = listener.accept().await.unwrap();
        let _ = server.run_connection(tcp).await;
        if matches!(scenario, Scenario::Cancel | Scenario::Reject) {
            return;
        }
        let (tcp, _) = listener.accept().await.unwrap();
        if scenario == Scenario::ChangedCertificate {
            let other = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
            let mut replacement = make_server(&TlsIdentityCtx {
                certs: vec![other.cert.der().clone()],
                priv_key: other.signing_key.serialize_der().try_into().unwrap(),
                pub_key: other.signing_key.public_key_raw().to_vec(),
            });
            // The server treats an abandoned TLS handshake as a normal close.
            // Assert the client's error category and absence of auth below.
            let _ = replacement.run_connection(tcp).await;
            return;
        }
        if matches!(scenario, Scenario::Retry | Scenario::CancelRetry) {
            tokio::select! {
                _=server.run_connection(tcp)=>panic!("disconnected before input"),
                _=async{while received.load(Ordering::Acquire)!=1{sleep(Duration::from_millis(5)).await;}}=>{}
            }
            received.store(0, Ordering::Release);
            if scenario == Scenario::Retry {
                let (tcp, _) = listener.accept().await.unwrap();
                let _ = make_server(&cert).run_connection(tcp).await;
                assert!(shared.closed.load(Ordering::Acquire));
            }
            return;
        }
        let result = server.run_connection(tcp).await;
        assert!(
            scenario == Scenario::WrongPassword || shared.closed.load(Ordering::Acquire),
            "server ended early: {result:?}"
        );
    };
    let check = async {
        let mut verified = false;
        let mut retried = false;
        while let Some(message) = events.recv().await {
            assert!(!message.contains("loopback-only"));
            if matches!(scenario, Scenario::ChangedCertificate | Scenario::Reject) {
                assert!(!message.contains(r#""phase":"auth""#));
            }
            if message.contains("\"failed\"")
                && matches!(
                    scenario,
                    Scenario::Reject | Scenario::WrongPassword | Scenario::ChangedCertificate
                )
            {
                if scenario != Scenario::WrongPassword {
                    assert!(message.contains(r#""category":"certificate""#));
                }
                assert!(verified && shared.queue.lock().unwrap().is_none());
                return;
            }
            if message.contains("\"certificate\"") {
                assert!(shared.queue.lock().unwrap().is_none());
                if scenario == Scenario::Cancel {
                    shared.stop();
                    return;
                }
                let challenge = shared.challenge.lock().unwrap().take().unwrap();
                assert_eq!(
                    challenge.fingerprint,
                    format!("{:X}", Sha256::digest(id.cert.der()))
                );
                challenge.answer.send(scenario != Scenario::Reject).unwrap();
                verified = true;
            }
            if message.contains("\"ready\"") {
                if matches!(scenario, Scenario::Retry | Scenario::CancelRetry) && !retried {
                    let q = shared.queue.lock().unwrap().clone().unwrap();
                    let mut press = input::chord(&[0xe05b]);
                    press.truncate(1);
                    assert!(q.push(press, false, false));
                    continue;
                }
                break;
            }
            if message.contains("\"retry\"") {
                assert!(!retried && shared.queue.lock().unwrap().is_none());
                assert_eq!(shared.generation.load(Ordering::Acquire), 2);
                assert_eq!(shared.capture.load(Ordering::Acquire), 0);
                if scenario == Scenario::CancelRetry {
                    shared.stop();
                    return;
                }
                assert!(scenario == Scenario::Retry);
                retried = true;
                continue;
            }
            assert!(
                !message.contains("\"failed\"") && !message.contains("\"retry\""),
                "{message}"
            );
        }
        assert!(verified && matches!(scenario, Scenario::Connect | Scenario::Retry));
        if scenario == Scenario::Retry {
            assert!(retried);
            sleep(Duration::from_millis(70)).await;
            assert_eq!(received.load(Ordering::Relaxed), 0);
        }
        shared.frame.lock().unwrap().assert_sample();
        let q = shared.queue.lock().unwrap().clone().unwrap();
        q.push(input::chord(&[0xe05b]), false, false);
        q.push(
            Database::new()
                .apply([Operation::MouseMove(MousePosition { x: 120, y: 40 })])
                .into_vec(),
            true,
            false,
        );
        while received.load(Ordering::Relaxed) != 7 {
            sleep(Duration::from_millis(5)).await;
        }
        shared.stop();
    };
    tokio::join!(serve, async {
        let client = shared.clone();
        let worker = tauri::async_runtime::spawn_blocking(move || {
            tauri::async_runtime::block_on(session::run(client, login, rx))
        });
        check.await;
        worker.await.unwrap();
    });
}

#[test]
fn upgrade_rdp_configuration() {
    let old = r#"{"kind":"RDP","host":"::1","port":3389,"user":"test","resolution":"auto","fullscreen":false}"#;
    let c: Config = serde_json::from_str(old).unwrap();
    c.validate().unwrap();
    assert!(matches!(
        c,
        Config::RDP {
            clipboard: false,
            system_keys: SystemKeys::Remote,
            ..
        }
    ));
}
