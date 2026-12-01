# `std:quot` – Quotient types

Use a quotient when several values should represent the same mathematical object. For a relation `r: A -> A -> Prop`, `Quot(r)` is the type of classes and `Quot.mk(r, a)` puts the representative `a` in its class. A proof of `r(a, b)` gives an equation between their classes through `Quot.sound`.

The primitive accepts a relation without requiring proofs of reflexivity, symmetry or transitivity. Equality of classes is itself an equivalence, so each identification also holds in reverse and composes with other identifications. The library uses equivalence relations to model both [rational values](/docs/verification/stdlib/rationals.md#rational-values) and [real values](/docs/verification/stdlib/real.md#real-values).

## Constructing classes and lifting functions

The following quotient identifies natural numbers with the same parity. `Nat.zero` and `Nat.two` give equal classes because their parity tags are both `Bool.false`.

To define `parityTag` on classes, provide `Quot.lift` with a function on representatives and a compatibility proof. Here `h: SameParity(a, b)` already states the required equality `parity(a) = parity(b)`. The identity function on `Nat` would require a proof of `Nat.zero = Nat.two`, so it cannot serve as a lift for this quotient.

```kxp
import "std:quot";
import "std:bool";

define parity(n: Nat): Bool =>
    Nat.rec(Bool.false, fn(k, previous) => Bool.not(previous), n);

define SameParity(a: Nat, b: Nat): Prop => parity(a) = parity(b);
define Parity: Type => Quot(SameParity);

claim zero_class_eq_two_class:
    Quot.mk(SameParity, Nat.zero) = Quot.mk(SameParity, Nat.two) =>
    explicit Quot.sound(Nat, SameParity, Nat.zero, Nat.two, Eq.refl(Bool.false));

define parityTag(q: Parity): Bool =>
    Quot.lift(parity, fn(a, b, h: SameParity(a, b)) => h, q);

claim two_has_even_tag: parityTag(Quot.mk(SameParity, Nat.two)) = Bool.false {
    reflexive;
}

define sameTag(x: Parity, y: Parity): Bool =>
    explicit Quot.lift2(Nat, Nat, Bool, SameParity, SameParity,
        fn(a, b) => Bool.beq(parity(a), parity(b)),
        fn(a, b, c, h) => congrArg(fn(tag: Bool) => Bool.beq(tag, parity(c)), h),
        fn(a, b, c, h) => congrArg(fn(tag: Bool) => Bool.beq(parity(a), tag), h),
        x, y);

claim zero_and_two_have_same_tag:
    sameTag(Quot.mk(SameParity, Nat.zero), Quot.mk(SameParity, Nat.two)) = Bool.true {
    reflexive;
}
```

`Quot.lift2` asks for two compatibility proofs. The first changes the left representative with the right one fixed. The second changes the right representative with the left one fixed. The `explicit` call supplies the three types and both relations before checking these proofs. The kernel reduces `Quot.lift(f, compatible, Quot.mk(r, a))` to `f(a)`, which also lets the binary lift compute on two known representatives.

## Proving properties of classes

Use `Quot.inductionOn(P, q, onRep)` to prove `P(q)` for `P: Quot(r) -> Prop`. The case `onRep` must prove `P(Quot.mk(r, a))` for an arbitrary `a`. For results in `Type`, use `Quot.lift` with a compatibility proof. `Quot.exists_rep(q)` gives a representative under `Exists`, which is useful when proving propositions about `q`.

| Operation | Arguments and result |
| --- | --- |
| `Quot.lift(f, compatible, q)` | `compatible` proves `f(a) = f(b)` whenever `r(a, b)` holds. The result has the codomain of `f`. |
| `Quot.lift_mk(f, compatible, a)` | States the computation rule for `Quot.lift` as an equation. |
| `Quot.ind(onRep, q)` | The primitive eliminator into `Prop`. Given a representative, it computes by applying `onRep` to that representative. |
| `Quot.inductionOn(P, q, onRep)` | Takes the proposition family `P` explicitly and proves `P(q)`. |
| `Quot.inductionOn2(P, x, y, onReps)`, `Quot.inductionOn3(P, x, y, z, onReps)` | Prove a proposition about two or three quotient values by proving it for arbitrary representatives. The quotients may use different relations. |

Here is a standalone example with the relation `a = b`. The induction case supplies the representative as a witness and proves that its class is the one in the goal.

```kxp
import "std:quot";
import "std:nat";

define SameNat(a: Nat, b: Nat): Prop => a = b;

claim has_representative(q: Quot(SameNat)):
    Exists(Nat, fn(a) => Quot.mk(SameNat, a) = q) =>
    Quot.inductionOn(
        fn(x: Quot(SameNat)) => Exists(Nat, fn(a) => Quot.mk(SameNat, a) = x),
        q,
        fn(a) => Exists.intro(Nat, fn(b) => Quot.mk(SameNat, b) = Quot.mk(SameNat, a),
            a, Eq.refl(Quot.mk(SameNat, a))));
```

## Axioms and function extensionality

`import "std:quot";` loads equality and the quotient primitives, then introduces the axiom `Quot.sound`. The verifier tracks axiom use per declaration. In the parity example, `zero_class_eq_two_class` reports `(axioms: Quot.sound)`. `two_has_even_tag` and `zero_and_two_have_same_tag` compute by reduction and report `(no axioms)`.

`funext(h)` turns a proof of pointwise equality into an equality of functions, including dependent functions. Its proof applies `Quot.sound` to the relation `Function.Pointwise`, then lifts evaluation through the quotient. A declaration that uses `funext` therefore reports `Quot.sound`. [Extensionality](/docs/verification/stdlib/extensionality.md) · [Module source](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/quot.kxp)
