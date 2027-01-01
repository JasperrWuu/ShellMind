use super::{Action, PtySize};
use zeroize::{Zeroize, Zeroizing};
const IAC: u8 = 255;
const WILL: u8 = 251;
const WONT: u8 = 252;
const DO: u8 = 253;
const DONT: u8 = 254;
const NAWS: u8 = 31;
#[derive(Clone, Copy)]
enum State {
    Text,
    Command,
    Option(u8),
    Sub,
    Escape,
}
pub struct Telnet {
    login: Option<Login>,
    state: State,
    size: PtySize,
    naws: bool,
    cr: bool,
    remote: [bool; 4],
    sga: bool,
}
fn literal(out: &mut Vec<u8>, b: u8) {
    out.push(b);
    if b == IAC {
        out.push(b)
    }
}
impl Telnet {
    pub fn new(size: PtySize) -> Self {
        Self {
            size,
            state: State::Text,
            login: None,
            naws: false,
            cr: false,
            remote: [false; 4],
            sga: false,
        }
    }
    pub fn login(mut self, user: String, password: String) -> Self {
        if !user.is_empty() || !password.is_empty() {
            self.login = Some(Login {
                user,
                password,
                line: vec![],
                start: std::time::Instant::now(),
            })
        }
        self
    }
    fn window(&self, out: &mut Vec<u8>) {
        if self.naws {
            out.extend([IAC, 250, NAWS]);
            for b in self
                .size
                .cols
                .to_be_bytes()
                .into_iter()
                .chain(self.size.rows.to_be_bytes())
            {
                literal(out, b)
            }
            out.extend([IAC, 240]);
        }
    }
    pub fn expire_login(&mut self) {
        if self
            .login
            .as_ref()
            .is_some_and(|v| v.start.elapsed().as_secs() >= 30)
        {
            self.login = None
        }
    }
    pub fn decode(&mut self, b: &[u8]) -> (Vec<u8>, Vec<u8>) {
        use State::*;
        if self.login.is_none()
            && matches!(self.state, Text)
            && !self.cr
            && !b.contains(&IAC)
            && !b.contains(&13)
        {
            return (b.to_vec(), Vec::new());
        }
        let (mut text, mut reply) = (Vec::with_capacity(b.len()), vec![]);
        for &v in b {
            self.state = match self.state {
                Text if v == IAC => Command,
                Text => {
                    if !(self.cr && v == 0) {
                        text.push(v)
                    }
                    self.cr = v == 13;
                    Text
                }
                Command => match v {
                    IAC => {
                        text.push(v);
                        Text
                    }
                    WILL..=DONT => Option(v),
                    250 => Sub,
                    _ => Text,
                },
                Sub => {
                    if v == IAC {
                        Escape
                    } else {
                        Sub
                    }
                }
                Escape => {
                    if v == 240 {
                        Text
                    } else {
                        Sub
                    }
                }
                Option(cmd) => {
                    match (cmd, v) {
                        (DO, NAWS) if !self.naws => {
                            self.naws = true;
                            reply.extend([IAC, WILL, v]);
                            self.window(&mut reply)
                        }
                        (DO, 3) if !self.sga => {
                            self.sga = true;
                            reply.extend([IAC, WILL, v]);
                        }
                        (DO, 3 | NAWS) => {}
                        (DO, _) => reply.extend([IAC, WONT, v]),
                        (DONT, NAWS) if self.naws => {
                            self.naws = false;
                            reply.extend([IAC, WONT, v])
                        }
                        (DONT, 3) if self.sga => {
                            self.sga = false;
                            reply.extend([IAC, WONT, v])
                        }
                        (WILL, 1 | 3) => {
                            if !self.remote[v as usize] {
                                self.remote[v as usize] = true;
                                reply.extend([IAC, DO, v])
                            }
                        }
                        (WONT, 1 | 3) => self.remote[v as usize] = false,
                        (WILL, _) => reply.extend([IAC, DONT, v]),
                        _ => {}
                    }
                    Text
                }
            }
        }
        if let Some(login) = &mut self.login {
            if let Some(value) = login.prompt(&text) {
                let value = Zeroizing::new(value);
                for byte in value.bytes() {
                    literal(&mut reply, byte)
                }
                reply.extend([13, 10]);
            }
            if login.user.is_empty() && login.password.is_empty() {
                self.login = None
            }
        }
        (text, reply)
    }
    pub fn encode(&mut self, a: Action) -> Vec<u8> {
        let mut out = vec![];
        match a {
            Action::Size(z) => {
                self.size = z;
                self.window(&mut out)
            }
            Action::Input(b) => {
                self.login = None;
                for (i, &v) in b.iter().enumerate() {
                    literal(&mut out, v);
                    if v == 13 && b.get(i + 1) != Some(&10) {
                        out.push(10)
                    }
                }
            }
            _ => {}
        }
        out
    }
}
#[test]
fn fragments() {
    let mut t = Telnet::new(PtySize {
        cols: 255,
        rows: 40,
        ..Default::default()
    });
    assert_eq!(t.decode(&[65, IAC, DO]).0, [65]);
    let (b, r) = t.decode(&[NAWS, IAC, WILL, 1, IAC, IAC, 13, 0]);
    assert_eq!(b, [255, 13]);
    assert_eq!(
        r,
        [
            255, WILL, 31, 255, 250, 31, 0, 255, 255, 0, 40, 255, 240, 255, DO, 1
        ]
    );
    assert_eq!(t.encode(Action::Input(vec![13, 255])), [13, 10, 255, 255]);
}
struct Login {
    user: String,
    password: String,
    line: Vec<u8>,
    start: std::time::Instant,
}
impl Drop for Login {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}
impl Login {
    fn prompt(&mut self, data: &[u8]) -> Option<String> {
        if self.start.elapsed().as_secs() >= 30 {
            self.user.clear();
            self.password.zeroize();
            return None;
        }
        for &b in data {
            if matches!(b, 10 | 13) {
                self.line.clear()
            } else if self.line.len() < 256 {
                self.line.push(b)
            }
        }
        let raw = String::from_utf8_lossy(&self.line).to_lowercase();
        let prompt = raw.trim().trim_end_matches([':', '：']).trim();
        if !raw.trim_end().ends_with([':', '：']) {
            return None;
        }
        let value = match prompt {
            "login" | "username" | "user name" | "user" | "用户名" | "账号"
                if !self.user.is_empty() =>
            {
                std::mem::take(&mut self.user)
            }
            "password" | "passcode" | "密码" if !self.password.is_empty() => {
                self.user.clear();
                std::mem::take(&mut self.password)
            }
            _ => return None,
        };
        self.line.clear();
        Some(value)
    }
}
#[test]
fn prompts_once_only() {
    let mut t = Telnet::new(PtySize::default()).login("operator".into(), "test-only".into());
    assert!(t.decode(b"banner\r\nUser").1.is_empty());
    assert_eq!(t.decode(b"name: ").1, b"operator\r\n");
    assert_eq!(t.decode(b"Password: ").1, b"test-only\r\n");
    assert!(t.decode(b"Password: ").1.is_empty());
    let mut t = Telnet::new(PtySize::default()).login("user".into(), "test".into());
    t.encode(Action::Input(vec![13]));
    assert!(t.decode(b"Password:").1.is_empty())
}

#[test]
fn plain_chunks_respect_pending_telnet_state() {
    let mut t = Telnet::new(PtySize::default());
    assert_eq!(t.decode(b"abc").0, b"abc");
    assert_eq!(t.decode(b"\r").0, b"\r");
    assert_eq!(t.decode(b"\0d").0, b"d");
    assert!(t.decode(&[IAC, WILL]).0.is_empty());
    assert_eq!(t.decode(b"\x01e"), (b"e".to_vec(), vec![IAC, DO, 1]));
}
