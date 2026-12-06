//! Deterministic, verifiable, streaming-friendly `.vlypkg` binary container format.
//!
//! Layout (little-endian):
//! 1. Fixed 32-byte Header:
//!    - Magic bytes: `b"VLYPKG\0\x01"` (8 bytes)
//!    - `version_major`: `u16` (2 bytes, `1`)
//!    - `version_minor`: `u16` (2 bytes, `0`)
//!    - `flags`: `u32` (4 bytes: `FLAG_GZIP`, `FLAG_BLAKE3`, `FLAG_SHA256`, `FLAG_SIGNED_SLH_DSA`, `FLAG_ENCRYPTED_ML_KEM`)
//!    - `manifest_len`: `u64` (8 bytes, max 1 MiB)
//!    - `payload_len`: `u64` (8 bytes, max 256 MiB)
//! 2. Manifest Section: UTF-8 `kpm.json` metadata (`manifest_len` bytes, readable without decompressing payload)
//! 3. Payload Section: Compressed TAR (or `KLXENC1` ML-KEM encrypted envelope) (`payload_len` bytes)
//! 4. Trailer:
//!    - `payload_digest`: `[u8; 32]` (BLAKE3 by default, or SHA-256 when `FLAG_SHA256` is set)
//!    - `package_digest`: `[u8; 32]` (digest over `header || manifest || payload`)
//!    - If signed (`FLAG_SIGNED_SLH_DSA`): `sig_len: u16` + `sig_bytes`

use std::fmt;
use std::io::{self, Read, Write};

use klx_resolve::{HashAlgorithm, blake3_bytes, sha256_bytes};

pub const MAGIC_BYTES: &[u8; 8] = b"VLYPKG\0\x01";
pub const HEADER_LEN: usize = 32;
pub const MAX_MANIFEST_BYTES: u64 = 1024 * 1024; // 1 MiB
pub const MAX_PAYLOAD_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB

pub const FLAG_GZIP: u32 = 1 << 0;
pub const FLAG_SIGNED_SLH_DSA: u32 = 1 << 1;
pub const FLAG_BLAKE3: u32 = 1 << 2;
pub const FLAG_SHA256: u32 = 1 << 3;
pub const FLAG_ENCRYPTED_ML_KEM: u32 = 1 << 4;

#[derive(Debug)]
pub enum VlyPkgError {
    Io(io::Error),
    InvalidMagic,
    UnsupportedVersion { major: u16, minor: u16 },
    ManifestTooLarge { size: u64, max: u64 },
    PayloadTooLarge { size: u64, max: u64 },
    ManifestUtf8(String),
    PayloadChecksumMismatch,
    PackageChecksumMismatch,
    InvalidSignatureLength,
}

impl fmt::Display for VlyPkgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "i/o error: {}", e),
            Self::InvalidMagic => write!(f, "invalid magic bytes in `.vlypkg` header"),
            Self::UnsupportedVersion { major, minor } => {
                write!(
                    f,
                    "unsupported `.vlypkg` format version: {}.{}",
                    major, minor
                )
            }
            Self::ManifestTooLarge { size, max } => {
                write!(f, "manifest size {} exceeds maximum allowed {}", size, max)
            }
            Self::PayloadTooLarge { size, max } => {
                write!(f, "payload size {} exceeds maximum allowed {}", size, max)
            }
            Self::ManifestUtf8(e) => write!(f, "manifest utf-8 parse error: {}", e),
            Self::PayloadChecksumMismatch => write!(f, "`.vlypkg` payload checksum mismatch"),
            Self::PackageChecksumMismatch => write!(f, "`.vlypkg` package checksum mismatch"),
            Self::InvalidSignatureLength => write!(f, "invalid `.vlypkg` trailer signature length"),
        }
    }
}

impl From<io::Error> for VlyPkgError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageHeader {
    pub version_major: u16,
    pub version_minor: u16,
    pub flags: u32,
    pub manifest_len: u64,
    pub payload_len: u64,
}

