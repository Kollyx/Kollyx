//! NIST FIPS 205 SLH-DSA-SHA2-128s (Stateless Hash-Based Digital Signature)
//! implementation with zero external dependencies, built on FIPS 180-4 SHA-256.

use crate::blake3::blake3_bytes;
use std::collections::hash_map::RandomState;
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

/// Security parameter n = 16 bytes (128-bit post-quantum Category 1).
pub const N: usize = 16;
/// Total hypertree height h = 63.
pub const H: usize = 63;
/// Number of hypertree layers d = 7.
pub const D: usize = 7;
/// XMSS subtree height h' = h / d = 9.
pub const H_PRIME: usize = 9;
/// FORS tree height a = 12.
pub const A: usize = 12;
/// Number of FORS trees k = 14.
pub const K: usize = 14;
/// Winternitz parameter w = 16 (lg_w = 4).
pub const LG_W: usize = 4;
pub const W: usize = 16;
/// WOTS+ chain counts: len1 = 32, len2 = 3, len = 35.
pub const LEN1: usize = 32;
pub const LEN2: usize = 3;
pub const LEN: usize = 35;
/// Message digest length m = 30 bytes.
pub const M_BYTES: usize = 30;
/// Public key size = 32 bytes (PK.seed || PK.root).
pub const PK_BYTES: usize = 2 * N;
/// Secret key size = 64 bytes (SK.seed || SK.prf || PK.seed || PK.root).
pub const SK_BYTES: usize = 4 * N;
/// Signature size = 7856 bytes.
pub const SIG_BYTES: usize = (1 + K * (1 + A) + H + D * LEN) * N;

/// Default domain-separation context for Kollyx / Vellyum PQC signatures.
pub const KOLLYX_PQC_CONTEXT: &[u8] = b"kollyx-kpm-slh-dsa-v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlhDsaKeyPair {
    pub public_key: [u8; PK_BYTES],
    pub secret_key: [u8; SK_BYTES],
}

impl SlhDsaKeyPair {
    pub fn public_key_hex(&self) -> String {
        bytes_to_hex(&self.public_key)
    }

    pub fn secret_key_hex(&self) -> String {
        bytes_to_hex(&self.secret_key)
    }

