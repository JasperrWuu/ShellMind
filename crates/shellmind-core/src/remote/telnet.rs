use super::{Action, PtySize};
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
            naws: false,
            cr: false,
            remote: [false; 4],
            sga: false,
        }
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
    pub fn decode(&mut self, b: &[u8]) -> (Vec<u8>, Vec<u8>) {
        use State::*;
        let (mut text, mut reply) = (vec![], vec![]);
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
