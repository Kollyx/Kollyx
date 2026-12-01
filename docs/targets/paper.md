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

Use `theme: "dark";` (or `dark: true;`) inside `paper`, or pass `--dark` on the CLI (`kollyx build --dark` / `kollyx pdf file.tex --dark`) to render PDFs with a `#11151e` slate background and contrast-adapted colors. For custom colors, margins, and block styling across both PDF and HTML/slides, attach a `.kxs` stylesheet via `style: "theme.kxs";` (see [Stylesheets](../extras/styles.md)).

## Double-Blind Review (`--anonymize`)

With `--anonymize`, `anonymize: true;`, or `strip_git_metadata: true`, the compiler masks authors and strips acknowledgments and identifying metadata.

## Composable Publication Profiles (`profile` / `use`)

Declare reusable, composable publication profiles at top level (with optional `pub` visibility for sharing across modules and Vellyum packages):

```klx
profile base_math {
    prelude: [math_macros];
    outputs: [pdf];
}

pub profile arxiv use base_math {
    journal: "arxiv";
    prelude: [arxiv_layout];
    outputs: [pdf, html];
    acknowledgments: true;
}

profile blind_review use arxiv {
    anonymize: true;
    acknowledgments: false;
    strip_git_metadata: true;
}

paper my_paper use blind_review {
    title: "Composable Styles";
    outputs: [pdf];
}
```

Profiles can inherit from one or more parent profiles via `use parent1, parent2` (or `profile: ...;` / `use: [...];` inside a target body). `prelude` lists are merged in order, while scalar properties (`journal`, `outputs`, `acknowledgments`, `strip_git_metadata`, `anonymize`, `style`) override earlier profiles, and the target's own properties take highest precedence. See the full [Composable Publication Profiles guide](../extras/profiles.md).

## Article Verification Reports

When a `paper` target includes `@formal` theorems or proof sets, `kollyx build` automatically emits `verification-report.md` and `verification-report.json` alongside the paper's compiled outputs, listing each theorem's linked proof, kernel, axioms, in-document dependencies, stdlib fingerprint, and package dependencies. See [Formal Proofs (`@formal`)](../verification/formal-proofs.md#article-verification-reports---formal-report).
