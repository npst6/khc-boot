use crate::modules::platform::{
    fmt_err, json_get_str, json_value_after, lock_mut, make_executable, run_cmd_with_timeout,
    silent_cmd,
};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::thread;
use std::time::Duration;

fn run_curl_out(args: &[&str], timeout_secs: u64) -> Result<std::process::Output, String> {
    #[cfg(target_os = "windows")]
    let curl = "curl.exe";
    #[cfg(not(target_os = "windows"))]
    let curl = "curl";
    let mut c = silent_cmd(curl);
    c.args(args);
    run_cmd_with_timeout(c, Duration::from_secs(timeout_secs))
}

const RELEASE_API: &str = "https://api.github.com/repos/npst6/khc-boot/releases/latest";
const RELEASE_LATEST_WEB: &str = "https://github.com/npst6/khc-boot/releases/latest";
const RELEASE_DL_BASE: &str = "https://github.com/npst6/khc-boot/releases/download";

/// Cleans up leftover `.exe.old` binary from a previous silent in-place update on Windows.
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn cleanup_old_update_binary() {
    #[cfg(target_os = "windows")]
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.is_file() {
            let _ = fs::remove_file(&old);
        }
    }
}

#[derive(Debug)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug)]
struct GhRelease {
    tag_name: String,
    assets: Vec<GhAsset>,
}

fn parse_gh_release(raw: &[u8]) -> Result<GhRelease, String> {
    let text = std::str::from_utf8(raw).map_err(|e| format!("UTF-8 lỗi: {e}"))?;
    let tag_name = json_get_str(text, "tag_name")
        .ok_or_else(|| "Thiếu trường tag_name trong JSON.".to_string())?;
    let mut assets = Vec::new();
    if let Some(mut cur) = json_value_after(text, "assets") {
        while let Some(obj_start) = cur.find('{') {
            let mut depth = 0usize;
            let mut in_str = false;
            let mut esc = false;
            let mut obj_end = None;
            for (idx, b) in cur[obj_start..].bytes().enumerate() {
                if in_str {
                    if esc {
                        esc = false;
                    } else if b == b'\\' {
                        esc = true;
                    } else if b == b'"' {
                        in_str = false;
                    }
                    continue;
                }
                match b {
                    b'"' => in_str = true,
                    b'{' => depth += 1,
                    b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            obj_end = Some(obj_start + idx + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(end) = obj_end else {
                break;
            };
            let obj = &cur[obj_start..end];
            if let (Some(name), Some(url)) = (
                json_get_str(obj, "name"),
                json_get_str(obj, "browser_download_url"),
            ) {
                assets.push(GhAsset {
                    name,
                    browser_download_url: url,
                });
            }
            cur = &cur[end..];
            if cur.trim_start().starts_with(']') {
                break;
            }
        }
    }
    Ok(GhRelease { tag_name, assets })
}

struct SharedUpdater {
    busy: bool,
    status: String,
    toast_pending: Option<String>,
}

pub struct SelfUpdater {
    shared: Arc<Mutex<SharedUpdater>>,
}

impl Default for SelfUpdater {
    fn default() -> Self {
        Self {
            shared: Arc::new(Mutex::new(SharedUpdater {
                busy: false,
                status: String::new(),
                toast_pending: None,
            })),
        }
    }
}

impl SelfUpdater {
    pub fn is_busy(&self) -> bool {
        lock_mut(&self.shared).busy
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    /// Consumes any newly completed auto-update notification for the Apple Toast banner.
    pub fn take_toast(&self) -> Option<String> {
        lock_mut(&self.shared).toast_pending.take()
    }

    /// Silently checks GitHub Releases in the background on startup or USB hot-plug:
    /// - If offline & `silent_if_current`: exits silently with 0 UI noise.
    /// - If a newer version exists: auto-downloads, verifies SHA-256 (fail-closed), and installs it.
    /// - For every plugged-in KHC Boot USB whose `.khc-boot-version` is behind latest: auto-updates the USB!
    pub fn auto_sync_all_async(&self, usb_roots: Vec<PathBuf>, silent_if_current: bool) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            if !silent_if_current {
                g.status = "Đang tự động kiểm tra cập nhật KHC Boot & USB...".to_string();
            }
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let result = run_auto_sync_all(&usb_roots, silent_if_current);
            let mut g = lock_mut(&shared);
            g.busy = false;
            if let Some(msg) = result {
                g.status = msg.clone();
                g.toast_pending = Some(msg);
            }
        }));
    }

    pub fn check_and_download_async(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = "Đang kiểm tra bản mới từ GitHub (npst6/khc-boot)...".to_string();
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = run_self_update();
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.status = msg;
            }
        }));
    }

    /// Downloads the latest `KHC-Boot-Live.iso` + verifies `SHA256SUMS.txt` fail-closed
    /// and updates the selected USB drive's `\ISO\KHC-Boot-Live.iso` (or root) + `khc-boot.exe`.
    pub fn update_usb_live_iso_async(&self, usb_root: std::path::PathBuf) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = format!(
                "Đang kiểm tra & tải KHC-Boot-Live.iso mới nhất + xác minh SHA-256 vào {}...",
                usb_root.display()
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = run_usb_iso_update(&usb_root);
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.status = msg;
            }
        }));
    }
}

