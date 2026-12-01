# `kollyx cite`

Fetches the metadata of a publication from its DOI, arXiv ID, or ISBN, writes its BibTeX entry, and adds a pinned source line to the `sources` block of `kollyx.klx`.

## Usage

```bash
kollyx cite <identifier> [--as <key>] [--bib <file.bib>] [--dry-run] [--file <kollyx.klx>]
```

## Identifiers

| Kind | Accepted forms | Metadata from |
| --- | --- | --- |
| arXiv | `arxiv:1111.4914v1`, `1111.4914`, `math/0211159`, `https://arxiv.org/abs/…`, `https://arxiv.org/pdf/…` | arXiv API |
| DOI | `doi:10.1007/BF02684747`, `10.1007/BF02684747`, `https://doi.org/…` | Crossref |
| ISBN | `isbn:978-0387902449`, `978-0387902449`, `0387902449` (10 or 13 digits, hyphens allowed) | Open Library |

The `arxiv:`, `doi:`, and `isbn:` prefixes remove any ambiguity. An identifier that matches none of the forms is rejected with examples.

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `--as <key>` | generated from the first author and year | Citation key to use in `\cite{…}`. |
| `--bib <path>` | `generated/refs.bib` | BibTeX file the source points to. |
| `--dry-run` | off | Print the source line and the BibTeX entry without changing any file. |

## What it does

1. Detects the kind of identifier and queries the provider's API with `curl`, which must be on the `PATH`.
2. Prints the title, authors, venue, year, and a BLAKE3 hash of the metadata.
3. Unless `--dry-run`, inserts the line

   ```text
   <key> = <scheme>:<reference> !blake3("<hash>") !bib("<bib path>");
   ```

   into the first `sources` block of `kollyx.klx`, or creates `sources refs { … }` when there is none. When the reference is already in `kollyx.klx`, the file is left unchanged and only the cache is refreshed.
4. Stores the hash in `.kollyx/cite_cache/<key>.blake3`.

The `!blake3` pin lets [`build`](/docs/cli/commands/build.md) and [`lock`](/docs/cli/commands/lock.md) detect when the upstream metadata changes.

## Output

```text
✓ Resolved [arxiv] 1111.4914v1 (2012)
  • Title:   Perfectoid spaces
  • Authors: Peter Scholze
  • BLAKE3:  …
  • Added to `kollyx.klx`:
    scholze2012_perfectoid = arxiv:1111.4914v1 !blake3("…") !bib("generated/refs.bib");
```

## Exit status

`1` when the identifier is not recognized, the provider cannot be reached, or the response cannot be parsed.

## Examples

```bash
kollyx cite 10.1007/BF02684747
kollyx cite arxiv:1111.4914v1 --as scholze12
kollyx cite 978-0387902449 --bib refs/books.bib --dry-run
```

## See also

[Sources and citations](/docs/language/sources-and-citations.md) · [`lock`](/docs/cli/commands/lock.md) · [`urls`](/docs/cli/commands/urls.md)
