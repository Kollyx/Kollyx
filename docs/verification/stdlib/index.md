# Standard Library Reference

This reference documents the proof standard library and its checked examples. [Proof language](../proof-language.md)

The modules live in [`crates/klx-proof/stdlib/`](https://github.com/Kollyx/kollyx/tree/HEAD/crates/klx-proof/stdlib) and are embedded in the `kollyx` executable. An `import "std:name";` line loads a module and everything it depends on. The native kernel checks each declaration when it is loaded, so every lemma on these pages is a checked theorem, not an assumption. A module imported through several paths is checked once per run.

## How to read these pages

Each page has the same sections:

- **Import** — the line to write at the top of a `.kxp` file.
- **Depends on / Used by** — the modules this one imports, and the modules that import it.
- **Axioms** — the axioms its declarations depend on. `std:classical` introduces `Classical.em` and `Classical.choice`, `std:extensionality` introduces `propext`, and `std:quot` introduces `Quot.sound`. `funext` is a theorem proved from `Quot.sound`.
- **Declarations** — every `data`, `define`, `claim`, and `assume` in the file, with its signature and what it means. `claim` declarations are opaque theorems; `define` declarations are transparent, so the kernel can unfold them during `reflexive` and type checking.
- **Examples** — complete `.kxp` files. Each one passes the checker used by `kollyx prove`; the test `stdlib_reference_examples_are_checked_by_the_kernel` re-checks every block that starts with an `import` line directly through the proof API, so the examples cannot drift from the library.

Signatures are copied from the source. `implicit` parameters are inferred at the call site, and `levels(u, v)` declares universe parameters, which are also inferred. A call such as `Nat.mul_comm(a, b)` therefore passes only the explicit arguments.

## Module map

The arrows point from a module to the modules it imports.

```text
all ─┬─ core ─┬─ logic ── eq
     │        ├─ function ── logic
     │        ├─ products ── logic
     │        └─ rationals ─┬─ integers ─┬─ naturals ─┬─ arith ─┬─ nat
     │                      │            │            │         └─ eq
     │                      │            │            └─ logic
     │                      │            └─ function
     │                      └─ collections ── naturals
     ├─ bool ── naturals
     ├─ order ─┬─ bool
     │         └─ sets
     ├─ divisibility ── order
     ├─ lists ─┬─ collections
     │         └─ order
     ├─ relations ── logic
     ├─ algebra ─┬─ logic
     │           └─ naturals
     ├─ groups ── algebra
     ├─ classes ── groups
     ├─ sets ─┬─ logic
     │        └─ collections
     ├─ real ─┬─ logic
     │        └─ rationals
     ├─ analysis ─┬─ order
     │            └─ real_ring
     ├─ linalg ─┬─ algebra
     │          └─ collections
     ├─ classical ── logic
     ├─ topology ── sets
     ├─ category ── logic
     └─ extensionality ─┬─ sets
                        └─ function
```

## Modules

| Module                                 | Page                                               | Contents                                                                                                  |
| -------------------------------------- | -------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `std:eq`                             | [eq.md](eq.md)                                      | The equality type `Eq` and the `a = b` notation.                                                      |
| `std:nat`                            | [nat.md](nat.md)                                    | The natural numbers `Nat`.                                                                              |
| `std:arith`                          | [arith.md](arith.md)                                | Addition on `Nat` and its first lemmas.                                                                 |
| `std:logic`                          | [logic.md](logic.md)                                | `True`, `False`, `And`, `Or`, `Exists`, `Not`, `Iff`, and the congruence lemmas.            |
| `std:classical`                      | [classical.md](classical.md)                        | The excluded middle and the classical reasoning built on it.                                              |
| `std:function`                       | [function.md](function.md)                          | Identity, composition, injective, surjective, and bijective functions.                                    |
| `std:products`                       | [products.md](products.md)                          | `Unit`, `Empty`, `Prod`, `Sum`, `Sigma`, and `Subtype` (plus [`fibonacci.md`](fibonacci.md) for `NumberTheory.fib_step`). |
| `std:naturals`                       | [naturals.md](naturals.md)                          | `Bool`, arithmetic, powers, subtraction, and the algebra of `Nat`.                                    |
| `std:bool`                           | [bool.md](bool.md)                                  | Boolean operations, their laws, and the bridge to `Prop`.                                               |
| `std:order`                          | [order.md](order.md)                                | The total order on `Nat`, `max`, `min`, and strong induction.                                       |
| `std:divisibility`                   | [divisibility.md](divisibility.md)                  | Divisibility, parity, and primes.                                                                         |
| `std:integers`                       | [integers.md](integers.md)                          | The integers `Int`.                                                                                     |
| `std:rationals`                      | [rationals.md](rationals.md)                        | The rationals `Rat`.                                                                                    |
| `std:collections`                    | [collections.md](collections.md)                    | `Option`, `List`, `Fin`, and `Array`.                                                             |
| `std:lists`                          | [lists.md](lists.md)                                | Reversal, membership, sums, `filter`, `take`, and `drop`.                                           |
| `std:relations`                      | [relations.md](relations.md)                        | Properties of relations, equivalences, and the reflexive-transitive closure.                              |
| `std:wellfounded`                    | [wellfounded.md](wellfounded.md)                    | Accessibility and well-founded induction and recursion.                                                   |
| `std:algebra`                        | [algebra.md](algebra.md)                            | Monoids, groups, rings, fields, and modules.                                                              |
| `std:groups`                         | [groups.md](groups.md)                              | Group and ring theory, semirings, and homomorphisms.                                                      |
| `std:classes`                        | [classes.md](classes.md)                            | Notation classes (`+`, `*`, `-`, `0`, `1`, numerals), `Nat` instances, and `CommRing`.      |
| `std:decidable`                      | [decidable.md](decidable.md)                        | The `Decidable` class behind `decide`, for connectives, booleans, and naturals.                       |
| `std:int_ring`                       | [int_ring.md](int_ring.md)                         | Integer ring laws, linear-order lemmas (`omega`), and the instance `Int.commRing`.                      |
| `std:ring`                           | [ring.md](ring.md)                                  | Ring normalization by reflection, behind the `ring` and `omega` steps.                                |
| `std:rat_ring`                       | [rat_ring.md](rat_ring.md)                         | Ring laws and congruence for rational fractions.                                                          |
| `std:rat_value`                      | [rat_value.md](rat_value.md)                       | Quotient ring of rational fractions (`Rat.Value`).                                                        |
| `std:rat_metric`                     | [rat_metric.md](rat_metric.md)                     | Distance symmetry, triangle bounds, and translation lemmas on `Rat`.                                      |
| `std:rat_bounds`                     | [rat_bounds.md](rat_bounds.md)                     | Rational absolute-value bounds (`Rat.Bounded`, `Rat.EventuallyBounded`) and multiplication estimates.     |
| `std:sets`                           | [sets.md](sets.md)                                  | Predicate sets, finite sets, and orders.                                                                  |
| `std:finsets`                        | [finsets.md](finsets.md)                           | Finite set membership, cardinality (`Set.FinCard`), and `Combinatorics.FinIndex`.                         |
| `std:real`                           | [real.md](real.md)                                  | Cauchy reals as certified expressions.                                                                    |
| `std:real_ring`                      | [real_ring.md](real_ring.md)                       | Cauchy equivalence, pointwise ring laws, and arithmetic on `Real`.                                        |
| `std:real_value`                     | [real_value.md](real_value.md)                     | Quotient ring of Cauchy reals (`Real.Value`) and `Real.Value.commRing`.                                 |
| `std:analysis`                       | [analysis.md](analysis.md)                          | Constructive $\varepsilon$-$N$ convergence (`Real.Tendsto`), constant sequences, and Cauchy lemmas. |
| `std:topology`                       | [topology.md](topology.md)                          | Topological spaces, closed sets, and continuous maps.                                                     |
| `std:category`                       | [category.md](category.md)                          | Quivers, identity maps, and naturality squares.                                                           |
| `std:linalg`                         | [linalg.md](linalg.md)                              | Vectors, matrices, and vector spaces.                                                                     |
| `std:quot`                           | [quot.md](quot.md)                                  | Quotient computation, induction, and `funext`.                                                          |
| `std:extensionality`                 | [extensionality.md](extensionality.md)              | `propext`, `funext`, and equality of sets.                                                            |
| `std:core`                           | [core.md](core.md)                                  | The axiom-free bundle for everyday use.                                                                   |
| `std:all`                            | [all.md](all.md)                                    | Every module, including `std:classical` and `std:extensionality`.                                     |

## Naming conventions

- Names follow Lean's core library where a counterpart exists: `congrArg`, `Or.elim`, `Nat.mul_comm`, `List.append_assoc`.
- Declarations about a type live in its namespace: `Nat.add_comm`, `Rat.Equiv`, `Matrix.mul`. A namespace is part of the name; there is no `open`.
- Propositions start with an uppercase letter (`Nat.Le`, `Set.Subset`, `Function.Injective`); functions and lemmas start with a lowercase letter.
- Lemma names describe the statement from left to right: `Nat.zero_mul` is `0 * n = 0`, `List.length_append` is `length (xs ++ ys) = length xs + length ys`.
- A few names from the oldest module have no namespace: `add`, `add_zero`, `zero_add`, `succ_add`, `congr_succ`, `eq_symm`, and `eq_trans` in `std:arith`.

## Equality of structured values

The kernel's `=` is the right equality for `Nat`, `Int`, `List`, and other inductive values with a unique representation. Some types instead provide their own equivalence, because equal values can have different representations or because equality of functions is not provable without an extensionality axiom:

| Type                | Use                                                                                  |
| ------------------- | ------------------------------------------------------------------------------------ |
| `Rat`             | `Rat.Equiv` on fractions, or `=` on `Rat.Value`                                |
| `Real`            | `Real.Equiv` on expressions, or `=` on `Real.Value`                            |
| `Set(A)`          | `Set.Equiv` (same members), or `=` through `Set.ext` in `std:extensionality` |
| `FinSet(A)`       | `FinSet.Equiv` (same members)                                                      |
| `Vector(A, n)`    | `Vector.Equiv` (pointwise)                                                         |
| `Matrix(A, r, c)` | `Matrix.Equiv` (pointwise)                                                         |
