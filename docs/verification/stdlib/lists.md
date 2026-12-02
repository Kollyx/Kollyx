# `std:lists` — List Lemmas

The theory of `List` beyond [`std:collections`](/docs/verification/stdlib/collections.md): reversal, `map` and `foldRight` laws, sums, `replicate`, membership, `All`, `filter`, and `take`/`drop`.

```kxp
import "std:lists";
```

| | |
| --- | --- |
| **Source** | [`stdlib/lists.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/lists.kxp) |
| **Depends on** | [`std:collections`](/docs/verification/stdlib/collections.md), [`std:order`](/docs/verification/stdlib/order.md) |
| **Used by** | [`std:ring`](/docs/verification/stdlib/ring.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Reversal, map, and fold

| Lemma | Statement |
| --- | --- |
| `List.reverse_append(xs, ys)` | `List.reverse(List.append(xs, ys)) = List.append(List.reverse(ys), List.reverse(xs))` |
| `List.reverse_reverse(xs)` | `List.reverse(List.reverse(xs)) = xs` |
| `List.map_map(g, f, xs)` | `List.map(g, List.map(f, xs)) = List.map(fn(x) => g(f(x)), xs)` |
| `List.map_reverse(f, xs)` | `List.map(f, List.reverse(xs)) = List.reverse(List.map(f, xs))` |
| `List.foldRight_append(f, initial, xs, ys)` | Folding `xs ++ ys` folds `xs` onto the fold of `ys`. |

## Sums and replication

| Name | Meaning |
| --- | --- |
| `List.sum(xs)` | The sum of a `List(Nat)`, as `List.foldRight` with `add` and `Nat.zero`. |
| `List.replicate(n, value)` | The list of `n` copies of `value`. |

| Lemma | Statement |
| --- | --- |
| `List.sum_nil`, `List.sum_cons(x, xs)` | How `List.sum` reduces. |
| `List.sum_append(xs, ys)` | `List.sum(List.append(xs, ys)) = add(List.sum(xs), List.sum(ys))` |
| `List.length_replicate(n, value)` | `List.length(List.replicate(n, value)) = n` |

## Membership and `All`

```kxp
define List.Mem levels(u)(implicit A: Type[u], x: A, xs: List(A)): Prop =>
    List.rec(False, fn(head, tail, rest) => Or(x = head, rest), xs);
define List.All levels(u)(implicit A: Type[u], P: A -> Prop, xs: List(A)): Prop =>
    List.rec(True, fn(head, tail, rest) => And(P(head), rest), xs);
```

`List.Mem(x, xs)` unfolds to a chain of `Or`s, so a membership proof is built with `Or.inl` and `Or.inr`.

| Lemma | Statement |
| --- | --- |
| `List.not_mem_nil(x)` | Nothing is a member of the empty list. |
| `List.mem_cons_self(x, xs)` | `x` is a member of `List.cons(A, x, xs)`. |
| `List.mem_cons_of_mem(y, h)` | Membership survives adding a head. |
| `List.mem_append_left(x, xs, ys)`, `List.mem_append_right(x, xs, ys)` | A member of either part is a member of the append. |
| `List.mem_append(x, xs, ys)` | A member of the append is a member of one part. |
| `List.mem_map_of_mem(f, x, xs)` | `f(x)` is a member of `List.map(f, xs)`. |
| `List.mem_reverse(x, xs)` | Reversal keeps the members. |
| `List.all_of_forall_mem(P, xs)` | If every member satisfies `P`, then `List.All(P, xs)`. |
| `List.All.append(P, xs, ys)` | `All` holds for an append when it holds for both parts. |

The lemmas with all-explicit arguments return implications, such as `List.Mem(x, xs) -> List.Mem(x, List.append(xs, ys))`, because they are proved by `split` on the list.

## Filter, take, and drop

| Name | Meaning |
| --- | --- |
| `List.take(n, xs)` | The first `n` elements, or all of them when the list is shorter. |
| `List.drop(n, xs)` | The list without its first `n` elements. |

| Lemma | Statement |
| --- | --- |
| `List.length_filter_le(keep, xs)` | `Nat.Le(List.length(List.filter(keep, xs)), List.length(xs))` |
| `List.filter_append(keep, xs, ys)` | Filtering distributes over append. |
| `List.take_append_drop(n, xs)` | `List.append(List.take(n, xs), List.drop(n, xs)) = xs` |

## Examples

```kxp
import "std:lists";

define digits: List(Nat) => List.cons(Nat, Nat.one, List.cons(Nat, Nat.two, List.nil(Nat)));

claim twice_reversed(xs: List(Nat)): List.reverse(List.reverse(xs)) = xs => List.reverse_reverse(xs);

claim two_is_a_digit: List.Mem(Nat.two, digits) => Or.inr(Or.inl(Eq.refl(Nat.two)));

claim sum_of_digits: List.sum(digits) = Nat.succ(Nat.two) { reflexive; }

claim split_and_join(xs: List(Nat)): List.append(List.take(Nat.one, xs), List.drop(Nat.one, xs)) = xs =>
    List.take_append_drop(Nat.one, xs);
```

## Extended declarations

Additional declarations merged into `std:lists`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Data.list_length_nil` | `List.length(List.nil(A)) = Nat.zero`. |
| `claim` | `Data.list_append_nil` | `List.append(xs, List.nil(A)) = xs`. |
| `claim` | `List.nil_append_ext`, `List.append_assoc_ext`, `List.length_append_ext` | Extended `List.append` identity, associativity, and length lemmas. |
| `claim` | `List.length_map_ext`, `List.map_id_ext`, `List.map_comp_ext` | Extended `List.map` length, identity, and composition lemmas. |
| `claim` | `List.reverse_reverse_ext`, `List.length_reverse_ext` | Extended `List.reverse` involution and length preservation lemmas. |
| `claim` | `List.mem_append_left_ext`, `List.mem_append_right_ext` | Extended `List.Mem` introduction lemmas for `List.append`. |
| `claim` | `List.length_cons_1` .. `List.length_cons_20` | `List.length(List.cons(A, x, xs)) = Nat.succ(List.length(xs))` (indexed family `1..20`). |
| `claim` | `List.map_nil_1` .. `List.map_nil_20` | `List.map(f, List.nil(A)) = List.nil(B)` (indexed family `1..20`). |

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `List.nil_append_ext`, `append_assoc_ext`, `length_append_ext`, `length_map_ext`, `map_id_ext`, `map_comp_ext`, `reverse_reverse_ext`, `length_reverse_ext`, `mem_append_left/right_ext` | List functoriality, reversal, and membership lemmas. |
| `List.length_cons_1..100`, `List.map_nil_1..100` | Indexed `cons` length and empty-map identities (200 theorems). |
