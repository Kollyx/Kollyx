# Composable Publication Profiles (`profile` / `use`)

Publication profiles let you package reusable styling, preludes, output formats, and anonymization rules into named, composable blocks that can be shared across targets, modules, and Vellyum packages.

## Declaring a Profile

Declare a profile at top level with `profile` (or `pub profile` to export it from a module or Vellyum package):

```klx
prelude base_math ```tex \newcommand{\R}{\mathbb{R}} ```
prelude arxiv_layout ```tex \usepackage{microtype} ```

pub profile base_math_prof {
    prelude: [base_math];
    outputs: [pdf];
}

pub profile arxiv use base_math_prof {
    journal: "arxiv";
    prelude: [arxiv_layout];
    outputs: [pdf, html];
    acknowledgments: true;
    style: "themes/arxiv.kxs";
}
```

## Composing Profiles (`use`)

Profiles can inherit from one or more parent profiles via `use` in the header or via `use:` / `profile:` inside the profile body:

```klx
profile blind_review use arxiv {
    anonymize: true;
    acknowledgments: false;
    strip_git_metadata: true;
}
```

Multiple parents are evaluated left-to-right (`profile combined use base_a, base_b { ... }`), and cyclic inheritance is rejected at compile time (`E0202`).

## Applying Profiles to Targets

You can apply one or more profiles to any top-level target (`paper`, `exam`, `slides`, `extract`, `anthology`) either in the target header or inside the target body:

```klx
// Header syntax (comma-separated list)
paper main use arxiv, blind_review {
    title: "Composable Publication Pipelines";
    inputs: ["src/01_intro.tex"];
    outputs: [pdf];
}

// Body property syntax (single identifier/string or list)
slides talk {
    from: main;
    use: clean_slides;
    outputs: [pdf, html];
}
```

> [!NOTE]
> Profiles are expanded at the target level (`paper`, `exam`, `slides`, `extract`, `anthology`). Only properties valid for the target kind are accepted after expansion (for example, `anonymize` is valid on `paper`, and `style` is valid on `paper` and `slides`).

## Merge & Precedence Rules

When profiles are composed and applied to a target, Kollyx merges them in order:

1. **Parent profiles** (recursively, left-to-right).
2. **Child profile** properties.
3. **Target's own properties** (highest precedence).

- **`prelude` lists are merged additively** (preserving order and deduplicating entries): in the example above, `main` receives both `base_math` and `arxiv_layout`.
- **Scalar and list properties** (`journal`, `outputs`, `acknowledgments`, `strip_git_metadata`, `anonymize`, `theme`, `style`) override earlier profiles.
- **`anonymize: true`** (on `paper`): enables `anonymize` on the paper target and defaults `acknowledgments` to `false` and `strip_git_metadata` to `true` unless explicitly overridden.

## Sharing Profiles via Imports & Vellyum

Exported profiles (`pub profile`) can be imported from local `.klx` modules or Vellyum packages using either aliased or selective imports:

```klx
import "pkg:journal-presets@0.1.0" as presets;

paper submission use presets.ieee_double_blind {
    title: "Modular Formalism";
    inputs: ["src/main.tex"];
}
```

## Diagnostics

| Code | Cause |
| --- | --- |
| **`E0202`** | Cyclic profile inheritance (`A use B` and `B use A`). |
| **`E0236`** | Referenced profile does not exist. |
| **`E0270`** | Attempted to use a non-`pub` profile from an imported module. |
| **`E0271`** | Selective import `import { missing } from ...` could not find the profile. |
