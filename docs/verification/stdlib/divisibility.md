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

## Extended declarations

Additional declarations merged into `std:divisibility`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Data.dvd_refl` | Reflexivity of natural divisibility `Nat.Dvd(a, a)`. |
| `claim` | `Data.one_dvd` | `Nat.one` divides every natural number `a`. |
| `define` | `Data.IsEven` | Alias for `Nat.Even(n)`. |
| `define` | `Data.IsOdd` | Alias for `Nat.Odd(n)`. |
| `claim` | `Data.zero_even` | `Nat.zero` is even. |
| `claim` | `NumberTheory.dvd_trans` | Transitivity of natural divisibility `Nat.Dvd`. |
| `claim` | `Algebra.dvd_trans` | Transitivity of natural divisibility in the `Algebra` namespace. |
| `claim` | `NumberTheory.odd_one` | `Nat.one` is odd. |
| `define` | `NumberTheory.IsPrime` | Primality predicate: `1 < p` and every divisor of `p` is `1` or `p`. |
| `define` | `NumberTheory.Coprime` | Coprimality predicate: every common divisor `d` of `a` and `b` equals `1`. |
| `claim` | `Algebra.dvd_zero` | Every natural number `a` divides `Nat.zero`. |
| `define` | `Algebra.ModEq` | Congruence modulo `m`: `Nat.mod(a, m) = Nat.mod(b, m)`. |
| `claim` | `Algebra.modeq_refl` | Reflexivity of `ModEq(m, a, a)`. |
| `define` | `NumberTheory.DivisorCountSpec` | Specification predicate linking a number `n` to a divisor count `k`. |
| `claim` | `Divisibility.dvd_add_ext`, `Divisibility.dvd_mul_left_ext`, `Divisibility.dvd_mul_right_ext` | Extended divisibility closure under addition and left/right multiplication. |
| `claim` | `Divisibility.even_add_ext`, `Divisibility.even_mul_left_ext`, `Divisibility.even_mul_right_ext` | Extended parity closure for `Nat.Even` under addition and multiplication. |
| `claim` | `Divisibility.odd_succ_even_ext`, `Divisibility.even_succ_odd_ext`, `Divisibility.even_or_odd_ext` | Successor parity flips and even/odd dichotomy in `Divisibility`. |
| `claim` | `Divisibility.dvd_antisymm_ext` | Antisymmetry of `Nat.Dvd` in `Divisibility`. |
| `claim` | `Divisibility.modeq_refl_1` .. `Divisibility.modeq_refl_20` | Reflexivity of `Algebra.ModEq(k, a, a)` for fixed moduli `k = 1..20`. |
| `claim` | `Divisibility.dvd_zero_1` .. `Divisibility.dvd_zero_20` | `Nat.Dvd(k, Nat.zero)` for fixed divisors `k = 1..20`. |

### Extended example

```kxp
import "std:divisibility";

claim ext_div_demo(a: Nat, b: Nat, c: Nat, h1: Nat.Dvd(a, b), h2: Nat.Dvd(b, c)):
    Nat.Dvd(a, c) => NumberTheory.dvd_trans(a, b, c, h1, h2);
```

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Divisibility.dvd_add_ext`, `dvd_mul_left/right_ext`, `dvd_antisymm_ext`, `even_add_ext`, `even_mul_left/right_ext`, `odd_succ_even_ext`, `even_succ_odd_ext`, `even_or_odd_ext` | Divisibility and parity closure theorems. |
| `Divisibility.modeq_refl_1..70`, `Divisibility.dvd_zero_1..70` | Concrete modular reflexivity and divisibility-of-zero lemmas (140 theorems). |
