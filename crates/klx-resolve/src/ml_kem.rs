//! NIST FIPS 203 ML-KEM-768 (Module-Lattice-Based Key-Encapsulation Mechanism)
//! with embedded NIST FIPS 202 Keccak-f[1600] (SHA3-256, SHA3-512, SHAKE-128, SHAKE-256).
//! Zero external crate dependencies.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::blake3::blake3_bytes;
use crate::slh_dsa::bytes_to_hex;

pub const Q: i32 = 3329;
pub const N: usize = 256;
pub const K: usize = 3; // ML-KEM-768
pub const ETA1: usize = 2;
pub const ETA2: usize = 2;
pub const DU: usize = 10;
pub const DV: usize = 4;

pub const EK_BYTES: usize = 384 * K + 32; // 1184
pub const DK_BYTES: usize = 768 * K + 96; // 2400
pub const CT_BYTES: usize = 32 * (DU * K + DV); // 1088
pub const SS_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MlKemKeyPair {
    pub encapsulation_key: [u8; EK_BYTES],
    pub decapsulation_key: [u8; DK_BYTES],
}

impl MlKemKeyPair {
    pub fn encapsulation_key_hex(&self) -> String {
        bytes_to_hex(&self.encapsulation_key)
    }

    pub fn decapsulation_key_hex(&self) -> String {
        bytes_to_hex(&self.decapsulation_key)
    }

    pub fn key_id(&self) -> String {
        let digest = blake3_bytes(&self.encapsulation_key);
        bytes_to_hex(&digest[..8])
    }
}

fn os_entropy_32() -> [u8; 32] {
    let mut pool = Vec::with_capacity(96);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    pool.extend_from_slice(&nanos.to_le_bytes());
    pool.extend_from_slice(&std::process::id().to_le_bytes());
    for i in 0u64..8 {
        let rs = RandomState::new();
        let mut h = rs.build_hasher();
        h.write_u64(i);
        pool.extend_from_slice(&h.finish().to_le_bytes());
    }
    blake3_bytes(&pool)
}

pub fn ml_kem_keygen() -> MlKemKeyPair {
    let d = os_entropy_32();
    let z = os_entropy_32();
    ml_kem_keygen_from_seed(&d, &z)
}

pub fn ml_kem_keygen_from_seed(d: &[u8; 32], z: &[u8; 32]) -> MlKemKeyPair {
    let (ek_pke, dk_pke) = kpke_keygen(d);
    let h_ek = sha3_256(&ek_pke);

    let mut dk = [0u8; DK_BYTES];
    dk[0..384 * K].copy_from_slice(&dk_pke);
    dk[384 * K..768 * K + 32].copy_from_slice(&ek_pke);
    dk[768 * K + 32..768 * K + 64].copy_from_slice(&h_ek);
    dk[768 * K + 64..DK_BYTES].copy_from_slice(z);

    MlKemKeyPair {
        encapsulation_key: ek_pke,
        decapsulation_key: dk,
    }
}

pub fn ml_kem_encaps(ek: &[u8; EK_BYTES]) -> Result<([u8; CT_BYTES], [u8; SS_BYTES]), String> {
    let m = os_entropy_32();
    ml_kem_encaps_deterministic(ek, &m)
}

pub fn ml_kem_encaps_deterministic(
    ek: &[u8; EK_BYTES],
    m: &[u8; 32],
) -> Result<([u8; CT_BYTES], [u8; SS_BYTES]), String> {
    // Validate ek modulus bounds via decode/encode round-trip check
    for i in 0..K {
        let poly = byte_decode_12(&ek[i * 384..(i + 1) * 384]);
        if poly.iter().any(|&c| c >= Q) {
            return Err("invalid ML-KEM-768 encapsulation key (coefficient >= q)".to_string());
        }
    }
    let h_ek = sha3_256(ek);
    let mut g_in = [0u8; 64];
    g_in[..32].copy_from_slice(m);
    g_in[32..].copy_from_slice(&h_ek);
    let g_out = sha3_512(&g_in);
    let mut k_shared = [0u8; 32];
    let mut r_coin = [0u8; 32];
    k_shared.copy_from_slice(&g_out[..32]);
    r_coin.copy_from_slice(&g_out[32..]);

    let ct = kpke_encrypt(ek, m, &r_coin);
    Ok((ct, k_shared))
}

