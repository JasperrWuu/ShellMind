//! Run manually in release mode with --ignored --nocapture --test-threads=1.
use shellmind_core::{
    Event, Sessions, Target,
    config::{Config, Store},
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
fn wait(t: Instant) {
    thread::sleep(t.saturating_duration_since(Instant::now()))
}
fn link(s: &Sessions, id: u32) -> (Target, std::net::TcpStream, mpsc::Receiver<Event>) {
    let listen = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listen.local_addr().unwrap().port();
    let t = Target {
        session: id,
        attempt: 1,
    };
    let (tx, rx) = mpsc::channel();
    s.connect(
        t,
        (100, 30),
        Config::Telnet {
            host: "127.0.0.1".into(),
            port,
            user: "".into(),
        },
        "".into(),
        Store(Default::default()),
        move |e| tx.send(e).is_ok(),
    )
    .unwrap();
    let (tcp, _) = listen.accept().unwrap();
    tcp.set_nodelay(true).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    tcp.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(3)),
        Ok(Event::Ready)
    ));
    (t, tcp, rx)
}
#[test]
#[ignore = "two 150-second loopback runs"]
fn input_latency_during_output() {
    for (a, b) in [(1, 2), (2, 1)] {
        let s = Arc::new(Sessions::default());
        let (ta, mut sa, ra) = link(&s, a);
        let (tb, mut sb, rb) = link(&s, b);
        let x = s.clone();
        let t0 = Instant::now() + Duration::from_millis(50);
        let prod = thread::spawn(move || {
            for i in 0..(64 * 150) {
                wait(t0 + Duration::from_micros(i * 15625));
                sa.write_all(&[b'A'; 16384]).unwrap();
            }
        });
        let recv = thread::spawn(move || {
            let (mut n, mut sum) = (0, 0);
            loop {
                match ra.recv_timeout(Duration::from_secs(4)).unwrap() {
                    Event::Bytes(seq, data) => {
                        n += 1;
                        assert_eq!(seq, n);
                        assert!(data.iter().all(|&v| v == b'A'));
                        sum += data.len();
                        x.ack(ta, seq).unwrap()
                    }
                    Event::End(None) => break,
                    _ => panic!(),
                }
            }
            (sum, n, t0.elapsed())
        });
        let echo = thread::spawn(move || {
            for _ in 0..300 {
                let mut r = [0];
                sb.read_exact(&mut r).unwrap();
                assert_eq!(r[0], b'B');
                sb.write_all(&r).unwrap()
            }
        });
        let mut lat = Vec::new();
        for i in 0..300 {
            wait(t0 + Duration::from_millis(500 * i));
            let at = Instant::now();
            s.input(tb, i as u32 + 1, vec![b'B']).unwrap();
            if let Event::Bytes(n, data) = rb.recv_timeout(Duration::from_secs(3)).unwrap() {
                lat.push(at.elapsed().as_micros());
                assert_eq!(data, b"B");
                s.ack(tb, n).unwrap()
            } else {
                panic!("echo")
            }
        }
        echo.join().unwrap();
        prod.join().unwrap();
        assert!(matches!(
            rb.recv_timeout(Duration::from_secs(3)),
            Ok(Event::End(None))
        ));
        let out = recv.join().unwrap();
        assert_eq!(out.0, 150 * 1024 * 1024);
        s.shutdown();
        lat.sort();
        eprintln!(
            "flood A={a} (sum,frames,time) {:?}, B={b} 300 echo p50/p95/max(us) = {} {} {}",
            out, lat[149], lat[284], lat[299]
        );
    }
}
#[test]
#[ignore = "four 10-second loopback runs"]
fn concurrent_sessions() {
    for n in [2, 5, 10, 20] {
        let s = Arc::new(Sessions::default());
        let links = (1..=n).map(|id| link(&s, id)).collect::<Vec<_>>();
        let t0 = Instant::now() + Duration::from_millis(70);
        let mut jobs = vec![];
        for (t, mut stream, rx) in links {
            let s = s.clone();
            jobs.push(thread::spawn(move || {
                let v = 64 + t.session as u8;
                let w = thread::spawn(move || {
                    for i in 0..160 {
                        wait(t0 + Duration::from_micros(i * 62500));
                        stream.write_all(&[v; 16384]).unwrap();
                    }
                });
                let (mut seq, mut sum) = (0, 0);
                loop {
                    match rx.recv_timeout(Duration::from_secs(3)).unwrap() {
                        Event::Bytes(n, b) => {
                            seq += 1;
                            assert_eq!(n, seq);
                            assert!(b.iter().all(|&c| c == v));
                            sum += b.len();
                            s.ack(t, n).unwrap()
                        }
                        Event::End(None) => break,
                        _ => panic!(),
                    }
                }
                w.join().unwrap();
                assert_eq!(sum, 160 * 16384);
                sum
            }));
        }
        let sum: usize = jobs.into_iter().map(|j| j.join().unwrap()).sum();
        let end = Instant::now();
        s.shutdown();
        eprintln!(
            "n={n} sum={sum} run={:?} after_EOF_shutdown={:?}",
            end - t0,
            end.elapsed()
        );
    }
}