impl PackageHeader {
    pub fn new(
        manifest_len: u64,
        payload_len: u64,
        hash_alg: HashAlgorithm,
        signed: bool,
        encrypted: bool,
    ) -> Self {
        let mut flags = FLAG_GZIP;
        match hash_alg {
            HashAlgorithm::Blake3 => flags |= FLAG_BLAKE3,
            HashAlgorithm::Sha256 => flags |= FLAG_SHA256,
        }
        if signed {
            flags |= FLAG_SIGNED_SLH_DSA;
        }
        if encrypted {
            flags |= FLAG_ENCRYPTED_ML_KEM;
        }
        Self {
            version_major: 1,
            version_minor: 0,
            flags,
            manifest_len,
            payload_len,
        }
    }

    pub fn hash_algorithm(&self) -> HashAlgorithm {
        if (self.flags & FLAG_SHA256) != 0 && (self.flags & FLAG_BLAKE3) == 0 {
            HashAlgorithm::Sha256
        } else {
            HashAlgorithm::Blake3
        }
    }

    pub fn is_signed(&self) -> bool {
        (self.flags & FLAG_SIGNED_SLH_DSA) != 0
    }

    pub fn is_encrypted(&self) -> bool {
        (self.flags & FLAG_ENCRYPTED_ML_KEM) != 0
    }

    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut buf = [0u8; HEADER_LEN];
        buf[0..8].copy_from_slice(MAGIC_BYTES);
        buf[8..10].copy_from_slice(&self.version_major.to_le_bytes());
        buf[10..12].copy_from_slice(&self.version_minor.to_le_bytes());
        buf[12..16].copy_from_slice(&self.flags.to_le_bytes());
        buf[16..24].copy_from_slice(&self.manifest_len.to_le_bytes());
        buf[24..32].copy_from_slice(&self.payload_len.to_le_bytes());
        buf
    }

    pub fn decode(buf: &[u8; HEADER_LEN]) -> Result<Self, VlyPkgError> {
        if &buf[0..8] != MAGIC_BYTES {
            return Err(VlyPkgError::InvalidMagic);
        }
        let version_major = u16::from_le_bytes([buf[8], buf[9]]);
        let version_minor = u16::from_le_bytes([buf[10], buf[11]]);
        if version_major != 1 {
            return Err(VlyPkgError::UnsupportedVersion {
                major: version_major,
                minor: version_minor,
            });
        }
        let flags = u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]);
        let manifest_len = u64::from_le_bytes([
            buf[16], buf[17], buf[18], buf[19], buf[20], buf[21], buf[22], buf[23],
        ]);
        let payload_len = u64::from_le_bytes([
            buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31],
        ]);

        if manifest_len > MAX_MANIFEST_BYTES {
            return Err(VlyPkgError::ManifestTooLarge {
                size: manifest_len,
                max: MAX_MANIFEST_BYTES,
            });
        }
        if payload_len > MAX_PAYLOAD_BYTES {
            return Err(VlyPkgError::PayloadTooLarge {
                size: payload_len,
                max: MAX_PAYLOAD_BYTES,
            });
        }

        Ok(Self {
            version_major,
            version_minor,
            flags,
            manifest_len,
            payload_len,
        })
    }
}

pub fn has_vlypkg_magic(bytes: &[u8]) -> bool {
    bytes.len() >= HEADER_LEN && &bytes[0..8] == MAGIC_BYTES
}

fn digest_32(data: &[u8], alg: HashAlgorithm) -> [u8; 32] {
    match alg {
        HashAlgorithm::Blake3 => blake3_bytes(data),
        HashAlgorithm::Sha256 => sha256_bytes(data),
    }
}

