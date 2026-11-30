# Installation and Project Layout

## Command-line Setup

Add the directory containing the `kollyx` executable (`kollyx.exe` on Windows) to your `PATH`. Open a terminal and verify that the command is available.

```bash
kollyx help
```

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