/// Identifies mounted drives/folders that belong to a KHC Boot USB (safe read-only probe).
pub fn find_khc_boot_usb_roots(mounted_roots: &[PathBuf]) -> Vec<PathBuf> {
    mounted_roots
        .iter()
        .filter(|root| {
            let s = root.to_string_lossy();
            // Never treat primary OS root drives as removable KHC Boot USBs
            if s == "/" || s.eq_ignore_ascii_case("C:\\") || s.eq_ignore_ascii_case("X:\\") {
                return false;
            }
            root.join("KHC-Boot-Live.iso").is_file()
                || root.join("ISO").join("KHC-Boot-Live.iso").is_file()
                || root.join("khc-boot.exe").is_file()
                || root.join("KHC_Boot").is_dir()
                || root.join("live").join("filesystem.squashfs").is_file()
        })
        .cloned()
        .collect()
}

/// Checks whether a KHC Boot USB root already recorded the given release tag in `.khc-boot-version`.
pub fn is_usb_up_to_date(usb_root: &Path, latest_tag: &str) -> bool {
    fs::read_to_string(usb_root.join(".khc-boot-version"))
        .map(|s| s.trim().eq_ignore_ascii_case(latest_tag.trim()))
        .unwrap_or(false)
}

/// Records the applied release tag on the USB root to prevent redundant re-downloads.
pub fn mark_usb_updated(usb_root: &Path, latest_tag: &str) {
    let _ = fs::write(usb_root.join(".khc-boot-version"), latest_tag.trim());
}

#[inline(never)]
fn fetch_release_via_redirect(max_time: &str, timeout_secs: u64) -> Option<GhRelease> {
    let out = run_curl_out(
        &[
            "-fsSLI",
            "-o",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
            "-w",
            "%{url_effective}",
            "--connect-timeout",
            "10",
            "--max-time",
            max_time,
            "-H",
            "User-Agent: KHC Boot",
            RELEASE_LATEST_WEB,
        ],
        timeout_secs,
    )
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let eff = String::from_utf8_lossy(&out.stdout);
    let tag = eff.trim().rsplit("/tag/").next()?.trim();
    if !tag.starts_with('v') || tag.contains('/') || tag.len() > 24 {
        return None;
    }
    let asset = format!("khc-boot-{}", select_asset_suffix());
    let mk = |name: String| GhAsset {
        browser_download_url: format!("{RELEASE_DL_BASE}/{tag}/{name}"),
        name,
    };
    Some(GhRelease {
        tag_name: tag.to_string(),
        assets: vec![
            mk(asset),
            mk("KHC-Boot-Live.iso".to_string()),
            mk("SHA256SUMS.txt".to_string()),
        ],
    })
}

#[inline(never)]
fn curl_get(url: &str, max_time: &str, timeout_secs: u64) -> Result<std::process::Output, String> {
    run_curl_out(
        &[
            "-fsSL",
            "--connect-timeout",
            "15",
            "--max-time",
            max_time,
            "-H",
            "User-Agent: KHC Boot",
            url,
        ],
        timeout_secs,
    )
}

#[inline(never)]
fn curl_dl(
    url: &str,
    out_path: &Path,
    max_time: &str,
    timeout_secs: u64,
) -> Result<std::process::Output, String> {
    let out_s = out_path.to_string_lossy().into_owned();
    run_curl_out(
        &[
            "-fsSL",
            "-C",
            "-",
            "--connect-timeout",
            "15",
            "--max-time",
            max_time,
            "-H",
            "User-Agent: KHC Boot",
            url,
            "-o",
            &out_s,
        ],
        timeout_secs,
    )
}

#[inline(never)]
fn fetch_latest_release(max_time: &str, timeout_secs: u64) -> Result<GhRelease, String> {
    let out = match curl_get(RELEASE_API, max_time, timeout_secs) {
        Ok(o) if o.status.success() => o.stdout,
        Ok(o) => {
            if let Some(rel) = fetch_release_via_redirect(max_time, timeout_secs) {
                return Ok(rel);
            }
            return Err(format!(
                "Không kết nối được GitHub ({}): kiểm tra mạng.",
                o.status
            ));
        }
        Err(e) => return Err(format!("Lỗi chạy curl: {e}")),
    };
    parse_gh_release(&out).map_err(|e| format!("Lỗi đọc thông tin bản phát hành: {e}"))
}

