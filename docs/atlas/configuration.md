# Atlas Configuration Reference

An `atlas` block is a top-level (or scoped) compilation target in `.klx`:

```klx
atlas <target_name> {
    // configuration properties
}
```

Unknown property keys inside an `atlas` block are rejected by `klx-eval`'s target property validator.

---

## Complete Field Reference

### `title`

- **Type:** `string`
- **Default:** `<target_name>`
- **Purpose:** Sets the title displayed in `README.md`, the LaTeX `\title{...}` / PDF cover header, and the `<title>` + `<h1>` of `index.html`.

### `theme`

- **Type:** `string`
- **Default:** `"default"`
- **Purpose:** Selects the visual theme for the generated Atlas HTML site.
- **Special rule:** When `theme` is `"custom"`, the `styles` field becomes **mandatory** (`E0320`). For `"default"` (or any non-`"custom"` value), `styles` is optional.

### `styles`

- **Type:** `list<string>`
- **Default:** `[]`
- **Required:** Only when `theme: "custom"`
- **Purpose:** Ordered list of local `.css` file paths (relative to the project root) and/or remote `https://` / `http://` CSS URLs. Local files are embedded into `<style>` in `index.html`; remote URLs are emitted as `<link rel="stylesheet" href="..." />` in `<head>`.
- **Security:** Local paths are resolved via `resolve_contained_path`, preventing directory traversal outside the project root.

### `modes`

- **Type:** `list<string>`
- **Default:** `["light", "dark"]`
- **Purpose:** Declares the available color modes in `index.html`. Each entry generates a mode-switcher button in the header that sets `document.documentElement.setAttribute('data-theme', mode)`.

### `default_mode`

- **Type:** `string`
- **Default:** `"light"` if `"light"` is in `modes`, otherwise `modes[0]` (falling back to `"light"` if `modes` is empty)
- **Purpose:** Sets the initial `data-theme="..."` attribute on `<html>`.
- **Validation:** If `modes` is non-empty and `default_mode` is not contained in `modes`, evaluation fails with **`E0321`**.

### `auto_toc`

- **Type:** `bool`
- **Default:** `true`
- **Purpose:**
  - **Markdown:** Adds `## Table of Contents` with section links.
  - **LaTeX / PDF:** Prepends `\tableofcontents\n\newpage`.
  - **HTML (`web-paper`):** Renders `<nav class="atlas-toc">` sidebar with links to Overview, each item section, Input Documentation, and Unified Glossary.

### `merge_bibliography`

- **Type:** `bool`
- **Default:** `true`
- **Purpose:** When `true`, passes `Some("generated/refs")` to `render_latex_document` so the project's merged bibliography is linked in the LaTeX/PDF output.

### `unify_glossary`

- **Type:** `bool`
- **Default:** `true`
- **Purpose:** When `true` and `index.symbols` is non-empty, appends a **Unified Notation Glossary** section to both LaTeX/PDF and HTML outputs listing every indexed symbol and its description.

### `journal`

- **Type:** `ident` or `string`
- **Default:** `ams`
- **Supported values:** `ams`, `arxiv`, `ieee`, `abnt`, `llncs`, `institutional`
- **Purpose:** Controls the LaTeX `\documentclass` and PDF typesetting `LayoutPreset`.

### `outputs`

- **Type:** `list` of `pdf`, `web-paper`, `tex-file`
- **Default:** `[pdf, web-paper]`
- **Purpose:** Selects which rendered formats to emit alongside `README.md`. `.tex` files (`atlas-latex`) are **only** written to disk when `tex-file` is included in `outputs`.

### `input_dir`

- **Type:** `string`
- **Default:** `"docs/"`
- **Purpose:** Directory (relative to the project root) scanned recursively for supplementary `.klx`, `.kxp`, and `.md` documentation files. Missing directories are safely ignored.
- **Safety:** Must stay inside the project (see `out_dir`). The scan never follows symbolic links or junctions, so a link cannot pull in files from outside the project or loop the build. It also stops at 32 nested folders.

### `out_dir`

- **Type:** `string`
- **Default:** `"docs/atlas/<target_name>"`
- **Purpose:** Output directory where `README.md`, `<name>.tex`, `<name>.pdf`, and `index.html` are written. Directories are created automatically if missing.
- **Safety:** Must be a relative subfolder of the project. Absolute paths, drive letters, `..`, the project root itself, and any existing symbolic link or junction that resolves outside the project are rejected with `E0510`. Atlas also refuses to write through a symlinked file or folder inside `out_dir` (`E0511`), so an untrusted project cannot redirect its output to overwrite files elsewhere.

---

## Validation Diagnostics

| Code | Trigger | Meaning |
| --- | --- | --- |
| `E0320` | `theme: "custom"` with empty/missing `styles` | `styles: [...]` is required when `theme` is `"custom"`. |
| `E0321` | `default_mode` not in `modes` | `default_mode` must match one of the declared `modes`. |
| `E0322` | Invalid or unsafe path in `styles` | Path escapes the project root (`resolve_contained_path`). |
| `W0322` | Style file in `styles` not found on disk | Emits a warning and skips the missing CSS file without aborting the build. |
| `E0510` | Unsafe `input_dir` or `out_dir` | The folder is absolute, uses `..`, is the project root (`out_dir`), or resolves outside the project through a link. |
| `E0511` | Symbolic link inside `out_dir` | An output file or folder is a link (or resolves outside `out_dir`); Atlas refuses to write through it. |
