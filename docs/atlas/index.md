# Atlas — Docstring Documentation Generator

**Atlas** is Kollyx's built-in documentation generator. Declared directly in a `.klx` file via an `atlas <name> { ... }` target block, it extracts docstrings (`//!`, `///`, `/** */`) from your Kollyx project and scans additional `.klx`, `.kxp`, and `.md` files in `input_dir` to produce publication-grade Markdown, LaTeX, PDF, and interactive `web-paper` HTML documentation.

## Pages in this section

- [Configuration Reference (`atlas` block)](configuration.md) — Every field, default value, type, and validation error (`E0320`, `E0321`, `E0322`).
- [Docstrings & Input Scanning](docstrings.md) — How `//!`, `///`, `/** */`, doctest `#` lines, and `input_dir` files are collected and structured.
- [Theming, Custom CSS & Color Modes](theming-and-modes.md) — Built-in `"default"` theme, `"custom"` theme with `styles`, and `modes` / `default_mode` switching.
- [Creating a Custom CSS Theme (Full Reference)](custom-themes.md) — Complete guide with all CSS variables, colors, classes, selectors, and a copy-paste base theme template.
- [Output Formats & Artifacts](outputs.md) — Details of `README.md`, `<name>.tex`, `<name>.pdf`, and `index.html`, plus `auto_toc`, `merge_bibliography`, and `unify_glossary`.

## Quick Example

```klx
//! Core mathematical utilities for the project.

/// Computes the square of `x`.
fn square(x: int) {
    return x * x;
}

atlas function_name {
    title: "Function Name Atlas";
    theme: "default";
    modes: ["light", "dark"];
    default_mode: "light";
    auto_toc: true;
    merge_bibliography: true;
    unify_glossary: true;
    journal: ams;
    outputs: [pdf, web-paper];
    input_dir: "docs/";
    out_dir: "docs/atlas/";
}
```

## Compilation Pipeline

1. **Lexing & Parsing (`klx-syntax`)**: `atlas <name> { ... }` is parsed as `Stmt::Target` with `TargetKind::Atlas`.
2. **Evaluation & Validation (`klx-eval`)**: Properties are evaluated into `AtlasTarget` (`TargetIr::Atlas`), enforcing `styles` when `theme == "custom"` and checking `default_mode` against `modes`.
3. **Artifact Generation (`klx-backend` + `klx-pdf`)**: `compile_atlas` writes `README.md` (`atlas-markdown`), `<name>.tex` (`atlas-latex`), and—according to `outputs`—`<name>.pdf` (`atlas-pdf`) and `index.html` (`atlas-web-paper`) into `out_dir`.