pub fn ml_kem_decaps(dk: &[u8; DK_BYTES], ct: &[u8; CT_BYTES]) -> [u8; SS_BYTES] {
    let dk_pke = &dk[0..384 * K];
    let ek_pke: [u8; EK_BYTES] = dk[384 * K..768 * K + 32].try_into().unwrap();
    let h_ek = &dk[768 * K + 32..768 * K + 64];
    let z = &dk[768 * K + 64..DK_BYTES];

    let m_prime = kpke_decrypt(dk_pke, ct);
    let mut g_in = [0u8; 64];
    g_in[..32].copy_from_slice(&m_prime);
    g_in[32..].copy_from_slice(h_ek);
    let g_out = sha3_512(&g_in);
    let mut k_prime = [0u8; 32];
    let mut r_prime = [0u8; 32];
    k_prime.copy_from_slice(&g_out[..32]);
    r_prime.copy_from_slice(&g_out[32..]);

    let mut j_in = Vec::with_capacity(32 + CT_BYTES);
    j_in.extend_from_slice(z);
    j_in.extend_from_slice(ct);
    let k_bar = shake256_32(&j_in);

    let c_prime = kpke_encrypt(&ek_pke, &m_prime, &r_prime);
    // Constant-time-style equality check
    let mut diff = 0u8;
    for i in 0..CT_BYTES {
        diff |= ct[i] ^ c_prime[i];
    }
    if diff == 0 { k_prime } else { k_bar }
}

// ============================================================================
// K-PKE Internal Encryption (FIPS 203 Section 5)
// ============================================================================

type Poly = [i32; N];

fn kpke_keygen(d: &[u8; 32]) -> ([u8; EK_BYTES], [u8; 384 * K]) {
    let mut g_in = [0u8; 33];
    g_in[..32].copy_from_slice(d);
    g_in[32] = K as u8;
    let g_out = sha3_512(&g_in);
    let mut rho = [0u8; 32];
    let mut sigma = [0u8; 32];
    rho.copy_from_slice(&g_out[..32]);
    sigma.copy_from_slice(&g_out[32..]);

    let a_hat = gen_matrix_a(&rho, false);
    let mut s = [[0i32; N]; K];
    let mut e = [[0i32; N]; K];
    let mut n_ctr = 0u8;
    for slot in &mut s {
        *slot = sample_poly_cbd2(&prf_eta2(&sigma, n_ctr));
        n_ctr += 1;
    }
    for slot in &mut e {
        *slot = sample_poly_cbd2(&prf_eta2(&sigma, n_ctr));
        n_ctr += 1;
    }

    for p in &mut s {
        ntt(p);
    }
    for p in &mut e {
        ntt(p);
    }

    let mut t_hat = [[0i32; N]; K];
    for i in 0..K {
        let mut acc = [0i32; N];
        for j in 0..K {
            let prod = poly_mul_ntt(&a_hat[i][j], &s[j]);
            acc = poly_add(&acc, &prod);
        }
        t_hat[i] = poly_add(&acc, &e[i]);
    }

    let mut ek = [0u8; EK_BYTES];
    for i in 0..K {
        byte_encode_12(&t_hat[i], &mut ek[i * 384..(i + 1) * 384]);
    }
    ek[384 * K..].copy_from_slice(&rho);

    let mut dk = [0u8; 384 * K];
    for i in 0..K {
        byte_encode_12(&s[i], &mut dk[i * 384..(i + 1) * 384]);
    }
    (ek, dk)
}

