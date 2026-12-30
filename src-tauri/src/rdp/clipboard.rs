//! Text-only CLIPRDR. A capture epoch is invalidated synchronously on blur.
//! Ignore content predating the connection and any clipboard sequence that
//! was published by an RDP session, including one in another tab.
use super::*;
use ironrdp::{
    cliprdr::{CliprdrClient, backend::CliprdrBackend, pdu::*},
    session::ActiveStage,
};
use std::{ptr::null_mut, sync::Weak};
use windows_sys::Win32::{
    Foundation::GlobalFree,
    System::{DataExchange::*, Memory::*},
    UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetForegroundWindow},
};
const MAX: usize = 1024 * 1024;
const TEXT: ClipboardFormatId = ClipboardFormatId::CF_UNICODETEXT;
static REMOTE_SEQUENCE: AtomicU32 = AtomicU32::new(0);

#[derive(Default, Debug)]
struct Text {
    shared: Weak<Shared>,
    epoch: u64,
    sequence: u32,
    advertised: Option<(u64, String)>,
    requested: Option<(u64, u32)>,
    remote: Option<u64>,
    reply: Option<u64>,
    init: bool,
}
pub fn client(shared: &Arc<Shared>) -> CliprdrClient {
    CliprdrClient::new(Box::new(Text {
        shared: Arc::downgrade(shared),
        sequence: sequence(),
        ..Text::default()
    }))
}
fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
fn epoch(s: &Shared) -> u64 {
    let hwnd = s.hwnd.load(Ordering::Acquire) as windows_sys::Win32::Foundation::HWND;
    let id = s.capture.load(Ordering::Acquire);
    if id == 0 || hwnd.is_null() || unsafe { GetAncestor(hwnd, GA_ROOT) != GetForegroundWindow() } {
        return 0;
    }
    id
}
fn decode(data: &[u8]) -> Option<String> {
    if data.len() > MAX || !data.len().is_multiple_of(2) {
        return None;
    }
    let units = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .take_while(|&v| v != 0)
        .collect::<Vec<_>>();
    String::from_utf16(&units).ok()
}
fn read() -> Option<String> {
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(13);
        let mut value = None;
        if !h.is_null() {
            let len = GlobalSize(h);
            if len <= MAX {
                let p = GlobalLock(h);
                if !p.is_null() {
                    value = decode(std::slice::from_raw_parts(p.cast(), len));
                    GlobalUnlock(h);
                }
            }
        }
        CloseClipboard();
        value
    }
}
fn publish(shared: &Shared, id: u64, seq: u32, value: &str) -> Option<u32> {
    let units = value.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let bytes = units.len() * 2;
    if bytes > MAX {
        return None;
    }
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if h.is_null() {
            return None;
        }
        let p = GlobalLock(h);
        if p.is_null() {
            GlobalFree(h);
            return None;
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), p.cast(), units.len());
        GlobalUnlock(h);
        let mut written = None;
        let hwnd = shared.hwnd.load(Ordering::Acquire) as windows_sys::Win32::Foundation::HWND;
        if !hwnd.is_null() && OpenClipboard(hwnd) != 0 {
            if id != 0
                && epoch(shared) == id
                && sequence() == seq
                && EmptyClipboard() != 0
                && !SetClipboardData(13, h).is_null()
            {
                let n = sequence();
                REMOTE_SEQUENCE.store(n, Ordering::Release);
                written = Some(n);
            }
            CloseClipboard();
        }
        if written.is_none() {
            GlobalFree(h);
        }
        written
    }
}
impl ironrdp::core::AsAny for Text {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
impl CliprdrBackend for Text {
    fn max_message_size(&self) -> Option<usize> {
        Some(MAX + 8)
    }
    fn temporary_directory(&self) -> &str {
        ""
    }
    fn client_capabilities(&self) -> ClipboardGeneralCapabilityFlags {
        ClipboardGeneralCapabilityFlags::USE_LONG_FORMAT_NAMES
    }
    fn on_ready(&mut self) {}
    fn on_request_format_list(&mut self) {
        self.init = true
    }
    fn on_process_negotiated_capabilities(&mut self, _: ClipboardGeneralCapabilityFlags) {}
    fn on_remote_copy(&mut self, formats: &[ClipboardFormat]) {
        let id = self.shared.upgrade().map_or(0, |s| epoch(&s));
        self.remote = (id != 0 && formats.iter().any(|f| f.id == TEXT)).then_some(id);
    }
    fn on_remote_empty_copy(&mut self) {
        self.remote = None;
    }
    fn on_format_data_request(&mut self, r: FormatDataRequest) {
        self.reply = Some(if r.format == TEXT {
            self.shared.upgrade().map_or(0, |s| epoch(&s))
        } else {
            0
        })
    }
    fn on_format_data_response(&mut self, r: FormatDataResponse<'_>) {
        let Some((id, seq)) = self.requested.take() else {
            return;
        };
        if !r.is_error()
            && let Some(s) = self.shared.upgrade()
            && epoch(&s) == id
            && let Some(value) = decode(r.data())
            && let Some(n) = publish(&s, id, seq, &value)
        {
            self.sequence = n;
            self.advertised = None;
        }
    }
    fn on_file_contents_request(&mut self, _: FileContentsRequest) {}
    fn on_file_contents_response(&mut self, _: FileContentsResponse<'_>) {}
    fn on_lock(&mut self, _: LockDataId) {}
    fn on_unlock(&mut self, _: LockDataId) {}
}

pub fn poll(stage: &mut ActiveStage) -> Vec<Vec<u8>> {
    let Some(client) = stage.get_svc_processor_mut::<CliprdrClient>() else {
        return vec![];
    };
    let Some(t) = client.downcast_backend_mut::<Text>() else {
        return vec![];
    };
    let Some(s) = t.shared.upgrade() else {
        return vec![];
    };
    let id = epoch(&s);
    if t.epoch != id {
        t.epoch = id;
        t.advertised = None;
        // Keep an outstanding request's original epoch until its reply is
        // discarded: the wire response has no request id.
    }
    if id == 0 && !t.init && t.reply.is_none() {
        return vec![];
    }
    let current = sequence();
    let init = std::mem::take(&mut t.init);
    let changed = id != 0 && current != t.sequence;
    if changed {
        t.sequence = current;
        t.advertised = if current == REMOTE_SEQUENCE.load(Ordering::Acquire) {
            None
        } else {
            read()
                .filter(|_| {
                    epoch(&s) == id
                        && sequence() == current
                        && current != REMOTE_SEQUENCE.load(Ordering::Acquire)
                })
                .map(|v| (id, v))
        };
    }
    let reply = t.reply.take().map(|requested| match &t.advertised {
        Some((owner, v)) if requested == id && *owner == id && id != 0 && epoch(&s) == id => {
            FormatDataResponse::new_unicode_string(v)
        }
        _ => FormatDataResponse::new_error(),
    });
    let paste = t.requested.is_none() && t.remote.take() == Some(id) && id != 0;
    if paste {
        t.requested = Some((id, current));
    }
    let text = t.advertised.is_some();
    let mut messages = Vec::new();
    if init || (changed && current != REMOTE_SEQUENCE.load(Ordering::Acquire)) {
        let formats = [ClipboardFormat::new(TEXT)];
        messages.push(client.initiate_copy(if text { &formats } else { &[] }));
    }
    if let Some(r) = reply {
        messages.push(client.submit_format_data(r));
    }
    if paste {
        messages.push(client.initiate_paste(TEXT));
    }
    messages
        .into_iter()
        .flatten()
        .filter_map(|m| stage.process_svc_processor_messages(m).ok())
        .collect()
}
#[test]
fn clipboard_unicode_newlines_and_limits() {
    let text = "中文😀\r\nLine 2";
    assert_eq!(
        decode(FormatDataResponse::new_unicode_string(text).data()).as_deref(),
        Some(text)
    );
    assert!(decode(&[0]).is_none());
    assert!(decode(&vec![0; MAX + 2]).is_none());
}
