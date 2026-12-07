use std::collections::{BTreeMap, HashMap, VecDeque};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use klx_analyze::DocumentIndex;
use klx_eval::{BuildPlan, PackageKind, TargetIr};
use klx_resolve::{
    CT_BYTES, DK_BYTES, EK_BYTES, HashAlgorithm, KOLLYX_PQC_CONTEXT, MlKemKeyPair, PK_BYTES,
    ResolutionReport, SK_BYTES, SlhDsaKeyPair, blake3_bytes, blake3_hex, bytes_to_hex,
    hex_to_bytes, ml_kem_decaps, ml_kem_encaps, ml_kem_keygen, open_blake3_aead, seal_blake3_aead,
    sha256_bytes, sha256_hex, slh_keygen, slh_sign, slh_verify,
};
use klx_syntax::{Diagnostic, Span};

use crate::bundle::{build_ustar_archive, compress_gzip, crc32_ieee};
use crate::docgen::generate_package_docs_markdown;
use crate::vlypkg::{encode_vlypkg_container, has_vlypkg_magic, read_and_verify_stream};

pub const DEFAULT_REMOTE_REGISTRY: &str = "https://api.vellyum.com/packages";

#[derive(Debug, Clone)]
pub enum KpmRegistry {
    LocalDir(PathBuf),
    RemoteHttp(String),
}

impl KpmRegistry {
    pub fn parse(raw: Option<&str>, base_dir: &Path) -> Self {
        match raw {
            Some(s) if s.starts_with("http://") || s.starts_with("https://") => {
                Self::RemoteHttp(s.trim_end_matches('/').to_string())
            }
            Some(s) if s.eq_ignore_ascii_case("local") => default_local_registry(base_dir),
            Some(s)
                if !s.contains('\\')
                    && !s.starts_with('.')
                    && !s.starts_with('/')
                    && s.contains('.') =>
            {
                Self::RemoteHttp(format!("https://{}", s.trim_end_matches('/')))
            }
            Some(s) => Self::LocalDir(PathBuf::from(s)),
            None => default_registry(base_dir),
        }
    }

    pub fn display(&self) -> String {
        match self {
            Self::LocalDir(p) => p.display().to_string(),
            Self::RemoteHttp(u) => u.clone(),
        }
    }
}

fn sanitize_env_path(raw: &std::ffi::OsStr) -> Option<PathBuf> {
    let s = raw.to_string_lossy();
    if s.trim().is_empty() || s.contains('\0') {
        return None;
    }
    let p = Path::new(raw);
    if !p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    let mut existing = p;
    let mut tail = Vec::new();
    while !existing.exists() {
        let name = existing.file_name()?;
        tail.push(name.to_os_string());
        existing = existing.parent()?;
    }
    let mut resolved = fs::canonicalize(existing).ok()?;
    let canon_base = resolved.clone();
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    if !resolved.starts_with(&canon_base) {
        return None;
    }
    Some(resolved)
}

fn create_dir_all_sanitized(dir: &Path) -> Result<PathBuf, Diagnostic> {
    if dir
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(Diagnostic::error(
            "E0971",
            dir.to_string_lossy(),
            Span::NONE,
            format!("refusing path with `..` traversal: `{}`", dir.display()),
        ));
    }
    let mut existing = dir;
    let mut tail = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }
    let canon_base =
        fs::canonicalize(existing).map_err(|e| Diagnostic::file_error("E0971", dir, &e))?;
    let mut safe_dir = canon_base.clone();
    for part in tail.into_iter().rev() {
        safe_dir.push(part);
    }
    if !safe_dir.starts_with(&canon_base) {
        return Err(Diagnostic::error(
            "E0971",
            dir.to_string_lossy(),
            Span::NONE,
            format!("refusing escaping directory: `{}`", dir.display()),
        ));
    }
    fs::create_dir_all(&safe_dir).map_err(|e| Diagnostic::file_error("E0971", &safe_dir, &e))?;
    Ok(safe_dir)
}

pub fn default_registry(_base_dir: &Path) -> KpmRegistry {
    if let Ok(custom) = env::var("KOLLYX_REGISTRY") {
        if custom.starts_with("http://") || custom.starts_with("https://") {
            return KpmRegistry::RemoteHttp(custom.trim_end_matches('/').to_string());
        }
        if let Some(clean) = sanitize_env_path(std::ffi::OsStr::new(&custom)) {
            return KpmRegistry::LocalDir(clean);
        }
    }
    KpmRegistry::RemoteHttp(DEFAULT_REMOTE_REGISTRY.to_string())
}

pub fn default_pqc_key_dir(base_dir: &Path) -> PathBuf {
    let home = env::var_os("USERPROFILE")
        .and_then(|v| sanitize_env_path(&v))
        .or_else(|| env::var_os("HOME").and_then(|v| sanitize_env_path(&v)))
        .unwrap_or_else(|| base_dir.to_path_buf());
    home.join(".kollyx").join("keys")
}

pub fn generate_and_save_pqc_keypair(
    dir: &Path,
) -> Result<(SlhDsaKeyPair, PathBuf, PathBuf), Diagnostic> {
    let safe_dir = create_dir_all_sanitized(dir)?;
    let kp = slh_keygen();
    let pub_path = safe_dir.join("slh-dsa-128s.pub");
    let sec_path = safe_dir.join("slh-dsa-128s.key");
    fs::write(&pub_path, format!("{}\n", kp.public_key_hex()))
        .map_err(|e| Diagnostic::file_error("E0971", &pub_path, &e))?;
    fs::write(&sec_path, format!("{}\n", kp.secret_key_hex()))
        .map_err(|e| Diagnostic::file_error("E0971", &sec_path, &e))?;
    Ok((kp, pub_path, sec_path))
}

pub fn generate_and_save_ml_kem_keypair(
    dir: &Path,
) -> Result<(MlKemKeyPair, PathBuf, PathBuf), Diagnostic> {
    let safe_dir = create_dir_all_sanitized(dir)?;
    let kp = ml_kem_keygen();
    let pub_path = safe_dir.join("ml-kem-768.pub");
    let sec_path = safe_dir.join("ml-kem-768.key");
    fs::write(&pub_path, format!("{}\n", kp.encapsulation_key_hex()))
        .map_err(|e| Diagnostic::file_error("E0971", &pub_path, &e))?;
    fs::write(&sec_path, format!("{}\n", kp.decapsulation_key_hex()))
        .map_err(|e| Diagnostic::file_error("E0971", &sec_path, &e))?;
    Ok((kp, pub_path, sec_path))
}

pub fn load_ml_kem_public_key(path: &Path) -> Result<[u8; EK_BYTES], Diagnostic> {
    let raw = fs::read_to_string(path).map_err(|e| Diagnostic::file_error("E0984", path, &e))?;
    let bytes = hex_to_bytes(&raw).map_err(|e| {
        Diagnostic::error(
            "E0984",
            "kollyx ml-kem",
            Span::NONE,
            format!("invalid ML-KEM public key `{}`: {}", path.display(), e),
        )
    })?;
    bytes.try_into().map_err(|v: Vec<u8>| {
        Diagnostic::error(
            "E0984",
            "kollyx ml-kem",
            Span::NONE,
            format!(
                "invalid ML-KEM-768 public key length in `{}` (expected {} bytes, got {})",
                path.display(),
                EK_BYTES,
                v.len()
            ),
        )
    })
}

pub fn load_ml_kem_secret_key(path: &Path) -> Result<[u8; DK_BYTES], Diagnostic> {
    let raw = fs::read_to_string(path).map_err(|e| Diagnostic::file_error("E0984", path, &e))?;
    let bytes = hex_to_bytes(&raw).map_err(|e| {
        Diagnostic::error(
            "E0984",
            "kollyx ml-kem",
            Span::NONE,
            format!("invalid ML-KEM secret key `{}`: {}", path.display(), e),
        )
    })?;
    bytes.try_into().map_err(|v: Vec<u8>| {
        Diagnostic::error(
            "E0984",
            "kollyx ml-kem",
            Span::NONE,
            format!(
                "invalid ML-KEM-768 secret key length in `{}` (expected {} bytes, got {})",
                path.display(),
                DK_BYTES,
                v.len()
            ),
        )
    })
}

pub fn encrypt_package_for_recipients(
    pkg_bytes: &[u8],
    recipients: &[[u8; EK_BYTES]],
) -> Result<(Vec<u8>, Vec<KemRecipientSlot>), Diagnostic> {
    if recipients.is_empty() {
        return Err(Diagnostic::error(
            "E0984",
            "kollyx ml-kem",
            Span::NONE,
            "no recipient ML-KEM public keys provided",
        ));
    }
    // Derive random 32-byte CEK via ml_kem_encaps on first recipient + hash
    let (_, seed_ss) = ml_kem_encaps(&recipients[0])
        .map_err(|e| Diagnostic::error("E0984", "kollyx ml-kem", Span::NONE, e))?;
    let cek = blake3_bytes(&seed_ss);
    let sealed = seal_blake3_aead(&cek, pkg_bytes);

    let mut out = Vec::with_capacity(8 + sealed.len());
    out.extend_from_slice(b"KLXENC1\0");
    out.extend_from_slice(&sealed);

    let mut slots = Vec::with_capacity(recipients.len());
    for ek in recipients {
        let (ct, ss) = ml_kem_encaps(ek)
            .map_err(|e| Diagnostic::error("E0984", "kollyx ml-kem", Span::NONE, e))?;
        let mut wrapped = [0u8; 32];
        for i in 0..32 {
            wrapped[i] = cek[i] ^ ss[i];
        }
        let key_id = bytes_to_hex(&blake3_bytes(ek)[..8]);
        slots.push(KemRecipientSlot {
            key_id,
            kem_ct_hex: bytes_to_hex(&ct),
            wrapped_cek_hex: bytes_to_hex(&wrapped),
        });
    }

    Ok((out, slots))
}

pub fn decrypt_package_with_kem_key(
    encrypted_pkg: &[u8],
    slots: &[KemRecipientSlot],
    dk: &[u8; DK_BYTES],
) -> Result<Vec<u8>, Diagnostic> {
    let sealed = encrypted_pkg.strip_prefix(b"KLXENC1\0").ok_or_else(|| {
        Diagnostic::error(
            "E0984",
            "kollyx install",
            Span::NONE,
            "missing `KLXENC1` encrypted package header",
        )
    })?;
    let ek_slice = &dk[384 * 3..768 * 3 + 32];
    let my_key_id = bytes_to_hex(&blake3_bytes(ek_slice)[..8]);

    let slot = slots
        .iter()
        .find(|s| s.key_id == my_key_id)
        .ok_or_else(|| {
            Diagnostic::error(
                "E0984",
                "kollyx install",
                Span::NONE,
                format!(
                    "no ML-KEM-768 recipient slot matches local key `{}`",
                    my_key_id
                ),
            )
            .with_hint("pass `--kem-key <path/to/ml-kem-768.key>` for an authorized team member")
        })?;

    let ct_vec = hex_to_bytes(&slot.kem_ct_hex)
        .map_err(|e| Diagnostic::error("E0984", "kollyx install", Span::NONE, e))?;
    let ct: [u8; CT_BYTES] = ct_vec.try_into().map_err(|_| {
        Diagnostic::error(
            "E0984",
            "kollyx install",
            Span::NONE,
            "invalid ML-KEM-768 ciphertext length",
        )
    })?;
    let wrapped_vec = hex_to_bytes(&slot.wrapped_cek_hex)
        .map_err(|e| Diagnostic::error("E0984", "kollyx install", Span::NONE, e))?;
    let wrapped: [u8; 32] = wrapped_vec.try_into().map_err(|_| {
        Diagnostic::error(
            "E0984",
            "kollyx install",
            Span::NONE,
            "invalid wrapped CEK length",
        )
    })?;

    let ss = ml_kem_decaps(dk, &ct);
    let mut cek = [0u8; 32];
    for i in 0..32 {
        cek[i] = wrapped[i] ^ ss[i];
    }
    open_blake3_aead(&cek, sealed).map_err(|e| {
        Diagnostic::error(
            "E0984",
            "kollyx install",
            Span::NONE,
            format!("ML-KEM decryption failed: {}", e),
        )
    })
}

pub fn default_trust_store_path(base_dir: &Path) -> PathBuf {
    if let Ok(custom) = env::var("KOLLYX_TRUST_STORE")
        && let Some(clean) = sanitize_env_path(std::ffi::OsStr::new(&custom))
    {
        return clean;
    }
    let home = env::var_os("USERPROFILE")
        .and_then(|v| sanitize_env_path(&v))
        .or_else(|| env::var_os("HOME").and_then(|v| sanitize_env_path(&v)))
        .unwrap_or_else(|| base_dir.to_path_buf());
    home.join(".kollyx").join("trusted_keys.toml")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedKeyEntry {
    pub subject: String,
    pub key_id: String,
    pub pubkey_hex: String,
    pub mode: String, // "pinned" | "tofu"
}

#[derive(Debug, Clone, Default)]
pub struct TrustStore {
    pub entries: BTreeMap<String, TrustedKeyEntry>,
}

pub fn load_trust_store(path: &Path) -> TrustStore {
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return TrustStore::default();
    }
    let Ok(canon) = fs::canonicalize(path) else {
        return TrustStore::default();
    };
    let Ok(raw) = fs::read_to_string(&canon) else {
        return TrustStore::default();
    };
    let mut store = TrustStore::default();
    let mut cur_subject = String::new();
    let mut cur_key_id = String::new();
    let mut cur_pk = String::new();
    let mut cur_mode = String::from("pinned");

    for line in raw.lines() {
        let t = line.trim();
        if t == "[[trusted]]" {
            if !cur_subject.is_empty() && !cur_pk.is_empty() {
                store.entries.insert(
                    cur_subject.clone(),
                    TrustedKeyEntry {
                        subject: cur_subject.clone(),
                        key_id: cur_key_id.clone(),
                        pubkey_hex: cur_pk.clone(),
                        mode: cur_mode.clone(),
                    },
                );
            }
            cur_subject.clear();
            cur_key_id.clear();
            cur_pk.clear();
            cur_mode = "pinned".to_string();
        } else if let Some(v) = extract_toml_str(t, "subject") {
            cur_subject = v;
        } else if let Some(v) = extract_toml_str(t, "key_id") {
            cur_key_id = v;
        } else if let Some(v) = extract_toml_str(t, "pubkey") {
            cur_pk = v;
        } else if let Some(v) = extract_toml_str(t, "mode") {
            cur_mode = v;
        }
    }
    if !cur_subject.is_empty() && !cur_pk.is_empty() {
        store.entries.insert(
            cur_subject.clone(),
            TrustedKeyEntry {
                subject: cur_subject,
                key_id: cur_key_id,
                pubkey_hex: cur_pk,
                mode: cur_mode,
            },
        );
    }
    store
}

pub fn save_trust_store(path: &Path, store: &TrustStore) -> Result<(), Diagnostic> {
    if let Some(parent) = path.parent() {
        let _ = create_dir_all_sanitized(parent)?;
    }
    let mut out = String::from("# Kollyx PQC Trust Store (SLH-DSA public keys)\nversion = 1\n\n");
    for e in store.entries.values() {
        out.push_str("[[trusted]]\n");
        out.push_str(&format!("subject = \"{}\"\n", e.subject));
        out.push_str(&format!("key_id = \"{}\"\n", e.key_id));
        out.push_str(&format!("pubkey = \"{}\"\n", e.pubkey_hex));
        out.push_str(&format!("mode = \"{}\"\n\n", e.mode));
    }
    fs::write(path, out.as_bytes()).map_err(|e| Diagnostic::file_error("E0971", path, &e))
}

pub fn pin_trusted_key(
    path: &Path,
    subject: &str,
    pubkey_hex_or_file: &str,
    mode: &str,
) -> Result<TrustedKeyEntry, Diagnostic> {
    let raw_hex = if Path::new(pubkey_hex_or_file).exists() {
        fs::read_to_string(pubkey_hex_or_file)
            .map_err(|e| Diagnostic::file_error("E0985", Path::new(pubkey_hex_or_file), &e))?
    } else {
        pubkey_hex_or_file.to_string()
    };
    let pk_bytes = hex_to_bytes(&raw_hex).map_err(|e| {
        Diagnostic::error(
            "E0985",
            "kollyx trust",
            Span::NONE,
            format!("invalid SLH-DSA public key: {}", e),
        )
    })?;
    let pk_arr: [u8; PK_BYTES] = pk_bytes.try_into().map_err(|v: Vec<u8>| {
        Diagnostic::error(
            "E0985",
            "kollyx trust",
            Span::NONE,
            format!(
                "invalid SLH-DSA public key length (expected {} bytes, got {})",
                PK_BYTES,
                v.len()
            ),
        )
    })?;
    let clean_hex = bytes_to_hex(&pk_arr);
    let key_id = bytes_to_hex(&blake3_bytes(&pk_arr)[..8]);
    let entry = TrustedKeyEntry {
        subject: subject.trim().to_string(),
        key_id,
        pubkey_hex: clean_hex,
        mode: mode.to_string(),
    };
    let mut store = load_trust_store(path);
    store.entries.insert(entry.subject.clone(), entry.clone());
    save_trust_store(path, &store)?;
    Ok(entry)
}

pub fn remove_trusted_key(path: &Path, subject: &str) -> Result<bool, Diagnostic> {
    let mut store = load_trust_store(path);
    let removed = store.entries.remove(subject).is_some();
    if removed {
        save_trust_store(path, &store)?;
    }
    Ok(removed)
}

/// Enforces `TrustStore` pinning + TOFU (Trust On First Use) + `--require-pqc` policy.
pub fn enforce_trust_store(
    store: &mut TrustStore,
    store_path: &Path,
    entry: &KpmEntry,
    require_pqc: bool,
    tofu: bool,
) -> Result<(bool, Option<String>), String> {
    let verified_key_id = verify_kpm_entry_pqc(entry)?;
    match (verified_key_id, entry.pqc_pubkey.as_deref()) {
        (Some(kid), Some(pk_hex)) => {
            if let Some(pinned) = store.entries.get(&entry.name) {
                if pinned.pubkey_hex != pk_hex {
                    return Err(format!(
                        "TRUST STORE MISMATCH for `{}`: mirror served SLH-DSA key `{}` ({}), but `{}` is pinned to `{}`",
                        entry.name, kid, pk_hex, pinned.mode, pinned.key_id
                    ));
                }
            } else if tofu {
                store.entries.insert(
                    entry.name.clone(),
                    TrustedKeyEntry {
                        subject: entry.name.clone(),
                        key_id: kid.clone(),
                        pubkey_hex: pk_hex.to_string(),
                        mode: "tofu".to_string(),
                    },
                );
                let _ = save_trust_store(store_path, store);
            } else {
                return Err(format!(
                    "TRUST STORE UNPINNED for `{}`: SLH-DSA key `{}` is not pinned in trust store (rejected under `--no-tofu`)",
                    entry.name, kid
                ));
            }
            Ok((true, Some(kid)))
        }
        _ => {
            if require_pqc {
                return Err(format!(
                    "`{}@{}` is unsigned (rejected under `--require-pqc`)",
                    entry.name, entry.version
                ));
            }
            if let Some(pinned) = store.entries.get(&entry.name) {
                return Err(format!(
                    "TRUST STORE DOWNGRADE REJECTED for `{}`: expected SLH-DSA signature from pinned key `{}`, got unsigned package",
                    entry.name, pinned.key_id
                ));
            }
            Ok((false, None))
        }
    }
}

pub fn load_pqc_secret_key(path: &Path) -> Result<[u8; SK_BYTES], Diagnostic> {
    let raw = fs::read_to_string(path).map_err(|e| Diagnostic::file_error("E0978", path, &e))?;
    let bytes = hex_to_bytes(&raw).map_err(|e| {
        Diagnostic::error(
            "E0978",
            "kollyx pqc",
            Span::NONE,
            format!("invalid SLH-DSA secret key `{}`: {}", path.display(), e),
        )
    })?;
    bytes.try_into().map_err(|v: Vec<u8>| {
        Diagnostic::error(
            "E0978",
            "kollyx pqc",
            Span::NONE,
            format!(
                "invalid SLH-DSA-SHA2-128s secret key length in `{}` (expected {} bytes, got {})",
                path.display(),
                SK_BYTES,
                v.len()
            ),
        )
    })
}

pub fn load_pqc_public_key(path: &Path) -> Result<[u8; PK_BYTES], Diagnostic> {
    let raw = fs::read_to_string(path).map_err(|e| Diagnostic::file_error("E0978", path, &e))?;
    let bytes = hex_to_bytes(&raw).map_err(|e| {
        Diagnostic::error(
            "E0978",
            "kollyx pqc",
            Span::NONE,
            format!("invalid SLH-DSA public key `{}`: {}", path.display(), e),
        )
    })?;
    bytes.try_into().map_err(|v: Vec<u8>| {
        Diagnostic::error(
            "E0978",
            "kollyx pqc",
            Span::NONE,
            format!(
                "invalid SLH-DSA-SHA2-128s public key length in `{}` (expected {} bytes, got {})",
                path.display(),
                PK_BYTES,
                v.len()
            ),
        )
    })
}

pub fn kpm_signing_payload(entry: &KpmEntry) -> Vec<u8> {
    format!(
        "kollyx-kpm-v1|{}|{}|{}|{}|{}",
        entry.name, entry.version, entry.kind, entry.blake3, entry.size_bytes
    )
    .into_bytes()
}

pub fn sign_kpm_entry(entry: &mut KpmEntry, sk: &[u8; SK_BYTES]) -> Result<(), Diagnostic> {
    let payload = kpm_signing_payload(entry);
    let sig = slh_sign(&payload, KOLLYX_PQC_CONTEXT, sk).map_err(|e| {
        Diagnostic::error(
            "E0978",
            "kollyx pqc",
            Span::NONE,
            format!("SLH-DSA sign failed: {}", e),
        )
    })?;
    let pk: [u8; PK_BYTES] = sk[2 * 16..4 * 16].try_into().unwrap();
    entry.pqc_alg = Some("SLH-DSA-SHA2-128s".to_string());
    entry.pqc_pubkey = Some(bytes_to_hex(&pk));
    entry.pqc_sig = Some(bytes_to_hex(&sig));
    Ok(())
}

/// Verifies a KPM entry's post-quantum SLH-DSA-SHA2-128s signature if present.
/// Returns `Ok(Some(key_id))` when signed & valid, `Ok(None)` when unsigned,
/// or `Err(reason)` when signed with an invalid/tampered signature or key.
pub fn verify_kpm_entry_pqc(entry: &KpmEntry) -> Result<Option<String>, String> {
    let (Some(pk_hex), Some(sig_hex)) = (entry.pqc_pubkey.as_deref(), entry.pqc_sig.as_deref())
    else {
        return Ok(None);
    };
    if let Some(alg) = entry.pqc_alg.as_deref()
        && alg != "SLH-DSA-SHA2-128s"
    {
        return Err(format!("unsupported PQC algorithm `{}`", alg));
    }
    let pk_vec = hex_to_bytes(pk_hex).map_err(|e| format!("malformed PQC public key: {}", e))?;
    let pk: [u8; PK_BYTES] = pk_vec
        .try_into()
        .map_err(|_| "invalid PQC public key length".to_string())?;
    let sig = hex_to_bytes(sig_hex).map_err(|e| format!("malformed PQC signature: {}", e))?;
    let payload = kpm_signing_payload(entry);
    if !slh_verify(&payload, KOLLYX_PQC_CONTEXT, &sig, &pk) {
        return Err("PQC SLH-DSA-SHA2-128s signature verification failed".to_string());
    }
    let key_id = bytes_to_hex(&blake3_bytes(&pk)[..8]);
    Ok(Some(key_id))
}

pub fn default_local_registry(base_dir: &Path) -> KpmRegistry {
    KpmRegistry::LocalDir(base_dir.join(".kollyx").join("registry"))
}

