# `std:rat_metric` — Rational Distance and Triangle Bounds

Metric properties of `Rat.distance(a, b)` on rational fractions: symmetry, equivalence-to-zero-distance, the triangle inequality at half precision, and distance preservation under addition and negation.

```kxp
import "std:rat_metric";
```

| | |
| --- | --- |
| **Source** | [`stdlib/rat_metric.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/rat_metric.kxp) |
| **Depends on** | [`std:rat_ring`](/docs/verification/stdlib/rat_ring.md) |
| **Used by** | [`std:rat_bounds`](/docs/verification/stdlib/rat_bounds.md) |
| **Axioms** | none |

## Key lemmas

| Name | Meaning |
| --- | --- |
| `Rat.distance_comm(a, b)` | `Rat.distance(a, b) = Rat.distance(b, a)` — symmetry of rational distance. |
| `Rat.num_distance_of_equiv(h)` | `Rat.Equiv(a, b)` implies `Rat.num(Rat.distance(a, b)) = Int.zero`. |
| `Rat.distance_lt_of_equiv(h, positive)` | `Rat.Equiv(a, b)` implies `Rat.Lt(Rat.distance(a, b), eps)` for any `eps > 0`. |
| `Rat.distance_neg(a, b)` | `Rat.distance(Rat.neg(a), Rat.neg(b)) = Rat.distance(a, b)`. |
| `Rat.distance_neg_lt(a, b, eps, h)` | Negation preserves strict distance bounds. |
| `Rat.distance_add_right_lt`, `Rat.distance_add_left_lt` | Translating both arguments by `c` preserves `Rat.Lt(Rat.distance(a, b), eps)`. |
| `Rat.distance_add_lt` | If `|a - b| < eps / 2` and `|c - d| < eps / 2`, then `|(a + c) - (b + d)| < eps`. |

## Extended declarations

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Analysis.rat_dist_comm` | Symmetry of rational distance `Rat.distance(a, b) = Rat.distance(b, a)`. |

## Examples

```kxp
import "std:rat_metric";

claim dist_symm(a: Rat, b: Rat): Rat.distance(a, b) = Rat.distance(b, a) =>
    Rat.distance_comm(a, b);

claim dist_neg_symm(a: Rat, b: Rat): Rat.distance(Rat.neg(a), Rat.neg(b)) = Rat.distance(a, b) =>
    Rat.distance_neg(a, b);
```
