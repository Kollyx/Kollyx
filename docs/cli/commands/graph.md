# `kollyx graph`

Prints the dependency graph of the manuscript's results: definitions, lemmas, theorems, and corollaries, with an edge from each result to the results its proof refers to (`\ref` inside a `proof` block). Formal bindings are shown on each node.

## Usage

```bash
kollyx graph [--format mermaid | dot | json] [--target <name>] [--file <kollyx.klx>]
```

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `--format <fmt>` | `mermaid` | `mermaid`, `dot` (Graphviz), or `json`. Any other value is rejected. |
| `-t`, `--target <name>` | all | Graph only this target's manuscripts. |

The graph is printed to standard output and diagnostics are not, so the output can be redirected to a file directly. `graph` works offline.

## Formats

### Mermaid

```text
flowchart LR
  n0["Definition: def:ring-spec ✓Lean 4"]
  n1["Theorem: thm:main-descent ✓Lean 4"]
  n1 --> n0
```

Paste it into any Markdown viewer that renders Mermaid.

### Graphviz

```text
digraph TheoremDAG {
  rankdir=LR;
  node [shape=box, style="rounded,filled", fillcolor="#f8fafc", fontname="Inter"];
  n0 [label="Definition: def:ring-spec (Affine Spectrum) [Lean 4 ✓ verified]"];
  n1 [label="Theorem: thm:main-descent (Cohomological Descent) [Lean 4 ✓ verified]"];
  n1 -> n0;
}
```

Render it with `dot -Tsvg graph.dot -o graph.svg`.

### JSON

```json
{
  "nodes": [
    {"id": 0, "kind": "Definition", "label": "def:ring-spec", "formal": "AlgebraicGeometry.Spec.Top"},
    {"id": 1, "kind": "Theorem", "label": "thm:main-descent", "formal": "Cohomology.Descent.etale_exact"}
  ],
  "edges": [
    {"from": 1, "to": 0}
  ]
}
```

An edge `{"from": 1, "to": 0}` means that the proof of node 1 uses node 0.

## Examples

```bash
kollyx graph > graph.mmd
kollyx graph --format dot | dot -Tsvg -o graph.svg
kollyx graph --format json > graph.json
```

## See also

[`lint`](/docs/cli/commands/lint.md) rule `L304` reports lemmas that no theorem uses · [Formal proofs](/docs/verification/formal-proofs.md)
