# Symbolic CAS (`@verify`), Linter, and Formatter

## Symbolic Verification (`@verify` / `check_eq`)

Runs compile-time mathematical checks before emitting PDF/HTML:

```klx
@verify algebra_checks {
    identities: [
        "(a + b)^2 == a^2 + 2*a*b + b^2",
    ];
}
```

If any identity or check fails, compilation stops with a counterexample.

## Linter (`kollyx lint`)

Audits DSL style (including template fragments never placed with `\klxuse` — `L106`), LaTeX typography, unpinned sources (`!blake3` / `!sha256` / `!pin`), and proof consistency (`L101..L305`). Template fragments are linted as virtual `fragment:<name>` files; `--fix` never rewrites them (fix the template in the `.klx` instead):

```bash
kollyx lint --rules
kollyx lint --explain L202
kollyx lint --fix
```

## Formatter (`kollyx fmt`)

Formats `.klx` files, aligns `.tex` tables, and sorts `.bib` entries:

```bash
kollyx fmt
kollyx fmt --check
```
