# Control Flow (`for` and `if`/`else`)

## Conditionals (`if` / `else`)

Can be used at top-level or inside `paper`, `exam`, `fn`, and `macro` blocks:

```klx
if cli.anonymize {
    authors: ["Anonymous"];
} else {
    authors: @authors;
}
```

## CLI Flags Accessible in the DSL (`cli.*`)

- `cli.anonymize` — `true` when `--anonymize` is passed
- `cli.solutions` — `true` when `--solutions` is passed
- `cli.locked` — `true` when `--locked` is passed
- `cli.target` — value of `--target <name>` (defaults to `"ams"`)

## Loops (`for`)

Iterate over lists or ranges (`1..=N`):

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
