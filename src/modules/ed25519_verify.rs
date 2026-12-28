//! Compact, zero-dependency pure-Rust RFC 8032 Ed25519 signature verification (SHA-512 + Curve25519).
//! Used by `updater.rs` to verify detached release manifest signatures (`SHA256SUMS.txt.sig`) fail-closed.

const SHA512_K: [u64; 80] = [
    0x428a2f98d728ae22,
    0x7137449123ef65cd,
    0xb5c0fbcfec4d3b2f,
    0xe9b5dba58189dbbc,
    0x3956c25bf348b538,
    0x59f111f1b605d019,
    0x923f82a4af194f9b,
    0xab1c5ed5da6d8118,
    0xd807aa98a3030242,
    0x12835b0145706fbe,
    0x243185be4ee4b28c,
    0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f,
    0x80deb1fe3b1696b1,
    0x9bdc06a725c71235,
    0xc19bf174cf692694,
    0xe49b69c19ef14ad2,
    0xefbe4786384f25e3,
    0x0fc19dc68b8cd5b5,
    0x240ca1cc77ac9c65,
    0x2de92c6f592b0275,
    0x4a7484aa6ea6e483,
    0x5cb0a9dcbd41fbd4,
    0x76f988da831153b5,
    0x983e5152ee66dfab,
    0xa831c66d2db43210,
    0xb00327c898fb213f,
    0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2,
    0xd5a79147930aa725,
    0x06ca6351e003826f,
    0x142929670a0e6e70,
    0x27b70a8546d22ffc,
    0x2e1b21385c26c926,
    0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df,
    0x650a73548baf63de,
    0x766a0abb3c77b2a8,
    0x81c2c92e47edaee6,
    0x92722c851482353b,
    0xa2bfe8a14cf10364,
    0xa81a664bbc423001,
    0xc24b8b70d0f89791,
    0xc76c51a30654be30,
    0xd192e819d6ef5218,
    0xd69906245565a910,
    0xf40e35855771202a,
    0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8,
    0x1e376c085141ab53,
    0x2748774cdf8eeb99,
    0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63,
    0x4ed8aa4ae3418acb,
    0x5b9cca4f7763e373,
    0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc,
    0x78a5636f43172f60,
    0x84c87814a1f0ab72,
    0x8cc702081a6439ec,
    0x90befffa23631e28,
    0xa4506cebde82bde9,
    0xbef9a3f7b2c67915,
    0xc67178f2e372532b,
    0xca273eceea26619c,
    0xd186b8c721c0c207,
    0xeada7dd6cde0eb1e,
    0xf57d4f7fee6ed178,
    0x06f067aa72176fba,
    0x0a637dc5a2c898a6,
    0x113f9804bef90dae,
    0x1b710b35131c471b,
    0x28db77f523047d84,
    0x32caab7b40c72493,
    0x3c9ebe0a15c9bebc,
    0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a,
    0x5fcb6fab3ad6faec,
    0x6c44198c4a475817,
];

