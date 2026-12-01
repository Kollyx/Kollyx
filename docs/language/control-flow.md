# Control Flow (`for` and `if`/`else`)

Control-flow statements run while Kollyx evaluates a build file. They decide which declarations are
added to the build plan and how many times repeated declarations are produced.

## Conditionals (`if` / `else`)

An `if` condition is evaluated as a value and converted to truth: booleans use their own value;
integers and quantities are false at zero; strings and TeX are false when empty; lists and maps are
false when empty. Prefer a `bool` condition for clarity. `if` blocks do not create a new scope.

Conditionals can be used at top-level or inside target, function, and macro bodies:

```klx
if cli.anonymize {
    authors: ["Anonymous"];
} else {
    authors: @authors;
}
```

## CLI options

- `cli.anonymize` — `true` when `--anonymize` is passed
- `cli.solutions` — `true` when `--solutions` is passed
- `cli.locked` — `true` when `--locked` is passed
- `cli.target` — value of `--target <name>` (defaults to `"ams"`)

## Loops (`for`)

`for` iterates over a list or an integer range. Each iteration binds the current element to the loop
variable. A range is inclusive with `..=` and exclusive with `..`; its bounds must be integers.
Lists may contain any supported value type, including strings and quantities:

```klx
for preset in @journals {
    variant preset {
        journal: preset;
        out_dir: "dist/" + preset;
    }
}

for v in 1..=3 {
    exam variant_v {
        seed: 1000 + v;
        include_solutions: cli.solutions;
    }
}
```

Each iteration has its own local scope for `let` constants. The loop variable is available inside
that iteration and does not escape after the loop. A range whose end precedes its start produces no
items. A value that is neither a list nor a range is rejected with a diagnostic.

## Variant Conditionals (`when` and `match`)

Inside a `paper` block (including inside `variant` blocks) or at top level, you can use `when` and
`match` to vary preambles, authors, titles, or input files per `variant` or `journal` without
duplicating the `paper` block.

When a `paper` declares `variant` blocks, `variant` and `journal` are bound automatically for each
variant evaluation:

```kollyx
paper main {
    title: "Unified Title";
    authors: ["Alice", "Bob"];
    inputs: ["intro.tex"];

    when variant == "arxiv" {
        prelude: arxiv_style;
        inputs: ["intro.tex", "appendix.tex"];
    } else {
        prelude: camera_ready;
    }

    match journal {
        "ieee" | "acm" => {
            authors: ["Alice (IEEE)", "Bob (IEEE)"];
        }
        "arxiv" => {
            title: "Unified Title (Extended arXiv Version)";
        }
        _ => {}
    }

    variant arxiv {
        journal: arxiv;
        out_dir: "dist/arxiv";
    }

    variant conf {
        journal: ieee;
        out_dir: "dist/conf";
    }
}
```

`match` evaluates arms in order and executes the first matching arm:
- Literal patterns (`"arxiv"`, `42`, `true`) match by value.
- Or-patterns (`"ieee" | "acm"`) match if any pattern in the arm matches.
- Wildcard (`_`) or identifier patterns match any value (an identifier binds the matched value
  within the arm's scope).
- Struct and enum patterns (`Author { name: n, orcid: o }`, `Track.Short(p)`) destructure and bind
  fields inside the arm's scope.
- Multi-key patterns (`match variant, journal { "arxiv", "ieee" => ... }`) match multiple values at once.

