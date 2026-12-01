# `kollyx bundle`

Packages a submission archive for arXiv or a journal: the manuscript flattened into one file, comments removed, the bibliography compiled in, and a policy audit, in a `.tar.gz`.

## Usage

```bash
kollyx bundle [--anonymize] [--target <name>] [-o <archive.tar.gz>] [-D <name>=<value>]... [--file <kollyx.klx>]
```

`--arxiv` is accepted and implied: `bundle` always produces an arXiv-compatible archive.

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `--anonymize` | off | Double-blind archive: authors masked, acknowledgments removed, identity leaks reported, and the ancillary proof certificate left out. A target with `anonymize` set in `kollyx.klx` is always bundled this way. |
| `-t`, `--target <name>` | every `paper` target | Bundle only this target. |
| `-o`, `--output <path>` | `dist/bundle/<target>_arxiv.tar.gz` | Archive path. |
| `-D`, `--define <name>=<value>` | | Override `let` constants. |

## What it does

1. Runs every static, CAS, and formal check, as [`build`](/docs/cli/commands/build.md) does, but offline. Any error aborts the bundle.
2. **Flattens** `\input` and `\include` into `ms.tex` with `\pdfoutput=1`.
3. **Strips comments**, including private `% TODO` and `% FIXME` notes.
4. **Inlines the bibliography**: the `.bib` entries are compiled into `ms.bbl` and included in `ms.tex`, so arXiv does not need to run BibTeX.
5. **Audits** the result: forbidden packages (such as `minted`), `\write18` shell escapes, absolute paths, and, with `--anonymize`, identity leaks. Any finding is an error.
6. Writes a POSIX USTAR archive compressed with GZIP.

## Archive contents

| File | Contents |
| --- | --- |
| `ms.tex` | The flattened manuscript with the bibliography inlined. |
| `ms.bbl` | The compiled bibliography. |
| `00README.XXX` | The arXiv AutoTeX manifest. |
| `anc/formal_verification.json` | Ancillary certificate with the formal proof bindings and CAS results. Present when the project has `@formal` bindings or `@verify` checks, and omitted in anonymized bundles. |

## Output

```text
✓ [1/3] Compile-time syntax & schema verified (`kollyx.klx` + 2 prelude(s) + 2 manuscript file(s))
✓ [3/3] ArXiv / Journal Submission Bundle packaged for `main_manuscript` -> dist/bundle/main_manuscript_arxiv.tar.gz
  • Flattened Input Files:   2 `.tex`/`.md` file(s) merged into `ms.tex` (`\pdfoutput=1`)
  • Sanitized Comments:      10 comment(s) stripped (0 private `% TODO`/`FIXME` removed)
  • Static Bibliography:     1 `.bib` entry/entries inlined into `ms.tex` + `ms.bbl`
  • ArXiv Policy Audit:      PASSED (0 forbidden packages, 0 `\write18` shell escapes, 0 absolute paths)
  • Double-Blind Anonymize:  OFF (pass `--anonymize` for double-blind journal review)
  • Archive Contents (2766 bytes GZIP / POSIX USTAR):
    ├─ ms.tex                           ( 1486 bytes) — flattened manuscript + inlined .bbl
    ├─ ms.bbl                           (  182 bytes) — static pre-compiled bibliography
    ├─ 00README.XXX                     (  165 bytes) — ArXiv AutoTeX top-level manifest
    └─ anc/formal_verification.json     (  615 bytes) — ArXiv ancillary formal proof & CAS certificate
```

## Exit status

`1` when a check or the compliance audit fails; no archive is written in that case.

## Examples

```bash
kollyx bundle
kollyx bundle --anonymize -o dist/review.tar.gz
kollyx bundle --target ieee
```

## See also

[`capsule`](/docs/cli/commands/capsule.md) packages everything needed to rebuild the paper · [Double-blind review](/docs/targets/paper.md#double-blind-review---anonymize) · [`lint`](/docs/cli/commands/lint.md)