/// Encodes a complete deterministic `.vlypkg` container.
pub fn encode_vlypkg_container(
    manifest_json: &[u8],
    payload_bytes: &[u8],
    hash_alg: HashAlgorithm,
    encrypted: bool,
    signature_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, VlyPkgError> {
    let manifest_len = manifest_json.len() as u64;
    let payload_len = payload_bytes.len() as u64;
    if manifest_len > MAX_MANIFEST_BYTES {
        return Err(VlyPkgError::ManifestTooLarge {
            size: manifest_len,
            max: MAX_MANIFEST_BYTES,
        });
    }
    if payload_len > MAX_PAYLOAD_BYTES {
        return Err(VlyPkgError::PayloadTooLarge {
            size: payload_len,
            max: MAX_PAYLOAD_BYTES,
        });
    }

    let header = PackageHeader::new(
        manifest_len,
        payload_len,
        hash_alg,
        signature_bytes.is_some(),
        encrypted,
    );
    let header_bytes = header.encode();
    let payload_digest = digest_32(payload_bytes, hash_alg);

    let mut pkg_body = Vec::with_capacity(HEADER_LEN + manifest_json.len() + payload_bytes.len());
    pkg_body.extend_from_slice(&header_bytes);
    pkg_body.extend_from_slice(manifest_json);
    pkg_body.extend_from_slice(payload_bytes);
    let package_digest = digest_32(&pkg_body, hash_alg);

    let sig_extra = signature_bytes.map(|s| 2 + s.len()).unwrap_or(0);
    let mut out = Vec::with_capacity(pkg_body.len() + 64 + sig_extra);
    out.extend_from_slice(&pkg_body);
    out.extend_from_slice(&payload_digest);
    out.extend_from_slice(&package_digest);
    if let Some(sig) = signature_bytes {
        let sig_len = u16::try_from(sig.len()).map_err(|_| VlyPkgError::InvalidSignatureLength)?;
        out.extend_from_slice(&sig_len.to_le_bytes());
        out.extend_from_slice(sig);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct DecodedVlyPkg {
    pub header: PackageHeader,
    pub manifest_str: String,
    pub payload_digest: [u8; 32],
    pub package_digest: [u8; 32],
    pub signature: Option<Vec<u8>>,
}

/// Reads and verifies a `.vlypkg` stream in bounded 64 KiB chunks, writing the verified
/// payload into `payload_sink`.
pub fn read_and_verify_stream<R: Read, W: Write>(
    reader: &mut R,
    payload_sink: &mut W,
) -> Result<DecodedVlyPkg, VlyPkgError> {
    let mut header_buf = [0u8; HEADER_LEN];
    reader.read_exact(&mut header_buf)?;
    let header = PackageHeader::decode(&header_buf)?;
    let alg = header.hash_algorithm();

    let mut manifest_buf = vec![0u8; header.manifest_len as usize];
    reader.read_exact(&mut manifest_buf)?;
    let manifest_str = std::str::from_utf8(&manifest_buf)
        .map_err(|e| VlyPkgError::ManifestUtf8(e.to_string()))?
        .to_string();

    let mut payload_all = Vec::with_capacity((header.payload_len as usize).min(1024 * 1024));
    let mut remaining = header.payload_len;
    let mut chunk = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(chunk.len());
        let n = reader.read(&mut chunk[..to_read])?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "truncated payload").into());
        }
        payload_all.extend_from_slice(&chunk[..n]);
        payload_sink.write_all(&chunk[..n])?;
        remaining -= n as u64;
    }

    let computed_payload = digest_32(&payload_all, alg);
    let mut expected_payload = [0u8; 32];
    reader.read_exact(&mut expected_payload)?;
    if computed_payload != expected_payload {
        return Err(VlyPkgError::PayloadChecksumMismatch);
    }

    let mut pkg_buf = Vec::with_capacity(HEADER_LEN + manifest_buf.len() + payload_all.len());
    pkg_buf.extend_from_slice(&header_buf);
    pkg_buf.extend_from_slice(&manifest_buf);
    pkg_buf.extend_from_slice(&payload_all);
    let computed_pkg = digest_32(&pkg_buf, alg);

    let mut expected_pkg = [0u8; 32];
    reader.read_exact(&mut expected_pkg)?;
    if computed_pkg != expected_pkg {
        return Err(VlyPkgError::PackageChecksumMismatch);
    }

    let signature = if header.is_signed() {
        let mut len_buf = [0u8; 2];
        reader.read_exact(&mut len_buf)?;
        let sig_len = u16::from_le_bytes(len_buf) as usize;
        if sig_len == 0 || sig_len > 32768 {
            return Err(VlyPkgError::InvalidSignatureLength);
        }
        let mut sig = vec![0u8; sig_len];
        reader.read_exact(&mut sig)?;
        Some(sig)
    } else {
        None
    };

    Ok(DecodedVlyPkg {
        header,
        manifest_str,
        payload_digest: computed_payload,
        package_digest: computed_pkg,
        signature,
    })
}

