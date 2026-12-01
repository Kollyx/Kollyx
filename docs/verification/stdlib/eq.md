# `std:eq` — Equality

The equality type. Every other module depends on it, directly or indirectly, and the `a = b` notation of the proof language is an abbreviation for `Eq(a, b)`.

```kxp
import "std:eq";
```

| | |
| --- | --- |
| **Source** | [`stdlib/eq.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/eq.kxp) |
| **Depends on** | nothing |
| **Used by** | [`std:logic`](/docs/verification/stdlib/logic.md), [`std:arith`](/docs/verification/stdlib/arith.md) |
| **Axioms** | none |

## Declarations

### `Eq`

```kxp
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop {
    refl: Eq(a, a);
}
```

`Eq(a, b)`, written `a = b`, is the proposition that `a` and `b` are the same value of type `A`. It is an inductive family indexed by `b`: its only constructor, `Eq.refl(a)`, proves `a = a`. The type `A` is implicit and inferred from `a`, and `A` may live in any universe (`Sort[u]`), so propositions, types, and functions can all be compared.

The kernel generates the eliminator `Eq.rec`. Given a proof of a property of `a` and a proof `h: a = b`, it returns the same property of `b`. The elaborator infers the property from the expected type, so a rewrite needs no explicit motive:

```kxp
claim symm(A: Type, a: A, b: A, h: a = b): b = a => Eq.rec(Eq.refl(a), h);
```

Here the expected type `b = a` is abstracted over `b`, the property becomes `x = a`, the base case is `Eq.refl(a): a = a`, and `Eq.rec` transports it along `h`.

### Constructors and eliminator

| Name | Type (informally) | Meaning |
| --- | --- | --- |
| `Eq.refl(a)` | `a = a` | Reflexivity. Also proves `a = b` whenever `a` and `b` are definitionally equal, which is what the `reflexive` proof step uses. |
| `Eq.rec(base, h)` | `P(a) → a = b → P(b)` | Transport along an equality. `rewrite` and `simplify` build their proofs with it. |

## Derived lemmas

`std:eq` defines only the type. The usual lemmas live in [`std:logic`](/docs/verification/stdlib/logic.md): `Eq.symm`, `Eq.trans`, `Eq.subst`, `Eq.mp`, `congrArg`, `congrFun`, and `congr`. [`std:arith`](/docs/verification/stdlib/arith.md) also has `eq_symm` and `eq_trans` specialized to `Nat`.

## Examples

```kxp
import "std:eq";

claim transport(A: Type, P: A -> Prop, a: A, b: A, h: a = b, pa: P(a)): P(b) => Eq.rec(pa, h);

claim functions_equal(A: Type, f: A -> A): f = (fn(x: A) => f(x)) => Eq.refl(f);
```

The second claim holds by reflexivity because the kernel has η-conversion: a function is definitionally equal to `fn(x) => f(x)`.
