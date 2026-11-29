# Papers and Monographs (`paper`)

The `paper` target compiles `.tex`/`.md` manuscripts into **PDF** (native `klx-pdf` engine), interactive **Web-Paper HTML** (with citation/reference/formal-proof popovers), and **LaTeX**:

```klx
paper main {
    title: "Adic Spaces and Condensed Mathematics";
    authors: ["C. Almeida", "E. Noether"];
    inputs: ["src/intro.tex", "src/main.tex"];
    prelude: [core_macros];
    bibliography: "generated/refs.bib";
    formal: "adic_lean";
    journal: "ams"; // presets: ams, arxiv, abnt, ieee, springer, etc.
    theme: "dark";  // or `dark: true;` for dark-mode PDF
    outputs: [pdf, web-paper, latex];

    variant arxiv {
        journal: "arxiv";
        out_dir: "dist/arxiv";
    }

    glossary {
        extract_symbols: true;
        detect_conflicts: true;
        output: "dist/glossary.tex";
    }

    web {
        hover_popovers: ["ref", "eqref", "cite", "formal"];
        math_renderer: "katex-ssr";
    }
}
```

## Dark-Theme PDFs

Use `theme: "dark";` (or `dark: true;`) inside `paper`, or pass `--dark` on the CLI (`kollyx build --dark` / `kollyx pdf file.tex --dark`) to render PDFs with a `#11151e` slate background and contrast-adapted colors.

## Double-Blind Review (`--anonymize`)

With `--anonymize` or `strip_git_metadata: true`, the compiler masks authors and strips acknowledgments and identifying metadata.
