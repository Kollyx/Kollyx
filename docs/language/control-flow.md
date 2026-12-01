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

## CLI options (`cli.*`)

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