/// Reads only the 32-byte header and UTF-8 manifest without reading or decompressing the payload.
pub fn read_manifest_only<R: Read>(reader: &mut R) -> Result<(PackageHeader, String), VlyPkgError> {
    let mut header_buf = [0u8; HEADER_LEN];
    reader.read_exact(&mut header_buf)?;
    let header = PackageHeader::decode(&header_buf)?;
    let mut manifest_buf = vec![0u8; header.manifest_len as usize];
    reader.read_exact(&mut manifest_buf)?;
    let manifest_str = std::str::from_utf8(&manifest_buf)
        .map_err(|e| VlyPkgError::ManifestUtf8(e.to_string()))?
        .to_string();
    Ok((header, manifest_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_verifies_and_rejects_tampered_vlypkg_container() {
        let manifest = br#"{"name":"core-math","version":"0.2.1"}"#;
        let payload = b"compressed-tar-payload-bytes";
        let sig = b"dummy-slh-dsa-sig";

        let encoded =
            encode_vlypkg_container(manifest, payload, HashAlgorithm::Blake3, false, Some(sig))
                .unwrap();
        assert!(has_vlypkg_magic(&encoded));

        // Fast manifest-only inspection without reading payload
        let mut cursor = io::Cursor::new(&encoded);
        let (hdr, man) = read_manifest_only(&mut cursor).unwrap();
        assert_eq!(hdr.version_major, 1);
        assert!(hdr.is_signed());
        assert!(man.contains("core-math"));

        // Full streaming verification
        let mut cursor2 = io::Cursor::new(&encoded);
        let mut sink = Vec::new();
        let decoded = read_and_verify_stream(&mut cursor2, &mut sink).unwrap();
        assert_eq!(sink, payload);
        assert_eq!(decoded.signature.as_deref(), Some(sig.as_slice()));

        // Tamper payload -> PayloadChecksumMismatch
        let mut tampered = encoded.clone();
        tampered[HEADER_LEN + manifest.len() + 2] ^= 0xff;
        let mut bad_cursor = io::Cursor::new(&tampered);
        let mut bad_sink = Vec::new();
        assert!(matches!(
            read_and_verify_stream(&mut bad_cursor, &mut bad_sink),
            Err(VlyPkgError::PayloadChecksumMismatch)
        ));

        // Oversized manifest header -> anti-DoS rejection before allocation
        let bad_hdr = PackageHeader::new(
            MAX_MANIFEST_BYTES + 1,
            10,
            HashAlgorithm::Blake3,
            false,
            false,
        );
        assert!(matches!(
            PackageHeader::decode(&bad_hdr.encode()),
            Err(VlyPkgError::ManifestTooLarge { .. })
        ));
    }

    #[test]
    fn rejects_the_retired_klxpkg_magic() {
        let mut encoded =
            encode_vlypkg_container(b"{}", b"payload", HashAlgorithm::Blake3, false, None).unwrap();
        encoded[0..8].copy_from_slice(b"KLXPKG\0\x01");
        assert!(!has_vlypkg_magic(&encoded));
        let mut cursor = io::Cursor::new(&encoded);
        assert!(matches!(
            read_and_verify_stream(&mut cursor, &mut Vec::new()),
            Err(VlyPkgError::InvalidMagic)
        ));
    }
}
