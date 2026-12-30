use super::session::Failure;
use super::*;
use ironrdp::{
    graphics::pointer::DecodedPointer,
    input::{self as keys, MouseButton, MousePosition, Operation, Scancode, WheelRotations},
    pdu::geometry::InclusiveRectangle,
    session::image::DecodedImage,
};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::{Ime::ImmAssociateContext, KeyboardAndMouse::*},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};
const REFRESH: u32 = WM_APP + 11;
const CLASS: *const u16 = w!("ShellMind.RdpSurface");
static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub struct Frame {
    size: Size,
    data: Vec<u8>,
    dirty: Option<Rect>,
    posted: bool,
    pointer: Option<Pointer>,
    position: Option<Size>,
}
impl Frame {
    #[cfg(test)]
    pub(super) fn assert_sample(&self) {
        assert_eq!(self.size, (800, 600));
        assert_eq!(&self.data[..3], &[20, 80, 200]);
    }
    pub fn reset(&mut self) {
        *self = Self {
            pointer: Some(Pointer::Default),
            ..Default::default()
        }
    }
    fn merge(&mut self, [x, y, r, b]: Rect) {
        self.dirty = Some(if let Some([a, c, d, e]) = self.dirty {
            [x.min(a), y.min(c), r.max(d), b.max(e)]
        } else {
            [x, y, r, b]
        });
    }
}
pub enum Pointer {
    Default,
    Hidden,
    Bitmap(Arc<DecodedPointer>),
}
pub fn refresh(s: &Shared) {
    if !s.visible.load(Ordering::Acquire) {
        return;
    }
    let mut frame = s.frame.lock().unwrap();
    let hwnd = s.hwnd.load(Ordering::Acquire) as HWND;
    if !hwnd.is_null() && !frame.posted && !s.closed.load(Ordering::Acquire) {
        frame.posted = unsafe { PostMessageW(hwnd, REFRESH, 0, 0) != 0 };
    }
}
pub fn update(
    s: &Shared,
    image: &DecodedImage,
    r: InclusiveRectangle,
) -> std::result::Result<(), Failure> {
    let mut f = s.frame.lock().unwrap();
    let size = (image.width(), image.height());
    if f.size != size {
        f.data.clear();
        f.data
            .try_reserve_exact(image.data().len())
            .map_err(|_| Failure::Render)?;
        f.data.extend_from_slice(image.data());
        f.size = size;
        f.merge([0, 0, size.0.into(), size.1.into()]);
    } else if r.left <= r.right && r.top <= r.bottom && r.left < size.0 && r.top < size.1 {
        let end = (r.right.min(size.0 - 1) + 1) as usize;
        let bottom = r.bottom.min(size.1 - 1) + 1;
        for y in r.top..bottom {
            let row = y as usize * image.stride();
            let range = row + r.left as usize * 4..row + end * 4;
            f.data[range.clone()].copy_from_slice(&image.data()[range]);
        }
        f.merge([r.left.into(), r.top.into(), end as i32, bottom.into()]);
    }
    let posted = f.posted;
    drop(f);
    if !posted {
        refresh(s);
    }
    Ok(())
}
pub fn pointer(s: &Shared, p: Pointer) {
    s.frame.lock().unwrap().pointer = Some(p);
    refresh(s)
}
pub fn position(s: &Shared, x: u16, y: u16) {
    if s.capture.load(Ordering::Acquire) != 0 {
        s.frame.lock().unwrap().position = Some((x, y));
        refresh(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    sw: i32,
    sh: i32,
}
impl Fit {
    fn new((sw, sh): Size, w: i32, h: i32) -> Option<Self> {
        if sw == 0 || sh == 0 || w <= 0 || h <= 0 {
            return None;
        }
        let (sw, sh) = (i32::from(sw), i32::from(sh));
        let ratio = (w as f64 / sw as f64).min(h as f64 / sh as f64);
        let dw = (sw as f64 * ratio).round().max(1.) as i32;
        let dh = (sh as f64 * ratio).round().max(1.) as i32;
        Some(Self {
            x: (w - dw) / 2,
            y: (h - dh) / 2,
            w: dw,
            h: dh,
            sw,
            sh,
        })
    }
    fn hit(self, x: i32, y: i32, drag: bool) -> Option<MousePosition> {
        let (x, y) = (x - self.x, y - self.y);
        if !drag && (x < 0 || y < 0 || x >= self.w || y >= self.h) {
            return None;
        }
        let map = |v: i32, src: i32, dst: i32| {
            ((v.clamp(0, src - 1) * (dst - 1) + (src - 1) / 2) / (src - 1).max(1)) as u16
        };
        Some(MousePosition {
            x: map(x, self.w, self.sw),
            y: map(y, self.h, self.sh),
        })
    }
    fn dirty(self, [x, y, r, b]: Rect) -> RECT {
        RECT {
            left: self.x + x * self.w / self.sw - 1,
            top: self.y + y * self.h / self.sh - 1,
            right: self.x + r * self.w / self.sw + 2,
            bottom: self.y + b * self.h / self.sh + 2,
        }
    }
}
fn bitmap(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}
fn arrow() -> HCURSOR {
    unsafe { LoadCursorW(null_mut(), IDC_ARROW) }
}
struct Cursor {
    handle: HCURSOR,
    owned: bool,
}
impl Drop for Cursor {
    fn drop(&mut self) {
        if self.owned {
            unsafe {
                DestroyCursor(self.handle);
            }
        }
    }
}
impl Cursor {
    fn new(p: Pointer) -> Self {
        if let Pointer::Hidden = p {
            return Self {
                handle: null_mut(),
                owned: false,
            };
        }
        if let Pointer::Bitmap(p) = p {
            let (w, h) = (i32::from(p.width), i32::from(p.height));
            if w > 0 && h > 0 && w <= 512 && h <= 512 && p.bitmap_data.len() == (w * h * 4) as usize
            {
                unsafe {
                    let mut ptr = null_mut();
                    let color = CreateDIBSection(
                        null_mut(),
                        &bitmap(w, h),
                        DIB_RGB_COLORS,
                        &mut ptr,
                        null_mut(),
                        0,
                    );
                    let zeros = vec![0u8; ((w + 15) / 16 * 2 * h) as usize];
                    let mask = CreateBitmap(w, h, 1, 1, zeros.as_ptr().cast());
                    let mut handle = null_mut();
                    if !color.is_null() && !mask.is_null() && !ptr.is_null() {
                        let dst =
                            std::slice::from_raw_parts_mut(ptr.cast::<u8>(), p.bitmap_data.len());
                        for (out, src) in dst
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(p.bitmap_data.as_chunks::<4>().0.iter())
                        {
                            let a = u16::from(src[3]);
                            let pre = |v: u8| ((u16::from(v) * a + 127) / 255) as u8;
                            out.copy_from_slice(&[pre(src[2]), pre(src[1]), pre(src[0]), src[3]]);
                        }
                        handle = CreateIconIndirect(&ICONINFO {
                            fIcon: 0,
                            xHotspot: p.hotspot_x.into(),
                            yHotspot: p.hotspot_y.into(),
                            hbmMask: mask,
                            hbmColor: color,
                        });
                    }
                    if !mask.is_null() {
                        DeleteObject(mask);
                    }
                    if !color.is_null() {
                        DeleteObject(color);
                    }
                    if !handle.is_null() {
                        return Self {
                            handle,
                            owned: true,
                        };
                    }
                }
            }
        }
        Self {
            handle: arrow(),
            owned: false,
        }
    }
}

pub struct Surface {
    hwnd: HWND,
    root: HWND,
    pub shared: Arc<Shared>,
    rect: Cell<Rect>,
    blocked: Cell<bool>,
    menu: Cell<Option<Clip>>,
    fullscreen: Cell<bool>,
    follow: bool,
    policy: SystemKeys,
    queue: RefCell<Option<Arc<input::Queue>>>,
    router: RefCell<input::Router>,
    hook: RefCell<Option<system_keys::Hook>>,
    cursor: RefCell<Cursor>,
    size: Cell<Size>,
}
impl Surface {
    pub fn new(root: HWND, shared: Arc<Shared>, policy: SystemKeys, follow: bool) -> Result<View> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        unsafe {
            let module = GetModuleHandleW(null());
            if !*REGISTERED.get_or_init(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: module,
                    lpszClassName: CLASS,
                    ..Default::default()
                }) != 0
            }) {
                return Err("无法注册远程桌面窗口".into());
            }
            let web = FindWindowExW(root, null_mut(), w!("WRY_WEBVIEW"), null());
            if web.is_null() {
                return Err("找不到远程桌面容器".into());
            }
            let hwnd = CreateWindowExW(
                0,
                CLASS,
                null(),
                WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                web,
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                return Err("无法创建远程桌面".into());
            }
            // The remote IME consumes physical scan codes.
            ImmAssociateContext(hwnd, null_mut());
            shared.hwnd.store(hwnd as isize, Ordering::Release);
            Ok(Rc::new(Self {
                hwnd,
                root,
                shared,
                rect: Cell::new([0; 4]),
                blocked: Cell::new(true),
                menu: Cell::new(None),
                fullscreen: Cell::new(false),
                follow,
                policy,
                queue: RefCell::default(),
                router: RefCell::default(),
                hook: RefCell::default(),
                cursor: RefCell::new(Cursor::new(Pointer::Default)),
                size: Cell::new((0, 0)),
            }))
        }
    }
    fn fit(&self) -> Option<Fit> {
        let [_, _, w, h] = self.rect.get();
        Fit::new(self.size.get(), w, h)
    }
    pub fn clip(&self, rect: Rect, clip: Option<Clip>) -> Result<()> {
        if self.menu.get() == clip && (clip.is_none() || self.rect.get() == rect) {
            return Ok(());
        }
        if clip.is_some() {
            self.release(true)
        }
        unsafe {
            let region = if let Some([x, y, r, b, radius]) = clip {
                if [x, y, r, b, rect[2], rect[3]]
                    .iter()
                    .any(|v| v.unsigned_abs() > 65536)
                {
                    return Err("菜单区域过大".into());
                }
                let outer = CreateRectRgn(0, 0, rect[2], rect[3]);
                let d = 2 * radius.clamp(0, 128);
                let hole = CreateRoundRectRgn(x, y, r + 1, b + 1, d, d);
                let valid = !outer.is_null()
                    && !hole.is_null()
                    && CombineRgn(outer, outer, hole, RGN_DIFF) != 0;
                if !hole.is_null() {
                    DeleteObject(hole);
                }
                if !valid {
                    if !outer.is_null() {
                        DeleteObject(outer);
                    }
                    return Err("无法显示远程桌面菜单".into());
                }
                outer
            } else {
                null_mut()
            };
            // SetWindowRgn takes ownership only on success.
            if SetWindowRgn(self.hwnd, region, 1) == 0 {
                if !region.is_null() {
                    DeleteObject(region);
                }
                return Err("无法更新远程桌面区域".into());
            }
        }
        self.menu.set(clip);
        Ok(())
    }
    pub fn place(&self, rect: Rect, blocked: bool, fullscreen: bool) -> Result<()> {
        let [x, y, w, h] = rect;
        if w > 32768 || h > 32768 {
            return Err("远程桌面区域过大".into());
        }
        let changed = self.rect.replace(rect) != rect;
        let mode = self.fullscreen.replace(fullscreen) != fullscreen;
        self.blocked.set(blocked || w <= 0 || h <= 0);
        let resume = !self
            .shared
            .visible
            .swap(!self.blocked.get(), Ordering::AcqRel)
            && !self.blocked.get();
        if resume {
            refresh(&self.shared);
        }
        let ready = self.shared.queue.lock().unwrap().is_some();
        if self.blocked.get() || !ready || mode {
            self.release(true)
        }
        unsafe {
            let shown = GetWindowLongW(self.hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0;
            if self.blocked.get() || !ready {
                if shown {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
                return Ok(());
            }
            if self.follow {
                let size = dimensions(w, h);
                self.shared.size.send_if_modified(|old| {
                    if *old == size {
                        false
                    } else {
                        *old = size;
                        true
                    }
                });
            }
            if changed || !shown || !GetWindow(self.hwnd, GW_HWNDPREV).is_null() {
                if SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    x,
                    y,
                    w,
                    h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                ) == 0
                {
                    return Err("远程桌面定位失败".into());
                }
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
        Ok(())
    }
    fn refresh(&self) {
        let (dirty, pointer, pos, resized) = {
            let mut f = self.shared.frame.lock().unwrap();
            f.posted = false;
            if self.blocked.get() {
                return;
            }
            let resized = self.size.replace(f.size) != f.size;
            (f.dirty.take(), f.pointer.take(), f.position.take(), resized)
        };
        if let Some(p) = pointer {
            let cursor = Cursor::new(p);
            if self.active() {
                unsafe {
                    SetCursor(cursor.handle);
                }
            }
            self.cursor.replace(cursor);
        }
        if self.shared.capture.load(Ordering::Acquire) == 0 && self.queue.borrow().is_some() {
            self.release(false)
        }
        let shown = unsafe { GetWindowLongW(self.hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0 };
        if (resized || !shown)
            && self
                .place(self.rect.get(), self.blocked.get(), self.fullscreen.get())
                .is_err()
        {
            self.shared
                .send("failed", "远程桌面定位失败".into(), None, Some("render"));
            self.shared.stop();
            return;
        }
        if resized {
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
        if let Some(fit) = self.fit() {
            if let Some(d) = dirty {
                unsafe {
                    InvalidateRect(self.hwnd, &fit.dirty(d), 0);
                }
            }
            if let Some((x, y)) = pos
                && self.active()
                && i32::from(x) < fit.sw
                && i32::from(y) < fit.sh
            {
                let mut point = POINT {
                    x: fit.x + i32::from(x) * fit.w / fit.sw,
                    y: fit.y + i32::from(y) * fit.h / fit.sh,
                };
                unsafe {
                    if ClientToScreen(self.hwnd, &mut point) != 0 {
                        SetCursorPos(point.x, point.y);
                    }
                }
            }
        }
    }
    fn paint(&self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(self.hwnd, &mut ps);
            if !dc.is_null() {
                let f = self.shared.frame.lock().unwrap();
                let [_, _, w, h] = self.rect.get();
                if let Some(fit) = Fit::new(f.size, w, h) {
                    if fit.w != w || fit.h != h {
                        let save = SaveDC(dc);
                        ExcludeClipRect(dc, fit.x, fit.y, fit.x + fit.w, fit.y + fit.h);
                        PatBlt(dc, 0, 0, w, h, BLACKNESS);
                        RestoreDC(dc, save);
                    }
                    SetStretchBltMode(dc, COLORONCOLOR);
                    StretchDIBits(
                        dc,
                        fit.x,
                        fit.y,
                        fit.w,
                        fit.h,
                        0,
                        0,
                        fit.sw,
                        fit.sh,
                        f.data.as_ptr().cast(),
                        &bitmap(fit.sw, fit.sh),
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
            }
            EndPaint(self.hwnd, &ps);
        }
    }
    fn foreground(&self) -> bool {
        !self.blocked.get()
            && self.menu.get().is_none()
            && !self.shared.closed.load(Ordering::Acquire)
            && unsafe {
                GetForegroundWindow() == self.root
                    && IsIconic(self.root) == 0
                    && IsWindowVisible(self.hwnd) != 0
            }
    }
    fn active(&self) -> bool {
        self.shared.capture.load(Ordering::Acquire) != 0
            && self.foreground()
            && unsafe { GetFocus() == self.hwnd }
    }
    fn activate(&self) -> bool {
        if self.active() {
            return true;
        }
        if !self.foreground() {
            return false;
        }
        let Some(q) = self.shared.queue.lock().unwrap().clone() else {
            return false;
        };
        unsafe {
            SetFocus(self.hwnd);
            if GetFocus() != self.hwnd {
                return false;
            }
        }
        let held = [
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LMENU,
            VK_RMENU,
        ]
        .into_iter()
        .filter(|&vk| system_keys::down(vk))
        .map(|vk| {
            Scancode::from_u16(unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC_EX) } as u16)
        });
        self.router.borrow_mut().begin(held);
        let toggled = |vk: u16| unsafe { GetKeyState(vk.into()) & 1 != 0 };
        let sync = keys::synchronize_event(
            toggled(VK_SCROLL),
            toggled(VK_NUMLOCK),
            toggled(VK_CAPITAL),
            toggled(VK_KANA),
        );
        if !q.push(vec![sync], false, false) {
            return false;
        }
        let current = self.shared.queue.lock().unwrap();
        if !current
            .as_ref()
            .is_some_and(|candidate| Arc::ptr_eq(candidate, &q))
        {
            return false;
        }
        self.queue.replace(Some(q));
        let epoch = NEXT_EPOCH.fetch_add(1, Ordering::Relaxed);
        self.shared.capture.store(epoch, Ordering::Release);
        drop(current);
        let remote = self.policy == SystemKeys::Remote
            || (self.policy == SystemKeys::Fullscreen && self.fullscreen.get());
        let hook = remote
            .then(|| system_keys::Hook::start(self.shared.clone(), epoch))
            .flatten();
        let detail = if hook.is_some() {
            "远程输入"
        } else {
            "系统键留在本机"
        };
        self.hook.replace(hook);
        self.shared.event("capture", detail);
        true
    }
    pub fn release(&self, unfocus: bool) {
        let owned = self.shared.capture.swap(0, Ordering::AcqRel) != 0;
        self.hook.borrow_mut().take();
        let packet = self.router.borrow_mut().release();
        if let Some(q) = self.queue.borrow_mut().take() {
            q.push(packet, false, true);
        }
        unsafe {
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
            if unfocus && GetFocus() == self.hwnd {
                SetFocus(self.root);
            }
        }
        if owned {
            self.shared.event("release", "");
        }
    }
    pub fn close(&self) {
        self.release(true);
        self.shared.stop();
        if self.shared.hwnd.swap(0, Ordering::AcqRel) != 0 {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
    pub fn send_chord(&self, keys: &[u16]) -> Result<()> {
        if self.foreground()
            && let Some(q) = self.shared.queue.lock().unwrap().clone()
        {
            self.release(true);
            if q.push(input::chord(keys), false, false) {
                return Ok(());
            }
        }
        Err("请先切换到已连接的远程桌面".into())
    }
    fn send(&self, motion: bool, build: impl FnOnce(&mut input::Router) -> input::Batch) {
        let sent = self
            .queue
            .borrow()
            .as_ref()
            .is_some_and(|q| q.enqueue(motion, false, || build(&mut self.router.borrow_mut())));
        if !sent {
            self.release(true);
            self.shared.event("release", "输入队列已满，请重新点击画面");
        }
    }
    fn key(&self, scan: u16, up: bool, repeat: bool) {
        self.send(false, |r| r.key(Scancode::from_u16(scan), up, repeat));
    }
    fn mouse(&self, msg: u32, w: WPARAM, l: LPARAM) {
        let Some(fit) = self.fit() else { return };
        let mut point = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        let wheel = matches!(msg, WM_MOUSEWHEEL | WM_MOUSEHWHEEL);
        if wheel {
            unsafe {
                ScreenToClient(self.hwnd, &mut point);
            }
        }
        let pressed = matches!(
            msg,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        );
        if pressed && self.menu.get().is_some() {
            self.shared.event("dismiss", "");
            return;
        }
        let Some(pos) = fit.hit(point.x, point.y, self.router.borrow().dragging()) else {
            return;
        };
        if !(if pressed {
            self.activate()
        } else {
            self.active()
        }) {
            return;
        }
        let op = if wheel {
            Some(Operation::WheelRotations(WheelRotations {
                is_vertical: msg == WM_MOUSEWHEEL,
                rotation_units: (w >> 16) as i16,
            }))
        } else if msg == WM_MOUSEMOVE {
            None
        } else {
            let button = match msg {
                WM_LBUTTONDOWN | WM_LBUTTONUP => MouseButton::Left,
                WM_RBUTTONDOWN | WM_RBUTTONUP => MouseButton::Right,
                WM_MBUTTONDOWN | WM_MBUTTONUP => MouseButton::Middle,
                _ if w >> 16 == 1 => MouseButton::X1,
                _ => MouseButton::X2,
            };
            if pressed {
                unsafe {
                    SetCapture(self.hwnd);
                }
                Some(Operation::MouseButtonPressed(button))
            } else {
                Some(Operation::MouseButtonReleased(button))
            }
        };
        self.send(msg == WM_MOUSEMOVE, |r| {
            r.mouse(std::iter::once(Operation::MouseMove(pos)).chain(op))
        });
        if !self.router.borrow().dragging() && unsafe { GetCapture() == self.hwnd } {
            unsafe {
                ReleaseCapture();
            }
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let v = VIEWS.with(|m| m.borrow().values().find(|v| v.hwnd == hwnd).cloned());
    if let Some(v) = v {
        match msg {
            REFRESH => v.refresh(),
            WM_PAINT => v.paint(),
            WM_ERASEBKGND => return 1,
            WM_SETCURSOR => {
                unsafe {
                    SetCursor(if v.active() {
                        v.cursor.borrow().handle
                    } else {
                        arrow()
                    });
                }
                return 1;
            }
            WM_KILLFOCUS | WM_CANCELMODE => v.release(false),
            WM_CHAR | WM_SYSCHAR | WM_DEADCHAR | WM_SYSDEADCHAR if v.active() => return 0,
            WM_CAPTURECHANGED if v.router.borrow().dragging() => v.release(false),
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
            | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP | WM_MOUSEMOVE | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL => v.mouse(msg, w, l),
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP if v.active() => {
                let up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
                if !up
                    && w == VK_F12 as usize
                    && [VK_CONTROL, VK_MENU, VK_SHIFT]
                        .into_iter()
                        .all(system_keys::down)
                {
                    v.release(true);
                    return 0;
                }
                if matches!(w as u16, VK_LWIN | VK_RWIN)
                    || (w == VK_F4 as usize && msg == WM_SYSKEYDOWN && v.hook.borrow().is_none())
                {
                    return unsafe { DefWindowProcW(hwnd, msg, w, l) };
                }
                let scan = ((l >> 16) & 255) as u16 | if l & (1 << 24) != 0 { 0xe000 } else { 0 };
                if scan != 0 {
                    v.key(scan, up, l & (1 << 30) != 0)
                }
            }
            system_keys::SYSTEM
                if v.active() && v.shared.capture.load(Ordering::Acquire) == l as u64 =>
            {
                v.key(w as u16, w & 0x10000 != 0, w & 0x20000 != 0);
            }
            system_keys::UNAVAILABLE if v.shared.capture.load(Ordering::Acquire) == l as u64 => {
                v.hook.borrow_mut().take();
                v.shared.event("capture", "系统键留在本机");
            }
            WM_NCDESTROY => {
                v.release(false);
                v.shared.hwnd.store(0, Ordering::Release);
                v.shared.stop();
                return unsafe { DefWindowProcW(hwnd, msg, w, l) };
            }
            _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dirty_copy_preserves_pixels_outside_the_update() {
        let (s, _) = Shared::new((9, 1), Channel::new(|_| Ok(())), (800, 600));
        let img = DecodedImage::new(
            ironrdp::graphics::image_processing::PixelFormat::BgrA32,
            800,
            600,
        );
        let patch = InclusiveRectangle {
            left: 2,
            top: 3,
            right: 12,
            bottom: 26,
        };
        update(&s, &img, patch.clone()).unwrap();
        {
            let mut f = s.frame.lock().unwrap();
            assert_eq!(f.dirty.take(), Some([0, 0, 800, 600]));
            f.data.fill(1);
        }
        update(&s, &img, patch).unwrap();
        let f = s.frame.lock().unwrap();
        assert_eq!(f.dirty, Some([2, 3, 13, 27]));
        assert_eq!(f.data[0], 1);
        assert_eq!(f.data[(3 * 800 + 2) * 4], 0);
        assert_eq!(f.data[(26 * 800 + 12) * 4], 0);
        assert_eq!(f.data[(26 * 800 + 13) * 4], 1);
        assert!(!f.posted);
    }
    #[test]
    fn letterbox_corners_and_drag_outside() {
        for w in [1000, 1250, 1500] {
            let f = Fit::new((1920, 1080), w, w).unwrap();
            assert!(f.hit(0, 0, false).is_none());
            assert_eq!(f.hit(0, f.y, false), Some(MousePosition { x: 0, y: 0 }));
            assert_eq!(
                f.hit(w - 1, f.y + f.h - 1, false),
                Some(MousePosition { x: 1919, y: 1079 })
            );
            assert_eq!(
                f.hit(-30, 5000, true),
                Some(MousePosition { x: 0, y: 1079 })
            );
        }
    }
}

#[test]
#[ignore = "requires an interactive Windows desktop and WebView2"]
fn native_surface_lifecycle() {
    unsafe extern "C" {
        fn sm_probe_corners(parent: HWND) -> bool;
    }
    let app = tauri::Builder::default()
        .any_thread()
        .build(tauri::generate_context!())
        .unwrap();
    let mut config = app.config().app.windows[0].clone();
    config.label = "rdp-test".into();
    config.url = tauri::WebviewUrl::External("about:blank".parse().unwrap());
    config.visible = false;
    let win = tauri::WebviewWindowBuilder::from_config(&app, &config)
        .unwrap()
        .build()
        .unwrap();
    crate::update_corners(&win.as_ref().window());
    let root = win.hwnd().unwrap().0;
    assert!(unsafe { sm_probe_corners(root) });
    assert_eq!(win.outer_size().unwrap(), win.inner_size().unwrap());
    unsafe {
        ShowWindow(root, SW_SHOWNOACTIVATE);
    }
    for attempt in 1..=30 {
        let target = (1, attempt);
        let (s, _) = Shared::new(target, Channel::new(|_| Ok(())), (640, 480));
        let v = Surface::new(root, s.clone(), SystemKeys::Local, true).unwrap();
        VIEWS.with(|m| m.borrow_mut().insert(target, v.clone()));
        let hwnd = v.hwnd;
        let rect = [20, 40, 640, 480];
        v.place(rect, false, false).unwrap();
        assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        {
            let mut f = s.frame.lock().unwrap();
            f.size = (640, 480);
            f.data = [45, 123, 222, 255].repeat(640 * 480);
            f.merge([0, 0, 640, 480]);
        }
        *s.queue.lock().unwrap() = Some(Arc::default());
        v.refresh();
        unsafe {
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_eq!(GetTopWindow(GetParent(hwnd)), hwnd);
            assert_ne!(GetFocus(), hwnd);
            UpdateWindow(hwnd);
            let dc = GetDC(hwnd);
            let pixel = GetPixel(dc, 32, 32);
            ReleaseDC(hwnd, dc);
            assert_eq!(pixel, 0x002d7bde);
            v.clip(rect, Some([30, -20, 520, 200, 9])).unwrap();
            let region = CreateRectRgn(0, 0, 0, 0);
            assert_ne!(GetWindowRgn(hwnd, region), 0);
            assert_eq!(PtInRegion(region, 42, 12), 0);
            assert_ne!(PtInRegion(region, 42, 220), 0);
            DeleteObject(region);
            v.clip(rect, None).unwrap();
            SetFocus(hwnd);
            SetCapture(hwnd);
            assert_eq!(GetCapture(), hwnd);
            v.place([0; 4], true, false).unwrap();
            assert_ne!(GetCapture(), hwnd);
            assert_ne!(GetFocus(), hwnd);
            assert_eq!(IsWindowVisible(hwnd), 0);
            v.place([20, 40, 720, 510], false, false).unwrap();
            assert_ne!(GetFocus(), hwnd);
            assert_eq!(s.capture.load(Ordering::Acquire), 0);
            assert_ne!(IsWindowVisible(hwnd), 0);
            if attempt == 30 {
                measure_paint(&v);
            }
            cleanup();
            v.close();
            assert_eq!(IsWindow(hwnd), 0);
        }
        assert!(s.closed.load(Ordering::Acquire));
        assert!(view(target).is_err());
        if matches!(attempt, 1 | 10 | 20 | 30) {
            use windows_sys::Win32::System::Threading::*;
            unsafe {
                let process = GetCurrentProcess();
                let mut handles = 0;
                assert_ne!(GetProcessHandleCount(process, &mut handles), 0);
                eprintln!(
                    "round {attempt}: handles={handles} GDI={} USER={}",
                    GetGuiResources(process, GR_GDIOBJECTS),
                    GetGuiResources(process, GR_USEROBJECTS)
                );
            }
        }
    }
    unsafe {
        ShowWindow(root, SW_HIDE);
    }
}

// Local copy + message dispatch + scaled GDI paint, excluding the decoder,
// network, compositor and monitor. Timings are diagnostic, not pass criteria.
#[cfg(test)]
fn measure_paint(v: &Surface) {
    use ironrdp::graphics::image_processing::PixelFormat;
    use std::time::Instant;
    let image = DecodedImage::new(PixelFormat::BgrA32, 1920, 1080);
    v.place([0, 0, 1280, 720], false, false).unwrap();
    for (width, height) in [(64, 64), (1920, 1080)] {
        let mut samples = Vec::with_capacity(120);
        for round in 0..130 {
            let start = Instant::now();
            update(
                &v.shared,
                &image,
                InclusiveRectangle {
                    left: 0,
                    top: 0,
                    right: width - 1,
                    bottom: height - 1,
                },
            )
            .unwrap();
            unsafe {
                let mut msg = MSG::default();
                assert_ne!(
                    PeekMessageW(&mut msg, v.hwnd, REFRESH, REFRESH, PM_REMOVE),
                    0
                );
                DispatchMessageW(&msg);
                assert_ne!(UpdateWindow(v.hwnd), 0);
                GdiFlush();
            }
            if round >= 10 {
                samples.push(start.elapsed().as_micros());
            }
        }
        samples.sort_unstable();
        eprintln!(
            "{width}x{height} to 1280x720 viewport: n=120 p50={}us p95={}us max={}us",
            samples[59], samples[113], samples[119]
        );
    }
}
