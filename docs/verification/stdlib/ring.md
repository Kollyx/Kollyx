# `std:ring` — Ring Normalization

The library behind the `ring` and `omega` proof steps: polynomial expressions over a commutative ring, their normal form, and the soundness theorem that turns equal normal forms into a proof of equality.

```kxp
import "std:ring";
```

| | |
| --- | --- |
| **Source** | [`stdlib/ring.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/ring.kxp) |
| **Depends on** | [`std:decidable`](/docs/verification/stdlib/decidable.md), [`std:classes`](/docs/verification/stdlib/classes.md), [`std:int_ring`](/docs/verification/stdlib/integers.md), [`std:lists`](/docs/verification/stdlib/lists.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

You rarely name these declarations: `ring` and `omega` build the proof terms that use them. See [Automation](/docs/verification/proof-language.md#automation).

## Expressions

```kxp
data Ring.Expr {
    atom(i: Nat): Ring.Expr;
    lit(n: Nat): Ring.Expr;
    add(a: Ring.Expr, b: Ring.Expr): Ring.Expr;
    mul(a: Ring.Expr, b: Ring.Expr): Ring.Expr;
    neg(a: Ring.Expr): Ring.Expr;
    sub(a: Ring.Expr, b: Ring.Expr): Ring.Expr;
}
```

| Declaration | Meaning |
| --- | --- |
| `Ring.lookup(xs, i)` | The `i`-th element of the list `xs`, or `0` past its end. `ring` passes the atoms of the goal as `xs`. |
| `Ring.Expr.eval(ρ, e)` | The value of `e` in a ring `A` with `CommRing(A)`, where `ρ: Nat -> A` gives the atoms. |

## Normal form

A polynomial is a list of signed monomials. `Ring.Mono` has a sign `pos: Bool` and a list of atom indices `vars`; its value is `±` the product of the atoms.

| Declaration | Meaning |
| --- | --- |
| `Ring.expand(e)` | Expands products and negations into a list of monomials. A literal `n` becomes `n` copies of the monomial `1`. |
| `Ring.monoSort`, `Ring.sortPoly` | Sorts the atoms of each monomial, then the monomials, so that equal monomials are adjacent. |
| `Ring.cancel(p)` | Removes each monomial together with an adjacent copy of opposite sign. |
| `Ring.normalize(e)` | `Ring.cancel(Ring.sortPoly(List.map(Ring.monoSort, Ring.expand(e))))` |
| `Ring.sumPoly(ρ, p)` | The value of a polynomial: the sum of its monomials. |

Each step preserves the value: `Ring.sum_expand`, `Ring.sum_map_sort`, `Ring.sum_sort`, and `Ring.sum_cancel`. Together they give `Ring.sum_normalize`.

## Soundness

| Claim | Statement |
| --- | --- |
| `Ring.sum_normalize(ρ, e)` | `Ring.sumPoly(ρ, Ring.normalize(e)) = Ring.Expr.eval(ρ, e)` |
| `Ring.sound(ρ, e1, e2, h)` | `Ring.normalize(e1) = Ring.normalize(e2)` gives `Ring.Expr.eval(ρ, e1) = Ring.Expr.eval(ρ, e2)`. |
| `Ring.nat_eq(h)` | `Int.ofNat(a) = Int.ofNat(b)` gives `a = b`. |

`ring` proves a goal with `Ring.sound(Ring.lookup(atoms), e₁, e₂, Eq.refl(Ring.normalize(e₁)))`. The kernel accepts `Eq.refl` only when both normal forms evaluate to the same list, so the check is a computation, not a search. A `Nat` goal is proved for the images of its atoms in `Int` and brought back with `Ring.nat_eq`.

## Examples

```kxp
import "std:ring";

claim square(a: Int, b: Int): (a + b) * (a + b) = a * a + 2 * (a * b) + b * b { ring; }
claim generic(A: Type, instance r: CommRing(A), x: A, y: A): (x - y) * (x + y) + y * y = x * x { ring; }
claim naturals(m: Nat, n: Nat): (m + n) * (m + n) = m * m + 2 * (m * n) + n * n { ring; }
claim linear(x: Nat, y: Nat, h1: x + y ≤ 10, h2: 3 ≤ x): y ≤ 7 { omega; }
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:ring`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Algebra.ring_neg_mul_neg` | `claim Mathlib.Algebra.ring_neg_mul_neg levels(u)(implicit A: Type[u], implicit plus: A -> A -> A, implicit times: A -> A -> A, implicit zero: A, implicit one: A, implicit neg: A -> A, h: Ring(A, plus, times, zero, one, neg), a: A, b: A): times(neg(a), neg(b)) = times(a, b)` |
| `claim` | `Mathlib.Algebra.comm_ring_sub_self` | `claim Mathlib.Algebra.comm_ring_sub_self levels(u)(implicit A: Type[u], instance r: CommRing(A), a: A): a - a = 0` |
| `claim` | `Mathlib.Algebra.field_nontrivial` | `claim Mathlib.Algebra.field_nontrivial levels(u)(implicit A: Type[u], implicit plus: A -> A -> A, implicit times: A -> A -> A, implicit zero: A, implicit one: A, implicit neg: A -> A, implicit inv: A -> A, h: Field(A, plus, times, zero, one, neg, inv)): Not(zero = one)` |
| `claim` | `Mathlib.Algebra.module_one_scale` | `claim Mathlib.Algebra.module_one_scale levels(u, v)(implicit R: Type[u], implicit V: Type[v], implicit addR: R -> R -> R, implicit mulR: R -> R -> R, implicit zeroR: R, implicit oneR: R, implicit negR: R -> R, implicit addV: V -> V -> V, implicit zeroV: V, implicit negV: V -> V, implicit scale: R -> V -> V, h: Module(R, V, addR, mulR, zeroR, oneR, negR, addV, zeroV, negV, scale), a: V): scale(oneR, a) = a` |
| `define` | `Mathlib.Algebra.RingHom` | `define Mathlib.Algebra.RingHom levels(u, v)(implicit A: Type[u], implicit B: Type[v], plusA: A -> A -> A, timesA: A -> A -> A, zeroA: A, oneA: A, plusB: B -> B -> B, timesB: B -> B -> B, zeroB: B, oneB: B, f: A -> B): Prop` |
| `define` | `Mathlib.Algebra.Ideal` | `define Mathlib.Algebra.Ideal levels(u)(implicit A: Type[u], plus: A -> A -> A, times: A -> A -> A, zero: A, neg: A -> A, s: Set(A)): Prop` |
| `claim` | `Mathlib.Algebra.ring_square_sum` | `claim Mathlib.Algebra.ring_square_sum(a: Int, b: Int): Int.mul(Int.add(a, b), Int.add(a, b)) = Int.add(Int.add(Int.mul(a, a), Int.add(Int.mul(a, b), Int.mul(a, b))), Int.mul(b, b))` |
| `claim` | `Mathlib.Algebra.diff_of_squares` | `claim Mathlib.Algebra.diff_of_squares(a: Int, b: Int): Int.mul(Int.sub(a, b), Int.add(a, b)) = Int.sub(Int.mul(a, a), Int.mul(b, b))` |
| `define` | `Mathlib.Algebra.Submonoid` | `define Mathlib.Algebra.Submonoid levels(u)(implicit A: Type[u], op: A -> A -> A, unit: A, s: Set(A)): Prop` |
| `define` | `Mathlib.Algebra.Subgroup` | `define Mathlib.Algebra.Subgroup levels(u)(implicit A: Type[u], op: A -> A -> A, unit: A, inv: A -> A, s: Set(A)): Prop` |
