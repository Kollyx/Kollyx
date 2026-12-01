# Proof Language (`.kxp`)

Write proofs in `.kxp` files and check them with `kollyx prove`. The elaborator turns each declaration into an explicit term. The native kernel checks the term and reports the axioms it depends on. [Native proof kernel](/docs/verification/native-proof-kernel.md)

```bash
kollyx prove crates/klx-proof/examples/arith.kxp
```

```text
  ✓ data      Nat                      (no axioms)
  ✓ data      Eq                       (no axioms)
  ✓ define    add                      (no axioms)
  …
  ✓ claim     add_comm                 (no axioms)
✓ kollyx prove: 10 declaration(s) in `crates/klx-proof/examples/arith.kxp` checked by the native kernel
```

## Commutativity of addition

The example imports the arithmetic library, which in turn imports natural numbers and equality. In the successor case, `ih` is the induction hypothesis.

```kxp
// kollyx prove crates/klx-proof/examples/arith.kxp
import "std:arith";

claim add_comm(m: Nat, n: Nat): add(m, n) = add(n, m) {
    split n {
        case zero { rewrite zero_add(m); }
        case succ(k, ih) { rewrite ih, succ_add(k, m); }
    }
}
```

[Arithmetic library](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/arith.kxp) · [Natural numbers](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/nat.kxp) · [Equality](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/eq.kxp)

## Local imports

Put all `import "path.kxp";` statements before declarations. Each path is relative to the file containing the import. Use forward slashes for portable paths. Imports are checked before the importing file. A file reached more than once is checked once, and a cycle reports the chain of files.

An entry point and its imports share a declaration environment. Give declarations distinct names and explicitly import the files that provide their dependencies.

Imports starting with `std:` load modules embedded in Kollyx. For example, `import "std:core";` makes the basic data types and arithmetic available in any project. [Standard library](/docs/verification/stdlib/index.md)

## Proof steps

A `claim` can put its proof steps directly inside braces. Use `proof { ... }` to put the same steps inside an expression with a known expected type. Semicolons terminate simple steps. Braces delimit proof blocks, and indentation is optional.

