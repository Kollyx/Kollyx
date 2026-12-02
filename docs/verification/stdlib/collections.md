# `std:collections` — Options, lists, finite indices, and arrays

The data structures for programs and finite mathematics: optional values, lists, the finite types `Fin(n)`, and fixed-size arrays indexed by them.

```kxp
import "std:collections";
```

| | |
| --- | --- |
| **Source** | [`stdlib/collections.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/collections.kxp) |
| **Depends on** | [`std:naturals`](/docs/verification/stdlib/naturals.md) |
| **Used by** | [`std:rationals`](/docs/verification/stdlib/rationals.md), [`std:sets`](/docs/verification/stdlib/sets.md), [`std:linalg`](/docs/verification/stdlib/linalg.md), [`std:lists`](/docs/verification/stdlib/lists.md) |
| **Axioms** | none |

The type parameter of `Option` and `List` is explicit in the constructors (`List.cons(Nat, x, xs)`, `Option.some(Rat, q)`) and implicit in every function and lemma (`List.length(xs)`).

## `Option`

```kxp
data Option levels(u)(A: Type[u]): Type[u] {
    none: Option(A);
    some(value: A): Option(A);
}
```

A value that may be missing. [`std:rationals`](/docs/verification/stdlib/rationals.md) uses it for division by zero.

| Name | Signature | Meaning |
| --- | --- | --- |
| `Option.map(f, o)` | `(A → B) → Option(A) → Option(B)` | Apply `f` to the value, if any. |
| `Option.bind(o, f)` | `Option(A) → (A → Option(B)) → Option(B)` | Chain computations that may fail. |
| `Option.getD(o, fallback)` | `Option(A) → A → A` | The value, or `fallback` when it is missing. |
| `Option.isSome(o)` | `Option(A) → Bool` | `Bool.true` when a value is present. |
| `Option.map_id(o)` | `Option.map(fn(a) => a, o) = o` | Lemma. |

## `List`

```kxp
data List levels(u)(A: Type[u]): Type[u] {
    nil: List(A);
    cons(head: A, tail: List(A)): List(A);
}
```

Finite sequences. `List.rec(base, step, xs)` recurses with `step(head, tail, result)`, and `split xs` gives the cases `nil` and `cons(head, tail, ih)`.

### Functions

| Name | Signature | Meaning |
| --- | --- | --- |
| `List.length(xs)` | `List(A) → Nat` | Number of elements. |
| `List.append(xs, ys)` | `List(A) → List(A) → List(A)` | Concatenation, by recursion on `xs`. |
| `List.map(f, xs)` | `(A → B) → List(A) → List(B)` | Apply `f` to every element. |
| `List.foldRight(f, initial, xs)` | `(A → B → B) → B → List(A) → B` | `f(x₁, f(x₂, … f(xₙ, initial)))`. |
| `List.head(xs)` | `List(A) → Option(A)` | The first element, if any. |
| `List.filter(keep, xs)` | `(A → Bool) → List(A) → List(A)` | The elements for which `keep` returns `Bool.true`. |
| `List.reverse(xs)` | `List(A) → List(A)` | The elements in reverse order. |

### Lemmas

| Lemma | Statement | Proof |
| --- | --- | --- |
| `List.nil_append(xs)` | `append(nil, xs) = xs` | computation |
| `List.append_nil(xs)` | `append(xs, nil) = xs` | induction |
| `List.append_assoc(xs, ys, zs)` | `append(append(xs, ys), zs) = append(xs, append(ys, zs))` | induction |
| `List.length_append(xs, ys)` | `length(append(xs, ys)) = add(length(xs), length(ys))` | induction with `zero_add` and `succ_add` |
| `List.length_map(f, xs)` | `length(map(f, xs)) = length(xs)` | induction |
| `List.length_reverse(xs)` | `length(reverse(xs)) = length(xs)` | induction with `length_append` |
| `List.map_append(f, xs, ys)` | `map(f, append(xs, ys)) = append(map(f, xs), map(f, ys))` | induction |
| `List.map_id(xs)` | `map(fn(x) => x, xs) = xs` | induction |

`append` recurses on its first argument, so lemmas with `nil` on the left hold by computation and those with `nil` on the right need induction (the opposite of `add`).

## `Fin`

```kxp
data Fin(n: Nat) {
    index(value: Nat, bound: Nat.Lt(value, n)): Fin(n);
}
```

`Fin(n)` has exactly `n` elements: a natural number together with a proof that it is below `n`. It is the index type of arrays, vectors, and matrices, so an out-of-range index is a type error, not a runtime error.

| Name | Meaning |
| --- | --- |
| `Fin.value(i)` | The index as a `Nat`. |
| `Fin.bound(i)` | The proof `Nat.Lt(Fin.value(i), n)`. |
| `Fin.first(n)` | Index `0` in `Fin(n + 1)`. |
| `Fin.last(n)` | Index `n` in `Fin(n + 1)`. |
| `Fin.next(i)` | From index `k` in `Fin(n)`, index `k + 1` in `Fin(n + 1)`. |
| `Fin.fold(initial, combine, n)` | Folds an `Array(A, n)` from index 0 upwards: `combine(xs(0), combine(xs(1), … initial))`. |

## `Array`

```kxp
define Array levels(u)(A: Type[u], n: Nat): Type[u] => Fin(n) -> A;
```

An array of length `n` is a function from its indices. Arrays are immutable: `Array.set` returns a new tabulation.

| Name | Meaning |
| --- | --- |
| `Array.tabulate(f)` | The array whose element `i` is `f(i)`. |
| `Array.get(xs, i)` | Element `i`. The index type `Fin(n)` guarantees it is in range. |
| `Array.map(f, xs)` | Apply `f` to every element. |
| `Array.set(xs, at, value)` | The array with element `at` replaced by `value`; the others are unchanged. Indices are compared by `Fin.value` with `Nat.eqb`. |

## Examples

```kxp
import "std:collections";

define xs: List(Nat) => List.cons(Nat, Nat.one, List.cons(Nat, Nat.zero, List.nil(Nat)));

claim two_elements: List.length(xs) = Nat.succ(Nat.one) { reflexive; }
claim reversed: List.reverse(xs) = List.cons(Nat, Nat.zero, List.cons(Nat, Nat.one, List.nil(Nat))) { reflexive; }
claim first: List.head(xs) = Option.some(Nat, Nat.one) { reflexive; }
claim nonzero: List.filter(fn(n) => Bool.ifThenElse(Nat.isZero(n), Bool.false, Bool.true), xs)
    = List.cons(Nat, Nat.one, List.nil(Nat)) { reflexive; }

claim lengths(ys: List(Nat), zs: List(Nat)):
    List.length(List.append(ys, zs)) = List.length(List.append(zs, ys)) {
    rewrite List.length_append(ys, zs), List.length_append(zs, ys),
        Nat.add_comm(List.length(ys), List.length(zs));
}

claim map_twice(f: Nat -> Nat, ys: List(Nat), zs: List(Nat)):
    List.length(List.map(f, List.append(ys, zs))) = add(List.length(ys), List.length(zs)) {
    rewrite List.length_map(f, List.append(ys, zs)), List.length_append(ys, zs);
}
```

Arrays with a statically checked length:

```kxp
import "std:collections";

define pair: Array(Nat, Nat.succ(Nat.one)) => fn(i) => Fin.value(i);
define updated: Array(Nat, Nat.succ(Nat.one)) => Array.set(pair, Fin.first(Nat.one), Nat.one);

claim second: Array.get(pair, Fin.last(Nat.one)) = Nat.one { reflexive; }
claim changed: Array.get(updated, Fin.first(Nat.one)) = Nat.one { reflexive; }
claim total: Fin.fold(Nat.zero, add, Nat.succ(Nat.one))(pair) = Nat.one { reflexive; }
```

## Extended declarations

Additional declarations merged into `std:collections`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Data.option_none_not_some` | Proves `Option.isSome(Option.none(A)) = Bool.false`. |
| `claim` | `Data.option_some_is_some` | Proves `Option.isSome(Option.some(A, a)) = Bool.true`. |
| `data` | `Combinatorics.BinTree` | Polymorphic binary tree with `leaf` and `node(val, left, right)` constructors. |

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Option.isSome_some_1..20`, `Option.isSome_none_1..20` | Indexed `Option.isSome` reduction lemmas (40 theorems). |