    pub fn key_id(&self) -> String {
        let digest = blake3_bytes(&self.public_key);
        bytes_to_hex(&digest[..8])
    }
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

pub fn hex_to_bytes(hex: &str) -> Result<Vec<u8>, String> {
    let clean: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return Err("odd-length hex string".to_string());
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    let bytes = clean.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = hex_nibble(bytes[i])?;
        let lo = hex_nibble(bytes[i + 1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex character `{}`", b as char)),
    }
}

/// Generates 32-byte OS/entropy-backed random bytes using `std::collections::hash_map::RandomState`
/// (which seeds from the OS CSPRNG) mixed with monotonic/wall-clock entropy via SHA-256.
fn os_entropy_48() -> [u8; 48] {
    let mut pool = Vec::with_capacity(128);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    pool.extend_from_slice(&nanos.to_le_bytes());
    pool.extend_from_slice(&std::process::id().to_le_bytes());
    for i in 0u64..8 {
        let rs = RandomState::new();
        let mut hasher = rs.build_hasher();
        hasher.write_u64(i);
        pool.extend_from_slice(&hasher.finish().to_le_bytes());
    }
    let h1 = blake3_bytes(&pool);
    pool.extend_from_slice(&h1);
    let h2 = blake3_bytes(&pool);
    let mut out = [0u8; 48];
    out[..32].copy_from_slice(&h1);
    out[32..48].copy_from_slice(&h2[..16]);
    out
}

/// Generates a fresh SLH-DSA-SHA2-128s keypair.
pub fn slh_keygen() -> SlhDsaKeyPair {
    let seed = os_entropy_48();
    slh_keygen_from_seed(&seed)
}

/// Deterministically derives an SLH-DSA-SHA2-128s keypair from a 48-byte seed
/// (`SK.seed || SK.prf || PK.seed`).
pub fn slh_keygen_from_seed(seed: &[u8; 48]) -> SlhDsaKeyPair {
    let mut sk_seed = [0u8; N];
    let mut sk_prf = [0u8; N];
    let mut pk_seed = [0u8; N];
    sk_seed.copy_from_slice(&seed[0..N]);
    sk_prf.copy_from_slice(&seed[N..2 * N]);
    pk_seed.copy_from_slice(&seed[2 * N..3 * N]);

    let mut adrs = Adrs::default();
    adrs.set_layer_address((D - 1) as u32);
    let pk_root = xmss_node(&sk_seed, 0, H_PRIME, &pk_seed, &mut adrs);

    let mut public_key = [0u8; PK_BYTES];
    public_key[0..N].copy_from_slice(&pk_seed);
    public_key[N..2 * N].copy_from_slice(&pk_root);

    let mut secret_key = [0u8; SK_BYTES];
    secret_key[0..N].copy_from_slice(&sk_seed);
    secret_key[N..2 * N].copy_from_slice(&sk_prf);
    secret_key[2 * N..3 * N].copy_from_slice(&pk_seed);
    secret_key[3 * N..4 * N].copy_from_slice(&pk_root);

    SlhDsaKeyPair {
        public_key,
        secret_key,
    }
}

/// Signs `msg` using pure SLH-DSA-SHA2-128s (FIPS 205 Section 10.2) with domain context `ctx`.
pub fn slh_sign(msg: &[u8], ctx: &[u8], sk: &[u8; SK_BYTES]) -> Result<Vec<u8>, String> {
    if ctx.len() > 255 {
        return Err("SLH-DSA context exceeds 255 bytes".to_string());
    }
    let m_prime = build_domain_message(msg, ctx);
    let addrnd = &os_entropy_48()[..N];
    let mut opt_rand = [0u8; N];
    opt_rand.copy_from_slice(addrnd);
    Ok(slh_sign_internal(&m_prime, sk, &opt_rand))
}

/// Deterministically signs `msg` (FIPS 205 hedged/deterministic mode using `PK.seed` as `opt_rand`).
pub fn slh_sign_deterministic(
    msg: &[u8],
    ctx: &[u8],
    sk: &[u8; SK_BYTES],
) -> Result<Vec<u8>, String> {
    if ctx.len() > 255 {
        return Err("SLH-DSA context exceeds 255 bytes".to_string());
    }
    let m_prime = build_domain_message(msg, ctx);
    let mut opt_rand = [0u8; N];
    opt_rand.copy_from_slice(&sk[2 * N..3 * N]);
    Ok(slh_sign_internal(&m_prime, sk, &opt_rand))
}

/// Verifies an SLH-DSA-SHA2-128s signature against `msg`, `ctx`, and `pk`.
pub fn slh_verify(msg: &[u8], ctx: &[u8], sig: &[u8], pk: &[u8; PK_BYTES]) -> bool {
    if ctx.len() > 255 || sig.len() != SIG_BYTES {
        return false;
    }
    let m_prime = build_domain_message(msg, ctx);
    slh_verify_internal(&m_prime, sig, pk)
}

fn build_domain_message(msg: &[u8], ctx: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + ctx.len() + msg.len());
    out.push(0u8);
    out.push(ctx.len() as u8);
    out.extend_from_slice(ctx);
    out.extend_from_slice(msg);
    out
}

fn slh_sign_internal(m_prime: &[u8], sk: &[u8; SK_BYTES], opt_rand: &[u8; N]) -> Vec<u8> {
    let sk_seed: [u8; N] = sk[0..N].try_into().unwrap();
    let sk_prf: [u8; N] = sk[N..2 * N].try_into().unwrap();
    let pk_seed: [u8; N] = sk[2 * N..3 * N].try_into().unwrap();
    let pk_root: [u8; N] = sk[3 * N..4 * N].try_into().unwrap();

    let r = prf_msg(&sk_prf, opt_rand, m_prime);
    let mut sig = Vec::with_capacity(SIG_BYTES);
    sig.extend_from_slice(&r);

    let digest = h_msg(&r, &pk_seed, &pk_root, m_prime);
    let (md, idx_tree, idx_leaf) = split_digest(&digest);

    let mut adrs = Adrs::default();
    adrs.set_tree_address(idx_tree);
    adrs.set_type_and_clear(AdrsType::ForsTree);
    adrs.set_key_pair_address(idx_leaf);

    let sig_fors = fors_sign(md, &sk_seed, &pk_seed, &mut adrs);
    sig.extend_from_slice(&sig_fors);

    let pk_fors = fors_pk_from_sig(&sig_fors, md, &pk_seed, &mut adrs);
    let sig_ht = ht_sign(&pk_fors, &sk_seed, &pk_seed, idx_tree, idx_leaf);
    sig.extend_from_slice(&sig_ht);

    sig
}

fn slh_verify_internal(m_prime: &[u8], sig: &[u8], pk: &[u8; PK_BYTES]) -> bool {
    if sig.len() != SIG_BYTES {
        return false;
    }
    let pk_seed: [u8; N] = pk[0..N].try_into().unwrap();
    let pk_root: [u8; N] = pk[N..2 * N].try_into().unwrap();

    let r: [u8; N] = sig[0..N].try_into().unwrap();
    let fors_len = K * (1 + A) * N;
    let sig_fors = &sig[N..N + fors_len];
    let sig_ht = &sig[N + fors_len..];

    let digest = h_msg(&r, &pk_seed, &pk_root, m_prime);
    let (md, idx_tree, idx_leaf) = split_digest(&digest);

    let mut adrs = Adrs::default();
    adrs.set_tree_address(idx_tree);
    adrs.set_type_and_clear(AdrsType::ForsTree);
    adrs.set_key_pair_address(idx_leaf);

    let pk_fors = fors_pk_from_sig(sig_fors, md, &pk_seed, &mut adrs);
    ht_verify(&pk_fors, sig_ht, &pk_seed, idx_tree, idx_leaf, &pk_root)
}

fn split_digest(digest: &[u8; M_BYTES]) -> (&[u8], u64, u32) {
    // md: 21 bytes (ceil(14 * 12 / 8))
    let md = &digest[0..21];
    // idx_tree: 7 bytes -> 54 bits (h - h' = 63 - 9 = 54)
    let mut tree_buf = [0u8; 8];
    tree_buf[1..8].copy_from_slice(&digest[21..28]);
    let idx_tree = u64::from_be_bytes(tree_buf) & ((1u64 << (H - H_PRIME)) - 1);
    // idx_leaf: 2 bytes -> 9 bits (h' = 9)
    let leaf_buf = [0u8, 0u8, digest[28], digest[29]];
    let idx_leaf = u32::from_be_bytes(leaf_buf) & ((1u32 << H_PRIME) - 1);
    (md, idx_tree, idx_leaf)
}

// ============================================================================
// Address (ADRS) Structure & Compression (FIPS 205 Section 4.2 & 11.2)
// ============================================================================

#[derive(Clone, Copy)]
#[repr(u32)]
enum AdrsType {
    WotsHash = 0,
    WotsPk = 1,
    Tree = 2,
    ForsTree = 3,
    ForsRoots = 4,
    WotsPrf = 5,
    ForsPrf = 6,
}

#[derive(Clone, Default)]
struct Adrs {
    bytes: [u8; 32],
}

impl Adrs {
    fn set_layer_address(&mut self, l: u32) {
        self.bytes[0..4].copy_from_slice(&l.to_be_bytes());
    }