/// Builds an ordered failover chain of registries:
/// 1. Primary (`--registry` / `package.registry` / `KOLLYX_REGISTRY` / `https://api.vellyum.com/packages`)
/// 2. Explicit `--mirror` flags + `package.mirrors` + `KOLLYX_MIRRORS` env var
/// 3. Project-local `.kollyx/registry` cache as final offline fallback
pub fn build_registry_chain(
    primary: Option<&str>,
    extra_mirrors: &[String],
    base_dir: &Path,
) -> Vec<KpmRegistry> {
    let mut chain = Vec::new();
    let mut seen = Vec::new();

    let mut push_unique = |reg: KpmRegistry| {
        let key = reg.display();
        if !seen.contains(&key) {
            seen.push(key);
            chain.push(reg);
        }
    };

    push_unique(KpmRegistry::parse(primary, base_dir));
    for m in extra_mirrors {
        if !m.trim().is_empty() {
            push_unique(KpmRegistry::parse(Some(m.trim()), base_dir));
        }
    }
    if let Ok(env_mirrors) = env::var("KOLLYX_MIRRORS") {
        for part in env_mirrors.split([',', ';']) {
            let t = part.trim();
            if t.starts_with("http://") || t.starts_with("https://") {
                push_unique(KpmRegistry::parse(Some(t), base_dir));
            } else if !t.is_empty()
                && let Some(clean) = sanitize_env_path(std::ffi::OsStr::new(t))
            {
                push_unique(KpmRegistry::LocalDir(clean));
            }
        }
    }
    push_unique(default_local_registry(base_dir));
    chain
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KemRecipientSlot {
    pub key_id: String,
    pub kem_ct_hex: String,
    pub wrapped_cek_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KpmEntry {
    pub name: String,
    pub version: String,
    pub kind: String, // "package" | "paper"
    pub title: String,
    pub description: String,
    pub authors: Vec<String>,
    pub license: String,
    pub homepage: Option<String>,
    pub keywords: Vec<String>,
    pub blake3: String,
    pub sha256: Option<String>,
    pub size_bytes: usize,
    pub formal_coverage_pct: usize,
    pub cas_passed: usize,
    pub cas_total: usize,
    pub dependencies: BTreeMap<String, String>,
    /// Standalone-importable slices (`slice_name -> [files...]`) generated in `kpm.json`.
    pub slices: BTreeMap<String, Vec<String>>,
    pub yanked: bool,
    pub yank_reason: Option<String>,
    pub yank_pqc_sig: Option<String>,
    /// `withdrawn` (default for a yank) or `security`. A withdrawn version still installs
    /// when it is pinned (lockfile or exact version with a known checksum); a security
    /// block never installs.
    pub yank_kind: Option<String>,
    /// Registry malware-scan status (`pending`, `clean`, `suspicious`, `failed`), if known.
    pub security_status: Option<String>,
    /// Set by the registry when it refuses to serve this version, with the reason.
    pub blocked_reason: Option<String>,
    pub encrypted: bool,
    pub kem_alg: Option<String>,
    pub kem_recipients: Vec<KemRecipientSlot>,
    pub pqc_alg: Option<String>,
    pub pqc_pubkey: Option<String>,
    pub pqc_sig: Option<String>,
}

/// Source location referenced by a registry [`SecurityAdvisory`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityAdvisoryLocation {
    pub path: String,
    pub version: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

/// Vulnerability advisory entry returned by `/v1/packages/<name>/advisories`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityAdvisory {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub cve_ids: Vec<String>,
    pub severity: String,
    pub affected_versions: Option<String>,
    pub patched_version: Option<String>,
    pub locations: Vec<SecurityAdvisoryLocation>,
    pub is_private: bool,
}

#[derive(Debug, Clone)]
pub struct YankOptions {
    pub registry: KpmRegistry,
    pub mirrors: Vec<KpmRegistry>,
    pub reason: String,
    pub signing_key: Option<[u8; SK_BYTES]>,
    pub token: Option<String>,
    pub undo: bool,
}

#[derive(Debug, Clone)]
pub struct YankReport {
    pub name: String,
    pub version: String,
    pub yanked: bool,
    pub reason: String,
    pub pqc_signed: bool,
    pub registry_display: String,
    pub mirror_results: Vec<(String, Result<(), String>)>,
}

#[derive(Debug, Clone)]
pub struct PublishOptions {
    pub kind_override: Option<PackageKind>,
    pub registry: KpmRegistry,
    pub mirrors: Vec<KpmRegistry>,
    pub token: Option<String>,
    pub signing_key: Option<[u8; SK_BYTES]>,
    pub encrypt_for: Vec<[u8; EK_BYTES]>,
    pub hash_alg: HashAlgorithm,
    pub dry_run: bool,
}

#[derive(Debug, Clone)]
pub struct PublishReport {
    pub entry: KpmEntry,
    pub archive_path: PathBuf,
    pub registry_display: String,
    pub mirror_results: Vec<(String, Result<(), String>)>,
    pub files_included: Vec<String>,
    pub dry_run: bool,
}

#[derive(Debug, Clone)]
pub struct InstallReport {
    pub name: String,
    pub version: String,
    pub requested_req: Option<String>,
    pub kind: String,
    pub blake3: String,
    pub pqc_verified: bool,
    pub pqc_key_id: Option<String>,
    pub registry_used: String,
    pub install_dir: PathBuf,
    pub files_extracted: usize,
    pub dependencies: Vec<String>,
    /// Yank and security notices for this package, printed by `install`/`add`.
    pub warnings: Vec<InstallWarning>,
}

/// A notice raised while installing a package: never an error by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallWarning {
    /// `true` for a security notice (shown highlighted), `false` for a yank notice.
    pub security: bool,
    pub message: String,
    /// The package's Verification > Security page, when the registry has a web UI.
    pub link: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SyncReport {
    pub from_registry: String,
    pub dest_dir: PathBuf,
    pub synced_count: usize,
    pub skipped_count: usize,
    pub synced_items: Vec<String>,
}

/// Builds a `.vlypkg` archive (USTAR + GZIP) from the project and publishes it to a local or HTTP KPM registry.
pub fn publish_project(
    klx_file: &Path,
    plan: &BuildPlan,
    index: &DocumentIndex,
    _resolution: &ResolutionReport,
    base_dir: &Path,
    opts: &PublishOptions,
) -> Result<PublishReport, Diagnostic> {
    let first_paper = plan.targets.iter().find_map(|t| match t {
        TargetIr::Paper(p) => Some(p),
        _ => None,
    });

    let (name, version, default_kind, description, mut authors, license, homepage, keywords) =
        if let Some(pkg) = &plan.package {
            (
                pkg.name.clone(),
                pkg.version.clone(),
                pkg.kind,
                pkg.description.clone(),
                pkg.authors.clone(),
                pkg.license.clone(),
                pkg.homepage.clone(),
                pkg.keywords.clone(),
            )
        } else if let Some(paper) = first_paper {
            (
                sanitize_pkg_name(&paper.name),
                "0.1.0".to_string(),
                PackageKind::Package,
                paper.title.clone(),
                paper.authors.clone(),
                "MIT".to_string(),
                None,
                Vec::new(),
            )
        } else {
            let fallback_name = klx_file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("kollyx-pkg")
                .to_string();
            (
                sanitize_pkg_name(&fallback_name),
                "0.1.0".to_string(),
                PackageKind::Package,
                "Kollyx reusable package".to_string(),
                vec!["Kollyx Author".to_string()],
                "MIT".to_string(),
                None,
                Vec::new(),
            )
        };

    if authors.is_empty()
        && let Some(paper) = first_paper
    {
        authors = paper.authors.clone();
    }

    let kind = opts.kind_override.unwrap_or(default_kind);
    let title = first_paper
        .map(|p| p.title.clone())
        .unwrap_or_else(|| name.clone());

    // Collect payload files for `.vlypkg`
    let mut payload: Vec<(String, Vec<u8>)> = Vec::new();

    if let Ok(klx_bytes) = fs::read(klx_file) {
        payload.push(("kollyx.klx".to_string(), klx_bytes));
    }
    for extra in ["README.md", "CHANGELOG.md", "LICENSE"] {
        let p = base_dir.join(extra);
        if let Ok(b) = fs::read(&p) {
            payload.push((extra.to_string(), b));
        }
    }
    if let Ok(Some(toml_manifest)) = crate::depman::DependencyManifest::load(base_dir) {
        if let Ok(raw_toml) = fs::read(base_dir.join(crate::depman::MANIFEST_FILE)) {
            payload.push((crate::depman::MANIFEST_FILE.to_string(), raw_toml));
        }
        for (field_name, rel_opt, fallback_name) in [
            (
                "package.readme",
                toml_manifest.readme.as_deref(),
                "README.md",
            ),
            (
                "package.changelog",
                toml_manifest.changelog.as_deref(),
                "CHANGELOG.md",
            ),
        ] {
            if let Some(doc_rel) = rel_opt {
                let doc_path =
                    klx_syntax::resolve_contained_path(base_dir, doc_rel).map_err(|e| {
                        Diagnostic::error(
                            "E0992",
                            "vellyum.toml",
                            Span::NONE,
                            format!("invalid `{}` path `{}`: {}", field_name, doc_rel, e),
                        )
                    })?;
                let doc_bytes = fs::read(&doc_path).map_err(|e| {
                    Diagnostic::error(
                        "E0992",
                        "vellyum.toml",
                        Span::NONE,
                        format!("could not read `{}` `{}`: {}", field_name, doc_rel, e),
                    )
                })?;
                let norm = doc_rel.replace('\\', "/");
                if !payload.iter().any(|(p, _)| p == &norm) {
                    payload.push((norm, doc_bytes.clone()));
                }
                if !payload.iter().any(|(p, _)| p == fallback_name) {
                    payload.push((fallback_name.to_string(), doc_bytes));
                }
            }
        }
    }

    // Include `shared/*.klx`
    let shared_dir = base_dir.join("shared");
    if let Ok(entries) = fs::read_dir(&shared_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|ext| ext == "klx")
                && let (Some(fname), Ok(bytes)) =
                    (p.file_name().and_then(|n| n.to_str()), fs::read(&p))
            {
                payload.push((format!("shared/{}", fname), bytes));
            }
        }
    }

    // Include `.css` and `.kxs` theme stylesheets from root, `styles/`, `themes/`, and `atlas.styles`.
    for (dir, prefix) in [
        (base_dir.to_path_buf(), String::new()),
        (base_dir.join("styles"), "styles/".to_string()),
        (base_dir.join("themes"), "themes/".to_string()),
    ] {
        if let Ok(entries) = fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                let is_theme = p
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("css") || ext.eq_ignore_ascii_case("kxs")
                    });
                if is_theme
                    && p.is_file()
                    && let (Some(fname), Ok(bytes)) =
                        (p.file_name().and_then(|n| n.to_str()), fs::read(&p))
                {
                    let rel = format!("{prefix}{fname}");
                    if !payload.iter().any(|(existing, _)| existing == &rel) {
                        payload.push((rel, bytes));
                    }
                }
            }
        }
    }
    for target in &plan.targets {
        if let klx_eval::TargetIr::Atlas(atlas) = target {
            for rel in &atlas.styles {
                if !rel.starts_with("http://")
                    && !rel.starts_with("https://")
                    && !rel.starts_with("pkg:")
                    && let Ok(p) = klx_syntax::resolve_contained_path(base_dir, rel)
                    && let Ok(bytes) = fs::read(&p)
                {
                    let norm = rel.replace('\\', "/").trim_start_matches("./").to_string();
                    if !payload.iter().any(|(existing, _)| existing == &norm) {
                        payload.push((norm, bytes));
                    }
                }
            }
        }
    }

    // Include paper inputs if any exist in the package
    if let Some(paper) = first_paper {
        for inp in &paper.inputs {
            if let Ok(p) = klx_syntax::resolve_contained_path(base_dir, inp)
                && let Ok(bytes) = fs::read(&p)
            {
                payload.push((inp.replace('\\', "/"), bytes));
            }
        }
    }

    let mut entry = KpmEntry {
        name: name.clone(),
        version: version.clone(),
        kind: kind.as_str().to_string(),
        title,
        description,
        authors,
        license,
        homepage,
        keywords,
        blake3: String::new(),
        sha256: None,
        size_bytes: 0,
        formal_coverage_pct: index.formal_coverage.coverage_pct,
        cas_passed: index.cas_report.passed_checks(),
        cas_total: index.cas_report.total_checks(),
        dependencies: plan
            .dependencies
            .iter()
            .map(|d| (d.name.clone(), d.version_req.clone()))
            .collect(),
        slices: BTreeMap::new(),
        yanked: false,
        yank_reason: None,
        yank_pqc_sig: None,
        yank_kind: None,
        security_status: None,
        blocked_reason: None,
        encrypted: false,
        kem_alg: None,
        kem_recipients: Vec::new(),
        pqc_alg: None,
        pqc_pubkey: None,
        pqc_sig: None,
    };

    // Auto-generate Rustdoc-style Markdown documentation from `.klx` docstrings and bundle inside `.vlypkg`
    let auto_docs = generate_package_docs_markdown(plan, &name, &payload);
    for (doc_path, doc_bytes) in auto_docs {
        if !payload.iter().any(|(p, _)| p == &doc_path) {
            payload.push((doc_path, doc_bytes));
        }
    }

    // Bundle pre-checked `.kxp` kernel snapshots so consumers can restore without rechecking
    let mut snapshot_index_lines = Vec::new();
    for (proof_path, checked) in &plan.native_proofs {
        if let Some(snap_bytes) = &checked.snapshot {
            let rel = proof_path
                .strip_prefix(base_dir)
                .unwrap_or(proof_path.as_path())
                .to_string_lossy()
                .replace('\\', "/");
            let snap_archive_path = format!("snapshots/{}.snapshot", rel.trim_start_matches("./"));
            let digest = blake3_hex(&blake3_bytes(snap_bytes));
            snapshot_index_lines.push(format!("{rel}\t{snap_archive_path}\t{digest}"));
            if !payload.iter().any(|(p, _)| p == &snap_archive_path) {
                payload.push((snap_archive_path, snap_bytes.clone()));
            }
        }
    }
    if !snapshot_index_lines.is_empty() {
        let index_path = "snapshots/index.tsv".to_string();
        if !payload.iter().any(|(p, _)| p == &index_path) {
            payload.push((index_path, snapshot_index_lines.join("\n").into_bytes()));
        }
    }

    // Generate standalone-importable slices in the `.vlypkg` manifest (`kpm.json` and `vellyum.toml`)
    entry.slices = compute_standalone_slices(&payload);
    if !entry.slices.is_empty() {
        let mut toml_manifest = payload
            .iter()
            .find(|(p, _)| p == "vellyum.toml")
            .and_then(|(_, b)| {
                crate::depman::DependencyManifest::parse(&String::from_utf8_lossy(b)).ok()
            })
            .unwrap_or_default();
        if toml_manifest.name.is_none() {
            toml_manifest.name = Some(name.clone());
        }
        if toml_manifest.version.is_none() {
            toml_manifest.version = Some(version.clone());
        }
        toml_manifest.slices = entry.slices.clone();
        let toml_bytes = toml_manifest.to_toml().into_bytes();
        if let Some((_, existing)) = payload.iter_mut().find(|(p, _)| p == "vellyum.toml") {
            *existing = toml_bytes;
        } else {
            payload.push(("vellyum.toml".to_string(), toml_bytes));
        }
    }

    // Add `kpm.json` manifest as the first entry
    let manifest_json = render_kpm_entry_json(&entry);
    payload.insert(0, ("kpm.json".to_string(), manifest_json.into_bytes()));

    let tar_refs: Vec<(&str, &[u8])> = payload
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let tar_bytes = build_ustar_archive(&tar_refs);
    let mut payload_bytes = compress_gzip(&tar_bytes);

    if !opts.encrypt_for.is_empty() {
        let (enc_bytes, slots) = encrypt_package_for_recipients(&payload_bytes, &opts.encrypt_for)?;
        payload_bytes = enc_bytes;
        entry.encrypted = true;
        entry.kem_alg = Some("ML-KEM-768".to_string());
        entry.kem_recipients = slots;
    }

    let container_manifest = render_kpm_entry_json(&entry);
    let mut pkg_bytes = encode_vlypkg_container(
        container_manifest.as_bytes(),
        &payload_bytes,
        opts.hash_alg,
        entry.encrypted,
        None,
    )
    .map_err(|e| Diagnostic::error("E0970", "kollyx publish", Span::NONE, e.to_string()))?;

    entry.blake3 = blake3_hex(&blake3_bytes(&pkg_bytes));
    if opts.hash_alg == HashAlgorithm::Sha256 {
        entry.sha256 = Some(sha256_hex(&sha256_bytes(&pkg_bytes)));
    }
    entry.size_bytes = pkg_bytes.len();
    if let Some(sk) = &opts.signing_key {
        sign_kpm_entry(&mut entry, sk)?;
        if let Some(sig_hex) = &entry.pqc_sig
            && let Ok(sig_bytes) = hex_to_bytes(sig_hex)
        {
            let signed_manifest = render_kpm_entry_json(&entry);
            pkg_bytes = encode_vlypkg_container(
                signed_manifest.as_bytes(),
                &payload_bytes,
                opts.hash_alg,
                entry.encrypted,
                Some(&sig_bytes),
            )
            .map_err(|e| Diagnostic::error("E0970", "kollyx publish", Span::NONE, e.to_string()))?;
            entry.blake3 = blake3_hex(&blake3_bytes(&pkg_bytes));
            if opts.hash_alg == HashAlgorithm::Sha256 {
                entry.sha256 = Some(sha256_hex(&sha256_bytes(&pkg_bytes)));
            }
            entry.size_bytes = pkg_bytes.len();
            sign_kpm_entry(&mut entry, sk)?;
        }
    }

    let dist_pkg_dir = base_dir.join("dist").join("kpm");
    let _ = fs::create_dir_all(&dist_pkg_dir);
    let local_pkg_path = dist_pkg_dir.join(pkg_flat_archive_filename(&entry.name, &entry.version));
    fs::write(&local_pkg_path, &pkg_bytes)
        .map_err(|e| Diagnostic::file_error("E0970", &local_pkg_path, &e))?;

    let mut mirror_results = Vec::new();
    if !opts.dry_run {
        match &opts.registry {
            KpmRegistry::LocalDir(reg_dir) => {
                store_package_in_local_registry(reg_dir, &entry, &pkg_bytes, &payload)?;
            }
            KpmRegistry::RemoteHttp(base_url) => {
                publish_over_http(base_url, &entry, &pkg_bytes, opts.token.as_deref())?;
            }
        }
        for mirror in &opts.mirrors {
            let res = match mirror {
                KpmRegistry::LocalDir(reg_dir) => {
                    store_package_in_local_registry(reg_dir, &entry, &pkg_bytes, &payload)
                        .map_err(|d| d.message)
                }
                KpmRegistry::RemoteHttp(base_url) => {
                    publish_over_http(base_url, &entry, &pkg_bytes, opts.token.as_deref())
                        .map_err(|d| d.message)
                }
            };
            mirror_results.push((mirror.display(), res));
        }
    }

    let files_included = payload.into_iter().map(|(n, _)| n).collect();
    Ok(PublishReport {
        entry,
        archive_path: local_pkg_path,
        registry_display: opts.registry.display(),
        mirror_results,
        files_included,
        dry_run: opts.dry_run,
    })
}

fn store_package_in_local_registry(
    reg_dir: &Path,
    entry: &KpmEntry,
    pkg_bytes: &[u8],
    payload: &[(String, Vec<u8>)],
) -> Result<(), Diagnostic> {
    let ver_dir = pkg_rel_path(&reg_dir.join("packages"), &entry.name).join(&entry.version);
    fs::create_dir_all(&ver_dir).map_err(|e| Diagnostic::file_error("E0971", &ver_dir, &e))?;

    let archive_dest = ver_dir.join(pkg_archive_filename(&entry.name, &entry.version));
    fs::write(&archive_dest, pkg_bytes)
        .map_err(|e| Diagnostic::file_error("E0971", &archive_dest, &e))?;

    let meta_dest = ver_dir.join("kpm.json");
    fs::write(&meta_dest, render_kpm_entry_json(entry).as_bytes())
        .map_err(|e| Diagnostic::file_error("E0971", &meta_dest, &e))?;

    // If it's a public paper, also publish browsable `paper.html` & `paper.pdf` under `papers/<name>/<version>/`
    if entry.kind == "paper" && !entry.encrypted {
        let paper_dir = reg_dir
            .join("papers")
            .join(&entry.name)
            .join(&entry.version);
        let _ = fs::create_dir_all(&paper_dir);
        for (fname, bytes) in payload {
            if fname == "paper.pdf" || fname == "paper.html" {
                let _ = fs::write(paper_dir.join(fname), bytes);
            }
        }
    }

    // Update `<reg_dir>/index.json`
    let index_path = reg_dir.join("index.json");
    let mut entries = load_local_registry_index(&index_path);
    entries.retain(|e| !(e.name == entry.name && e.version == entry.version));
    entries.push(entry.clone());
    entries.sort_by(|a, b| a.name.cmp(&b.name).then(a.version.cmp(&b.version)));

    let index_json = render_registry_index_json(&entries);
    fs::write(&index_path, index_json.as_bytes())
        .map_err(|e| Diagnostic::file_error("E0971", &index_path, &e))?;

    Ok(())
}

/// Installs a KPM package (or all `dependencies` in `kollyx.klx`) into `.kollyx/packages/<name>/<version>/`.
pub fn install_packages(
    spec: Option<&str>,
    plan: Option<&BuildPlan>,
    registry: &KpmRegistry,
    base_dir: &Path,
) -> Result<Vec<InstallReport>, Diagnostic> {
    install_packages_with_mirrors(spec, plan, std::slice::from_ref(registry), base_dir)
}

/// Installs packages using an ordered failover chain of registries/mirrors, resolving SemVer
/// ranges (`^0.2.0`, `~1.1`, `>=1.0, <2.0`), transitive dependencies, and ML-KEM-768 decryption.
pub fn install_packages_with_mirrors(
    spec: Option<&str>,
    plan: Option<&BuildPlan>,
    registries: &[KpmRegistry],
    base_dir: &Path,
) -> Result<Vec<InstallReport>, Diagnostic> {
    install_packages_with_kem(spec, plan, registries, base_dir, None)
}

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub kem_secret_key: Option<[u8; DK_BYTES]>,
    pub require_pqc: bool,
    pub tofu: bool,
    pub trust_store_path: Option<PathBuf>,
    /// Frozen install (`--locked`): every dependency must already be pinned in `vellyum.lock`,
    /// and nothing may resolve to a different version or digest.
    pub locked: bool,
    /// Optional sparse/partial install filter (`--only logic` or `pkg#logic`).
    pub only: Vec<String>,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            kem_secret_key: None,
            require_pqc: false,
            tofu: true,
            trust_store_path: None,
            locked: false,
            only: Vec::new(),
        }
    }
}

fn select_sparse_files<'a, B: AsRef<[u8]>>(
    extracted: &'a [(String, B)],
    only: &[String],
    pkg_name: &str,
) -> Result<Vec<&'a (String, B)>, Diagnostic> {
    let mut selected: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut matched_any_slice = false;

    for (rel_path, _) in extracted {
        let norm = rel_path.replace('\\', "/");
        let norm = norm.trim_start_matches("./");
        for raw_slice in only {
            let slice = raw_slice.trim().trim_matches('/');
            if slice.is_empty() {
                continue;
            }
            let is_match = norm == slice
                || norm.starts_with(&format!("{slice}/"))
                || norm == format!("{slice}.kxp")
                || norm == format!("{slice}.klx")
                || norm.ends_with(&format!("/{slice}.kxp"))
                || norm.ends_with(&format!("/{slice}.klx"))
                || norm == format!("snapshots/{slice}.kxp.snapshot")
                || norm.ends_with(&format!("/{slice}.kxp.snapshot"));
            if is_match {
                selected.insert(rel_path.clone());
                matched_any_slice = true;
            }
        }
    }

    if !matched_any_slice {
        return Err(Diagnostic::error(
            "E0974",
            "kollyx install",
            Span::NONE,
            format!(
                "no module or path matching `--only {}` found in package `{}`",
                only.join(", "),
                pkg_name
            ),
        ));
    }

    // BFS transitive local `import "..."` dependencies inside selected `.kxp` / `.klx` files
    let mut queue: VecDeque<String> = selected.iter().cloned().collect();
    while let Some(cur) = queue.pop_front() {
        let Some((_, bytes)) = extracted.iter().find(|(p, _)| p == &cur) else {
            continue;
        };
        if !(cur.ends_with(".kxp") || cur.ends_with(".klx")) {
            continue;
        }
        let text = String::from_utf8_lossy(bytes.as_ref());
        let parent_dir = Path::new(&cur).parent().unwrap_or_else(|| Path::new(""));
        for imp in extract_relative_imports(&text) {
            let joined = parent_dir.join(&imp);
            let normalized = normalize_archive_path(&joined);
            let candidates = [
                normalized.clone(),
                format!("{normalized}.kxp"),
                format!("{normalized}.klx"),
            ];
            for cand in candidates {
                if extracted.iter().any(|(p, _)| p == &cand) && selected.insert(cand.clone()) {
                    queue.push_back(cand);
                }
            }
        }
    }

    // Include matching `.snapshot` for any selected `.kxp` and root package metadata
    let snapshot_paths: Vec<String> = selected
        .iter()
        .filter(|p| p.ends_with(".kxp"))
        .map(|p| format!("snapshots/{}.snapshot", p.trim_start_matches("./")))
        .collect();
    for sp in snapshot_paths {
        if extracted.iter().any(|(p, _)| p == &sp) {
            selected.insert(sp);
        }
    }
    for (rel_path, _) in extracted {
        let lower = rel_path.to_ascii_lowercase();
        if matches!(
            rel_path.as_str(),
            "kpm.json" | "vellyum.toml" | "kollyx.klx" | "snapshots/index.tsv"
        ) || lower.starts_with("license")
            || lower.starts_with("readme")
        {
            selected.insert(rel_path.clone());
        }
    }

    Ok(extracted
        .iter()
        .filter(|(p, _)| selected.contains(p))
        .collect())
}

fn extract_relative_imports(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("import") {
            continue;
        }
        if let Some(q1) = trimmed.find('"')
            && let Some(q2) = trimmed[q1 + 1..].find('"')
        {
            let target = &trimmed[q1 + 1..q1 + 1 + q2];
            if !target.starts_with("std:") {
                out.push(target.to_string());
            }
        }
    }
    out
}

fn normalize_archive_path(p: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for comp in p.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::Normal(s) => {
                parts.push(s.to_string_lossy().to_string());
            }
            _ => {}
        }
    }
    parts.join("/")
}

pub fn install_packages_with_kem(
    spec: Option<&str>,
    plan: Option<&BuildPlan>,
    registries: &[KpmRegistry],
    base_dir: &Path,
    kem_secret_key: Option<&[u8; DK_BYTES]>,
) -> Result<Vec<InstallReport>, Diagnostic> {
    install_packages_with_options(
        spec,
        plan,
        registries,
        base_dir,
        &InstallOptions {
            kem_secret_key: kem_secret_key.copied(),
            ..InstallOptions::default()
        },
    )
}

pub fn install_packages_with_options(
    spec: Option<&str>,
    plan: Option<&BuildPlan>,
    registries: &[KpmRegistry],
    base_dir: &Path,
    opts: &InstallOptions,
) -> Result<Vec<InstallReport>, Diagnostic> {
    let kem_secret_key = opts.kem_secret_key.as_ref();
    let store_path = opts
        .trust_store_path
        .clone()
        .unwrap_or_else(|| default_trust_store_path(base_dir));
    let mut trust_store = load_trust_store(&store_path);
    let lock = read_lockfile(base_dir);
    let mut queue: VecDeque<(String, Option<String>, Option<String>)> = VecDeque::new();
    let mut spec_only: Vec<String> = Vec::new();
    if let Some(s) = spec {
        let (n_and_slice, v) = split_pkg_name_and_req(s);
        let v = v.map(str::to_string);
        let n = match n_and_slice.split_once('#') {
            Some((pkg_name, slice)) => {
                for part in slice.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                    spec_only.push(part.to_string());
                }
                pkg_name.trim().to_string()
            }
            None => n_and_slice.to_string(),
        };
        queue.push_back((n, v, None));
    } else if let Some(pl) = plan {
        for dep in &pl.dependencies {
            let v = dep.version_req.trim();
            let opt_v = if v == "*" || v.is_empty() {
                None
            } else {
                Some(v.to_string())
            };
            queue.push_back((dep.name.clone(), opt_v, None));
        }
    }

    if queue.is_empty() {
        return Err(Diagnostic::error(
            "E0972",
            "kollyx install",
            Span::NONE,
            "no package specified and no `dependencies { ... }` block found in `kollyx.klx`",
        )
        .with_hint(
            "run `kollyx install <name>` or add a `dependencies { pkg: \"^0.1.0\"; }` block",
        ));
    }

    // Fetch index from every reachable registry in the failover chain (in parallel when > 1)
    let mut available_indices: Vec<(&KpmRegistry, Vec<KpmEntry>)> = Vec::new();
    let mut last_err: Option<Diagnostic> = None;
    if registries.len() <= 1 {
        for reg in registries {
            match fetch_registry_index(reg) {
                Ok(entries) if !entries.is_empty() => available_indices.push((reg, entries)),
                Ok(_) => {}
                Err(e) => last_err = Some(e),
            }
        }
    } else {
        let fetched: Vec<Result<Vec<KpmEntry>, Diagnostic>> = std::thread::scope(|scope| {
            let handles: Vec<_> = registries
                .iter()
                .map(|reg| scope.spawn(move || fetch_registry_index(reg)))
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join().unwrap_or_else(|_| {
                        Err(Diagnostic::error(
                            "E0977",
                            "kollyx install",
                            Span::NONE,
                            "registry fetch thread panicked",
                        ))
                    })
                })
                .collect()
        });
        for (reg, res) in registries.iter().zip(fetched) {
            match res {
                Ok(entries) if !entries.is_empty() => available_indices.push((reg, entries)),
                Ok(_) => {}
                Err(e) => last_err = Some(e),
            }
        }
    }

    if available_indices.is_empty() {
        if let Some(err) = last_err {
            return Err(err);
        }
        return Err(Diagnostic::error(
            "E0973",
            "kollyx install",
            Span::NONE,
            "no reachable Vellyum registries or mirrors returned any packages",
        ));
    }

    let indexed_entries: Vec<HashMap<&str, Vec<&KpmEntry>>> = available_indices
        .iter()
        .map(|(_, entries)| index_entries_ref_by_name(entries))
        .collect();

    let mut reports = Vec::new();
    let mut resolved_versions: BTreeMap<String, String> = BTreeMap::new();

    while !queue.is_empty() {
        let mut wave: Vec<(String, Option<String>, Option<String>)> = Vec::new();
        let mut wave_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut deferred: VecDeque<(String, Option<String>, Option<String>)> = VecDeque::new();

        while let Some((name, req_ver, required_by)) = queue.pop_front() {
            if let Some(existing_ver) = resolved_versions.get(&name) {
                if let Some(req) = &req_ver
                    && !semver_matches(existing_ver, req)
                {
                    return Err(Diagnostic::error(
                        "E0979",
                        "kollyx install",
                        Span::NONE,
                        format!(
                            "version conflict for `{}`: `{}` requires `{}`, but `{}` was already resolved",
                            name,
                            required_by.as_deref().unwrap_or("root"),
                            req,
                            existing_ver
                        ),
                    ));
                }
                continue;
            }
            if !wave_names.insert(name.clone()) {
                deferred.push_back((name, req_ver, required_by));
                continue;
            }
            wave.push((name, req_ver, required_by));
        }
        queue = deferred;
        if wave.is_empty() {
            continue;
        }

        let wave_results: Vec<Result<PreparedPackage, Diagnostic>> = if wave.len() == 1 {
            let (name, req_ver, required_by) = wave.into_iter().next().unwrap();
            vec![prepare_package_install(
                &name,
                req_ver,
                required_by,
                &available_indices,
                &indexed_entries,
                &lock,
                base_dir,
                kem_secret_key,
                &spec_only,
                opts,
            )]
        } else {
            let worker_count = wave.len().min(MAX_INSTALL_WORKERS);
            let work_queue =
                std::sync::Mutex::new(wave.into_iter().enumerate().collect::<VecDeque<_>>());
            let results = std::sync::Mutex::new(Vec::new());
            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    scope.spawn(|| {
                        loop {
                            let next = {
                                let mut q = work_queue.lock().unwrap();
                                q.pop_front()
                            };
                            let Some((idx, (name, req_ver, required_by))) = next else {
                                break;
                            };
                            let res = prepare_package_install(
                                &name,
                                req_ver,
                                required_by,
                                &available_indices,
                                &indexed_entries,
                                &lock,
                                base_dir,
                                kem_secret_key,
                                &spec_only,
                                opts,
                            );
                            results.lock().unwrap().push((idx, res));
                        }
                    });
                }
            });
            let mut collected = results.into_inner().unwrap();
            collected.sort_by_key(|(idx, _)| *idx);
            collected.into_iter().map(|(_, r)| r).collect()
        };

        for res in wave_results {
            let prep = res?;
            let reg = &available_indices[prep.reg_idx].0;
            let (pqc_verified, pqc_key_id) = enforce_trust_store(
                &mut trust_store,
                &store_path,
                &prep.matched,
                opts.require_pqc,
                opts.tofu,
            )
            .map_err(|reason| {
                Diagnostic::error(
                    "E0973",
                    "kollyx install",
                    Span::NONE,
                    format!("{}: {}", reg.display(), reason),
                )
            })?;

            let files_extracted = if prep.already_installed {
                fs::read_dir(&prep.install_dir)
                    .map(|it| it.count())
                    .unwrap_or(0)
            } else {
                let cache_dir = base_dir.join(".kollyx").join("cache");
                if !prep.cached_hit && fs::create_dir_all(&cache_dir).is_ok() {
                    let cached_path = cache_dir.join(pkg_flat_archive_filename(
                        &prep.matched.name,
                        &prep.matched.version,
                    ));
                    let _ = fs::write(&cached_path, &prep.pkg_bytes);
                }

                fs::create_dir_all(&prep.install_dir)
                    .map_err(|e| Diagnostic::file_error("E0971", &prep.install_dir, &e))?;
                let mut count = 0usize;
                for (rel_path, content) in &prep.files_to_write {
                    let Ok(out_p) =
                        klx_syntax::resolve_contained_write_path(&prep.install_dir, rel_path)
                    else {
                        continue;
                    };
                    if let Some(parent) = out_p.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    if fs::write(&out_p, content).is_ok() {
                        count += 1;
                    }
                }
                count
            };

            let mut dep_labels = Vec::new();
            let parent_label = format!("{}@{}", prep.matched.name, prep.matched.version);
            for (dep_name, dep_req) in prep.deps_map {
                dep_labels.push(format!("{}@{}", dep_name, dep_req));
                let opt_req = if dep_req.trim() == "*" || dep_req.trim().is_empty() {
                    None
                } else {
                    Some(dep_req)
                };
                queue.push_back((dep_name, opt_req, Some(parent_label.clone())));
            }

            resolved_versions.insert(prep.matched.name.clone(), prep.matched.version.clone());
            reports.push(InstallReport {
                name: prep.matched.name,
                version: prep.matched.version,
                requested_req: prep.req_ver,
                kind: prep.matched.kind,
                blake3: prep.actual_blake3,
                pqc_verified,
                pqc_key_id,
                registry_used: reg.display(),
                install_dir: prep.install_dir,
                files_extracted,
                dependencies: dep_labels,
                warnings: prep.warnings,
            });
        }
    }

    update_kpm_lockfile(base_dir, &reports);
    Ok(reports)
}

const MAX_INSTALL_WORKERS: usize = 6;

