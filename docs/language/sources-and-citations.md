# Scientific Sources and Citations (`sources` and `kollyx cite`)

## `sources` Block

Declares verifiable references with native providers, mirror fallbacks (`||`), and cryptographic pinning:

```klx
sources refs {
    scholze12 = arxiv:1111.4914v1 || "https://arxiv.org/abs/1111.4914v1"
                !retry(3)
                !blake3("af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262")
                !bib("generated/refs.bib");

    groth67   = doi:10.1007/BF02684747 || hal:hal-00923419 !retry(5) !bib("generated/refs.bib");
    hart77    = isbn:978-0387902449 !bib("generated/refs.bib");
    catalan   = oeis:A000108 !pin !bib("generated/refs.bib");
}
```

### Supported Providers
- `arxiv:<id>`
- `doi:<doi>`
- `isbn:<isbn>`
- `hal:<hal-id>`
- `oeis:<seq>`
- Direct HTTP/HTTPS URLs (as fallback `|| "..."`)

### Modifiers
- `!retry(n)` — number of network retry attempts
- `!blake3("<hex64>")` — expected BLAKE3 digest (default hash algorithm)
- `!sha256("<hex64>")` — expected SHA-256 digest (explicitly supported)
- `!bib("<path>")` — auto-generates a `.bib` file
- `!pin` — pins version/reference for reproducibility

## Live Lookup with `kollyx cite`

Queries live metadata APIs (Crossref, arXiv Atom XML, and OpenLibrary), computes the **BLAKE3** digest of the response, caches it in `.kollyx/cite_cache/`, and inserts the ready-to-use entry into `sources { ... }`:

```bash
kollyx cite 10.1007/BF02684747
kollyx cite arxiv:1111.4914v1 --as scholze12 --bib generated/refs.bib
kollyx cite 978-0387902449 --dry-run
```
