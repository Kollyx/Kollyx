# `std:divisibility` — Divisibility, Parity, and Primes

Elementary number theory on `Nat`: the divisibility relation and its laws, even and odd numbers, and prime numbers.

```kxp
import "std:divisibility";
```

| | |
| --- | --- |
| **Source** | [`stdlib/divisibility.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/divisibility.kxp) |
| **Depends on** | [`std:order`](/docs/verification/stdlib/order.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Divisibility

```kxp
define Nat.Dvd(a: Nat, b: Nat): Prop => Exists(Nat, fn(c) => b = Nat.mul(a, c));
```

`Nat.Dvd(a, b)` says that `a` divides `b`. Build a proof with `Nat.Dvd.intro(c, h)`, where `h: b = Nat.mul(a, c)`; take one apart with `Exists.elim`.

| Lemma | Statement |
| --- | --- |
| `Nat.dvd_refl(a)` | `Nat.Dvd(a, a)` |
| `Nat.dvd_zero(a)` | `Nat.Dvd(a, Nat.zero)` |
| `Nat.one_dvd(a)` | `Nat.Dvd(Nat.one, a)` |
| `Nat.dvd_mul_right(a, b)`, `Nat.dvd_mul_left(a, b)` | `a` divides `Nat.mul(a, b)` and `Nat.mul(b, a)`. |
| `Nat.dvd_trans(h1, h2)` | Divisibility is transitive. |
| `Nat.dvd_add(h1, h2)` | A common divisor of `b` and `c` divides `add(b, c)`. |
| `Nat.dvd_mul_of_dvd_left(h, c)`, `Nat.dvd_mul_of_dvd_right(h, c)` | A divisor of `b` divides every multiple of `b`. |
| `Nat.mul_dvd_mul(h1, h2)` | `Nat.Dvd(a, b)` and `Nat.Dvd(c, d)` give `Nat.Dvd(Nat.mul(a, c), Nat.mul(b, d))`. |
| `Nat.eq_zero_of_zero_dvd(h)` | Only zero is divisible by zero. |
| `Nat.le_of_dvd(pos, h)` | A divisor of a positive number is at most that number. |
| `Nat.dvd_antisymm(h1, h2)` | Mutual divisors are equal. |
| `Nat.dvd_one(h)` | The only divisor of one is one. |

## Parity

```kxp
define Nat.Even(n: Nat): Prop => Exists(Nat, fn(k) => n = add(k, k));
define Nat.Odd(n: Nat): Prop => Exists(Nat, fn(k) => n = Nat.succ(add(k, k)));
```

| Lemma | Statement |
| --- | --- |
| `Nat.even_zero`, `Nat.odd_one` | Zero is even; one is odd. |
| `Nat.odd_succ_of_even(h)`, `Nat.even_succ_of_odd(h)` | The successor flips parity. |
| `Nat.even_or_odd(n)` | Every number is even or odd. |
| `Nat.even_add(hm, hn)` | The sum of two even numbers is even. |
| `Nat.even_mul_two(n)` | `Nat.mul(Nat.two, n)`, written `Nat.mul(Nat.succ(Nat.one), n)`, is even. |
| `Nat.two_dvd_of_even(h)` | Two divides every even number. |

`Nat.two` is defined in [`std:naturals`](/docs/verification/stdlib/naturals.md) as `Nat.succ(Nat.one)`.

## Primes

```kxp
define Nat.Prime(p: Nat): Prop =>
    And(Nat.Lt(Nat.one, p), given(d: Nat) -> Nat.Dvd(d, p) -> Or(d = Nat.one, d = p));
```

| Lemma | Statement |
| --- | --- |
| `Nat.Prime.two_le(h)` | A prime is greater than one. |
| `Nat.Prime.ne_zero(h)`, `Nat.Prime.ne_one(h)` | A prime is neither zero nor one. |
| `Nat.Prime.eq_one_or_self_of_dvd(h, d, hd)` | The only divisors of a prime are one and itself. |
| `Nat.prime_two` | `Nat.Prime(Nat.two)` |

## Examples

```kxp
import "std:divisibility";

claim six_divides(a: Nat): Nat.Dvd(Nat.two, Nat.mul(Nat.mul(Nat.two, Nat.succ(Nat.two)), a)) =>
    Nat.dvd_mul_of_dvd_left(Nat.dvd_mul_right(Nat.two, Nat.succ(Nat.two)), a);

claim parity(n: Nat): Or(Nat.Even(n), Nat.Odd(n)) => Nat.even_or_odd(n);

claim two_is_prime: Nat.Prime(Nat.two) => Nat.prime_two;

claim divisors_of_two(d: Nat, h: Nat.Dvd(d, Nat.two)): Or(d = Nat.one, d = Nat.two) =>
    Nat.Prime.eq_one_or_self_of_dvd(Nat.prime_two, d, h);
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:divisibility`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Data.dvd_refl` | `claim Mathlib.Data.dvd_refl(a: Nat): Nat.Dvd(a, a)` |
| `claim` | `Mathlib.Data.one_dvd` | `claim Mathlib.Data.one_dvd(a: Nat): Nat.Dvd(Nat.one, a)` |
| `define` | `Mathlib.Data.IsEven` | `define Mathlib.Data.IsEven(n: Nat): Prop` |
| `define` | `Mathlib.Data.IsOdd` | `define Mathlib.Data.IsOdd(n: Nat): Prop` |
| `claim` | `Mathlib.Data.zero_even` | `claim Mathlib.Data.zero_even: Mathlib.Data.IsEven(Nat.zero)` |
| `claim` | `Mathlib.NumberTheory.dvd_trans` | `claim Mathlib.NumberTheory.dvd_trans(a: Nat, b: Nat, c: Nat, hab: Nat.Dvd(a, b), hbc: Nat.Dvd(b, c)): Nat.Dvd(a, c)` |
| `claim` | `Mathlib.Algebra.dvd_trans` | `claim Mathlib.Algebra.dvd_trans(a: Nat, b: Nat, c: Nat, h1: Nat.Dvd(a, b), h2: Nat.Dvd(b, c)): Nat.Dvd(a, c)` |
| `claim` | `Mathlib.NumberTheory.odd_one` | `claim Mathlib.NumberTheory.odd_one: Nat.Odd(Nat.one)` |
| `define` | `Mathlib.NumberTheory.IsPrime` | `define Mathlib.NumberTheory.IsPrime(p: Nat): Prop` |
| `define` | `Mathlib.NumberTheory.Coprime` | `define Mathlib.NumberTheory.Coprime(a: Nat, b: Nat): Prop` |
| `claim` | `Mathlib.Algebra.dvd_zero` | `claim Mathlib.Algebra.dvd_zero(a: Nat): Nat.Dvd(a, Nat.zero)` |
| `define` | `Mathlib.Algebra.ModEq` | `define Mathlib.Algebra.ModEq(n: Nat, a: Nat, b: Nat): Prop` |
| `claim` | `Mathlib.Algebra.modeq_refl` | `claim Mathlib.Algebra.modeq_refl(n: Nat, a: Nat): Mathlib.Algebra.ModEq(n, a, a)` |
| `define` | `Mathlib.NumberTheory.DivisorCountSpec` | `define Mathlib.NumberTheory.DivisorCountSpec(n: Nat, d: Nat): Prop` |
