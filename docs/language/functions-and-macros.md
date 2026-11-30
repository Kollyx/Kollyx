# Functions (`fn`), Macros (`macro`), Templates (`template`), and Modules (`import`)

## Functions (`fn`)

Functions encapsulate reusable logic and return values with `return`:

```klx
fn make_title(topic, part) {
    return topic + " — Part " + part;
}
```

They support local scoped parameters, `if`/`else`, `for`, and recursion (up to depth `64`).

## Macros (`macro`)

Macros expand declarations and targets (`paper`, `exam`, `slides`, `prelude`, `@var`) into the build plan:

```klx
macro make_paper(target_name, part_num, topic) {
    paper target_name {
        title: make_title(topic, part_num);
        journal: "ams";
        outputs: [pdf];
    }
}

make_paper("adic_part1", 1, "Adic Geometry");
```

When the target identifier (`target_name`) matches a string parameter/variable, Kollyx resolves the final target name dynamically.

## Typed Parameters

Parameters of `fn`, `macro`, and `template` may carry a type, a default value, or both.
Untyped parameters (as above) accept any value, so existing code keeps working.

```klx
macro make_paper(name: string, part: int, journal: string = "ams", draft: bool?) {
    paper name {
        title: "Part " + part;
        journal: journal;
    }
}

make_paper("adic_part1", 1);                          // positional
make_paper(part: 2, name: "adic_part2", journal: "ieee"); // named, any order
```

| Type         | Accepts                                                                 |
|--------------|-------------------------------------------------------------------------|
| `string`     | string literals / values (escaped when interpolated into a template)    |
| `int`        | integers                                                                |
| `bool`       | `true` / `false`                                                        |
| `tex`        | a ```` ```tex ```` block or a string; must have balanced `{}` and matching `\begin`/`\end` |
| `label`      | a `\label` key of the form `prefix:key` (e.g. `"thm:etale-descent"`)    |
| `cite`       | a citation key declared in some `sources` block (bare `scholze12` or `"scholze12"`) |
| `list<T>`    | a list whose every element is a `T` (`list<cite>`, `list<tex>`, …)      |
| `quantity`   | any number or quantity (`9.81`, `5 m/s`)                                |
| `quantity<U>`| a quantity with the dimension of unit `U`, in any compatible unit: `quantity<m/s>` accepts `36 km/h`; `quantity<1>` is a dimensionless number |
| `map`        | a map literal `{ key: value; }`                                         |
| `any`        | anything (same as leaving the type out)                                 |

- `T?` marks the parameter optional; when omitted it is empty (`""`, `0`, `false`, `[]`, `{}`).
- `name: T = default` is optional too, and uses `default` when omitted.
- Arguments are positional or named (`name: value`); positional arguments come first.

## Templates (`template`)

A template is a reusable TeX block — for example *theorem + proof + reference* — whose
parameters are checked at compile time:

````klx
/// Theorem + proof + references.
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
````

Calling a template produces TeX. Bind the result to a variable to make it a **fragment**:

````klx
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

and place it anywhere in a paper input (`.tex` or `.md`) with `\klxuse{...}`:

```tex
\section{Descent}
As shown in Theorem~\ref{thm:etale-descent}, ...
\klxuse{main_thm}
```

Fragments are scanned like any manuscript file, so their labels, theorems, and proofs join the
theorem DAG, `\ref` resolution, the linter, slides, and extracts. Fragments from an imported
module are addressed with the alias: `\klxuse{shared.some_block}`.

### Placeholder syntax

| Placeholder                                   | Meaning                                                |
|-----------------------------------------------|--------------------------------------------------------|
| `{{name}}`                                    | the argument; lists are joined with `,`                |
| `{{#if name}} … {{else}} … {{/if}}`           | branch on a non-empty / `true` argument                |
| `{{#each items as item}} … {{item}} … {{/each}}` | repeat for every element of a `list<T>` argument    |

`{{{x}}}` is read as a literal `{`, the placeholder `{{x}}`, then `}`, so `\label{{{label}}}`
expands to `\label{thm:...}`. A `string` argument is TeX-escaped (`&` → `\&`, `_` → `\_`, …);
pass a `tex` argument when you want raw TeX such as `$x^2$`.

### What is checked at compile time

Every check runs during `kollyx check` / `kollyx build`, before any TeX is emitted:

- **Declaration:** unknown types (`E0230`), duplicate parameters (`E0231`), malformed placeholders
  or unclosed `{{#if}}`/`{{#each}}` (`E0232`), placeholders that name no parameter or `#each` over
  a non-list (`E0233`, with a *did you mean* hint), and unbalanced TeX in the body (`E0234`, each
  `#if` branch must be balanced on its own).
- **Call site:** wrong type (`E0220` — e.g. `"Main theorem"` is not a `label`, `42` is not a
  `string`, `\frac{a}{b` is not valid `tex`), positional after named (`E0221`), unknown argument
  name (`E0222`), argument given twice (`E0223`), missing required arguments (`E0224`), unknown
  citation key (`E0225`, checked against all `sources` blocks), the same `label` produced twice
  (`E0226`), a template called as a statement whose TeX would be discarded (`E0227`), and an
  expansion that yields malformed TeX (`E0229`).
- **Static pass:** before evaluation, every call to a `fn` / `macro` / `template` declared in the
  file is checked for arity, argument names, and the types of literal arguments — including calls
  inside `if` branches and loops that never run in this build.
- **Manuscript:** `\klxuse{name}` must name an existing fragment (`E0402` in `kollyx check`,
  `E0502` in `kollyx build`), and `kollyx lint` warns about fragments that no input places
  (`L106`).

```text
error[E0220]: mismatched type for argument `title` of template `theorem_block`: expected `string`
  ╭─▸ kollyx.klx:17:12
17 │     title: 42,
   │            ^^ expected `string`, found `int` (42)
```

## Importing Modules and Packages (`import`)

- Local file:
  ```klx
  import "shared/macros.klx" as m;
  ```
- Vellyum package installed in `.kollyx/packages/`:
  ```klx
  import "pkg:comm-alg@0.2.0" as ca;
  ```

Preludes, variables, functions, macros, and templates imported with `as <alias>` are accessed via
`<alias>.<name>` (e.g. `@thm = shared.theorem_block(...);`). Imported modules go through the same
static checks as the main file.