fn kpke_encrypt(ek: &[u8; EK_BYTES], m: &[u8; 32], r_coin: &[u8; 32]) -> [u8; CT_BYTES] {
    let mut t_hat = [[0i32; N]; K];
    for i in 0..K {
        t_hat[i] = byte_decode_12(&ek[i * 384..(i + 1) * 384]);
    }
    let rho: [u8; 32] = ek[384 * K..].try_into().unwrap();
    let a_hat_t = gen_matrix_a(&rho, true);

    let mut y = [[0i32; N]; K];
    let mut e1 = [[0i32; N]; K];
    let mut n_ctr = 0u8;
    for slot in &mut y {
        *slot = sample_poly_cbd2(&prf_eta2(r_coin, n_ctr));
        n_ctr += 1;
    }
    for slot in &mut e1 {
        *slot = sample_poly_cbd2(&prf_eta2(r_coin, n_ctr));
        n_ctr += 1;
    }
    let e2 = sample_poly_cbd2(&prf_eta2(r_coin, n_ctr));

    for p in &mut y {
        ntt(p);
    }

    let mut u = [[0i32; N]; K];
    for i in 0..K {
        let mut acc = [0i32; N];
        for j in 0..K {
            let prod = poly_mul_ntt(&a_hat_t[i][j], &y[j]);
            acc = poly_add(&acc, &prod);
        }
        inv_ntt(&mut acc);
        u[i] = poly_add(&acc, &e1[i]);
    }

    let mut mu = [0i32; N];
    for (byte_idx, &b) in m.iter().enumerate() {
        for bit in 0..8 {
            if ((b >> bit) & 1) == 1 {
                mu[byte_idx * 8 + bit] = (Q + 1) / 2; // 1665
            }
        }
    }

    let mut v_acc = [0i32; N];
    for i in 0..K {
        let prod = poly_mul_ntt(&t_hat[i], &y[i]);
        v_acc = poly_add(&v_acc, &prod);
    }
    inv_ntt(&mut v_acc);
    let v = poly_add(&poly_add(&v_acc, &e2), &mu);

    let mut ct = [0u8; CT_BYTES];
    for i in 0..K {
        encode_compressed(&u[i], DU, &mut ct[i * 32 * DU..(i + 1) * 32 * DU]);
    }
    encode_compressed(&v, DV, &mut ct[K * 32 * DU..]);
    ct
}

fn kpke_decrypt(dk: &[u8], ct: &[u8; CT_BYTES]) -> [u8; 32] {
    let mut u = [[0i32; N]; K];
    for i in 0..K {
        u[i] = decode_compressed(&ct[i * 32 * DU..(i + 1) * 32 * DU], DU);
        ntt(&mut u[i]);
    }
    let v = decode_compressed(&ct[K * 32 * DU..], DV);

    let mut s_hat = [[0i32; N]; K];
    for i in 0..K {
        s_hat[i] = byte_decode_12(&dk[i * 384..(i + 1) * 384]);
    }

    let mut acc = [0i32; N];
    for i in 0..K {
        let prod = poly_mul_ntt(&s_hat[i], &u[i]);
        acc = poly_add(&acc, &prod);
    }
    inv_ntt(&mut acc);
    let w = poly_sub(&v, &acc);

    let mut m = [0u8; 32];
    for i in 0..N {
        let val = mod_q(w[i]);
        let bit = ((val * 2 + Q / 2) / Q) & 1;
        m[i / 8] |= (bit as u8) << (i % 8);
    }
    m
}

// ============================================================================
// Polynomial, NTT & Compression Arithmetic mod q = 3329 (FIPS 203 Section 4)
// ============================================================================

const fn compute_zetas() -> [i32; 128] {
    let mut z = [0i32; 128];
    let mut i = 0usize;
    while i < 128 {
        let mut br = 0usize;
        let mut bit = 0usize;
        while bit < 7 {
            if ((i >> bit) & 1) == 1 {
                br |= 1 << (6 - bit);
            }
            bit += 1;
        }
        // 17^br mod 3329
        let mut pow = 1i32;
        let mut b = 0usize;
        while b < br {
            pow = (pow * 17) % Q;
            b += 1;
        }
        z[i] = pow;
        i += 1;
    }
    z
}