struct PreparedPackage {
    reg_idx: usize,
    matched: KpmEntry,
    actual_blake3: String,
    pkg_bytes: Vec<u8>,
    cached_hit: bool,
    already_installed: bool,
    warnings: Vec<InstallWarning>,
    files_to_write: Vec<(String, Vec<u8>)>,
    deps_map: BTreeMap<String, String>,
    install_dir: PathBuf,
    req_ver: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn prepare_package_install(
    name: &str,
    req_ver: Option<String>,
    required_by: Option<String>,
    available_indices: &[(&KpmRegistry, Vec<KpmEntry>)],
    indexed_entries: &[HashMap<&str, Vec<&KpmEntry>>],
    lock: &BTreeMap<String, LockedPackage>,
    base_dir: &Path,
    kem_secret_key: Option<&[u8; DK_BYTES]>,
    spec_only: &[String],
    opts: &InstallOptions,
) -> Result<PreparedPackage, Diagnostic> {
    let mut failover_errors = Vec::new();
    let mut security_blocks: Vec<(KpmEntry, String, Option<String>)> = Vec::new();
    let exact_pin = req_ver.as_deref().and_then(exact_pinned_version);
    let lock_pin = lock
        .get(name)
        .filter(|lp| is_registry_lock(lp))
        .filter(|lp| {
            req_ver
                .as_deref()
                .is_none_or(|req| semver_matches(&lp.version, req))
        });

    for (reg_idx, (reg, entries)) in available_indices.iter().enumerate() {
        let Some(name_entries) = indexed_entries[reg_idx].get(name) else {
            continue;
        };
        let candidates: Vec<KpmEntry> = name_entries
            .iter()
            .copied()
            .filter(|e| {
                req_ver
                    .as_deref()
                    .is_none_or(|req| semver_matches(&e.version, req))
            })
            .cloned()
            .collect();
        if candidates.is_empty() {
            continue;
        }
        // A version pinned in the lockfile that is now blocked for security fails the
        // install outright, even when another version would satisfy the requirement.
        if let Some(lp) = lock_pin
            && let Some(locked_entry) = candidates.iter().find(|e| e.version == lp.version)
            && let Some(reason) = entry_block_reason(locked_entry)
        {
            security_blocks.push((
                locked_entry.clone(),
                reason,
                security_page_url(reg, locked_entry),
            ));
            failover_errors.push(format!(
                "{}: {}@{} pinned in {} is blocked for security reasons",
                reg.display(),
                locked_entry.name,
                locked_entry.version,
                LOCKFILE
            ));
            continue;
        }
        let best = candidates
            .iter()
            .filter(|e| is_installable(e))
            .max_by(|a, b| cmp_semver_str(&a.version, &b.version))
            .cloned();
        let pinned_withdrawn = || {
            candidates
                .iter()
                .filter(|e| e.yanked && entry_block_reason(e).is_none())
                .filter(|e| withdrawn_pin_allows(e, exact_pin, lock_pin))
                .max_by(|a, b| cmp_semver_str(&a.version, &b.version))
                .cloned()
        };
        let Some(matched) = best.or_else(pinned_withdrawn) else {
            for e in &candidates {
                if let Some(reason) = entry_block_reason(e) {
                    security_blocks.push((e.clone(), reason, security_page_url(reg, e)));
                }
            }
            let yanked_reasons: Vec<String> = candidates
                .iter()
                .map(|e| {
                    format!(
                        "{}@{} ({}: {})",
                        e.name,
                        e.version,
                        if entry_block_reason(e).is_some() {
                            "blocked for security"
                        } else {
                            "yanked"
                        },
                        entry_block_reason(e)
                            .or_else(|| e.yank_reason.clone())
                            .unwrap_or_else(|| "no reason provided".to_string())
                    )
                })
                .collect();
            failover_errors.push(format!("{}: {}", reg.display(), yanked_reasons.join(", ")));
            continue;
        };
        let warnings = install_warnings(reg, entries, &candidates, &matched, lock_pin);

        let advisories = fetch_package_advisories(reg, &matched.name);
        if let Some((reason, link)) = check_advisory_block_in(reg, &matched, &advisories) {
            security_blocks.push((matched.clone(), reason.clone(), link));
            failover_errors.push(format!(
                "{}: {}@{} blocked by security advisory ({})",
                reg.display(),
                matched.name,
                matched.version,
                reason
            ));
            continue;
        }

        let install_dir = pkg_rel_path(&base_dir.join(".kollyx").join("packages"), &matched.name)
            .join(&matched.version);
        if !is_valid_pkg_name(&matched.name)
            || matched.version.contains("..")
            || matched.version.contains(['/', '\\'])
        {
            return Err(Diagnostic::error(
                "E0971",
                "kollyx install",
                Span::NONE,
                format!(
                    "unsafe package identity `{}@{}`",
                    matched.name, matched.version
                ),
            ));
        }

        let mut effective_only = opts.only.clone();
        if required_by.is_none() {
            for s in spec_only {
                if !effective_only.contains(s) {
                    effective_only.push(s.clone());
                }
            }
        }

        // Fast path: if lockfile already matches version + blake3 and `.kollyx/packages/`
        // is already extracted (and not a sparse `--only` install), skip download & decompression.
        if effective_only.is_empty()
            && let Some(lp) = lock_pin
            && lp.version == matched.version
            && !matched.blake3.is_empty()
            && lp.blake3 == matched.blake3
            && install_dir.is_dir()
            && fs::read_dir(&install_dir).is_ok_and(|mut it| it.next().is_some())
        {
            let mut deps_map = matched.dependencies.clone();
            if deps_map.is_empty()
                && let Ok(klx_src) = fs::read_to_string(install_dir.join("kollyx.klx"))
            {
                deps_map = parse_klx_dependencies_fallback(&klx_src);
            }
            return Ok(PreparedPackage {
                reg_idx,
                actual_blake3: matched.blake3.clone(),
                matched,
                pkg_bytes: Vec::new(),
                cached_hit: true,
                already_installed: true,
                warnings,
                files_to_write: Vec::new(),
                deps_map,
                install_dir,
                req_ver,
            });
        }

        let cache_dir = base_dir.join(".kollyx").join("cache");
        let cached_path =
            cache_dir.join(pkg_flat_archive_filename(&matched.name, &matched.version));
        let mut cached_hit = false;
        let pkg_bytes = if !matched.blake3.is_empty()
            && let Ok(bytes) = fs::read(&cached_path)
            && blake3_hex(&blake3_bytes(&bytes)) == matched.blake3
            && matched
                .sha256
                .as_deref()
                .is_none_or(|exp| exp.is_empty() || sha256_hex(&sha256_bytes(&bytes)) == exp)
        {
            cached_hit = true;
            bytes
        } else {
            match fetch_package_bytes(reg, &matched.name, &matched.version) {
                Ok(b) => b,
                Err(e) => {
                    failover_errors.push(format!("{}: {}", reg.display(), e.message));
                    continue;
                }
            }
        };

        let actual_blake3 = blake3_hex(&blake3_bytes(&pkg_bytes));
        if !matched.blake3.is_empty() && actual_blake3 != matched.blake3 {
            failover_errors.push(format!(
                "{}: BLAKE3 mismatch (expected {}, got {})",
                reg.display(),
                matched.blake3,
                actual_blake3
            ));
            continue;
        }
        if let Some(expected_sha) = &matched.sha256 {
            let actual_sha = sha256_hex(&sha256_bytes(&pkg_bytes));
            if !expected_sha.is_empty() && actual_sha != *expected_sha {
                failover_errors.push(format!(
                    "{}: SHA-256 mismatch (expected {}, got {})",
                    reg.display(),
                    expected_sha,
                    actual_sha
                ));
                continue;
            }
        }

        let unwrapped_bytes = match unwrap_vlypkg_payload(&pkg_bytes) {
            Ok((p, _)) => p,
            Err(e) => {
                failover_errors.push(format!(
                    "{}: invalid `.vlypkg` container ({})",
                    reg.display(),
                    e
                ));
                continue;
            }
        };

        let plain_pkg_bytes = if matched.encrypted {
            let dk_owned;
            let dk_ref = if let Some(dk) = kem_secret_key {
                dk
            } else {
                let default_kem = default_pqc_key_dir(base_dir).join("ml-kem-768.key");
                if !default_kem.exists() {
                    return Err(Diagnostic::error(
                        "E0984",
                        "kollyx install",
                        Span::NONE,
                        format!(
                            "package `{}@{}` is encrypted with ML-KEM-768, but no local key was found at `{}`",
                            matched.name,
                            matched.version,
                            default_kem.display()
                        ),
                    )
                    .with_hint("pass `--kem-key <path/to/ml-kem-768.key>`"));
                }
                dk_owned = load_ml_kem_secret_key(&default_kem)?;
                &dk_owned
            };
            decrypt_package_with_kem_key(&unwrapped_bytes, &matched.kem_recipients, dk_ref)?
        } else {
            unwrapped_bytes
        };

        let tar_bytes = match decompress_gzip(&plain_pkg_bytes) {
            Ok(t) => t,
            Err(e) => {
                failover_errors.push(format!("{}: corrupt `.vlypkg` ({})", reg.display(), e));
                continue;
            }
        };
        let extracted = extract_ustar_slices(&tar_bytes);

        let to_extract: Vec<(String, Vec<u8>)> = if effective_only.is_empty() {
            extracted
                .iter()
                .map(|(p, c)| (p.clone(), c.to_vec()))
                .collect()
        } else {
            select_sparse_files(&extracted, &effective_only, &matched.name)?
                .into_iter()
                .map(|(p, c)| (p.clone(), c.to_vec()))
                .collect()
        };

        for (rel_path, _) in &to_extract {
            if is_dangerous_package_file(rel_path) {
                return Err(Diagnostic::error(
                    "E0979",
                    "kollyx install",
                    Span::NONE,
                    format!(
                        "blocked potentially dangerous executable/script `{}` inside `.vlypkg` `{}`",
                        rel_path, matched.name
                    ),
                ));
            }
        }

        let mut deps_map = matched.dependencies.clone();
        if deps_map.is_empty()
            && let Some((_, klx_bytes)) = extracted.iter().find(|(p, _)| p == "kollyx.klx")
        {
            let klx_src = String::from_utf8_lossy(klx_bytes);
            deps_map = parse_klx_dependencies_fallback(&klx_src);
        }

        return Ok(PreparedPackage {
            reg_idx,
            matched,
            actual_blake3,
            pkg_bytes,
            cached_hit,
            already_installed: false,
            warnings,
            files_to_write: to_extract,
            deps_map,
            install_dir,
            req_ver,
        });
    }

    if !security_blocks.is_empty() {
        let (entry, reason, link) = &security_blocks[0];
        let mut diag = Diagnostic::error(
            "E0986",
            "kollyx install",
            Span::NONE,
            format!(
                "`{}@{}` is blocked for security reasons: {}",
                entry.name, entry.version, reason
            ),
        )
        .with_hint(format!(
            "a security block applies even when the version is pinned in `{}`; pin another version of `{}`",
            LOCKFILE, entry.name
        ));
        if let Some(link) = link {
            diag = diag.with_note(format!("details: {}", link));
        }
        return Err(diag);
    }

    let mut diag = Diagnostic::error(
        "E0973",
        "kollyx install",
        Span::NONE,
        format!(
            "package `{}`{} could not be installed from any registry/mirror",
            name,
            req_ver
                .as_ref()
                .map(|v| format!("@{}", v))
                .unwrap_or_default()
        ),
    )
    .with_hint("run `kollyx search` or pass `--mirror <url|local>`");
    if !failover_errors.is_empty() {
        diag = diag.with_note(format!("mirror errors: {}", failover_errors.join(" | ")));
    }
    Err(diag)
}

/// `Some(reason)` when the registry must never serve `e`: a security block by its publisher,
/// a registry-side block, or a `suspicious` malware scan.
pub fn entry_block_reason(e: &KpmEntry) -> Option<String> {
    if let Some(reason) = e.blocked_reason.as_deref().filter(|r| !r.trim().is_empty()) {
        return Some(reason.trim().to_string());
    }
    if e.yanked && e.yank_kind.as_deref() == Some("security") {
        return Some(
            e.yank_reason
                .as_deref()
                .filter(|r| !r.trim().is_empty())
                .unwrap_or("blocked by the publisher for security reasons")
                .to_string(),
        );
    }
    if e.security_status.as_deref() == Some("suspicious") {
        return Some("the registry security scan flagged this version as suspicious".to_string());
    }
    None
}

/// Eligible for fresh resolution (`latest`, ranges): neither yanked nor blocked.
fn is_installable(e: &KpmEntry) -> bool {
    !e.yanked && entry_block_reason(e).is_none()
}

fn is_registry_lock(lp: &LockedPackage) -> bool {
    !lp.registry.starts_with("git+") && !lp.registry.starts_with("external:")
}

/// The version of an exact requirement (`=1.2.0`), if `req` is one.
fn exact_pinned_version(req: &str) -> Option<&str> {
    let v = req.trim().strip_prefix('=')?.trim();
    let plain = !v.is_empty()
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    plain.then_some(v)
}

/// Whether a withdrawn (yanked, not blocked) version may still install: it must be pinned,
/// either by an exact requirement with a checksum the registry published, or by the lockfile
/// with the same BLAKE3 digest.
fn withdrawn_pin_allows(
    e: &KpmEntry,
    exact_pin: Option<&str>,
    lock_pin: Option<&LockedPackage>,
) -> bool {
    let known_checksum = !e.blake3.is_empty() || e.sha256.as_deref().is_some_and(|s| !s.is_empty());
    if exact_pin == Some(e.version.as_str()) && known_checksum {
        return true;
    }
    lock_pin.is_some_and(|lp| {
        lp.version == e.version
            && !lp.blake3.is_empty()
            && (e.blake3.is_empty() || e.blake3 == lp.blake3)
    })
}

/// Web page of a registry for humans: `VELLYUM_WEB_URL`, else derived from the registry URL
/// (`https://api.vellyum.com/...` -> `https://vellyum.com`, a local API on `:8080` -> `:5173`).
pub fn registry_web_url(reg: &KpmRegistry) -> Option<String> {
    if let Ok(raw) = env::var("VELLYUM_WEB_URL") {
        let t = raw.trim().trim_end_matches('/');
        if t.starts_with("http://") || t.starts_with("https://") {
            return Some(t.to_string());
        }
    }
    let KpmRegistry::RemoteHttp(base) = reg else {
        return None;
    };
    let (scheme, rest) = base.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    // Never echo credentials embedded in the registry URL.
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    if authority.is_empty() {
        return None;
    }
    let host = match authority.split_once(':') {
        Some((h, "8080")) if h == "localhost" || h == "127.0.0.1" => format!("{}:5173", h),
        _ => authority
            .strip_prefix("api.")
            .unwrap_or(authority)
            .to_string(),
    };
    Some(format!("{}://{}", scheme, host))
}

/// Link to the package's Verification > Security tab for `e`'s version.
pub fn security_page_url(reg: &KpmRegistry, e: &KpmEntry) -> Option<String> {
    let web = registry_web_url(reg)?;
    let safe = |s: &str| {
        !s.is_empty()
            && s.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '@' | '/')
            })
    };
    if !safe(&e.name) || !safe(&e.version) {
        return None;
    }
    Some(format!(
        "{}/package/{}/verification/security?version={}",
        web, e.name, e.version
    ))
}

fn is_safe_url_segment(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '@' | '/'))
}

/// Registry API endpoint that lists security advisories for `name`.
pub fn advisories_endpoint_url(base_url: &str, name: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    let api_root = trimmed.strip_suffix("/packages").unwrap_or(trimmed);
    format!("{}/v1/packages/{}/advisories", api_root, name)
}

/// Web or API link to the specific vulnerability advisory when available.
pub fn advisory_page_url(
    reg: &KpmRegistry,
    e: &KpmEntry,
    adv: &SecurityAdvisory,
) -> Option<String> {
    if let Some(web) = registry_web_url(reg)
        && is_safe_url_segment(&e.name)
    {
        if is_safe_url_segment(&adv.id) {
            return Some(format!("{}/package/{}/advisories/{}", web, e.name, adv.id));
        }
        return security_page_url(reg, e);
    }
    match reg {
        KpmRegistry::RemoteHttp(base_url) => Some(advisories_endpoint_url(base_url, &e.name)),
        KpmRegistry::LocalDir(_) => None,
    }
}

fn advisory_affects_version(adv: &SecurityAdvisory, version: &str) -> bool {
    if adv.is_private {
        return false;
    }
    if adv
        .affected_versions
        .as_deref()
        .is_some_and(|req| !req.trim().is_empty() && semver_matches(version, req))
    {
        return true;
    }
    adv.locations.iter().any(|loc| loc.version == version)
}

fn format_advisory_block_reason(adv: &SecurityAdvisory) -> String {
    let mut parts = Vec::new();
    let sev = adv.severity.trim();
    let title = adv.title.trim();
    match (sev.is_empty(), title.is_empty()) {
        (false, false) => parts.push(format!("[{}] {}", sev, title)),
        (false, true) => parts.push(format!("[{}] security advisory", sev)),
        (true, false) => parts.push(title.to_string()),
        (true, true) => parts.push("security advisory".to_string()),
    }
    if !adv.cve_ids.is_empty() {
        parts.push(format!("CVEs: {}", adv.cve_ids.join(", ")));
    }
    if let Some(patched) = adv
        .patched_version
        .as_deref()
        .filter(|v| !v.trim().is_empty())
    {
        parts.push(format!("patched in {}", patched.trim()));
    }
    parts.join(" — ")
}

fn check_advisory_block_in(
    reg: &KpmRegistry,
    e: &KpmEntry,
    advisories: &[SecurityAdvisory],
) -> Option<(String, Option<String>)> {
    let matched: Vec<&SecurityAdvisory> = advisories
        .iter()
        .filter(|adv| advisory_affects_version(adv, &e.version))
        .collect();
    let first = *matched.first()?;
    let reason = matched
        .iter()
        .map(|adv| format_advisory_block_reason(adv))
        .collect::<Vec<_>>()
        .join("; ");
    let link = advisory_page_url(reg, e, first);
    Some((reason, link))
}

/// The newest installable version of `name` newer than `than`, as a replacement suggestion.
fn replacement_for<'a>(entries: &'a [KpmEntry], name: &str, than: &str) -> Option<&'a KpmEntry> {
    entries
        .iter()
        .filter(|e| e.name == name && is_installable(e))
        .filter(|e| cmp_semver_str(&e.version, than) == std::cmp::Ordering::Greater)
        .max_by(|a, b| cmp_semver_str(&a.version, &b.version))
}

/// Yank and security notices for installing `matched` (picked from `candidates`).
fn install_warnings(
    reg: &KpmRegistry,
    entries: &[KpmEntry],
    candidates: &[KpmEntry],
    matched: &KpmEntry,
    lock_pin: Option<&LockedPackage>,
) -> Vec<InstallWarning> {
    let mut out = Vec::new();
    let suggest = |version: &str| {
        replacement_for(entries, &matched.name, version)
            .map(|r| {
                format!(
                    "; replacement: `{}@{}` (run `kollyx install {}@{}`)",
                    r.name, r.version, r.name, r.version
                )
            })
            .unwrap_or_else(|| "; no newer version is available yet".to_string())
    };
    if matched.yanked {
        out.push(InstallWarning {
            security: false,
            message: format!(
                "`{}@{}` was yanked (withdrawn{}); it still installs because it is pinned{}",
                matched.name,
                matched.version,
                matched
                    .yank_reason
                    .as_deref()
                    .filter(|r| !r.trim().is_empty())
                    .map(|r| format!(": {}", r.trim()))
                    .unwrap_or_default(),
                suggest(&matched.version)
            ),
            link: None,
        });
    }
    if let Some(lp) = lock_pin
        && lp.version != matched.version
        && let Some(locked) = entries
            .iter()
            .find(|e| e.name == matched.name && e.version == lp.version)
        && locked.yanked
    {
        out.push(InstallWarning {
            security: false,
            message: format!(
                "`{}@{}` pinned in {} was yanked; installing `{}@{}` instead",
                locked.name, locked.version, LOCKFILE, matched.name, matched.version
            ),
            link: None,
        });
    }
    for e in candidates {
        if e.version == matched.version
            || cmp_semver_str(&e.version, &matched.version) != std::cmp::Ordering::Greater
        {
            continue;
        }
        if let Some(reason) = entry_block_reason(e) {
            out.push(InstallWarning {
                security: true,
                message: format!(
                    "skipped `{}@{}`, blocked for security reasons: {}",
                    e.name, e.version, reason
                ),
                link: security_page_url(reg, e),
            });
        }
    }
    if matches!(matched.security_status.as_deref(), Some("failed")) {
        out.push(InstallWarning {
            security: true,
            message: format!(
                "the registry security scan of `{}@{}` failed; it was not checked for malware",
                matched.name, matched.version
            ),
            link: security_page_url(reg, matched),
        });
    }
    out
}

pub fn search_registry(
    query: Option<&str>,
    registry: &KpmRegistry,
) -> Result<Vec<KpmEntry>, Diagnostic> {
    let (entries, _) = search_registry_with_mirrors(query, std::slice::from_ref(registry))?;
    Ok(entries)
}

