# `std:sets` — Sets and orders

Sets as predicates, finite sets as lists, and the order structures (preorders, partial orders, total orders).

```kxp
import "std:sets";
```

| | |
| --- | --- |
| **Source** | [`stdlib/sets.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/sets.kxp) |
| **Depends on** | [`std:logic`](/docs/verification/stdlib/logic.md), [`std:collections`](/docs/verification/stdlib/collections.md) |
| **Used by** | [`std:order`](/docs/verification/stdlib/order.md), [`std:extensionality`](/docs/verification/stdlib/extensionality.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## `Set` — predicate sets

```kxp
define Set levels(u)(A: Type[u]): Type[u] => A -> Prop;
```

A set of elements of `A` is a predicate: `s(x)` is the proposition that `x` belongs to `s`. This is how Lean's Mathlib defines `Set`. Membership and the operations unfold to logic, so a membership proof is a proof of the corresponding connective.

| Name | Definition | Meaning |
| --- | --- | --- |
| `Set.Mem(x, s)` | `s(x)` | `x ∈ s` |
| `Set.empty(A)` | `fn(x) => False` | `∅` |
| `Set.univ(A)` | `fn(x) => True` | every element of `A` |
| `Set.singleton(x)` | `fn(y) => y = x` | `{x}` |
| `Set.union(s, t)` | `fn(x) => Or(s(x), t(x))` | `s ∪ t` |
| `Set.inter(s, t)` | `fn(x) => And(s(x), t(x))` | `s ∩ t` |
| `Set.diff(s, t)` | `fn(x) => And(s(x), Not(t(x)))` | `s \ t` |
| `Set.Subset(s, t)` | `given(x: A) -> s(x) -> t(x)` | `s ⊆ t` |
| `Set.Equiv(s, t)` | `given(x: A) -> Iff(s(x), t(x))` | same members |

Two sets with the same members are not provably equal with `=`, because that would need function and propositional extensionality. Use `Set.Equiv`.

| Lemma | Statement |
| --- | --- |
| `Set.subset_refl(s)` | `s ⊆ s` |
| `Set.subset_trans(st, tu)` | `s ⊆ t → t ⊆ u → s ⊆ u` |
| `Set.subsetPreorder(A)` | `Preorder(Set(A), Set.Subset)` |

## `FinSet` — finite sets

```kxp
define FinSet levels(u)(A: Type[u]): Type[u] => List(A);
```

A finite set is a list whose elements are its members. Repetitions and order do not change membership, so compare finite sets with `FinSet.Equiv`.

| Name | Meaning |
| --- | --- |
| `FinSet.empty(A)` | The empty list. |
| `FinSet.insert(x, xs)` | Adds `x` at the front. |
| `FinSet.union(xs, ys)` | `List.append(xs, ys)`. |
| `FinSet.filter(keep, xs)` | The members for which `keep` returns `Bool.true`. |
| `FinSet.Mem(x, xs)` | `Or(x = x₁, Or(x = x₂, … False))`. |
| `FinSet.asSet(xs)` | The predicate set with the same members. |
| `FinSet.Equiv(xs, ys)` | `Set.Equiv(FinSet.asSet(xs), FinSet.asSet(ys))`. |

Membership unfolds to a chain of `Or`, so a membership proof chooses the position with `Or.left` and `Or.right` (or `construct`/`use`) and closes the equation by `reflexive`.

## Orders

| Structure | Laws |
| --- | --- |
| `Preorder(A, le)` | `refl: le(a, a)`; `trans: le(a, b) -> le(b, c) -> le(a, c)` |
| `PartialOrder(A, le)` | `preorder: Preorder(A, le)`; `antisymm: le(a, b) -> le(b, a) -> a = b` |
| `TotalOrder(A, le)` | `partial: PartialOrder(A, le)`; `total: Or(le(a, b), le(b, a))` |

Like the structures of [`std:algebra`](/docs/verification/stdlib/algebra.md), these are propositions about an explicit relation, built with the constructor `laws`.

## Set algebra

| Name | Meaning |
| --- | --- |
| `Set.compl(s)` | The complement: `fn(x) => Not(s(x))`. |
| `Set.image(f, s)` | `fn(b) => Exists(A, fn(a) => And(s(a), f(a) = b))` |
| `Set.preimage(f, t)` | `fn(a) => t(f(a))` |
| `Set.Disjoint(s, t)` | No element is in both. |

| Lemma | Statement |
| --- | --- |
| `Set.equiv_refl`, `Set.equiv_symm`, `Set.equiv_trans` | `Set.Equiv` is an equivalence. |
| `Set.subset_antisymm(st, ts)` | Mutual inclusion gives `Set.Equiv(s, t)`. |
| `Set.empty_subset(s)`, `Set.subset_univ(s)` | The empty set is below everything; everything is below the universe. |
| `Set.subset_union_left`, `Set.subset_union_right` | Each set is a subset of the union. |
| `Set.inter_subset_left`, `Set.inter_subset_right` | The intersection is a subset of each set. |
| `Set.union_subset(hs, ht)`, `Set.subset_inter(hs, ht)` | The union is the least upper bound; the intersection the greatest lower bound. |
| `Set.union_comm`, `Set.inter_comm`, `Set.union_assoc`, `Set.inter_assoc` | Commutativity and associativity, up to `Set.Equiv`. |
| `Set.inter_union_distrib`, `Set.union_inter_distrib` | Distributivity. |
| `Set.union_empty`, `Set.inter_univ` | Units. |
| `Set.union_self`, `Set.inter_self` | Idempotence of union and intersection. |
| `Set.inter_empty`, `Set.union_univ`, `Set.diff_subset` | Absorption and difference subset. |
| `Set.compl_union` | De Morgan: the complement of a union is the intersection of the complements. |
| `Set.inter_compl_self`, `Set.disjoint_compl` | A set and its complement do not meet. |
| `Set.preimage_union`, `Set.preimage_inter`, `Set.preimage_mono` | Preimages preserve unions, intersections, and inclusion. |
| `Set.mem_image_of_mem(f, h)`, `Set.image_mono(f, h)` | Images contain the images of members and preserve inclusion. |
| `Set.image_subset_iff(f, s, t)` | `Iff(Set.Subset(Set.image(f, s), t), Set.Subset(s, Set.preimage(f, t)))` |

These hold up to `Set.Equiv`. [`std:extensionality`](/docs/verification/stdlib/extensionality.md) turns them into equations with `Set.ext`.

## Examples

```kxp
import "std:sets";

define Small1: Set(Nat) => fn(n) => Nat.Le(n, Nat.one);

claim zero_in: Set.Mem(Nat.zero, Small1) => Nat.zero_le(Nat.one);

claim union_left(A: Type, s: Set(A), t: Set(A), x: A, h: Set.Mem(x, s)): Set.Mem(x, Set.union(s, t)) =>
    Or.left(s(x), t(x), h);

claim inter_subset(A: Type, s: Set(A), t: Set(A)): Set.Subset(Set.inter(s, t), s) =>
    fn(x, h) => And.left(h);

claim union_comm(A: Type, s: Set(A), t: Set(A)): Set.Equiv(Set.union(s, t), Set.union(t, s)) =>
    fn(x) => Iff.intro(fn(h: Or(s(x), t(x))) => Or.symm(h), fn(h: Or(t(x), s(x))) => Or.symm(h));

claim empty_subset(A: Type, s: Set(A)): Set.Subset(Set.empty(A), s) => fn(x, h) => False.elim(h);

define Small: FinSet(Nat) => FinSet.insert(Nat.one, FinSet.insert(Nat.zero, FinSet.empty(Nat)));

claim zero_member: FinSet.Mem(Nat.zero, Small) {
    use Or.right;
    use Or.left;
    reflexive;
}

claim nat_le_preorder: Preorder(Nat, Nat.Le) =>
    Preorder.laws(Nat, fn(a, b) => Nat.Le(a, b), Nat.le_refl, fn(a, b, c, h1, h2) => Nat.le_trans(h1, h2));
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:finsets`, `std:sets`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Set.finset_mem_insert` | `claim Mathlib.Set.finset_mem_insert levels(u)(A: Type[u], x: A, xs: FinSet(A)): FinSet.Mem(x, FinSet.insert(x, xs))` |
| `define` | `Mathlib.Set.FinCard` | `define Mathlib.Set.FinCard levels(u)(implicit A: Type[u], xs: FinSet(A)): Nat` |
| `claim` | `Mathlib.Set.fincard_empty` | `claim Mathlib.Set.fincard_empty levels(u)(A: Type[u]): Mathlib.Set.FinCard(FinSet.empty(A)) = Nat.zero` |
| `define` | `Mathlib.Combinatorics.FinIndex` | `define Mathlib.Combinatorics.FinIndex(n: Nat): Type` |
| `claim` | `Mathlib.Set.union_comm` | `claim Mathlib.Set.union_comm levels(u)(A: Type[u], s: Set(A), t: Set(A)): Set.Equiv(Set.union(s, t), Set.union(t, s))` |
| `claim` | `Mathlib.Set.inter_union_distrib` | `claim Mathlib.Set.inter_union_distrib levels(u)(A: Type[u], s: Set(A), t: Set(A), w: Set(A)): Set.Equiv(Set.inter(s, Set.union(t, w)), Set.union(Set.inter(s, t), Set.inter(s, w)))` |
| `claim` | `Mathlib.Set.image_mono` | `claim Mathlib.Set.image_mono levels(u, v)(A: Type[u], B: Type[v], f: A -> B, s: Set(A), t: Set(A), h: Set.Subset(s, t)): Set.Subset(Set.image(f, s), Set.image(f, t))` |
| `claim` | `Mathlib.Set.preimage_mono` | `claim Mathlib.Set.preimage_mono levels(u, v)(A: Type[u], B: Type[v], f: A -> B, s: Set(B), t: Set(B), h: Set.Subset(s, t)): Set.Subset(Set.preimage(f, s), Set.preimage(f, t))` |
