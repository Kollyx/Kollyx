# Output Formats & Artifacts

Compiling an `atlas <name>` target writes all artifacts into `out_dir` (default: `docs/atlas/<name>`).

---

## Emitted Artifacts

| Artifact Kind | Path | Condition | Contents |
| --- | --- | --- | --- |
| `atlas-markdown` | `<out_dir>/README.md` | Always | Markdown overview, optional TOC, API docstrings, and `input_dir` sections. |
| `atlas-latex` | `<out_dir>/<name>.tex` | Always | Complete LaTeX document using the configured `journal` preset. |
| `atlas-pdf` | `<out_dir>/<name>.pdf` | `pdf` in `outputs` | Typeset PDF compiled by `klx-pdf`. |
| `atlas-web-paper` | `<out_dir>/index.html` | `web-paper` in `outputs` | Standalone HTML5 documentation site with TOC, cards, and mode switcher. |

---

## How Features Map Across Formats

### `auto_toc: true`

- **Markdown:** Emits `## Table of Contents` linking to `#project-api-docstrings` and `#input-directory-documentation`.
- **LaTeX / PDF:** Prepends `\tableofcontents\n\newpage` before the first section.
- **HTML (`web-paper`):** Renders `<nav class="atlas-toc">` in the left column with anchor links to every section.

### `merge_bibliography: true`

- Passes `Some("generated/refs")` to `render_latex_document` so the project's merged `.bib` references are included in `<name>.tex` and PDF typesetting.

### `unify_glossary: true`

- Reads `DocumentIndex.symbols` (extracted across the project) and appends a **Unified Notation Glossary** section in both `<name>.tex` / `<name>.pdf` and `index.html`.

### `journal`

- Controls the LaTeX `\documentclass` and PDF `LayoutPreset` (`ams`, `arxiv`, `ieee`, `abnt`, `llncs`, `institutional`).
- Also supports target filtering via `kollyx build --target <name>` or `kollyx build --target <journal>`.

---

## Escaping & Safety

- **HTML:** All titles, signatures, docstrings, file paths, and glossary entries are HTML-escaped (`&`, `<`, `>`, `"`).
- **LaTeX:** All plain text extracted from docstrings and Markdown files is LaTeX-escaped (`\`, `{`, `}`, `_`, `&`, `%`, `#`, `$`) in a single pass so arbitrary code/Markdown characters inside docstrings never break PDF compilation.