| Step | Effect |
| --- | --- |
| `take x, y;` | Move binders from the goal into the local context. `take;` introduces one binder and chooses its name. |
| `conclude term;` | Check the term against the goal. Unresolved `_` holes become subgoals. |
| `use rule;` | Match the rule's conclusion with the goal. Unresolved arguments and premises become subgoals. |
| `reflexive;` | Close an equality whose sides are definitionally equal. |
| `recall;` | Close the goal using a matching local hypothesis. The most recent hypothesis is tried first. |
| `construct;` | Use the first constructor that matches the goal, in declaration order. Its unresolved fields become subgoals. |
| `left;` / `right;` | Apply the first or second constructor of a two-constructor inductive goal (such as `Or`). |
| `assumption;` | Alias for `recall;`: close the goal with a matching hypothesis from the local context. |
| `reshape T;` | Change the written goal to a definitionally equal type. |
| `derive h: P { ... }` | Prove an intermediate statement and bind the checked proof as `h` in the following steps. Use `derive h: P => term;` to supply a proof term. Its unresolved holes are queued before the continuation. |
| `focus { ... }` | Solve the current goal and its subgoals inside the block, then resume the remaining goals. |
| `choose { ... } or { ... }` | Run the branches in order and keep the first one that completely solves the current goal. |
| `chain { to b => h; to c { ... } }` | Start at the left side of an equality and prove each link up to its right side. |
| `contradict;` | Close the goal using a local proof of `False` or a hypothesis that yields `False` when applied to another hypothesis. |
| `rewrite h, reverse j;` | Rewrite the first matching occurrence for each rule, in order. `reverse` uses the equality from right to left. The step then tries reflexivity. |
| `simplify h, j;` | Reapply the listed equations until no rule changes the goal, then try reflexivity. |
| `split n { case succ(k, ih) { ... } }` | Apply the recursor of `n`'s type. Case parameters name constructor fields and induction hypotheses. Omitted cases become goals in constructor order. Use `split n;` to work through all cases in that order. |
| `split n generalizing a, h { ... }` | Induction whose hypotheses quantify over `a` and `h`. See [Automation](#automation). |
| `cases h { case left(p) { ... } }` | Case analysis on a hypothesis or variable: the same step as `split` (also written `induction`), read as cases. |
| `decide;` | Prove a decidable proposition by computation. |
| `simp;`, `simp [h, lemma];` | Rewrite with every `@[simp]` lemma and the listed rules until nothing changes, then try reflexivity. |

Each step works on the first pending goal and places its new goals before the others. `rewrite` can unfold definitions to expose a match. It builds a proof using `Eq.rec` and leaves any goal that remains after reflexivity for the next step.

`simplify` tries rules in the listed order and restarts after each change. It indexes rules by the outer symbol of their pattern and searches the goal with those symbols left folded. A rule needs a fixed outer symbol in the chosen direction. Use `reverse` to swap the direction or supply arguments and proofs explicitly, as in `simplify lemma(n, h);`. Candidates with unresolved premises are skipped. Introduce binders with `take` when a rule needs their variables as arguments.

If the simplified goal still needs a proof, the next step receives it. A repeated goal reports a rewrite cycle. A sequence that keeps changing the goal stops with a diagnostic after 64 rewrites if another rewrite applies. [simplify.kxp](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/examples/simplify.kxp)

```kxp
import "std:arith";

claim nested_zero(n: Nat): add(Nat.zero, add(n, Nat.zero)) = n {
    simplify add_zero, zero_add;
}
```

```kxp
claim step(a: Nat, b: Nat, h: a = b): Nat.succ(a) = Nat.succ(b) {
    use congr_succ;
    conclude h;
}
```

The local reasoning example constructs a proof of two equalities. `derive` proves the first equality once, and `focus` keeps the two constructor fields in separate blocks. [local-reasoning.kxp](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/examples/local-reasoning.kxp)

```kxp
claim add_zero_both(n: Nat): Both(add(n, Nat.zero) = n, n = add(n, Nat.zero)) {
    derive normalized: add(n, Nat.zero) = n {
        reshape n = n;
        reflexive;
    }
    construct;
    focus { recall; }
    focus { conclude eq_symm(normalized); }
}
```

## Equality chains and alternative proofs

In `chain`, each `to` step proves equality from the preceding term to the stated endpoint. Supply a proof term with `=>` or a block of steps in braces. The final endpoint must be definitionally equal to the right side of the goal. Multiple links use `Eq.trans`, which `std:logic` provides. An explicit `_` in a link proof leaves a subgoal for the next proof step.

`choose` restores the goal and its metavariables when a branch fails or leaves unfinished subgoals. Follow it with more steps when the surrounding proof has other goals. `contradict` uses `False.rec` from `std:logic` and works for proposition and data goals. A pair of hypotheses `h: P` and `k: Not(P)` supplies `False` by application.

```kxp
import "std:naturals";

claim reorder_sum(m: Nat, n: Nat): add(m, add(n, Nat.zero)) = add(n, m) {
    chain {
        to add(m, n) => congrArg(fn(k: Nat) => add(m, k), add_zero(n));
        to add(n, m) { conclude Nat.add_comm(m, n); }
    }
}

claim from_conflict(P: Prop, Q: Prop, p: P, notP: Not(P)): Q {
    choose { recall; } or { contradict; }
}
```

## Declarations and terms

| Form | Meaning |
| --- | --- |
| `data Nat { zero: Nat; succ(n: Nat): Nat; }` | Define an inductive family (also written `inductive Nat { ... }`) and generate its recursor. Constructors are qualified, such as `Nat.succ`. The type defaults to `Type`. |
| `mutual { data Even ...; data Odd ...; }` | Define mutually recursive inductive families with mutual recursors (`Even.rec`, `Odd.rec`). Strictly positive nested inductives (e.g. `Rose` using `List(Rose(A))`) also auto-generate `{Container}.All` (e.g. `List.All`) for structural induction. |
| `define name(x: A): T => term;` | Define a transparent constant. |
| `define name: A -> B -> C \| p, q => term \| …;` | Define a function by pattern matching and structural recursion. See [Definitions by equations](#definitions-by-equations). `claim` accepts equations too. |
| `claim name(x: A): P => proof_term;` | Check an opaque theorem with a proposition as its result. A brace-delimited proof block can also follow the result type. |
| `structure S(A: Type) { x: A; y: A; }` | Declare a structure: a one-constructor family `S.mk` with a projection per field. See [Structures, classes, and notation](#structures-classes-and-notation). |
| `class C(A: Type) { op: A -> A -> A; }` | Declare a class: a structure whose projections find their instance by search. |
| `instance name: C(T) => term;` | Declare an instance that instance search may use. |
| `(instance x: C(A))` | An instance parameter, inferred by instance search at call sites. |
| `a + b`, `a * b`, `a - b`, `-a`, `0`, `1`, `2` | Arithmetic notation and numerals. See [Notation](#notation). |
| `a ≤ b`, `a < b`, `a ≥ b`, `a > b`, `a ≠ b` | Comparisons (ASCII `<=`, `>=`, `!=`). |
| `P ∧ Q`, `P ∨ Q`, `¬P`, `P ↔ Q` | Connectives (ASCII `/\`, `\/`, `<->`). |
| `@[simp] claim name: a = b …` | Mark an equation for the `simp` step. |
| `@[accelerate] define name: Nat -> Nat -> Nat …` | Ask the kernel to compute an operation on `Nat` in binary on literals. The kernel accepts only addition, truncated subtraction, multiplication, power, and the `≤` and equality tests, defined as in the standard library. |
| `assume name: T;` | Add an axiom. The verifier reports any declaration that depends on it. |
| `primitive Quot;` | Load the kernel's quotient type, constructor and eliminators after declaring `Eq`. Import `std:quot` to use them with `Quot.sound` and `funext`. |
| `(implicit A: Type, x: A)` | Mark inferred and explicit parameters in the same list. |
| `f(x, y)` | Apply a function. Use `explicit f(A, x, y)` to supply the implicit arguments yourself. |
| `let x: T => v; body` | Name a value inside a term. The body sees the value. See [Local definitions and `match`](#local-definitions-and-match). |
| `have h: P => proof; body` | Name a proof inside a term. The body sees only the statement. |
| `match x { \| zero => a \| succ(k) => b }` | Match a value against patterns inside a term. |
| `fn(x, y) => term` | Write an anonymous function. Parameters can carry types, as in `fn(x: A) => x`. |
| `given(x: A) -> B` | Write a dependent function type. Use `A -> B` when the result type needs no name for the argument. |
| `(term: T)` | Give an expression an expected type. |
| `a = b` | Abbreviate `Eq(a, b)`. |
| `levels(u, v)` | Declare universe parameters after a declaration name. |
| `Prop`, `Type`, `Type[u]`, `Sort[max(u, v + 1)]` | Write universe expressions. `Type` abbreviates `Type[0]`. |
| `_` | Leave an argument for the elaborator or a proof step to fill. |
| `// comment` or `/* comment */` | Write a line comment or a nestable block comment. |

Earlier `.kxp` files need to be migrated to this grammar. The `.klx` build language continues to use its own grammar.

## Definitions by equations

A `define` or `claim` can list equations instead of a single body. Each equation starts with `|`, gives one pattern per argument, and ends with `=>` and the value for that case. A `;` ends the last equation.

```kxp
import "std:collections";

define plus: Nat -> Nat -> Nat
    | m, zero => m
    | m, succ(n) => Nat.succ(plus(m, n));

define times: Nat -> Nat -> Nat
    | zero, n => Nat.zero
    | succ(m), n => plus(times(m, n), n);

define isTwo: Nat -> Bool
    | succ(succ(zero)) => Bool.true
    | _ => Bool.false;

claim two_times_two: times(Nat.two, Nat.two) = plus(Nat.two, Nat.two) { reflexive; }
claim two_is_two: isTwo(Nat.two) = Bool.true { reflexive; }
```

**Patterns.** A pattern is `_`, a variable, or a constructor applied to patterns. Constructors are written unqualified (`succ(n)`, `nil`) or qualified (`Nat.succ(n)`). A bare name is a constructor when the argument's type has a constructor with that name, and a variable otherwise. Constructor patterns list the constructor's fields only, without its parameters: `cons(head, tail)` for `List.cons(A, head, tail)`. Patterns nest, as in `succ(succ(zero))`, and a variable may appear only once per equation.

**Arguments.** The equations match the first explicit arguments of the declared type, one column per pattern. Parameters written before `:` are fixed: they are in scope in every equation and are not matched.

```kxp
import "std:collections";

define len levels(u)(implicit A: Type[u]): List(A) -> Nat
    | nil => Nat.zero
    | cons(head, tail) => Nat.succ(len(tail));

define mapList levels(u, v)(implicit A: Type[u], implicit B: Type[v], f: A -> B): List(A) -> List(B)
    | nil => List.nil(B)
    | cons(x, xs) => List.cons(B, f(x), mapList(f, xs));
```

**Order and coverage.** The first equation that matches wins, so a later equation may use `_` for what the earlier ones left. The elaborator reports a case that no equation covers (`none matches Nat.succ here`) and an equation that can never be reached (`this equation is never used`).

**Structural recursion.** A definition can call itself on a structurally smaller argument. Each recursive call must pass, at one argument position, a variable bound by a recursive field of the constructor matched there, such as `n` in `succ(n)` or `tail` in `cons(head, tail)`, and must pass the arguments before that position unchanged. Arguments after it may change: `times` above recurses on its first argument while keeping `n`. The elaborator picks the first argument position that satisfies every call. Recursion through a nested pattern (`succ(succ(n)) => f(n)`) or on a value that is not a field is rejected. For such definitions, use `WellFounded.fix` and `WellFounded.measure` from [`std:wellfounded`](/docs/verification/stdlib/wellfounded.md).

**Proofs by equations.** In a `claim`, the equations are a proof by cases, and a recursive call is the induction hypothesis:

```kxp
import "std:arith";

claim zero_plus: given(n: Nat) -> add(Nat.zero, n) = n
    | zero => Eq.refl(Nat.zero)
    | succ(k) => congr_succ(zero_plus(k));
```

**What it compiles to.** The equations become an ordinary term before elaboration, and the elaborator and the kernel check that term as usual. Matching on an argument becomes a call of its type's recursor, `I.rec(fn(fields, hypotheses) => …, x)`, with the motive inferred from the expected type. In the recursive split, the arguments after the recursion argument are bound inside each case, so each induction hypothesis is a function of them, and a recursive call becomes that hypothesis applied to its later arguments. `plus` above compiles to:

```text
fn(m, x) => Nat.rec(m, fn(n, ih_n) => Nat.succ(ih_n), x)
```

Because the result is built from recursors, a definition by equations computes by ι-reduction, so `reflexive` proves `plus(Nat.two, Nat.one) = Nat.succ(Nat.two)`. Its equations hold definitionally on constructors. Equations on indexed families (such as `Fin(n)` or vectors) may need the motive written by hand when a case changes an index.

## Local definitions and `match`

`let` and `have` name an intermediate value inside a term. The type is optional, and a proof block can replace `=> value;`. The body extends as far as possible, as the body of `fn` does.

```kxp
import "std:arith";
import "std:logic";

define four: Nat => let two: Nat => Nat.succ(Nat.succ(Nat.zero)); add(two, two);

claim swap(P: Prop, Q: Prop, p: P, q: Q): Q ∧ P =>
    have hq: Q => q;
    have hp: P { conclude p; }
    And.intro(Q, P, hq, hp);
```

**`let` is transparent.** The body is checked with the name unfolding to its value, so `let z => Nat.zero; (Eq.refl(n) : add(n, z) = n)` is accepted. The elaborated term substitutes the value for the name, and the kernel checks the result.

**`have` is opaque.** The body sees only the statement, as with a lemma, and the term is `(fn(h: P) => body)(proof)`. Use `have` for proofs and `let` for data that the body computes with.

**`match`.** A `match` lists one or more values and then cases with the same patterns as [definitions by equations](#definitions-by-equations). The first matching case wins, and the elaborator reports missing cases and cases that are never used.

```kxp
import "std:bool";

define pred(n: Nat): Nat => match n {
    | zero => Nat.zero
    | succ(k) => k
};

define both(a: Bool, b: Bool): Bool => match a, b {
    | true, true => Bool.true
    | _, _ => Bool.false
};

claim and_swap(P: Prop, Q: Prop, h: P ∧ Q): Q ∧ P => match h {
    | intro(p, q) => And.intro(Q, P, q, p)
};
```

A `match` compiles to recursor calls, so it computes by ι-reduction, and `reflexive` proves `pred(3) = 2`. The motive comes from the expected type with the matched value abstracted, so each case is checked against the type refined by its constructor: in `match n { | zero => … | succ(k) => … }` against `add(n, 0) = n`, the second case must prove `add(succ(k), 0) = succ(k)`. A matched value that is not a variable is abstracted where it appears as written, and the pattern variables that name it whole are bound with `let`. Hypotheses that mention a matched variable are not generalized, as with `split`. A `match` does not recurse by itself. Inside a definition by equations, a recursive call in a case is structural recursion as usual.

## Structures, classes, and notation

**Structures.** `structure` declares a family with one constructor, `S.mk`, whose fields are written as `name: Type;`, and one transparent projection per field. A later field may mention earlier ones, and its projection's type refers to them through their projections. Without `: T`, a structure lives in `Type[max(u, …)]` of its universe parameters, or `Type` without any.

```kxp
import "std:naturals";

structure Point(A: Type) { x: A; y: A; }
structure Sized { size: Nat; positive: Nat.Lt(Nat.zero, size); }

define corner: Point(Nat) => Point.mk(Nat, Nat.zero, Nat.one);
claim corner_y: Point.y(corner) = Nat.one { reflexive; }
claim sized(s: Sized): Nat.Lt(Nat.zero, Sized.size(s)) => Sized.positive(s);
```

The constructor takes the structure's parameters explicitly, as other constructors do (`Point.mk(Nat, …)`). The projections take them implicitly: `Point.x(p)`.

**Classes and instances.** `class` declares a structure whose projections take the structure as an `instance` parameter. An `instance` declaration is a definition whose type is a class application. Instance search fills an `instance` parameter as soon as its type is known:

1. by a local hypothesis of that type, innermost first, such as `instance r: CommRing(A)` in the statement;
2. by a declared instance, latest first, whose conclusion unifies with it. The instance's own `instance` parameters are solved the same way, so `CommRing.toAdd` turns any `CommRing(A)` into `Add(A)`.

```kxp
import "std:naturals";

class Monoid levels(u)(A: Type[u]) {
    op: A -> A -> A;
    unit: A;
    unit_op: given(a: A) -> op(unit, a) = a;
}

instance Nat.addMonoid': Monoid(Nat) => Monoid.mk(Nat, add, Nat.zero, zero_add);

claim generic(A: Type, instance m: Monoid(A), a: A): Monoid.op(Monoid.unit, a) = a => Monoid.unit_op(a);
claim on_nat(n: Nat): Monoid.op(Monoid.unit, n) = n => Monoid.unit_op(n);
```

`explicit Monoid.op(A, m)` supplies the class argument by hand.

**Errors.** A missing instance reports `no instance of Add(Bool)`. An instance whose type stays unknown at the end of a declaration reports `cannot choose an instance`. An `instance` declaration whose type is not a class application is rejected.

## Notation

The parser turns operators into ordinary applications, so they elaborate, unify, and rewrite like any other call:

| Written | Means | Class or definition |
| --- | --- | --- |
| `a + b`, `a - b`, `a * b`, `-a` | `Add.add(a, b)`, `Sub.sub(a, b)`, `Mul.mul(a, b)`, `Neg.neg(a)` | `Add`, `Sub`, `Mul`, `Neg` in [`std:classes`](/docs/verification/stdlib/classes.md) |
| `0`, `1`, `2`, … | `Zero.zero`, `One.one`, `OfNat.ofNat(n)` | `Zero`, `One`, `OfNat` |
| `a ≤ b`, `a < b` (`<=`) | `LE.le(a, b)`, `LT.lt(a, b)` | `LE`, `LT` |
| `a ≥ b`, `a > b` (`>=`) | `LE.le(b, a)`, `LT.lt(b, a)` | `LE`, `LT` |
| `a = b`, `a ≠ b` (`!=`) | `Eq(a, b)`, `Not(a = b)` | `std:eq`, `std:logic` |
| `P ∧ Q` (`/\`), `P ∨ Q` (`\/`) | `And(P, Q)`, `Or(P, Q)` | `std:logic` |
| `¬P`, `P ↔ Q` (`<->`) | `Not(P)`, `Iff(P, Q)` | `std:logic` |

Precedence, from loosest to tightest: `->`; `↔`; `∨`; `∧`; `¬`; the comparisons `=`, `≠`, `≤`, `<`, `≥`, `>`; `+` and `-`; `*`; unary `-`; application. `+`, `-`, and `*` associate to the left, `∧` and `∨` to the right, and comparisons and `↔` do not chain. So `P ∧ Q -> P` is `(P ∧ Q) -> P`, and `-a * b` is `(-a) * b`.

```kxp
import "std:int_ring";

claim le_chain(a: Nat, b: Nat, c: Nat, h1: a ≤ b, h2: b <= c): a ≤ c => Nat.le_trans(h1, h2);
claim swapped(P: Prop, Q: Prop, h: P ∧ Q): Q ∧ P => And.symm(h);
claim not_zero(n: Nat): Nat.succ(n) ≠ 0 => Nat.succ_ne_zero(n);
claim integers: (2 : Int) * 3 - 7 = -1 { reflexive; }
claim order: (1 : Int) ≤ 2 { reflexive; }
```

`a ≤ b` on `Nat` unfolds to `Nat.Le(a, b)` through the instance `Nat.instLE`, so lemmas stated with `Nat.Le` prove statements written with `≤`, and the other way around. The same holds for `Int.Le` and `Rat.Le`.

**Numerals.** With the classes of `std:classes` loaded, `0` is `Zero.zero`, `1` is `One.one`, and any other numeral `n` is `OfNat.ofNat(n)` with `n` a natural number literal. For `Nat`, the instance is the identity, so `3` is the literal `3`. Without the classes, a numeral is that literal directly, so `import "std:arith";` is enough for `add(2, 3) = 5`. A literal is stored in binary and is definitionally `Nat.succ(Nat.succ(Nat.succ(Nat.zero)))`, so `split`, `match`, and recursors see its constructors. Operations marked `@[accelerate]` compute on literals in binary (see [natural number literals](/docs/verification/native-proof-kernel.md#natural-number-literals)), so `decide` proves `(1000 : Nat) * 1000 = 1000000`. Numerals go up to 2¹²⁸ − 1. A numeral whose type nothing determines defaults to `Nat`, as in Lean, so `2 + 3 = 5` is a statement about naturals and `reflexive` proves it. Write `(2 : Int)` for another type. The statement of a declaration is resolved before its body, so the defaults are fixed before proof steps run.

**Display.** Goals and errors print the same notation: `Nat.succ(Nat.succ(Nat.zero))` and `OfNat.ofNat(Nat, _, 2)` print as `2`, `Add.add(Int, _, a, b)` as `a + b`, and `Not(a = b)` as `a ≠ b`, with parentheses only where precedence needs them:

```text
  a : Int
  b : Int
  P : Prop
  ⊢ (a + b) * -a = 2 * b - 1 ∧ ¬P ∧ a ≤ b
```

`a ≥ b` and `a > b` print as `b ≤ a` and `b < a`, which is what they mean.

### Custom operator notation

You can also declare custom infix and prefix operators with configurable precedence (`1`–`100`) and associativity, and export them across `.kxp` imports:

```kxp
infixl 65 "⊕" => add;
infixr 70 "^" => Nat.pow;
infix  50 "∣" => Nat.dvd;
prefix 75 "~" => bitnot;
notation  "∘" => compose;     // defaults to infixl 65
```

- `infixl <prec> "<op>" => <target>;`: left-associative binary operator (`a op b op c` → `(a op b) op c`).
- `infixr <prec> "<op>" => <target>;`: right-associative binary operator (`a op b op c` → `a op (b op c)`).
- `infix <prec> "<op>" => <target>;`: non-associative binary operator (e.g. relations at precedence `50`).
- `prefix <prec> "<op>" => <target>;`: unary prefix operator.
- `notation "<op>" => <target>;`: shorthand for `infixl 65`.

Built-in precedences sit on the same `1`–`100` scale (`↔`: 20, `∨`: 30, `∧`: 35, `¬`: 40, comparisons `=`/`≠`/`≤`/`<`/`≥`/`>`: 50, `+`/`-`: 65, `*`: 70, unary `-`: 75), so custom operators interleave cleanly with existing expressions. Notations declared in an imported `.kxp` file are automatically available to the importing module.

## Automation

**`decide`** proves a proposition that a computation settles. It is Lean's `decide`: instance search finds a `Decidable(goal)` from [`std:decidable`](/docs/verification/stdlib/decidable.md), and the proof is `Decidable.of_decide_eq_true(Eq.refl(Bool.true))`, which the kernel checks by evaluating the instance's Boolean. It covers equations and comparisons of natural numbers and booleans (`≤`, `<`, `=`, `≠`), `Int` and `Rat` comparisons, and `∧`, `∨`, `¬`, `True`, `False` built from them.

```kxp
import "std:decidable";
import "std:classes";

claim small: 2 + 3 = 5 ∧ ¬(4 = 5) ∧ (3 : Nat) ≤ 7 { decide; }
```

When it fails, `decide` says why: there is no instance (`no instance of Decidable(P)`), the proposition is false (`… is false: its decision procedure evaluates to false`), or the computation is stuck on a variable or an opaque `claim`.

**`simp`** rewrites the goal with every lemma marked `@[simp]`, any local equality hypotheses (`h: a = b` in context), and the rules listed in brackets, as many times as they apply, and then tries reflexivity (`Eq.refl`), `True.intro`, or `recall` (even when no `@[simp]` lemmas are in scope). It uses the machinery of `simplify`, so each rule must be an equation whose left side has a fixed outer symbol. Mark lemmas with `@[simp]` on the line before `claim`:

**`search;`** (or **`suggest;`**) searches local hypotheses and all public checked lemmas/theorems in scope for one whose conclusion unifies with the current goal without leaving open subgoals, and applies it automatically.

```kxp
import "std:lists";
import "std:classes";

claim lengths(xs: List(Nat)): List.length(List.append(xs, List.nil(Nat))) = add(List.length(xs), 0) { simp; }
claim ring_units(A: Type, instance r: CommRing(A), a: A, b: A): (a + 0) * 1 + -(-b) = a + b { simp; }
claim with_hypothesis(m: Nat, n: Nat, h: m = Nat.zero): add(n, m) = n { simp [h]; }
```

The standard library marks the identities that simplify: `n + 0 = n`, `0 + n = n`, `n * 1 = n`, `n * 0 = 0`, `n - n = 0`, `xs ++ [] = xs`, `length(xs ++ ys)`, `reverse(reverse(xs)) = xs`, the Boolean unit and absorption laws, `¬¬b = b`, and the `CommRing` laws `a + 0`, `a * 1`, `a * 0`, `-(-a)`, `a - a`. Commutativity and associativity are not marked: they would rewrite forever. `simp [reverse h]` uses an equation from right to left.

**`split n generalizing a, h`** turns the goal into `given(a, h) -> goal` before the induction, so the induction hypothesis holds for every `a`, not only the one in the context. A case that names all its fields and hypotheses gets `a` and `h` back under the same names; otherwise the case starts with `given(a, h) -> …` and `take` introduces them.

```kxp
import "std:arith";

claim comm(m: Nat): given(n: Nat) -> add(m, n) = add(n, m) {
    take n;
    split m generalizing n {
        case zero { conclude zero_add(n); }
        case succ(k, ih) { rewrite succ_add(k, n), ih(n); }
    }
}
```

**`cases h`** is case analysis on a hypothesis, such as `h: Or(P, Q)`, `h: And(P, Q)`, or `h: Exists(A, P)`. It is the same step as `split`, under the name that reads naturally for hypotheses:

```kxp
import "std:logic";

claim swap(P: Prop, Q: Prop, h: P ∨ Q): Q ∨ P {
    cases h {
        case left(p) { conclude Or.inr(p); }
        case right(q) { conclude Or.inl(q); }
    }
}
```

**`ring`** proves an equation that holds in every commutative ring: both sides are equal polynomials once products are expanded, like terms are collected, and `x` cancels `-x`. It works on any type with a `CommRing` instance—such as `Int` (`Int.commRing`), `Rat.Value` (`Rat.Value.commRing` in `std:rat_value`), and `Real.Value` (`Real.Value.commRing` in `std:real_value`)—and on `Nat`. It needs [`std:ring`](/docs/verification/stdlib/ring.md).

```kxp
import "std:ring";

claim cube(a: Int, b: Int): (a + b) * (a + b) * (a + b) = a * a * a + 3 * (a * a * b) + 3 * (a * b * b) + b * b * b { ring; }
claim difference(A: Type, instance r: CommRing(A), x: A, y: A): (x + y) * (x - y) = x * x - y * y { ring; }
claim square(n: Nat): (n + 1) * (n + 1) = n * n + 2 * n + 1 { ring; }
```

`ring` works by reflection, as Lean's and Coq's `ring` do. The elaborator reads each side as a `Ring.Expr` over a list of atoms: the subterms that are not `+`, `*`, `-`, negation, or a numeral, such as variables or `f(x)`. The proof is `Ring.sound(Ring.lookup(atoms), e₁, e₂, Eq.refl(_))`. `Ring.sound` is proved once in the library, so the kernel only evaluates `Ring.normalize` on both sides and compares the results. A `Nat` goal is proved in `Int`, through `Int.ofNat`, and brought back with `Ring.nat_eq`. Subtraction on `Nat` truncates, so it is an atom there. When the sides differ, the error lists the atoms `ring` found:

```text
arith.kxp:3:58: error: `ring` could not prove the equation: the two sides are different polynomials in the atoms a, b
```

**`omega`** proves linear inequalities and equalities over **`Nat`** and **`Int`** from the hypotheses in the context. The goal can be `a ≤ b`, `a < b`, `a = b`, or `False`. Hypotheses of the forms `a ≤ b`, `a < b`, and `a = b` on `Nat` or `Int` are used. Terms are sums of numerals times monomials, so `2 * x + y * z` is linear in the monomials `x` and `y * z`. It needs [`std:ring`](/docs/verification/stdlib/ring.md) (and [`std:int_ring`](/docs/verification/stdlib/integers.md) for `Int`).

```kxp
import "std:ring";

claim bound(x: Nat, y: Nat, h1: x + y ≤ 10, h2: 3 ≤ x): y ≤ 7 { omega; }
claim strict(a: Nat, b: Nat, h: a = b + 3): b < a { omega; }
claim impossible(a: Nat, h: a + 2 ≤ 1): False { omega; }
claim int_bound(a: Int, b: Int, c: Int, h1: Int.Le(a, b), h2: Int.Le(b, c)): Int.Le(a, Int.add(c, Int.one)) { omega; }
claim int_contra(a: Int, b: Int, h1: Int.Lt(a, b), h2: Int.Le(b, a)): False { omega; }
```

`omega` searches for a certificate: nonnegative multipliers `λᵢ` such that the sum of `λᵢ · (highᵢ - lowᵢ)` over the hypotheses accounts for the goal, with a nonnegative slack left over (a nonnegative integer constant for `Int`, or a nonnegative polynomial for `Nat`). The proof adds the scaled hypotheses with `Nat.add_le_add` / `Nat.mul_le_mul_left` (or `Int.add_le_add` / `Int.mul_nonneg_le_mul_left` for `Int`), proves the rearrangement with `ring`, and cancels common terms with `Nat.le_of_add_le_add_right` (or `Int.le_of_add_le_add_right`). An equation `a = b` is proved as `a ≤ b` and `b ≤ a`; `False` is proved by deriving `n + 1 ≤ 0` (`Nat`) or `1 ≤ 0` (`Int`). The kernel checks the resulting term, not the search.

## What the elaborator infers

- **Implicit arguments.** The elaborator infers `implicit` parameters by pattern unification. It checks inferred terms and uses their types to solve universe constraints, such as the universe of `Eq` in `Eq.refl(n)`.
- **Recursor motives.** When the expected type is known, the elaborator abstracts it over the indices and the value being eliminated. This makes `Eq.rec(Eq.refl(a), h)` work for `h: a = b` without an explicit motive. The `split` step uses the same inference. A function-valued recursive field yields an induction hypothesis that takes the same arguments as the field.
- **Expected types first.** When an application is checked against a known type, the elaborator unifies the function's result type with it before elaborating the arguments, as Lean does. Implicit parameters that only the result determines are therefore known inside the arguments, so `Iff.intro(fn(h) => Or.symm(h), fn(h) => Or.symm(h))` and nested `Or.elim(h, fn(p) => Or.inr(p), …)` need no annotations. When the result type is an applied metavariable (a motive, as in `Eq.subst`) or does not unify, the arguments are elaborated first instead.
- **Implicit lambdas.** When a term is checked against `given(implicit x: A) -> B`, the elaborator can introduce the implicit parameter automatically.
- **Lazy unfolding.** Unification first compares the arguments of applications with the same head. If that fails, it rolls back the assignments made in that attempt and unfolds definitions as needed. The same rollback is used when a tactic tries a candidate hypothesis, constructor, or rewrite occurrence. Inferred motives and diagnostics can display folded calls such as `add(0, n)`.

## Errors

Errors point to a source location and show the expected and inferred types when a type check fails.

```text
arith.kxp:4:17: error: unknown identifier `missing`
    4 | claim t: Nat => missing;
      |                 ^^^^^^^
```

An incomplete proof block reports `unsolved goals` and shows the context and target of each goal. Omitting `conclude h;` from the `step` example leaves the goal `⊢ a = b`. Declarations rejected by the kernel, such as a data family with a non-positive constructor, include the kernel's reason.

`kollyx prove` reports every error of a file, not only the first. After a syntax error, parsing resumes at the next line that starts a declaration; after a rejected declaration, its statement stands in for it, so later declarations are still checked. See [`kollyx prove`](/docs/cli/commands/prove.md#errors) for an example. The library API offers both: `check_source` and `Session::check` stop at the first error, and `Session::check_all` returns the declarations that passed and every error.

## Current limits

- Unification solves higher-order patterns, where metavariables are applied to distinct bound variables. Other arguments may need to be written explicitly.
- `rewrite` works on the goal. `split` keeps the surrounding context and does not generalize hypotheses that depend on the variable being eliminated.
- Pattern matching works in definitions by equations, with structural recursion, and in `match` terms, without recursion of their own. Recursion through nested patterns and well-founded recursion by equations are outside the current grammar. A `match` does not generalize hypotheses that depend on the matched value.
- A `let` value is copied wherever the body uses the name, so a large value used many times enlarges the checked term.
- Structures have no `extends` and no anonymous constructor syntax. Classes have no default fields, instance priorities, or outParams, and notation is fixed to the operators above (no user-defined notation).
- The kernel supports direct and strictly positive function-valued recursive fields. Nested and mutual inductive families remain outside the current grammar.
- The elaborator infers universe arguments at use sites.
- `ring` does not use hypotheses and has no exponents: write `x * x` for `x²`. It handles commutative rings and `Nat`, not fields, so it does not cancel division.
- `omega` works on `Nat` and `Int`, and uses the hypotheses that are comparisons or equalities, without case splits on `∨` or `¬`. Its search tries multipliers from 0 to 4 on at most 8 hypotheses, and it does not round: a goal that needs integer reasoning beyond a linear combination, such as `x < 5` from `2 * x + 3 * y ≤ 12` and `1 ≤ y`, is out of reach. Split such a goal with `have` steps.
