//! Personal patch: the loopback server a movie's first picture is taken through, after the one
//! the Files pane shows a PDF through (`pdf/server.rs`).
//!
//! No movie a reply names is handed to this process's decoders before its Play is pressed. For
//! the picture a tile shows before that, the browser engine's sandboxed processes read the movie
//! instead, in a private tab nobody sees. What they may read is this server's to decide:
//! - It binds `127.0.0.1:0` only, and starts with the first picture asked for.
//! - Each movie gets a fresh 128-bit random token. Under `/<token>/` lie a fixed page, its fixed
//!   script, and the bytes of that one file, read from the handle opened when it was verified.
//!   Nothing else is served, and nothing is written.
//! - The page may load nothing from anywhere else (`Content-Security-Policy`), and hands back one
//!   small JPEG with the movie's size and length. The token is revoked as soon as it has.
//! - `Host` must be this server and no request may come from another site, as for a PDF.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::time::Duration;

const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_CONCURRENT_CONNS: usize = 16;
/// The most a page may hand back: a JPEG no wider or taller than 1280 pixels.
const MAX_SHOT_BYTES: usize = 4 * 1024 * 1024;
const CHUNK: usize = 64 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

const PAGE: &str = "<!doctype html><meta charset=\"utf-8\"><title></title><script src=\"p.js\"></script>";
const PAGE_POLICY: &str = "default-src 'none'; script-src 'self'; media-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'";
/// Loads the movie silent and still, steps to its first picture, draws that and posts it back.
const SCRIPT: &str = r#"(() => {
  let sent = false;
  const send = (query, body) => {
    if (sent) return;
    sent = true;
    fetch("r?" + query, { method: "POST", body: body || "" }).catch(() => {});
  };
  const fail = () => send("e=1");
  const v = document.createElement("video");
  v.muted = true;
  v.preload = "metadata";
  v.playsInline = true;
  setTimeout(fail, 8000);
  v.onerror = fail;
  v.onloadedmetadata = () => {
    if (!v.videoWidth || !v.videoHeight) return fail();
    v.currentTime = Math.min(0.1, (isFinite(v.duration) ? v.duration : 0) / 2);
  };
  v.onseeked = () => {
    try {
      const k = Math.min(1, 1280 / Math.max(v.videoWidth, v.videoHeight));
      const c = document.createElement("canvas");
      c.width = Math.max(1, Math.round(v.videoWidth * k));
      c.height = Math.max(1, Math.round(v.videoHeight * k));
      c.getContext("2d").drawImage(v, 0, 0, c.width, c.height);
      const length = isFinite(v.duration) ? v.duration : 0;
      const query = "w=" + v.videoWidth + "&h=" + v.videoHeight + "&d=" + length;
      c.toBlob((blob) => {
        if (!blob) return fail();
        send(query, blob);
        v.removeAttribute("src");
        v.load();
      }, "image/jpeg", 0.82);
    } catch (e) {
      fail();
    }
  };
  v.src = "v";
})();
"#;

/// What the page hands back: the movie's size and length, and its first picture as a JPEG.
pub(super) struct Shot {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) length: f64,
    pub(super) jpeg: Vec<u8>,
}

type Done = Box<dyn Fn(Option<Shot>) + Send>;

struct Entry {
    file: File,
    size: u64,
    mime: &'static str,
    done: Mutex<Done>,
}

pub(super) struct PosterServer {
    port: u16,
    entries: Arc<RwLock<HashMap<String, Arc<Entry>>>>,
}

struct ConnGuard(Arc<AtomicUsize>);

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

static SERVER: OnceLock<Result<Arc<PosterServer>, String>> = OnceLock::new();

impl PosterServer {
    pub(super) fn global() -> Result<Arc<Self>, String> {
        SERVER.get_or_init(Self::start).clone()
    }

    fn start() -> Result<Arc<Self>, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let entries: Arc<RwLock<HashMap<String, Arc<Entry>>>> = Arc::new(RwLock::new(HashMap::new()));
        let accept_entries = Arc::clone(&entries);
        let active = Arc::new(AtomicUsize::new(0));
        std::thread::Builder::new()
            .name("reply-poster-http".into())
            .spawn(move || accept_loop(listener, port, accept_entries, active))
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(Self { port, entries }))
    }

    /// Serves `file` (a movie named `name`, `size` bytes long) under a fresh token, and returns the
    /// token with the address of its page. `done` hears what the page hands back.
    pub(super) fn register(&self, file: File, size: u64, name: &str, done: Done) -> Result<(String, String), String> {
        let token = random_token()?;
        let url = format!("http://127.0.0.1:{}/{token}/p.html", self.port);
        let entry = Entry { file, size, mime: mime_of(name), done: Mutex::new(done) };
        self.entries.write().unwrap_or_else(PoisonError::into_inner).insert(token.clone(), Arc::new(entry));
        Ok((token, url))
    }

    /// Revokes `token` and closes its file.
    pub(super) fn revoke(&self, token: &str) {
        self.entries.write().unwrap_or_else(PoisonError::into_inner).remove(token);
    }
}