const ZETAS: [i32; 128] = compute_zetas();

#[inline]
fn mod_q(x: i32) -> i32 {
    let r = x % Q;
    if r < 0 { r + Q } else { r }
}

fn ntt(f: &mut Poly) {
    let mut k = 1usize;
    let mut len = 128usize;
    while len >= 2 {
        let mut start = 0usize;
        while start < 256 {
            let zeta = ZETAS[k];
            k += 1;
            for j in start..(start + len) {
                let t = mod_q(zeta * f[j + len]);
                f[j + len] = mod_q(f[j] - t);
                f[j] = mod_q(f[j] + t);
            }
            start += 2 * len;
        }
        len >>= 1;
    }
}

fn inv_ntt(f: &mut Poly) {
    let mut k = 127usize;
    let mut len = 2usize;
    while len <= 128 {
        let mut start = 0usize;
        while start < 256 {
            let zeta = ZETAS[k];
            k = k.saturating_sub(1);
            for j in start..(start + len) {
                let t = f[j];
                f[j] = mod_q(t + f[j + len]);
                f[j + len] = mod_q(zeta * (f[j + len] - t));
            }
            start += 2 * len;
        }
        len <<= 1;
    }
    // 128^-1 mod 3329 = 3303
    for c in f.iter_mut() {
        *c = mod_q(*c * 3303);
    }
}

fn poly_mul_ntt(f: &Poly, g: &Poly) -> Poly {
    let mut h = [0i32; N];
    for i in 0..128 {
        let zeta = if (i & 1) == 0 {
            ZETAS[64 + (i >> 1)]
        } else {
            Q - ZETAS[64 + (i >> 1)]
        };
        let a0 = f[2 * i];
        let a1 = f[2 * i + 1];
        let b0 = g[2 * i];
        let b1 = g[2 * i + 1];
        h[2 * i] = mod_q(a0 * b0 + mod_q(a1 * b1) * zeta);
        h[2 * i + 1] = mod_q(a0 * b1 + a1 * b0);
    }
    h
}

fn poly_add(a: &Poly, b: &Poly) -> Poly {
    let mut out = [0i32; N];
    for i in 0..N {
        out[i] = mod_q(a[i] + b[i]);
    }
    out
}

fn poly_sub(a: &Poly, b: &Poly) -> Poly {
    let mut out = [0i32; N];
    for i in 0..N {
        out[i] = mod_q(a[i] - b[i]);
    }
    out
}

fn byte_encode_12(f: &Poly, out: &mut [u8]) {
    for i in 0..128 {
        let a = mod_q(f[2 * i]) as u16;
        let b = mod_q(f[2 * i + 1]) as u16;
        out[3 * i] = a as u8;
        out[3 * i + 1] = ((a >> 8) as u8) | (((b & 0x0f) as u8) << 4);
        out[3 * i + 2] = (b >> 4) as u8;
    }
}

fn byte_decode_12(bytes: &[u8]) -> Poly {
    let mut f = [0i32; N];
    for i in 0..128 {
        let b0 = bytes[3 * i] as i32;
        let b1 = bytes[3 * i + 1] as i32;
        let b2 = bytes[3 * i + 2] as i32;
        f[2 * i] = b0 | ((b1 & 0x0f) << 8);
        f[2 * i + 1] = (b1 >> 4) | (b2 << 4);
    }
    f
}

fn encode_compressed(f: &Poly, d: usize, out: &mut [u8]) {
    let modulus = 1i32 << d;
    let mask = modulus - 1;
    let mut bit_buf = 0u64;
    let mut bit_cnt = 0usize;
    let mut byte_idx = 0usize;
    for &coeff in f.iter() {
        let x = mod_q(coeff);
        let c = (((x * modulus + Q / 2) / Q) & mask) as u64;
        bit_buf |= c << bit_cnt;
        bit_cnt += d;
        while bit_cnt >= 8 {
            out[byte_idx] = (bit_buf & 0xff) as u8;
            byte_idx += 1;
            bit_buf >>= 8;
            bit_cnt -= 8;
        }
    }
}

