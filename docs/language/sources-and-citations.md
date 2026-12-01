# Scientific Sources and Citations (`sources` and `kollyx cite`)

## `sources` Block

The `sources` block gives a stable citation key to a scholarly work and describes how Kollyx can
retrieve or verify its metadata. The identifier on the left (`scholze12` below) is the key used by
manuscripts, `cite`-typed template arguments, and generated bibliography entries. Values support
provider identifiers, an ordered fallback chain (`||`), and modifiers:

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

Use a provider identifier as the primary source when it is supported. A fallback URL or provider is
tried when an earlier endpoint cannot supply the requested record. These declarations describe
source resolution; they are separate from a manuscript's literal `\\cite{key}` command.

### Modifiers
- `!retry(n)` — number of network retry attempts
- `!blake3("<hex64>")` — expected BLAKE3 digest (default hash algorithm)
- `!sha256("<hex64>")` — expected SHA-256 digest (explicitly supported)
- `!bib("<path>")` — auto-generates a `.bib` file
- `!pin` — pins version/reference for reproducibility

`!blake3` and `!sha256` validate downloaded bytes against the declared digest. `!retry(n)` controls
the number of attempts for a source fetch. `!bib(path)` writes bibliography data to the named path.
Pinning and hashes are useful when a build must detect changes in a remote source; they do not
replace the citation key used in the paper.

## Using citation keys

Declare a source once, then cite its key from the manuscript or pass it to a typed template:

```klx
sources refs {
    groth67 = doi:10.1007/BF02684747 !bib("generated/refs.bib");
}
```

```tex
Grothendieck's result is discussed in~\cite{groth67}.
```

When a template parameter has type `cite`, Kollyx checks that the key exists in a `sources` block.
It can also collect keys nested inside `list<cite>`. See [Typed TeX Templates](templates.md) for a
complete theorem-and-reference example.

## Live Lookup with `kollyx cite`

Queries live metadata APIs (Crossref, arXiv Atom XML, and OpenLibrary), computes the **BLAKE3** digest of the response, caches it in `.kollyx/cite_cache/`, and inserts the ready-to-use entry into `sources { ... }`:

```bash
kollyx cite 10.1007/BF02684747
kollyx cite arxiv:1111.4914v1 --as scholze12 --bib generated/refs.bib
kollyx cite 978-0387902449 --dry-run
```
