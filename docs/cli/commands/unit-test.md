# `kollyx unit-test`

Run standalone unit tests across `.klx`, `.kxp`, and `.kxs` files (alias: `kollyx unit`), with recursive discovery, negative-test directives, axiom assertions, and JSON reporting.

```bash
kollyx unit-test
kollyx unit-test tests/ examples/
kollyx unit-test ./theme.kxs --format json
kollyx unit-test --filter algebra --safe
```

## Options

| Option | Effect |
| --- | --- |
| `[PATH...]` | Files or directories to test recursively (defaults to the current directory, or `--file` if passed). |
| `--filter <SUBSTR>` | Run only test files whose path contains `<SUBSTR>`. |
| `--format <FMT>` | Output format: `text` (default) or `json`. |
| `--safe` / `--security-profile <P>` | Apply security profile and resource limits (`--disable-compute`, `--max-steps`, `--max-range`, etc.) when evaluating `.klx` tests. |

## What Each File Type Tests

1. **`.klx` files (`[KLX]`)**:
   - Parses (`parse_str`) and evaluates (`Evaluator`) the file under the active security profile and limits.
   - Runs static analysis (`analyze_plan`), `@verify` CAS checks, and embedded docstring doctests (`run_doctests`).
2. **`.kxp` files (`[KXP]`)**:
   - Verifies every declaration in the native proof kernel (`klx_proof::check_file`) and reports transitive axioms.
3. **`.kxs` files (`[KXS]`)**:
   - Parses the stylesheet (`StyleSheet::parse`), resolves both light and dark PDF themes (`resolved_pdf_theme`), and compiles light/dark CSS (`to_css`).

## Test Directives

Place directives in leading `//` comments (within the first 20 lines of a test file):

- `// @expect-error` or `// @expect-error <CODE_OR_SUBSTR>`: Expects the `.klx`, `.kxp`, or `.kxs` file to fail with a matching diagnostic code or message (useful for negative tests).
- `// @expect-no-axioms` (`.kxp` only): Fails if any checked declaration depends on an axiom.

## Exit Status

- `0` when at least one test file ran and all tests passed.
- `1` when any test failed or no matching `.klx`, `.kxp`, or `.kxs` files were found.

## See Also

- [`kollyx test`](test.md) · [`kollyx prove`](prove.md) · [Global Options](global-options.md)