fn decode_compressed(bytes: &[u8], d: usize) -> Poly {
    let modulus = 1i32 << d;
    let mask = (modulus - 1) as u64;
    let mut f = [0i32; N];
    let mut bit_buf = 0u64;
    let mut bit_cnt = 0usize;
    let mut byte_idx = 0usize;
    for slot in &mut f {
        while bit_cnt < d {
            bit_buf |= (bytes[byte_idx] as u64) << bit_cnt;
            byte_idx += 1;
            bit_cnt += 8;
        }
        let y = (bit_buf & mask) as i32;
        bit_buf >>= d;
        bit_cnt -= d;
        *slot = (y * Q + (modulus >> 1)) >> d;
    }
    f
}

fn gen_matrix_a(rho: &[u8; 32], transpose: bool) -> [[Poly; K]; K] {
    let mut a = [[[0i32; N]; K]; K];
    for (i, row) in a.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            let mut seed = [0u8; 34];
            seed[..32].copy_from_slice(rho);
            if transpose {
                seed[32] = i as u8;
                seed[33] = j as u8;
            } else {
                seed[32] = j as u8;
                seed[33] = i as u8;
            }
            *cell = sample_ntt(&seed);
        }
    }
    a
}

fn sample_ntt(seed: &[u8; 34]) -> Poly {
    let stream = shake128(seed, 3 * 280);
    let mut a = [0i32; N];
    let mut idx = 0usize;
    let mut pos = 0usize;
    while idx < N && pos + 2 < stream.len() {
        let b0 = stream[pos] as i32;
        let b1 = stream[pos + 1] as i32;
        let b2 = stream[pos + 2] as i32;
        pos += 3;
        let d1 = b0 + 256 * (b1 & 0x0f);
        let d2 = (b1 >> 4) + 16 * b2;
        if d1 < Q {
            a[idx] = d1;
            idx += 1;
        }
        if d2 < Q && idx < N {
            a[idx] = d2;
            idx += 1;
        }
    }
    a
}

fn sample_poly_cbd2(bytes: &[u8; 128]) -> Poly {
    let mut f = [0i32; N];
    for i in 0..N {
        let byte = bytes[i / 2];
        let nibble = if (i & 1) == 0 { byte & 0x0f } else { byte >> 4 };
        let a = ((nibble & 1) + ((nibble >> 1) & 1)) as i32;
        let b = (((nibble >> 2) & 1) + ((nibble >> 3) & 1)) as i32;
        f[i] = mod_q(a - b);
    }
    f
}

fn prf_eta2(sigma: &[u8; 32], n_ctr: u8) -> [u8; 128] {
    let mut input = [0u8; 33];
    input[..32].copy_from_slice(sigma);
    input[32] = n_ctr;
    let out = shake256(&input, 128);
    out.try_into().unwrap()
}

// ============================================================================
// Pure-Rust NIST FIPS 202 Keccak-f[1600] (SHA3-256, SHA3-512, SHAKE-128/256)
// ============================================================================

const RC: [u64; 24] = [
    0x0000000000000001,
    0x0000000000008082,
    0x800000000000808a,
    0x8000000080008000,
    0x000000000000808b,
    0x0000000080000001,
    0x8000000080008081,
    0x8000000000008009,
    0x000000000000008a,
    0x0000000000000088,
    0x0000000080008009,
    0x000000008000000a,
    0x000000008000808b,
    0x800000000000008b,
    0x8000000000008089,
    0x8000000000008003,
    0x8000000000008002,
    0x8000000000000080,
    0x000000000000800a,
    0x800000008000000a,
    0x8000000080008081,
    0x8000000000008080,
    0x0000000080000001,
    0x8000000080008008,
];

