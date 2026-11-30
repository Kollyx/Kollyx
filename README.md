<p align="center">
  <img width="1280" height="640" alt="image" src="https://github.com/user-attachments/assets/e7bddda3-6647-4cc4-943c-acb72a98f3b0" />
</p>

<p align="center"><a href="https://kollyx.org">Home Page</a> | <a href="https://kollyx.org/docs">Documentation</a></p>

Pure-Rust declarative academic build system, static theorem DAG analyzer, symbolic CAS verifier, and native 2D LaTeX-to-PDF/HTML typesetting engine (zero external crate dependencies).

## Features

1. **Declarative DSL (`.klx`)**
   - Variables (`@var`), loops (`for`), conditionals (`if/else`), `import`, and `prelude` (global LaTeX macros).
   - Typed `fn` / `macro` parameters and `template` blocks (e.g. *theorem + proof + reference*) with `string`, `int`, `bool`, `tex`, `label`, `cite`, `list<T>` parameters, named arguments and defaults — all checked at compile time (wrong types, unknown citation keys, duplicate labels, unbalanced TeX) and placed in manuscripts with `\klxuse{name}`.
   - Unified line comments (`//`, `#`, `%`) and nested block comments (`/* ... /* ... */ ... */`, `<!-- ... -->`).
   - Native scientific providers: `arxiv:`, `doi:`, `isbn:`, `hal:`, `oeis:` with automatic `.bib` generation (`!bib`), retries (`!retry(n)`), fallback mirrors (`||`), pinning (`!pin`), and FIPS 180-4 SHA-256 verification (`!sha256`), plus parallel live HTTP/HTTPS URL verification (`kollyx urls`).
   - Journal presets: `ams`, `arxiv`, `ieee`, `abnt`, `llncs`, and `institutional`, plus double-blind `--anonymize` mode.

2. **Native 2D LaTeX-to-PDF & Interactive HTML Engine (`klx-pdf` & `klx-backend`)**
   - **Native PDF-1.4 Typesetting**: 3-pass layout engine with clickable `/Subtype /Link` annotations (`\ref`, `\eqref`, `\cref`, `\cite`, `\url`, `\href`, `\printindex`, TOC) and native `/Type /Outlines` bookmark tree.
   - **Advanced Math & Deductive Structure**: `amsthm` / `thmtools` (`\theoremstyle{plain|definition|remark}`, `\declaretheorem`), `amsmath` / `mathtools` (`align`, `aligned`, `cases`, `dcases`, `\DeclareMathOperator`, `\DeclarePairedDelimiter` including starred `\norm*{x}`), `cleveref` (`\cref` / `\Cref` with singular & plural formatting), and native vector commutative diagrams (`\begin{tikzcd}`).
   - **Graphics, Plotting & Typography**: Native vector `TikZ`, `pgfplots` (`\begin{axis}` with analytic functions, `coordinates`, `ybar` histograms, `ymode=log`, `xlabel`/`ylabel`, `legend entries`), `microtype` paragraph justification, and direct UTF-8 `unicode-math` input (`∀, ∈, ℝ, ℤ, ℚ, ≅, ∂, ∇, ∞, ‖`).
   - **Bibliography, Glossaries & Index**: `biblatex` (`\textcite`, `\parencite`, `\autocite`, `\citeauthor`, `\citeyear`), `glossaries` / `acro` (`\newglossaryentry`, `\newacronym`, `\gls`, `\ac`, `\printglossary`, `\printacronyms`), and `imakeidx` (`\index`, `\printindex`).
   - **Macros & Conditional Compilation**: `xparse` (`\NewDocumentCommand` with `m`, `o`, `O{default}`, `s`, `\IfBooleanTF`, `\IfValueTF`), `\begin{comment}...\end{comment}`, `\includeonly`, and `\ifthenelse`.
   - **Publication-Grade Interactive `web-paper` HTML**: Sticky TOC sidebar, Symbolic CAS summary card, in-place theorem/proof cards, 2D HTML/CSS math, SVG `tikz-cd` diagrams, hover popovers, and Light/Dark theme toggle.

