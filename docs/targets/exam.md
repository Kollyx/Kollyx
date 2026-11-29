# Deterministic Exams (`exam`)

The `exam` target generates deterministic exam variants from a `seed` and a question `bank`, with optional answer keys and OMR bubble sheets:

```klx
exam midterm_v1 {
    seed: 202601;
    bank: ["banks/algebra.tex"];
    pick: 5;
    shuffle_questions: true;
    include_solutions: cli.solutions;
    journal: "abnt";
    outputs: [pdf];
}
```

Combined with `for v in 1..=5`, it generates multiple deterministic variants with a separate solution key when `--solutions` is passed.