pub fn search_registry_with_mirrors(
    query: Option<&str>,
    registries: &[KpmRegistry],
) -> Result<(Vec<KpmEntry>, String), Diagnostic> {
    let mut last_err = None;
    for reg in registries {
        match fetch_registry_index(reg) {
            Ok(entries) => {
                let q = query.unwrap_or("").trim().to_ascii_lowercase();
                let filtered = if q.is_empty() {
                    entries
                } else {
                    entries
                        .into_iter()
                        .filter(|e| {
                            e.name.to_ascii_lowercase().contains(&q)
                                || e.title.to_ascii_lowercase().contains(&q)
                                || e.description.to_ascii_lowercase().contains(&q)
                                || e.kind.to_ascii_lowercase().contains(&q)
                                || e.authors
                                    .iter()
                                    .any(|a| a.to_ascii_lowercase().contains(&q))
                                || e.keywords
                                    .iter()
                                    .any(|k| k.to_ascii_lowercase().contains(&q))
                        })
                        .collect()
                };
                return Ok((filtered, reg.display()));
            }
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        Diagnostic::error(
            "E0977",
            "kollyx search",
            Span::NONE,
            "no Vellyum registries available",
        )
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutdatedPackage {
    pub name: String,
    pub requirement: String,
    pub current: Option<String>,
    pub wanted: Option<String>,
    pub latest: Option<String>,
    pub breaking: bool,
    pub latest_yanked: bool,
    pub latest_yank_kind: Option<String>,
    pub latest_security_status: Option<String>,
    pub latest_blocked_reason: Option<String>,
    pub current_yanked: bool,
    pub current_security_status: Option<String>,
    pub current_blocked_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OutdatedReport {
    pub registry_used: String,
    pub packages: Vec<OutdatedPackage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateChange {
    pub name: String,
    pub from_version: Option<String>,
    pub to_version: String,
    pub registry_used: String,
    pub changelog_notes: Option<String>,
    pub warnings: Vec<InstallWarning>,
}

#[derive(Debug, Clone)]
pub struct UpdateReport {
    pub changes: Vec<UpdateChange>,
    pub skipped_non_registry: Vec<String>,
    pub dry_run: bool,
}

fn is_semver_breaking(from: &str, to: &str) -> bool {
    let (Some((fmaj, fmin, _, _)), Some((tmaj, tmin, _, _))) =
        (parse_semver_tuple(from), parse_semver_tuple(to))
    else {
        return false;
    };
    if tmaj > fmaj {
        return true;
    }
    fmaj == 0 && tmaj == 0 && tmin > fmin
}

fn collect_registry_deps(
    plan: Option<&BuildPlan>,
    base_dir: &Path,
) -> Result<(BTreeMap<String, String>, Vec<String>), Diagnostic> {
    let mut deps: BTreeMap<String, String> = BTreeMap::new();
    let mut non_registry = Vec::new();
    if let Some(p) = plan {
        for dep in &p.dependencies {
            deps.insert(dep.name.clone(), dep.version_req.clone());
        }
    }
    if let Some(manifest) = crate::depman::DependencyManifest::load(base_dir)? {
        for (name, src) in &manifest.dependencies {
            match src {
                crate::depman::DependencySource::Registry(req) => {
                    deps.insert(name.clone(), req.clone());
                }
                crate::depman::DependencySource::Git { .. }
                | crate::depman::DependencySource::External(_) => {
                    non_registry.push(name.clone());
                }
            }
        }
    }
    Ok((deps, non_registry))
}

/// Checks dependencies in `vellyum.toml` (and `kollyx.klx` `dependencies { }`) against the
/// Vellyum registry chain, reporting current locked version, SemVer-compatible `wanted`,
/// `latest` version, SemVer breaking changes, and `yanked` / `security_status` flags.
pub fn check_outdated_packages(
    plan: Option<&BuildPlan>,
    registries: &[KpmRegistry],
    base_dir: &Path,
) -> Result<OutdatedReport, Diagnostic> {
    let (deps, _) = collect_registry_deps(plan, base_dir)?;
    let lock = read_lockfile(base_dir);
    let (entries, reg_used) = search_registry_with_mirrors(None, registries)?;
    let entries_by_name = index_entries_ref_by_name(&entries);
    let reg_ref = registries.iter().find(|r| r.display() == reg_used);

    let mut packages = Vec::new();
    for (name, req) in deps {
        let mut versions: Vec<&KpmEntry> = entries_by_name
            .get(name.as_str())
            .cloned()
            .unwrap_or_default();
        versions.sort_by(|a, b| cmp_semver_str(&a.version, &b.version));

        let advisories = reg_ref
            .map(|r| fetch_package_advisories(r, &name))
            .unwrap_or_default();

        let current = lock.get(&name).map(|lp| lp.version.clone());
        let current_entry = current
            .as_deref()
            .and_then(|v| versions.iter().copied().find(|e| e.version == v));

        let is_advisory_free = |e: &KpmEntry| {
            advisories
                .iter()
                .all(|adv| !advisory_affects_version(adv, &e.version))
        };

        let wanted = versions
            .iter()
            .copied()
            .filter(|e| {
                is_installable(e) && is_advisory_free(e) && semver_matches(&e.version, &req)
            })
            .max_by(|a, b| cmp_semver_str(&a.version, &b.version));

        let latest_installable = versions
            .iter()
            .copied()
            .filter(|e| is_installable(e) && is_advisory_free(e))
            .max_by(|a, b| cmp_semver_str(&a.version, &b.version));

        let newest_overall = versions
            .iter()
            .copied()
            .max_by(|a, b| cmp_semver_str(&a.version, &b.version));

        // Prefer newest overall if it's newer than latest_installable so yanked/security-flagged
        // releases remain visible with their status flags.
        let latest = match (latest_installable, newest_overall) {
            (Some(inst), Some(all))
                if cmp_semver_str(&all.version, &inst.version) == std::cmp::Ordering::Greater =>
            {
                Some(all)
            }
            (Some(inst), _) => Some(inst),
            (None, Some(all)) => Some(all),
            (None, None) => None,
        };

        let breaking = match (current.as_deref(), latest.map(|e| e.version.as_str())) {
            (Some(cur), Some(lat)) => is_semver_breaking(cur, lat),
            _ => false,
        };

        let latest_blocked_reason = latest.and_then(|e| {
            entry_block_reason(e).or_else(|| {
                reg_ref
                    .and_then(|r| check_advisory_block_in(r, e, &advisories))
                    .map(|(reason, _)| reason)
            })
        });
        let current_blocked_reason = current_entry.and_then(|e| {
            entry_block_reason(e).or_else(|| {
                reg_ref
                    .and_then(|r| check_advisory_block_in(r, e, &advisories))
                    .map(|(reason, _)| reason)
            })
        });

        packages.push(OutdatedPackage {
            name,
            requirement: req,
            current,
            wanted: wanted.map(|e| e.version.clone()),
            latest: latest.map(|e| e.version.clone()),
            breaking,
            latest_yanked: latest.is_some_and(|e| e.yanked),
            latest_yank_kind: latest.and_then(|e| e.yank_kind.clone()),
            latest_security_status: latest.and_then(|e| e.security_status.clone()),
            latest_blocked_reason,
            current_yanked: current_entry.is_some_and(|e| e.yanked),
            current_security_status: current_entry.and_then(|e| e.security_status.clone()),
            current_blocked_reason,
        });
    }

    Ok(OutdatedReport {
        registry_used: reg_used,
        packages,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditSeverity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditFinding {
    pub package: String,
    pub version: String,
    pub severity: AuditSeverity,
    pub code: String,
    pub message: String,
    pub link: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuditReport {
    pub registry_used: String,
    pub trust_store_path: PathBuf,
    pub packages_audited: usize,
    pub findings: Vec<AuditFinding>,
}

impl AuditReport {
    pub fn has_errors(&self) -> bool {
        self.findings
            .iter()
            .any(|f| f.severity == AuditSeverity::Error)
    }

    pub fn has_warnings(&self) -> bool {
        self.findings
            .iter()
            .any(|f| f.severity == AuditSeverity::Warning)
    }
}

#[derive(Debug, Clone)]
pub struct PackageInfoReport {
    pub entry: KpmEntry,
    pub registry_used: String,
    pub pqc_key_id: Option<String>,
    pub pqc_signature_valid: Option<bool>,
    pub slices: BTreeMap<String, Vec<String>>,
    pub readme_path: Option<String>,
    pub readme_content: Option<String>,
    pub changelog_path: Option<String>,
    pub changelog_content: Option<String>,
    pub security_link: Option<String>,
}

/// Inspects a package (`<name>` or `<name>@<ver>`) from the Vellyum registry chain without
/// installing it, returning metadata, formal/CAS coverage, dependencies, `[slices]`,
/// PQC signature status, and the packaged README (`package.readme` / `README.md`).
pub fn inspect_package_info(
    spec: &str,
    registries: &[KpmRegistry],
    base_dir: &Path,
    kem_secret_key: Option<&[u8; DK_BYTES]>,
) -> Result<PackageInfoReport, Diagnostic> {
    let clean = spec.trim();
    let (raw_name, raw_req) = match split_pkg_name_and_req(clean) {
        (n, Some(r)) => (n, r),
        (n, None) => (n, "*"),
    };
    let name = raw_name.split('#').next().unwrap_or(raw_name).trim();
    if name.is_empty() {
        return Err(
            Diagnostic::error("E0975", "kollyx info", Span::NONE, "missing package name")
                .with_hint("example: `kollyx info core-math` or `kollyx info core-math@0.2.0`"),
        );
    }

    let mut failover_errors = Vec::new();
    for reg in registries {
        let entries = match fetch_registry_index(reg) {
            Ok(e) => e,
            Err(e) => {
                failover_errors.push(format!("{}: {}", reg.display(), e.message));
                continue;
            }
        };

        let matching: Vec<&KpmEntry> = entries
            .iter()
            .filter(|e| e.name == name && semver_matches(&e.version, raw_req))
            .collect();
        if matching.is_empty() {
            failover_errors.push(format!(
                "{}: no version of `{name}` matches `{raw_req}`",
                reg.display()
            ));
            continue;
        }

        let matched = matching
            .iter()
            .copied()
            .filter(|e| is_installable(e))
            .max_by(|a, b| cmp_semver_str(&a.version, &b.version))
            .or_else(|| {
                matching
                    .iter()
                    .copied()
                    .max_by(|a, b| cmp_semver_str(&a.version, &b.version))
            })
            .unwrap()
            .clone();

        let (pqc_signature_valid, pqc_key_id) = match verify_kpm_entry_pqc(&matched) {
            Ok(Some(kid)) => (Some(true), Some(kid)),
            Ok(None) => (None, None),
            Err(_) => {
                let kid = matched
                    .pqc_pubkey
                    .as_deref()
                    .and_then(|h| hex_to_bytes(h).ok())
                    .map(|b| bytes_to_hex(&blake3_bytes(&b)[..8]));
                (Some(false), kid)
            }
        };

        let mut slices = matched.slices.clone();
        let mut readme_path = None;
        let mut readme_content = None;
        let mut changelog_path = None;
        let mut changelog_content = None;

        if let Ok(pkg_bytes) = fetch_package_bytes(reg, &matched.name, &matched.version)
            && let Ok((unwrapped, _)) = unwrap_vlypkg_payload(&pkg_bytes)
        {
            let plain_opt = if matched.encrypted {
                if let Some(dk) = kem_secret_key {
                    decrypt_package_with_kem_key(&unwrapped, &matched.kem_recipients, dk).ok()
                } else {
                    let default_kem = default_pqc_key_dir(base_dir).join("ml-kem-768.key");
                    if default_kem.exists() {
                        load_ml_kem_secret_key(&default_kem).ok().and_then(|dk| {
                            decrypt_package_with_kem_key(&unwrapped, &matched.kem_recipients, &dk)
                                .ok()
                        })
                    } else {
                        None
                    }
                }
            } else {
                Some(unwrapped)
            };

            if let Some(plain_gz) = plain_opt
                && let Ok(tar_bytes) = decompress_gzip(&plain_gz)
            {
                let files = extract_ustar_archive(&tar_bytes);
                let mut configured_readme: Option<String> = None;
                let mut configured_changelog: Option<String> = None;
                if let Some((_, toml_bytes)) = files.iter().find(|(p, _)| p == "vellyum.toml")
                    && let Ok(toml_str) = std::str::from_utf8(toml_bytes)
                    && let Ok(manifest) = crate::depman::DependencyManifest::parse(toml_str)
                {
                    configured_readme = manifest
                        .readme
                        .map(|r| r.replace('\\', "/").trim_start_matches("./").to_string());
                    configured_changelog = manifest
                        .changelog
                        .map(|c| c.replace('\\', "/").trim_start_matches("./").to_string());
                    if slices.is_empty() && !manifest.slices.is_empty() {
                        slices = manifest.slices;
                    }
                }

                let find_doc = |configured: Option<&str>, fallback: &str| {
                    configured
                        .and_then(|tr| files.iter().find(|(p, _)| p == tr))
                        .or_else(|| files.iter().find(|(p, _)| p.eq_ignore_ascii_case(fallback)))
                };
                if let Some((path, bytes)) = find_doc(configured_readme.as_deref(), "README.md") {
                    readme_path = Some(path.clone());
                    readme_content = Some(String::from_utf8_lossy(bytes).to_string());
                }
                if let Some((path, bytes)) =
                    find_doc(configured_changelog.as_deref(), "CHANGELOG.md")
                {
                    changelog_path = Some(path.clone());
                    changelog_content = Some(String::from_utf8_lossy(bytes).to_string());
                }
            }
        }

        let security_link = security_page_url(reg, &matched);
        return Ok(PackageInfoReport {
            entry: matched,
            registry_used: reg.display(),
            pqc_key_id,
            pqc_signature_valid,
            slices,
            readme_path,
            readme_content,
            changelog_path,
            changelog_content,
            security_link,
        });
    }

    Err(Diagnostic::error(
        "E0975",
        "kollyx info",
        Span::NONE,
        format!("could not inspect package `{spec}`"),
    )
    .with_note(failover_errors.join("; ")))
}

/// Audits `vellyum.lock` against the registry `index.json` and `trusted_keys.toml`
/// without reinstalling packages: checks `yank_kind`, `security_status`, `blocked_reason`,
/// BLAKE3 digest drift, and revoked/mismatched/downgraded keys in the trust store.
pub fn audit_lockfile(
    registries: &[KpmRegistry],
    base_dir: &Path,
    trust_store_path: Option<&Path>,
) -> Result<AuditReport, Diagnostic> {
    let lock = read_lockfile(base_dir);
    let store_path = trust_store_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_trust_store_path(base_dir));
    let store = load_trust_store(&store_path);

    let mut fetched: Option<(Vec<KpmEntry>, &KpmRegistry)> = None;
    let mut last_err = None;
    for reg in registries {
        match fetch_registry_index(reg) {
            Ok(entries) => {
                fetched = Some((entries, reg));
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let (entries, reg_used_ref) = match fetched {
        Some(ok) => ok,
        None => {
            return Err(last_err.unwrap_or_else(|| {
                Diagnostic::error(
                    "E0977",
                    "kollyx audit",
                    Span::NONE,
                    "no Vellyum registries available",
                )
            }));
        }
    };

    let entries_by_name = index_entries_ref_by_name(&entries);
    let mut findings = Vec::new();
    let mut packages_audited = 0usize;

    for lp in lock.values() {
        packages_audited += 1;
        if !is_registry_lock(lp) {
            continue;
        }

        let Some(entry) = entries_by_name
            .get(lp.name.as_str())
            .and_then(|list| list.iter().copied().find(|e| e.version == lp.version))
        else {
            findings.push(AuditFinding {
                package: lp.name.clone(),
                version: lp.version.clone(),
                severity: AuditSeverity::Warning,
                code: "INDEX-MISSING".to_string(),
                message: format!(
                    "`{}@{}` in `{}` was not found in `{}`",
                    lp.name,
                    lp.version,
                    LOCKFILE,
                    reg_used_ref.display()
                ),
                link: None,
            });
            continue;
        };

        let sec_link = security_page_url(reg_used_ref, entry);

        if !lp.blake3.is_empty() && !entry.blake3.is_empty() && lp.blake3 != entry.blake3 {
            findings.push(AuditFinding {
                package: lp.name.clone(),
                version: lp.version.clone(),
                severity: AuditSeverity::Error,
                code: "DIGEST-MISMATCH".to_string(),
                message: format!(
                    "locked BLAKE3 `{}` differs from registry digest `{}`",
                    lp.blake3, entry.blake3
                ),
                link: sec_link.clone(),
            });
        }

        if let Some(reason) = entry
            .blocked_reason
            .as_deref()
            .filter(|r| !r.trim().is_empty())
        {
            findings.push(AuditFinding {
                package: lp.name.clone(),
                version: lp.version.clone(),
                severity: AuditSeverity::Error,
                code: "SEC-BLOCKED".to_string(),
                message: format!("blocked by registry: {}", reason.trim()),
                link: sec_link.clone(),
            });
        }

        if entry.yanked {
            let reason_suffix = entry
                .yank_reason
                .as_deref()
                .filter(|r| !r.trim().is_empty())
                .map(|r| format!(": {}", r.trim()))
                .unwrap_or_default();
            if entry.yank_kind.as_deref() == Some("security") {
                findings.push(AuditFinding {
                    package: lp.name.clone(),
                    version: lp.version.clone(),
                    severity: AuditSeverity::Error,
                    code: "SEC-YANK".to_string(),
                    message: format!("yanked for security reasons{reason_suffix}"),
                    link: sec_link.clone(),
                });
            } else {
                findings.push(AuditFinding {
                    package: lp.name.clone(),
                    version: lp.version.clone(),
                    severity: AuditSeverity::Warning,
                    code: "YANK-WITHDRAWN".to_string(),
                    message: format!("yanked (withdrawn){reason_suffix}"),
                    link: None,
                });
            }
        }

        match entry.security_status.as_deref() {
            Some("suspicious") => findings.push(AuditFinding {
                package: lp.name.clone(),
                version: lp.version.clone(),
                severity: AuditSeverity::Error,
                code: "SEC-SUSPICIOUS".to_string(),
                message: "registry malware scan flagged this version as suspicious".to_string(),
                link: sec_link.clone(),
            }),
            Some("failed") => findings.push(AuditFinding {
                package: lp.name.clone(),
                version: lp.version.clone(),
                severity: AuditSeverity::Warning,
                code: "SEC-SCAN-FAILED".to_string(),
                message: "registry security scan failed; package was not checked for malware"
                    .to_string(),
                link: sec_link.clone(),
            }),
            _ => {}
        }

        for adv in fetch_package_advisories(reg_used_ref, &lp.name) {
            if advisory_affects_version(&adv, &lp.version) {
                findings.push(AuditFinding {
                    package: lp.name.clone(),
                    version: lp.version.clone(),
                    severity: AuditSeverity::Error,
                    code: "SEC-ADVISORY".to_string(),
                    message: format_advisory_block_reason(&adv),
                    link: advisory_page_url(reg_used_ref, entry, &adv).or_else(|| sec_link.clone()),
                });
            }
        }

        let entry_key_id = entry
            .pqc_pubkey
            .as_deref()
            .and_then(|hex| hex_to_bytes(hex).ok())
            .map(|bytes| bytes_to_hex(&blake3_bytes(&bytes)[..8]));

        // Check revoked keys in `trusted_keys.toml` (matching subject or key_id with mode == "revoked").
        for trusted in store.entries.values() {
            if trusted.mode == "revoked" {
                let matches_subject = trusted.subject == lp.name || trusted.subject == "*";
                let matches_key = entry_key_id
                    .as_deref()
                    .is_some_and(|kid| !trusted.key_id.is_empty() && trusted.key_id == kid)
                    || entry.pqc_pubkey.as_deref().is_some_and(|pk| {
                        !trusted.pubkey_hex.is_empty() && trusted.pubkey_hex == pk
                    });
                if matches_subject || matches_key {
                    findings.push(AuditFinding {
                        package: lp.name.clone(),
                        version: lp.version.clone(),
                        severity: AuditSeverity::Error,
                        code: "TRUST-REVOKED".to_string(),
                        message: format!(
                            "signing key `{}` is marked `revoked` in `{}`",
                            if !trusted.key_id.is_empty() {
                                trusted.key_id.as_str()
                            } else {
                                trusted.subject.as_str()
                            },
                            store_path.display()
                        ),
                        link: sec_link.clone(),
                    });
                }
            }
        }

        if let Some(trusted) = store.entries.get(&lp.name)
            && trusted.mode != "revoked"
        {
            match entry.pqc_pubkey.as_deref() {
                None => findings.push(AuditFinding {
                    package: lp.name.clone(),
                    version: lp.version.clone(),
                    severity: AuditSeverity::Error,
                    code: "TRUST-DOWNGRADE".to_string(),
                    message: format!(
                        "registry entry is unsigned, but key `{}` is pinned in `{}`",
                        trusted.key_id,
                        store_path.display()
                    ),
                    link: sec_link.clone(),
                }),
                Some(pk) if pk != trusted.pubkey_hex => findings.push(AuditFinding {
                    package: lp.name.clone(),
                    version: lp.version.clone(),
                    severity: AuditSeverity::Error,
                    code: "TRUST-MISMATCH".to_string(),
                    message: format!(
                        "signing key mismatch against `{}` (expected key `{}`)",
                        store_path.display(),
                        trusted.key_id
                    ),
                    link: sec_link.clone(),
                }),
                _ => {}
            }
        }
    }

    Ok(AuditReport {
        registry_used: reg_used_ref.display(),
        trust_store_path: store_path,
        packages_audited,
        findings,
    })
}

/// Extracts release notes for `version` from a Markdown changelog, falling back to the
/// leading summary lines if no matching heading is found.
fn extract_release_notes(changelog: &str, version: &str) -> String {
    let ver_clean = version.trim().trim_start_matches('v');
    let lines: Vec<&str> = changelog.lines().collect();
    let mut start_idx = None;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') && trimmed.contains(ver_clean) {
            start_idx = Some(idx);
            break;
        }
    }
    if let Some(start) = start_idx {
        let heading_level = lines[start]
            .trim()
            .bytes()
            .take_while(|&b| b == b'#')
            .count();
        let mut end = lines.len();
        for (idx, line) in lines.iter().enumerate().skip(start + 1) {
            let t = line.trim();
            let lvl = t.bytes().take_while(|&b| b == b'#').count();
            if lvl > 0 && lvl <= heading_level && t.len() > lvl {
                end = idx;
                break;
            }
        }
        return lines[start..end].join("\n").trim().to_string();
    }
    lines
        .into_iter()
        .take(15)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn read_installed_changelog(install_dir: &Path, version: &str) -> Option<String> {
    let configured = crate::depman::DependencyManifest::load(install_dir)
        .ok()
        .flatten()
        .and_then(|m| m.changelog);
    let candidate = configured
        .and_then(|rel| klx_syntax::resolve_contained_path(install_dir, &rel).ok())
        .or_else(|| {
            let p = install_dir.join("CHANGELOG.md");
            p.exists().then_some(p)
        })?;
    let raw = fs::read_to_string(candidate).ok()?;
    let notes = extract_release_notes(&raw, version);
    (!notes.is_empty()).then_some(notes)
}

/// Selectively updates locked dependencies in `vellyum.lock` (within their manifest SemVer
/// requirements) and installs the updated packages into `.kollyx/packages/`.
/// When `targets` is empty, all registry dependencies in `vellyum.toml` / `kollyx.klx` are checked.
pub fn update_packages(
    targets: &[String],
    plan: Option<&BuildPlan>,
    registries: &[KpmRegistry],
    base_dir: &Path,
    opts: &InstallOptions,
    dry_run: bool,
) -> Result<UpdateReport, Diagnostic> {
    if opts.locked {
        return Err(Diagnostic::error(
            "E0994",
            "kollyx update",
            Span::NONE,
            "cannot run `kollyx update` with `--locked`",
        )
        .with_hint("remove `--locked` to allow updating `vellyum.lock`"));
    }

    let (deps, non_registry) = collect_registry_deps(plan, base_dir)?;
    let lock = read_lockfile(base_dir);
    let (entries, _) = search_registry_with_mirrors(None, registries)?;

    let selected: Vec<String> = if targets.is_empty() {
        deps.keys().cloned().collect()
    } else {
        for t in targets {
            let (clean, _) = split_pkg_name_and_req(t);
            if !deps.contains_key(clean) && !non_registry.iter().any(|n| n == clean) {
                return Err(Diagnostic::error(
                    "E0975",
                    "kollyx update",
                    Span::NONE,
                    format!(
                        "package `{clean}` is not declared in `{}` or `kollyx.klx`",
                        crate::depman::MANIFEST_FILE
                    ),
                )
                .with_hint("run `kollyx install <pkg>` to add a new dependency"));
            }
        }
        targets
            .iter()
            .map(|t| split_pkg_name_and_req(t).0.to_string())
            .collect()
    };

    let mut skipped_non_registry = Vec::new();
    let mut planned: Vec<(String, Option<String>, String)> = Vec::new();
    for name in selected {
        let Some(req) = deps.get(&name) else {
            skipped_non_registry.push(name);
            continue;
        };
        let current = lock.get(&name).map(|lp| lp.version.clone());
        let Some(best) = entries
            .iter()
            .filter(|e| e.name == name && is_installable(e) && semver_matches(&e.version, req))
            .max_by(|a, b| cmp_semver_str(&a.version, &b.version))
        else {
            return Err(Diagnostic::error(
                "E0975",
                "kollyx update",
                Span::NONE,
                format!("no installable version of `{name}` satisfies `{req}`"),
            ));
        };
        if current.as_deref() != Some(best.version.as_str()) {
            planned.push((name, current, best.version.clone()));
        }
    }

    if dry_run {
        let changes = planned
            .into_iter()
            .map(|(name, from_version, to_version)| {
                let info = inspect_package_info(
                    &format!("{name}@={to_version}"),
                    registries,
                    base_dir,
                    opts.kem_secret_key.as_ref(),
                )
                .ok();
                let changelog_notes = info
                    .as_ref()
                    .and_then(|r| r.changelog_content.as_deref())
                    .map(|c| extract_release_notes(c, &to_version));
                UpdateChange {
                    name,
                    from_version,
                    to_version: to_version.clone(),
                    registry_used: info.map(|r| r.registry_used).unwrap_or_else(|| {
                        registries
                            .first()
                            .map(KpmRegistry::display)
                            .unwrap_or_default()
                    }),
                    changelog_notes,
                    warnings: Vec::new(),
                }
            })
            .collect();
        return Ok(UpdateReport {
            changes,
            skipped_non_registry,
            dry_run: true,
        });
    }

    let mut changes = Vec::new();
    for (name, from_version, to_version) in planned {
        let spec = format!("{name}@={to_version}");
        let reports = install_packages_with_options(Some(&spec), None, registries, base_dir, opts)?;
        if let Some(rep) = reports.into_iter().find(|r| r.name == name) {
            let changelog_notes = read_installed_changelog(&rep.install_dir, &rep.version);
            changes.push(UpdateChange {
                name,
                from_version,
                to_version: rep.version,
                registry_used: rep.registry_used,
                changelog_notes,
                warnings: rep.warnings,
            });
        }
    }

    Ok(UpdateReport {
        changes,
        skipped_non_registry,
        dry_run: false,
    })
}

/// Retracts (`yanked = true`) or restores (`undo = true`) a published version in a KPM registry,
/// optionally signing the retraction notice with the publisher's `SLH-DSA` key.
pub fn yank_package(
    spec: &str,
    _base_dir: &Path,
    opts: &YankOptions,
) -> Result<YankReport, Diagnostic> {
    let (raw_name, Some(raw_ver)) = split_pkg_name_and_req(spec) else {
        return Err(Diagnostic::error(
            "E0982",
            "kollyx yank",
            Span::NONE,
            format!(
                "`kollyx yank` requires an explicit version: `<name>@<version>` (got `{}`)",
                spec
            ),
        ));
    };
    let name = raw_name.trim().to_string();
    let version = raw_ver.trim().to_string();
    if name.is_empty() || version.is_empty() {
        return Err(Diagnostic::error(
            "E0982",
            "kollyx yank",
            Span::NONE,
            "invalid `<name>@<version>` specification for `kollyx yank`",
        ));
    }

    let (pqc_pubkey_hex, yank_sig_hex) = if let Some(sk) = &opts.signing_key {
        let msg = format!(
            "kollyx-yank-v1|{}|{}|{}|{}",
            name, version, !opts.undo, opts.reason
        );
        let sig = slh_sign(msg.as_bytes(), KOLLYX_PQC_CONTEXT, sk).map_err(|e| {
            Diagnostic::error(
                "E0982",
                "kollyx yank",
                Span::NONE,
                format!("SLH-DSA sign failed: {}", e),
            )
        })?;
        let pk: [u8; PK_BYTES] = sk[32..64].try_into().unwrap();
        (Some(bytes_to_hex(&pk)), Some(bytes_to_hex(&sig)))
    } else {
        (None, None)
    };

    let apply_to_reg = |reg: &KpmRegistry| -> Result<(), Diagnostic> {
        match reg {
            KpmRegistry::LocalDir(reg_dir) => apply_yank_local(
                reg_dir,
                &name,
                &version,
                !opts.undo,
                &opts.reason,
                pqc_pubkey_hex.as_deref(),
                yank_sig_hex.as_deref(),
            ),
            KpmRegistry::RemoteHttp(base_url) => yank_over_http(
                base_url,
                &name,
                &version,
                !opts.undo,
                &opts.reason,
                pqc_pubkey_hex.as_deref(),
                yank_sig_hex.as_deref(),
                opts.token.as_deref(),
            ),
        }
    };

    apply_to_reg(&opts.registry)?;
    let mut mirror_results = Vec::new();
    for m in &opts.mirrors {
        let r = apply_to_reg(m).map_err(|d| d.message);
        mirror_results.push((m.display(), r));
    }

    Ok(YankReport {
        name,
        version,
        yanked: !opts.undo,
        reason: opts.reason.clone(),
        pqc_signed: yank_sig_hex.is_some(),
        registry_display: opts.registry.display(),
        mirror_results,
    })
}

fn apply_yank_local(
    reg_dir: &Path,
    name: &str,
    version: &str,
    yanked: bool,
    reason: &str,
    pqc_pubkey: Option<&str>,
    yank_sig: Option<&str>,
) -> Result<(), Diagnostic> {
    let index_path = reg_dir.join("index.json");
    let mut entries = load_local_registry_index(&index_path);
    let Some(entry) = entries
        .iter_mut()
        .find(|e| e.name == name && e.version == version)
    else {
        return Err(Diagnostic::error(
            "E0982",
            "kollyx yank",
            Span::NONE,
            format!(
                "package `{}@{}` not found in registry `{}`",
                name,
                version,
                reg_dir.display()
            ),
        ));
    };

    // If package was published with a PQC public key, verify yank signature matches the publisher key
    if let (Some(orig_pk), Some(signer_pk), Some(sig_hex)) =
        (entry.pqc_pubkey.as_deref(), pqc_pubkey, yank_sig)
    {
        if orig_pk != signer_pk {
            return Err(Diagnostic::error(
                "E0983",
                "kollyx yank",
                Span::NONE,
                format!(
                    "PQC key mismatch: `{}@{}` was published by a different SLH-DSA key",
                    name, version
                ),
            ));
        }
        let pk_vec = hex_to_bytes(signer_pk)
            .map_err(|e| Diagnostic::error("E0983", "kollyx yank", Span::NONE, e))?;
        let pk: [u8; PK_BYTES] = pk_vec.try_into().map_err(|_| {
            Diagnostic::error("E0983", "kollyx yank", Span::NONE, "invalid pubkey len")
        })?;
        let sig = hex_to_bytes(sig_hex)
            .map_err(|e| Diagnostic::error("E0983", "kollyx yank", Span::NONE, e))?;
        let msg = format!("kollyx-yank-v1|{}|{}|{}|{}", name, version, yanked, reason);
        if !slh_verify(msg.as_bytes(), KOLLYX_PQC_CONTEXT, &sig, &pk) {
            return Err(Diagnostic::error(
                "E0983",
                "kollyx yank",
                Span::NONE,
                "invalid SLH-DSA yank signature",
            ));
        }
    }

    entry.yanked = yanked;
    entry.yank_reason = if yanked {
        Some(reason.to_string())
    } else {
        None
    };
    entry.yank_pqc_sig = if yanked {
        yank_sig.map(str::to_string)
    } else {
        None
    };
    let updated_entry = entry.clone();

    let meta_dest = reg_dir
        .join("packages")
        .join(name)
        .join(version)
        .join("kpm.json");
    if meta_dest.parent().is_some_and(|p| p.exists()) {
        let _ = fs::write(&meta_dest, render_kpm_entry_json(&updated_entry).as_bytes());
    }

    let index_json = render_registry_index_json(&entries);
    fs::write(&index_path, index_json.as_bytes())
        .map_err(|e| Diagnostic::file_error("E0971", &index_path, &e))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn yank_over_http(
    base_url: &str,
    name: &str,
    version: &str,
    yanked: bool,
    reason: &str,
    pqc_pubkey: Option<&str>,
    yank_sig: Option<&str>,
    token: Option<&str>,
) -> Result<(), Diagnostic> {
    // `--token`, then `KOLLYX_TOKEN`, then the token `kollyx login` saved for this registry.
    let resolved = crate::credentials::resolve_token(token, base_url).map(|(t, _)| t);
    let token = resolved.as_deref();
    if let Some(t) = token {
        crate::credentials::check_token(t).map_err(|why| {
            Diagnostic::error(
                "E0977",
                "kollyx yank",
                Span::NONE,
                format!("invalid registry token for `{}`: {}", base_url, why),
            )
        })?;
    }
    let url = format!("{}/api/yank", base_url);
    let body = format!(
        "{{\"name\":\"{}\",\"version\":\"{}\",\"yanked\":{},\"reason\":\"{}\",\"pqc_pubkey\":{},\"yank_pqc_sig\":{}}}",
        json_esc(name),
        json_esc(version),
        yanked,
        json_esc(reason),
        pqc_pubkey
            .map(|s| format!("\"{}\"", json_esc(s)))
            .unwrap_or_else(|| "null".to_string()),
        yank_sig
            .map(|s| format!("\"{}\"", json_esc(s)))
            .unwrap_or_else(|| "null".to_string()),
    );

    if url.starts_with("https://") {
        let headers = ["Content-Type: application/json".to_string()];
        let out = curl_post(&url, &headers, body.as_bytes(), token, "kollyx yank")?;
        if !out.status.success() {
            return Err(Diagnostic::error(
                "E0977",
                "kollyx yank",
                Span::NONE,
                format!(
                    "remote yank failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
            ));
        }
        return Ok(());
    }

    let (host_port, base_path) = parse_http_host_and_path(&url)?;
    let mut stream = TcpStream::connect(&host_port)
        .map_err(|e| Diagnostic::error("E0977", "kollyx yank", Span::NONE, e.to_string()))?;
    let auth_hdr = token
        .map(|t| format!("Authorization: Bearer {}\r\n", t))
        .unwrap_or_default();
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n{}",
        base_path,
        host_port,
        body.len(),
        auth_hdr,
        body
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| Diagnostic::error("E0977", "kollyx yank", Span::NONE, e.to_string()))?;
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    let resp_str = String::from_utf8_lossy(&resp);
    if !resp_str.starts_with("HTTP/1.1 200") && !resp_str.starts_with("HTTP/1.0 200") {
        return Err(Diagnostic::error(
            "E0977",
            "kollyx yank",
            Span::NONE,
            format!(
                "remote registry rejected yank: {}",
                resp_str.lines().next().unwrap_or("error")
            ),
        ));
    }
    Ok(())
}

/// Synchronizes all packages and papers from an upstream KPM registry into a local mirror directory.
pub fn sync_registry(from: &KpmRegistry, dest_dir: &Path) -> Result<SyncReport, Diagnostic> {
    let safe_dest = create_dir_all_sanitized(dest_dir)?;
    let upstream_entries = fetch_registry_index(from)?;
    let dest_dir = safe_dest.as_path();

    let mut synced_count = 0usize;
    let mut skipped_count = 0usize;
    let mut synced_items = Vec::new();

    for entry in &upstream_entries {
        let local_pkg = pkg_rel_path(&dest_dir.join("packages"), &entry.name)
            .join(&entry.version)
            .join(pkg_archive_filename(&entry.name, &entry.version));
        if local_pkg.exists()
            && let Ok(existing_bytes) = fs::read(&local_pkg)
        {
            let existing_blake3 = blake3_hex(&blake3_bytes(&existing_bytes));
            if !entry.blake3.is_empty() && existing_blake3 == entry.blake3 {
                skipped_count += 1;
                continue;
            }
        }

        let pkg_bytes = fetch_package_bytes(from, &entry.name, &entry.version)?;
        let actual_blake3 = blake3_hex(&blake3_bytes(&pkg_bytes));
        if !entry.blake3.is_empty() && actual_blake3 != entry.blake3 {
            return Err(Diagnostic::error(
                "E0974",
                "kollyx registry sync",
                Span::NONE,
                format!(
                    "BLAKE3 mismatch while mirroring `{}@{}` from `{}`",
                    entry.name,
                    entry.version,
                    from.display()
                ),
            ));
        }
        if let Some(expected_sha) = &entry.sha256 {
            let actual_sha = sha256_hex(&sha256_bytes(&pkg_bytes));
            if !expected_sha.is_empty() && actual_sha != *expected_sha {
                return Err(Diagnostic::error(
                    "E0974",
                    "kollyx registry sync",
                    Span::NONE,
                    format!(
                        "SHA-256 mismatch while mirroring `{}@{}` from `{}`",
                        entry.name,
                        entry.version,
                        from.display()
                    ),
                ));
            }
        }
        if let Err(reason) = verify_kpm_entry_pqc(entry) {
            return Err(Diagnostic::error(
                "E0974",
                "kollyx registry sync",
                Span::NONE,
                format!(
                    "PQC signature verification failed while mirroring `{}@{}` from `{}`: {}",
                    entry.name,
                    entry.version,
                    from.display(),
                    reason
                ),
            ));
        }

        let (unwrapped, _) = unwrap_vlypkg_payload(&pkg_bytes)
            .map_err(|e| Diagnostic::error("E0975", "kollyx registry sync", Span::NONE, e))?;
        let tar_bytes = decompress_gzip(&unwrapped)
            .map_err(|e| Diagnostic::error("E0975", "kollyx registry sync", Span::NONE, e))?;
        let payload = extract_ustar_archive(&tar_bytes);
        store_package_in_local_registry(dest_dir, entry, &pkg_bytes, &payload)?;

        synced_count += 1;
        synced_items.push(format!("{}@{}", entry.name, entry.version));
    }

    Ok(SyncReport {
        from_registry: from.display(),
        dest_dir: dest_dir.to_path_buf(),
        synced_count,
        skipped_count,
        synced_items,
    })
}

/// Dependency lockfile written next to `vellyum.toml` / `kollyx.klx`.
pub const LOCKFILE: &str = "vellyum.lock";
/// Pre-rename lockfile name, still read as a fallback when `vellyum.lock` does not exist.
const LEGACY_LOCKFILE: &str = "kpm.lock";

type LockTuple = (String, String, String, String, Vec<String>);

/// One pinned package in `vellyum.lock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    pub kind: String,
    /// Where it came from: registry URL/path, `git+<url>[#rev]` or `external:<src>`.
    pub registry: String,
    pub blake3: String,
    pub dependencies: Vec<String>,
}

fn load_lock_tuples(base_dir: &Path) -> BTreeMap<String, LockTuple> {
    let mut existing: BTreeMap<String, LockTuple> = BTreeMap::new();
    let mut path = base_dir.join(LOCKFILE);
    if !path.exists() {
        path = base_dir.join(LEGACY_LOCKFILE);
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return existing;
    };
    let mut cur: LockTuple = Default::default();
    let mut cur_name = String::new();
    let flush = |name: &mut String, cur: &mut LockTuple, map: &mut BTreeMap<String, LockTuple>| {
        if !name.is_empty() {
            map.insert(std::mem::take(name), std::mem::take(cur));
        }
        *cur = Default::default();
    };
    for line in raw.lines() {
        let t = line.trim();
        if t == "[[package]]" {
            flush(&mut cur_name, &mut cur, &mut existing);
        } else if let Some(v) = extract_toml_str(t, "name") {
            cur_name = v;
        } else if let Some(v) = extract_toml_str(t, "version") {
            cur.0 = v;
        } else if let Some(v) = extract_toml_str(t, "kind") {
            cur.1 = v;
        } else if let Some(v) = extract_toml_str(t, "registry") {
            cur.2 = v;
        } else if let Some(v) = extract_toml_str(t, "blake3") {
            cur.3 = v;
        } else if let Some(rest) = t
            .strip_prefix("dependencies")
            .and_then(|s| s.trim_start().strip_prefix('='))
        {
            let inner = rest.trim().trim_start_matches('[').trim_end_matches(']');
            cur.4 = inner
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    flush(&mut cur_name, &mut cur, &mut existing);
    existing
}

/// Reads `vellyum.lock` (falling back to the legacy `kpm.lock`) into a name-indexed map.
pub fn read_lockfile(base_dir: &Path) -> BTreeMap<String, LockedPackage> {
    load_lock_tuples(base_dir)
        .into_iter()
        .map(|(name, (version, kind, registry, blake3, dependencies))| {
            (
                name.clone(),
                LockedPackage {
                    name,
                    version,
                    kind,
                    registry,
                    blake3,
                    dependencies,
                },
            )
        })
        .collect()
}

pub(crate) fn update_kpm_lockfile(base_dir: &Path, installed: &[InstallReport]) {
    let lock_path = base_dir.join(LOCKFILE);
    let mut existing = load_lock_tuples(base_dir);

    for rep in installed {
        existing.insert(
            rep.name.clone(),
            (
                rep.version.clone(),
                rep.kind.clone(),
                rep.registry_used.clone(),
                rep.blake3.clone(),
                rep.dependencies.clone(),
            ),
        );
    }

    let mut out = String::from("# Vellyum Lockfile (vellyum.lock) — @generated\nversion = 1\n\n");
    for (name, (ver, kind, reg, b3, deps)) in existing {
        out.push_str("[[package]]\n");
        out.push_str(&format!("name = \"{}\"\n", name));
        out.push_str(&format!("version = \"{}\"\n", ver));
        out.push_str(&format!("kind = \"{}\"\n", kind));
        out.push_str(&format!("registry = \"{}\"\n", reg.replace('\\', "/")));
        out.push_str(&format!("blake3 = \"{}\"\n", b3));
        if !deps.is_empty() {
            let deps_arr = deps
                .iter()
                .map(|d| format!("\"{}\"", d))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!("dependencies = [{}]\n", deps_arr));
        }
        out.push('\n');
    }
    let _ = fs::write(lock_path, out.as_bytes());
}

fn extract_toml_str(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim();
    if rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2 {
        Some(rest[1..rest.len() - 1].to_string())
    } else {
        None
    }
}

// ============================================================================
// Built-in KPM HTTP Registry Server (`kollyx registry serve`)
// ============================================================================

pub fn serve_kpm_registry(reg_dir: &Path, port: u16, once: bool) -> Result<(), Diagnostic> {
    let _safe_reg = create_dir_all_sanitized(reg_dir)?;
    let addr = format!("127.0.0.1:{}", port);
    let listener = TcpListener::bind(&addr).map_err(|e| {
        Diagnostic::error(
            "E0976",
            "kollyx registry serve",
            Span::NONE,
            format!(
                "failed to bind Vellyum registry server on `http://{}`: {}",
                addr, e
            ),
        )
    })?;

    println!(
        "📦 Vellyum listening on http://{}\n   \
         ├─ Web Portal:   http://{}/\n   \
         ├─ Index API:    http://{}/api/index.json\n   \
         ├─ Publish API:  POST http://{}/publish\n   \
         └─ Storage Dir:  {}\n",
        addr,
        addr,
        addr,
        addr,
        reg_dir.display()
    );

    if once {
        return Ok(());
    }

    for stream in listener.incoming().flatten() {
        let dir = reg_dir.to_path_buf();
        std::thread::spawn(move || {
            handle_registry_request(stream, &dir);
        });
    }
    Ok(())
}

fn handle_registry_request(mut stream: TcpStream, reg_dir: &Path) {
    let mut raw = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => return,
            Ok(n) => {
                raw.extend_from_slice(&tmp[..n]);
                if let Some(pos) = find_bytes(&raw, b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if raw.len() > 65536 {
                    return;
                }
            }
            Err(_) => return,
        }
    }

    let header_str = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let first_line = header_str.lines().next().unwrap_or("GET / HTTP/1.1");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let raw_path = parts.next().unwrap_or("/").to_string();
    let path = raw_path.split('?').next().unwrap_or("/").to_string();

    let content_len = header_str
        .lines()
        .find_map(|l| {
            let lower = l.to_ascii_lowercase();
            lower
                .strip_prefix("content-length:")
                .and_then(|v| v.trim().parse::<usize>().ok())
        })
        .unwrap_or(0);

    while raw.len() < header_end + content_len {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&tmp[..n]),
        }
    }

    if method == "POST" && (path == "/publish" || path == "/api/publish") {
        let pqc_alg = extract_http_header(&header_str, "x-kollyx-pqc-alg");
        let pqc_pubkey = extract_http_header(&header_str, "x-kollyx-pqc-pubkey");
        let pqc_sig = extract_http_header(&header_str, "x-kollyx-pqc-sig");
        let body = &raw[header_end..(header_end + content_len).min(raw.len())];
        match ingest_published_archive(reg_dir, body, pqc_alg, pqc_pubkey, pqc_sig) {
            Ok(entry) => {
                let json = render_kpm_entry_json(&entry);
                write_http_response(&mut stream, "200 OK", "application/json", json.as_bytes());
            }
            Err(err) => {
                let msg = format!("{{\"error\": \"{}\"}}", err.replace('"', "\\\""));
                write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    msg.as_bytes(),
                );
            }
        }
        return;
    }

    if method == "POST" && path == "/api/yank" {
        let body = &raw[header_end..(header_end + content_len).min(raw.len())];
        let body_str = String::from_utf8_lossy(body);
        let name = extract_json_str(&body_str, "name").unwrap_or_default();
        let version = extract_json_str(&body_str, "version").unwrap_or_default();
        let reason = extract_json_str(&body_str, "reason").unwrap_or_default();
        let yanked = !body_str.contains("\"yanked\":false");
        let pk = extract_json_str(&body_str, "pqc_pubkey");
        let sig = extract_json_str(&body_str, "yank_pqc_sig");
        match apply_yank_local(
            reg_dir,
            &name,
            &version,
            yanked,
            &reason,
            pk.as_deref(),
            sig.as_deref(),
        ) {
            Ok(()) => {
                write_http_response(&mut stream, "200 OK", "application/json", b"{\"ok\":true}");
            }
            Err(d) => {
                let msg = format!("{{\"error\": \"{}\"}}", json_esc(&d.message));
                write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    msg.as_bytes(),
                );
            }
        }
        return;
    }

    if path == "/api/index.json" {
        let entries = load_local_registry_index(&reg_dir.join("index.json"));
        let json = render_registry_index_json(&entries);
        write_http_response(&mut stream, "200 OK", "application/json", json.as_bytes());
        return;
    }

    if let Some(rest) = path.as_str().strip_prefix("/api/packages/") {
        if let Some((name, file)) = rest.rsplit_once('/')
            && is_valid_pkg_name(name)
            && let Some(ver_file) = file.strip_suffix(".vlypkg")
        {
            let leaf = name.rsplit('/').next().unwrap_or(name);
            let ver = ver_file
                .strip_prefix(&format!("{leaf}-"))
                .or_else(|| ver_file.strip_prefix(&format!("{name}-")))
                .unwrap_or(ver_file);
            let pkg_path = pkg_rel_path(&reg_dir.join("packages"), name)
                .join(ver)
                .join(pkg_archive_filename(name, ver));
            if let Ok(bytes) = fs::read(&pkg_path) {
                write_http_response(&mut stream, "200 OK", "application/gzip", &bytes);
                return;
            }
        }
        write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain",
            b"Package Not Found",
        );
        return;
    }

    if let Some(rest) = path.as_str().strip_prefix("/papers/") {
        let segs: Vec<&str> = rest.trim_matches('/').split('/').collect();
        if segs.len() >= 2 {
            let name = segs[0];
            let ver = segs[1];
            let file_name = segs.get(2).copied().unwrap_or("paper.html");
            let file_path = reg_dir.join("papers").join(name).join(ver).join(file_name);
            if let Ok(bytes) = fs::read(&file_path) {
                let ctype = if file_name.ends_with(".pdf") {
                    "application/pdf"
                } else {
                    "text/html; charset=utf-8"
                };
                write_http_response(&mut stream, "200 OK", ctype, &bytes);
                return;
            }
        }
        write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain",
            b"Paper Not Found",
        );
        return;
    }

    if let Some((kind_filter, query)) = parse_registry_portal_route(&raw_path) {
        let entries = load_local_registry_index(&reg_dir.join("index.json"));
        let filtered = filter_registry_entries(&entries, kind_filter, &query);
        let html = render_registry_portal_html(&filtered, kind_filter, &query);
        write_http_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            html.as_bytes(),
        );
        return;
    }

    write_http_response(&mut stream, "404 Not Found", "text/plain", b"Not Found");
}

fn extract_http_header(headers: &str, name_lower: &str) -> Option<String> {
    headers.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name_lower) {
            let val = v.trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
        None
    })
}

/// Verifies a `.vlypkg` container and returns its payload and manifest.
/// `.vlypkg` is the only package format: anything without the `VLYPKG` header is rejected.
pub(crate) fn unwrap_vlypkg_payload(raw_bytes: &[u8]) -> Result<(Vec<u8>, String), String> {
    if !has_vlypkg_magic(raw_bytes) {
        return Err("not a `.vlypkg` container (missing `VLYPKG` header)".to_string());
    }
    let mut cursor = std::io::Cursor::new(raw_bytes);
    let mut payload = Vec::new();
    let decoded = read_and_verify_stream(&mut cursor, &mut payload).map_err(|e| e.to_string())?;
    Ok((payload, decoded.manifest_str))
}

fn ingest_published_archive(
    reg_dir: &Path,
    pkg_bytes: &[u8],
    pqc_alg: Option<String>,
    pqc_pubkey: Option<String>,
    pqc_sig: Option<String>,
) -> Result<KpmEntry, String> {
    let (unwrapped, manifest_str) = unwrap_vlypkg_payload(pkg_bytes)?;
    let tar_bytes = decompress_gzip(&unwrapped)?;
    let files = extract_ustar_archive(&tar_bytes);
    for (rel_path, _) in &files {
        if is_dangerous_package_file(rel_path) {
            return Err(format!(
                "rejected `.vlypkg` containing disallowed executable/script `{}`",
                rel_path
            ));
        }
    }
    let mut entry = parse_single_entry_json(&manifest_str)
        .ok_or_else(|| "invalid `kpm.json` manifest".to_string())?;
    entry.blake3 = blake3_hex(&blake3_bytes(pkg_bytes));
    entry.size_bytes = pkg_bytes.len();
    if pqc_sig.is_some() {
        entry.pqc_alg = pqc_alg.or_else(|| Some("SLH-DSA-SHA2-128s".to_string()));
        entry.pqc_pubkey = pqc_pubkey;
        entry.pqc_sig = pqc_sig;
    }
    verify_kpm_entry_pqc(&entry)?;
    store_package_in_local_registry(reg_dir, &entry, pkg_bytes, &files).map_err(|d| d.message)?;
    Ok(entry)
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
}

fn decode_query_component(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'+' {
            bytes.push(b' ');
            i += 1;
        } else if raw[i] == b'%'
            && i + 2 < raw.len()
            && let (Some(hi), Some(lo)) = (
                (raw[i + 1] as char).to_digit(16),
                (raw[i + 2] as char).to_digit(16),
            )
        {
            bytes.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            bytes.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn parse_registry_portal_route(raw_target: &str) -> Option<(Option<&'static str>, String)> {
    let (path_part, query_part) = raw_target
        .split_once('?')
        .map_or((raw_target, ""), |(p, q)| (p, q));
    let mut kind_filter = match path_part {
        "/" | "/search" => None,
        "/packages" => Some("package"),
        "/papers" => Some("paper"),
        _ => return None,
    };
    let mut q_val = String::new();
    for pair in query_part.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let decoded = decode_query_component(v);
        match k {
            "q" => q_val = decoded,
            "kind" | "type" => match decoded.trim().to_ascii_lowercase().as_str() {
                "pkg" | "package" => kind_filter = Some("package"),
                "paper" => kind_filter = Some("paper"),
                _ => {}
            },
            _ => {}
        }
    }
    let trimmed = q_val.trim().to_string();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("pkg:")
        .or_else(|| lower.strip_prefix("package:"))
    {
        kind_filter = Some("package");
        let offset = trimmed.len() - rest.len();
        q_val = trimmed[offset..].trim().to_string();
    } else if let Some(rest) = lower.strip_prefix("paper:") {
        kind_filter = Some("paper");
        let offset = trimmed.len() - rest.len();
        q_val = trimmed[offset..].trim().to_string();
    } else {
        q_val = trimmed;
    }
    Some((kind_filter, q_val))
}

fn filter_registry_entries(
    entries: &[KpmEntry],
    kind_filter: Option<&str>,
    query: &str,
) -> Vec<KpmEntry> {
    let needle = query.trim().to_ascii_lowercase();
    entries
        .iter()
        .filter(|e| kind_filter.is_none_or(|k| e.kind.eq_ignore_ascii_case(k)))
        .filter(|e| {
            needle.is_empty()
                || e.name.to_ascii_lowercase().contains(&needle)
                || e.title.to_ascii_lowercase().contains(&needle)
                || e.description.to_ascii_lowercase().contains(&needle)
                || e.authors
                    .iter()
                    .any(|a| a.to_ascii_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

fn render_registry_portal_html(
    entries: &[KpmEntry],
    kind_filter: Option<&str>,
    query: &str,
) -> String {
    let mut cards = String::new();
    for e in entries {
        let badge_cls = if e.kind == "paper" {
            "badge-paper"
        } else {
            "badge-pkg"
        };
        let paper_actions = if e.kind == "paper" {
            format!(
                "<a class=\"btn\" href=\"/papers/{n}/{v}/paper.html\" target=\"_blank\">🌐 Read Web-Paper</a>\
                 <a class=\"btn\" href=\"/papers/{n}/{v}/paper.pdf\" target=\"_blank\">📄 Open PDF</a>",
                n = e.name,
                v = e.version
            )
        } else {
            String::new()
        };
        let formal_pill = if e.formal_coverage_pct > 0 {
            format!(
                "<span class=\"pill ok\">✓ Formalized {}%</span>",
                e.formal_coverage_pct
            )
        } else {
            String::new()
        };
        let cas_pill = if e.cas_total > 0 {
            format!(
                "<span class=\"pill cas\">CAS {}/{}</span>",
                e.cas_passed, e.cas_total
            )
        } else {
            String::new()
        };
        let home_action = e
            .homepage
            .as_ref()
            .map(|h| {
                format!(
                    "<a class=\"btn\" href=\"{}\" target=\"_blank\" rel=\"noopener\">🔗 Home</a>",
                    html_esc(h)
                )
            })
            .unwrap_or_default();
        cards.push_str(&format!(
            r#"<article class="card">
  <div class="card-top">
    <div><span class="badge {badge_cls}">{kind}</span> <strong>{name}</strong> <code>v{ver}</code></div>
    <div class="pills">{formal_pill}{cas_pill}</div>
  </div>
  <h3>{title}</h3>
  <p>{desc}</p>
  <div class="meta">Authors: {authors} &bull; License: {lic} &bull; SHA-256: <code>{sha}…</code></div>
  <div class="actions">
    <code>kollyx install {name}@{ver}</code>
    <a class="btn" href="/api/packages/{name}/{name}-{ver}.vlypkg">⬇ .vlypkg</a>
    {home_action}
    {paper_actions}
  </div>
</article>"#,
            badge_cls = badge_cls,
            kind = e.kind.to_uppercase(),
            name = html_esc(&e.name),
            ver = html_esc(&e.version),
            formal_pill = formal_pill,
            cas_pill = cas_pill,
            title = html_esc(&e.title),
            desc = html_esc(&e.description),
            authors = html_esc(&e.authors.join(", ")),
            lic = html_esc(&e.license),
            sha = &e.blake3[..e.blake3.len().min(12)],
            home_action = home_action,
            paper_actions = paper_actions
        ));
    }
    if cards.is_empty() {
        cards = "<p class=\"empty\">No packages or papers published yet. Run <code>kollyx publish</code> to publish!</p>".to_string();
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Vellyum — Kollyx Package &amp; Paper Registry</title>
  <style>
    body {{ font-family: "Inter", system-ui, sans-serif; background: #0f172a; color: #f1f5f9; max-width: 960px; margin: 2.5rem auto; padding: 0 1.25rem; }}
    header {{ border-bottom: 1px solid #334155; padding-bottom: 1rem; margin-bottom: 2rem; }}
    h1 {{ margin: 0 0 0.3rem; font-size: 1.85rem; }}
    .sub {{ color: #94a3b8; font-size: 0.95rem; }}
    .card {{ background: #1e293b; border: 1px solid #334155; border-radius: 10px; padding: 1.25rem 1.4rem; margin-bottom: 1rem; }}
    .card-top {{ display: flex; justify-content: space-between; align-items: center; gap: 0.5rem; flex-wrap: wrap; }}
    .badge {{ font-size: 0.72rem; font-weight: 700; padding: 0.16rem 0.5rem; border-radius: 5px; margin-right: 0.4rem; }}
    .badge-paper {{ background: #2563eb; color: #fff; }}
    .badge-pkg {{ background: #0d9488; color: #fff; }}
    .pills {{ display: flex; gap: 0.4rem; }}
    .pill {{ font-size: 0.75rem; font-weight: 600; padding: 0.14rem 0.5rem; border-radius: 99px; }}
    .pill.ok {{ background: rgba(22, 163, 74, 0.22); color: #86efac; }}
    .pill.cas {{ background: rgba(59, 130, 246, 0.22); color: #93c5fd; }}
    h3 {{ margin: 0.6rem 0 0.35rem; font-size: 1.15rem; }}
    p {{ margin: 0 0 0.65rem; color: #cbd5e1; font-size: 0.92rem; }}
    .meta {{ font-size: 0.8rem; color: #94a3b8; margin-bottom: 0.85rem; }}
    .actions {{ display: flex; align-items: center; gap: 0.6rem; flex-wrap: wrap; }}
    .actions code {{ background: #0f172a; padding: 0.32rem 0.65rem; border-radius: 6px; font-size: 0.82rem; color: #38bdf8; }}
    .btn {{ background: #334155; color: #f8fafc; text-decoration: none; padding: 0.32rem 0.7rem; border-radius: 6px; font-size: 0.82rem; font-weight: 500; }}
    .btn:hover {{ background: #475569; }}
  </style>
</head>
<body>
  <header>
    <h1>📦 Kollyx Package &amp; Paper Registry</h1>
    <div class="sub">Vellyum registry for reusable <code>.klx</code> packages, preprints, PDFs, and verified proofs</div>
    <form class="search-bar" onsubmit="return submitVellyumSearch(event)" style="display:flex;gap:0.5rem;margin-top:1rem;flex-wrap:wrap;">
      <select id="vly-kind" style="background:#1e293b;color:#f1f5f9;border:1px solid #334155;border-radius:6px;padding:0.45rem 0.65rem;">
        <option value="" {sel_all}>All</option>
        <option value="packages" {sel_pkg}>Packages</option>
        <option value="papers" {sel_paper}>Papers</option>
      </select>
      <input id="vly-q" type="search" value="{query_val}" placeholder="Search packages or papers (e.g. kstd or pkg:kstd)..." style="flex:1;min-width:220px;background:#1e293b;color:#f1f5f9;border:1px solid #334155;border-radius:6px;padding:0.45rem 0.75rem;" />
      <button type="submit" class="btn">Search</button>
    </form>
  </header>
  <main>{cards}</main>
  <script>
  function submitVellyumSearch(e) {{
    e.preventDefault();
    const kindSel = document.getElementById('vly-kind').value;
    let q = (document.getElementById('vly-q').value || '').trim();
    if (q.toLowerCase().startsWith('pkg:')) {{
      window.location.href = '/packages' + (q.slice(4).trim() ? '?q=' + encodeURIComponent(q.slice(4).trim()) : '');
      return false;
    }}
    if (q.toLowerCase().startsWith('paper:')) {{
      window.location.href = '/papers' + (q.slice(6).trim() ? '?q=' + encodeURIComponent(q.slice(6).trim()) : '');
      return false;
    }}
    const base = kindSel ? '/' + kindSel : (q ? '/search' : '/');
    window.location.href = q ? base + '?q=' + encodeURIComponent(q) : base;
    return false;
  }}
  </script>
</body>
</html>"#,
        sel_all = if kind_filter.is_none() {
            "selected"
        } else {
            ""
        },
        sel_pkg = if kind_filter == Some("package") {
            "selected"
        } else {
            ""
        },
        sel_paper = if kind_filter == Some("paper") {
            "selected"
        } else {
            ""
        },
        query_val = html_esc(query),
        cards = cards
    )
}

// ============================================================================
// HTTP Client Helpers (Pure Rust std::net::TcpStream)
// ============================================================================

const HTTP_CACHE_TTL_SECS: u64 = 60;

fn http_disk_cache_dir(subdir: &str) -> PathBuf {
    let base = env::var_os("USERPROFILE")
        .and_then(|v| sanitize_env_path(&v))
        .or_else(|| env::var_os("HOME").and_then(|v| sanitize_env_path(&v)))
        .unwrap_or_else(env::temp_dir);
    base.join(".kollyx").join("cache").join(subdir)
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_http_disk_cache(subdir: &str, key_input: &str) -> Option<(u64, Option<String>, Vec<u8>)> {
    let dir = http_disk_cache_dir(subdir);
    let key = blake3_hex(&blake3_bytes(key_input.as_bytes()));
    let body = fs::read(dir.join(format!("{key}.json"))).ok()?;
    let meta = fs::read_to_string(dir.join(format!("{key}.meta"))).ok()?;
    let mut lines = meta.lines();
    let fetched_at = lines.next()?.trim().parse::<u64>().ok()?;
    let etag = lines
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some((fetched_at, etag, body))
}

fn write_http_disk_cache(
    subdir: &str,
    key_input: &str,
    fetched_at: u64,
    etag: Option<&str>,
    body: &[u8],
) {
    let dir = http_disk_cache_dir(subdir);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let key = blake3_hex(&blake3_bytes(key_input.as_bytes()));
    let _ = fs::write(dir.join(format!("{key}.json")), body);
    let meta = format!("{fetched_at}\n{}\n", etag.unwrap_or(""));
    let _ = fs::write(dir.join(format!("{key}.meta")), meta);
}

fn fetch_cached_http_body(subdir: &str, cache_key: &str, url: &str) -> Result<Vec<u8>, Diagnostic> {
    let bypass_cache = env::var_os("KOLLYX_NO_INDEX_CACHE")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let now = unix_now_secs();
    let cached = if bypass_cache {
        None
    } else {
        read_http_disk_cache(subdir, cache_key)
    };
    if let Some((fetched_at, _, ref body)) = cached
        && now.saturating_sub(fetched_at) < HTTP_CACHE_TTL_SECS
    {
        return Ok(body.clone());
    }
    let etag = cached.as_ref().and_then(|(_, e, _)| e.as_deref());
    match http_get_conditional(url, etag)? {
        ConditionalHttpResponse::NotModified => {
            if let Some((_, etag, body)) = cached {
                write_http_disk_cache(subdir, cache_key, now, etag.as_deref(), &body);
                return Ok(body);
            }
            http_get_bytes(url)
        }
        ConditionalHttpResponse::Ok { body, etag } => {
            if !bypass_cache {
                write_http_disk_cache(subdir, cache_key, now, etag.as_deref(), &body);
            }
            Ok(body)
        }
    }
}

fn fetch_registry_index(registry: &KpmRegistry) -> Result<Vec<KpmEntry>, Diagnostic> {
    match registry {
        KpmRegistry::LocalDir(dir) => Ok(load_local_registry_index(&dir.join("index.json"))),
        KpmRegistry::RemoteHttp(base_url) => {
            let url = format!("{}/api/index.json", base_url);
            let body = fetch_cached_http_body("index", base_url, &url)?;
            Ok(parse_registry_index_json(&String::from_utf8_lossy(&body)))
        }
    }
}

fn fetch_package_advisories(registry: &KpmRegistry, name: &str) -> Vec<SecurityAdvisory> {
    match registry {
        KpmRegistry::LocalDir(dir) => {
            let candidates = [
                pkg_rel_path(&dir.join("v1").join("packages"), name).join("advisories.json"),
                pkg_rel_path(&dir.join("packages"), name).join("advisories.json"),
            ];
            for path in candidates {
                if let Ok(raw) = fs::read_to_string(&path) {
                    return parse_advisories_json(&raw);
                }
            }
            Vec::new()
        }
        KpmRegistry::RemoteHttp(base_url) => {
            let url = advisories_endpoint_url(base_url, name);
            match fetch_cached_http_body("advisories", &url, &url) {
                Ok(body) => parse_advisories_json(&String::from_utf8_lossy(&body)),
                Err(_) => Vec::new(),
            }
        }
    }
}

fn fetch_package_bytes(
    registry: &KpmRegistry,
    name: &str,
    version: &str,
) -> Result<Vec<u8>, Diagnostic> {
    match registry {
        KpmRegistry::LocalDir(dir) => {
            let p = pkg_rel_path(&dir.join("packages"), name)
                .join(version)
                .join(pkg_archive_filename(name, version));
            fs::read(&p).map_err(|e| Diagnostic::file_error("E0973", &p, &e))
        }
        KpmRegistry::RemoteHttp(base_url) => http_get_bytes(&format!(
            "{}/api/packages/{}/{}",
            base_url,
            name,
            pkg_archive_filename(name, version)
        )),
    }
}

fn publish_over_http(
    base_url: &str,
    entry: &KpmEntry,
    pkg_bytes: &[u8],
    token: Option<&str>,
) -> Result<(), Diagnostic> {
    // `--token`, then `KOLLYX_TOKEN`, then the token `kollyx login` saved for this registry.
    let resolved = crate::credentials::resolve_token(token, base_url).map(|(t, _)| t);
    let token = resolved.as_deref();
    if let Some(t) = token {
        crate::credentials::check_token(t).map_err(|why| {
            Diagnostic::error(
                "E0977",
                "kollyx publish",
                Span::NONE,
                format!("invalid registry token for `{}`: {}", base_url, why),
            )
        })?;
    }
    let publish_url = format!("{}/publish", base_url.trim_end_matches('/'));
    if publish_url.starts_with("https://") {
        return curl_post_bytes(&publish_url, entry, pkg_bytes, token);
    }

    let (host_port, base_path) = parse_http_host_and_path(&publish_url)?;
    let mut stream = TcpStream::connect(&host_port).map_err(|e| {
        Diagnostic::error(
            "E0977",
            "kollyx publish",
            Span::NONE,
            format!(
                "failed to connect to Vellyum registry `{}`: {}",
                base_url, e
            ),
        )
    })?;
    let auth_hdr = token
        .map(|t| format!("Authorization: Bearer {}\r\n", t))
        .unwrap_or_default();
    let mut pqc_hdrs = String::new();
    if let Some(alg) = &entry.pqc_alg {
        pqc_hdrs.push_str(&format!("X-Kollyx-PQC-Alg: {}\r\n", alg));
    }
    if let Some(pk) = &entry.pqc_pubkey {
        pqc_hdrs.push_str(&format!("X-Kollyx-PQC-Pubkey: {}\r\n", pk));
    }
    if let Some(sig) = &entry.pqc_sig {
        pqc_hdrs.push_str(&format!("X-Kollyx-PQC-Sig: {}\r\n", sig));
    }
    let req_hdr = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/gzip\r\nContent-Length: {}\r\nX-Kpm-Name: {}\r\nX-Kpm-Version: {}\r\n{}{}Connection: close\r\n\r\n",
        base_path,
        host_port,
        pkg_bytes.len(),
        entry.name,
        entry.version,
        auth_hdr,
        pqc_hdrs
    );
    stream
        .write_all(req_hdr.as_bytes())
        .and_then(|_| stream.write_all(pkg_bytes))
        .map_err(|e| Diagnostic::error("E0977", "kollyx publish", Span::NONE, e.to_string()))?;

    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    let resp_str = String::from_utf8_lossy(&resp);
    if !resp_str.starts_with("HTTP/1.1 200") && !resp_str.starts_with("HTTP/1.0 200") {
        return Err(Diagnostic::error(
            "E0977",
            "kollyx publish",
            Span::NONE,
            format!(
                "remote registry rejected publish: {}",
                resp_str.lines().next().unwrap_or("error")
            ),
        ));
    }
    Ok(())
}

enum ConditionalHttpResponse {
    NotModified,
    Ok { body: Vec<u8>, etag: Option<String> },
}

fn parse_http_status_code(hdr_block: &str) -> Option<u16> {
    hdr_block
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .parse::<u16>()
        .ok()
}

fn http_get_conditional(
    url: &str,
    if_none_match: Option<&str>,
) -> Result<ConditionalHttpResponse, Diagnostic> {
    if url.starts_with("https://") {
        return curl_get_conditional(url, if_none_match);
    }

    let (host_port, path) = parse_http_host_and_path(url)?;
    let mut stream = TcpStream::connect(&host_port).map_err(|e| {
        Diagnostic::error(
            "E0977",
            "kollyx kpm",
            Span::NONE,
            format!("failed to connect to `{}`: {}", url, e),
        )
    })?;
    let inm_hdr = match if_none_match {
        Some(tag) => format!("If-None-Match: {}\r\n", tag),
        None => String::new(),
    };
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\n{}Connection: close\r\n\r\n",
        path, host_port, inm_hdr
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| Diagnostic::error("E0977", "kollyx kpm", Span::NONE, e.to_string()))?;
    let mut resp = Vec::new();
    stream
        .read_to_end(&mut resp)
        .map_err(|e| Diagnostic::error("E0977", "kollyx kpm", Span::NONE, e.to_string()))?;
    let pos = find_bytes(&resp, b"\r\n\r\n").ok_or_else(|| {
        Diagnostic::error(
            "E0977",
            "kollyx kpm",
            Span::NONE,
            "malformed HTTP response from registry",
        )
    })?;
    let hdr = String::from_utf8_lossy(&resp[..pos]);
    let status = parse_http_status_code(&hdr).unwrap_or(0);
    if status == 304 {
        return Ok(ConditionalHttpResponse::NotModified);
    }
    if status != 200 {
        return Err(Diagnostic::error(
            "E0977",
            "kollyx kpm",
            Span::NONE,
            format!(
                "registry returned `{}` for `{}`",
                hdr.lines().next().unwrap_or("error"),
                url
            ),
        ));
    }
    let etag = extract_http_header(&hdr, "etag");
    Ok(ConditionalHttpResponse::Ok {
        body: resp[pos + 4..].to_vec(),
        etag,
    })
}

pub(crate) fn http_get_bytes(url: &str) -> Result<Vec<u8>, Diagnostic> {
    match http_get_conditional(url, None)? {
        ConditionalHttpResponse::Ok { body, .. } => Ok(body),
        ConditionalHttpResponse::NotModified => Err(Diagnostic::error(
            "E0977",
            "kollyx kpm",
            Span::NONE,
            format!("unexpected 304 Not Modified for `{}`", url),
        )),
    }
}

fn curl_get_conditional(
    url: &str,
    if_none_match: Option<&str>,
) -> Result<ConditionalHttpResponse, Diagnostic> {
    let hdr_path = env::temp_dir().join(format!(
        "klx_curl_hdr_{}_{}.txt",
        std::process::id(),
        unix_now_secs()
    ));
    let mut cmd = Command::new("curl");
    cmd.args(["-sSL", "--max-time", "20", "-D"]);
    cmd.arg(&hdr_path);
    if let Some(tag) = if_none_match {
        cmd.args(["-H", &format!("If-None-Match: {}", tag)]);
    }
    cmd.arg(url);
    let output = cmd.output().map_err(|e| {
        let _ = fs::remove_file(&hdr_path);
        Diagnostic::error(
            "E0977",
            "kollyx kpm",
            Span::NONE,
            format!("failed to invoke `curl` for `{}`: {}", url, e),
        )
    })?;
    let hdr_raw = fs::read_to_string(&hdr_path).unwrap_or_default();
    let _ = fs::remove_file(&hdr_path);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Diagnostic::error(
            "E0977",
            "kollyx kpm",
            Span::NONE,
            format!("HTTPS GET `{}` failed: {}", url, stderr.trim()),
        ));
    }
    let last_hdr = hdr_raw
        .rsplit("\r\n\r\n")
        .chain(hdr_raw.rsplit("\n\n"))
        .find(|b| b.trim_start().starts_with("HTTP/"))
        .unwrap_or(&hdr_raw);
    let status = parse_http_status_code(last_hdr).unwrap_or(200);
    if status == 304 {
        return Ok(ConditionalHttpResponse::NotModified);
    }
    if !(200..300).contains(&status) {
        return Err(Diagnostic::error(
            "E0977",
            "kollyx kpm",
            Span::NONE,
            format!(
                "HTTPS GET `{}` returned `{}`",
                url,
                last_hdr.lines().next().unwrap_or("error")
            ),
        ));
    }
    let etag = extract_http_header(last_hdr, "etag");
    Ok(ConditionalHttpResponse::Ok {
        body: output.stdout,
        etag,
    })
}

/// The curl configuration that carries the bearer token. It is fed to
/// `curl --config -` on standard input, so the token never appears in the
/// process's arguments (which other users can list with `ps`).
fn curl_auth_config(token: Option<&str>) -> String {
    match token {
        Some(t) => format!(
            "header = \"Authorization: Bearer {}\"\n",
            t.replace('\\', "\\\\").replace('"', "\\\"")
        ),
        None => String::new(),
    }
}

/// POSTs `body` to `url` with `curl`. The token travels in a configuration
/// read from standard input; the body, which is not secret, is staged in a
/// temporary file that is removed afterwards.
fn curl_post(
    url: &str,
    headers: &[String],
    body: &[u8],
    token: Option<&str>,
    action: &'static str,
) -> Result<std::process::Output, Diagnostic> {
    let fail = |msg: String| Diagnostic::error("E0977", action, Span::NONE, msg);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let body_path =
        env::temp_dir().join(format!("kollyx-upload-{}-{nanos}.bin", std::process::id()));
    fs::write(&body_path, body)
        .map_err(|e| fail(format!("could not stage the request body: {e}")))?;

    let mut cmd = Command::new("curl");
    cmd.args([
        "-fsSL",
        "--noproxy",
        "127.0.0.1,localhost",
        "--max-time",
        "30",
        "-X",
        "POST",
    ]);
    for h in headers {
        cmd.arg("-H").arg(h);
    }
    cmd.arg("--config")
        .arg("-")
        .arg("--data-binary")
        .arg(format!("@{}", body_path.display()))
        .arg(url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let result = (|| {
        let mut child = cmd
            .spawn()
            .map_err(|e| fail(format!("failed to invoke `curl` for `{url}`: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(curl_auth_config(token).as_bytes())
                .map_err(|e| fail(format!("could not pass the token to `curl`: {e}")))?;
        }
        child.wait_with_output().map_err(|e| fail(e.to_string()))
    })();
    let _ = fs::remove_file(&body_path);
    result
}

fn curl_post_bytes(
    url: &str,
    entry: &KpmEntry,
    pkg_bytes: &[u8],
    token: Option<&str>,
) -> Result<(), Diagnostic> {
    let headers = [
        "Content-Type: application/gzip".to_string(),
        format!("X-Kpm-Name: {}", entry.name),
        format!("X-Kpm-Version: {}", entry.version),
    ];
    let output = curl_post(url, &headers, pkg_bytes, token, "kollyx publish")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Diagnostic::error(
            "E0977",
            "kollyx publish",
            Span::NONE,
            format!("HTTPS publish to `{}` failed: {}", url, stderr.trim()),
        ));
    }
    Ok(())
}

fn parse_http_host_and_path(url: &str) -> Result<(String, String), Diagnostic> {
    let without_scheme = url.strip_prefix("http://").ok_or_else(|| {
        Diagnostic::error(
            "E0977",
            "kollyx kpm",
            Span::NONE,
            format!(
                "remote Vellyum client supports `http://` registries (got `{}`)",
                url
            ),
        )
    })?;
    let (host, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/"),
    };
    let host_port = if host.contains(':') {
        host.to_string()
    } else {
        format!("{}:80", host)
    };
    Ok((host_port, path.to_string()))
}

// ============================================================================
// Minimal JSON Serialization & Parsing for `kpm.json` and `index.json`
// ============================================================================

pub fn render_kpm_entry_json(e: &KpmEntry) -> String {
    let authors_arr = e
        .authors
        .iter()
        .map(|a| format!("\"{}\"", json_esc(a)))
        .collect::<Vec<_>>()
        .join(", ");
    let kw_arr = e
        .keywords
        .iter()
        .map(|k| format!("\"{}\"", json_esc(k)))
        .collect::<Vec<_>>()
        .join(", ");
    let home_json = e
        .homepage
        .as_deref()
        .map(|h| format!("\"{}\"", json_esc(h)))
        .unwrap_or_else(|| "null".to_string());
    let opt_json = |v: &Option<String>| -> String {
        v.as_deref()
            .map(|s| format!("\"{}\"", json_esc(s)))
            .unwrap_or_else(|| "null".to_string())
    };
    let deps_json = e
        .dependencies
        .iter()
        .map(|(k, v)| format!("\"{}\": \"{}\"", json_esc(k), json_esc(v)))
        .collect::<Vec<_>>()
        .join(", ");
    let slices_json = e
        .slices
        .iter()
        .map(|(k, files)| {
            let arr = files
                .iter()
                .map(|f| format!("\"{}\"", json_esc(f)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("\"{}\": [{}]", json_esc(k), arr)
        })
        .collect::<Vec<_>>()
        .join(", ");
    let rec_json = e
        .kem_recipients
        .iter()
        .map(|r| {
            format!(
                "{{\"key_id\": \"{}\", \"kem_ct\": \"{}\", \"wrapped_cek\": \"{}\"}}",
                json_esc(&r.key_id),
                json_esc(&r.kem_ct_hex),
                json_esc(&r.wrapped_cek_hex)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{{\n  \"name\": \"{}\",\n  \"version\": \"{}\",\n  \"kind\": \"{}\",\n  \"title\": \"{}\",\n  \"description\": \"{}\",\n  \"authors\": [{}],\n  \"license\": \"{}\",\n  \"homepage\": {},\n  \"keywords\": [{}],\n  \"blake3\": \"{}\",\n  \"sha256\": {},\n  \"size_bytes\": {},\n  \"formal_coverage_pct\": {},\n  \"cas_passed\": {},\n  \"cas_total\": {},\n  \"dependencies\": {{{}}},\n  \"slices\": {{{}}},\n  \"yanked\": {},\n  \"yank_reason\": {},\n  \"yank_pqc_sig\": {},\n  \"yank_kind\": {},\n  \"security_status\": {},\n  \"blocked_reason\": {},\n  \"encrypted\": {},\n  \"kem_alg\": {},\n  \"kem_recipients\": [{}],\n  \"pqc_alg\": {},\n  \"pqc_pubkey\": {},\n  \"pqc_sig\": {}\n}}",
        json_esc(&e.name),
        json_esc(&e.version),
        json_esc(&e.kind),
        json_esc(&e.title),
        json_esc(&e.description),
        authors_arr,
        json_esc(&e.license),
        home_json,
        kw_arr,
        json_esc(&e.blake3),
        opt_json(&e.sha256),
        e.size_bytes,
        e.formal_coverage_pct,
        e.cas_passed,
        e.cas_total,
        deps_json,
        slices_json,
        e.yanked,
        opt_json(&e.yank_reason),
        opt_json(&e.yank_pqc_sig),
        opt_json(&e.yank_kind),
        opt_json(&e.security_status),
        opt_json(&e.blocked_reason),
        e.encrypted,
        opt_json(&e.kem_alg),
        rec_json,
        opt_json(&e.pqc_alg),
        opt_json(&e.pqc_pubkey),
        opt_json(&e.pqc_sig)
    )
}

pub fn render_registry_index_json(entries: &[KpmEntry]) -> String {
    let items: Vec<String> = entries.iter().map(render_kpm_entry_json).collect();
    format!(
        "{{\n  \"registry_version\": 1,\n  \"packages\": [\n{}\n  ]\n}}\n",
        items.join(",\n")
    )
}

fn load_local_registry_index(path: &Path) -> Vec<KpmEntry> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_registry_index_json(&raw)
}

fn split_json_array_objects<'a>(raw: &'a str, key: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let pat = format!("\"{}\"", key);
    let Some(arr_pos) = raw.find(&pat) else {
        return out;
    };
    let Some(open_b) = raw[arr_pos..].find('[') else {
        return out;
    };
    let mut cursor = arr_pos + open_b + 1;
    while cursor < raw.len() {
        let rest = &raw[cursor..];
        let trimmed = rest.trim_start();
        if trimmed.starts_with(']') {
            break;
        }
        let Some(obj_rel) = rest.find('{') else {
            break;
        };
        if rest[..obj_rel].contains(']') {
            break;
        }
        let obj_start = cursor + obj_rel;
        let mut depth = 0usize;
        let mut obj_end = None;
        let mut in_str = false;
        let mut esc = false;
        for (idx, ch) in raw[obj_start..].char_indices() {
            if esc {
                esc = false;
                continue;
            }
            if ch == '\\' && in_str {
                esc = true;
                continue;
            }
            if ch == '"' {
                in_str = !in_str;
            } else if !in_str {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                    if depth == 0 {
                        obj_end = Some(obj_start + idx + 1);
                        break;
                    }
                }
            }
        }
        let Some(end) = obj_end else {
            break;
        };
        out.push(&raw[obj_start..end]);
        cursor = end;
    }
    out
}

fn parse_registry_index_json(raw: &str) -> Vec<KpmEntry> {
    split_json_array_objects(raw, "packages")
        .into_iter()
        .filter_map(parse_single_entry_json)
        .collect()
}

/// Indexes registry entries by package name for `O(1)` lookups.
pub fn index_entries_by_name(entries: Vec<KpmEntry>) -> HashMap<String, Vec<KpmEntry>> {
    let mut map: HashMap<String, Vec<KpmEntry>> = HashMap::new();
    for entry in entries {
        map.entry(entry.name.clone()).or_default().push(entry);
    }
    map
}

fn index_entries_ref_by_name(entries: &[KpmEntry]) -> HashMap<&str, Vec<&KpmEntry>> {
    let mut map: HashMap<&str, Vec<&KpmEntry>> = HashMap::new();
    for entry in entries {
        map.entry(entry.name.as_str()).or_default().push(entry);
    }
    map
}

fn scan_json_str_end(s: &str, quote_start: usize) -> usize {
    let mut esc = false;
    for (rel, ch) in s[quote_start + 1..].char_indices() {
        if esc {
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return quote_start + 1 + rel + 1;
        }
    }
    s.len()
}

fn scan_json_compound_end(s: &str, start: usize, open_ch: char, close_ch: char) -> usize {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (rel, ch) in s[start..].char_indices() {
        if esc {
            esc = false;
            continue;
        }
        if ch == '\\' && in_str {
            esc = true;
            continue;
        }
        if ch == '"' {
            in_str = !in_str;
        } else if !in_str {
            if ch == open_ch {
                depth += 1;
            } else if ch == close_ch {
                depth -= 1;
                if depth == 0 {
                    return start + rel + 1;
                }
            }
        }
    }
    s.len()
}

/// Scans a JSON object in a single pass, invoking `on_field(key, raw_value)` for each top-level field.
fn scan_json_object_fields<'a>(obj: &'a str, mut on_field: impl FnMut(&'a str, &'a str)) {
    let Some(open) = obj.find('{') else {
        return;
    };
    let mut i = open + 1;
    let bytes = obj.as_bytes();
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'}' {
            break;
        }
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let key_end_with_quote = scan_json_str_end(obj, i);
        let key = &obj[i + 1..key_end_with_quote.saturating_sub(1)];
        i = key_end_with_quote;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b':' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let val_end = match bytes[i] {
            b'"' => scan_json_str_end(obj, i),
            b'{' => scan_json_compound_end(obj, i, '{', '}'),
            b'[' => scan_json_compound_end(obj, i, '[', ']'),
            _ => {
                let mut j = i;
                while j < bytes.len()
                    && bytes[j] != b','
                    && bytes[j] != b'}'
                    && !bytes[j].is_ascii_whitespace()
                {
                    j += 1;
                }
                j
            }
        };
        on_field(key, &obj[i..val_end]);
        i = val_end;
    }
}

fn parse_json_str_val(val: &str) -> Option<String> {
    let rest = val.trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut esc = false;
    for ch in rest[1..].chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn parse_json_str_array_val(val: &str) -> Vec<String> {
    let Some(open) = val.find('[') else {
        return Vec::new();
    };
    let Some(close) = val[open..].rfind(']') else {
        return Vec::new();
    };
    let inner = &val[open + 1..open + close];
    inner
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_json_str_map_val(val: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(open) = val.find('{') else {
        return map;
    };
    let Some(close) = val[open..].rfind('}') else {
        return map;
    };
    let inner = &val[open + 1..open + close];
    for pair in inner.split(',') {
        if let Some((k, v)) = pair.split_once(':') {
            let clean_k = k.trim().trim_matches('"').to_string();
            let clean_v = v.trim().trim_matches('"').to_string();
            if !clean_k.is_empty() {
                map.insert(clean_k, clean_v);
            }
        }
    }
    map
}

fn parse_json_str_list_map_val(val: &str) -> BTreeMap<String, Vec<String>> {
    let mut map = BTreeMap::new();
    let Some(open_brace) = val.find('{') else {
        return map;
    };
    let Some(end_brace) = val[open_brace..].rfind('}') else {
        return map;
    };
    let body = &val[open_brace + 1..open_brace + end_brace];
    let mut cur = 0usize;
    while let Some(rel) = body[cur..].find('"') {
        let k_start = cur + rel + 1;
        let Some(k_end_rel) = body[k_start..].find('"') else {
            break;
        };
        let k = body[k_start..k_start + k_end_rel].to_string();
        let after_k = &body[k_start + k_end_rel + 1..];
        let Some(lb) = after_k.find('[') else {
            break;
        };
        let Some(rb) = after_k[lb + 1..].find(']') else {
            break;
        };
        let arr_body = &after_k[lb + 1..lb + 1 + rb];
        let mut vals = Vec::new();
        for part in arr_body.split(',') {
            let trimmed = part.trim();
            if let Some(s) = trimmed.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
                vals.push(s.to_string());
            }
        }
        map.insert(k, vals);
        cur = k_start + k_end_rel + 1 + lb + 1 + rb + 1;
    }
    map
}

fn parse_kem_recipients_val(val: &str) -> Vec<KemRecipientSlot> {
    let mut out = Vec::new();
    let Some(lb) = val.find('[') else {
        return out;
    };
    let Some(rb) = val[lb + 1..].rfind(']') else {
        return out;
    };
    let arr = &val[lb + 1..lb + 1 + rb];
    let mut cursor = 0usize;
    while let Some(o_start_rel) = arr[cursor..].find('{') {
        let o_start = cursor + o_start_rel;
        let Some(o_end_rel) = arr[o_start..].find('}') else {
            break;
        };
        let slot_obj = &arr[o_start..o_start + o_end_rel + 1];
        let mut key_id = None;
        let mut kem_ct_hex = None;
        let mut wrapped_cek_hex = None;
        scan_json_object_fields(slot_obj, |k, v| match k {
            "key_id" => key_id = parse_json_str_val(v),
            "kem_ct" => kem_ct_hex = parse_json_str_val(v),
            "wrapped_cek" => wrapped_cek_hex = parse_json_str_val(v),
            _ => {}
        });
        if let (Some(key_id), Some(kem_ct_hex), Some(wrapped_cek_hex)) =
            (key_id, kem_ct_hex, wrapped_cek_hex)
        {
            out.push(KemRecipientSlot {
                key_id,
                kem_ct_hex,
                wrapped_cek_hex,
            });
        }
        cursor = o_start + o_end_rel + 1;
    }
    out
}

/// Parses a registry `/v1/packages/<name>/advisories` JSON payload in a single pass per object.
pub fn parse_advisories_json(raw: &str) -> Vec<SecurityAdvisory> {
    split_json_array_objects(raw, "advisories")
        .into_iter()
        .map(|obj| {
            let mut id = String::new();
            let mut kind = "vulnerability".to_string();
            let mut title = String::new();
            let mut cve_ids = Vec::new();
            let mut severity = String::new();
            let mut affected_versions = None;
            let mut patched_version = None;
            let mut locations = Vec::new();
            let mut is_private = false;

            scan_json_object_fields(obj, |k, v| match k {
                "id" => {
                    if let Some(s) = parse_json_str_val(v) {
                        id = s;
                    }
                }
                "kind" => {
                    if let Some(s) = parse_json_str_val(v) {
                        kind = s;
                    }
                }
                "title" => {
                    if let Some(s) = parse_json_str_val(v) {
                        title = s;
                    }
                }
                "cve_ids" => cve_ids = parse_json_str_array_val(v),
                "severity" => {
                    if let Some(s) = parse_json_str_val(v) {
                        severity = s;
                    }
                }
                "affected_versions" => affected_versions = parse_json_str_val(v),
                "patched_version" => patched_version = parse_json_str_val(v),
                "is_private" => is_private = v.trim() == "true",
                "locations" => {
                    let wrapped = format!("{{\"locations\":{}}}", v);
                    locations = split_json_array_objects(&wrapped, "locations")
                        .into_iter()
                        .map(|loc| {
                            let mut path = String::new();
                            let mut version = String::new();
                            let mut line = None;
                            let mut column = None;
                            scan_json_object_fields(loc, |lk, lv| match lk {
                                "path" => {
                                    if let Some(s) = parse_json_str_val(lv) {
                                        path = s;
                                    }
                                }
                                "version" => {
                                    if let Some(s) = parse_json_str_val(lv) {
                                        version = s;
                                    }
                                }
                                "line" => line = lv.trim().parse().ok(),
                                "column" => column = lv.trim().parse().ok(),
                                _ => {}
                            });
                            SecurityAdvisoryLocation {
                                path,
                                version,
                                line,
                                column,
                            }
                        })
                        .collect();
                }
                _ => {}
            });

            SecurityAdvisory {
                id,
                kind,
                title,
                cve_ids,
                severity,
                affected_versions,
                patched_version,
                locations,
                is_private,
            }
        })
        .collect()
}

fn compute_standalone_slices(payload: &[(String, Vec<u8>)]) -> BTreeMap<String, Vec<String>> {
    let mut slices = BTreeMap::new();
    for (rel_path, _) in payload {
        let norm = rel_path.replace('\\', "/");
        let norm = norm.trim_start_matches("./");
        if norm == "kollyx.klx" || norm.starts_with("docs/") || norm.starts_with("snapshots/") {
            continue;
        }
        let slice_name = if let Some(stem) = norm.strip_suffix(".kxp") {
            stem.to_string()
        } else if let Some(stem) = norm.strip_suffix(".klx") {
            stem.to_string()
        } else {
            continue;
        };
        if let Ok(selected) = select_sparse_files(payload, std::slice::from_ref(&slice_name), "") {
            let files: Vec<String> = selected
                .into_iter()
                .map(|(p, _)| p.clone())
                .filter(|p| {
                    let lower = p.to_ascii_lowercase();
                    !matches!(
                        p.as_str(),
                        "kpm.json" | "vellyum.toml" | "kollyx.klx" | "snapshots/index.tsv"
                    ) && !lower.starts_with("license")
                        && !lower.starts_with("readme")
                        && !lower.starts_with("changelog")
                })
                .collect();
            if !files.is_empty() {
                slices.insert(slice_name, files);
            }
        }
    }
    slices
}

fn parse_single_entry_json(obj: &str) -> Option<KpmEntry> {
    let mut name: Option<String> = None;
    let mut version: Option<String> = None;
    let mut kind: Option<String> = None;
    let mut title: Option<String> = None;
    let mut description = String::new();
    let mut authors = Vec::new();
    let mut license: Option<String> = None;
    let mut homepage = None;
    let mut keywords = Vec::new();
    let mut blake3 = String::new();
    let mut sha256 = None;
    let mut size_bytes = 0usize;
    let mut formal_coverage_pct = 0usize;
    let mut cas_passed = 0usize;
    let mut cas_total = 0usize;
    let mut dependencies = BTreeMap::new();
    let mut slices = BTreeMap::new();
    let mut yanked = false;
    let mut yank_reason = None;
    let mut yank_pqc_sig = None;
    let mut yank_kind = None;
    let mut security_status = None;
    let mut blocked_reason = None;
    let mut encrypted = false;
    let mut kem_alg = None;
    let mut kem_recipients = Vec::new();
    let mut pqc_alg = None;
    let mut pqc_pubkey = None;
    let mut pqc_sig = None;

    scan_json_object_fields(obj, |k, v| match k {
        "name" => name = parse_json_str_val(v),
        "version" => version = parse_json_str_val(v),
        "kind" => kind = parse_json_str_val(v),
        "title" => title = parse_json_str_val(v),
        "description" => {
            if let Some(s) = parse_json_str_val(v) {
                description = s;
            }
        }
        "authors" => authors = parse_json_str_array_val(v),
        "license" => license = parse_json_str_val(v),
        "homepage" => homepage = parse_json_str_val(v),
        "keywords" => keywords = parse_json_str_array_val(v),
        "blake3" => {
            if let Some(s) = parse_json_str_val(v) {
                blake3 = s;
            }
        }
        "sha256" => sha256 = parse_json_str_val(v),
        "size_bytes" => size_bytes = v.trim().parse().unwrap_or(0),
        "formal_coverage_pct" => formal_coverage_pct = v.trim().parse().unwrap_or(0),
        "cas_passed" => cas_passed = v.trim().parse().unwrap_or(0),
        "cas_total" => cas_total = v.trim().parse().unwrap_or(0),
        "dependencies" => dependencies = parse_json_str_map_val(v),
        "slices" => slices = parse_json_str_list_map_val(v),
        "yanked" => yanked = v.trim() == "true",
        "yank_reason" => yank_reason = parse_json_str_val(v),
        "yank_pqc_sig" => yank_pqc_sig = parse_json_str_val(v),
        "yank_kind" => yank_kind = parse_json_str_val(v),
        "security_status" => security_status = parse_json_str_val(v),
        "blocked_reason" => blocked_reason = parse_json_str_val(v),
        "encrypted" => encrypted = v.trim() == "true",
        "kem_alg" => kem_alg = parse_json_str_val(v),
        "kem_recipients" => kem_recipients = parse_kem_recipients_val(v),
        "pqc_alg" => pqc_alg = parse_json_str_val(v),
        "pqc_pubkey" => pqc_pubkey = parse_json_str_val(v),
        "pqc_sig" => pqc_sig = parse_json_str_val(v),
        _ => {}
    });

    let name = name?;
    let version = version.unwrap_or_else(|| "0.1.0".to_string());
    let kind = kind.unwrap_or_else(|| "package".to_string());
    let title = title.unwrap_or_else(|| name.clone());
    let license = license.unwrap_or_else(|| "MIT".to_string());

    Some(KpmEntry {
        name,
        version,
        kind,
        title,
        description,
        authors,
        license,
        homepage,
        keywords,
        blake3,
        sha256,
        size_bytes,
        formal_coverage_pct,
        cas_passed,
        cas_total,
        dependencies,
        slices,
        yanked,
        yank_reason,
        yank_pqc_sig,
        yank_kind,
        security_status,
        blocked_reason,
        encrypted,
        kem_alg,
        kem_recipients,
        pqc_alg,
        pqc_pubkey,
        pqc_sig,
    })
}

fn find_json_field_value<'a>(obj: &'a str, key: &str) -> Option<&'a str> {
    let mut search_from = 0usize;
    while let Some(rel) = obj[search_from..].find(key) {
        let start = search_from + rel;
        let end = start + key.len();
        let has_open_quote = start > 0 && obj.as_bytes()[start - 1] == b'"';
        let has_close_quote = obj.as_bytes().get(end) == Some(&b'"');
        if has_open_quote && has_close_quote {
            let trimmed = obj[end + 1..].trim_start();
            if let Some(after_colon) = trimmed.strip_prefix(':') {
                return Some(after_colon);
            }
        }
        search_from = end;
    }
    None
}

fn extract_json_str(obj: &str, key: &str) -> Option<String> {
    let rest = find_json_field_value(obj, key)?.trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut esc = false;
    for ch in rest[1..].chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

pub(crate) fn parse_klx_dependencies_fallback(klx_src: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(start) = klx_src.find("dependencies") else {
        return map;
    };
    let Some(open) = klx_src[start..].find('{') else {
        return map;
    };
    let Some(close) = klx_src[start + open..].find('}') else {
        return map;
    };
    let block = &klx_src[start + open + 1..start + open + close];
    for stmt in block.split(';') {
        if let Some((k, v)) = stmt.split_once(':') {
            let name = k.trim().trim_matches('"').to_string();
            let req = v.trim().trim_matches('"').to_string();
            if !name.is_empty() && !req.is_empty() {
                map.insert(name, req);
            }
        }
    }
    map
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
}

fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64, usize)> {
    let core = raw.trim().split(['-', '+']).next().unwrap_or("").trim();
    if core.is_empty() {
        return None;
    }
    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let major = parts[0].parse::<u64>().ok()?;
    let minor = parts
        .get(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let patch = parts
        .get(2)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    Some((major, minor, patch, parts.len()))
}

pub(crate) fn cmp_semver_str(a: &str, b: &str) -> std::cmp::Ordering {
    match (parse_semver_tuple(a), parse_semver_tuple(b)) {
        (Some((amaj, amin, ap, _)), Some((bmaj, bmin, bp, _))) => {
            (amaj, amin, ap).cmp(&(bmaj, bmin, bp))
        }
        _ => a.cmp(b),
    }
}

pub fn semver_matches(version_str: &str, req_str: &str) -> bool {
    let req = req_str.trim();
    if req.is_empty() || req == "*" {
        return true;
    }
    let Some((vmaj, vmin, vpat, _)) = parse_semver_tuple(version_str) else {
        return version_str == req;
    };
    let v = SemVer {
        major: vmaj,
        minor: vmin,
        patch: vpat,
    };

    for clause in req.split(',') {
        let c = clause.trim();
        if c.is_empty() || c == "*" {
            continue;
        }
        let ok = if let Some(rest) = c.strip_prefix('^') {
            if let Some((maj, min, pat, count)) = parse_semver_tuple(rest) {
                let lower = SemVer {
                    major: maj,
                    minor: min,
                    patch: pat,
                };
                let upper = if maj > 0 {
                    SemVer {
                        major: maj + 1,
                        minor: 0,
                        patch: 0,
                    }
                } else if min > 0 || count == 1 {
                    SemVer {
                        major: if count == 1 { 1 } else { 0 },
                        minor: if count == 1 { 0 } else { min + 1 },
                        patch: 0,
                    }
                } else {
                    SemVer {
                        major: 0,
                        minor: 0,
                        patch: pat + 1,
                    }
                };
                v >= lower && v < upper
            } else {
                false
            }
        } else if let Some(rest) = c.strip_prefix('~') {
            if let Some((maj, min, pat, count)) = parse_semver_tuple(rest) {
                let lower = SemVer {
                    major: maj,
                    minor: min,
                    patch: pat,
                };
                let upper = if count == 1 {
                    SemVer {
                        major: maj + 1,
                        minor: 0,
                        patch: 0,
                    }
                } else {
                    SemVer {
                        major: maj,
                        minor: min + 1,
                        patch: 0,
                    }
                };
                v >= lower && v < upper
            } else {
                false
            }
        } else if let Some(rest) = c.strip_prefix(">=") {
            parse_semver_tuple(rest).is_some_and(|(maj, min, pat, _)| {
                v >= SemVer {
                    major: maj,
                    minor: min,
                    patch: pat,
                }
            })
        } else if let Some(rest) = c.strip_prefix("<=") {
            parse_semver_tuple(rest).is_some_and(|(maj, min, pat, _)| {
                v <= SemVer {
                    major: maj,
                    minor: min,
                    patch: pat,
                }
            })
        } else if let Some(rest) = c.strip_prefix('>') {
            parse_semver_tuple(rest).is_some_and(|(maj, min, pat, _)| {
                v > SemVer {
                    major: maj,
                    minor: min,
                    patch: pat,
                }
            })
        } else if let Some(rest) = c.strip_prefix('<') {
            parse_semver_tuple(rest).is_some_and(|(maj, min, pat, _)| {
                v < SemVer {
                    major: maj,
                    minor: min,
                    patch: pat,
                }
            })
        } else if let Some(rest) = c.strip_prefix('=') {
            parse_semver_tuple(rest).is_some_and(|(maj, min, pat, _)| {
                v == SemVer {
                    major: maj,
                    minor: min,
                    patch: pat,
                }
            })
        } else {
            parse_semver_tuple(c).is_some_and(|(maj, min, pat, count)| match count {
                1 => vmaj == maj,
                2 => vmaj == maj && vmin == min,
                _ => vmaj == maj && vmin == min && vpat == pat,
            })
        };

        if !ok {
            return false;
        }
    }
    true
}

// ============================================================================
// Pure-Rust RFC 1952 GZIP Decompressor + POSIX USTAR Extractor
// ============================================================================

pub fn decompress_gzip(gz: &[u8]) -> Result<Vec<u8>, String> {
    if gz.len() < 18 || gz[0] != 0x1f || gz[1] != 0x8b || gz[2] != 0x08 {
        return Err("invalid GZIP header".to_string());
    }
    let flg = gz[3];
    let mut pos = 10usize;
    if (flg & 0x04) != 0 && pos + 2 <= gz.len() {
        let xlen = u16::from_le_bytes([gz[pos], gz[pos + 1]]) as usize;
        pos += 2 + xlen;
    }
    for flag_bit in [0x08u8, 0x10u8] {
        if (flg & flag_bit) != 0 {
            while pos < gz.len() && gz[pos] != 0 {
                pos += 1;
            }
            pos += 1;
        }
    }
    if (flg & 0x02) != 0 {
        pos += 2;
    }
    if pos >= gz.len() - 8 {
        return Err("truncated GZIP stream".to_string());
    }

    let deflate_slice = &gz[pos..gz.len() - 8];
    let isize_hint = u32::from_le_bytes([
        gz[gz.len() - 4],
        gz[gz.len() - 3],
        gz[gz.len() - 2],
        gz[gz.len() - 1],
    ]) as usize;
    let out = inflate_deflate_with_hint(deflate_slice, isize_hint.min(MAX_DECOMPRESSED_BYTES))?;

    let expected_crc = u32::from_le_bytes([
        gz[gz.len() - 8],
        gz[gz.len() - 7],
        gz[gz.len() - 6],
        gz[gz.len() - 5],
    ]);
    if crc32_ieee(&out) != expected_crc {
        return Err("GZIP CRC-32 checksum mismatch".to_string());
    }
    Ok(out)
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_pos: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_pos: 0,
        }
    }

    fn read_bit(&mut self) -> Result<u16, String> {
        if self.byte_pos >= self.data.len() {
            return Err("unexpected EOF in DEFLATE stream".to_string());
        }
        let bit = ((self.data[self.byte_pos] >> self.bit_pos) & 1) as u16;
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
        Ok(bit)
    }

    fn read_bits_lsb(&mut self, n: u8) -> Result<u16, String> {
        let mut v = 0u16;
        for i in 0..n {
            v |= self.read_bit()? << i;
        }
        Ok(v)
    }

    fn align_to_byte(&mut self) {
        if self.bit_pos > 0 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
    }
}

const MAX_DECOMPRESSED_BYTES: usize = 256 * 1024 * 1024; // 256 MiB anti-gzip-bomb limit

fn inflate_deflate_with_hint(data: &[u8], capacity_hint: usize) -> Result<Vec<u8>, String> {
    let mut br = BitReader::new(data);
    let mut out = Vec::with_capacity(capacity_hint);

    loop {
        let bfinal = br.read_bit()?;
        let btype = br.read_bits_lsb(2)?;

        match btype {
            0 => {
                br.align_to_byte();
                if br.byte_pos + 4 > br.data.len() {
                    return Err("truncated stored DEFLATE block".to_string());
                }
                let len =
                    u16::from_le_bytes([br.data[br.byte_pos], br.data[br.byte_pos + 1]]) as usize;
                br.byte_pos += 4;
                if br.byte_pos + len > br.data.len() {
                    return Err("truncated stored DEFLATE payload".to_string());
                }
                if out.len().saturating_add(len) > MAX_DECOMPRESSED_BYTES {
                    return Err(format!(
                        "decompressed `.vlypkg` payload exceeds {} bytes limit",
                        MAX_DECOMPRESSED_BYTES
                    ));
                }
                out.extend_from_slice(&br.data[br.byte_pos..br.byte_pos + len]);
                br.byte_pos += len;
            }
            1 => loop {
                let sym = read_fixed_lit_len(&mut br)?;
                if sym < 256 {
                    if out.len() >= MAX_DECOMPRESSED_BYTES {
                        return Err(format!(
                            "decompressed `.vlypkg` payload exceeds {} bytes limit",
                            MAX_DECOMPRESSED_BYTES
                        ));
                    }
                    out.push(sym as u8);
                } else if sym == 256 {
                    break;
                } else {
                    let length = decode_length_sym(&mut br, sym)?;
                    let dist_code = read_fixed_dist(&mut br)?;
                    let dist = decode_dist_sym(&mut br, dist_code)?;
                    if dist == 0 || dist > out.len() {
                        return Err("invalid LZ77 back-reference distance".to_string());
                    }
                    if out.len().saturating_add(length) > MAX_DECOMPRESSED_BYTES {
                        return Err(format!(
                            "decompressed `.vlypkg` payload exceeds {} bytes limit",
                            MAX_DECOMPRESSED_BYTES
                        ));
                    }
                    for _ in 0..length {
                        let b = out[out.len() - dist];
                        out.push(b);
                    }
                }
            },
            _ => return Err(format!("unsupported DEFLATE block type {}", btype)),
        }

        if bfinal == 1 {
            break;
        }
    }

    Ok(out)
}

fn read_fixed_lit_len(br: &mut BitReader) -> Result<u16, String> {
    // Read 7 bits MSB-first (RFC 1951 Section 3.2.6)
    let mut code = 0u16;
    for _ in 0..7 {
        code = (code << 1) | br.read_bit()?;
    }
    if code <= 0b001_0111 {
        return Ok(256 + code);
    }
    code = (code << 1) | br.read_bit()?;
    if code <= 0b1011_1111 {
        return Ok(code - 0x30);
    }
    if code <= 0b1100_0111 {
        return Ok(280 + (code - 0xC0));
    }
    code = (code << 1) | br.read_bit()?;
    Ok(144 + (code - 0x190))
}

fn read_fixed_dist(br: &mut BitReader) -> Result<u16, String> {
    let mut code = 0u16;
    for _ in 0..5 {
        code = (code << 1) | br.read_bit()?;
    }
    Ok(code)
}

fn decode_length_sym(br: &mut BitReader, sym: u16) -> Result<usize, String> {
    const BASE: &[(usize, u8)] = &[
        (3, 0),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
        (10, 0),
        (11, 1),
        (13, 1),
        (15, 1),
        (17, 1),
        (19, 2),
        (23, 2),
        (27, 2),
        (31, 2),
        (35, 3),
        (43, 3),
        (51, 3),
        (59, 3),
        (67, 4),
        (83, 4),
        (99, 4),
        (115, 4),
        (131, 5),
        (163, 5),
        (195, 5),
        (227, 5),
        (258, 0),
    ];
    let idx = (sym as usize).saturating_sub(257);
    let &(base, extra) = BASE
        .get(idx)
        .ok_or_else(|| "invalid length symbol".to_string())?;
    let add = if extra > 0 {
        br.read_bits_lsb(extra)? as usize
    } else {
        0
    };
    Ok(base + add)
}

fn decode_dist_sym(br: &mut BitReader, code: u16) -> Result<usize, String> {
    const DIST: &[(usize, u8)] = &[
        (1, 0),
        (2, 0),
        (3, 0),
        (4, 0),
        (5, 1),
        (7, 1),
        (9, 2),
        (13, 2),
        (17, 3),
        (25, 3),
        (33, 4),
        (49, 4),
        (65, 5),
        (97, 5),
        (129, 6),
        (193, 6),
        (257, 7),
        (385, 7),
        (513, 8),
        (769, 8),
        (1025, 9),
        (1537, 9),
        (2049, 10),
        (3073, 10),
        (4097, 11),
        (6145, 11),
        (8193, 12),
        (12289, 12),
        (16385, 13),
        (24577, 13),
    ];
    let &(base, extra) = DIST
        .get(code as usize)
        .ok_or_else(|| "invalid distance symbol".to_string())?;
    let add = if extra > 0 {
        br.read_bits_lsb(extra)? as usize
    } else {
        0
    };
    Ok(base + add)
}

pub fn extract_ustar_slices(tar: &[u8]) -> Vec<(String, &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 512 <= tar.len() {
        let hdr = &tar[pos..pos + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&hdr[..name_end]).to_string();
        let size_str = String::from_utf8_lossy(&hdr[124..136])
            .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
            .to_string();
        let size = usize::from_str_radix(&size_str, 8).unwrap_or(0);
        pos += 512;
        if pos + size > tar.len() {
            break;
        }
        out.push((name, &tar[pos..pos + size]));
        let rem = size % 512;
        pos += size + if rem == 0 { 0 } else { 512 - rem };
    }
    out
}

pub fn extract_ustar_archive(tar: &[u8]) -> Vec<(String, Vec<u8>)> {
    extract_ustar_slices(tar)
        .into_iter()
        .map(|(name, bytes)| (name, bytes.to_vec()))
        .collect()
}

/// Returns `true` if `rel_path` has a native executable, shared library, or OS script
/// extension that should never be extracted from or published inside a `.vlypkg` archive.
pub(crate) fn is_dangerous_package_file(rel_path: &str) -> bool {
    let lower = rel_path.trim().to_ascii_lowercase();
    const BLOCKED_EXTS: &[&str] = &[
        ".exe",
        ".dll",
        ".so",
        ".dylib",
        ".sys",
        ".drv",
        ".scr",
        ".msi",
        ".msix",
        ".bat",
        ".cmd",
        ".ps1",
        ".psm1",
        ".vbs",
        ".vbe",
        ".js",
        ".jse",
        ".wsf",
        ".wsh",
        ".hta",
        ".com",
        ".pif",
        ".cpl",
        ".appimage",
        ".deb",
        ".rpm",
        ".dmg",
    ];
    BLOCKED_EXTS.iter().any(|ext| lower.ends_with(ext))
}

pub fn split_pkg_name_and_req(spec: &str) -> (&str, Option<&str>) {
    let s = spec.trim();
    if let Some(after_at) = s.strip_prefix('@') {
        if let Some(slash) = after_at.find('/') {
            let after_slash = &after_at[slash + 1..];
            let sep_rel = match (after_slash.find(':'), after_slash.find('@')) {
                (Some(c), Some(a)) => Some(c.min(a)),
                (Some(c), None) => Some(c),
                (None, Some(a)) => Some(a),
                (None, None) => None,
            };
            if let Some(ver_rel) = sep_rel {
                let idx = 1 + slash + 1 + ver_rel;
                return (s[..idx].trim(), Some(s[idx + 1..].trim()));
            }
        }
        return (s, None);
    }
    let sep = match (s.find(':'), s.find('@')) {
        (Some(c), Some(a)) => Some(c.min(a)),
        (Some(c), None) => Some(c),
        (None, Some(a)) => Some(a),
        (None, None) => None,
    };
    match sep {
        Some(idx) => (s[..idx].trim(), Some(s[idx + 1..].trim())),
        None => (s, None),
    }
}

pub(crate) fn is_valid_pkg_name(name: &str) -> bool {
    if name.is_empty() || name.contains("..") || name.contains(['\\', ':']) {
        return false;
    }
    if let Some(rest) = name.strip_prefix('@') {
        let Some((scope, pkg)) = rest.split_once('/') else {
            return false;
        };
        return !scope.is_empty()
            && !pkg.is_empty()
            && !scope.contains(['/', '@'])
            && !pkg.contains(['/', '@']);
    }
    !name.contains(['/', '@'])
}

pub(crate) fn pkg_rel_path(base: &Path, name: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for seg in name.split('/').filter(|s| !s.is_empty()) {
        out.push(seg);
    }
    out
}

fn pkg_archive_filename(name: &str, version: &str) -> String {
    let leaf = name.rsplit('/').next().unwrap_or(name);
    format!("{leaf}-{version}.vlypkg")
}

fn pkg_flat_archive_filename(name: &str, version: &str) -> String {
    let flat = name.replace('/', "__");
    format!("{flat}-{version}.vlypkg")
}

fn sanitize_pkg_segment(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

fn sanitize_pkg_name(s: &str) -> String {
    if let Some(rest) = s.trim().strip_prefix('@')
        && let Some((scope, pkg)) = rest.split_once('/')
    {
        return format!(
            "@{}/{}",
            sanitize_pkg_segment(scope),
            sanitize_pkg_segment(pkg)
        );
    }
    sanitize_pkg_segment(s)
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn json_esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn html_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(json: &str) -> KpmEntry {
        parse_single_entry_json(json).unwrap()
    }

    #[test]
    fn yank_kinds_and_scans_decide_blocking() {
        let withdrawn = entry(
            r#"{"name":"kstd","version":"1.0.0","blake3":"aa","yanked":true,"yank_kind":"withdrawn"}"#,
        );
        assert_eq!(entry_block_reason(&withdrawn), None);
        assert!(!is_installable(&withdrawn));
        let legacy = entry(r#"{"name":"kstd","version":"1.0.0","yanked":true}"#);
        assert_eq!(entry_block_reason(&legacy), None);
        let security = entry(
            r#"{"name":"kstd","version":"1.0.0","yanked":true,"yank_kind":"security","yank_reason":"malware"}"#,
        );
        assert_eq!(entry_block_reason(&security).as_deref(), Some("malware"));
        let suspicious = entry(
            r#"{"name":"kstd","version":"1.0.0","yanked":false,"security_status":"suspicious"}"#,
        );
        assert!(entry_block_reason(&suspicious).is_some());
        assert!(!is_installable(&suspicious));
        let registry_block =
            entry(r#"{"name":"kstd","version":"1.0.0","blocked_reason":"taken down"}"#);
        assert_eq!(
            entry_block_reason(&registry_block).as_deref(),
            Some("taken down")
        );
        let clean = entry(r#"{"name":"kstd","version":"1.0.0","security_status":"clean"}"#);
        assert!(is_installable(&clean));
    }

    #[test]
    fn withdrawn_versions_need_a_pin_with_a_known_checksum() {
        assert_eq!(exact_pinned_version("=1.2.0"), Some("1.2.0"));
        assert_eq!(exact_pinned_version(" = 1.2.0-rc.1 "), Some("1.2.0-rc.1"));
        assert_eq!(exact_pinned_version("^1.2.0"), None);
        assert_eq!(exact_pinned_version("=1.2.0, <2"), None);
        assert_eq!(exact_pinned_version("1.2.0"), None);

        let with_sum = entry(r#"{"name":"kstd","version":"1.2.0","blake3":"b3","yanked":true}"#);
        let no_sum = entry(r#"{"name":"kstd","version":"1.2.0","yanked":true}"#);
        assert!(withdrawn_pin_allows(&with_sum, Some("1.2.0"), None));
        assert!(!withdrawn_pin_allows(&no_sum, Some("1.2.0"), None));
        assert!(!withdrawn_pin_allows(&with_sum, Some("1.3.0"), None));

        let lock = |version: &str, blake3: &str| LockedPackage {
            name: "kstd".into(),
            version: version.into(),
            kind: "package".into(),
            registry: "https://api.vellyum.com/packages".into(),
            blake3: blake3.into(),
            dependencies: Vec::new(),
        };
        assert!(withdrawn_pin_allows(
            &with_sum,
            None,
            Some(&lock("1.2.0", "b3"))
        ));
        assert!(!withdrawn_pin_allows(
            &with_sum,
            None,
            Some(&lock("1.2.0", "other"))
        ));
        assert!(!withdrawn_pin_allows(
            &with_sum,
            None,
            Some(&lock("1.2.0", ""))
        ));
        assert!(!withdrawn_pin_allows(
            &with_sum,
            None,
            Some(&lock("1.1.0", "b3"))
        ));
    }

    #[test]
    fn warnings_suggest_a_replacement_and_flag_skipped_blocked_versions() {
        let reg = KpmRegistry::RemoteHttp("https://api.vellyum.com/packages".into());
        let entries = vec![
            entry(
                r#"{"name":"kstd","version":"1.0.0","blake3":"a","yanked":true,"yank_reason":"broken build"}"#,
            ),
            entry(r#"{"name":"kstd","version":"1.1.0","blake3":"b"}"#),
            entry(
                r#"{"name":"kstd","version":"1.2.0","blake3":"c","security_status":"suspicious"}"#,
            ),
        ];
        let warnings = install_warnings(&reg, &entries, &entries, &entries[0], None);
        let yank = warnings.iter().find(|w| !w.security).unwrap();
        assert!(yank.message.contains("broken build"));
        assert!(yank.message.contains("`kstd@1.1.0`"));
        let security = warnings.iter().find(|w| w.security).unwrap();
        assert!(security.message.contains("kstd@1.2.0"));
        assert!(
            security
                .link
                .as_deref()
                .is_some_and(|l| l.ends_with("/package/kstd/verification/security?version=1.2.0"))
        );
    }

    #[test]
    fn security_links_point_at_the_web_ui_without_credentials() {
        if std::env::var_os("VELLYUM_WEB_URL").is_some() {
            return;
        }
        let web = |url: &str| registry_web_url(&KpmRegistry::RemoteHttp(url.into()));
        assert_eq!(
            web("https://api.vellyum.com/packages").as_deref(),
            Some("https://vellyum.com")
        );
        assert_eq!(
            web("http://localhost:8080").as_deref(),
            Some("http://localhost:5173")
        );
        assert_eq!(
            web("https://user:secret@api.vellyum.com/x").as_deref(),
            Some("https://vellyum.com")
        );
        assert_eq!(web("ftp://example.com"), None);
        assert_eq!(
            registry_web_url(&KpmRegistry::LocalDir(PathBuf::from("reg"))),
            None
        );
    }

    #[test]
    fn curl_config_escapes_the_token() {
        assert_eq!(curl_auth_config(None), "");
        assert_eq!(
            curl_auth_config(Some(r#"a"b\c"#)),
            "header = \"Authorization: Bearer a\\\"b\\\\c\"\n"
        );
    }

    /// `curl_post` sends the token from a config on stdin (never in argv), the
    /// body from a temporary file, and removes that file afterwards.
    #[test]
    fn curl_post_sends_the_token_without_putting_it_in_argv() {
        if Command::new("curl").arg("--version").output().is_err() {
            return; // curl is required by every HTTPS request; skip where it is absent.
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if raw.len() >= end + 4 + len || n == 0 {
                        break;
                    }
                } else if n == 0 {
                    break;
                }
            }
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            String::from_utf8_lossy(&raw).to_string()
        });
        let before: std::collections::BTreeSet<_> = fs::read_dir(env::temp_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .filter(|n| n.to_string_lossy().starts_with("kollyx-upload-"))
            .collect();
        let url = format!("http://127.0.0.1:{port}/publish");
        let out = curl_post(
            &url,
            &["X-Test: 1".into()],
            b"payload-bytes",
            Some("s3cret.Token"),
            "test",
        )
        .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let request = server.join().unwrap();
        assert!(
            request.contains("Authorization: Bearer s3cret.Token"),
            "{request}"
        );
        assert!(request.contains("X-Test: 1"), "{request}");
        assert!(request.ends_with("payload-bytes"), "{request}");
        let after: std::collections::BTreeSet<_> = fs::read_dir(env::temp_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .filter(|n| n.to_string_lossy().starts_with("kollyx-upload-"))
            .collect();
        assert!(after.is_subset(&before), "temporary body file left behind");
    }

    #[test]
    fn only_vlypkg_containers_are_accepted_as_packages() {
        // A bare `.tar.gz` (the old second format) is rejected, not installed.
        let bare = [0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00];
        let err = unwrap_vlypkg_payload(&bare).unwrap_err();
        assert!(err.contains("not a `.vlypkg` container"), "{err}");

        let encoded = encode_vlypkg_container(
            b"{\"name\":\"a\"}",
            b"gz",
            HashAlgorithm::Blake3,
            false,
            None,
        )
        .unwrap();
        let (payload, manifest) = unwrap_vlypkg_payload(&encoded).unwrap();
        assert_eq!(payload, b"gz");
        assert!(manifest.contains("\"a\""));
    }
    use klx_analyze::analyze_plan;
    use klx_eval::{EvalContext, Evaluator};
    use klx_resolve::resolve_plan;
    use klx_syntax::parse_str;

    #[test]
    fn publishes_and_installs_kollyx_packages_and_papers_via_local_kpm_registry() {
        let tmp_base = fs::canonicalize(env::temp_dir()).unwrap();
        let tmp_root = tmp_base.join("klx_kpm_e2e_test");
        assert!(tmp_root.starts_with(&tmp_base));
        let _ = fs::remove_dir_all(&tmp_root);
        let reg_dir = tmp_root.join("registry");
        let pkg_dir = tmp_root.join("comm_alg_pkg");
        let consumer_dir = tmp_root.join("consumer_paper");
        fs::create_dir_all(&pkg_dir).unwrap();
        fs::create_dir_all(&consumer_dir).unwrap();

        // 1. Create and publish a reusable `.klx` package
        let pkg_klx = r#"
            package comm-alg {
                version: "0.2.0";
                kind: "package";
                description: "Commutative algebra macros";
                authors: ["E. Noether"];
                license: "MIT";
                home: "https://kollyx.org/packages/comm-alg";
            }
            prelude exported ```tex
            \newcommand{\Spec}{\operatorname{Spec}}
            ```
        "#;
        let pkg_klx_path = pkg_dir.join("kollyx.klx");
        fs::write(&pkg_klx_path, pkg_klx).unwrap();
        let prog = parse_str(pkg_klx, "kollyx.klx").unwrap();
        let plan = Evaluator::new(EvalContext::default(), &pkg_dir, "kollyx.klx")
            .eval_program(&prog)
            .unwrap();
        let res = resolve_plan(&plan, pkg_klx, "kollyx.klx", &pkg_dir, false).unwrap();
        let (index, _) = analyze_plan(&plan, &pkg_dir).unwrap();

        let registry = KpmRegistry::LocalDir(reg_dir.clone());
        let (pqc_kp, _, _) = generate_and_save_pqc_keypair(&tmp_root.join("keys")).unwrap();
        let pub_rep = publish_project(
            &pkg_klx_path,
            &plan,
            &index,
            &res,
            &pkg_dir,
            &PublishOptions {
                kind_override: None,
                registry: registry.clone(),
                mirrors: Vec::new(),
                token: None,
                signing_key: Some(pqc_kp.secret_key),
                encrypt_for: Vec::new(),
                hash_alg: HashAlgorithm::Blake3,
                dry_run: false,
            },
        )
        .unwrap();
        assert_eq!(pub_rep.entry.name, "comm-alg");
        assert_eq!(pub_rep.entry.version, "0.2.0");
        assert_eq!(pub_rep.entry.pqc_alg.as_deref(), Some("SLH-DSA-SHA2-128s"));
        assert!(pub_rep.entry.pqc_sig.is_some());
        assert_eq!(
            pub_rep.entry.homepage.as_deref(),
            Some("https://kollyx.org/packages/comm-alg")
        );

        // 2. Search and install `comm-alg` into consumer project (verifies PQC signature)
        let found = search_registry(Some("comm-alg"), &registry).unwrap();
        assert_eq!(found.len(), 1);

        let installed =
            install_packages(Some("comm-alg@0.2.0"), None, &registry, &consumer_dir).unwrap();
        assert_eq!(installed.len(), 1);
        assert!(installed[0].pqc_verified);
        assert_eq!(
            installed[0].pqc_key_id.as_deref(),
            Some(pqc_kp.key_id().as_str())
        );
        assert!(
            consumer_dir
                .join(".kollyx/packages/comm-alg/0.2.0/kollyx.klx")
                .exists()
        );
        assert!(consumer_dir.join("vellyum.lock").exists());

        // 3. Consumer imports `pkg:comm-alg@0.2.0` and builds!
        let consumer_klx = r#"
            import "pkg:comm-alg@0.2.0" as ca;
            package my-paper {
                version: "1.0.0";
                kind: "paper";
                description: "Adic paper";
            }
            paper main {
                title: "Adic Paper";
                prelude: [ca.exported];
                outputs: [pdf, web-paper];
            }
        "#;
        let c_klx_path = consumer_dir.join("kollyx.klx");
        fs::write(&c_klx_path, consumer_klx).unwrap();
        let c_prog = parse_str(consumer_klx, "kollyx.klx").unwrap();
        let c_plan = Evaluator::new(EvalContext::default(), &consumer_dir, "kollyx.klx")
            .eval_program(&c_prog)
            .unwrap();
        let c_res =
            resolve_plan(&c_plan, consumer_klx, "kollyx.klx", &consumer_dir, false).unwrap();
        let (c_idx, _) = analyze_plan(&c_plan, &consumer_dir).unwrap();

        let paper_pub = publish_project(
            &c_klx_path,
            &c_plan,
            &c_idx,
            &c_res,
            &consumer_dir,
            &PublishOptions {
                kind_override: Some(PackageKind::Package),
                registry: registry.clone(),
                mirrors: Vec::new(),
                token: None,
                signing_key: None,
                encrypt_for: Vec::new(),
                hash_alg: HashAlgorithm::Sha256,
                dry_run: false,
            },
        )
        .unwrap();
        assert_eq!(paper_pub.entry.kind, "package");
        assert!(paper_pub.files_included.contains(&"kollyx.klx".to_string()));
        assert!(
            reg_dir
                .join("packages/my-paper/1.0.0/my-paper-1.0.0.vlypkg")
                .exists()
        );

        // 4. Test mirror failover: dead primary HTTP registry -> falls back to `reg_dir` mirror!
        let failover_dir = tmp_root.join("failover_consumer");
        fs::create_dir_all(&failover_dir).unwrap();
        let chain = vec![
            KpmRegistry::RemoteHttp("http://127.0.0.1:1".to_string()),
            registry.clone(),
        ];
        let failover_installed =
            install_packages_with_mirrors(Some("comm-alg@0.2.0"), None, &chain, &failover_dir)
                .expect("should fail over to working mirror");
        assert_eq!(failover_installed.len(), 1);
        assert_eq!(failover_installed[0].registry_used, registry.display());

        // 5. Test `sync_registry` mirroring both `package` and `paper` to a second registry directory
        let mirror_dir = tmp_root.join("mirror_registry");
        let sync_rep = sync_registry(&registry, &mirror_dir).expect("sync_registry should succeed");
        assert_eq!(sync_rep.synced_count, 2);
        assert!(
            mirror_dir
                .join("packages/my-paper/1.0.0/my-paper-1.0.0.vlypkg")
                .exists()
        );
        assert!(
            mirror_dir
                .join("packages/comm-alg/0.2.0/comm-alg-0.2.0.vlypkg")
                .exists()
        );

        // 6. Test SemVer ranges (`^0.2.0`, `~1.1`) & transitive dependency resolution
        let semver_reg_dir = tmp_root.join("semver_reg");
        let semver_reg = KpmRegistry::LocalDir(semver_reg_dir.clone());
        let leaf_dir = tmp_root.join("leaf_pkg");
        fs::create_dir_all(&leaf_dir).unwrap();
        let leaf_klx = r#"
            package leaf-math { version: "0.2.4"; kind: "package"; }
        "#;
        fs::write(leaf_dir.join("kollyx.klx"), leaf_klx).unwrap();
        let lp = parse_str(leaf_klx, "kollyx.klx").unwrap();
        let lplan = Evaluator::new(EvalContext::default(), &leaf_dir, "kollyx.klx")
            .eval_program(&lp)
            .unwrap();
        let lres = resolve_plan(&lplan, leaf_klx, "kollyx.klx", &leaf_dir, false).unwrap();
        let (lidx, _) = analyze_plan(&lplan, &leaf_dir).unwrap();
        publish_project(
            &leaf_dir.join("kollyx.klx"),
            &lplan,
            &lidx,
            &lres,
            &leaf_dir,
            &PublishOptions {
                kind_override: None,
                registry: semver_reg.clone(),
                mirrors: Vec::new(),
                token: None,
                signing_key: None,
                encrypt_for: Vec::new(),
                hash_alg: HashAlgorithm::Blake3,
                dry_run: false,
            },
        )
        .unwrap();

        let mid_dir = tmp_root.join("mid_pkg");
        fs::create_dir_all(&mid_dir).unwrap();
        let mid_klx = r#"
            package mid-alg { version: "1.1.3"; kind: "package"; }
            dependencies { leaf-math: "^0.2.0"; }
        "#;
        fs::write(mid_dir.join("kollyx.klx"), mid_klx).unwrap();
        let mp = parse_str(mid_klx, "kollyx.klx").unwrap();
        let mplan = Evaluator::new(EvalContext::default(), &mid_dir, "kollyx.klx")
            .eval_program(&mp)
            .unwrap();
        let mres = resolve_plan(&mplan, mid_klx, "kollyx.klx", &mid_dir, false).unwrap();
        let (midx, _) = analyze_plan(&mplan, &mid_dir).unwrap();
        publish_project(
            &mid_dir.join("kollyx.klx"),
            &mplan,
            &midx,
            &mres,
            &mid_dir,
            &PublishOptions {
                kind_override: None,
                registry: semver_reg.clone(),
                mirrors: Vec::new(),
                token: None,
                signing_key: None,
                encrypt_for: Vec::new(),
                hash_alg: HashAlgorithm::Blake3,
                dry_run: false,
            },
        )
        .unwrap();

        let trans_consumer = tmp_root.join("trans_consumer");
        fs::create_dir_all(&trans_consumer).unwrap();
        let trans_rep =
            install_packages(Some("mid-alg@~1.1"), None, &semver_reg, &trans_consumer).unwrap();
        assert_eq!(trans_rep.len(), 2);
        assert_eq!(trans_rep[0].name, "mid-alg");
        assert_eq!(trans_rep[0].version, "1.1.3");
        assert_eq!(trans_rep[1].name, "leaf-math");
        assert_eq!(trans_rep[1].version, "0.2.4");
        let lock_txt = fs::read_to_string(trans_consumer.join("vellyum.lock")).unwrap();
        assert!(lock_txt.contains("leaf-math@^0.2.0"));

        // 7. Test signed `yank_package` + install rejection
        let yank_rep = yank_package(
            "comm-alg@0.2.0",
            &tmp_root,
            &YankOptions {
                registry: registry.clone(),
                mirrors: Vec::new(),
                reason: "Superseded by 0.3.0 due to lemma typo".to_string(),
                signing_key: Some(pqc_kp.secret_key),
                token: None,
                undo: false,
            },
        )
        .unwrap();
        assert!(yank_rep.yanked);
        assert!(yank_rep.pqc_signed);

        let yanked_install =
            install_packages(Some("comm-alg@0.2.0"), None, &registry, &trans_consumer);
        assert!(yanked_install.is_err());

        // 7b. A withdrawn yank still installs when pinned: exact `=x.y.z` with a known checksum...
        let pinned =
            install_packages(Some("comm-alg@=0.2.0"), None, &registry, &trans_consumer).unwrap();
        let pinned_comm = pinned.iter().find(|r| r.name == "comm-alg").unwrap();
        assert_eq!(pinned_comm.version, "0.2.0");
        assert!(pinned_comm.warnings.iter().any(|w| !w.security
            && w.message.contains("was yanked")
            && w.message.contains("lemma typo")));
        // ...or by `vellyum.lock`, even with an open requirement.
        let locked = install_packages(Some("comm-alg"), None, &registry, &trans_consumer).unwrap();
        assert_eq!(
            locked
                .iter()
                .find(|r| r.name == "comm-alg")
                .unwrap()
                .version,
            "0.2.0"
        );
        // Without a pin it stays out of resolution.
        let fresh_dir = tmp_root.join("fresh_consumer");
        fs::create_dir_all(&fresh_dir).unwrap();
        assert!(install_packages(Some("comm-alg"), None, &registry, &fresh_dir).is_err());

        // 7c. A security block refuses the version even when it is pinned in the lockfile.
        let index_path = reg_dir.join("index.json");
        let mut index_entries =
            parse_registry_index_json(&fs::read_to_string(&index_path).unwrap());
        for e in index_entries
            .iter_mut()
            .filter(|e| e.name == "comm-alg" && e.version == "0.2.0")
        {
            e.yank_kind = Some("security".to_string());
            e.yank_reason = Some("credential stealer in build step".to_string());
        }
        fs::write(&index_path, render_registry_index_json(&index_entries)).unwrap();
        for spec in ["comm-alg@=0.2.0", "comm-alg"] {
            let blocked =
                install_packages(Some(spec), None, &registry, &trans_consumer).unwrap_err();
            assert_eq!(blocked.code, "E0986", "{spec}: {}", blocked.message);
            assert!(
                blocked.message.contains("credential stealer"),
                "{}",
                blocked.message
            );
        }

        // 8. Test ML-KEM-768 private encrypted package/paper for team recipients
        let (alice_kem, _, _) =
            generate_and_save_ml_kem_keypair(&tmp_root.join("alice_keys")).unwrap();
        let (bob_kem, _, _) = generate_and_save_ml_kem_keypair(&tmp_root.join("bob_keys")).unwrap();
        let (eve_kem, _, _) = generate_and_save_ml_kem_keypair(&tmp_root.join("eve_keys")).unwrap();

        let priv_reg_dir = tmp_root.join("priv_reg");
        let priv_reg = KpmRegistry::LocalDir(priv_reg_dir.clone());
        let priv_dir = tmp_root.join("priv_pkg");
        fs::create_dir_all(&priv_dir).unwrap();
        let priv_klx = r#"
            package secret-exam { version: "1.0.0"; kind: "paper"; description: "Confidential exam"; }
        "#;
        fs::write(priv_dir.join("kollyx.klx"), priv_klx).unwrap();
        let pp = parse_str(priv_klx, "kollyx.klx").unwrap();
        let pplan = Evaluator::new(EvalContext::default(), &priv_dir, "kollyx.klx")
            .eval_program(&pp)
            .unwrap();
        let pres = resolve_plan(&pplan, priv_klx, "kollyx.klx", &priv_dir, false).unwrap();
        let (pidx, _) = analyze_plan(&pplan, &priv_dir).unwrap();
        let priv_pub = publish_project(
            &priv_dir.join("kollyx.klx"),
            &pplan,
            &pidx,
            &pres,
            &priv_dir,
            &PublishOptions {
                kind_override: None,
                registry: priv_reg.clone(),
                mirrors: Vec::new(),
                token: None,
                signing_key: Some(pqc_kp.secret_key),
                encrypt_for: vec![alice_kem.encapsulation_key, bob_kem.encapsulation_key],
                hash_alg: HashAlgorithm::Blake3,
                dry_run: false,
            },
        )
        .unwrap();
        assert!(priv_pub.entry.encrypted);
        assert_eq!(priv_pub.entry.kem_alg.as_deref(), Some("ML-KEM-768"));
        assert_eq!(priv_pub.entry.kem_recipients.len(), 2);

        // Authorized team member (Bob) can install and decrypt
        let bob_dir = tmp_root.join("bob_consumer");
        fs::create_dir_all(&bob_dir).unwrap();
        let bob_inst = install_packages_with_kem(
            Some("secret-exam@1.0.0"),
            None,
            std::slice::from_ref(&priv_reg),
            &bob_dir,
            Some(&bob_kem.decapsulation_key),
        )
        .unwrap();
        assert_eq!(bob_inst.len(), 1);
        assert!(
            bob_dir
                .join(".kollyx/packages/secret-exam/1.0.0/kollyx.klx")
                .exists()
        );

        // Unauthorized user (Eve) is rejected
        let eve_dir = tmp_root.join("eve_consumer");
        fs::create_dir_all(&eve_dir).unwrap();
        let eve_inst = install_packages_with_kem(
            Some("secret-exam@1.0.0"),
            None,
            std::slice::from_ref(&priv_reg),
            &eve_dir,
            Some(&eve_kem.decapsulation_key),
        );
        assert!(eve_inst.is_err());

        // 9. Test Trust Store pinning, TOFU, and `--require-pqc`
        let trust_path = tmp_root.join("trusted_keys.toml");
        let (rogue_kp, _, _) = generate_and_save_pqc_keypair(&tmp_root.join("rogue_keys")).unwrap();

        // 9a. Unsigned package rejected when `require_pqc = true`
        let unsigned_err = install_packages_with_options(
            Some("leaf-math@0.2.4"),
            None,
            std::slice::from_ref(&semver_reg),
            &bob_dir,
            &InstallOptions {
                require_pqc: true,
                tofu: true,
                trust_store_path: Some(trust_path.clone()),
                kem_secret_key: None,
                locked: false,
                only: Vec::new(),
            },
        );
        assert!(unsigned_err.is_err());

        // 9b. TOFU pins `secret-exam`'s publisher SLH-DSA key on first install
        let tofu_ok = install_packages_with_options(
            Some("secret-exam@1.0.0"),
            None,
            std::slice::from_ref(&priv_reg),
            &bob_dir,
            &InstallOptions {
                require_pqc: true,
                tofu: true,
                trust_store_path: Some(trust_path.clone()),
                kem_secret_key: Some(bob_kem.decapsulation_key),
                locked: false,
                only: Vec::new(),
            },
        );
        assert!(tofu_ok.is_ok());
        let loaded_store = load_trust_store(&trust_path);
        assert_eq!(
            loaded_store
                .entries
                .get("secret-exam")
                .map(|e| e.key_id.as_str()),
            Some(pqc_kp.key_id().as_str())
        );

        // 9c. Rogue mirror re-signs `secret-exam` with a different SLH-DSA key -> Trust Store blocks it!
        let rogue_reg_dir = tmp_root.join("rogue_reg");
        let rogue_reg = KpmRegistry::LocalDir(rogue_reg_dir.clone());
        publish_project(
            &priv_dir.join("kollyx.klx"),
            &pplan,
            &pidx,
            &pres,
            &priv_dir,
            &PublishOptions {
                kind_override: None,
                registry: rogue_reg.clone(),
                mirrors: Vec::new(),
                token: None,
                signing_key: Some(rogue_kp.secret_key),
                encrypt_for: vec![bob_kem.encapsulation_key],
                hash_alg: HashAlgorithm::Blake3,
                dry_run: false,
            },
        )
        .unwrap();
        let rogue_err = install_packages_with_options(
            Some("secret-exam@1.0.0"),
            None,
            std::slice::from_ref(&rogue_reg),
            &bob_dir,
            &InstallOptions {
                require_pqc: true,
                tofu: true,
                trust_store_path: Some(trust_path),
                kem_secret_key: Some(bob_kem.decapsulation_key),
                locked: false,
                only: Vec::new(),
            },
        );
        assert!(rogue_err.is_err());

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn semver_range_matching_works() {
        assert!(semver_matches("0.2.4", "^0.2.0"));
        assert!(!semver_matches("0.3.0", "^0.2.0"));
        assert!(semver_matches("1.1.9", "~1.1"));
        assert!(!semver_matches("1.2.0", "~1.1"));
        assert!(semver_matches("2.0.0", ">=1.5.0, <2.1.0"));
        assert!(!semver_matches("2.1.0", ">=1.5.0, <2.1.0"));
    }

    #[test]
    fn sparse_only_install_extracts_requested_slice_and_local_deps() {
        let archive = vec![
            ("kpm.json".to_string(), b"{}".to_vec()),
            ("kollyx.klx".to_string(), b"package stdlib;".to_vec()),
            ("eq.kxp".to_string(), b"data Eq { refl: Eq; }".to_vec()),
            (
                "logic.kxp".to_string(),
                b"import \"./eq.kxp\";\ndata True: Prop { intro: True; }".to_vec(),
            ),
            (
                "real.kxp".to_string(),
                b"import \"./logic.kxp\";\ndefine Real: Type => Prop;".to_vec(),
            ),
            ("snapshots/logic.kxp.snapshot".to_string(), b"snap".to_vec()),
            ("snapshots/real.kxp.snapshot".to_string(), b"snap".to_vec()),
        ];

        let selected = select_sparse_files(&archive, &["logic".to_string()], "stdlib").unwrap();
        let names: Vec<&str> = selected.iter().map(|(p, _)| p.as_str()).collect();
        assert!(names.contains(&"logic.kxp"), "{names:?}");
        assert!(names.contains(&"eq.kxp"), "{names:?}");
        assert!(names.contains(&"snapshots/logic.kxp.snapshot"), "{names:?}");
        assert!(!names.contains(&"real.kxp"), "{names:?}");
        assert!(!names.contains(&"snapshots/real.kxp.snapshot"), "{names:?}");

        let err =
            select_sparse_files(&archive, &["nonexistent".to_string()], "stdlib").unwrap_err();
        assert_eq!(err.code, "E0974");

        let slices = compute_standalone_slices(&archive);
        assert_eq!(
            slices.get("eq").map(Vec::as_slice),
            Some(&["eq.kxp".to_string()][..])
        );
        assert_eq!(
            slices.get("logic").map(Vec::as_slice),
            Some(
                &[
                    "eq.kxp".to_string(),
                    "logic.kxp".to_string(),
                    "snapshots/logic.kxp.snapshot".to_string(),
                ][..]
            )
        );
        assert!(slices.contains_key("real"));
    }

    #[test]
    fn outdated_and_selective_update_respect_semver_and_security_status() {
        let tmp_base = fs::canonicalize(env::temp_dir()).unwrap();
        let tmp_root = tmp_base.join(format!("klx_outdated_update_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_root);
        let reg_dir = tmp_root.join("registry");
        let app_dir = tmp_root.join("app");
        fs::create_dir_all(&reg_dir).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        let publish_ver = |pkg_name: &str,
                           ver: &str,
                           yanked: bool,
                           yank_kind: Option<&str>,
                           sec: Option<&str>| {
            let klx_src = format!("package {pkg_name} {{ version: \"{ver}\"; }}\n");
            let tar = build_ustar_archive(&[("kollyx.klx", klx_src.as_bytes())]);
            let gz = compress_gzip(&tar);
            let vly = encode_vlypkg_container(
                format!("{{\"name\":\"{pkg_name}\",\"version\":\"{ver}\"}}").as_bytes(),
                &gz,
                HashAlgorithm::Blake3,
                false,
                None,
            )
            .unwrap();
            let pkg_b3 = blake3_hex(&blake3_bytes(&vly));
            let art_dir = reg_dir.join("packages").join(pkg_name).join(ver);
            fs::create_dir_all(&art_dir).unwrap();
            fs::write(art_dir.join(format!("{pkg_name}-{ver}.vlypkg")), &vly).unwrap();
            KpmEntry {
                name: pkg_name.to_string(),
                version: ver.to_string(),
                kind: "package".to_string(),
                title: pkg_name.to_string(),
                description: String::new(),
                authors: Vec::new(),
                license: "MIT".to_string(),
                homepage: None,
                keywords: Vec::new(),
                blake3: pkg_b3,
                sha256: None,
                size_bytes: vly.len(),
                formal_coverage_pct: 100,
                cas_passed: 0,
                cas_total: 0,
                dependencies: BTreeMap::new(),
                slices: BTreeMap::new(),
                yanked,
                yank_reason: yanked.then(|| "retracted".to_string()),
                yank_pqc_sig: None,
                yank_kind: yank_kind.map(str::to_string),
                security_status: sec.map(str::to_string),
                blocked_reason: None,
                encrypted: false,
                kem_alg: None,
                kem_recipients: Vec::new(),
                pqc_alg: None,
                pqc_pubkey: None,
                pqc_sig: None,
            }
        };

        let entries = vec![
            publish_ver("alpha", "1.0.0", false, None, Some("clean")),
            publish_ver("alpha", "1.2.0", false, None, Some("clean")),
            publish_ver("alpha", "2.0.0", false, None, Some("clean")),
            publish_ver("beta", "0.1.0", false, None, Some("clean")),
            publish_ver("beta", "0.1.5", false, None, Some("clean")),
            publish_ver("beta", "0.2.0", true, Some("withdrawn"), Some("suspicious")),
        ];
        fs::write(
            reg_dir.join("index.json"),
            render_registry_index_json(&entries),
        )
        .unwrap();

        let mut manifest = crate::depman::DependencyManifest::default();
        manifest.dependencies.insert(
            "alpha".to_string(),
            crate::depman::DependencySource::Registry("^1.0.0".to_string()),
        );
        manifest.dependencies.insert(
            "beta".to_string(),
            crate::depman::DependencySource::Registry("^0.1.0".to_string()),
        );
        manifest.save(&app_dir).unwrap();

        let reg = KpmRegistry::LocalDir(reg_dir.clone());
        let opts = InstallOptions::default();
        // Install initial 1.0.0 and 0.1.0 into vellyum.lock
        install_packages_with_options(
            Some("alpha@=1.0.0"),
            None,
            std::slice::from_ref(&reg),
            &app_dir,
            &opts,
        )
        .unwrap();
        install_packages_with_options(
            Some("beta@=0.1.0"),
            None,
            std::slice::from_ref(&reg),
            &app_dir,
            &opts,
        )
        .unwrap();

        let outdated = check_outdated_packages(None, std::slice::from_ref(&reg), &app_dir).unwrap();
        assert_eq!(outdated.packages.len(), 2);
        let alpha = outdated
            .packages
            .iter()
            .find(|p| p.name == "alpha")
            .unwrap();
        assert_eq!(alpha.current.as_deref(), Some("1.0.0"));
        assert_eq!(alpha.wanted.as_deref(), Some("1.2.0"));
        assert_eq!(alpha.latest.as_deref(), Some("2.0.0"));
        assert!(alpha.breaking);

        let beta = outdated.packages.iter().find(|p| p.name == "beta").unwrap();
        assert_eq!(beta.current.as_deref(), Some("0.1.0"));
        assert_eq!(beta.wanted.as_deref(), Some("0.1.5"));
        assert_eq!(beta.latest.as_deref(), Some("0.2.0"));
        assert!(beta.breaking);
        assert!(beta.latest_yanked);
        assert_eq!(beta.latest_security_status.as_deref(), Some("suspicious"));

        // Selective update of `alpha` only -> updates alpha to 1.2.0, leaves beta at 0.1.0
        let upd = update_packages(
            &["alpha".to_string()],
            None,
            std::slice::from_ref(&reg),
            &app_dir,
            &opts,
            false,
        )
        .unwrap();
        assert_eq!(upd.changes.len(), 1);
        assert_eq!(upd.changes[0].name, "alpha");
        assert_eq!(upd.changes[0].to_version, "1.2.0");

        let lock = read_lockfile(&app_dir);
        assert_eq!(lock.get("alpha").unwrap().version, "1.2.0");
        assert_eq!(lock.get("beta").unwrap().version, "0.1.0");

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn audit_lockfile_detects_security_yank_blocked_scan_and_revoked_keys() {
        let tmp_base = fs::canonicalize(env::temp_dir()).unwrap();
        let tmp_root = tmp_base.join(format!("klx_audit_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_root);
        let reg_dir = tmp_root.join("registry");
        let app_dir = tmp_root.join("app");
        fs::create_dir_all(&reg_dir).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        let trust_path = tmp_root.join("trusted_keys.toml");
        let mut store = TrustStore::default();
        store.entries.insert(
            "revoked_pkg".to_string(),
            TrustedKeyEntry {
                subject: "revoked_pkg".to_string(),
                key_id: "deadbeef12345678".to_string(),
                pubkey_hex: "00".repeat(PK_BYTES),
                mode: "revoked".to_string(),
            },
        );
        save_trust_store(&trust_path, &store).unwrap();

        let make_entry = |name: &str,
                          ver: &str,
                          b3: &str,
                          yanked: bool,
                          yank_kind: Option<&str>,
                          sec: Option<&str>,
                          blocked: Option<&str>| KpmEntry {
            name: name.to_string(),
            version: ver.to_string(),
            kind: "package".to_string(),
            title: name.to_string(),
            description: String::new(),
            authors: Vec::new(),
            license: "MIT".to_string(),
            homepage: None,
            keywords: Vec::new(),
            blake3: b3.to_string(),
            sha256: None,
            size_bytes: 10,
            formal_coverage_pct: 100,
            cas_passed: 0,
            cas_total: 0,
            dependencies: BTreeMap::new(),
            slices: BTreeMap::new(),
            yanked,
            yank_reason: yanked.then(|| "issue".to_string()),
            yank_pqc_sig: None,
            yank_kind: yank_kind.map(str::to_string),
            security_status: sec.map(str::to_string),
            blocked_reason: blocked.map(str::to_string),
            encrypted: false,
            kem_alg: None,
            kem_recipients: Vec::new(),
            pqc_alg: None,
            pqc_pubkey: None,
            pqc_sig: None,
        };

        let entries = vec![
            make_entry("clean_pkg", "1.0.0", "aa", false, None, Some("clean"), None),
            make_entry(
                "sec_yank",
                "1.0.0",
                "bb",
                true,
                Some("security"),
                Some("clean"),
                None,
            ),
            make_entry(
                "withdrawn_pkg",
                "1.0.0",
                "cc",
                true,
                Some("withdrawn"),
                Some("clean"),
                None,
            ),
            make_entry(
                "blocked_pkg",
                "1.0.0",
                "dd",
                false,
                None,
                Some("suspicious"),
                Some("taken down"),
            ),
            make_entry(
                "revoked_pkg",
                "1.0.0",
                "ee",
                false,
                None,
                Some("clean"),
                None,
            ),
        ];
        fs::write(
            reg_dir.join("index.json"),
            render_registry_index_json(&entries),
        )
        .unwrap();

        let make_lock_rep = |name: &str, b3: &str| InstallReport {
            name: name.to_string(),
            version: "1.0.0".to_string(),
            requested_req: None,
            kind: "package".to_string(),
            blake3: b3.to_string(),
            pqc_verified: false,
            pqc_key_id: None,
            registry_used: reg_dir.display().to_string(),
            install_dir: app_dir.clone(),
            files_extracted: 1,
            dependencies: Vec::new(),
            warnings: Vec::new(),
        };

        update_kpm_lockfile(
            &app_dir,
            &[
                make_lock_rep("clean_pkg", "aa"),
                make_lock_rep("sec_yank", "bb"),
                make_lock_rep("withdrawn_pkg", "cc"),
                make_lock_rep("blocked_pkg", "dd"),
                make_lock_rep("revoked_pkg", "ee"),
            ],
        );

        let reg = KpmRegistry::LocalDir(reg_dir);
        let report = audit_lockfile(&[reg], &app_dir, Some(&trust_path)).unwrap();
        assert_eq!(report.packages_audited, 5);
        assert!(report.has_errors());
        assert!(report.has_warnings());
        let codes: Vec<&str> = report.findings.iter().map(|f| f.code.as_str()).collect();
        assert!(codes.contains(&"SEC-YANK"), "{codes:?}");
        assert!(codes.contains(&"YANK-WITHDRAWN"), "{codes:?}");
        assert!(codes.contains(&"SEC-BLOCKED"), "{codes:?}");
        assert!(codes.contains(&"SEC-SUSPICIOUS"), "{codes:?}");
        assert!(codes.contains(&"TRUST-REVOKED"), "{codes:?}");
        assert!(!report.findings.iter().any(|f| f.package == "clean_pkg"));

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn inspect_package_info_reads_packaged_readme_slices_coverage_and_signature() {
        let tmp_base = fs::canonicalize(env::temp_dir()).unwrap();
        let tmp_root = tmp_base.join(format!("klx_info_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_root);
        let reg_dir = tmp_root.join("registry");
        let app_dir = tmp_root.join("app");
        let keys_dir = tmp_root.join("keys");
        fs::create_dir_all(&reg_dir).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        let (kp, _, _) = generate_and_save_pqc_keypair(&keys_dir).unwrap();
        let sk = kp.secret_key;

        let toml_bytes = b"[package]\nname = \"ring-kit\"\nversion = \"0.3.0\"\nreadme = \"docs/GUIDE.md\"\nchangelog = \"docs/CHANGES.md\"\n\n[slices]\nalgebra = [\"ring.kxp\"]\n";
        let readme_bytes = b"# Ring Kit\n\nVerified ring tactics.\n";
        let changelog_bytes =
            b"# Changelog\n\n## [0.3.0]\n- Added commutative ring tactic.\n\n## [0.2.0]\n- Initial release.\n";
        let klx_bytes = b"package ring-kit { version: \"0.3.0\"; }\n";
        let tar = build_ustar_archive(&[
            ("kollyx.klx", klx_bytes),
            ("vellyum.toml", toml_bytes),
            ("docs/GUIDE.md", readme_bytes),
            ("docs/CHANGES.md", changelog_bytes),
            ("ring.kxp", b"define id(x: Nat): Nat => x;"),
        ]);
        let gz = compress_gzip(&tar);
        let vly = encode_vlypkg_container(
            br#"{"name":"ring-kit","version":"0.3.0"}"#,
            &gz,
            HashAlgorithm::Blake3,
            false,
            None,
        )
        .unwrap();
        let b3 = blake3_hex(&blake3_bytes(&vly));
        let art_dir = reg_dir.join("packages").join("ring-kit").join("0.3.0");
        fs::create_dir_all(&art_dir).unwrap();
        fs::write(art_dir.join("ring-kit-0.3.0.vlypkg"), &vly).unwrap();

        let mut deps = BTreeMap::new();
        deps.insert("core-math".to_string(), "^0.2.0".to_string());
        let mut slices = BTreeMap::new();
        slices.insert("algebra".to_string(), vec!["ring.kxp".to_string()]);

        let mut entry = KpmEntry {
            name: "ring-kit".to_string(),
            version: "0.3.0".to_string(),
            kind: "package".to_string(),
            title: "Ring Kit".to_string(),
            description: "Ring lemmas".to_string(),
            authors: vec!["E. Noether".to_string()],
            license: "MIT".to_string(),
            homepage: None,
            keywords: vec!["algebra".to_string()],
            blake3: b3,
            sha256: None,
            size_bytes: vly.len(),
            formal_coverage_pct: 92,
            cas_passed: 4,
            cas_total: 5,
            dependencies: deps,
            slices,
            yanked: false,
            yank_reason: None,
            yank_pqc_sig: None,
            yank_kind: None,
            security_status: Some("clean".to_string()),
            blocked_reason: None,
            encrypted: false,
            kem_alg: None,
            kem_recipients: Vec::new(),
            pqc_alg: None,
            pqc_pubkey: None,
            pqc_sig: None,
        };
        sign_kpm_entry(&mut entry, &sk).unwrap();
        fs::write(
            reg_dir.join("index.json"),
            render_registry_index_json(&[entry]),
        )
        .unwrap();

        let reg = KpmRegistry::LocalDir(reg_dir);
        let rep = inspect_package_info("ring-kit@0.3.0", &[reg], &app_dir, None).unwrap();
        assert_eq!(rep.entry.name, "ring-kit");
        assert_eq!(rep.entry.formal_coverage_pct, 92);
        assert_eq!(rep.entry.cas_passed, 4);
        assert_eq!(rep.entry.cas_total, 5);
        assert_eq!(rep.pqc_signature_valid, Some(true));
        assert!(rep.pqc_key_id.is_some());
        assert_eq!(
            rep.entry.dependencies.get("core-math").map(String::as_str),
            Some("^0.2.0")
        );
        assert_eq!(
            rep.slices.get("algebra").map(Vec::as_slice),
            Some(&["ring.kxp".to_string()][..])
        );
        assert_eq!(rep.readme_path.as_deref(), Some("docs/GUIDE.md"));
        assert!(
            rep.readme_content
                .as_deref()
                .unwrap()
                .contains("Verified ring tactics.")
        );
        assert_eq!(rep.changelog_path.as_deref(), Some("docs/CHANGES.md"));
        let cl = rep.changelog_content.as_deref().unwrap();
        let notes = extract_release_notes(cl, "0.3.0");
        assert!(notes.contains("Added commutative ring tactic."), "{notes}");
        assert!(!notes.contains("Initial release."), "{notes}");
        // Must not extract/install into `.kollyx/packages/`
        assert!(!app_dir.join(".kollyx").join("packages").exists());

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn advisories_endpoint_blocks_vulnerable_latest_and_pinned_versions_before_download() {
        assert_eq!(
            advisories_endpoint_url("https://api.vellyum.com/packages", "@acme/algebra"),
            "https://api.vellyum.com/v1/packages/@acme/algebra/advisories"
        );
        assert_eq!(
            advisories_endpoint_url("https://api.vellyum.com", "@acme/algebra"),
            "https://api.vellyum.com/v1/packages/@acme/algebra/advisories"
        );

        let raw_advisories = r#"{
  "advisories": [
    {
      "id": "5badc4d9-0785-4143-ab41-28e49e961755",
      "kind": "vulnerability",
      "title": "Unsound ring simplification",
      "cve_ids": ["CVE-2026-1234", "CVE-2026-5678"],
      "severity": "critical",
      "locations": [
        { "line": 19, "path": "algebra.kxp", "column": 1, "version": "0.1.4" }
      ],
      "created_at": "2026-12-06T13:39:30.455973+00:00",
      "created_by": "kremilly",
      "is_private": false,
      "patched_version": "0.1.5",
      "affected_versions": "<= 0.1.4"
    }
  ]
}"#;
        let parsed = parse_advisories_json(raw_advisories);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "5badc4d9-0785-4143-ab41-28e49e961755");
        assert_eq!(parsed[0].cve_ids, vec!["CVE-2026-1234", "CVE-2026-5678"]);
        assert_eq!(parsed[0].locations.len(), 1);
        assert_eq!(parsed[0].locations[0].path, "algebra.kxp");
        assert_eq!(parsed[0].locations[0].line, Some(19));

        let tmp_root =
            std::env::temp_dir().join(format!("klx_advisories_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_root);
        let reg_dir = tmp_root.join("reg");
        let app_dir = tmp_root.join("app");
        fs::create_dir_all(&app_dir).unwrap();

        // Write index.json with 0.1.4 and NO `.vlypkg` archive file so any attempt
        // to download it would fail with E0973 instead of E0986.
        fs::create_dir_all(&reg_dir).unwrap();
        fs::write(
            reg_dir.join("index.json"),
            r#"{"packages":[{"name":"@acme/algebra","version":"0.1.4","kind":"package","blake3":"aa"}]}"#,
        )
        .unwrap();
        let reg = KpmRegistry::LocalDir(reg_dir.clone());

        let adv_path = pkg_rel_path(&reg_dir.join("v1").join("packages"), "@acme/algebra")
            .join("advisories.json");
        fs::create_dir_all(adv_path.parent().unwrap()).unwrap();
        fs::write(&adv_path, raw_advisories).unwrap();

        // 1) Installing without a version (resolves latest = 0.1.4) must block before download.
        let err_latest = install_packages_with_options(
            Some("@acme/algebra"),
            None,
            std::slice::from_ref(&reg),
            &app_dir,
            &InstallOptions::default(),
        )
        .unwrap_err();
        assert_eq!(err_latest.code, "E0986");
        assert!(
            err_latest.message.contains("Unsound ring simplification"),
            "{err_latest:?}"
        );
        assert!(
            err_latest.message.contains("CVE-2026-1234"),
            "{err_latest:?}"
        );
        assert!(
            err_latest.message.contains("CVE-2026-5678"),
            "{err_latest:?}"
        );

        // 2) Installing with explicit `:0.1.4` must also block before download.
        let err_pinned = install_packages_with_options(
            Some("@acme/algebra:0.1.4"),
            None,
            std::slice::from_ref(&reg),
            &app_dir,
            &InstallOptions::default(),
        )
        .unwrap_err();
        assert_eq!(err_pinned.code, "E0986");
        assert!(
            err_pinned.message.contains("CVE-2026-1234"),
            "{err_pinned:?}"
        );

        // 3) Check advisory web link generation for RemoteHttp.
        let remote_reg = KpmRegistry::RemoteHttp("https://api.vellyum.com/packages".to_string());
        let dummy_entry = KpmEntry {
            name: "@acme/algebra".to_string(),
            version: "0.1.4".to_string(),
            kind: "package".to_string(),
            title: String::new(),
            description: String::new(),
            authors: vec![],
            license: "MIT".to_string(),
            homepage: None,
            keywords: vec![],
            blake3: String::new(),
            sha256: None,
            size_bytes: 0,
            formal_coverage_pct: 100,
            cas_passed: 0,
            cas_total: 0,
            dependencies: BTreeMap::new(),
            slices: BTreeMap::new(),
            yanked: false,
            yank_reason: None,
            yank_pqc_sig: None,
            yank_kind: None,
            security_status: None,
            blocked_reason: None,
            encrypted: false,
            kem_alg: None,
            kem_recipients: vec![],
            pqc_alg: None,
            pqc_pubkey: None,
            pqc_sig: None,
        };
        assert_eq!(
            advisory_page_url(&remote_reg, &dummy_entry, &parsed[0]).as_deref(),
            Some(
                "https://vellyum.com/package/@acme/algebra/advisories/5badc4d9-0785-4143-ab41-28e49e961755"
            )
        );

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn conditional_index_cache_uses_etag_and_304() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            for idx in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                if idx == 0 {
                    let body = r#"{"packages":[{"name":"@acme/cached","version":"1.0.0","kind":"package","blake3":"aa"}]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                } else {
                    assert!(req.contains("If-None-Match: \"v1\""), "{req}");
                    let _ = stream.write_all(
                        b"HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        });

        let url = format!("http://{}/api/index.json", addr);
        let first = http_get_conditional(&url, None).unwrap();
        match first {
            ConditionalHttpResponse::Ok { body, etag } => {
                assert_eq!(etag.as_deref(), Some("\"v1\""));
                let entries = parse_registry_index_json(&String::from_utf8_lossy(&body));
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].name, "@acme/cached");
            }
            ConditionalHttpResponse::NotModified => panic!("expected 200 OK on first fetch"),
        }

        let second = http_get_conditional(&url, Some("\"v1\"")).unwrap();
        assert!(matches!(second, ConditionalHttpResponse::NotModified));
        handle.join().unwrap();
    }

    #[test]
    fn audit_and_outdated_detect_security_advisories_without_downloading() {
        let tmp_root =
            std::env::temp_dir().join(format!("klx_audit_adv_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_root);
        let reg_dir = tmp_root.join("reg");
        let app_dir = tmp_root.join("app");
        fs::create_dir_all(&reg_dir).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        fs::write(
            reg_dir.join("index.json"),
            r#"{"packages":[
              {"name":"@acme/algebra","version":"0.1.4","kind":"package","blake3":"aa","security_status":"clean"},
              {"name":"@acme/algebra","version":"0.1.5","kind":"package","blake3":"bb","security_status":"clean"}
            ]}"#,
        )
        .unwrap();

        let adv_path = pkg_rel_path(&reg_dir.join("v1").join("packages"), "@acme/algebra")
            .join("advisories.json");
        fs::create_dir_all(adv_path.parent().unwrap()).unwrap();
        fs::write(
            &adv_path,
            r#"{"advisories":[{
              "id":"5badc4d9-0785-4143-ab41-28e49e961755",
              "kind":"vulnerability",
              "title":"Unsound ring simplification",
              "cve_ids":["CVE-2026-1234"],
              "severity":"critical",
              "patched_version":"0.1.5",
              "affected_versions":"<= 0.1.4",
              "is_private":false
            }]}"#,
        )
        .unwrap();

        fs::write(
            app_dir.join("vellyum.toml"),
            "[dependencies]\n\"@acme/algebra\" = \"^0.1.0\"\n",
        )
        .unwrap();
        update_kpm_lockfile(
            &app_dir,
            &[InstallReport {
                name: "@acme/algebra".to_string(),
                version: "0.1.4".to_string(),
                requested_req: Some("^0.1.0".to_string()),
                kind: "package".to_string(),
                blake3: "aa".to_string(),
                pqc_verified: false,
                pqc_key_id: None,
                registry_used: reg_dir.display().to_string(),
                install_dir: app_dir.join(".kollyx/packages/@acme/algebra/0.1.4"),
                files_extracted: 0,
                dependencies: vec![],
                warnings: vec![],
            }],
        );

        let reg = KpmRegistry::LocalDir(reg_dir);
        let audit = audit_lockfile(std::slice::from_ref(&reg), &app_dir, None).unwrap();
        assert_eq!(audit.findings.len(), 1);
        assert_eq!(audit.findings[0].code, "SEC-ADVISORY");
        assert!(audit.findings[0].message.contains("CVE-2026-1234"));
        assert!(audit.findings[0].message.contains("patched in 0.1.5"));

        let outdated = check_outdated_packages(None, std::slice::from_ref(&reg), &app_dir).unwrap();
        assert_eq!(outdated.packages.len(), 1);
        let pkg = &outdated.packages[0];
        assert_eq!(pkg.current.as_deref(), Some("0.1.4"));
        assert_eq!(pkg.latest.as_deref(), Some("0.1.5"));
        assert!(
            pkg.current_blocked_reason
                .as_deref()
                .is_some_and(|r| r.contains("CVE-2026-1234"))
        );
        assert!(pkg.latest_blocked_reason.is_none());

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn parses_friendly_registry_search_urls() {
        assert_eq!(
            parse_registry_portal_route("/packages?q=kstd"),
            Some((Some("package"), "kstd".to_string()))
        );
        assert_eq!(
            parse_registry_portal_route("/search?q=pkg%3Akstd"),
            Some((Some("package"), "kstd".to_string()))
        );
        assert_eq!(
            parse_registry_portal_route("/search?q=pkg:kstd"),
            Some((Some("package"), "kstd".to_string()))
        );
        assert_eq!(
            parse_registry_portal_route("/papers?q=adic"),
            Some((Some("paper"), "adic".to_string()))
        );
        assert_eq!(
            parse_registry_portal_route("/"),
            Some((None, String::new()))
        );
    }
}