3. **Teaching, Presentations & Assessments**
   - **Automated Slides (`slides`)**: Extracts definitions, lemmas, theorems, corollaries, equations, and `tikz-cd` diagrams into a 16:9 Beamer PDF and keyboard-navigable interactive HTML deck.
   - **Deterministic Exams (`exam`)**: SplitMix64 seeded question & choice shuffling (`--solutions` toggle), vector OMR bubble answer sheet with QR/seed matrix, and automated `answer_key.json` / `.csv` generation.
   - **Extracts & Anthologies**: `extract` (statements without proofs) and `anthology` (multi-paper merge + auto-TOC + unified bibliography/glossary).

4. **Symbolic Verification & Multi-Prover Formalization**
   - **Mini-CAS (`@verify` / `@check_eq`)**: Compile-time verification of algebraic identities (`sum`, `prod`, `binomial`, `C(n)`, `fib`) with counterexample diagnostics (`E0420`), OEIS series matching (`oeis:A000108`, etc. — `E0421`), matrix dimension typechecking (`E0422`), and 7-dimensional SI physical unit analysis (`siunitx` — `E0423`).
   - **Multi-Prover `@formal` (`Lean 4`, `Coq/Rocq`, `Isabelle/HOL`)**: Tracks proof status (`verified`, `axiom-dependent`, `contains sorry/Admitted`) and renders a **Formalization Coverage** progress bar in the CLI, PDFs, 16:9 slides, and HTML.

5. **Developer Tooling, Bundling & Editor Support**
   - **`kollyx watch --serve`**: SHA-256 incremental watcher + HTTP/SSE hot-reload server (`/__kollyx_events`) for sub-15ms rebuilds and DOM hot-swap without losing scroll position.
   - **`kollyx bundle --arxiv`**: Flattens `\input`/`\include` into `ms.tex` (`\pdfoutput=1`), strips private `% TODO`/`FIXME` comments, injects static `.bbl`, audits forbidden ArXiv packages (`minted`, `\write18`, absolute paths), checks `--anonymize` leaks, and emits a `.tar.gz` archive.
   - **`kollyx fmt` / `kollyx fmt --check`**: Canonical formatter for `.klx` (with `sources` alignment), `.tex` (`align`/`tabular`/`tikzcd` column alignment), and `.bib` (alphabetical sorting).
   - **`kollyx lint` (`--fix`, `--rules`, `--explain`)**: 24-rule academic, LaTeX typography, and mathematical rigor linter.
   - **`kollyx init <template>`**: Project scaffolding for `paper`, `thesis`, `exam`, and `slides` (`--journal ams|arxiv|ieee|abnt|llncs|institutional`).
   - **Editor Extensions (`editors/`)**: Syntax highlighting, embedded LaTeX injection, snippets, and custom `.klx` icons for **VS Code / Antigravity / Cursor** (`.vsix`), **Zed** (Tree-sitter), and **JetBrains** (TextMate bundle & FileType XML).

## Workspace Crates

- `crates/klx-syntax`: Zero-copy lexer (line & nested block comments), span diagnostics engine, AST, and recursive-descent/Pratt parser.
- `crates/klx-eval`: Module loader (`import`), expression/control-flow evaluator, and HIR (`BuildPlan`) lowering.
- `crates/klx-resolve`: Scientific provider resolver, live HTTP/HTTPS prober, SHA-256 verifier, `.bib` synthesizer, and `kollyx.lock` manager.
- `crates/klx-analyze`: Static analyzer (`kollyx check`), theorem DAG builder (`kollyx graph`), LaTeX/Math syntax checker, 24-rule linter (`kollyx lint`), symbolic mini-CAS (`@verify`), and canonical formatter (`kollyx fmt`).
- `crates/klx-pdf`: Native pure-Rust 3-pass LaTeX & 2D math typesetter (PDF-1.4, `/Outlines`, clickable links, `tikz-cd`, `pgfplots`, 16:9 slides, OMR sheets, and 2D HTML/SVG math).
- `crates/klx-backend`: Multi-target compiler (`paper`, `extract`, `anthology`, `slides`, `exam`), project scaffolding (`init`), ArXiv `.tar.gz` bundler (`bundle`), and SSE hot-reload watcher (`watch`).
- `crates/kollyx-cli`: `kollyx` CLI binary (`build`, `init`, `watch`, `bundle`, `fmt`, `check`, `syntax`, `lint`, `urls`, `graph`, `lock`, `pdf`).

## Quick Start

```bash
cargo test
cargo run -- check
cargo run -- lint
cargo run -- fmt --check
cargo run -- graph --format mermaid
cargo run -- build --offline
cargo run -- bundle --arxiv
cargo run -- watch --serve
```
