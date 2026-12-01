# `std:quot` - Quotients

```kxp
import "std:quot";
import "std:nat";

define byEquality(a: Nat, b: Nat): Prop => a = b;

define representative(q: Quot(byEquality)): Nat =>
    Quot.lift(fn(n: Nat) => n, fn(a, b, h: byEquality(a, b)) => h, q);

claim computes: representative(Quot.mk(byEquality, Nat.zero)) = Nat.zero {
    reflexive;
}
```

| Declaration | Meaning |
| --- | --- |
| `Quot(r)` | Quotient of the carrier of `r`. |
| `Quot.mk(r, a)` | Class of the representative `a`. |
| `Quot.lift(f, compatible, q)` | Apply `f` to a class. The proof `compatible` takes `a`, `b`, and `r(a, b)` and returns `f(a) = f(b)`. |
| `Quot.lift2(f, left, right, x, y)` | Lift a binary function, with compatibility in each argument. |
| `Quot.inductionOn(P, q, h)` | Prove `P(q)` by supplying `h` on representatives. `Quot.inductionOn2` and `Quot.inductionOn3` cover several quotients. |
| `Quot.exists_rep(q)` | Every class has a representative. |
| `Quot.sound(h)` | Axiom identifying the classes of related representatives. |
| `funext(h)` | Theorem identifying dependent functions with pointwise equal outputs. It depends on `Quot.sound`. |

The lift and induction rules compute on `Quot.mk`. The example reports `(no axioms)`. [Module source](../../../crates/klx-proof/stdlib/quot.kxp)
