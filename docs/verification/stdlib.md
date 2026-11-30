# Proof Standard Library

Put a `std:` import at the top of a `.kxp` file. Kollyx loads the module and its dependencies from the executable. Every imported declaration is checked by the native kernel. Each module has its own reference page, with every declaration and checked examples: [Module reference](stdlib).

| Import            | Contents                                                                                                                                                                                         |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `std:core`      | Propositional logic, equality, functions, products and sums, `Nat`, `Int`, `Rat`, `Bool`, `Option`, `List`, `Fin`, and `Array`, with the lemmas listed below. It uses no axioms. |
| `std:classical` | The law of the excluded middle (`Classical.em`, an axiom), proof by contradiction, double negation, and case analysis on any proposition.                                                      |
| `std:algebra`   | `Monoid`, `Group`, `Ring`, `Field`, and `Module` with explicit operations and laws. Includes the additive monoid of naturals.                                                          |
| `std:sets`      | Predicate sets with union, intersection, difference, and inclusion. Finite sets with membership, insertion, union, and filtering. Preorders, partial orders, and total orders.                   |
| `std:real`      | Rational constants, certified Cauchy limits, sums, products, negation, and rational approximants.                                                                                                |
| `std:linalg`    | Dimension-indexed vectors and matrices, dot products, transpose, identity, matrix multiplication, matrix-vector multiplication, and vector-space laws.                                           |
| `std:all`       | All the modules above, including `std:classical`.                                                                                                                                              |

Smaller imports include `std:logic`, `std:function`, `std:products`, `std:eq`, `std:nat`, `std:arith`, `std:naturals`, `std:integers`, `std:rationals`, and `std:collections`. A file can import several modules. Shared dependencies are checked once per run.

```kxp
import "std:core";

define Half: Rat => Rat.fraction(Int.one, Nat.one);

claim half_plus_half: Rat.Equiv(Rat.add(Half, Half), Rat.one) {
    reflexive;
}
```

## Lemmas

The library follows the names of Lean's core library where it can, so `congrArg`, `Nat.mul_comm`, and `List.append_assoc` mean what they mean in Lean. Every lemma is proved in the library and checked by the kernel.

| Module              | Lemmas and definitions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `std:logic`       | `trivial`, `absurd`, `Not.intro`, `mt`, `not_not_intro`, `And.symm`, `Or.elim`, `Or.symm`, `Or.resolve_left`, `Iff.intro`, `Iff.mp`, `Iff.mpr`, `Iff.refl`, `Iff.symm`, `Iff.trans`, `Exists.elim`, `Eq.subst`, `Eq.mp`, `congrArg`, `congrFun`, and `congr`.                                                                                                                                                                                                |
| `std:function`    | `Function.id`, `const`, `comp`, and `flip`. `Injective`, `Surjective`, and `Bijective`, with `comp_id`, `id_comp`, `comp_assoc`, `Injective.comp`, `Surjective.comp`, and `injective_id`.                                                                                                                                                                                                                                                                                    |
| `std:products`    | `Unit`, `Empty`, `Prod` with `fst`, `snd`, `swap`, `map`, `eta`, and `swap_swap`. `Sum` with `elim`, `swap`, and `swap_swap`. `Sigma` and `Subtype` with `Subtype.val` and `Subtype.property`.                                                                                                                                                                                                                                                                       |
| `std:naturals`    | Addition: `add_succ`, `add_one`, `add_comm`, `add_assoc`, and `add_right_comm`. Multiplication: `mul_zero`, `zero_mul`, `mul_one`, `one_mul`, `mul_succ`, `succ_mul`, `mul_comm`, `mul_assoc`, `left_distrib`, and `right_distrib`. Constructors: `succ_ne_zero` and `succ_inj`. Order: `zero_le`, `le_refl`, `le_succ`, `succ_le_succ`, `le_of_succ_le_succ`, `not_succ_le_zero`, `le_trans`, and `lt_succ_self`. All are in the `Nat` namespace. |
| `std:collections` | `List.reverse`, `nil_append`, `append_nil`, `append_assoc`, `length_append`, `length_map`, `length_reverse`, `map_append`, and `map_id`. `Option.map`, `bind`, `getD`, `isSome`, and `map_id`.                                                                                                                                                                                                                                                                             |
| `std:classical`   | `Classical.em`, `byContradiction`, `not_not`, `not_and_or`, and `by_cases`.                                                                                                                                                                                                                                                                                                                                                                                                                  |

Classical reasoning is opt-in. `std:core` does not import `std:classical`, so a proof that uses only `std:core` reports `(no axioms)`. A proof that uses `Classical.not_not` reports `(axioms: Classical.em)`.

```kxp
import "std:core";

claim lengths(xs: List(Nat), ys: List(Nat)):
    List.length(List.append(xs, ys)) = List.length(List.append(ys, xs)) {
    rewrite List.length_append(xs, ys), List.length_append(ys, xs),
        Nat.add_comm(List.length(xs), List.length(ys));
}
```

## Representations and operations

- `Int.negSucc(n)` represents `−(n + 1)`. `Rat.fraction(p, d)` represents `p / (d + 1)`. `Rat.make(p, d)` accepts the full denominator and returns `Option.none(Rat)` when it is zero. `Rat.div` uses the same option type for division by zero. `Rat.Equiv` compares fractions by cross multiplication.
- `Set(A)` is a predicate on `A`. `FinSet(A)` represents membership using a list. Repeated elements are allowed. Use `Set.Equiv` or `FinSet.Equiv` for equality of membership.
- `Array(A, n)` and `Vector(A, n)` are functions on `Fin(n)`. `Array.set` returns an updated tabulation. `Matrix(A, rows, cols)` takes one index for each dimension. `Matrix.mul` requires the number of columns on the left to match the number of rows on the right. Use `Vector.Equiv` and `Matrix.Equiv` for pointwise equality.
- Algebraic structures are propositions about operations supplied explicitly. `Field` and `Module` use the kernel's equality. The library provides `Nat.addMonoid`, `Group.monoid`, and `Field.ring`.
- `Real.limit(sequence, modulus, certificate)` checks a Cauchy certificate for the sequence. `Real.approx(r, n)` returns its rational approximant at index `n`, including for arithmetic expressions. `Real.Equiv` expresses that the distance between two approximation sequences tends to zero. This release exposes representation-level arithmetic and leaves quotient construction, field laws for `Rat` and `Real`, and completeness for future work.

The full example includes a Cauchy certificate for the constant zero sequence, exact fraction arithmetic, finite-set membership, and rectangular matrix multiplication. [stdlib.kxp](https://github.com/Kollyx/Kollyx/crates/klx-proof/examples/stdlib.kxp)
