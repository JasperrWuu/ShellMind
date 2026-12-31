//! Per-attempt, delete-on-close spool. The transport never waits for the disk.
use super::*;
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    sync::mpsc::{self, SyncSender},
    time::{SystemTime, UNIX_EPOCH},
};
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
#[derive(Default)]
struct Text {
    body: String,
    hidden: bool,
    redacted: bool,
    redraw: bool,
    cr: bool,
    prefix: String,
    sensitive: bool,
}
impl vte::Perform for Text {
    fn print(&mut self, c: char) {
        self.cr = false;
        if self.hidden || self.sensitive {
            self.redacted = true;
            if !self.body.ends_with('•') {
                self.body.push('•')
            }
            return;
        }
        self.prefix.push(c.to_ascii_lowercase());
        if self.prefix.len() > 64 {
            self.prefix.remove(0);
        }
        self.body.push(c);
        if [
            "password",
            "passwd",
            "passphrase",
            "secret",
            "token",
            "api_key",
            "api-key",
            "apikey",
            "authorization",
            "密码",
            "口令",
            "密钥",
        ]
        .iter()
        .any(|s| self.prefix.ends_with(s))
        {
            self.sensitive = true;
        }
    }
    fn execute(&mut self, b: u8) {
        match b {
            10 | 13 => {
                if b != 10 || !self.cr {
                    self.body.push('\n')
                }
                self.cr = b == 13;
                self.prefix.clear();
                self.sensitive = false;
            }
            9 => self.print('\t'),
            8 => {
                self.redraw = true;
                self.body.push('\u{2408}')
            }
            _ => {}
        }
    }
    fn csi_dispatch(&mut self, p: &vte::Params, _: &[u8], _: bool, c: char) {
        if c == 'm' {
            for group in p.iter() {
                match group.first() {
                    Some(8) => self.hidden = true,
                    Some(0 | 28) => self.hidden = false,
                    _ => {}
                }
            }
        }
        if matches!(c, 'J' | 'H' | 'K' | 'f' | 'A' | 'D') {
            self.redraw = true
        }
    }
}
struct Index {
    seq: u32,
    ms: u64,
    offset: u64,
    size: usize,
    redacted: bool,
    redraw: bool,
    cmd: Option<u64>,
}
#[derive(Default)]
struct Data {
    index: Vec<Index>,
    file: Option<File>,
    high: u32,
    gaps: Vec<(u32, u32)>,
}
struct Frame(u32, u64, Vec<u8>, Option<u64>);
pub struct Tape {
    data: Arc<Mutex<Data>>,
    sender: SyncSender<Frame>,
    lost: Arc<std::sync::atomic::AtomicU32>,
}
#[derive(Deserialize, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub target: Option<Target>,
    pub cursor: Option<u32>,
    pub until: Option<u32>,
    pub forward: bool,
    pub limit: usize,
    pub query: String,
    pub from_ms: Option<u64>,
    pub to_ms: Option<u64>,
    pub command_id: Option<u64>,
}
impl Tape {
    pub fn new() -> Self {
        let data = Arc::new(Mutex::new(Data::default()));
        let (sender, rx) = mpsc::sync_channel::<Frame>(128);
        let sink = data.clone();
        let lost = Arc::new(std::sync::atomic::AtomicU32::new(0));
        std::thread::spawn(move || {
            let mut file = tempfile::tempfile().ok();
            let mut offset = 0;
            let mut text = Text::default();
            let mut parser = vte::Parser::new();
            let mut previous = 0;
            for Frame(seq, ms, bytes, cmd) in rx {
                if previous + 1 != seq {
                    parser = vte::Parser::new();
                    text.sensitive = true;
                }
                previous = seq;
                parser.advance(&mut text, &bytes);
                let size = text.body.len();
                let mut d = sink.lock().unwrap();
                // Bound the resident index and disk use. Once exhausted the
                // remaining range is represented by an explicit gap.
                let ok = d.index.len() < 2_000_000
                    && offset + size as u64 <= 1024 * 1024 * 1024
                    && file.as_mut().is_some_and(|f| {
                        f.seek(SeekFrom::Start(offset)).is_ok()
                            && f.write_all(text.body.as_bytes()).is_ok()
                    });
                if d.file.is_none() {
                    d.file = file.as_ref().and_then(|f| f.try_clone().ok())
                }
                let start = d.high + 1;
                if start < seq {
                    d.gaps.push((start, seq - 1))
                }
                d.high = seq;
                if ok && d.file.is_some() {
                    d.index.push(Index {
                        seq,
                        ms,
                        offset,
                        size,
                        redacted: text.redacted,
                        redraw: text.redraw,
                        cmd,
                    });
                    offset += size as u64;
                } else {
                    file = None;
                    if let Some((_, b)) = d.gaps.last_mut().filter(|(_, b)| *b + 1 == seq) {
                        *b = seq
                    } else {
                        d.gaps.push((seq, seq))
                    }
                }
                text.body.clear();
                text.redacted = false;
                text.redraw = false;
            }
        });
        Self { data, sender, lost }
    }
    pub fn push(&self, seq: u32, bytes: &[u8], cmd: Option<u64>) {
        if self
            .sender
            .try_send(Frame(seq, now(), bytes.to_vec(), cmd))
            .is_err()
        {
            self.lost.store(seq, Ordering::Release);
        }
    }
    pub fn high(&self) -> u32 {
        self.data
            .lock()
            .unwrap()
            .high
            .max(self.lost.load(Ordering::Acquire))
    }
    pub fn page(&self, q: &Query) -> Result<Value> {
        use std::os::windows::fs::FileExt;
        let d = self.data.lock().unwrap();
        let high = d.high.max(self.lost.load(Ordering::Acquire));
        let until = q.until.unwrap_or(high).min(high);
        let cursor = q.cursor.unwrap_or(if q.forward {
            0
        } else {
            until.saturating_add(1)
        });
        let limit = if q.limit == 0 { 64 } else { q.limit.min(256) };
        let needle = q.query.to_lowercase();
        let mut rows = vec![];
        let mut total = 0;
        let mut next = None;
        let mut more = false;
        let mut redacted = false;
        let mut gaps = d.gaps.clone();
        if high > d.high {
            gaps.push((d.high + 1, high))
        }
        gaps.retain(|(a, b)| *a <= until && if q.forward { *b > cursor } else { *a < cursor });
        let range = &d.index[..d.index.partition_point(|e| e.seq <= until)];
        let items: Box<dyn Iterator<Item = &Index>> = if q.forward {
            Box::new(range[range.partition_point(|e| e.seq <= cursor)..].iter())
        } else {
            Box::new(
                range[..range.partition_point(|e| e.seq < cursor)]
                    .iter()
                    .rev(),
            )
        };
        let mut first = None;
        let mut last = None;
        for (i, e) in items.enumerate() {
            if rows.len() >= limit || total >= 96 * 1024 || i >= 1024 {
                more = true;
                break;
            }
            next = Some(e.seq);
            if q.command_id.is_some() && e.cmd != q.command_id
                || q.from_ms.is_some_and(|t| e.ms < t)
                || q.to_ms.is_some_and(|t| e.ms > t)
            {
                continue;
            }
            let mut bytes = vec![0; e.size];
            if e.size > 0
                && !d
                    .file
                    .as_ref()
                    .is_some_and(|f| f.seek_read(&mut bytes, e.offset).ok() == Some(e.size))
            {
                gaps.push((e.seq, e.seq));
                continue;
            }
            let s = String::from_utf8_lossy(&bytes);
            if !needle.is_empty() && !s.to_lowercase().contains(&needle) {
                continue;
            }
            first = Some(first.unwrap_or(e.seq).min(e.seq));
            last = Some(last.unwrap_or(e.seq).max(e.seq));
            total += e.size;
            redacted |= e.redacted;
            rows.push(json!({"seq":e.seq,"time":e.ms,"text":s,"commandId":e.cmd,"kind":if e.redraw{"redraw"}else{"output"},"attribution":if e.cmd.is_some(){"inferred"}else{"unknown"}}));
        }
        if !q.forward {
            rows.reverse()
        }
        Ok(
            json!({"target":q.target,"capturedAt":now(),"firstSeq":first,"lastSeq":last,"entries":rows,"nextCursor":next,"highWatermark":until,"hasMore":more,"gaps":gaps,"redacted":redacted}),
        )
    }
}