const RHO: [u32; 24] = [
    1, 3, 6, 10, 15, 21, 28, 36, 45, 55, 2, 14, 27, 41, 56, 8, 25, 43, 62, 18, 39, 61, 20, 44,
];

const PI: [usize; 24] = [
    10, 7, 11, 17, 18, 3, 5, 16, 8, 21, 24, 4, 15, 23, 19, 13, 12, 2, 20, 14, 22, 9, 6, 1,
];

fn keccak_f1600(st: &mut [u64; 25]) {
    for &rc in &RC {
        let mut c = [0u64; 5];
        for x in 0..5 {
            c[x] = st[x] ^ st[x + 5] ^ st[x + 10] ^ st[x + 15] ^ st[x + 20];
        }
        for x in 0..5 {
            let d = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
            for y in 0..5 {
                st[x + 5 * y] ^= d;
            }
        }
        let mut cur = st[1];
        for i in 0..24 {
            let j = PI[i];
            let tmp = st[j];
            st[j] = cur.rotate_left(RHO[i]);
            cur = tmp;
        }
        for y in 0..5 {
            let row = [
                st[5 * y],
                st[5 * y + 1],
                st[5 * y + 2],
                st[5 * y + 3],
                st[5 * y + 4],
            ];
            for x in 0..5 {
                st[5 * y + x] = row[x] ^ ((!row[(x + 1) % 5]) & row[(x + 2) % 5]);
            }
        }
        st[0] ^= rc;
    }
}

fn keccak_sponge(rate: usize, suffix: u8, input: &[u8], out_len: usize) -> Vec<u8> {
    let mut st = [0u64; 25];
    let mut offset = 0usize;
    while offset + rate <= input.len() {
        for i in 0..(rate / 8) {
            let w = u64::from_le_bytes(
                input[offset + i * 8..offset + (i + 1) * 8]
                    .try_into()
                    .unwrap(),
            );
            st[i] ^= w;
        }
        keccak_f1600(&mut st);
        offset += rate;
    }

    let mut block = vec![0u8; rate];
    let rem = input.len() - offset;
    block[..rem].copy_from_slice(&input[offset..]);
    block[rem] ^= suffix;
    block[rate - 1] ^= 0x80;
    for i in 0..(rate / 8) {
        let w = u64::from_le_bytes(block[i * 8..(i + 1) * 8].try_into().unwrap());
        st[i] ^= w;
    }
    keccak_f1600(&mut st);

    let mut out = Vec::with_capacity(out_len);
    while out.len() < out_len {
        for &word in st.iter().take(rate / 8) {
            let bytes = word.to_le_bytes();
            let take = (out_len - out.len()).min(8);
            out.extend_from_slice(&bytes[..take]);
            if out.len() == out_len {
                break;
            }
        }
        if out.len() < out_len {
            keccak_f1600(&mut st);
        }
    }
    out
}

pub fn sha3_256(input: &[u8]) -> [u8; 32] {
    keccak_sponge(136, 0x06, input, 32).try_into().unwrap()
}

pub fn sha3_512(input: &[u8]) -> [u8; 64] {
    keccak_sponge(72, 0x06, input, 64).try_into().unwrap()
}

pub fn shake128(input: &[u8], out_len: usize) -> Vec<u8> {
    keccak_sponge(168, 0x1f, input, out_len)
}

pub fn shake256(input: &[u8], out_len: usize) -> Vec<u8> {
    keccak_sponge(136, 0x1f, input, out_len)
}

fn shake256_32(input: &[u8]) -> [u8; 32] {
    shake256(input, 32).try_into().unwrap()
}

// ============================================================================
// Authenticated Symmetric Envelope (BLAKE3-CTR + BLAKE3-MAC)
// ============================================================================

