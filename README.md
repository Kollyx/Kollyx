<p align="center">
  <img width="1280" height="640" alt="image" src="https://github.com/user-attachments/assets/360f06d0-59a8-4b02-9215-29a0df35c694" />
</p>

<p align="center"><a href="https://kollyx.org">Home Page</a> | <a href="https://kollyx.org/docs">Documentation</a></p>

Declarative academic build system with static theorem dependency analysis, symbolic CAS verification, and native 2D LaTeX typesetting for PDF and HTML.

## Features

1. **Declarative DSL (`.klx`)**

   - Variables (`@var`), loops (`for`), conditionals (`if/else`), `import`, and `prelude` (global LaTeX macros).
   - Build constants (`let year = 2026;`) with `${...}` string interpolation in titles, file names (`out_file: "dist/report_${year}.pdf"`), and metadata; built-in `build.*` variables (`build.date`, `build.year`, `build.target`, …, pinned by `SOURCE_DATE_EPOCH` for reproducible builds); and type-checked CLI overrides (`kollyx build -D year=2027`).
   - Physical quantities with units (`let v = 5 m/s;`, `9.81 m/s^2`, `100 km/h`, `8.314 J/(mol*K)`): SI prefixes, derived units, `*` / `/` / `^` arithmetic with compile-time dimension checks (`3 m + 2 s` is `E0250`), conversions (`to(v, "km/h")`), `siunitx` output (`si(v)`), and dimension-typed parameters (`quantity<m/s>`).
   - Functions (`fn`), macros (`macro`), and typed `template` blocks (e.g. *theorem + proof + reference*) with `string`, `int`, `bool`, `tex`, `label`, `cite`, `list<T>`, `map` parameters, optional params (`T?`), defaults, and named arguments — all checked at compile time (`E0220`–`E0234`: wrong types, malformed labels, unknown citation keys, duplicate labels, unbalanced TeX, missing/unknown arguments), even in `if` branches that never run. Expansions become fragments placed in manuscripts with `\klxuse{name}` (see [Typed Templates](#typed-templates)).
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

   - **Mini-CAS (`@verify` / `@check_eq`)**: Compile-time verification of algebraic identities (`sum`, `prod`, `binomial`, `C(n)`, `fib`) with counterexample diagnostics (`E0420`), OEIS series matching (`oeis:A000108`, etc. — `E0421`), matrix dimension typechecking (`E0422`), and 7-dimensional SI dimensional analysis of units and whole equations (`equation: "E = \frac{1}{2} m v^2"` with per-symbol units — `E0423`).
   - **Multi-prover `@formal`** links manuscript labels to Kollyx, Lean 4, Coq/Rocq, or Isabelle/HOL declarations. Native bindings report the axioms found by the kernel and contribute to formalization coverage. [Formal proof bindings](docs/verification/formal-proofs.md)
   - **Native proofs (`.kxp`, `kollyx prove`)** support local imports, definitions by pattern matching with structural recursion, structures, type classes with instance search and arithmetic notation (`a + b`, numerals), inductive families with functional recursive fields, quotient types, and proof steps for intermediate lemmas, focused subgoals, equality chains and alternative strategies. The embedded standard library includes well-founded recursion, ring laws for integers, rationals and Cauchy reals, logic, collections, sets, orders, finite linear algebra, and opt-in classical reasoning. [Proof language](docs/verification/proof-language.md) · [Module reference](docs/verification/stdlib/index.md)
5. **Developer Tooling, Bundling & Editor Support**

   - **`kollyx doc` (`-o <dir|file.md>`, `--no-test`)** generates Markdown documentation (`docs/index.md`, `docs/api.md`, `docs/<file>.md`) from `//!`, `///`, and `/** */` docstrings. It compiles and runs doctests with `assert`, `assert_eq`, hidden `# ` setup lines, and the `ignore`, `no_run`, and `should_fail` modifiers.
   - **`kollyx watch --serve`**: SHA-256 incremental watcher + HTTP/SSE hot-reload server (`/__kollyx_events`) for sub-15ms rebuilds and DOM hot-swap without losing scroll position.
   - **`kollyx bundle --arxiv`**: Flattens `\input`/`\include` into `ms.tex` (`\pdfoutput=1`), strips private `% TODO`/`FIXME` comments, injects static `.bbl`, audits forbidden ArXiv packages (`minted`, `\write18`, absolute paths), checks `--anonymize` leaks, and emits a `.tar.gz` archive.
   - **`kollyx fmt` / `kollyx fmt --check`**: Canonical formatter for `.klx` (with `sources` alignment and multi-line parameter/argument indentation), `.tex` (`align`/`tabular`/`tikzcd` column alignment), and `.bib` (alphabetical sorting).
   - **`kollyx lint` (`--fix`, `--rules`, `--explain`)**: 24-rule academic, LaTeX typography, and mathematical rigor linter (including `L106` for template fragments never placed with `\klxuse`).
   - **`kollyx init <template>`**: Project scaffolding for `paper`, `thesis`, `exam`, and `slides` (`--journal ams|arxiv|ieee|abnt|llncs|institutional`).

## Typed Templates

Declare a reusable block once, with typed parameters:

````klx
template theorem_block(
    label: label,
    title: string,
    statement: tex,
    proof: tex,
    refs: list<cite> = []
) ```tex
\begin{theorem}[{{title}}]\label{{{label}}}
{{statement}}
\end{theorem}
\begin{proof}
{{proof}}{{#if refs}} See~\cite{{{refs}}}.{{/if}}
\end{proof}
```

@main_thm = theorem_block(
    label: "thm:etale-descent",
    title: "Étale descent",
    statement: ```tex
        $H^i_{\mathrm{et}}(X, \mathcal{F}) \cong H^i(\mathcal{C}, \mathcal{F})$
    ```,
    proof: "Use the Čech-to-derived spectral sequence.",
    refs: [scholze12, hartshorne77],
);
````

Then place it in any `.tex` / `.md` input with `\klxuse{main_thm}`. Mistakes are reported before anything is typeset:

```text
error[E0220]: mismatched type for argument `title` of template `theorem_block`: expected `string`
  ╭─▸ kollyx.klx:17:12
17 │     title: 42,
   │            ^^ expected `string`, found `int` (42)
```

See the [language reference](docs/language/index.md), especially [parameter types](docs/language/functions.md#parameter-types) and [typed templates](docs/language/templates.md) for placeholder syntax (`{{x}}`, `{{#if}}`, `{{#each}}`) and validation errors.

## Constants and Build Variables

```klx
let year = 2026;
let edition = "2nd";

paper report {
    title: "Annual Report ${year} (${edition} ed.) — built ${build.date}";
    variant ams {
        journal: ams;
        out_dir: "dist/report_${year}";
    }
}
```

```bash
kollyx build -D year=2027 -D edition=3rd       # override constants (type-checked)
SOURCE_DATE_EPOCH=1796040000 kollyx build      # pin build.date for reproducible output
```

`let` constants are immutable (`E0240`), `-D` values must match the constant's type (`E0241`) and name a declared constant (`E0242`), and `build.*` names are checked (`E0243`). See [Variables and Interpolation](docs/language/variables-and-interpolation.md#constants-let).

## Quantities and Dimensional Analysis

```klx
let distance = 100 km;
let time     = 2 h;
let g        = 9.81 m/s^2;
let speed    = distance / time;              // m/s, from the dimensions

paper report {
    title: "Probe at ${to(speed, "km/h")}";  // "Probe at 50 km/h"
}

@verify physics {
    units kinetic  { equation: "E = \\frac{1}{2} m v^2";   vars: { E: "J"; m: "kg"; v: speed; }; }
    units pendulum { equation: "T = 2 \\pi \\sqrt{L / g}"; vars: { T: "s"; L: "m"; g: g; }; }
}
```

```text
error[E0250]: dimension mismatch: cannot add `3 m` [length (m)] and `2 s` [time (s)]
error[E0423]: equation `E = m * v` in `physics.wrong` is not dimensionally homogeneous:
              left side is energy (m^2·kg·s^-2), right side is momentum (m·kg·s^-1)
```

See [Quantities and Units](docs/language/quantities-and-units.md) and [Dimensional analysis of equations](docs/verification/symbolic-cas-and-lint.md#dimensional-analysis-of-equations).

## Workspace Crates

- `crates/klx-kernel` provides dependent type checking, normalization, definitional equality (with η and proof irrelevance), inductive families with generated recursors, quotient computation, and axiom tracking. [Native proof kernel](docs/verification/native-proof-kernel.md)
- `crates/klx-proof` parses `.kxp` and elaborates proof terms and tactic blocks into terms re-checked by `klx-kernel`. See the [proof language guide](docs/verification/proof-language.md).
- `crates/klx-syntax`: Zero-copy lexer (line & nested block comments, `${...}` string interpolation, quantity literals), SI units and dimensions table (`units` module), span diagnostics engine, AST (including `let` constants, typed parameters, and `template` declarations), and recursive-descent/Pratt parser.
- `crates/klx-eval`: Module loader (`import`), expression/control-flow evaluator (dimension-checked quantities, scoped `let` constants, `build.*` variables, `-D` overrides), static type checker and template engine for `fn` / `macro` / `template` (`typed` module), and HIR (`BuildPlan`, including TeX fragments) lowering.
- `crates/klx-resolve`: Scientific provider resolver, live HTTP/HTTPS prober, SHA-256 verifier, `.bib` synthesizer, and `kollyx.lock` manager.
- `crates/klx-analyze`: Static analyzer (`kollyx check`), theorem DAG builder (`kollyx graph`), LaTeX/Math syntax checker, 24-rule linter (`kollyx lint`), symbolic mini-CAS (`@verify`), and canonical formatter (`kollyx fmt`).
- `crates/klx-pdf` typesets LaTeX and 2D math in three passes, with PDF-1.4 outlines and links, `tikz-cd`, `pgfplots`, 16:9 slides, OMR sheets, and HTML/SVG math.
- `crates/klx-backend` compiles `paper`, `extract`, `anthology`, `slides`, and `exam` targets. It also provides project scaffolding (`init`), arXiv `.tar.gz` bundling (`bundle`), Markdown generation and doctests (`docgen`), and SSE hot reload (`watch`).
- `crates/kollyx-cli`: `kollyx` CLI binary (`build`, `init`, `doc`, `watch`, `bundle`, `fmt`, `check`, `syntax`, `lint`, `urls`, `graph`, `lock`, `pdf`).

## Kollyx CLI Quick Reference

| Command                          | Description                                                                                                             |
| :------------------------------- | :---------------------------------------------------------------------------------------------------------------------- |
| `kollyx init <template>`       | Scaffold a project (`paper`, `thesis`, `exam`, `slides`) with `--journal ams\|abnt`                            |
| `kollyx build`                 | Compile `.klx` targets to native PDF, LaTeX, Beamer 16:9 slides, OMR exams, and HTML (`-D k=v` overrides)           |
| `kollyx pdf <file.tex>`        | Compile a standalone `.tex` file directly to PDF (`--dark`, `-o <output.pdf>`)                                    |
| `kollyx watch --serve`         | Watch `.klx`, `.tex`, and `.md` for sub-15ms incremental rebuilds with SSE Hot-Reload                             |
| `kollyx prove file.kxp`        | Elaborate a `.kxp` proof file and re-check every declaration in the native kernel, listing the axioms each one uses |
| `kollyx doc`                   | Generate `docs/*.md` from docstrings and compile/execute fenced `.klx` doctests (`--no-test` to skip)             |
| `kollyx bundle --arxiv`        | Package a flattened, comment-stripped, static-`.bbl` `.tar.gz` for ArXiv upload                                     |
| `kollyx capsule`               | Build an `SLH-DSA`-signed Reproducibility Capsule (`.tar.gz` + `CAPSULE_MANIFEST.json`)                           |
| `kollyx fmt`                   | Canonically format `.klx` specs, align `.tex` `align`/`tabular` columns, and sort `.bib` (`--check`)        |
| `kollyx lint --fix`            | Run academic, mathematical rigor, and LaTeX typography linter (`--fix`, `--rules`, `--explain`, `--strict`)     |
| `kollyx check`                 | Verify citations, references, notation conflicts, `@verify` CAS, and `@formal` proofs                               |
| `kollyx test`                  | Run static checks, doctests, `@verify` CAS, and `@formal` proofs in one unified CI report                           |
| `kollyx syntax [file.tex]`     | Run fast compile-time LaTeX/DSL syntax check                                                                            |
| `kollyx cite <doi\|arxiv\|isbn>` | Fetch live citation metadata and insert into `sources { ... }` with `!blake3` and `!bib`                          |
| `kollyx urls`                  | Probe live HTTP/HTTPS connectivity of all providers, mirrors, and URLs in parallel                                      |
| `kollyx graph`                 | Export the static theorem dependency DAG in Mermaid, Graphviz DOT, or JSON                                              |
| `kollyx lock`                  | Resolve scientific providers and refresh `kollyx.lock` (`--locked` to verify)                                       |
| `kollyx keygen`                | Generate `SLH-DSA-128s` signing and `ML-KEM-768` encryption post-quantum keypairs                                   |
| `kollyx login` / `logout`      | Save or remove a registry token in the system credential store (Windows, macOS, Linux), so `publish` needs no `--token` |
| `kollyx publish`               | Publish a `.vlypkg` package or compiled paper to Vellyum (`--private`, `--encrypt-for`, `--dry-run`)            |
| `kollyx install [<pkg>[@ver]]` | Install from Vellyum (default), `--git`, `--external`, or `vellyum.toml` (`--locked` verifies `vellyum.lock`) |
| `kollyx outdated`              | List `vellyum.toml` dependencies with newer versions, SemVer breaking changes, and yank/security status             |
| `kollyx update [<pkg>...]`     | Selectively update `vellyum.lock` within SemVer constraints (`--dry-run`)                                               |
| `kollyx audit`                 | Audit `vellyum.lock` against `index.json` and `trusted_keys.toml` in CI without reinstalling (`--strict`, `--format json`) |
| `kollyx info <pkg>[@ver]`      | Inspect a package's README, slices, formal/CAS coverage, dependencies, and signatures before installing                 |
| `kollyx search [<query>]`      | Search published packages and papers in Vellyum                                                                         |
| `kollyx yank <pkg>@<ver>`      | Retract a published version with an `SLH-DSA` signature (`--reason`, `--undo`)                                    |
| `kollyx trust <pkg> <key>`     | Pin, list (`--list`), or remove (`--remove`) trusted PQC keys in `trusted_keys.toml`                              |
| `kollyx registry serve\|sync`   | Start a local Vellyum HTTP registry server (`--port 4100`) or mirror an upstream registry (`--from`)                |
| `kollyx lsp`                   | Start the Language Server for `import` autocomplete, diagnostics, and hover                                           |
| `kollyx help`                  | Print CLI usage, commands, and flags                                                                                    |