/// What the engine is told the file is. It reads a QuickTime movie as the MPEG-4 file it nearly is.
fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "webm" | "mkv" => "video/webm",
        "ogv" | "ogg" => "video/ogg",
        _ => "video/mp4",
    }
}

fn accept_loop(listener: TcpListener, port: u16, entries: Arc<RwLock<HashMap<String, Arc<Entry>>>>, active: Arc<AtomicUsize>) {
    for incoming in listener.incoming() {
        let Ok(stream) = incoming else { continue };
        if active.fetch_add(1, Ordering::AcqRel) >= MAX_CONCURRENT_CONNS {
            active.fetch_sub(1, Ordering::AcqRel);
            continue;
        }
        let entries = Arc::clone(&entries);
        let guard = ConnGuard(Arc::clone(&active));
        drop(std::thread::Builder::new().name("reply-poster-conn".into()).spawn(move || {
            let _guard = guard;
            handle_connection(stream, port, &entries);
        }));
    }
}

fn handle_connection(mut stream: TcpStream, port: u16, entries: &RwLock<HashMap<String, Arc<Entry>>>) {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let Some((head, rest)) = read_head(&mut stream) else { return };
    let Ok(head) = std::str::from_utf8(&head) else { return status(&mut stream, "400 Bad Request") };
    let mut lines = head.split("\r\n");
    let mut parts = lines.next().unwrap_or("").split_ascii_whitespace();
    let (Some(method), Some(target), Some(_)) = (parts.next(), parts.next(), parts.next()) else {
        return status(&mut stream, "400 Bad Request");
    };
    let origin = format!("http://127.0.0.1:{port}");
    let host = &origin["http://".len()..];
    let (mut hosts, mut allowed) = (0usize, true);
    let mut range: Option<&str> = None;
    let mut length: Option<usize> = None;
    for line in lines {
        let Some((key, value)) = line.split_once(':') else { continue };
        let (key, value) = (key.trim(), value.trim());
        if key.eq_ignore_ascii_case("host") {
            hosts += 1;
            allowed &= value == host;
        } else if key.eq_ignore_ascii_case("sec-fetch-site") {
            allowed &= !value.eq_ignore_ascii_case("cross-site");
        } else if key.eq_ignore_ascii_case("origin") {
            allowed &= value.eq_ignore_ascii_case(&origin);
        } else if key.eq_ignore_ascii_case("range") && range.is_none() {
            range = Some(value);
        } else if key.eq_ignore_ascii_case("content-length") {
            length = value.parse().ok();
        }
    }
    if hosts != 1 || !allowed {
        return status(&mut stream, "403 Forbidden");
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let Some((token, name)) = path.strip_prefix('/').and_then(|rest| rest.split_once('/')) else {
        return status(&mut stream, "404 Not Found");
    };
    if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return status(&mut stream, "404 Not Found");
    }
    let Some(entry) = lookup(entries, token) else { return status(&mut stream, "404 Not Found") };
    match (method, name) {
        ("GET", "p.html") => text(&mut stream, "text/html; charset=utf-8", PAGE, true),
        ("GET", "p.js") => text(&mut stream, "text/javascript; charset=utf-8", SCRIPT, false),
        ("GET" | "HEAD", "v") => movie(&mut stream, &entry, range, method == "HEAD"),
        ("POST", "r") => {
            let shot = read_shot(&mut stream, query, rest, length);
            status(&mut stream, "204 No Content");
            (entry.done.lock().unwrap_or_else(PoisonError::into_inner))(shot);
        }
        _ => status(&mut stream, "404 Not Found"),
    }
}

fn lookup(entries: &RwLock<HashMap<String, Arc<Entry>>>, token: &str) -> Option<Arc<Entry>> {
    let map = entries.read().unwrap_or_else(PoisonError::into_inner);
    let mut found = None;
    for (key, entry) in map.iter() {
        if same(key.as_bytes(), token.as_bytes()) {
            found = Some(Arc::clone(entry));
        }
    }
    found
}