/// Encrypts `plaintext` with a 32-byte key + 16-byte nonce using BLAKE3-CTR + 32-byte BLAKE3-MAC.
pub fn seal_blake3_aead(key: &[u8; 32], plaintext: &[u8]) -> Vec<u8> {
    let nonce_full = os_entropy_32();
    let nonce: [u8; 16] = nonce_full[..16].try_into().unwrap();
    let mut ciphertext = vec![0u8; plaintext.len()];
    blake3_xor_keystream(key, &nonce, plaintext, &mut ciphertext);
    let tag = compute_blake3_mac(key, &nonce, &ciphertext);

    let mut out = Vec::with_capacity(16 + 32 + ciphertext.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&tag);
    out.extend_from_slice(&ciphertext);
    out
}

pub fn open_blake3_aead(key: &[u8; 32], sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < 48 {
        return Err("truncated encrypted payload".to_string());
    }
    let nonce: [u8; 16] = sealed[..16].try_into().unwrap();
    let expected_tag: [u8; 32] = sealed[16..48].try_into().unwrap();
    let ciphertext = &sealed[48..];
    let actual_tag = compute_blake3_mac(key, &nonce, ciphertext);
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= expected_tag[i] ^ actual_tag[i];
    }
    if diff != 0 {
        return Err(
            "AEAD authentication tag mismatch (wrong key or tampered ciphertext)".to_string(),
        );
    }
    let mut plaintext = vec![0u8; ciphertext.len()];
    blake3_xor_keystream(key, &nonce, ciphertext, &mut plaintext);
    Ok(plaintext)
}

fn blake3_xor_keystream(key: &[u8; 32], nonce: &[u8; 16], src: &[u8], dst: &mut [u8]) {
    let mut counter = 0u64;
    let mut offset = 0usize;
    while offset < src.len() {
        let mut block_in = [0u8; 56];
        block_in[..32].copy_from_slice(key);
        block_in[32..48].copy_from_slice(nonce);
        block_in[48..56].copy_from_slice(&counter.to_le_bytes());
        let ks = blake3_bytes(&block_in);
        let take = (src.len() - offset).min(32);
        for i in 0..take {
            dst[offset + i] = src[offset + i] ^ ks[i];
        }
        offset += take;
        counter += 1;
    }
}

fn compute_blake3_mac(key: &[u8; 32], nonce: &[u8; 16], ciphertext: &[u8]) -> [u8; 32] {
    let mut mac_in = Vec::with_capacity(48 + ciphertext.len() + 8);
    mac_in.extend_from_slice(key);
    mac_in.extend_from_slice(nonce);
    mac_in.extend_from_slice(&(ciphertext.len() as u64).to_le_bytes());
    mac_in.extend_from_slice(ciphertext);
    blake3_bytes(&mac_in)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ml_kem_768_keygen_encaps_decaps_and_implicit_rejection() {
        let d = [0x11u8; 32];
        let z = [0x22u8; 32];
        let kp = ml_kem_keygen_from_seed(&d, &z);
        assert_eq!(kp.encapsulation_key.len(), EK_BYTES);
        assert_eq!(kp.decapsulation_key.len(), DK_BYTES);

        let (ct, ss_enc) = ml_kem_encaps(&kp.encapsulation_key).unwrap();
        assert_eq!(ct.len(), CT_BYTES);
        let ss_dec = ml_kem_decaps(&kp.decapsulation_key, &ct);
        assert_eq!(ss_enc, ss_dec);

        // Implicit rejection: tampering with ciphertext yields a different pseudorandom secret
        let mut bad_ct = ct;
        bad_ct[10] ^= 0xff;
        let ss_bad = ml_kem_decaps(&kp.decapsulation_key, &bad_ct);
        assert_ne!(ss_enc, ss_bad);

        // AEAD round-trip + tamper detection
        let secret_msg = b"Confidential exam / pre-submission manuscript";
        let sealed = seal_blake3_aead(&ss_enc, secret_msg);
        assert_eq!(open_blake3_aead(&ss_dec, &sealed).unwrap(), secret_msg);
        assert!(open_blake3_aead(&ss_bad, &sealed).is_err());
    }
}
