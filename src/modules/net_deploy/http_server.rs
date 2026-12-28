use crate::modules::platform::{escape_xml_html as escape_html, lock_mut};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_http_range(header_val: &str, total_len: u64) -> Result<(u64, u64), ()> {
    if total_len == 0 {
        return Err(());
    }
    let spec = header_val.trim();
    let (s_str, e_str) = spec.split_once('-').ok_or(())?;
    let start = s_str.trim().parse::<u64>().map_err(|_| ())?;
    if start >= total_len {
        return Err(());
    }
    let end = if e_str.trim().is_empty() {
        total_len - 1
    } else {
        e_str
            .trim()
            .parse::<u64>()
            .map_err(|_| ())?
            .min(total_len - 1)
    };
    if end < start {
        return Err(());
    }
    Ok((start, end))
}

pub(super) fn encode_uri_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn ct_eq_str(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn ensure_canonical_inside_root(root: &Path, joined: PathBuf) -> Option<PathBuf> {
    if root.exists() {
        let c_root = fs::canonicalize(root).ok()?;
        if joined.exists() {
            let c_target = fs::canonicalize(&joined).ok()?;
            if !c_target.starts_with(&c_root) {
                return None;
            }
        }
    }
    Some(joined)
}

pub(super) fn safe_join_rel(root: &Path, req_path: &str) -> Option<PathBuf> {
    let decoded = percent_decode(req_path);
    let trimmed = decoded.trim_start_matches('/').trim_start_matches('\\');
    let rel = Path::new(trimmed);
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => clean.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    let joined = root.join(clean);
    ensure_canonical_inside_root(root, joined)
}

const MAX_CONCURRENT_HTTP: usize = 32;
const MAX_PIN_FAILS: u8 = 8;
const PIN_LOCKOUT_SECS: u64 = 60;

type PinLimiter = Arc<Mutex<std::collections::HashMap<std::net::IpAddr, (u8, std::time::Instant)>>>;

fn check_pin_rate_limit(limiter: &PinLimiter, ip: std::net::IpAddr) -> bool {
    let mut map = lock_mut(limiter);
    if let Some((fails, last)) = map.get(&ip) {
        if *fails >= MAX_PIN_FAILS && last.elapsed() < Duration::from_secs(PIN_LOCKOUT_SECS) {
            return false;
        }
    }
    if map.len() > 256 {
        map.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(PIN_LOCKOUT_SECS));
    }
    true
}