#[inline(never)]
fn verify_downloaded_with_manifest(
    rel: &GhRelease,
    tmp_file: &Path,
    asset_name: &str,
) -> Result<(), String> {
    let Some(sha_asset) = rel.assets.iter().find(|a| a.name == "SHA256SUMS.txt") else {
        let _ = fs::remove_file(tmp_file);
        return Err(
            "CHẶN AN TOÀN: Bản phát hành thiếu SHA256SUMS.txt — đã hủy cập nhật!".to_string(),
        );
    };
    let sha_out = match curl_get(&sha_asset.browser_download_url, "30", 35) {
        Ok(o) if o.status.success() => o.stdout,
        _ => {
            let _ = fs::remove_file(tmp_file);
            return Err(
                "Không tải được SHA256SUMS.txt để xác minh an toàn — đã hủy cập nhật!".to_string(),
            );
        }
    };
    let manifest = String::from_utf8_lossy(&sha_out);
    // Guard against duplicate/ambiguous manifest entries for the same asset (prevents hash-shadowing attacks)
    let matching_entries = manifest
        .lines()
        .filter(|line| {
            let mut parts = line.split_whitespace();
            let _h = parts.next();
            parts
                .next()
                .map(|f| f.trim_start_matches('*') == asset_name)
                .unwrap_or(false)
        })
        .count();
    if matching_entries > 1 {
        let _ = fs::remove_file(tmp_file);
        return Err(format!(
            "CHẶN AN TOÀN: SHA256SUMS.txt chứa {matching_entries} dòng trùng lặp cho {asset_name}!"
        ));
    }
    // Cryptographic RFC 8032 Ed25519 release signing enforcement when compiled with KHC_RELEASE_PUBKEY_HEX
    if let Some(pk_hex) = option_env!("KHC_RELEASE_PUBKEY_HEX") {
        let Some(pk) = crate::modules::ed25519_verify::decode_hex_fixed::<32>(pk_hex) else {
            let _ = fs::remove_file(tmp_file);
            return Err("CHẶN AN TOÀN: KHC_RELEASE_PUBKEY_HEX không hợp lệ!".to_string());
        };
        let Some(sig_asset) = rel.assets.iter().find(|a| a.name == "SHA256SUMS.txt.sig") else {
            let _ = fs::remove_file(tmp_file);
            return Err(
                "CHẶN AN TOÀN: Bản phát hành thiếu chữ ký Ed25519 SHA256SUMS.txt.sig bắt buộc!"
                    .to_string(),
            );
        };
        let sig_raw = match curl_get(&sig_asset.browser_download_url, "20", 25) {
            Ok(o) if o.status.success() => o.stdout,
            _ => {
                let _ = fs::remove_file(tmp_file);
                return Err(
                    "CHẶN AN TOÀN: Không tải được chữ ký Ed25519 SHA256SUMS.txt.sig!".to_string(),
                );
            }
        };
        let sig: Option<[u8; 64]> = if sig_raw.len() == 64 {
            sig_raw.as_slice().try_into().ok()
        } else {
            crate::modules::ed25519_verify::decode_hex_fixed::<64>(&String::from_utf8_lossy(
                &sig_raw,
            ))
        };
        if !sig
            .map(|s| crate::modules::ed25519_verify::verify(&pk, &sha_out, &s))
            .unwrap_or(false)
        {
            let _ = fs::remove_file(tmp_file);
            return Err(
                "CHẶN AN TOÀN: Chữ ký mật mã Ed25519 của SHA256SUMS.txt KHÔNG HỢP LỆ — đã hủy cập nhật!"
                    .to_string(),
            );
        }
    }
    if let Err(e) =
        sha256_file_hex(tmp_file).and_then(|h| verify_sha256_manifest(&manifest, asset_name, &h))
    {
        let _ = fs::remove_file(tmp_file);
        return Err(e);
    }
    Ok(())
}

fn run_auto_sync_all(usb_roots: &[PathBuf], silent_if_current: bool) -> Option<String> {
    let Ok(rel) = fetch_latest_release("15", 18) else {
        return (!silent_if_current)
            .then(|| "Không có mạng để kiểm tra cập nhật tự động.".to_string());
    };
    let current = env!("CARGO_PKG_VERSION");
    let mut notes = Vec::new();

    if is_newer_version(current, &rel.tag_name) {
        let app_msg = run_self_update();
        crate::modules::platform::append_app_log("auto-update", &app_msg);
        if !silent_if_current || app_msg.contains("Đã tải") || app_msg.contains("cập nhật")
        {
            notes.push(app_msg);
        }
    }

    for usb in usb_roots {
        if is_usb_up_to_date(usb, &rel.tag_name) {
            continue;
        }
        // Only auto-update ISO on USB if it already carries KHC-Boot-Live.iso; otherwise sync khc-boot binary
        let has_iso = usb.join("KHC-Boot-Live.iso").is_file()
            || usb.join("ISO").join("KHC-Boot-Live.iso").is_file();
        if has_iso {
            let msg = run_usb_iso_update(usb);
            if msg.contains("HOÀN TẤT") {
                mark_usb_updated(usb, &rel.tag_name);
            }
            notes.push(msg);
        } else {
            copy_self_to_usb(usb);
            mark_usb_updated(usb, &rel.tag_name);
            notes.push(format!(
                "Đã tự đồng bộ KHC Boot ({}) vào USB {}",
                rel.tag_name,
                usb.display()
            ));
        }
    }

    if notes.is_empty() {
        (!silent_if_current).then(|| format!("KHC Boot v{current} & USB đang ở bản mới nhất!"))
    } else {
        Some(notes.join(" · "))
    }
}