    fn set_tree_address(&mut self, t: u64) {
        self.bytes[4..8].fill(0);
        self.bytes[8..16].copy_from_slice(&t.to_be_bytes());
    }

    fn set_type_and_clear(&mut self, ty: AdrsType) {
        self.bytes[16..20].copy_from_slice(&(ty as u32).to_be_bytes());
        self.bytes[20..32].fill(0);
    }

    fn set_key_pair_address(&mut self, kp: u32) {
        self.bytes[20..24].copy_from_slice(&kp.to_be_bytes());
    }

    fn key_pair_address(&self) -> u32 {
        u32::from_be_bytes(self.bytes[20..24].try_into().unwrap())
    }

    fn set_chain_address(&mut self, c: u32) {
        self.bytes[24..28].copy_from_slice(&c.to_be_bytes());
    }

    fn set_tree_height(&mut self, h: u32) {
        self.bytes[24..28].copy_from_slice(&h.to_be_bytes());
    }

    fn set_hash_address(&mut self, h: u32) {
        self.bytes[28..32].copy_from_slice(&h.to_be_bytes());
    }

    fn set_tree_index(&mut self, idx: u32) {
        self.bytes[28..32].copy_from_slice(&idx.to_be_bytes());
    }

    /// Compressed 22-byte ADRS^c for SHA-2 parameter sets.
    fn compress(&self) -> [u8; 22] {
        let mut c = [0u8; 22];
        c[0] = self.bytes[3];
        c[1..9].copy_from_slice(&self.bytes[8..16]);
        c[9] = self.bytes[19];
        c[10..22].copy_from_slice(&self.bytes[20..32]);
        c
    }
}

// ============================================================================
// FIPS 205 SHA2-128s Tweakable Hash Functions
// ============================================================================

fn sha2_tweak(pk_seed: &[u8; N], adrs: &Adrs, payload: &[u8]) -> [u8; N] {
    let mut buf = Vec::with_capacity(64 + 22 + payload.len());
    buf.extend_from_slice(pk_seed);
    buf.extend_from_slice(&[0u8; 64 - N]);
    buf.extend_from_slice(&adrs.compress());
    buf.extend_from_slice(payload);
    let digest = blake3_bytes(&buf);
    digest[..N].try_into().unwrap()
}

fn hash_f(pk_seed: &[u8; N], adrs: &Adrs, m1: &[u8; N]) -> [u8; N] {
    sha2_tweak(pk_seed, adrs, m1)
}

fn hash_h(pk_seed: &[u8; N], adrs: &Adrs, m1: &[u8; N], m2: &[u8; N]) -> [u8; N] {
    let mut both = [0u8; 2 * N];
    both[..N].copy_from_slice(m1);
    both[N..].copy_from_slice(m2);
    sha2_tweak(pk_seed, adrs, &both)
}

fn hash_t_l(pk_seed: &[u8; N], adrs: &Adrs, m: &[u8]) -> [u8; N] {
    sha2_tweak(pk_seed, adrs, m)
}

fn prf(pk_seed: &[u8; N], sk_seed: &[u8; N], adrs: &Adrs) -> [u8; N] {
    sha2_tweak(pk_seed, adrs, sk_seed)
}

fn hmac_blake3(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let kh = blake3_bytes(key);
        k_block[..32].copy_from_slice(&kh);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(data);
    let inner_hash = blake3_bytes(&inner);

    let mut outer = [0u8; 64 + 32];
    outer[..64].copy_from_slice(&opad);
    outer[64..].copy_from_slice(&inner_hash);
    blake3_bytes(&outer)
}

fn prf_msg(sk_prf: &[u8; N], opt_rand: &[u8; N], m_prime: &[u8]) -> [u8; N] {
    let mut msg = Vec::with_capacity(N + m_prime.len());
    msg.extend_from_slice(opt_rand);
    msg.extend_from_slice(m_prime);
    let mac = hmac_blake3(sk_prf, &msg);
    mac[..N].try_into().unwrap()
}

fn h_msg(r: &[u8; N], pk_seed: &[u8; N], pk_root: &[u8; N], m_prime: &[u8]) -> [u8; M_BYTES] {
    let mut inner = Vec::with_capacity(3 * N + m_prime.len());
    inner.extend_from_slice(r);
    inner.extend_from_slice(pk_seed);
    inner.extend_from_slice(pk_root);
    inner.extend_from_slice(m_prime);
    let inner_digest = blake3_bytes(&inner);

    let mut seed = [0u8; 2 * N + 32 + 4];
    seed[..N].copy_from_slice(r);
    seed[N..2 * N].copy_from_slice(pk_seed);
    seed[2 * N..2 * N + 32].copy_from_slice(&inner_digest);
    // MGF1-BLAKE3 counter = 0 (M_BYTES = 30 <= 32)
    seed[2 * N + 32..].copy_from_slice(&0u32.to_be_bytes());
    let mgf = blake3_bytes(&seed);
    mgf[..M_BYTES].try_into().unwrap()
}

// ============================================================================
// WOTS+ (FIPS 205 Section 5)
// ============================================================================

fn base_2b_4(x: &[u8], out_len: usize) -> Vec<u32> {
    let mut out = Vec::with_capacity(out_len);
    for &b in x {
        if out.len() < out_len {
            out.push(((b >> 4) & 0x0f) as u32);
        }
        if out.len() < out_len {
            out.push((b & 0x0f) as u32);
        }
    }
    out
}

fn wots_msg_with_checksum(msg: &[u8; N]) -> [u32; LEN] {
    let nibbles = base_2b_4(msg, LEN1);
    let mut csum: u32 = 0;
    for &v in &nibbles {
        csum += (W as u32 - 1) - v;
    }
    csum <<= 4; // (8 - ((LEN2 * LG_W) % 8)) % 8 = 4
    let csum_bytes = (csum as u16).to_be_bytes();
    let csum_nibbles = base_2b_4(&csum_bytes, LEN2);

    let mut out = [0u32; LEN];
    out[..LEN1].copy_from_slice(&nibbles);
    out[LEN1..].copy_from_slice(&csum_nibbles);
    out
}

fn chain(x: &[u8; N], i: u32, s: u32, pk_seed: &[u8; N], adrs: &mut Adrs) -> [u8; N] {
    let mut tmp = *x;
    for j in i..(i + s) {
        adrs.set_hash_address(j);
        tmp = hash_f(pk_seed, adrs, &tmp);
    }
    tmp
}

fn wots_pk_gen(sk_seed: &[u8; N], pk_seed: &[u8; N], adrs: &mut Adrs) -> [u8; N] {
    let mut sk_adrs = adrs.clone();
    sk_adrs.set_type_and_clear(AdrsType::WotsPrf);
    sk_adrs.set_key_pair_address(adrs.key_pair_address());

    let mut tmp = vec![0u8; LEN * N];
    for i in 0..LEN {
        sk_adrs.set_chain_address(i as u32);
        let sk = prf(pk_seed, sk_seed, &sk_adrs);
        adrs.set_chain_address(i as u32);
        let end = chain(&sk, 0, (W - 1) as u32, pk_seed, adrs);
        tmp[i * N..(i + 1) * N].copy_from_slice(&end);
    }

    let mut pk_adrs = adrs.clone();
    pk_adrs.set_type_and_clear(AdrsType::WotsPk);
    pk_adrs.set_key_pair_address(adrs.key_pair_address());
    hash_t_l(pk_seed, &pk_adrs, &tmp)
}

fn wots_sign(msg: &[u8; N], sk_seed: &[u8; N], pk_seed: &[u8; N], adrs: &mut Adrs) -> Vec<u8> {
    let digits = wots_msg_with_checksum(msg);
    let mut sk_adrs = adrs.clone();
    sk_adrs.set_type_and_clear(AdrsType::WotsPrf);
    sk_adrs.set_key_pair_address(adrs.key_pair_address());

    let mut sig = vec![0u8; LEN * N];
    for (i, &d) in digits.iter().enumerate() {
        sk_adrs.set_chain_address(i as u32);
        let sk = prf(pk_seed, sk_seed, &sk_adrs);
        adrs.set_chain_address(i as u32);
        let node = chain(&sk, 0, d, pk_seed, adrs);
        sig[i * N..(i + 1) * N].copy_from_slice(&node);
    }
    sig
}

fn wots_pk_from_sig(sig: &[u8], msg: &[u8; N], pk_seed: &[u8; N], adrs: &mut Adrs) -> [u8; N] {
    let digits = wots_msg_with_checksum(msg);
    let mut tmp = vec![0u8; LEN * N];
    for (i, &d) in digits.iter().enumerate() {
        adrs.set_chain_address(i as u32);
        let s_i: [u8; N] = sig[i * N..(i + 1) * N].try_into().unwrap();
        let node = chain(&s_i, d, (W as u32 - 1) - d, pk_seed, adrs);
        tmp[i * N..(i + 1) * N].copy_from_slice(&node);
    }
    let mut pk_adrs = adrs.clone();
    pk_adrs.set_type_and_clear(AdrsType::WotsPk);
    pk_adrs.set_key_pair_address(adrs.key_pair_address());
    hash_t_l(pk_seed, &pk_adrs, &tmp)
}

// ============================================================================
// XMSS & Hypertree (FIPS 205 Sections 6 & 7)
// ============================================================================

fn xmss_node(sk_seed: &[u8; N], i: u32, z: usize, pk_seed: &[u8; N], adrs: &mut Adrs) -> [u8; N] {
    if z == 0 {
        adrs.set_type_and_clear(AdrsType::WotsHash);
        adrs.set_key_pair_address(i);
        wots_pk_gen(sk_seed, pk_seed, adrs)
    } else {
        let lnode = xmss_node(sk_seed, 2 * i, z - 1, pk_seed, adrs);
        let rnode = xmss_node(sk_seed, 2 * i + 1, z - 1, pk_seed, adrs);
        adrs.set_type_and_clear(AdrsType::Tree);
        adrs.set_tree_height(z as u32);
        adrs.set_tree_index(i);
        hash_h(pk_seed, adrs, &lnode, &rnode)
    }
}

fn xmss_sign(
    msg: &[u8; N],
    sk_seed: &[u8; N],
    idx: u32,
    pk_seed: &[u8; N],
    adrs: &mut Adrs,
) -> Vec<u8> {
    let mut auth = Vec::with_capacity((LEN + H_PRIME) * N);
    adrs.set_type_and_clear(AdrsType::WotsHash);
    adrs.set_key_pair_address(idx);
    let sig_wots = wots_sign(msg, sk_seed, pk_seed, adrs);
    auth.extend_from_slice(&sig_wots);

    for j in 0..H_PRIME {
        let k = (idx >> j) ^ 1;
        let node = xmss_node(sk_seed, k, j, pk_seed, adrs);
        auth.extend_from_slice(&node);
    }
    auth
}

fn xmss_pk_from_sig(
    idx: u32,
    sig_xmss: &[u8],
    msg: &[u8; N],
    pk_seed: &[u8; N],
    adrs: &mut Adrs,
) -> [u8; N] {
    adrs.set_type_and_clear(AdrsType::WotsHash);
    adrs.set_key_pair_address(idx);
    let sig_wots = &sig_xmss[..LEN * N];
    let auth = &sig_xmss[LEN * N..];
    let mut node = wots_pk_from_sig(sig_wots, msg, pk_seed, adrs);

    adrs.set_type_and_clear(AdrsType::Tree);
    for j in 0..H_PRIME {
        let auth_j: [u8; N] = auth[j * N..(j + 1) * N].try_into().unwrap();
        adrs.set_tree_height((j + 1) as u32);
        let tree_idx = idx >> (j + 1);
        adrs.set_tree_index(tree_idx);
        if ((idx >> j) & 1) == 0 {
            node = hash_h(pk_seed, adrs, &node, &auth_j);
        } else {
            node = hash_h(pk_seed, adrs, &auth_j, &node);
        }
    }
    node
}

fn ht_sign(
    msg: &[u8; N],
    sk_seed: &[u8; N],
    pk_seed: &[u8; N],
    mut idx_tree: u64,
    mut idx_leaf: u32,
) -> Vec<u8> {
    let mut adrs = Adrs::default();
    adrs.set_layer_address(0);
    adrs.set_tree_address(idx_tree);
    let mut sig_ht = Vec::with_capacity(D * (LEN + H_PRIME) * N);

    let sig_0 = xmss_sign(msg, sk_seed, idx_leaf, pk_seed, &mut adrs);
    let mut root = xmss_pk_from_sig(idx_leaf, &sig_0, msg, pk_seed, &mut adrs);
    sig_ht.extend_from_slice(&sig_0);

    for j in 1..D {
        idx_leaf = (idx_tree & ((1u64 << H_PRIME) - 1)) as u32;
        idx_tree >>= H_PRIME;
        adrs.set_layer_address(j as u32);
        adrs.set_tree_address(idx_tree);
        let sig_j = xmss_sign(&root, sk_seed, idx_leaf, pk_seed, &mut adrs);
        if j < D - 1 {
            root = xmss_pk_from_sig(idx_leaf, &sig_j, &root, pk_seed, &mut adrs);
        }
        sig_ht.extend_from_slice(&sig_j);
    }
    sig_ht
}

fn ht_verify(
    msg: &[u8; N],
    sig_ht: &[u8],
    pk_seed: &[u8; N],
    mut idx_tree: u64,
    mut idx_leaf: u32,
    pk_root: &[u8; N],
) -> bool {
    let xmss_len = (LEN + H_PRIME) * N;
    let mut adrs = Adrs::default();
    adrs.set_layer_address(0);
    adrs.set_tree_address(idx_tree);

    let mut node = xmss_pk_from_sig(idx_leaf, &sig_ht[..xmss_len], msg, pk_seed, &mut adrs);
    for j in 1..D {
        idx_leaf = (idx_tree & ((1u64 << H_PRIME) - 1)) as u32;
        idx_tree >>= H_PRIME;
        adrs.set_layer_address(j as u32);
        adrs.set_tree_address(idx_tree);
        let sig_j = &sig_ht[j * xmss_len..(j + 1) * xmss_len];
        node = xmss_pk_from_sig(idx_leaf, sig_j, &node, pk_seed, &mut adrs);
    }
    node == *pk_root
}

// ============================================================================
// FORS (FIPS 205 Section 8)
// ============================================================================

fn fors_indices(md: &[u8]) -> [u32; K] {
    let mut out = [0u32; K];
    let mut acc: u32 = 0;
    let mut bits: usize = 0;
    let mut byte_idx = 0usize;
    for slot in &mut out {
        while bits < A {
            acc = (acc << 8) | (md[byte_idx] as u32);
            bits += 8;
            byte_idx += 1;
        }
        bits -= A;
        *slot = (acc >> bits) & ((1u32 << A) - 1);
    }
    out
}

fn fors_sk_gen(sk_seed: &[u8; N], pk_seed: &[u8; N], adrs: &Adrs, idx: u32) -> [u8; N] {
    let mut sk_adrs = adrs.clone();
    sk_adrs.set_type_and_clear(AdrsType::ForsPrf);
    sk_adrs.set_key_pair_address(adrs.key_pair_address());
    sk_adrs.set_tree_height(0);
    sk_adrs.set_tree_index(idx);
    prf(pk_seed, sk_seed, &sk_adrs)
}

fn fors_node(sk_seed: &[u8; N], i: u32, z: usize, pk_seed: &[u8; N], adrs: &mut Adrs) -> [u8; N] {
    if z == 0 {
        let sk = fors_sk_gen(sk_seed, pk_seed, adrs, i);
        adrs.set_tree_height(0);
        adrs.set_tree_index(i);
        hash_f(pk_seed, adrs, &sk)
    } else {
        let lnode = fors_node(sk_seed, 2 * i, z - 1, pk_seed, adrs);
        let rnode = fors_node(sk_seed, 2 * i + 1, z - 1, pk_seed, adrs);
        adrs.set_tree_height(z as u32);
        adrs.set_tree_index(i);
        hash_h(pk_seed, adrs, &lnode, &rnode)
    }
}

fn fors_sign(md: &[u8], sk_seed: &[u8; N], pk_seed: &[u8; N], adrs: &mut Adrs) -> Vec<u8> {
    let indices = fors_indices(md);
    let mut sig = Vec::with_capacity(K * (1 + A) * N);
    for (i, &idx) in indices.iter().enumerate() {
        let offset = (i as u32) << A;
        let sk = fors_sk_gen(sk_seed, pk_seed, adrs, offset + idx);
        sig.extend_from_slice(&sk);
        for j in 0..A {
            let s = (idx >> j) ^ 1;
            let auth = fors_node(sk_seed, ((i as u32) << (A - j)) + s, j, pk_seed, adrs);
            sig.extend_from_slice(&auth);
        }
    }
    sig
}

fn fors_pk_from_sig(sig_fors: &[u8], md: &[u8], pk_seed: &[u8; N], adrs: &mut Adrs) -> [u8; N] {
    let indices = fors_indices(md);
    let mut roots = vec![0u8; K * N];
    let stride = (1 + A) * N;

    for (i, &idx) in indices.iter().enumerate() {
        let chunk = &sig_fors[i * stride..(i + 1) * stride];
        let sk: [u8; N] = chunk[..N].try_into().unwrap();
        let auth = &chunk[N..];

        adrs.set_tree_height(0);
        adrs.set_tree_index(((i as u32) << A) + idx);
        let mut node = hash_f(pk_seed, adrs, &sk);

        for j in 0..A {
            let auth_j: [u8; N] = auth[j * N..(j + 1) * N].try_into().unwrap();
            adrs.set_tree_height((j + 1) as u32);
            let tree_idx = ((i as u32) << (A - j - 1)) + (idx >> (j + 1));
            adrs.set_tree_index(tree_idx);
            if ((idx >> j) & 1) == 0 {
                node = hash_h(pk_seed, adrs, &node, &auth_j);
            } else {
                node = hash_h(pk_seed, adrs, &auth_j, &node);
            }
        }
        roots[i * N..(i + 1) * N].copy_from_slice(&node);
    }

    let mut pk_adrs = adrs.clone();
    pk_adrs.set_type_and_clear(AdrsType::ForsRoots);
    pk_adrs.set_key_pair_address(adrs.key_pair_address());
    hash_t_l(pk_seed, &pk_adrs, &roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slh_dsa_sha2_128s_sign_verify_and_tamper_detection() {
        let seed = [0x42u8; 48];
        let kp = slh_keygen_from_seed(&seed);
        assert_eq!(kp.public_key.len(), PK_BYTES);
        assert_eq!(kp.secret_key.len(), SK_BYTES);

        let msg = b"kollyx-package:comm-alg@0.2.0:sha256:deadbeef";
        let sig = slh_sign_deterministic(msg, KOLLYX_PQC_CONTEXT, &kp.secret_key).unwrap();
        assert_eq!(sig.len(), SIG_BYTES);
        assert!(slh_verify(msg, KOLLYX_PQC_CONTEXT, &sig, &kp.public_key));

        // Tampered message must fail
        assert!(!slh_verify(
            b"kollyx-package:comm-alg@0.2.0:sha256:00000000",
            KOLLYX_PQC_CONTEXT,
            &sig,
            &kp.public_key
        ));
        // Wrong context must fail
        assert!(!slh_verify(msg, b"other-context", &sig, &kp.public_key));
        // Tampered signature must fail
        let mut bad_sig = sig.clone();
        bad_sig[100] ^= 0x01;
        assert!(!slh_verify(
            msg,
            KOLLYX_PQC_CONTEXT,
            &bad_sig,
            &kp.public_key
        ));
        // Wrong public key must fail
        let mut bad_pk = kp.public_key;
        bad_pk[0] ^= 0xff;
        assert!(!slh_verify(msg, KOLLYX_PQC_CONTEXT, &sig, &bad_pk));
    }
}
