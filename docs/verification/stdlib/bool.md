# `std:bool` — Booleans

The Boolean operations on `Bool` and their algebraic laws, plus the lemmas that connect a Boolean `b = Bool.true` with propositions.

```kxp
import "std:bool";
```

| | |
| --- | --- |
| **Source** | [`stdlib/bool.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/bool.kxp) |
| **Depends on** | [`std:naturals`](/docs/verification/stdlib/naturals.md), which defines `Bool` and `Bool.ifThenElse` |
| **Used by** | [`std:order`](/docs/verification/stdlib/order.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Operations

| Name | Definition | Meaning |
| --- | --- | --- |
| `Bool.not(b)` | `Bool.rec(Bool.true, Bool.false, b)` | Negation. |
| `Bool.and(a, b)` | `Bool.rec(Bool.false, b, a)` | Conjunction; `b` is only inspected when `a` is `true`. |
| `Bool.or(a, b)` | `Bool.rec(b, Bool.true, a)` | Disjunction. |
| `Bool.xor(a, b)` | `Bool.rec(b, Bool.not(b), a)` | Exclusive or. |
| `Bool.implies(a, b)` | `Bool.or(Bool.not(a), b)` | Implication. |
| `Bool.beq(a, b)` | `Bool.rec(Bool.not(b), b, a)` | Boolean equality. |
| `Bool.IsFalse(b)` | `Bool.rec(True, False, b)` | The proposition that computes to `True` for `false` and to `False` for `true`; used to tell the constructors apart. |

`Bool.rec` takes the `false` case first, because `false` is the first constructor of `Bool`.

## Laws

Every law is proved by splitting on the variables and closing each case with `reflexive`.

| Lemma | Statement |
| --- | --- |
| `Bool.false_ne_true`, `Bool.true_ne_false` | The constructors are different. |
| `Bool.eq_false_or_eq_true(b)` | `Or(b = Bool.false, b = Bool.true)` |
| `Bool.eq_true_of_ne_false(h)`, `Bool.eq_false_of_ne_true(h)` | A Boolean that is not one value is the other. |
| `Bool.not_not(b)` | `Bool.not(Bool.not(b)) = b` |
| `Bool.and_comm`, `Bool.or_comm`, `Bool.xor_comm` | Commutativity. |
| `Bool.and_assoc`, `Bool.or_assoc` | Associativity. |
| `Bool.and_true`, `Bool.true_and`, `Bool.and_false`, `Bool.false_and` | Units and absorbing elements of `and`. |
| `Bool.or_false`, `Bool.false_or`, `Bool.or_true`, `Bool.true_or` | Units and absorbing elements of `or`. |
| `Bool.and_self`, `Bool.or_self`, `Bool.xor_self` | Idempotence, and `xor(b, b) = false`. |
| `Bool.and_not_self`, `Bool.or_not_self` | `b && !b = false` and `b \|\| !b = true`. |
| `Bool.not_and`, `Bool.not_or` | De Morgan's laws. |
| `Bool.and_or_distrib_left`, `Bool.or_and_distrib_left` | Distributivity. |
| `Bool.ifThenElse_true`, `Bool.ifThenElse_false`, `Bool.ifThenElse_same` | How `Bool.ifThenElse` reduces. |

## Booleans and propositions

| Lemma | Statement |
| --- | --- |
| `Bool.and_eq_true(a, b)` | `Iff(Bool.and(a, b) = Bool.true, And(a = Bool.true, b = Bool.true))` |
| `Bool.or_eq_true(a, b)` | `Iff(Bool.or(a, b) = Bool.true, Or(a = Bool.true, b = Bool.true))` |
| `Bool.not_eq_true(b)` | `Iff(Bool.not(b) = Bool.true, b = Bool.false)` |

## Examples

```kxp
import "std:bool";

claim de_morgan(a: Bool, b: Bool): Bool.not(Bool.and(a, b)) = Bool.or(Bool.not(a), Bool.not(b)) =>
    Bool.not_and(a, b);

claim both(a: Bool, b: Bool, h: Bool.and(a, b) = Bool.true): b = Bool.true =>
    And.right(Iff.mp(Bool.and_eq_true(a, b), h));

claim swap_twice(a: Bool, b: Bool): Bool.xor(Bool.xor(a, b), b) = a {
    split a {
        case false { split b; reflexive; reflexive; }
        case true { split b; reflexive; reflexive; }
    }
}
```

## Extended declarations

Additional Boolean algebra laws in `std:bool`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Bool.not_and_distrib`, `Bool.not_or_distrib` | De Morgan's laws for `Bool.not` over `Bool.and` and `Bool.or`. |
| `claim` | `Bool.and_comm_ext`, `Bool.or_comm_ext` | Commutativity of `Bool.and` and `Bool.or`. |
| `claim` | `Bool.and_assoc_ext`, `Bool.or_assoc_ext` | Associativity of `Bool.and` and `Bool.or`. |
| `claim` | `Bool.and_or_distrib`, `Bool.or_and_distrib` | Left distributivity between `Bool.and` and `Bool.or`. |
| `claim` | `Bool.not_eq_true_iff`, `Bool.not_eq_false_iff` | Implication forms `(Bool.not(b) = Bool.true) -> (b = Bool.false)` and `(Bool.not(b) = Bool.false) -> (b = Bool.true)`. |

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Bool.and_self`, `or_self`, `and_not_self`, `or_not_self` | Idempotence and complementation laws for `Bool.and` and `Bool.or`. |
| `Bool.not_and_distrib`, `not_or_distrib` | Boolean De Morgan laws. |
| `Bool.and_comm_ext`, `or_comm_ext`, `and_assoc_ext`, `or_assoc_ext`, `and_or_distrib`, `or_and_distrib` | Boolean lattice commutativity, associativity, and distributivity. |
| `Bool.not_eq_true_iff`, `not_eq_false_iff` | Inversion lemmas for `Bool.not(b) = Bool.true` / `Bool.false`. |

### Example

```kxp
import "std:bool";

claim ext_bool_demo(a: Bool, b: Bool):
    Bool.not(Bool.and(a, b)) = Bool.or(Bool.not(a), Bool.not(b)) =>
    Bool.not_and_distrib(a, b);
```
