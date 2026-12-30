//! Only system accelerators bypass the child window message path. The
//! hook's thread never touches protocol state, disk or a contended lock.
use super::*;
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub const SYSTEM: u32 = WM_APP + 17;
pub const UNAVAILABLE: u32 = WM_APP + 18;
const RELEASE: u32 = WM_APP + 19;
// The system never saw the suppressed key-down. Keep its matching break
// away from the shell and any new foreground desktop during handoff.
static OWNED: AtomicU32 = AtomicU32::new(0);
struct Context {
    target: HWND,
    root: HWND,
    epoch: u64,
    shared: Arc<Shared>,
    // Only keys owned by this hook. No other application input is retained.
    held: Cell<u32>,
    ignored: Cell<u32>,
}
thread_local! {static CONTEXT:Cell<*const Context>=const{Cell::new(null())};}

unsafe extern "system" fn filter(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32
            && let Some(ctx) = CONTEXT.get().as_ref()
        {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let focused = ctx.shared.capture.load(Ordering::Acquire) == ctx.epoch
                && GetForegroundWindow() == ctx.root
                && GetGUIThreadInfo(0, &mut info) != 0
                && info.hwndFocus == ctx.target;
            if (focused || ctx.held.get() != 0)
                && ctx.route(&*(l as *const KBDLLHOOKSTRUCT), focused)
            {
                return 1;
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
}
// Keep both halves of Win+R/E on the same FIFO. A posted Win release can
// otherwise overtake a normal keyboard message when the UI is busy painting.
const SPECIAL: [u16; 7] = [VK_LWIN, VK_RWIN, VK_TAB, VK_ESCAPE, VK_F4, VK_R, VK_E];
impl Context {
    fn route(&self, k: &KBDLLHOOKSTRUCT, focused: bool) -> bool {
        let Some(i) = SPECIAL.iter().position(|&v| u32::from(v) == k.vkCode) else {
            return false;
        };
        let bit = 1 << i;
        let up = k.flags & LLKHF_UP != 0;
        let owned = self.held.get() & bit != 0;
        if !focused {
            if !owned {
                return false;
            }
            if up {
                self.held.set(self.held.get() & !bit);
                OWNED.fetch_and(!bit, Ordering::AcqRel);
                if self.held.get() == 0 && self.shared.capture.load(Ordering::Acquire) != self.epoch
                {
                    unsafe {
                        PostQuitMessage(0);
                    }
                }
            }
            return true;
        }
        if !owned && OWNED.load(Ordering::Acquire) & bit != 0 {
            return false;
        }
        if self.ignored.get() & bit != 0 {
            if up {
                self.ignored.set(self.ignored.get() & !bit)
            }
            return false;
        }
        let accelerator = match SPECIAL[i] {
            VK_LWIN | VK_RWIN => true,
            VK_R | VK_E => self.held.get() & 0b11 != 0,
            _ => k.flags & LLKHF_ALTDOWN != 0,
        };
        if !owned && (up || !accelerator) {
            return false;
        }
        if owned && !up && i < 2 {
            return true;
        }
        let scan = (k.scanCode & 255)
            | if k.flags & LLKHF_EXTENDED != 0 {
                0xe000
            } else {
                0
            };
        let data = scan | ((up as u32) << 16) | ((owned as u32) << 17);
        if unsafe { PostMessageW(self.target, SYSTEM, data as usize, self.epoch as isize) } == 0 {
            unsafe {
                PostMessageW(self.target, UNAVAILABLE, 0, self.epoch as isize);
            }
            return false;
        }
        if up {
            OWNED.fetch_and(!bit, Ordering::AcqRel);
        } else {
            OWNED.fetch_or(bit, Ordering::AcqRel);
        }
        self.held.set(if up {
            self.held.get() & !bit
        } else {
            self.held.get() | bit
        });
        true
    }
}
pub struct Hook(Arc<AtomicU32>);
impl Hook {
    pub fn start(shared: Arc<Shared>, epoch: u64) -> Option<Self> {
        let id = Arc::new(AtomicU32::new(0));
        let thread_id = id.clone();
        let ignored = SPECIAL
            .iter()
            .enumerate()
            .fold(0, |v, (i, &vk)| v | ((down(vk) as u32) << i))
            & !OWNED.load(Ordering::Acquire);
        std::thread::Builder::new()
            .name("rdp-system-keys".into())
            .spawn(move || unsafe {
                let target = shared.hwnd.load(Ordering::Acquire) as HWND;
                let mut msg = MSG::default();
                PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                thread_id.store(GetCurrentThreadId(), Ordering::Release);
                if target.is_null() || shared.capture.load(Ordering::Acquire) != epoch {
                    thread_id.store(0, Ordering::Release);
                    return;
                }
                let ctx = Context {
                    target,
                    root: GetAncestor(target, GA_ROOT),
                    epoch,
                    shared,
                    held: Cell::new(0),
                    ignored: Cell::new(ignored),
                };
                CONTEXT.set(&ctx);
                let hook =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(filter), GetModuleHandleW(null()), 0);
                if hook.is_null() {
                    PostMessageW(target, UNAVAILABLE, 0, epoch as isize);
                } else {
                    let mut timer = 0;
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                        if msg.message == RELEASE {
                            if ctx.held.get() == 0 {
                                break;
                            }
                            timer = SetTimer(null_mut(), 0, 750, None);
                            if timer == 0 {
                                break;
                            }
                        }
                        if msg.message == WM_TIMER && msg.wParam == timer {
                            break;
                        }
                        DispatchMessageW(&msg);
                    }
                    if timer != 0 {
                        KillTimer(null_mut(), timer);
                    }
                    UnhookWindowsHookEx(hook);
                    OWNED.fetch_and(!ctx.held.get(), Ordering::AcqRel);
                }
                CONTEXT.set(null());
                thread_id.store(0, Ordering::Release);
            })
            .ok()?;
        Some(Self(id))
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        let id = self.0.load(Ordering::Acquire);
        if id != 0 {
            unsafe {
                PostThreadMessageW(id, RELEASE, 0, 0);
            }
        }
    }
}
pub fn down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk.into()) < 0 }
}

