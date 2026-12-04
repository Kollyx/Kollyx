# Output Formats & Artifacts

Compiling an `atlas <name>` target writes all artifacts into `out_dir` (default: `docs/atlas/<name>`).

---

## Emitted Artifacts

| Artifact Kind | Path | Condition | Contents |
| --- | --- | --- | --- |
| `atlas-markdown` | `<out_dir>/README.md` | Always | Markdown overview, optional TOC, API docstrings, and `input_dir` sections. |
| `atlas-latex` | `<out_dir>/<name>.tex` | `tex-file` in `outputs` | Complete LaTeX document using the configured `journal` preset. |
| `atlas-pdf` | `<out_dir>/<name>.pdf` | `pdf` in `outputs` | Typeset PDF compiled by `klx-pdf`. |
| `atlas-web-paper` | `<out_dir>/index.html` | `web-paper` in `outputs` | Standalone HTML5 documentation site with TOC, cards, and mode switcher. |

---

## Multi-file Output from `input_dir`

In addition to the unified `README.md`, `<name>.tex`, `<name>.pdf`, and `index.html`, Atlas generates **dedicated per-file outputs** for every `.md`, `.klx`, and `.kxp` file discovered inside `input_dir`, preserving relative subdirectories under `out_dir`:

- `<out_dir>/<rel_stem>.md` (`atlas-markdown`)
- `<out_dir>/<rel_stem>.tex` (`atlas-latex`, when `tex-file` is in `outputs`)
- `<out_dir>/<rel_stem>.pdf` (`atlas-pdf`, when `pdf` is in `outputs`)
- `<out_dir>/<rel_stem>.html` (`atlas-web-paper`, when `web-paper` is in `outputs`, with sidebar links back to `index.html` and all sibling pages)

If an input file at the root of `input_dir` is named `index`, `readme`, or `<target_name>`, it is placed under `pages/<name>` so it never overwrites the root Atlas index files.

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

## Markdown, Mermaid & MathJax in `index.html`

Atlas renders all docstrings (`//!`, `///`, `/** */`) and `.md` files from `input_dir` into structured HTML inside `index.html`:

- **Markdown (`render_markdown_to_html`):** ATX headings (`#`..`######`), fenced code blocks (` ```lang `), **bold** (`**...**`), *italic* (`*...*`), inline `` `code` ``, links (`` `[text](url)` ``), ordered/unordered lists, blockquotes (`>`), and GFM tables (`| col |`).
- **Mermaid (` ```mermaid `):** Fenced `mermaid` blocks render as `<div class="mermaid">...</div>` and are initialized via Mermaid v11 ESM, automatically matching `light` / `dark` mode when toggling `modes`.
- **MathJax v3:** Inline (`$...$`, `\(...\)`) and display (`$$...$$`, `\[...\]`) math expressions are preserved cleanly for MathJax (`tex-chtml.js`).

---

## Escaping & Safety

- **HTML:** All titles, signatures, docstrings, file paths, and glossary entries are HTML-escaped (`&`, `<`, `>`, `"`).
- **LaTeX:** All plain text extracted from docstrings and Markdown files is LaTeX-escaped (`\`, `{`, `}`, `_`, `&`, `%`, `#`, `$`) in a single pass so arbitrary code/Markdown characters inside docstrings never break PDF compilation.