pub fn select_asset_suffix() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-arm64.exe"
    }
    #[cfg(all(target_os = "windows", not(target_arch = "aarch64")))]
    {
        "windows-x64.exe"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "macos-arm64"
    }
    #[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
    {
        "macos-x64"
    }
    #[cfg(all(
        not(any(target_os = "windows", target_os = "macos")),
        target_arch = "aarch64"
    ))]
    {
        "linux-arm64"
    }
    #[cfg(all(
        not(any(target_os = "windows", target_os = "macos")),
        not(target_arch = "aarch64")
    ))]
    {
        "linux-x64"
    }
}

pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        s.trim_start_matches('v')
            .split('.')
            .filter_map(|p| p.parse::<u32>().ok())
            .collect()
    };
    parse(latest_tag) > parse(current)
}

/// Zero-dependency RFC 6234 streaming SHA-256 hasher (64 KB chunks, no full-file RAM buffering).
pub struct Sha256Hasher {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bytes: u64,
}

impl Sha256Hasher {
    pub fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bytes: 0,
        }
    }

    fn compress(h: &mut [u32; 8], chunk: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        let vals = [a, b, c, d, e, f, g, hh];
        for i in 0..8 {
            h[i] = h[i].wrapping_add(vals[i]);
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.h, &block);
                self.buf_len = 0;
            }
        }
        let (chunks, rem) = data.as_chunks::<64>();
        for chunk in chunks {
            Self::compress(&mut self.h, chunk);
        }
        if !rem.is_empty() {
            self.buf[..rem.len()].copy_from_slice(rem);
            self.buf_len = rem.len();
        }
    }

    pub fn finalize_bytes(mut self) -> [u8; 32] {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            Self::compress(&mut self.h, &block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        Self::compress(&mut self.h, &block);
        let mut out = [0u8; 32];
        for (i, word) in self.h.into_iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    pub fn finalize_hex(self) -> String {
        let bytes = self.finalize_bytes();
        let mut out = String::with_capacity(64);
        for b in bytes {
            out.push_str(&format!("{b:02x}"));
        }
        out
    }
}

#[cfg(test)]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256Hasher::new();
    hasher.update(data);
    hasher.finalize_hex()
}

pub fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(fmt_err)?;
    let mut hasher = Sha256Hasher::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut chunk).map_err(fmt_err)?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    Ok(hasher.finalize_hex())
}

pub fn verify_sha256_manifest(
    manifest: &str,
    filename: &str,
    actual_hex: &str,
) -> Result<(), String> {
    let actual_lower = actual_hex.trim().to_ascii_lowercase();
    for line in manifest.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        let clean_name = name.trim_start_matches('*');
        if clean_name == filename {
            if hash.eq_ignore_ascii_case(&actual_lower) {
                return Ok(());
            } else {
                return Err(format!(
                    "CẢNH BÁO SHA-256 KHÔNG KHỚP cho {filename}! Đã hủy cập nhật."
                ));
            }
        }
    }
    Err(format!(
        "Không tìm thấy mã băm của {filename} trong SHA256SUMS.txt."
    ))
}

fn run_usb_iso_update(usb_root: &Path) -> String {
    if !usb_root.is_dir() {
        return format!("Không tìm thấy ổ USB đích: {}", usb_root.display());
    }
    let rel = match fetch_latest_release("30", 35) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let Some(iso_asset) = rel.assets.iter().find(|a| a.name == "KHC-Boot-Live.iso") else {
        return format!("Bản {} chưa có tệp KHC-Boot-Live.iso.", rel.tag_name);
    };
    let iso_dir = if usb_root.join("ISO").is_dir() {
        usb_root.join("ISO")
    } else {
        usb_root.to_path_buf()
    };
    let tmp_iso = iso_dir.join("KHC-Boot-Live.iso.downloading");
    let final_iso = iso_dir.join("KHC-Boot-Live.iso");
    let dl = curl_dl(&iso_asset.browser_download_url, &tmp_iso, "1200", 1210);
    match dl {
        Ok(st) if st.status.success() => {
            if let Err(e) = verify_downloaded_with_manifest(&rel, &tmp_iso, "KHC-Boot-Live.iso") {
                return e;
            }
            if let Err(msg) =
                finalize_rename_or_cleanup(&tmp_iso, &final_iso, "Không lưu được ISO vào USB")
            {
                return msg;
            }
            copy_self_to_usb(usb_root);
            format!(
                "HOÀN TẤT! Đã cập nhật KHC-Boot-Live.iso ({}) + xác minh SHA-256 -> {}",
                rel.tag_name,
                final_iso.display()
            )
        }
        Ok(st) => {
            let _ = fs::remove_file(&tmp_iso);
            format!("Tải KHC-Boot-Live.iso thất bại ({}).", st.status)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_iso);
            format!("Lỗi chạy curl: {e}")
        }
    }
}

