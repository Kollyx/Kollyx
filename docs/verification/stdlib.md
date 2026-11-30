# Proof Standard Library

Put a `std:` import at the top of a `.kxp` file. Kollyx loads the module and its dependencies from the executable. Every imported declaration is checked by the native kernel.

| Import | Contents |
| --- | --- |
| `std:core` | Propositional logic, equality, `Nat`, `Int`, `Rat`, `Bool`, `Option`, `List`, `Fin`, and `Array`. |
| `std:algebra` | `Monoid`, `Group`, `Ring`, `Field`, and `Module` with explicit operations and laws. Includes the additive monoid of naturals. |
| `std:sets` | Predicate sets with union, intersection, difference, and inclusion. Finite sets with membership, insertion, union, and filtering. Preorders, partial orders, and total orders. |
| `std:real` | Rational constants, certified Cauchy limits, sums, products, negation, and rational approximants. |
| `std:linalg` | Dimension-indexed vectors and matrices, dot products, transpose, identity, matrix multiplication, matrix-vector multiplication, and vector-space laws. |
| `std:all` | All the modules above. |

Smaller imports include `std:logic`, `std:eq`, `std:nat`, `std:arith`, `std:naturals`, `std:integers`, `std:rationals`, and `std:collections`. A file can import several modules. Shared dependencies are checked once per run.

```kxp
import "std:core";

define Half: Rat => Rat.fraction(Int.one, Nat.one);

claim half_plus_half: Rat.Equiv(Rat.add(Half, Half), Rat.one) {
    reflexive;
}
```

## Representations and operations

- `Int.negSucc(n)` represents `−(n + 1)`. `Rat.fraction(p, d)` represents `p / (d + 1)`. `Rat.make(p, d)` accepts the full denominator and returns `Option.none(Rat)` when it is zero. `Rat.div` uses the same option type for division by zero. `Rat.Equiv` compares fractions by cross multiplication.
- `Set(A)` is a predicate on `A`. `FinSet(A)` represents membership using a list. Repeated elements are allowed. Use `Set.Equiv` or `FinSet.Equiv` for equality of membership.
- `Array(A, n)` and `Vector(A, n)` are functions on `Fin(n)`. `Array.set` returns an updated tabulation. `Matrix(A, rows, cols)` takes one index for each dimension. `Matrix.mul` requires the number of columns on the left to match the number of rows on the right. Use `Vector.Equiv` and `Matrix.Equiv` for pointwise equality.
- Algebraic structures are propositions about operations supplied explicitly. `Field` and `Module` use the kernel's equality. The library provides `Nat.addMonoid`, `Group.monoid`, and `Field.ring`.
- `Real.limit(sequence, modulus, certificate)` checks a Cauchy certificate for the sequence. `Real.approx(r, n)` returns its rational approximant at index `n`, including for arithmetic expressions. `Real.Equiv` expresses that the distance between two approximation sequences tends to zero. This release exposes representation-level arithmetic and leaves quotient construction, field laws for `Rat` and `Real`, and completeness for future work.

The full example includes a Cauchy certificate for the constant zero sequence, exact fraction arithmetic, finite-set membership, and rectangular matrix multiplication. [stdlib.kxp](../../crates/klx-proof/examples/stdlib.kxp)
