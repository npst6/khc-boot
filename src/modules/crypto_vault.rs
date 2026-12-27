//! Zero-dependency pure-Rust Authenticated Encryption (AEAD) Vault:
//! - Key Derivation: PBKDF2-HMAC-SHA256 (RFC 2898 / RFC 6070, 100,000 iterations)
//! - Cipher: ChaCha20-Poly1305 AEAD (RFC 8439, 256-bit key, 96-bit nonce, 128-bit MAC)
//! - CSPRNG: Windows `BCryptGenRandom` / Unix `/dev/urandom` (fail-closed)
//! - Streaming `.khcenc` format (64 KiB authenticated chunks with anti-truncation/reorder AAD)

use crate::modules::platform::fmt_err;
use crate::modules::updater::Sha256Hasher;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"KHCENC01";
const HEADER_LEN: usize = 40;
const DEFAULT_CHUNK_SIZE: usize = 64 * 1024;
pub const DEFAULT_PBKDF2_ITERS: u32 = 300_000;
const MIN_PBKDF2_ITERS: u32 = 1_000;
const MIN_PASSWORD_LEN: usize = 8;

fn is_same_file_path(src: &Path, dst: &Path) -> bool {
    if src == dst {
        return true;
    }
    match (std::fs::canonicalize(src), std::fs::canonicalize(dst)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn zeroize(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        unsafe { core::ptr::write_volatile(b, 0) };
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

fn ct_eq_16(a: &[u8; 16], b: &[u8; 16]) -> bool {
    let mut diff = 0u8;
    for i in 0..16 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

pub fn fill_os_random(out: &mut [u8]) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                h_alg: *mut core::ffi::c_void,
                pb_buffer: *mut u8,
                cb_buffer: u32,
                dw_flags: u32,
            ) -> i32;
        }
        let status = unsafe {
            BCryptGenRandom(core::ptr::null_mut(), out.as_mut_ptr(), out.len() as u32, 2)
        };
        if status != 0 {
            return Err(format!("BCryptGenRandom failed (NTSTATUS=0x{status:08X})"));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut f = File::open("/dev/urandom").map_err(fmt_err)?;
        f.read_exact(out).map_err(fmt_err)
    }
}

struct SecretKey([u8; 32]);

impl Drop for SecretKey {
    fn drop(&mut self) {
        zeroize(&mut self.0);
    }
}

pub fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let iters = iterations.max(1);
    let mut k_block = [0u8; 64];
    if password.len() > 64 {
        let mut h = Sha256Hasher::new();
        h.update(password);
        k_block[..32].copy_from_slice(&h.finalize_bytes());
    } else {
        k_block[..password.len()].copy_from_slice(password);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let hmac_pre = |msg: &[u8], extra: &[u8]| -> [u8; 32] {
        let mut inner = Sha256Hasher::new();
        inner.update(&ipad);
        inner.update(msg);
        if !extra.is_empty() {
            inner.update(extra);
        }
        let ih = inner.finalize_bytes();
        let mut outer = Sha256Hasher::new();
        outer.update(&opad);
        outer.update(&ih);
        outer.finalize_bytes()
    };
    let mut u = hmac_pre(salt, &1u32.to_be_bytes());
    let mut dk = u;
    for _ in 1..iters {
        u = hmac_pre(&u, &[]);
        for i in 0..32 {
            dk[i] ^= u[i];
        }
    }
    zeroize(&mut k_block);
    zeroize(&mut ipad);
    zeroize(&mut opad);
    zeroize(&mut u);
    dk
}

#[inline(never)]
fn qr(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut st = [0u32; 16];
    st[0] = 0x6170_7865;
    st[1] = 0x3320_646e;
    st[2] = 0x7962_2d32;
    st[3] = 0x6b20_6574;
    for i in 0..8 {
        st[4 + i] =
            u32::from_le_bytes([key[i * 4], key[i * 4 + 1], key[i * 4 + 2], key[i * 4 + 3]]);
    }
    st[12] = counter;
    for i in 0..3 {
        st[13 + i] = u32::from_le_bytes([
            nonce[i * 4],
            nonce[i * 4 + 1],
            nonce[i * 4 + 2],
            nonce[i * 4 + 3],
        ]);
    }
    let mut x = st;
    for _ in 0..10 {
        qr(&mut x, 0, 4, 8, 12);
        qr(&mut x, 1, 5, 9, 13);
        qr(&mut x, 2, 6, 10, 14);
        qr(&mut x, 3, 7, 11, 15);
        qr(&mut x, 0, 5, 10, 15);
        qr(&mut x, 1, 6, 11, 12);
        qr(&mut x, 2, 7, 8, 13);
        qr(&mut x, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        let v = x[i].wrapping_add(st[i]).to_le_bytes();
        out[i * 4..i * 4 + 4].copy_from_slice(&v);
    }
    out
}

fn chacha20_xor(key: &[u8; 32], mut counter: u32, nonce: &[u8; 12], data: &mut [u8]) {
    for chunk in data.chunks_mut(64) {
        let mut ks = chacha20_block(key, counter, nonce);
        for (d, k) in chunk.iter_mut().zip(ks.iter()) {
            *d ^= *k;
        }
        zeroize(&mut ks);
        counter = counter.wrapping_add(1);
    }
}

/// RFC 8439 Poly1305 one-time authenticator using 26-bit limbs (no overflow, constant-time).
struct Poly1305 {
    r: [u64; 5],
    s: [u64; 4],
    h: [u64; 5],
}

impl Poly1305 {
    fn new(key: &[u8; 32]) -> Self {
        let t0 = u32::from_le_bytes([key[0], key[1], key[2], key[3]]) as u64;
        let t1 = u32::from_le_bytes([key[4], key[5], key[6], key[7]]) as u64;
        let t2 = u32::from_le_bytes([key[8], key[9], key[10], key[11]]) as u64;
        let t3 = u32::from_le_bytes([key[12], key[13], key[14], key[15]]) as u64;
        let r0 = t0 & 0x03ff_ffff;
        let r1 = ((t0 >> 26) | (t1 << 6)) & 0x03ff_ff03;
        let r2 = ((t1 >> 20) | (t2 << 12)) & 0x03ff_c0ff;
        let r3 = ((t2 >> 14) | (t3 << 18)) & 0x03f0_3fff;
        let r4 = (t3 >> 8) & 0x000f_ffff;
        Self {
            r: [r0, r1, r2, r3, r4],
            s: [
                u32::from_le_bytes([key[16], key[17], key[18], key[19]]) as u64,
                u32::from_le_bytes([key[20], key[21], key[22], key[23]]) as u64,
                u32::from_le_bytes([key[24], key[25], key[26], key[27]]) as u64,
                u32::from_le_bytes([key[28], key[29], key[30], key[31]]) as u64,
            ],
            h: [0; 5],
        }
    }

    #[inline(never)]
    fn update_block(&mut self, block: &[u8; 16], hibit: u64) {
        let t0 = u32::from_le_bytes([block[0], block[1], block[2], block[3]]) as u64;
        let t1 = u32::from_le_bytes([block[4], block[5], block[6], block[7]]) as u64;
        let t2 = u32::from_le_bytes([block[8], block[9], block[10], block[11]]) as u64;
        let t3 = u32::from_le_bytes([block[12], block[13], block[14], block[15]]) as u64;

        self.h[0] += t0 & 0x03ff_ffff;
        self.h[1] += ((t0 >> 26) | (t1 << 6)) & 0x03ff_ffff;
        self.h[2] += ((t1 >> 20) | (t2 << 12)) & 0x03ff_ffff;
        self.h[3] += ((t2 >> 14) | (t3 << 18)) & 0x03ff_ffff;
        self.h[4] += (t3 >> 8) | hibit;

        let [r0, r1, r2, r3, r4] = self.r;
        let [s1, s2, s3, s4] = [r1 * 5, r2 * 5, r3 * 5, r4 * 5];
        let [h0, h1, h2, h3, h4] = self.h;

        let d0 = h0 * r0 + h1 * s4 + h2 * s3 + h3 * s2 + h4 * s1;
        let mut d1 = h0 * r1 + h1 * r0 + h2 * s4 + h3 * s3 + h4 * s2;
        let mut d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s4 + h4 * s3;
        let mut d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s4;
        let mut d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0;

        let mut c = d0 >> 26;
        self.h[0] = d0 & 0x03ff_ffff;
        d1 += c;
        c = d1 >> 26;
        self.h[1] = d1 & 0x03ff_ffff;
        d2 += c;
        c = d2 >> 26;
        self.h[2] = d2 & 0x03ff_ffff;
        d3 += c;
        c = d3 >> 26;
        self.h[3] = d3 & 0x03ff_ffff;
        d4 += c;
        c = d4 >> 26;
        self.h[4] = d4 & 0x03ff_ffff;
        self.h[0] += c * 5;
        c = self.h[0] >> 26;
        self.h[0] &= 0x03ff_ffff;
        self.h[1] += c;
    }

    fn update_padded(&mut self, data: &[u8]) {
        for chunk in data.chunks(16) {
            if chunk.len() == 16 {
                let mut b = [0u8; 16];
                b.copy_from_slice(chunk);
                self.update_block(&b, 1 << 24);
            } else {
                let mut b = [0u8; 16];
                b[..chunk.len()].copy_from_slice(chunk);
                // RFC 8439 AEAD pads AAD/ciphertext with zero bytes to 16-byte boundary
                self.update_block(&b, 1 << 24);
            }
        }
    }

    fn finalize(mut self) -> [u8; 16] {
        let mut c = self.h[1] >> 26;
        self.h[1] &= 0x03ff_ffff;
        self.h[2] += c;
        c = self.h[2] >> 26;
        self.h[2] &= 0x03ff_ffff;
        self.h[3] += c;
        c = self.h[3] >> 26;
        self.h[3] &= 0x03ff_ffff;
        self.h[4] += c;
        c = self.h[4] >> 26;
        self.h[4] &= 0x03ff_ffff;
        self.h[0] += c * 5;
        c = self.h[0] >> 26;
        self.h[0] &= 0x03ff_ffff;
        self.h[1] += c;

        let mut g = [0u64; 5];
        g[0] = self.h[0].wrapping_add(5);
        c = g[0] >> 26;
        g[0] &= 0x03ff_ffff;
        g[1] = self.h[1].wrapping_add(c);
        c = g[1] >> 26;
        g[1] &= 0x03ff_ffff;
        g[2] = self.h[2].wrapping_add(c);
        c = g[2] >> 26;
        g[2] &= 0x03ff_ffff;
        g[3] = self.h[3].wrapping_add(c);
        c = g[3] >> 26;
        g[3] &= 0x03ff_ffff;
        g[4] = self.h[4].wrapping_add(c).wrapping_sub(1 << 26);

        let mask = (g[4] >> 63).wrapping_sub(1);
        for i in 0..5 {
            self.h[i] = (self.h[i] & !mask) | (g[i] & mask);
        }

        let mut f0 = ((self.h[0]) | (self.h[1] << 26)) & 0xffff_ffff;
        let mut f1 = ((self.h[1] >> 6) | (self.h[2] << 20)) & 0xffff_ffff;
        let mut f2 = ((self.h[2] >> 12) | (self.h[3] << 14)) & 0xffff_ffff;
        let mut f3 = ((self.h[3] >> 18) | (self.h[4] << 8)) & 0xffff_ffff;

        f0 += self.s[0];
        f1 += self.s[1] + (f0 >> 32);
        f2 += self.s[2] + (f1 >> 32);
        f3 += self.s[3] + (f2 >> 32);

        let mut tag = [0u8; 16];
        tag[0..4].copy_from_slice(&(f0 as u32).to_le_bytes());
        tag[4..8].copy_from_slice(&(f1 as u32).to_le_bytes());
        tag[8..12].copy_from_slice(&(f2 as u32).to_le_bytes());
        tag[12..16].copy_from_slice(&(f3 as u32).to_le_bytes());
        tag
    }
}

impl Drop for Poly1305 {
    fn drop(&mut self) {
        for v in self
            .r
            .iter_mut()
            .chain(self.s.iter_mut())
            .chain(self.h.iter_mut())
        {
            unsafe { core::ptr::write_volatile(v, 0) };
        }
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    }
}

fn poly1305_aead_tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let mut blk0 = chacha20_block(key, 0, nonce);
    let mut otk = [0u8; 32];
    otk.copy_from_slice(&blk0[..32]);
    zeroize(&mut blk0);
    let mut p = Poly1305::new(&otk);
    zeroize(&mut otk);
    p.update_padded(aad);
    p.update_padded(ct);
    let mut lens = [0u8; 16];
    lens[0..8].copy_from_slice(&(aad.len() as u64).to_le_bytes());
    lens[8..16].copy_from_slice(&(ct.len() as u64).to_le_bytes());
    p.update_block(&lens, 1 << 24);
    p.finalize()
}

pub fn aead_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let mut ct = plaintext.to_vec();
    chacha20_xor(key, 1, nonce, &mut ct);
    let tag = poly1305_aead_tag(key, nonce, aad, &ct);
    (ct, tag)
}