fn record_pin_attempt(limiter: &PinLimiter, ip: std::net::IpAddr, ok: bool) {
    let mut map = lock_mut(limiter);
    if ok {
        map.remove(&ip);
    } else {
        let entry = map.entry(ip).or_insert((0, std::time::Instant::now()));
        if entry.1.elapsed() >= Duration::from_secs(PIN_LOCKOUT_SECS) {
            entry.0 = 0;
        }
        entry.0 = entry.0.saturating_add(1);
        entry.1 = std::time::Instant::now();
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn run_http_loop(
    listener: TcpListener,
    root: PathBuf,
    pin: String,
    running: Arc<AtomicBool>,
    hits: Arc<AtomicU64>,
    status: Arc<Mutex<String>>,
) {
    let active = Arc::new(AtomicUsize::new(0));
    let limiter: PinLimiter = Arc::new(Mutex::new(std::collections::HashMap::new()));
    while running.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut stream, addr)) => {
                if !running.load(Ordering::Relaxed) {
                    break;
                }
                if active.load(Ordering::Relaxed) >= MAX_CONCURRENT_HTTP {
                    let _ = stream.write_all(
                        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }
                hits.fetch_add(1, Ordering::Relaxed);
                active.fetch_add(1, Ordering::Relaxed);
                let root_clone = root.clone();
                let pin_clone = pin.clone();
                let act_clone = Arc::clone(&active);
                let lim_clone = Arc::clone(&limiter);
                let peer_ip = addr.ip();
                crate::modules::platform::spawn_bg(Box::new(move || {
                    let _ =
                        handle_http_client(stream, &root_clone, &pin_clone, peer_ip, &lim_clone);
                    act_clone.fetch_sub(1, Ordering::Relaxed);
                }));
            }
            Err(_) => break,
        }
    }
    running.store(false, Ordering::SeqCst);
    {
        let mut s = lock_mut(&status);
        *s = "Máy chủ HTTP LAN đã dừng.".to_string();
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn read_http_request_head(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n")
                    || buf.len() >= 8192
                    || std::time::Instant::now() >= deadline
                {
                    break;
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::Interrupted =>
            {
                if std::time::Instant::now() >= deadline {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn write_short_http_response(stream: &mut TcpStream, resp: &str) -> std::io::Result<()> {
    stream.write_all(resp.as_bytes())?;
    stream.flush()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let mut drain = [0u8; 64];
    let _ = stream.read(&mut drain);
    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn handle_http_client(
    mut stream: TcpStream,
    root: &Path,
    pin: &str,
    peer_ip: std::net::IpAddr,
    limiter: &PinLimiter,
) -> std::io::Result<()> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let raw_head = read_http_request_head(&mut stream)?;
    let mut lines = raw_head.lines();
    let Some(req_line) = lines.next() else {
        return Ok(());
    };
    let mut range_hdr: Option<String> = None;
    let mut pin_hdr: Option<String> = None;
    for hdr in lines {
        if hdr.is_empty() {
            break;
        }
        let lower = hdr.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("range: bytes=") {
            range_hdr = Some(rest.trim().to_string());
        } else if lower.starts_with("x-khc-pin:") {
            if let Some((_, v)) = hdr.split_once(':') {
                pin_hdr = Some(v.trim().to_string());
            }
        }
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        let resp =
            "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return write_short_http_response(&mut stream, resp);
    }

    let (path_only, query_str) = match raw_path.split_once('?') {
        Some((p, q)) => (p, q),
        None => (raw_path, ""),
    };
    if !pin.is_empty() {
        if !check_pin_rate_limit(limiter, peer_ip) {
            let body = "KHC Boot HTTP LAN: Qua nhieu lan sai PIN, vui long thu lai sau 60s";
            let resp = format!(
                "HTTP/1.1 429 Too Many Requests\r\nRetry-After: {PIN_LOCKOUT_SECS}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            return write_short_http_response(&mut stream, &resp);
        }
        let hdr_ok = pin_hdr
            .as_deref()
            .map(|v| ct_eq_str(v, pin))
            .unwrap_or(false);
        let q_ok = query_str.split('&').any(|kv| {
            kv.strip_prefix("pin=")
                .map(|v| ct_eq_str(v, pin))
                .unwrap_or(false)
        });
        let ok = hdr_ok || q_ok;
        record_pin_attempt(limiter, peer_ip, ok);
        if !ok {
            let body = "KHC Boot HTTP LAN: Can ma PIN (header X-KHC-Pin hoac /?pin=XXXX)";
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            return write_short_http_response(&mut stream, &resp);
        }
    }
    let Some(target) = safe_join_rel(root, path_only) else {
        let resp = "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return write_short_http_response(&mut stream, resp);
    };

    if target.is_dir() {
        let mut html = String::from(
            "<!doctype html><html lang='vi'><head><meta charset='utf-8'><title>LAN Boot & ISO Server</title>\
            <style>body{font-family:Segoe UI,Arial,sans-serif;background:#1c1c1e;color:#f2f2f7;padding:24px}\
            a{color:#0a84ff;text-decoration:none}li{margin:8px 0}</style></head><body>\
            <h2>KHC Boot – Máy chủ chia sẻ ISO / WinPE nội bộ</h2><ul>",
        );
        if let Ok(entries) = fs::read_dir(&target) {
            let mut names: Vec<(String, bool, u64)> = entries
                .flatten()
                .map(|e| {
                    let meta = e.metadata().ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    (e.file_name().to_string_lossy().to_string(), is_dir, len)
                })
                .collect();
            names.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, is_dir, len) in names {
                let slash = if is_dir { "/" } else { "" };
                let size_mb = (len as f64) / (1024.0 * 1024.0);
                let enc_name = encode_uri_segment(&name);
                let pin_q = if pin.is_empty() {
                    String::new()
                } else {
                    format!("?pin={}", encode_uri_segment(pin))
                };
                let href = if path_only.ends_with('/') {
                    format!("{path_only}{enc_name}{slash}{pin_q}")
                } else {
                    format!("{path_only}/{enc_name}{slash}{pin_q}")
                };
                let esc_href = escape_html(&href);
                let esc_name = escape_html(&name);
                html.push_str(&format!(
                    "<li><a href=\"{esc_href}\">{esc_name}{slash}</a> ({size_mb:.1} MB)</li>"
                ));
            }
        }
        html.push_str("</ul></body></html>");
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            html.len()
        );
        stream.write_all(header.as_bytes())?;
        if method == "GET" {
            stream.write_all(html.as_bytes())?;
        }
        stream.flush()?;
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let mut drain = [0u8; 64];
        let _ = stream.read(&mut drain);
        return Ok(());
    }

    if !target.is_file() {
        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return write_short_http_response(&mut stream, resp);
    }

    let mut file = File::open(&target)?;
    let total_len = file.metadata()?.len();

    let (start, send_len, header) = if let Some(ref rh) = range_hdr {
        match parse_http_range(rh, total_len) {
            Ok((s, e)) => {
                file.seek(SeekFrom::Start(s))?;
                let len = e - s + 1;
                let h = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {s}-{e}/{total_len}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                );
                (s, len, h)
            }
            Err(()) => {
                let resp = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                return write_short_http_response(&mut stream, &resp);
            }
        }
    } else {
        let h = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Length: {total_len}\r\nConnection: close\r\n\r\n"
        );
        (0, total_len, h)
    };
    let _ = start;
    if method == "GET" && send_len <= 64 * 1024 {
        let mut resp = Vec::with_capacity(header.len() + send_len as usize);
        resp.extend_from_slice(header.as_bytes());
        let mut remaining = send_len as usize;
        let mut buf = [0u8; 4096];
        while remaining > 0 {
            let to_read = remaining.min(buf.len());
            let n = file.read(&mut buf[..to_read])?;
            if n == 0 {
                break;
            }
            resp.extend_from_slice(&buf[..n]);
            remaining -= n;
        }
        stream.write_all(&resp)?;
    } else {
        stream.write_all(header.as_bytes())?;
        if method == "GET" {
            let mut remaining = send_len;
            let mut buf = vec![0u8; 64 * 1024];
            while remaining > 0 {
                let to_read = remaining.min(buf.len() as u64) as usize;
                let n = file.read(&mut buf[..to_read])?;
                if n == 0 {
                    break;
                }
                stream.write_all(&buf[..n])?;
                remaining -= n as u64;
            }
        }
    }
    stream.flush()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let mut drain = [0u8; 64];
    let _ = stream.read(&mut drain);
    Ok(())
}
