use shellmind_core::{Event, Sessions, Target};
use std::{sync::mpsc, time::Duration};

#[test]
fn normal_exit_drains_last_output() {
    check_exit("PowerShell", b"Write-Output ('SM_DONE_' + (7*9)); exit\r");
}
#[test]
fn powershell_backspace() {
    check_exit(
        "PowerShell",
        b"Write-Output ('SM_DONE_' + (7*90\x7f)); exit\r",
    );
}
#[test]
fn powershell_applies_available_theme_options() {
    // Real ConPTY startup, including the -Command bootstrap. Windows PowerShell
    // and older PowerShell 7 releases do not expose every PSStyle property.
    check_exit(
        "PowerShell",
        concat!(
            "if($PSStyle.FileInfo.Directory -and $PSStyle.FileInfo.Directory -ne $PSStyle.Foreground.Magenta){exit};",
            "if((Get-Module PSReadLine) -and (Get-Command Set-PSReadLineOption).Parameters['Colors']){",
            "$c=(Get-PSReadLineOption).CommandColor;",
            "if($c -and $c -ne ([string][char]27+'[95m')){exit}};",
            "Write-Output ('SM_DONE_' + (7*9)); exit\r"
        ).as_bytes(),
    );
}
#[test]
fn cmd_backspace() {
    check_exit("cmd", b"echo SM_DONE_^6X\x7f3 & exit\r");
}
#[test]
fn cmd_exit() {
    check_exit("cmd", b"echo SM_DONE_^63 & exit\r");
}
fn check_exit(shell: &str, command: &[u8]) {
    use shellmind_core::config::{Config, Store};
    let sessions = Sessions::default();
    let t = Target {
        session: 1,
        attempt: 1,
    };
    let (send, rx) = mpsc::channel();
    sessions
        .connect(
            t,
            (100, 24),
            Config::Terminal {
                shell: shell.into(),
                cwd: String::new(),
            },
            String::new(),
            Store(Default::default()),
            move |e| send.send(e).is_ok(),
        )
        .unwrap();
    let mut output = String::new();
    let mut input_seq = 0;
    let mut submitted = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(15)).unwrap() {
            Event::Trust(..) => panic!("unexpected challenge"),
            Event::Ready => {}
            Event::End(err) => {
                assert_eq!(err, None);
                break;
            }
            Event::Bytes(n, b) => {
                output.push_str(&String::from_utf8_lossy(&b));
                sessions.ack(t, n).unwrap();
                if output.ends_with("\x1b[6n") {
                    input_seq += 1;
                    sessions.input(t, input_seq, b"\x1b[1;1R".to_vec()).unwrap();
                }
                if output.contains('>') && !submitted {
                    submitted = true;
                    input_seq += 1;
                    sessions.input(t, input_seq, command.to_vec()).unwrap();
                }
            }
        }
    }
    assert!(output.contains("SM_DONE_63"), "{output:?}");
    sessions.stop(t, true).unwrap();
}

#[test]
fn repeat_open_and_cancel() {
    let sessions = Sessions::default();
    for session in 1..=20 {
        let t = Target {
            session,
            attempt: 1,
        };
        let (tx, rx) = mpsc::channel();
        sessions
            .open(t, 80, 25, None, move |e| tx.send(e).is_ok())
            .unwrap();
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(10)),
            Ok(Event::Ready)
        ));
        sessions.stop(t, true).unwrap();
    }
}
