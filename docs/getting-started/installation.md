# Installation and Project Layout

## Building from Source

Kollyx is written in pure Rust (`edition = "2024"`) with zero external crate dependencies:

```bash
cargo build --release
```

The compiled binary is `kollyx` (`target/release/kollyx` or `target/release/kollyx.exe`).

## Default Project Structure

```text
my-paper/
├── kollyx.klx          # Main project specification
├── kollyx.lock         # Lockfile for scientific sources and formal proofs
├── vellyum.lock        # Vellyum dependency lockfile
├── src/                # Input .tex / .md files
├── generated/          # Auto-generated .bib files
├── dist/               # Compiled artifacts (PDF, HTML, LaTeX, capsules)
└── .kollyx/            # Downloaded libraries, caches, and formal_cache
    ├── packages/       # Installed packages (by name and version)
    ├── cache/          # Cached .vlypkg containers
    ├── cite_cache/     # BLAKE3 digests verified by `kollyx cite`
    └── formal_cache/   # `olean_blake3` digests from formal proofs
```
