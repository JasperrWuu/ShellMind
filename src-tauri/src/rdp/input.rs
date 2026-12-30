//! Only the focused native view produces packets. A queue belongs to one
//! network generation. A delayed break without its matching make is ignored.
use ironrdp::input::{Database, Operation, Scancode};
use ironrdp::pdu::input::fast_path::FastPathInputEvent as Event;
use std::{
    collections::{HashSet, VecDeque},
    sync::Mutex,
};
use tokio::sync::Notify;

pub type Batch = Vec<Event>;
const LIMIT: usize = 256;
#[derive(Default)]
pub struct Queue {
    packets: Mutex<VecDeque<(bool, Batch)>>,
    notify: Notify,
}
impl Queue {
    pub fn push(&self, packet: Batch, motion: bool, release: bool) -> bool {
        self.enqueue(motion, release, || packet)
    }
    // Do not mutate the key/button ledger until a slot is reserved.
    pub fn enqueue(&self, motion: bool, release: bool, build: impl FnOnce() -> Batch) -> bool {
        let mut packets = self.packets.lock().unwrap();
        if motion && let Some((true, prev)) = packets.back_mut() {
            let next = build();
            if !next.is_empty() {
                *prev = next;
            }
            return true;
        }
        // Leave space for one atomic release_all, even in a stalled session.
        if packets.len() >= LIMIT && !release {
            return motion;
        }
        if packets.len() > LIMIT {
            return false;
        }
        let packet = build();
        if packet.is_empty() {
            return true;
        }
        packets.push_back((motion, packet));
        drop(packets);
        self.notify.notify_one();
        true
    }
    pub async fn next(&self) -> Batch {
        loop {
            if let Some((_, p)) = self.packets.lock().unwrap().pop_front() {
                return p;
            }
            self.notify.notified().await;
        }
    }
    pub fn drain(&self) -> Batch {
        self.packets
            .lock()
            .unwrap()
            .drain(..)
            .flat_map(|(_, batch)| batch)
            .collect()
    }
    pub fn finish(&self) {
        self.packets.lock().unwrap().push_back((false, Vec::new()));
        self.notify.notify_one();
    }
}

#[derive(Default)]
pub struct Router {
    db: Database,
    local: HashSet<Scancode>,
}
impl Router {
    pub fn begin(&mut self, held: impl IntoIterator<Item = Scancode>) {
        self.local = held.into_iter().collect();
    }
    pub fn mouse(&mut self, ops: impl IntoIterator<Item = Operation>) -> Batch {
        self.db.apply(ops).into_vec()
    }
    pub fn dragging(&self) -> bool {
        self.db.mouse_buttons_state().any()
    }
    pub fn key(&mut self, scan: Scancode, up: bool, repeat: bool) -> Batch {
        if self.local.contains(&scan) {
            if up {
                self.local.remove(&scan);
            }
            return vec![];
        }
        if up {
            return self.db.apply([Operation::KeyReleased(scan)]).into_vec();
        }
        let pressed = self.db.is_key_pressed(scan);
        if repeat && !pressed {
            return vec![];
        }
        if pressed
            && matches!(
                scan.as_u16(),
                0xe05b | 0xe05c | 0x1d | 0xe01d | 0x2a | 0x36 | 0x38 | 0xe038
            )
        {
            return vec![];
        }
        let mut keys = self.db.apply([Operation::KeyPressed(scan)]);
        // Repeat a make only. Database::apply otherwise inserts a break.
        if pressed {
            keys.remove(0);
        }
        keys.into_vec()
    }
    pub fn release(&mut self) -> Batch {
        self.local.clear();
        self.db.release_all().into_vec()
    }
}

pub fn chord(keys: &[u16]) -> Batch {
    let mut db = Database::new();
    db.apply(
        keys.iter()
            .map(|&k| Operation::KeyPressed(Scancode::from_u16(k)))
            .chain(
                keys.iter()
                    .rev()
                    .map(|&k| Operation::KeyReleased(Scancode::from_u16(k))),
            ),
    )
    .into_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironrdp::input::MouseButton;
    #[test]
    fn double_win_interleaved_and_repeat() {
        let mut r = Router::default();
        let [l, right] = [0xe05b, 0xe05c].map(Scancode::from_u16);
        for _ in 0..2 {
            assert_eq!(r.key(l, false, false).len(), 1);
            assert!(r.key(l, false, true).is_empty());
            assert_eq!(r.key(l, true, false).len(), 1);
        }
        assert_eq!(r.key(l, false, false).len(), 1);
        assert_eq!(r.key(right, false, false).len(), 1);
        assert_eq!(r.key(l, true, false).len(), 1);
        assert_eq!(r.release().len(), 1);
        assert!(r.release().is_empty());
    }
    #[test]
    fn local_ctrl_and_late_releases_never_cross_sessions() {
        let mut first = Router::default();
        let mut second = Router::default();
        let ctrl = Scancode::from_u16(0x1d);
        let win = Scancode::from_u16(0xe05b);
        first.key(win, false, false);
        first.mouse([Operation::MouseButtonPressed(MouseButton::Left)]);
        assert_eq!(first.release().len(), 2);
        second.begin([ctrl]);
        assert!(second.key(ctrl, false, true).is_empty());
        assert!(second.key(ctrl, true, false).is_empty());
        assert!(second.key(win, true, false).is_empty());
        assert!(
            second
                .mouse([Operation::MouseButtonReleased(MouseButton::Left)])
                .is_empty()
        );
        assert!(second.release().is_empty());
    }
    #[test]
    fn motion_is_coalesced_and_release_has_reserved_capacity() {
        let q = Queue::default();
        for _ in 0..1000 {
            assert!(q.push(chord(&[1]), true, false));
        }
        assert_eq!(q.packets.lock().unwrap().len(), 1);
        for _ in 1..LIMIT {
            assert!(q.push(chord(&[1]), false, false));
        }
        assert!(!q.push(chord(&[1]), false, false));
        assert!(!q.enqueue(false, false, || panic!("must not accept an unpaired key")));
        assert!(q.push(chord(&[1]), false, true));
    }
}