pub fn aead_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &[u8],
    tag: &[u8; 16],
) -> Result<Vec<u8>, String> {
    let expected = poly1305_aead_tag(key, nonce, aad, ciphertext);
    if !ct_eq_16(&expected, tag) {
        return Err("Xác thực AEAD thất bại: sai mật khẩu hoặc tệp đã bị sửa đổi!".to_string());
    }
    let mut pt = ciphertext.to_vec();
    chacha20_xor(key, 1, nonce, &mut pt);
    Ok(pt)
}

fn chunk_nonce(base_nonce: &[u8; 8], chunk_idx: u32) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[0..8].copy_from_slice(base_nonce);
    n[8..12].copy_from_slice(&chunk_idx.to_le_bytes());
    n
}

fn chunk_aad(header: &[u8; HEADER_LEN], chunk_idx: u32, is_final: bool) -> [u8; HEADER_LEN + 5] {
    let mut aad = [0u8; HEADER_LEN + 5];
    aad[..HEADER_LEN].copy_from_slice(header);
    aad[HEADER_LEN..HEADER_LEN + 4].copy_from_slice(&chunk_idx.to_le_bytes());
    aad[HEADER_LEN + 4] = u8::from(is_final);
    aad
}

/// Encrypts any file (including multi-GB `.khcimg` backups) into `.khcenc` using streaming
/// ChaCha20-Poly1305 AEAD + PBKDF2-HMAC-SHA256. Returns total plaintext bytes encrypted.
pub fn encrypt_file_streaming(
    src: &Path,
    dst: &Path,
    password: &str,
    iterations: u32,
) -> Result<u64, String> {
    if password.len() < MIN_PASSWORD_LEN {
        return Err(format!(
            "Mật khẩu mã hóa tối thiểu {MIN_PASSWORD_LEN} ký tự để chống dò mật khẩu."
        ));
    }
    if is_same_file_path(src, dst) {
        return Err(
            "CHẶN AN TOÀN: Tệp đích không được trùng với tệp nguồn (tránh mất dữ liệu)!"
                .to_string(),
        );
    }
    let iters = iterations.max(MIN_PBKDF2_ITERS);
    let mut salt = [0u8; 16];
    let mut base_nonce = [0u8; 8];
    fill_os_random(&mut salt)?;
    fill_os_random(&mut base_nonce)?;
    let key = SecretKey(pbkdf2_hmac_sha256(password.as_bytes(), &salt, iters));

    let mut header = [0u8; HEADER_LEN];
    header[0..8].copy_from_slice(MAGIC);
    header[8..12].copy_from_slice(&iters.to_le_bytes());
    header[12..16].copy_from_slice(&(DEFAULT_CHUNK_SIZE as u32).to_le_bytes());
    header[16..32].copy_from_slice(&salt);
    header[32..40].copy_from_slice(&base_nonce);

    let mut inp = File::open(src).map_err(fmt_err)?;
    let tmp_dst = dst.with_extension("khcenc.tmp");
    let mut out = File::create(&tmp_dst).map_err(fmt_err)?;
    let mut total = 0u64;
    let res: Result<(), String> = (|| {
        out.write_all(&header).map_err(fmt_err)?;
        let mut buf = vec![0u8; DEFAULT_CHUNK_SIZE];
        let mut chunk_idx = 0u32;
        loop {
            let mut filled = 0usize;
            while filled < buf.len() {
                let n = inp.read(&mut buf[filled..]).map_err(fmt_err)?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            let is_final = filled < buf.len();
            let nonce = chunk_nonce(&base_nonce, chunk_idx);
            let aad = chunk_aad(&header, chunk_idx, is_final);
            let (ct, tag) = aead_encrypt(&key.0, &nonce, &aad, &buf[..filled]);
            out.write_all(&(filled as u32).to_le_bytes())
                .map_err(fmt_err)?;
            out.write_all(&[u8::from(is_final)]).map_err(fmt_err)?;
            out.write_all(&ct).map_err(fmt_err)?;
            out.write_all(&tag).map_err(fmt_err)?;
            total += filled as u64;
            if is_final {
                break;
            }
            chunk_idx = chunk_idx
                .checked_add(1)
                .ok_or_else(|| "Tệp vượt quá giới hạn chunk mã hóa.".to_string())?;
        }
        zeroize(&mut buf);
        out.flush().map_err(fmt_err)
    })();
    drop(key);
    drop(out);
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp_dst);
        return Err(e);
    }
    if dst.exists() {
        let _ = std::fs::remove_file(dst);
    }
    std::fs::rename(&tmp_dst, dst).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_dst);
        fmt_err(e)
    })?;
    Ok(total)
}

