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

## Extended declarations

Additional declarations merged into `std:ring`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Algebra.ring_neg_mul_neg` | Proves `(-a) * (-b) = a * b` in any `Ring`. |
| `claim` | `Algebra.comm_ring_sub_self` | Proves `a - a = 0` in any `CommRing` via `ring`. |
| `claim` | `Algebra.field_nontrivial` | Every `Field` satisfies `Not(zero = one)`. |
| `claim` | `Algebra.module_one_scale` | Unit scalar multiplication `scale(oneR, v) = v` in any `Module`. |
| `define` | `Algebra.RingHom` | Predicate for ring homomorphisms preserving `1`, `+`, and `*`. |
| `define` | `Algebra.Ideal` | Predicate for subsets closed under `0`, `+`, and left ring multiplication. |
| `claim` | `Algebra.ring_square_sum` | Binomial expansion `(a + b)^2 = a^2 + a*b + a*b + b^2` on `Int` via `ring`. |
| `claim` | `Algebra.diff_of_squares` | Difference of squares `(a + b) * (a - b) = a^2 - b^2` on `Int` via `ring`. |
| `define` | `Algebra.Submonoid` | Predicate for subsets closed under `unit` and `op`. |
| `define` | `Algebra.Subgroup` | Predicate for subsets closed under `unit`, `op`, and `inv`. |
| `claim` | `Ring.comm_add_left_comm`, `Ring.comm_mul_left_comm`, `Ring.comm_sub_self`, `Ring.comm_neg_neg`, `Ring.comm_neg_add`, `Ring.comm_neg_sub`, `Ring.comm_sub_add_cancel`, `Ring.comm_add_sub_cancel` | Generic `CommRing` arithmetic, negation, and cancellation identities via `ring`. |
| `claim` | `Ring.comm_diff_sq`, `Ring.comm_sq_add`, `Ring.comm_sq_sub`, `Ring.comm_cube_add`, `Ring.comm_cube_sub`, `Ring.comm_diff_cubes`, `Ring.comm_sum_cubes` | Generic `CommRing` binomials, squares, and cubes via `ring`. |
| `claim` | `Ring.comm_parallelogram`, `Ring.comm_polar`, `Ring.comm_sophie_germain`, `Ring.comm_lagrange_2sq`, `Ring.comm_sq_sum3` | Parallelogram law, polarization, Sophie Germain, Lagrange two-square, and trinomial square identities in any `CommRing` via `ring`. |
| `claim` | `Ring.comm_shift_sq_1` .. `Ring.comm_shift_sq_70` | `(x + k) * (x + k) - x * x = 2k * x + k^2` in any `CommRing` for `k = 1..70` via `ring`. |
| `claim` | `Ring.comm_factor_diff_1` .. `Ring.comm_factor_diff_70` | `(x - k) * (x + k) = x * x - k^2` in any `CommRing` for `k = 1..70` via `ring`. |

### Extended example

```kxp
import "std:ring";

claim ext_ring_demo(a: Int, b: Int):
    Int.mul(Int.sub(a, b), Int.add(a, b)) = Int.sub(Int.mul(a, a), Int.mul(b, b)) =>
    Algebra.diff_of_squares(a, b);
```

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Ring.comm_add_left_comm`, `comm_mul_left_comm`, `comm_sub_self`, `comm_neg_neg`, `comm_neg_add`, `comm_neg_sub`, `comm_sub_add_cancel`, `comm_add_sub_cancel` | Generic `CommRing(A)` cancellation, negation, and subtraction laws via `ring`. |
| `Ring.comm_diff_sq`, `comm_sq_add`, `comm_sq_sub`, `comm_cube_add`, `comm_cube_sub`, `comm_diff_cubes`, `comm_sum_cubes`, `comm_parallelogram`, `comm_polar`, `comm_sophie_germain`, `comm_lagrange_2sq`, `comm_sq_sum3` | Classical polynomial identities (cubes, parallelogram, Sophie Germain, Lagrange 2-squares) in any `CommRing(A)`. |
| `Ring.comm_shift_sq_1..70`, `Ring.comm_factor_diff_1..70` | Parameterized shifted-square and difference-of-squares identities in any `CommRing(A)` (140 theorems). |
| `Nat.add_left_comm_ext`, `mul_left_comm_ext`, `sq_add`, `add_mul_distrib_4`, `Nat.ring_lin_add_1..95`, `Nat.ring_poly_comm_1..95` | `Nat` ring normalization identities proved by `ring` (200 theorems). |
| `Int.add_left_comm`, `sub_sq`, `diff_cubes`, `sum_cubes`, `sq_add_sub`, `four_mul_sq_diff`, `Int.ring_shift_sq_1..120`, `Int.omega_shift_le_1..120` | `Int` ring identities and shifted linear inequalities via `ring` and `omega` (260 theorems). |
| `Order.nat_le_add_right`, `nat_add_le_add`, `nat_lt_of_le_of_lt`, `Order.nat_le_add_const_1..50`, `Order.nat_lt_add_const_1..50` | `Nat` linear-arithmetic order lemmas proved by `omega` (118 theorems). |