fn run_self_update() -> String {
    let rel = match fetch_latest_release("30", 35) {
        Ok(r) => r,
        Err(e) => return e,
    };

    let current = env!("CARGO_PKG_VERSION");
    if !is_newer_version(current, &rel.tag_name) {
        return format!("Bạn đang dùng bản mới nhất (v{current})!");
    }

    let suffix = select_asset_suffix();
    let Some(asset) = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with(suffix))
        .or_else(|| {
            if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
                rel.assets
                    .iter()
                    .find(|a| a.name.ends_with(".exe") && !a.name.contains("arm64"))
            } else {
                None
            }
        })
    else {
        return format!("Bản {} chưa có tệp cài cho hệ điều hành này.", rel.tag_name);
    };

    let (out_path, in_place) = resolve_update_target(&asset.name);
    let tmp_path = out_path.with_extension("downloading");
    let dl_res = curl_dl(&asset.browser_download_url, &tmp_path, "120", 130);

    match dl_res {
        Ok(s) if s.status.success() => {
            if let Err(e) = verify_downloaded_with_manifest(&rel, &tmp_path, &asset.name) {
                return e;
            }
            make_executable(&tmp_path);
            if let Err(msg) =
                finalize_rename_or_cleanup(&tmp_path, &out_path, "Không thể lưu tệp cập nhật")
            {
                return msg;
            }
            if in_place {
                format!(
                    "Đã âm thầm cập nhật KHC Boot {} (SHA-256 OK) — lần mở sau sẽ dùng bản mới!",
                    rel.tag_name
                )
            } else {
                format!(
                    "Đã tải & xác minh SHA-256 bản mới {} -> {} (mở tệp mới để dùng ngay!)",
                    rel.tag_name,
                    out_path.display()
                )
            }
        }
        Ok(s) => {
            let _ = fs::remove_file(&tmp_path);
            format!("Tải {} thất bại (mã thoát {}).", rel.tag_name, s.status)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            format!("Lỗi tải bản mới: {e}")
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn resolve_update_dest_dir() -> PathBuf {
    let dest_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir);
    let probe_tmp = dest_dir.join(format!(".khc-boot_dl_{}.tmp", std::process::id()));
    if fs::write(&probe_tmp, b"").is_ok() {
        let _ = fs::remove_file(&probe_tmp);
        dest_dir
    } else {
        std::env::temp_dir()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn resolve_update_target(asset_name: &str) -> (PathBuf, bool) {
    let dest_dir = resolve_update_dest_dir();
    #[cfg(not(test))]
    if let Ok(exe) = std::env::current_exe() {
        if exe.parent() == Some(dest_dir.as_path()) {
            return (exe, true);
        }
    }
    (dest_dir.join(asset_name), false)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn finalize_rename_or_cleanup(tmp: &Path, dst: &Path, err_prefix: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut moved_old: Option<PathBuf> = None;
    #[cfg(target_os = "windows")]
    if dst.is_file()
        && dst
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        let old = dst.with_extension("exe.old");
        let _ = fs::remove_file(&old);
        if fs::rename(dst, &old).is_ok() {
            moved_old = Some(old);
        } else {
            let _ = fs::remove_file(dst);
        }
    } else {
        let _ = fs::remove_file(dst);
    }
    if let Err(e) = fs::rename(tmp, dst) {
        let _ = fs::remove_file(tmp);
        #[cfg(target_os = "windows")]
        if let Some(old) = moved_old {
            let _ = fs::rename(&old, dst);
        }
        return Err(format!("{err_prefix}: {e}"));
    }
    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn copy_self_to_usb(usb_root: &Path) {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(fname) = exe.file_name() {
            let _ = fs::copy(&exe, usb_root.join(fname));
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_v_prefix() {
        assert!(is_newer_version("1.3.1", "v1.4.0"));
        assert!(is_newer_version("1.3.1", "v2.0.0"));
        assert!(!is_newer_version("1.4.0", "v1.4.0"));
        assert!(!is_newer_version("1.4.0", "v1.3.9"));
    }

    #[test]
    fn sha256_matches_nist_abc_vector_and_verifies_manifest() {
        let digest = sha256_hex(b"abc");
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let manifest = format!("{digest}  khc-boot-windows-x64.exe\n");
        assert!(verify_sha256_manifest(&manifest, "khc-boot-windows-x64.exe", &digest).is_ok());
        assert!(verify_sha256_manifest(&manifest, "khc-boot-windows-x64.exe", "0000").is_err());
        assert!(verify_sha256_manifest(&manifest, "missing.bin", &digest).is_err());

        // Exercise select_asset_suffix, multi-block sha256_file_hex, and missing USB dir error
        assert!(!select_asset_suffix().is_empty());
        let tmp = std::env::temp_dir().join(format!("khc_sha_{}.bin", std::process::id()));
        fs::write(&tmp, vec![b'A'; 200]).unwrap();
        let fh = sha256_file_hex(&tmp).unwrap();
        assert_eq!(fh.len(), 64);
        assert_eq!(fh, sha256_hex(&[b'A'; 200]));
        let _ = fs::remove_file(&tmp);

        let err_usb = run_usb_iso_update(Path::new("Z:\\nonexistent_usb_999"));
        assert!(err_usb.contains("Không tìm thấy"));
    }

    #[test]
    fn mocked_self_update_and_usb_update_handle_up_to_date_and_network_errors() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        let cur = env!("CARGO_PKG_VERSION");
        let same_json = format!(r#"{{"tag_name":"v{cur}","assets":[]}}"#);
        set_test_cmd_mock(move |_, _| Ok(make_mock_output(true, &same_json, "")));
        assert!(run_self_update().contains("mới nhất"));

        let tmp_usb = std::env::temp_dir().join(format!("khc_up_usb_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp_usb);
        assert!(run_usb_iso_update(&tmp_usb).contains("chưa có tệp KHC-Boot-Live.iso"));

        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "net err")));
        assert!(run_self_update().contains("Không kết nối được GitHub"));
        assert!(run_usb_iso_update(&tmp_usb).contains("Không kết nối được GitHub"));

        set_test_cmd_mock(|_, _| Err("timeout".into()));
        assert!(run_self_update().contains("Lỗi chạy curl"));
        assert!(run_usb_iso_update(&tmp_usb).contains("Lỗi chạy curl"));

        // Full end-to-end mocked newer release v99.0.0 + SHA-256 match AND mismatch!
        let payload = b"KHC-BOOT-UPDATE-PAYLOAD";
        let payload_sha = sha256_hex(payload);
        let asset_name = format!("khc-boot-{}", select_asset_suffix());
        let rel_json = format!(
            r#"{{"tag_name":"v99.0.0","assets":[{{"name":"{asset_name}","browser_download_url":"https://example.com/{asset_name}"}},{{"name":"KHC-Boot-Live.iso","browser_download_url":"https://example.com/KHC-Boot-Live.iso"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://example.com/SHA256SUMS.txt"}}]}}"#
        );
        let sha_manifest =
            format!("{payload_sha}  {asset_name}\n{payload_sha}  KHC-Boot-Live.iso\n");

        // USB ISO update success with SHA-256 verification
        let rj = rel_json.clone();
        let sm = sha_manifest.clone();
        set_test_cmd_mock(move |_, args| {
            if let Some(pos) = args.iter().position(|a| a == "-o") {
                if let Some(out_file) = args.get(pos + 1) {
                    let _ = fs::write(out_file, payload);
                }
                return Ok(make_mock_output(true, "", ""));
            }
            if args.iter().any(|a| a.contains("SHA256SUMS")) {
                return Ok(make_mock_output(true, &sm, ""));
            }
            Ok(make_mock_output(true, &rj, ""))
        });
        let ok_usb = run_usb_iso_update(&tmp_usb);
        assert!(ok_usb.contains("HOÀN TẤT"), "got: {ok_usb}");
        assert!(tmp_usb.join("KHC-Boot-Live.iso").is_file());

        // Self-update success path with SHA-256 verification (clean up generated update binary)
        let ok_self = run_self_update();
        assert!(
            ok_self.contains("Đã tải & xác minh SHA-256"),
            "got: {ok_self}"
        );
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let _ = fs::remove_file(dir.join("khc-boot-v99.0.0.exe"));
                let _ = fs::remove_file(dir.join("khc-boot-v99.0.0"));
            }
        }

        // USB ISO update SHA-256 mismatch -> fail-closed!
        let rj2 = rel_json.clone();
        set_test_cmd_mock(move |_, args| {
            if let Some(pos) = args.iter().position(|a| a == "-o") {
                if let Some(out_file) = args.get(pos + 1) {
                    let _ = fs::write(out_file, b"TAMPERED");
                }
                return Ok(make_mock_output(true, "", ""));
            }
            if args.iter().any(|a| a.contains("SHA256SUMS")) {
                return Ok(make_mock_output(true, &sha_manifest, ""));
            }
            Ok(make_mock_output(true, &rj2, ""))
        });
        let bad_usb = run_usb_iso_update(&tmp_usb);
        assert!(bad_usb.contains("SHA-256 KHÔNG KHỚP"));
        let bad_self = run_self_update();
        assert!(bad_self.contains("SHA-256 KHÔNG KHỚP"));

        // Exercise 60-byte SHA-256 (>56 byte second-block padding branch) & busy re-entrancy guards
        let sha60 = sha256_hex(&[b'B'; 60]);
        assert_eq!(sha60.len(), 64);
        assert!(sha256_file_hex(Path::new("Z:\\khc_missing_sha_999.bin")).is_err());

        let up = SelfUpdater::default();
        lock_mut(&up.shared).busy = true;
        up.check_and_download_async();
        up.update_usb_live_iso_async(tmp_usb.clone());
        lock_mut(&up.shared).busy = false;
        up.check_and_download_async();
        for _ in 0..40 {
            if !up.is_busy() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(!up.status().is_empty());
        up.update_usb_live_iso_async(tmp_usb.clone());
        for _ in 0..40 {
            if !up.is_busy() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(!up.status().is_empty());

        // Exercise invalid JSON, missing matching asset, download failure, and missing SHA256SUMS download failure
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "NOT_JSON", "")));
        assert!(!run_self_update().is_empty());
        assert!(!run_usb_iso_update(&tmp_usb).is_empty());

        set_test_cmd_mock(|_, _| {
            Ok(make_mock_output(
                true,
                r#"{"tag_name":"v99.0.0","assets":[]}"#,
                "",
            ))
        });
        assert!(!run_self_update().is_empty());
        assert!(!run_usb_iso_update(&tmp_usb).is_empty());

        let rj3 = rel_json.clone();
        set_test_cmd_mock(move |_, args| {
            if args.iter().any(|a| a == "-o") {
                return Ok(make_mock_output(false, "", "dl fail"));
            }
            Ok(make_mock_output(true, &rj3, ""))
        });
        assert!(run_self_update().contains("thất bại"));
        assert!(run_usb_iso_update(&tmp_usb).contains("thất bại"));

        let rj4 = rel_json.clone();
        set_test_cmd_mock(move |_, args| {
            if let Some(pos) = args.iter().position(|a| a == "-o") {
                if let Some(out_file) = args.get(pos + 1) {
                    let _ = fs::write(out_file, payload);
                }
                return Ok(make_mock_output(true, "", ""));
            }
            if args.iter().any(|a| a.contains("SHA256SUMS")) {
                return Ok(make_mock_output(false, "", "sha dl fail"));
            }
            Ok(make_mock_output(true, &rj4, ""))
        });
        assert!(run_self_update().contains("SHA256SUMS.txt"));
        assert!(!run_usb_iso_update(&tmp_usb).is_empty());

        // Cover usb_root/ISO dir & curl Err on download (both self and USB ISO)
        let _ = fs::create_dir_all(tmp_usb.join("ISO"));
        let rj5 = rel_json.clone();
        set_test_cmd_mock(move |_, args| {
            if args.iter().any(|a| a == "-o") {
                return Err("curl spawn err".into());
            }
            Ok(make_mock_output(true, &rj5, ""))
        });
        assert!(run_self_update().contains("Lỗi tải bản mới"));
        assert!(run_usb_iso_update(&tmp_usb).contains("Lỗi chạy curl"));

        // Fail-closed AUD-01 tests: missing SHA256SUMS.txt MUST abort both USB ISO & self-update!
        let upd_asset = format!("test-upd-{}", select_asset_suffix());
        let json_no_sha = format!(
            r#"{{"tag_name":"v99.0.0","assets":[{{"name":"KHC-Boot-Live.iso","browser_download_url":"https://x/iso"}},{{"name":"{upd_asset}","browser_download_url":"https://x/bin"}}]}}"#
        );
        let json_with_sha = format!(
            r#"{{"tag_name":"v99.0.0","assets":[{{"name":"KHC-Boot-Live.iso","browser_download_url":"https://x/iso"}},{{"name":"{upd_asset}","browser_download_url":"https://x/bin"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://x/SHA256SUMS.txt"}}]}}"#
        );
        let j1 = json_no_sha.clone();
        set_test_cmd_mock(move |_, args| {
            if let Some(pos) = args.iter().position(|a| a == "-o") {
                if let Some(out_file) = args.get(pos + 1) {
                    let _ = fs::write(out_file, payload);
                }
                return Ok(make_mock_output(true, "", ""));
            }
            Ok(make_mock_output(true, &j1, ""))
        });
        assert!(run_usb_iso_update(&tmp_usb).contains("CHẶN AN TOÀN"));
        assert!(run_self_update().contains("CHẶN AN TOÀN"));

        // SHA256SUMS.txt missing entry or download failure MUST also fail closed!
        let j2 = json_with_sha.clone();
        set_test_cmd_mock(move |_, args| {
            if let Some(pos) = args.iter().position(|a| a == "-o") {
                if let Some(out_file) = args.get(pos + 1) {
                    let _ = fs::write(out_file, payload);
                }
                return Ok(make_mock_output(true, "", ""));
            }
            if args.iter().any(|a| a.contains("SHA256SUMS")) {
                return Ok(make_mock_output(true, "0000 other.bin\n", ""));
            }
            Ok(make_mock_output(true, &j2, ""))
        });
        assert!(run_usb_iso_update(&tmp_usb).contains("Không tìm thấy mã băm"));
        assert!(run_self_update().contains("Không tìm thấy mã băm"));

        let j3 = json_with_sha.clone();
        set_test_cmd_mock(move |_, args| {
            if args.iter().any(|a| a == "-o") {
                return Ok(make_mock_output(true, "", ""));
            }
            if args.iter().any(|a| a.contains("SHA256SUMS")) {
                return Err("sha err".into());
            }
            Ok(make_mock_output(true, &j3, ""))
        });
        assert!(run_usb_iso_update(&tmp_usb).contains("SHA256SUMS.txt"));
        assert!(run_self_update().contains("SHA256SUMS.txt"));

        // Cover rename failure on valid matching SHA-256 (finalize_rename_or_cleanup Err branch)
        let valid_hash = sha256_hex(payload);
        let good_manifest = format!("{valid_hash}  KHC-Boot-Live.iso\n{valid_hash}  {upd_asset}\n");
        let _ = fs::create_dir_all(
            tmp_usb
                .join("ISO")
                .join("KHC-Boot-Live.iso")
                .join("nonempty"),
        );
        let j4 = json_with_sha;
        set_test_cmd_mock(move |_, args| {
            if let Some(pos) = args.iter().position(|a| a == "-o") {
                if let Some(out_file) = args.get(pos + 1) {
                    let _ = fs::write(out_file, payload);
                }
                return Ok(make_mock_output(true, "", ""));
            }
            if args.iter().any(|a| a.contains("SHA256SUMS")) {
                return Ok(make_mock_output(true, &good_manifest, ""));
            }
            Ok(make_mock_output(true, &j4, ""))
        });
        assert!(run_usb_iso_update(&tmp_usb).contains("Không lưu được"));
        assert!(run_self_update().contains("Đã tải"));
        // Also cover self-update finalize_rename_or_cleanup Err branch (curl succeeds without writing tmp file -> SHA fails? No, make out_path a non-empty dir!)
        let self_dest = resolve_update_dest_dir().join(&upd_asset);
        let _ = fs::remove_file(&self_dest);
        let _ = fs::create_dir_all(self_dest.join("nonempty"));
        assert!(run_self_update().contains("Không thể lưu"));
        let _ = fs::remove_dir_all(&self_dest);

        // Verify 0-rate-limit redirect fallback when GitHub API returns 403/error
        set_test_cmd_mock(|_, args| {
            if args.iter().any(|a| a.contains("api.github.com")) {
                return Ok(make_mock_output(false, "", "403 rate limit"));
            }
            if args.iter().any(|a| a.contains("releases/latest")) {
                return Ok(make_mock_output(
                    true,
                    "https://github.com/npst6/khc-boot/releases/tag/v99.1.0\n",
                    "",
                ));
            }
            Ok(make_mock_output(false, "", "skip"))
        });
        let redir = fetch_latest_release("10", 10).expect("redirect fallback must succeed");
        assert_eq!(redir.tag_name, "v99.1.0");
        assert!(redir.assets.iter().any(|a| a.name == "SHA256SUMS.txt"));

        clear_test_cmd_mock();
        let _ = fs::remove_dir_all(&tmp_usb);
    }

    #[test]
    fn auto_update_usb_detector_and_version_marker_work_safely() {
        let tmp = std::env::temp_dir().join(format!("khc_auto_upd_t_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let usb_dir = tmp.join("USB_E");
        let empty_dir = tmp.join("DATA_F");
        fs::create_dir_all(&usb_dir).unwrap();
        fs::create_dir_all(&empty_dir).unwrap();
        fs::write(usb_dir.join("KHC-Boot-Live.iso"), b"ISO").unwrap();

        let found = find_khc_boot_usb_roots(&[
            PathBuf::from("C:\\"),
            PathBuf::from("/"),
            empty_dir.clone(),
            usb_dir.clone(),
        ]);
        assert_eq!(found, vec![usb_dir.clone()]);
        assert!(!is_usb_up_to_date(&usb_dir, "v3.5.1"));
        mark_usb_updated(&usb_dir, "v3.5.1");
        assert!(is_usb_up_to_date(&usb_dir, "v3.5.1"));
        assert!(!is_usb_up_to_date(&usb_dir, "v3.6.0"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