/// Decrypts & authenticates a `.khcenc` file. Fails closed & removes partial output if tampered.
pub fn decrypt_file_streaming(src: &Path, dst: &Path, password: &str) -> Result<u64, String> {
    if is_same_file_path(src, dst) {
        return Err("CHẶN AN TOÀN: Tệp giải mã không được trùng với tệp nguồn!".to_string());
    }
    let mut inp = File::open(src).map_err(fmt_err)?;
    let mut header = [0u8; HEADER_LEN];
    inp.read_exact(&mut header)
        .map_err(|_| "Tệp .khcenc quá ngắn hoặc hỏng header.".to_string())?;
    if &header[0..8] != MAGIC {
        return Err("Không đúng định dạng mã hóa KHCENC01.".to_string());
    }
    let iterations = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
    if !(MIN_PBKDF2_ITERS..=2_000_000).contains(&iterations) {
        return Err("Số vòng PBKDF2 trong header không hợp lệ (chặn hạ cấp/DoS).".to_string());
    }
    let chunk_size = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
    if !(1024..=16 * 1024 * 1024).contains(&chunk_size) {
        return Err("Kích thước chunk trong header không hợp lệ.".to_string());
    }
    let mut salt = [0u8; 16];
    let mut base_nonce = [0u8; 8];
    salt.copy_from_slice(&header[16..32]);
    base_nonce.copy_from_slice(&header[32..40]);
    let key = SecretKey(pbkdf2_hmac_sha256(password.as_bytes(), &salt, iterations));

    let tmp_dst = dst.with_extension("khcdec.tmp");
    let mut out = File::create(&tmp_dst).map_err(fmt_err)?;
    let mut chunk_idx = 0u32;
    let mut total = 0u64;
    let res: Result<(), String> = (|| {
        loop {
            let mut meta = [0u8; 5];
            inp.read_exact(&mut meta)
                .map_err(|_| "Tệp .khcenc bị cắt cụt (thiếu chunk cuối)!".to_string())?;
            let len = u32::from_le_bytes([meta[0], meta[1], meta[2], meta[3]]) as usize;
            let is_final = meta[4] != 0;
            if len > chunk_size {
                return Err("Kích thước chunk vượt ngưỡng header.".to_string());
            }
            let mut ct = vec![0u8; len];
            if len > 0 {
                inp.read_exact(&mut ct).map_err(fmt_err)?;
            }
            let mut tag = [0u8; 16];
            inp.read_exact(&mut tag).map_err(fmt_err)?;
            let nonce = chunk_nonce(&base_nonce, chunk_idx);
            let aad = chunk_aad(&header, chunk_idx, is_final);
            let mut pt = aead_decrypt(&key.0, &nonce, &aad, &ct, &tag)?;
            if !pt.is_empty() {
                out.write_all(&pt).map_err(fmt_err)?;
                total += pt.len() as u64;
                zeroize(&mut pt);
            }
            if is_final {
                let mut trailing = [0u8; 1];
                if inp.read(&mut trailing).map_err(fmt_err)? != 0 {
                    return Err(
                        "Phát hiện dữ liệu thừa gắn nối sau chunk cuối (tệp bị can thiệp)!"
                            .to_string(),
                    );
                }
                break;
            }
            chunk_idx = chunk_idx
                .checked_add(1)
                .ok_or_else(|| "Chunk index overflow.".to_string())?;
        }
        out.flush().map_err(fmt_err)
    })();
    drop(key);
    drop(out);
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp_dst);
        return Err(e);
    }
    if dst.exists() {
        let _ = std::fs::remove_file(dst);
    }
    std::fs::rename(&tmp_dst, dst).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_dst);
        fmt_err(e)
    })?;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc8439_chacha20_poly1305_vector_and_tamper_detection() {
        // Official RFC 8439 Section 2.8.2 test vector
        let key: [u8; 32] = [
            0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x8d,
            0x8e, 0x8f, 0x90, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0x9b,
            0x9c, 0x9d, 0x9e, 0x9f,
        ];
        let nonce: [u8; 12] = [
            0x07, 0x00, 0x00, 0x00, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47,
        ];
        let aad: [u8; 12] = [
            0x50, 0x51, 0x52, 0x53, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7,
        ];
        let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let expected_tag: [u8; 16] = [
            0x1a, 0xe1, 0x0b, 0x59, 0x4f, 0x09, 0xe2, 0x6a, 0x7e, 0x90, 0x2e, 0xcb, 0xd0, 0x60,
            0x06, 0x91,
        ];
        let (mut ct, tag) = aead_encrypt(&key, &nonce, &aad, pt);
        assert_eq!(tag, expected_tag, "RFC 8439 Poly1305 tag mismatch!");
        let dec = aead_decrypt(&key, &nonce, &aad, &ct, &tag).unwrap();
        assert_eq!(dec, pt);

        // Flip 1 single bit -> MUST fail closed!
        ct[10] ^= 0x01;
        assert!(aead_decrypt(&key, &nonce, &aad, &ct, &tag).is_err());
    }

    #[test]
    fn streaming_khcenc_file_encrypt_decrypt_and_wrong_password_cleanup() {
        let dir = std::env::temp_dir().join("khc_crypto_vault_test");
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("secret.bin");
        let enc = dir.join("secret.khcenc");
        let dec = dir.join("secret_dec.bin");
        // 150 KiB (> 2 chunks) to exercise multi-chunk nonce & final flag
        let payload: Vec<u8> = (0..150_000).map(|i| (i % 251) as u8).collect();
        std::fs::write(&src, &payload).unwrap();

        let n_enc = encrypt_file_streaming(&src, &enc, "KHC-Pass#2026", 1_000).unwrap();
        assert_eq!(n_enc, payload.len() as u64);

        // Wrong password MUST fail & delete partial output file
        assert!(decrypt_file_streaming(&enc, &dec, "WrongPass").is_err());
        assert!(!dec.exists());

        // Correct password restores exact bytes
        let n_dec = decrypt_file_streaming(&enc, &dec, "KHC-Pass#2026").unwrap();
        assert_eq!(n_dec, payload.len() as u64);
        assert_eq!(std::fs::read(&dec).unwrap(), payload);

        // Safety guards: short password (<8), src == dst, and trailing-byte tamper MUST fail closed
        assert!(encrypt_file_streaming(&src, &enc, "1234", 1_000).is_err());
        assert!(encrypt_file_streaming(&src, &src, "KHC-Pass#2026", 1_000).is_err());
        assert!(decrypt_file_streaming(&enc, &enc, "KHC-Pass#2026").is_err());
        let mut tampered = std::fs::read(&enc).unwrap();
        tampered.push(0x99);
        let enc_trail = dir.join("trail.khcenc");
        std::fs::write(&enc_trail, &tampered).unwrap();
        let dec_trail = dir.join("trail.bin");
        assert!(decrypt_file_streaming(&enc_trail, &dec_trail, "KHC-Pass#2026").is_err());
        assert!(!dec_trail.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
