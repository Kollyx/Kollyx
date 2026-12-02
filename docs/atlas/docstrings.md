# Docstrings & Input Scanning

Atlas builds documentation directly from Kollyx docstrings without requiring a separate markup language.

---

## Supported Docstring Forms

1. **Module / File Docstrings (`//!`)**
   - Placed at the top of a `.klx` or `.kxp` file.
   - Multiple consecutive `//!` lines are joined into `BuildPlan.module_doc` (and module-level entries for `input_dir` files).
   - Rendered under **Overview** in LaTeX/PDF and HTML, and at the top of **Project API Docstrings** in Markdown.

2. **Item Line Docstrings (`///`)**
   - Placed immediately above any declaration (`let`, `@var`, `prelude`, `@formal`, `@verify`, `sources`, `fn`, `macro`, `template`, `paper`, `extract`, `anthology`, `atlas`, `slides`, `exam`).
   - Associated with the item's start byte offset in `Program.docs`.

3. **Block Docstrings (`/** ... */`)**
   - Multi-line doc comments immediately preceding an item; leading `*` prefixes are stripped automatically by `extract_doc_comments`.

---

## Doctest Hidden Setup Lines (`# ...`)

Docstrings may contain runnable `klx` doctests with `#`-prefixed hidden setup lines:

````klx
/// Computes `x * x`.
///
/// ```klx
/// # let base = 3;
/// assert_eq(square(base), 9);
/// ```
fn square(x: int) {
    return x * x;
}
````

When Atlas renders documentation (`strip_hidden_doctest_lines`), lines starting with `# ` inside fenced code blocks are stripped so readers only see the clean example while `doctest` still executes the setup.

---

## Project API Grouping

All evaluated items from `BuildPlan.item_docs` are grouped in deterministic section order:

- `let` constants (`const`)
- `@var` variables (`var`)
- `prelude` blocks
- `@formal` verification blocks
- `@verify` symbolic verification blocks
- `sources` and `source` bibliography entries
- `fn`, `macro`, `template`
- `paper`, `extract`, `anthology`, `atlas`, `slides`, `exam`

Each item includes its docstring (or `_Undocumented._` if omitted), target signature summary (when applicable), and source file path.

---

## Scanning `input_dir`

If `base_dir.join(atlas.input_dir)` exists, Atlas walks it recursively in sorted path order (`collect_atlas_input_entries`):

- **Exclusion:** Any file inside `out_dir` is skipped so Atlas never re-ingests its own generated outputs on rebuilds.
- **`.klx` and `.kxp` files:** Parsed with `extract_doc_comments`. Module-level `//!` comments become `Module <path>` entries, and each item-level `///` / `/** */` comment is paired with the next non-empty, non-comment source line as its signature heading.
- **`.md` files:** Non-empty Markdown files are included as supplementary documentation sections titled by their file stem.
- **Other extensions:** Ignored.