/// Whether `a` is `b`, in the same time whichever byte differs.
fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// The request's head, and what was read of its body along with it.
fn read_head(stream: &mut TcpStream) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 1024];
    while buf.len() < MAX_HEADER_BYTES {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(end + 4);
            buf.truncate(end);
            return Some((buf, rest));
        }
    }
    None
}

/// What the page posted: the picture as the body, and the movie's size and length in the query.
fn read_shot(stream: &mut TcpStream, query: &str, mut body: Vec<u8>, length: Option<usize>) -> Option<Shot> {
    let (mut width, mut height, mut seconds, mut failed) = (0u32, 0u32, 0f64, false);
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("w", v)) => width = v.parse().unwrap_or(0),
            Some(("h", v)) => height = v.parse().unwrap_or(0),
            Some(("d", v)) => seconds = v.parse().unwrap_or(0.0),
            Some(("e", _)) => failed = true,
            _ => {}
        }
    }
    let length = length?;
    if failed || length == 0 || length > MAX_SHOT_BYTES || body.len() > length {
        return None;
    }
    let read = body.len();
    body.resize(length, 0);
    stream.read_exact(&mut body[read..]).ok()?;
    let sane = (1..=16384).contains(&width) && (1..=16384).contains(&height) && seconds.is_finite() && seconds >= 0.0;
    sane.then_some(Shot { width, height, length: seconds, jpeg: body })
}

fn movie(stream: &mut TcpStream, entry: &Entry, range: Option<&str>, head_only: bool) {
    let total = entry.size;
    let (start, end) = match span(range, total) {
        Some(span) => span,
        None => {
            let out = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(out.as_bytes()).ok();
            return;
        }
    };
    let partial = range.is_some();
    let count = if total == 0 { 0 } else { end - start + 1 };
    let mut out = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nContent-Length: {count}\r\nConnection: close\r\n",
        if partial { "206 Partial Content" } else { "200 OK" },
        entry.mime,
    );
    if partial {
        out.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    out.push_str("\r\n");
    if stream.write_all(out.as_bytes()).is_err() || head_only {
        return;
    }
    let mut buf = vec![0u8; CHUNK];
    let (mut at, mut left) = (start, count);
    while left > 0 {
        let want = left.min(CHUNK as u64) as usize;
        let Ok(n) = read_at(&entry.file, &mut buf[..want], at) else { return };
        if n == 0 || stream.write_all(&buf[..n]).is_err() {
            return;
        }
        at += n as u64;
        left -= n as u64;
    }
    stream.flush().ok();
}

/// The first and last byte a `Range` header asks for of `total`; all of them without one. `None`
/// when it asks for bytes that are not there.
fn span(range: Option<&str>, total: u64) -> Option<(u64, u64)> {
    let last = total.saturating_sub(1);
    let Some(header) = range else { return Some((0, last)) };
    let spec = header.strip_prefix("bytes=")?.trim();
    if total == 0 || spec.contains(',') {
        return None;
    }
    let (from, to) = spec.split_once('-')?;
    let (from, to) = (from.trim(), to.trim());
    if from.is_empty() {
        let suffix: u64 = to.parse().ok().filter(|&n| n > 0)?;
        return Some((total.saturating_sub(suffix), last));
    }
    let start: u64 = from.parse().ok().filter(|&n| n < total)?;
    let end = if to.is_empty() { last } else { to.parse::<u64>().ok().filter(|&n| n >= start)?.min(last) };
    Some((start, end))
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], at: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, at)
}

#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], at: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, at)
}

fn text(stream: &mut TcpStream, mime: &str, body: &str, page: bool) {
    let mut out = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len(),
    );
    if page {
        out.push_str("Content-Security-Policy: ");
        out.push_str(PAGE_POLICY);
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    out.push_str(body);
    stream.write_all(out.as_bytes()).ok();
    stream.flush().ok();
}

fn status(stream: &mut TcpStream, status: &str) {
    let out = format!("HTTP/1.1 {status}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(out.as_bytes()).ok();
    stream.flush().ok();
}

fn random_token() -> Result<String, String> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut raw = [0u8; 16];
    getrandom::fill(&mut raw).map_err(|e| e.to_string())?;
    let mut hex = String::with_capacity(32);
    for byte in raw {
        hex.push(char::from(HEX[usize::from(byte >> 4)]));
        hex.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    Ok(hex)
}
