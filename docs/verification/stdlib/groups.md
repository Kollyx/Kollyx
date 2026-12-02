# `std:groups` — Group and Ring Theory

Theorems about the structures defined in [`std:algebra`](/docs/verification/stdlib/algebra.md): projections out of their laws, uniqueness of the identity, cancellation and inverses in groups, sign rules in rings, commutative monoids, semirings with `Nat` as an instance, and monoid homomorphisms.

```kxp
import "std:groups";
```

| | |
| --- | --- |
| **Source** | [`stdlib/groups.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/groups.kxp) |
| **Depends on** | [`std:algebra`](/docs/verification/stdlib/algebra.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

The structures take their operations as explicit arguments, so every theorem here is stated for an arbitrary carrier `A` and arbitrary operations, with the structure proof `h` as the first explicit argument.

## Projections

| Claim | Statement |
| --- | --- |
| `Monoid.assoc(h, a, b, c)` | `op(op(a, b), c) = op(a, op(b, c))` |
| `Monoid.one_op(h, a)`, `Monoid.op_one(h, a)` | `op(e, a) = a` and `op(a, e) = a` |
| `Group.inv_op_self(h, a)`, `Group.op_inv_self(h, a)` | `op(inv(a), a) = e` and `op(a, inv(a)) = e` |
| `Ring.additive(h)`, `Ring.multiplicative(h)` | The additive group and the multiplicative monoid of a ring. |
| `Ring.add_comm(h, a, b)`, `Ring.left_distrib(h, a, b, c)`, `Ring.right_distrib(h, a, b, c)` | The remaining ring laws. |

`Group.monoid` and `Field.ring` are in [`std:algebra`](/docs/verification/stdlib/algebra.md).

## Monoids and groups

| Claim | Statement |
| --- | --- |
| `Monoid.unit_unique(h, e2, right)` | A right identity `e2` equals the identity `e`. |
| `Group.op_left_cancel(h, k)` | `op(a, b) = op(a, c)` gives `b = c`. |
| `Group.op_right_cancel(h, k)` | `op(b, a) = op(c, a)` gives `b = c`. |
| `Group.inv_eq_of_op_eq_one(h, k)` | A left inverse is the inverse: `op(b, a) = e` gives `b = inv(a)`. |
| `Group.inv_inv(h, a)` | `inv(inv(a)) = a` |
| `Group.inv_one(h)` | `inv(e) = e` |
| `Group.inv_op(h, a, b)` | `inv(op(a, b)) = op(inv(b), inv(a))` |
| `Group.inv_injective(h, k)` | `inv(a) = inv(b)` gives `a = b`. |

## Rings

| Claim | Statement |
| --- | --- |
| `Ring.mul_zero(h, a)`, `Ring.zero_mul(h, a)` | `times(a, zero) = zero` and `times(zero, a) = zero` |
| `Ring.neg_mul(h, a, b)`, `Ring.mul_neg(h, a, b)` | `times(neg(a), b) = neg(times(a, b))` and `times(a, neg(b)) = neg(times(a, b))` |
| `Ring.neg_mul_neg(h, a, b)` | `times(neg(a), neg(b)) = times(a, b)` |

These are derived from the axioms, not assumed: `Ring.mul_zero` cancels `times(a, zero)` from `times(a, zero) + times(a, zero) = times(a, zero) + zero`.

## Commutative monoids and semirings

```kxp
data CommMonoid levels(u)(A: Type[u], op: A -> A -> A, unit: A): Prop {
    laws(monoid: Monoid(A, op, unit), comm: given(a: A, b: A) -> op(a, b) = op(b, a)): CommMonoid(A, op, unit);
}
```

`Semiring(A, plus, times, zero, one)` bundles a commutative additive monoid, a multiplicative monoid, both distributive laws, and `zero` as an absorbing element. A semiring has no negation, so `Nat` is one.

| Claim | Statement |
| --- | --- |
| `Nat.addCommMonoid` | `CommMonoid(Nat, add, Nat.zero)` |
| `Nat.mulMonoid` | `Monoid(Nat, Nat.mul, Nat.one)` |
| `Nat.mulCommMonoid` | `CommMonoid(Nat, Nat.mul, Nat.one)` |
| `Nat.semiring` | `Semiring(Nat, add, Nat.mul, Nat.zero, Nat.one)` |

## Homomorphisms

```kxp
define MonoidHom levels(u, v)(implicit A: Type[u], implicit B: Type[v], opA: A -> A -> A, unitA: A,
    opB: B -> B -> B, unitB: B, f: A -> B): Prop =>
    And(f(unitA) = unitB, given(a: A, b: A) -> f(opA(a, b)) = opB(f(a), f(b)));
```

| Claim | Statement |
| --- | --- |
| `MonoidHom.id(op, unit)` | The identity is a homomorphism. |
| `MonoidHom.comp(hg, hf)` | Homomorphisms compose. |
| `Group.hom_inv(gA, gB, hf, a)` | A monoid homomorphism between groups preserves inverses: `f(invA(a)) = invB(f(a))`. |
| `Group.inv_unit(h)` | The inverse of the identity is the identity: `inv(e) = e`. |
| `Semiring.additive`, `Semiring.add_comm`, `Semiring.zero_mul`, `Semiring.mul_zero` | Additive `CommMonoid` projection and semiring zero laws. |

## Examples

```kxp
import "std:groups";

claim socks_and_shoes(A: Type, op: A -> A -> A, e: A, inv: A -> A, g: Group(A, op, e, inv), a: A, b: A):
    inv(op(a, b)) = op(inv(b), inv(a)) => Group.inv_op(g, a, b);

claim cancel_left(A: Type, op: A -> A -> A, e: A, inv: A -> A, g: Group(A, op, e, inv), a: A, b: A, c: A,
    h: op(a, b) = op(a, c)): b = c => Group.op_left_cancel(g, h);

claim minus_times_minus(A: Type, plus: A -> A -> A, times: A -> A -> A, zero: A, one: A, neg: A -> A,
    r: Ring(A, plus, times, zero, one, neg), a: A, b: A): times(neg(a), neg(b)) = times(a, b) =>
    Ring.neg_mul_neg(r, a, b);

claim nat_semiring: Semiring(Nat, add, Nat.mul, Nat.zero, Nat.one) => Nat.semiring;
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:groups`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Algebra.monoid_unit_unique` | `claim Mathlib.Algebra.monoid_unit_unique levels(u)(implicit A: Type[u], implicit op: A -> A -> A, implicit e: A, h: Monoid(A, op, e), e2: A, right: given(a: A) -> op(a, e2) = a): e2 = e` |
| `claim` | `Mathlib.Algebra.nat_add_comm_monoid` | `claim Mathlib.Algebra.nat_add_comm_monoid: CommMonoid(Nat, add, Nat.zero)` |
| `claim` | `Mathlib.Algebra.nat_mul_comm_monoid` | `claim Mathlib.Algebra.nat_mul_comm_monoid: CommMonoid(Nat, Nat.mul, Nat.one)` |
| `claim` | `Mathlib.Algebra.semiring_zero_mul` | `claim Mathlib.Algebra.semiring_zero_mul levels(u)(implicit A: Type[u], implicit plus: A -> A -> A, implicit times: A -> A -> A, implicit zero: A, implicit one: A, h: Semiring(A, plus, times, zero, one), a: A): times(zero, a) = zero` |
| `claim` | `Mathlib.Algebra.monoid_hom_id` | `claim Mathlib.Algebra.monoid_hom_id levels(u)(A: Type[u], op: A -> A -> A, unit: A): MonoidHom(op, unit, op, unit, fn(a: A)` |
| `claim` | `Mathlib.Algebra.group_inv_inv` | `claim Mathlib.Algebra.group_inv_inv levels(u)(implicit A: Type[u], implicit op: A -> A -> A, implicit e: A, implicit inv: A -> A, h: Group(A, op, e, inv), a: A): inv(inv(a)) = a` |
| `claim` | `Mathlib.Algebra.group_inv_unit` | `claim Mathlib.Algebra.group_inv_unit levels(u)(implicit A: Type[u], implicit op: A -> A -> A, implicit e: A, implicit inv: A -> A, h: Group(A, op, e, inv)): inv(e) = e` |
| `define` | `Mathlib.Algebra.AbelianGroup` | `define Mathlib.Algebra.AbelianGroup levels(u)(A: Type[u], op: A -> A -> A, unit: A, inv: A -> A): Prop` |
