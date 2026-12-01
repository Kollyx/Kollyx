# Filesystem & `.vlypkg` Archive Protections

Kollyx processes paths from `.klx` source files, BibTeX targets, and `.vlypkg` TAR+GZIP archives. Every read, write, and extraction boundary is hardened against path traversal, symlink escapes, decompression bombs, and embedded executables.

---

## 1. Symlink-Aware Path Containment

Defined in `klx-syntax/src/lib.rs`:

- **`resolve_contained_path(base_dir, rel_path)`** (for reads):
  - Rejects empty paths, absolute paths (`Component::RootDir`), Windows drive/UNC prefixes (`Component::Prefix`), and parent traversal (`..` / `Component::ParentDir`).
  - Canonicalizes both `base_dir` and the target path, verifying `canon_target.starts_with(&canon_base)` so symlinks pointing outside the project cannot be read.
- **`resolve_contained_write_path(base_dir, rel_path)`** (for writes, e.g., BibTeX outputs and `.vlypkg` extraction):
  - Performs the same lexical rejection of absolute paths, prefixes, and `..`.
  - Because the final file may not exist yet, it walks upward to find the **deepest existing ancestor** of the candidate path, canonicalizes both `base_dir` and that ancestor, and verifies `canon_existing.starts_with(&canon_base)`. This blocks attacks where an intermediate directory inside a project or archive is a symlink pointing outside `base_dir`.

---

## 2. `.vlypkg` Container Verification

`.vlypkg` is the **only** accepted package format (`klx-backend/src/vlypkg.rs`). Bare `.tar.gz` archives and the retired `.klxpkg` format are rejected by `has_vlypkg_magic`.

1. **Header Bounds**:
   - Magic bytes: `b"VLYPKG\0\x01"`
   - `MAX_MANIFEST_BYTES = 1 MiB`
   - `MAX_PAYLOAD_BYTES = 256 MiB`
2. **Streaming Checksums**:
   - `read_and_verify_stream` reads the payload in bounded **64 KiB** chunks and verifies both `payload_digest` and `package_digest` (over `header || manifest || payload`) using **BLAKE3** (default) or **SHA-256**.

---

## 3. Archive Extraction Hardening

When decompressing and extracting `.vlypkg` payloads (`klx-backend/src/pm.rs` and `klx-backend/src/depman.rs`), Kollyx enforces four layers of defense:

### A. Gzip Bomb Protection (`MAX_DECOMPRESSED_BYTES`)
`inflate_deflate` tracks total output bytes across stored (`btype = 0`) and fixed Huffman (`btype = 1`) DEFLATE blocks and aborts if decompressed output exceeds:

```text
MAX_DECOMPRESSED_BYTES = 256 MiB
```

This prevents small, highly compressed payloads from exhausting host RAM during `kollyx install` or registry ingestion.

### B. Identity & Zip-Slip Prevention
- Package names and versions are validated so they cannot contain `..`, `/`, or `\` (`install_packages_with_mirrors` and `write_installed`).
- Every file entry extracted from the USTAR archive is resolved through `klx_syntax::resolve_contained_write_path(&install_dir, rel_path)`, blocking `..`, leading `/` or `\`, drive prefixes, and intermediate symlinks.

### C. Executable & Script Blocking (`E0979`)
Kollyx packages contain `.klx` sources, `.kxp` proofs, documentation, `.bib`, and paper assets — never native executables or OS scripts.

`is_dangerous_package_file` blocks the following extensions (case-insensitive) during **both** registry ingestion (`ingest_published_archive`) and client installation (`install_packages_with_mirrors`, `write_installed`):

- **Native binaries & libraries**: `.exe`, `.dll`, `.so`, `.dylib`, `.sys`, `.drv`, `.scr`, `.com`, `.pif`, `.cpl`
- **Installers & disk images**: `.msi`, `.msix`, `.appimage`, `.deb`, `.rpm`, `.dmg`
- **OS scripts & HTML applications**: `.bat`, `.cmd`, `.ps1`, `.psm1`, `.vbs`, `.vbe`, `.js`, `.jse`, `.wsf`, `.wsh`, `.hta`

If any blocked file is found during installation, Kollyx aborts with diagnostic **`E0979`**.

---

## See Also

- [Post-Quantum Cryptography (PQC)](post-quantum-cryptography.md)
- [Trust Store & TOFU](trust-store-and-tofu.md)