#[test]
fn rapid_accelerators_preserve_order_and_scope() {
    let (shared, _) = Shared::new((1, 1), Channel::new(|_| Ok(())), (800, 600));
    // A null target posts only to this test thread, with no global hook.
    let ctx = Context {
        target: null_mut(),
        root: null_mut(),
        epoch: 1,
        shared,
        held: Cell::new(0),
        ignored: Cell::new(0),
    };
    let key = |vk: u16, scan: u32, flags| KBDLLHOOKSTRUCT {
        vkCode: vk.into(),
        scanCode: scan,
        flags,
        ..Default::default()
    };
    unsafe {
        let mut msg = MSG::default();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        for (win, scan) in [(VK_LWIN, 0x5b), (VK_RWIN, 0x5c)] {
            for (vk, letter) in [(VK_R, 0x13), (VK_E, 0x12)] {
                for _ in 0..20 {
                    let press = key(win, scan, LLKHF_EXTENDED);
                    assert!(!ctx.route(&press, false));
                    assert!(!ctx.route(&key(vk, letter, 0), true));
                    assert!(ctx.route(&press, true));
                    assert!(ctx.route(&press, true));
                    assert!(ctx.route(&key(vk, letter, 0), true));
                    assert!(ctx.route(&key(win, scan, LLKHF_EXTENDED | LLKHF_UP), true));
                    assert!(ctx.route(&key(vk, letter, LLKHF_UP), true));
                    for expected in [scan | 0xe000, letter, scan | 0x3e000, letter | 0x30000] {
                        assert_ne!(
                            PeekMessageW(&mut msg, null_mut(), SYSTEM, SYSTEM, PM_REMOVE),
                            0
                        );
                        assert_eq!(msg.wParam, expected as usize);
                    }
                    assert_eq!(ctx.held.get(), 0);
                }
            }
        }
    }
}
