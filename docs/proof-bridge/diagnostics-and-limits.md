# Diagnostics, Soundness, and Limitations

## Diagnostic Reference

| Code | Trigger | Cause & Resolution |
|---|---|---|
| **`E0201`** | `import "...kxp"` | The `.kxp` file could not be read or failed `klx-proof` / `klx-kernel` verification. Fix the proof error reported in the `.kxp` file. |
| **`E0202`** | `import "...kxp"` | Circular import detected in `import_stack`. Break the cycle between modules. |
| **`E0220`** | `kxp_fn(arg: val)` | Named arguments are not supported when calling `.kxp` definitions. Pass positional arguments in parameter order. |
| **`E0221`** | `kxp_fn(arg)` | Argument type mismatch (e.g. negative `Int` for `Nat`, or `List`/`Map`/`Quantity`). Pass non-negative `Int`, `Bool`, or `String`. |
| **`E0222`** | `kxp_fn(...)` | Evaluation failure inside `Session::eval_call` (e.g. calling a non-definition or `u128` result overflowing 64-bit `Value::Int`). |
| **`E0270`** | `import { priv } from ...` | Attempted to selectively import a private symbol (`is_private`). |
| **`E0271`** | `import { missing } from ...` | Requested symbol was not found in the `.kxp` module's checked declarations. |

## Soundness Guarantees

- **Kernel-enforced truth**: `klx-eval` never trusts unverified `.kxp` syntax. Every imported `.kxp` file goes through full elaboration and independent kernel checking (`klx_kernel`) before any symbol is bound into `.klx`.
- **No silent drift**: LaTeX fragments bound from `.kxp` come directly from the kernel's `Sig::ty`, not from duplicated user-written TeX strings.
- **Axiom transparency**: If a `.kxp` theorem relies on axioms, those axiom names are surfaced directly in the generated LaTeX theorem block.
- **No unsound evaluation**: `Session::eval_call` only executes declarations that have a verified unfolding body (`sig.body.is_some()`), using the same NbE evaluator (`whnf` / `apply` / `quote`) used during typechecking.

## Current Boundaries & Limitations

1. **Positional arguments only**: `.kxp` functions with leading implicit type parameters (`{A: Type}`) cannot currently be inferred from `.klx` call sites; bridge functions should expose explicit parameters (`Nat`, `Bool`, etc.).
2. **Supported primitive bridge types**: Direct marshaling supports `Nat` (`Value::Int >= 0`), `Bool` (`Value::Bool`), and symbolic constant names (`Value::String` / `Value::Tex`). Arbitrary inductive structures return a formatted LaTeX expression (`Value::Tex`) rather than `.klx` `Value::Struct`/`Value::Enum`.
3. **Integer range**: `.kxp` `Nat` uses `u128` internally, while `.klx` `Value::Int` is `i64`. Returning a natural number larger than `i64::MAX` raises **`E0222`**.
4. **Unary `Nat.succ` decoding depth**: Recursive decoding of unary `Nat.succ(...)` chains is bounded at depth `4096` (kernel-accelerated `Val::Lit` integers have no such chain overhead).
