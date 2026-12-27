use shellmind_core::*;
use std::{sync::mpsc, time::Duration};

#[test]
fn two_shells_and_reconnect() {
    let sessions = Sessions::default();
    let a = Target {
        session: 1,
        attempt: 1,
    };
    let b = Target {
        session: 2,
        attempt: 1,
    };
    let (send, rx) = mpsc::channel();
    for t in [a, b] {
        let tx = send.clone();
        sessions
            .open(t, 100, 30, None, move |e| tx.send((t, e)).is_ok())
            .unwrap();
        assert!(sessions.open(t, 100, 30, None, |_| false).is_err());
    }
    let mut outputs = [String::new(), String::new()];
    let mut seqs = [0, 0];
    while !outputs[0].contains("SM_RESULT_61") || !outputs[1].contains("SM_RESULT_62") {
        let (t, e) = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        match e {
            Event::Trust(..) => panic!("unexpected challenge"),
            Event::Ready => {
                sessions.resize(t, 90, 24).unwrap();
            }
            Event::Bytes(n, data) => {
                let text = &mut outputs[t.session as usize - 1];
                let ready = text.contains("> ");
                text.push_str(&String::from_utf8_lossy(&data));
                sessions.ack(t, n).unwrap();
                let seq = &mut seqs[t.session as usize - 1];
                // ConPTY requests the cursor position from the emulator on startup.
                if text.ends_with("\x1b[6n") {
                    *seq += 1;
                    sessions.input(t, *seq, b"\x1b[1;1R".to_vec()).unwrap();
                }
                if ready || !text.contains("> ") {
                    continue;
                }
                *seq += 1;
                sessions
                    .input(
                        t,
                        *seq,
                        format!("Write-Output ('SM_RESULT_' + (60+{}))\r", t.session).into_bytes(),
                    )
                    .unwrap();
                sessions.input(t, *seq, b"exit\r".to_vec()).unwrap();
            }
            Event::End(e) => panic!("Unexpected exit {e:?}"),
        }
    }
    assert!(!outputs[0].contains("SM_RESULT_62") && !outputs[1].contains("SM_RESULT_61"));
    sessions.stop(a, false).unwrap();
    let next = Target { attempt: 2, ..a };
    sessions.open(next, 80, 25, None, |_| true).unwrap();
    assert!(sessions.input(a, 2, vec![1]).is_err());
    assert!(sessions.stop(a, true).is_err());
    sessions.stop(next, true).unwrap();
    sessions.stop(b, true).unwrap();
}
