# Runtime Evaluation via NbE

Computable `.kxp` definitions (`define`) can be executed directly from `.klx` expressions, templates, and `@verify` / `@check_eq` blocks. This lets manuscripts generate tables, numeric invariants, and symbolic assertions backed by kernel-checked logic.

## Which Declarations Are Callable?

When importing a `.kxp` module, `klx-eval` checks `Session::is_definitional(&decl.name)`:

- **`true`** (`sig.body.is_some()`): Declarations introduced with `define` (including recursive functions compiled to recursors or structural equations). Registered in `Evaluator::kxp_fns` as a `KxpBridgeFn`.
- **`false`** (`sig.body.is_none()`): Theorems (`claim`), axioms (`assume`), and type/constructor symbols (`data`, `primitive`). These are bound only as LaTeX fragments (`Value::Tex`), not as callable functions.

## Call Dispatch in `.klx`

In both expression position (`Expr::Call`, e.g. `@x = add(2, 3);` or `"${add(2, 3)}"`) and statement position (`eval_call_stmt`):

1. `Evaluator` resolves the callable key (`resolve_callable_key`).
2. Before falling back to `.klx` user-defined functions (`self.fns`) or builtins, it checks `self.kxp_fns`.
3. If a `KxpBridgeFn` is found, `Evaluator::eval_kxp_call` marshals the arguments, invokes `Session::eval_call`, and converts the result back into a `.klx` `Value`.

## Value Marshaling (`Value` ↔ `BridgeValue`)

### `.klx` → `.kxp` (Arguments)

| `.klx` `Value` | `BridgeValue` | Notes |
|---|---|---|
| `Value::Int(n)` with `n >= 0` | `BridgeValue::Nat(n as u128)` | Passed as `Val::Lit(n)` (kernel natural number literal) |
| `Value::Int(n)` with `n < 0` | Error `E0221` | `Nat` is non-negative |
| `Value::Bool(b)` | `BridgeValue::Bool(b)` | Passed as `Bool.true` or `Bool.false` |
| `Value::String(s)` / `Value::Tex(s)` | `BridgeValue::Expr(s)` | Passed as a constant reference `Head::Const(s)` |
| Named argument (`name: val`) | Error `E0220` | `.kxp` bridge calls accept positional arguments only |
| Other types (`List`, `Map`, `Struct`, `Quantity`) | Error `E0221` | Unsupported bridge argument type |

### `.kxp` → `.klx` (Return Value)

Inside `Session::eval_call`:

1. `Elab::eval` instantiates `Tm::Const(name, [Lv::Zero; universe_params])`.
2. Each `BridgeValue` argument is applied in order via `Elab::apply`.
3. `val_to_bridge` reduces the result to Weak Head Normal Form (`Elab::whnf`) and decodes it:
   - `Val::Lit(n)` → `BridgeValue::Nat(n)` → `Value::Int(i64)` (or **`E0222`** if `n > i64::MAX`).
   - `Nat.zero` → `BridgeValue::Nat(0)` → `Value::Int(0)`.
   - `Nat.succ(inner)` → recursively reduces `inner` (up to depth `4096`) and increments → `Value::Int`.
   - `Bool.true` / `Bool.false` → `BridgeValue::Bool` → `Value::Bool`.
   - Any other normal form (e.g. partially applied or symbolic expression) → `Elab::quote(0, &w)` + `engine::show` → `BridgeValue::Expr(s)` → `Value::Tex(format!("${}$", kxp_math_to_tex(&s)))`.

## Example: `@check_eq` with `.kxp` Evaluation

```klx
import { add } from "./proofs.kxp";

@check_eq nat_addition {
    lhs: "${add(2, 3)}";
    rhs: "5";
}
```

Here `${add(2, 3)}` evaluates `add` inside the `.kxp` NbE evaluator to `Value::Int(5)`, interpolates `"5"`, and `@check_eq` confirms equality.
