# Typed TeX Templates (`template`)

A template combines TeX text with named, typed parameters. It is intended for repeated document
structures such as theorem/proof/reference blocks, abstracts, notices, or title pages. Parameter
types are validated before TeX is emitted.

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
````

Call the template and assign its TeX result to an `@` variable to create a fragment:

````klx
@main_theorem = theorem_block(
    label: "thm:etale-descent",
    title: "Étale descent",
    statement: ```tex
        $H^i_{\mathrm{et}}(X, \mathcal{F}) \cong H^i(\mathcal{C}, \mathcal{F})$
    ```,
    proof: "Use the Čech-to-derived spectral sequence.",
    refs: [scholze12, hartshorne77],
);
````

Place the fragment in a `.tex` or `.md` manuscript with `\klxuse{main_theorem}`. Its labels,
theorems, and proofs are scanned like other input files and participate in reference resolution,
linting, slides, and extracts. For fragments from an imported module, qualify the name, such as
`\klxuse{shared.main_theorem}`.

## Template placeholders

| Form | Meaning |
|---|---|
| `{{name}}` | Insert a parameter. Lists are rendered as comma-separated values. |
| `{{#if name}}...{{else}}...{{/if}}` | Render one branch depending on whether the argument is non-empty or `true`. `else` is optional. |
| `{{#each items as item}}...{{item}}...{{/each}}` | Repeat the body for every member of a `list<T>` parameter. |

Triple braces let a placeholder sit inside a TeX brace pair: `\label{{{label}}}` expands to
`\label{thm:...}`. A `string` parameter is escaped for TeX (`&`, `_`, `%`, and other special
characters); a `tex` parameter is inserted raw. Use `tex` only for content intended to contain TeX.

## Compile-time checks

`kollyx check` and `kollyx build` validate the template declaration and its calls before emitting
TeX:

- Unknown parameter types (`E0230`), duplicate parameters (`E0231`), malformed or unclosed
  placeholders (`E0232`), unknown placeholders or `#each` over a non-list (`E0233`), and unbalanced
  TeX (`E0234`) are declaration errors.
- Calls reject type mismatches (`E0220`), positional arguments after named ones (`E0221`), unknown
  names (`E0222`), duplicates (`E0223`), missing required arguments (`E0224`), and undeclared
  citations (`E0225`).
- Repeated labels are rejected (`E0226`); calling a template as a statement and discarding its
  output is rejected (`E0227`); malformed expanded TeX is rejected (`E0229`).
- Calls in branches or loops that do not execute are still statically checked when their arguments
  are literals.

For parameter types, see [Functions: Parameter Types](functions.md#parameter-types).
