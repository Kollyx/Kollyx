# LaTeX Extraction and Fragment Binding

One of the primary goals of the bridge is **eliminating drift** between formal `.kxp` proofs and manuscript text. Every public `.kxp` declaration is automatically rendered to LaTeX from the exact term stored in the kernel environment.

## How Signatures Are Extracted

For each public declaration `decl` in `CheckedFile::declarations`:

1. `Session::decl_type_text(&decl.name)` looks up `self.elab.sigs.get(name)` and formats `sig.ty` using `engine::show(&[], &sig.ty)`.
2. Because `sig.ty` is the elaborated term that passed kernel typechecking, any implicit arguments, universe levels, or notation resolved during elaboration are faithfully reflected in the extracted statement.

## Environment Mapping (`format_kxp_decl_tex`)

`klx-eval` maps the declaration's `klx_proof::DeclKind` to a standard LaTeX theorem-like environment:

| `DeclKind` in `.kxp` | LaTeX Environment |
|---|---|
| `DeclKind::Theorem` (`claim`, `theorem`) | `\begin{theorem}[...]` |
| `DeclKind::Axiom` (`assume`, `axiom`) | `\begin{axiom}[...]` |
| `DeclKind::Def` (`define`) | `\begin{definition}[...]` |
| `DeclKind::Inductive` (`data`) | `\begin{definition}[...]` |
| `DeclKind::Primitive` (`primitive`) | `\begin{definition}[...]` |

## Math Symbol Translation (`kxp_math_to_tex`)

Unicode mathematical operators produced by `engine::show` are translated into standard LaTeX math commands inside `$...$`:

| `.kxp` Unicode | LaTeX Output |
|---|---|
| `∀`, `∃` | `\forall `, `\exists ` |
| `→`, `↔` | `\to `, `\leftrightarrow ` |
| `∧`, `∨`, `¬` | `\land `, `\lor `, `\neg ` |
| `≤`, `≥`, `≠` | `\le `, `\ge `, `\neq ` |
| `×` | `\times ` |
| `ℕ`, `ℤ`, `𝔹` | `\mathbb{N}`, `\mathbb{Z}`, `\mathbb{B}` |

Declaration names and axiom names are escaped with `escape_tex_cell` (e.g. `add_zero` → `add\_zero`) so underscores and special TeX characters never break LaTeX compilation.

## Axiom Provenance

If `decl.axioms` is non-empty (meaning the kernel recorded that the proof depends on one or more axioms such as `propext` or user-declared `assume` items), `format_kxp_decl_tex` appends a provenance note right inside the environment:

```latex
\begin{theorem}[my\_thm]
$\forall n : Nat, ...$\quad \text{(axioms: my\_axiom)}
\end{theorem}
```

## Dual Binding: `Value::Tex` and `FragmentIr`

Every extracted declaration is registered in **two** places in `Evaluator`:

1. **`self.vars[key] = Value::Tex(tex)`**:
   - Can be assigned (`@stmt = add_zero;`), passed into `template` / `macro` / `fn` parameters of type `tex`, or interpolated into `.klx` strings.
2. **`self.plan.fragments[key] = FragmentIr { name, tex, file, span }`**:
   - Automatically available as a named TeX fragment in manuscripts, so `\klxuse{add_zero}` (or `\klxuse{proofs.add_zero}` when aliased) injects the kernel-verified statement directly into the compiled `.tex` / `.pdf` / HTML output.