fn sha512(parts: &[&[u8]]) -> [u8; 64] {
    let mut h: [u64; 8] = [
        0x6a09e667f3bcc908,
        0xbb67ae8584caa73b,
        0x3c6ef372fe94f82b,
        0xa54ff53a5f1d36f1,
        0x510e527fade682d1,
        0x9b05688c2b3e6c1f,
        0x1f83d9abfb41bd6b,
        0x5be0cd19137e2179,
    ];
    let mut msg = Vec::new();
    for p in parts {
        msg.extend_from_slice(p);
    }
    let bit_len = (msg.len() as u128) * 8;
    msg.push(0x80);
    while (msg.len() % 128) != 112 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.as_chunks::<128>().0 {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes(block[i * 8..(i + 1) * 8].try_into().unwrap_or([0; 8]));
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA512_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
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
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = [0u8; 64];
    for (i, v) in h.iter().enumerate() {
        out[i * 8..(i + 1) * 8].copy_from_slice(&v.to_be_bytes());
    }
    out
}

/// Field element in GF(2^255 - 19), 16 limbs of 16 bits (TweetNaCl representation).
type Fe = [i64; 16];

const FE_ZERO: Fe = [0; 16];
const FE_ONE: Fe = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const FE_D: Fe = [
    0x78a3, 0x1359, 0x4dca, 0x75eb, 0xd8ab, 0x4141, 0x0a4d, 0x0070, 0xe898, 0x7779, 0x4079, 0x8cc7,
    0xfe73, 0x2b6f, 0x6cee, 0x5203,
];
const FE_D2: Fe = [
    0xf159, 0x26b2, 0x9b94, 0xebd6, 0xb156, 0x8283, 0x149a, 0x00e0, 0xd130, 0xeef3, 0x80f2, 0x198e,
    0xfce7, 0x56df, 0xd9dc, 0x2406,
];
const FE_I: Fe = [
    0xa0b0, 0x4a0e, 0x1b27, 0xc4ee, 0xe478, 0xad2f, 0x1806, 0x2f43, 0xd7a7, 0x3dfb, 0x0099, 0x2b4d,
    0xdf0b, 0x4fc1, 0x2480, 0x2b83,
];
const BASE_X: Fe = [
    0xd51a, 0x8f25, 0x2d60, 0xc956, 0xa7b2, 0x9525, 0xc760, 0x692c, 0xdc5c, 0xfdd6, 0xe231, 0xc0a4,
    0x53fe, 0xcd6e, 0x36d3, 0x2169,
];
const BASE_Y: Fe = [
    0x6658, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666,
    0x6666, 0x6666, 0x6666, 0x6666,
];
const GROUP_L: [u64; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];

fn fe_carry(o: &mut Fe) {
    for i in 0..16 {
        o[i] += 1 << 16;
        let c = o[i] >> 16;
        o[(i + 1) * usize::from(i < 15)] += c - 1 + 37 * (c - 1) * i64::from(i == 15);
        o[i] -= c << 16;
    }
}

fn fe_add(a: &Fe, b: &Fe) -> Fe {
    let mut o = FE_ZERO;
    for i in 0..16 {
        o[i] = a[i] + b[i];
    }
    o
}

fn fe_sub(a: &Fe, b: &Fe) -> Fe {
    let mut o = FE_ZERO;
    for i in 0..16 {
        o[i] = a[i] - b[i];
    }
    o
}

fn fe_mul(a: &Fe, b: &Fe) -> Fe {
    let mut t = [0i64; 31];
    for i in 0..16 {
        for j in 0..16 {
            t[i + j] += a[i] * b[j];
        }
    }
    for i in 0..15 {
        t[i] += 38 * t[i + 16];
    }
    let mut o = FE_ZERO;
    o.copy_from_slice(&t[..16]);
    fe_carry(&mut o);
    fe_carry(&mut o);
    o
}

fn fe_sq(a: &Fe) -> Fe {
    fe_mul(a, a)
}

fn fe_inv(a: &Fe) -> Fe {
    let mut c = *a;
    for i in (0..=253).rev() {
        c = fe_sq(&c);
        if i != 2 && i != 4 {
            c = fe_mul(&c, a);
        }
    }
    c
}

fn fe_pow2523(a: &Fe) -> Fe {
    let mut c = *a;
    for i in (0..=250).rev() {
        c = fe_sq(&c);
        if i != 1 {
            c = fe_mul(&c, a);
        }
    }
    c
}

fn fe_from_bytes(s: &[u8; 32]) -> Fe {
    let mut o = FE_ZERO;
    for i in 0..16 {
        o[i] = i64::from(s[2 * i]) + (i64::from(s[2 * i + 1]) << 8);
    }
    o[15] &= 0x7fff;
    o
}

fn fe_to_bytes(n: &Fe) -> [u8; 32] {
    let mut t = *n;
    fe_carry(&mut t);
    fe_carry(&mut t);
    fe_carry(&mut t);
    let mut m = FE_ZERO;
    for _ in 0..2 {
        m[0] = t[0] - 0xffed;
        for i in 1..15 {
            m[i] = t[i] - 0xffff - ((m[i - 1] >> 16) & 1);
            m[i - 1] &= 0xffff;
        }
        m[15] = t[15] - 0x7fff - ((m[14] >> 16) & 1);
        let b = (m[15] >> 16) & 1;
        m[14] &= 0xffff;
        let c = b - 1;
        for i in 0..16 {
            let x = c & (t[i] ^ m[i]);
            t[i] ^= x;
        }
    }
    let mut o = [0u8; 32];
    for i in 0..16 {
        o[2 * i] = (t[i] & 0xff) as u8;
        o[2 * i + 1] = ((t[i] >> 8) & 0xff) as u8;
    }
    o
}

fn fe_neq(a: &Fe, b: &Fe) -> bool {
    fe_to_bytes(a) != fe_to_bytes(b)
}

type Point = [Fe; 4]; // (X, Y, Z, T)

fn pt_add(p: &Point, q: &Point) -> Point {
    let a = fe_mul(&fe_sub(&p[1], &p[0]), &fe_sub(&q[1], &q[0]));
    let b = fe_mul(&fe_add(&p[1], &p[0]), &fe_add(&q[1], &q[0]));
    let c = fe_mul(&fe_mul(&p[3], &q[3]), &FE_D2);
    let d = fe_mul(
        &fe_mul(&p[2], &q[2]),
        &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    let e = fe_sub(&b, &a);
    let f = fe_sub(&d, &c);
    let g = fe_add(&d, &c);
    let h = fe_add(&b, &a);
    [
        fe_mul(&e, &f),
        fe_mul(&h, &g),
        fe_mul(&g, &f),
        fe_mul(&e, &h),
    ]
}

fn pt_scalarmult(q: &Point, s: &[u8; 32]) -> Point {
    let mut p: Point = [FE_ZERO, FE_ONE, FE_ONE, FE_ZERO];
    for i in (0..256).rev() {
        p = pt_add(&p, &p);
        if ((s[i >> 3] >> (i & 7)) & 1) == 1 {
            p = pt_add(&p, q);
        }
    }
    p
}

fn pt_pack(p: &Point) -> [u8; 32] {
    let zi = fe_inv(&p[2]);
    let tx = fe_mul(&p[0], &zi);
    let ty = fe_mul(&p[1], &zi);
    let mut r = fe_to_bytes(&ty);
    r[31] ^= (fe_to_bytes(&tx)[0] & 1) << 7;
    r
}

fn pt_unpack_neg(s: &[u8; 32]) -> Option<Point> {
    let y = fe_from_bytes(s);
    let num = fe_sub(&fe_sq(&y), &FE_ONE);
    let den = fe_add(&fe_mul(&fe_sq(&y), &FE_D), &FE_ONE);
    let mut x = fe_mul(&num, &fe_inv(&den));
    x = fe_mul(&x, &fe_pow2523(&fe_mul(&num, &fe_inv(&den))));
    let check = fe_mul(&fe_sq(&x), &den);
    if fe_neq(&check, &num) {
        x = fe_mul(&x, &FE_I);
    }
    if fe_neq(&fe_mul(&fe_sq(&x), &den), &num) {
        return None;
    }
    if (fe_to_bytes(&x)[0] & 1) == (s[31] >> 7) {
        x = fe_sub(&FE_ZERO, &x);
    }
    let t = fe_mul(&x, &y);
    Some([x, y, FE_ONE, t])
}

fn reduce_mod_l(r: &[u8; 64]) -> [u8; 32] {
    let mut x = [0i64; 64];
    for i in 0..64 {
        x[i] = i64::from(r[i]);
    }
    for i in (32..64).rev() {
        let mut carry = 0i64;
        for j in (i - 32)..(i - 12) {
            x[j] += carry - 16 * x[i] * (GROUP_L[j - (i - 32)] as i64);
            carry = (x[j] + 128) >> 8;
            x[j] -= carry << 8;
        }
        x[i - 12] += carry;
        x[i] = 0;
    }
    let mut carry = 0i64;
    for j in 0..32 {
        x[j] += carry - (x[31] >> 4) * (GROUP_L[j] as i64);
        carry = x[j] >> 8;
        x[j] &= 255;
    }
    for j in 0..32 {
        x[j] -= carry * (GROUP_L[j] as i64);
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        x[i + 1] += x[i] >> 8;
        out[i] = (x[i] & 255) as u8;
    }
    out
}

/// Verifies an RFC 8032 Ed25519 signature (`sig`: 64 bytes, `pk`: 32 bytes) over `msg`.
pub fn verify(pk: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    // Reject non-canonical S >= L
    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&sig[32..64]);
    for i in (0..32).rev() {
        let l_byte = GROUP_L[i] as u8;
        if s_bytes[i] > l_byte {
            return false;
        }
        if s_bytes[i] < l_byte {
            break;
        }
        if i == 0 {
            return false;
        }
    }
    let Some(a_neg) = pt_unpack_neg(pk) else {
        return false;
    };
    let h = reduce_mod_l(&sha512(&[&sig[..32], pk, msg]));
    let base: Point = [BASE_X, BASE_Y, FE_ONE, fe_mul(&BASE_X, &BASE_Y)];
    let r_pt = pt_add(&pt_scalarmult(&a_neg, &h), &pt_scalarmult(&base, &s_bytes));
    pt_pack(&r_pt) == sig[..32]
}

pub fn decode_hex_fixed<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let clean: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    let bytes = clean.as_bytes();
    for i in 0..N {
        let hi = (bytes[i * 2] as char).to_digit(16)?;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16)?;
        out[i] = ((hi << 4) | lo) as u8;
    }
    Some(out)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn rfc8032_ed25519_test_vectors_and_tamper_rejection() {
        // RFC 8032 Section 7.1 TEST 1 (empty message)
        let pk1: [u8; 32] =
            decode_hex_fixed("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
                .unwrap();
        let sig1: [u8; 64] = decode_hex_fixed(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
             5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        )
        .unwrap();
        assert!(verify(&pk1, b"", &sig1));
        assert!(!verify(&pk1, b"x", &sig1));

        // RFC 8032 Section 7.1 TEST 2 (1-byte message 0x72)
        let pk2: [u8; 32] =
            decode_hex_fixed("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c")
                .unwrap();
        let sig2: [u8; 64] = decode_hex_fixed(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
             085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        )
        .unwrap();
        assert!(verify(&pk2, &[0x72], &sig2));

        // Tampered signature byte must fail
        let mut bad_sig = sig2;
        bad_sig[0] ^= 0x01;
        assert!(!verify(&pk2, &[0x72], &bad_sig));

        // Non-canonical S >= L must fail
        let mut non_canon = sig2;
        non_canon[63] = 0xff;
        assert!(!verify(&pk2, &[0x72], &non_canon));

        // Deterministic fuzzing: 200 pseudo-random malformed keys/signatures/messages never panic & never forge
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next_byte = || -> u8 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as u8
        };
        for _ in 0..200 {
            let mut pk = [0u8; 32];
            let mut sig = [0u8; 64];
            let mut msg = [0u8; 48];
            for b in &mut pk {
                *b = next_byte();
            }
            for b in &mut sig {
                *b = next_byte();
            }
            for b in &mut msg {
                *b = next_byte();
            }
            assert!(!verify(&pk, &msg, &sig));
        }
    }
}
