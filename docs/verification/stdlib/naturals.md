# `std:naturals` — Arithmetic and order on `Nat`

Booleans, the arithmetic operations on `Nat`, decidable comparisons, the order relation `Nat.Le`, and the algebraic laws of addition and multiplication.

```kxp
import "std:naturals";
```

| | |
| --- | --- |
| **Source** | [`stdlib/naturals.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/naturals.kxp) |
| **Depends on** | [`std:arith`](/docs/verification/stdlib/arith.md), [`std:logic`](/docs/verification/stdlib/logic.md) |
| **Used by** | [`std:bool`](/docs/verification/stdlib/bool.md), [`std:integers`](/docs/verification/stdlib/integers.md), [`std:collections`](/docs/verification/stdlib/collections.md), [`std:algebra`](/docs/verification/stdlib/algebra.md) |
| **Axioms** | none |

## `Bool`

```kxp
data Bool { false: Bool; true: Bool; }

define Bool.ifThenElse levels(u)(implicit A: Type[u], b: Bool, yes: A, no: A): A =>
    Bool.rec(no, yes, b);
```

`Bool` is data, not a proposition: a `Bool` can be computed and tested, while a `Prop` is proved. `Bool.ifThenElse(b, yes, no)` returns `yes` when `b` is `Bool.true`. The constructors are declared `false` first, so `Bool.rec` takes the `false` case first.

To turn a test into a proposition, compare it with `Bool.true`, as [`std:integers`](/docs/verification/stdlib/integers.md) does with `Int.Le(a, b) => Int.leb(a, b) = Bool.true`.

## Operations

| Name | Definition | Computes |
| --- | --- | --- |
| `Nat.one` | `Nat.succ(Nat.zero)` | 1 |
| `Nat.pred(n)` | recursion on `n` | `n − 1`, with `Nat.pred(Nat.zero) = Nat.zero` |
| `Nat.add(m, n)` | `add(m, n)` | `m + n` (the [`std:arith`](/docs/verification/stdlib/arith.md) function under its namespaced name) |
| `Nat.sub(m, n)` | `pred` applied `n` times | truncated subtraction: `m − n`, or `0` when `n > m` |
| `Nat.mul(m, n)` | recursion on `n` | `m · n`, with `Nat.mul(m, Nat.succ(k)) = add(Nat.mul(m, k), m)` |
| `Nat.pow(m, n)` | recursion on `n` | `mⁿ`, with `Nat.pow(m, Nat.zero) = Nat.one` |

Every operation recurses on its **second** argument, like `add`. A lemma whose statement has a constructor in the second position (`Nat.mul_succ`, `Nat.add_succ`) therefore holds by computation, while the mirrored statement (`Nat.succ_mul`, `succ_add`) needs induction.

## Boolean tests

| Name | Returns `Bool.true` when |
| --- | --- |
| `Nat.isZero(n)` | `n` is `Nat.zero` |
| `Nat.leb(m, n)` | `m ≤ n` |
| `Nat.eqb(m, n)` | `m = n` |

`Nat.leb` is defined through `Nat.lebFrom(m)`, which recurses on `m` and returns a function on `n`; this gives the structural recursion on both arguments that the comparison needs. These tests compute, so a closed statement such as `Nat.leb(Nat.one, Nat.zero) = Bool.false` is proved by `reflexive`.

## Order

```kxp
data Nat.Le: Nat -> Nat -> Prop {
    zero(n: Nat): Nat.Le(Nat.zero, n);
    succ(implicit m: Nat, implicit n: Nat, h: Nat.Le(m, n)): Nat.Le(Nat.succ(m), Nat.succ(n));
}

define Nat.Lt(m: Nat, n: Nat): Prop => Nat.Le(Nat.succ(m), n);
```

`Nat.Le(m, n)` (`m ≤ n`) is an inductive relation: `0 ≤ n` for every `n`, and `m ≤ n` implies `m + 1 ≤ n + 1`. A proof of `Nat.Le(m, n)` is a derivation built from these two rules, so it can be analysed with `Nat.Le.rec`. `Nat.Lt(m, n)` (`m < n`) is `m + 1 ≤ n`.

| Lemma | Statement |
| --- | --- |
| `Nat.le_refl(n)` | `n ≤ n` |
| `Nat.zero_le(n)` | `0 ≤ n` |
| `Nat.le_succ(n)` | `n ≤ n + 1` |
| `Nat.succ_le_succ(h)` | `m ≤ n → m + 1 ≤ n + 1` |
| `Nat.le_of_succ_le_succ(h)` | `m + 1 ≤ n + 1 → m ≤ n` |
| `Nat.not_succ_le_zero(n)` | `¬(n + 1 ≤ 0)` |
| `Nat.le_trans(h1, h2)` | `a ≤ b → b ≤ c → a ≤ c` |
| `Nat.lt_succ_self(n)` | `n < n + 1` |
| `Nat.lt_irrefl_zero` | `¬(0 < 0)` |
| `Nat.le_zero_aux(h)` | `a ≤ b → b = 0 → a = 0` (a helper for `not_succ_le_zero`) |

## Addition

| Lemma | Statement | Proof |
| --- | --- | --- |
| `Nat.add_succ(m, n)` | `m + (n + 1) = (m + n) + 1` | computation |
| `Nat.add_one(n)` | `n + 1 = Nat.succ(n)` | computation |
| `Nat.add_assoc(a, b, c)` | `(a + b) + c = a + (b + c)` | induction on `c` |
| `Nat.add_comm(m, n)` | `m + n = n + m` | induction on `n` with `zero_add` and `succ_add` |
| `Nat.add_right_comm(a, b, c)` | `(a + b) + c = (a + c) + b` | rewriting with `add_assoc` and `add_comm` |

`zero_add`, `add_zero`, and `succ_add` are in [`std:arith`](/docs/verification/stdlib/arith.md) without the `Nat.` prefix. The statements use `add`, which `Nat.add` unfolds to, so they also rewrite goals written with `Nat.add`.

## Multiplication

| Lemma | Statement | Proof |
| --- | --- | --- |
| `Nat.mul_zero(n)` | `n · 0 = 0` | computation |
| `Nat.mul_succ(m, n)` | `m · (n + 1) = m · n + m` | computation |
| `Nat.mul_one(n)` | `n · 1 = n` | `zero_add` |
| `Nat.zero_mul(n)` | `0 · n = 0` | induction |
| `Nat.one_mul(n)` | `1 · n = n` | induction |
| `Nat.succ_mul(m, n)` | `(m + 1) · n = m · n + n` | induction with `add_right_comm` |
| `Nat.mul_comm(m, n)` | `m · n = n · m` | induction with `succ_mul` |
| `Nat.left_distrib(a, b, c)` | `a · (b + c) = a · b + a · c` | induction on `c` |
| `Nat.right_distrib(a, b, c)` | `(a + b) · c = a · c + b · c` | `mul_comm` and `left_distrib` |
| `Nat.mul_assoc(a, b, c)` | `(a · b) · c = a · (b · c)` | induction on `c` with `left_distrib` |

## Constructors

| Lemma | Statement |
| --- | --- |
| `Nat.succ_ne_zero(n)` | `Nat.succ(n) ≠ Nat.zero` |
| `Nat.succ_inj(h)` | `Nat.succ(a) = Nat.succ(b) → a = b` |

`Nat.succ_ne_zero` uses the helper `Nat.IsSucc(n)`, a proposition that computes to `True` on successors and `False` on zero: rewriting `True.intro: Nat.IsSucc(Nat.succ(n))` along `h` gives a proof of `Nat.IsSucc(Nat.zero)`, which is `False`. This is the usual way to prove that constructors are distinct without a built-in `noConfusion`. `Nat.succ_inj` is `congrArg(Nat.pred, h)`.

## Cancellation

| Lemma | Statement |
| --- | --- |
| `Nat.add_right_cancel(k, h)`, `Nat.add_left_cancel(k, h)` | Cancel `k` on either side of an equation of sums. |
| `Nat.add_left_comm(a, b, c)` | `add(a, add(b, c)) = add(b, add(a, c))` |
| `Nat.eq_zero_of_add_eq_zero_left(h)`, `Nat.eq_zero_of_add_eq_zero_right(h)` | If a sum is zero, so is each summand. |
| `Nat.succ_ne_self(n)` | `Not(Nat.succ(n) = n)` |
| `Nat.add_self_ne(n, k)` | `Not(add(n, Nat.succ(k)) = n)` |
| `Nat.mul_left_comm(a, b, c)` | `Nat.mul(a, Nat.mul(b, c)) = Nat.mul(b, Nat.mul(a, c))` |
| `Nat.mul_two(n)` | `Nat.mul(n, Nat.two) = add(n, n)` |
| `Nat.eq_zero_of_mul_eq_zero(h)` | If a product is zero, one of the factors is. |

## Powers

| Lemma | Statement |
| --- | --- |
| `Nat.pow_zero(n)`, `Nat.pow_succ(m, n)` | How `Nat.pow` reduces. |
| `Nat.pow_one(n)`, `Nat.one_pow(n)`, `Nat.zero_pow_succ(n)` | Powers of and to one, and of zero. |
| `Nat.pow_add(a, m, n)` | `Nat.pow(a, add(m, n)) = Nat.mul(Nat.pow(a, m), Nat.pow(a, n))` |
| `Nat.mul_pow(a, b, n)` | `Nat.pow(Nat.mul(a, b), n) = Nat.mul(Nat.pow(a, n), Nat.pow(b, n))` |
| `Nat.pow_mul(a, m, n)` | `Nat.pow(a, Nat.mul(m, n)) = Nat.pow(Nat.pow(a, m), n)` |

## Subtraction

`Nat.sub` is truncated: `Nat.sub(m, n)` is zero when `n ≥ m`.

| Lemma | Statement |
| --- | --- |
| `Nat.pred_le(n)`, `Nat.pred_succ(n)` | `Nat.pred(n) ≤ n` and `Nat.pred(Nat.succ(n)) = n` |
| `Nat.sub_zero(n)`, `Nat.zero_sub(n)`, `Nat.sub_self(n)` | Subtracting zero, from zero, and from itself. |
| `Nat.succ_sub_succ(m, n)` | `Nat.sub(Nat.succ(m), Nat.succ(n)) = Nat.sub(m, n)` |
| `Nat.add_sub_cancel(m, n)`, `Nat.add_sub_cancel_left(m, n)` | `Nat.sub(add(m, n), n) = m` and `Nat.sub(add(m, n), m) = n` |
| `Nat.sub_eq_zero_of_le(h)` | `Nat.Le(m, n)` gives `Nat.sub(m, n) = Nat.zero`. |
| `Nat.sub_add_cancel(h)` | `Nat.Le(n, m)` gives `add(Nat.sub(m, n), n) = m`. |
| `Nat.sub_le(m, n)` | `Nat.Le(Nat.sub(m, n), m)` |

`Nat.two` is `Nat.succ(Nat.one)`. The order theory of `Nat` (antisymmetry, totality, `max`, `min`, strong induction) is in [`std:order`](/docs/verification/stdlib/order.md), and divisibility in [`std:divisibility`](/docs/verification/stdlib/divisibility.md).

## Examples

Closed computations are proved by `reflexive`:

```kxp
import "std:naturals";

define two: Nat => Nat.succ(Nat.one);
define four: Nat => Nat.succ(Nat.succ(two));

claim two_times_two: Nat.mul(two, two) = four { reflexive; }
claim two_squared: Nat.pow(two, two) = four { reflexive; }
claim four_minus_two: Nat.sub(four, two) = two { reflexive; }
claim two_le_four: Nat.leb(two, four) = Bool.true { reflexive; }
```

Equations with variables use the lemmas, here with `rewrite`:

```kxp
import "std:naturals";

claim square_sum(a: Nat, b: Nat):
    Nat.mul(add(a, b), add(a, b)) = add(Nat.mul(add(a, b), a), Nat.mul(add(a, b), b)) {
    rewrite Nat.left_distrib(add(a, b), a, b);
}

claim mul_rearrange(a: Nat, b: Nat, c: Nat): Nat.mul(Nat.mul(a, b), c) = Nat.mul(Nat.mul(c, b), a) {
    rewrite Nat.mul_comm(Nat.mul(a, b), c), reverse Nat.mul_assoc(c, a, b), Nat.mul_comm(Nat.mul(c, a), b),
        reverse Nat.mul_assoc(b, c, a), Nat.mul_comm(b, c);
}

claim one_le_three: Nat.Le(Nat.one, Nat.succ(Nat.succ(Nat.one))) =>
    Nat.le_trans(Nat.le_succ(Nat.one), Nat.le_succ(Nat.succ(Nat.one)));

claim no_succ_zero(n: Nat, h: Nat.succ(n) = Nat.zero): False => Nat.succ_ne_zero(n, h);
```

## Extended declarations

Additional declarations merged into `std:naturals`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Data.nat_add_comm` | Commutativity of `Nat` addition. |
| `claim` | `Data.nat_mul_comm` | Commutativity of `Nat` multiplication. |
| `claim` | `Data.pow_zero` | `Nat.pow(a, Nat.zero) = Nat.one`. |
| `claim` | `Data.pow_one` | `Nat.pow(a, Nat.one) = a`. |
| `define` | `NumberTheory.fact` | Recursive factorial function on `Nat`. |
| `claim` | `NumberTheory.fact_zero` | `fact(Nat.zero) = Nat.one`. |
| `define` | `NumberTheory.square` | Squaring function `mul(n, n)` on `Nat`. |
| `claim` | `NumberTheory.square_zero` | `square(Nat.zero) = Nat.zero`. |
| `define` | `NumberTheory.IsPythagorean` | Pythagorean triple predicate `a^2 + b^2 = c^2`. |
| `claim` | `NumberTheory.triple_0_0_0` | `(0, 0, 0)` satisfies `IsPythagorean`. |
| `claim` | `Nat.add_left_comm_ext`, `Nat.add_right_comm_ext`, `Nat.mul_left_comm_ext`, `Nat.mul_right_comm_ext`, `Nat.mul_mul_mul_comm` | Commutativity-rearrangement lemmas on `Nat` via `ring`. |
| `claim` | `Nat.two_mul_eq`, `Nat.mul_two_eq`, `Nat.sq_add`, `Nat.add_mul_distrib_4` | Doubling, square-of-sum, and four-term distribution identities on `Nat` via `ring`. |
| `claim` | `Nat.ring_lin_add_1` .. `Nat.ring_lin_add_95` | Linear combination identity `k * (a + b) + a = (k + 1) * a + k * b` for `k = 1..95` via `ring`. |
| `claim` | `Nat.ring_poly_comm_1` .. `Nat.ring_poly_comm_95` | Polynomial commutativity `(a + k) * (b + k) = (b + k) * (a + k)` for `k = 1..95` via `ring`. |

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Nat.nat_add_comm`, `nat_mul_comm`, `pow_zero`, `pow_one` | Core `Nat` commutativity and power base cases. |
| `NumberTheory.fact`, `fact_zero`, `square`, `square_zero`, `IsPythagorean`, `triple_0_0_0` | Factorial, squaring, and Pythagorean triple predicates. |
