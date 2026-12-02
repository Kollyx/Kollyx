# `std:linalg` — Linear algebra

Vectors and matrices with dimensions in their types, the usual operations, and vector spaces.

```kxp
import "std:linalg";
```

| | |
| --- | --- |
| **Source** | [`stdlib/linalg.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/linalg.kxp) |
| **Depends on** | [`std:algebra`](/docs/verification/stdlib/algebra.md), [`std:collections`](/docs/verification/stdlib/collections.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Representation

```kxp
define Vector levels(u)(A: Type[u], n: Nat): Type[u] => Array(A, n);
define Matrix levels(u)(A: Type[u], rows: Nat, cols: Nat): Type[u] => Fin(rows) -> Fin(cols) -> A;
```

A vector of length `n` is an [`Array`](/docs/verification/stdlib/collections.md) (a function on `Fin(n)`), and a matrix is a function of a row index and a column index. The dimensions are part of the type, so adding vectors of different lengths or multiplying matrices whose inner dimensions differ is rejected by the type checker.

The scalar operations are not fixed: every operation takes the `zero`, `plus`, and `times` of the scalar type explicitly, so the same definitions work over `Nat`, `Int`, `Rat`, or any ring.

## Vectors

| Name | Meaning |
| --- | --- |
| `Vector.add(plus, a, b)` | Componentwise sum. |
| `Vector.scale(times, r, v)` | Multiply every component by the scalar `r`. The scalar type may differ from the component type. |
| `Vector.dot(zero, plus, times, a, b)` | `Σᵢ a(i) · b(i)`, computed with `Fin.fold`. |
| `Vector.Equiv(a, b)` | `a(i) = b(i)` for every index `i`. |

## Matrices

| Name | Type | Meaning |
| --- | --- | --- |
| `Matrix.transpose(m)` | `Matrix(A, r, c) → Matrix(A, c, r)` | Swap rows and columns. |
| `Matrix.add(plus, a, b)` | `Matrix(A, r, c)` twice `→ Matrix(A, r, c)` | Entrywise sum. |
| `Matrix.identity(n, zero, one)` | `Matrix(A, n, n)` | `one` on the diagonal, `zero` elsewhere. |
| `Matrix.mul(zero, plus, times, a, b)` | `Matrix(A, r, k) → Matrix(A, k, c) → Matrix(A, r, c)` | Matrix product. |
| `Matrix.apply(zero, plus, times, m, v)` | `Matrix(A, r, c) → Vector(A, c) → Vector(A, r)` | Matrix-vector product. |
| `Matrix.Equiv(a, b)` | | `a(i, j) = b(i, j)` for every `i` and `j`. |

| Lemma | Statement |
| --- | --- |
| `Matrix.transpose_twice(m)` | `Matrix.Equiv(Matrix.transpose(Matrix.transpose(m)), m)`. It holds pointwise by computation (`take i, j; reflexive;`). |
| `Vector.equiv_refl`, `Vector.equiv_symm`, `Vector.equiv_trans` | `Vector.Equiv` is an equivalence relation. |
| `Matrix.equiv_refl`, `Matrix.equiv_symm`, `Matrix.equiv_trans` | `Matrix.Equiv` is an equivalence relation. |
| `Matrix.transpose_add(plus, a, b)` | `Matrix.Equiv(Matrix.transpose(Matrix.add(plus, a, b)), Matrix.add(plus, Matrix.transpose(a), Matrix.transpose(b)))`. |

Matrices are functions, so equality of two matrices with `=` would need function extensionality; use `Matrix.Equiv` and `Vector.Equiv`.

## Vector spaces

```kxp
define VectorSpace levels(u, v)(K: Type[u], V: Type[v], addK: K -> K -> K, mulK: K -> K -> K,
    zeroK: K, oneK: K, negK: K -> K, invK: K -> K, addV: V -> V -> V, zeroV: V, negV: V -> V,
    scale: K -> V -> V): Prop =>
    And(Field(K, addK, mulK, zeroK, oneK, negK, invK),
        Module(K, V, addK, mulK, zeroK, oneK, negK, addV, zeroV, negV, scale));
```

A vector space is a [`Module`](/docs/verification/stdlib/algebra.md) over a [`Field`](/docs/verification/stdlib/algebra.md), with both structures stated explicitly.

## Examples

```kxp
import "std:linalg";

define two: Nat => Nat.succ(Nat.one);
define ones: Vector(Nat, two) => fn(i) => Nat.one;
define counting: Vector(Nat, two) => fn(i) => Fin.value(i);

claim dot: Vector.dot(Nat.zero, add, Nat.mul, ones, counting) = Nat.one { reflexive; }

define I2: Matrix(Nat, two, two) => Matrix.identity(two, Nat.zero, Nat.one);

claim identity_first: Matrix.apply(Nat.zero, add, Nat.mul, I2, counting)(Fin.first(Nat.one)) = Nat.zero {
    reflexive;
}
claim identity_last: Matrix.apply(Nat.zero, add, Nat.mul, I2, counting)(Fin.last(Nat.one)) = Nat.one {
    reflexive;
}

define row: Matrix(Nat, Nat.one, two) => fn(i, j) => Nat.one;
define column: Matrix(Nat, two, Nat.one) => fn(i, j) => Fin.value(i);

claim rectangular: Matrix.mul(Nat.zero, add, Nat.mul, row, column)(Fin.first(Nat.zero), Fin.first(Nat.zero)) = Nat.one {
    reflexive;
}
```

The identity examples check each index by computation. A general statement such as `Vector.Equiv(Matrix.apply(…, Matrix.identity(…), v), v)` for every `n` needs induction over `Fin(n)` that also generalizes the bound proof, which `split` does not do yet (see the limits in the [proof language guide](/docs/verification/proof-language.md)).

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:linalg`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.LinAlg.vec_add_idx` | `claim Mathlib.LinAlg.vec_add_idx levels(u)(A: Type[u], n: Nat, plus: A -> A -> A, a: Vector(A, n), b: Vector(A, n), i: Fin(n)): Vector.add(plus, a, b)(i) = plus(a(i), b(i))` |
| `claim` | `Mathlib.LinAlg.vec_equiv_refl` | `claim Mathlib.LinAlg.vec_equiv_refl levels(u)(A: Type[u], n: Nat, a: Vector(A, n)): Vector.Equiv(a, a)` |
| `define` | `Mathlib.LinAlg.dot2` | `define Mathlib.LinAlg.dot2(a: Vector(Nat, Nat.succ(Nat.one)), b: Vector(Nat, Nat.succ(Nat.one))): Nat` |
| `define` | `Mathlib.LinAlg.BilinearForm` | `define Mathlib.LinAlg.BilinearForm levels(u)(V: Type[u], K: Type[u], f: V -> V -> K): Prop` |
| `define` | `Mathlib.LinAlg.LinearMap` | `define Mathlib.LinAlg.LinearMap levels(u, v, w)(K: Type[u], V: Type[v], W: Type[w], addV: V -> V -> V, addW: W -> W -> W, scaleV: K -> V -> V, scaleW: K -> W -> W, f: V -> W): Prop` |
| `claim` | `Mathlib.LinAlg.mat_add_idx` | `claim Mathlib.LinAlg.mat_add_idx levels(u)(A: Type[u], r: Nat, c: Nat, plus: A -> A -> A, a: Matrix(A, r, c), b: Matrix(A, r, c), i: Fin(r), j: Fin(c)): Matrix.add(plus, a, b)(i, j) = plus(a(i, j), b(i, j))` |
| `claim` | `Mathlib.LinAlg.mat_equiv_refl` | `claim Mathlib.LinAlg.mat_equiv_refl levels(u)(A: Type[u], r: Nat, c: Nat, m: Matrix(A, r, c)): Matrix.Equiv(m, m)` |
| `claim` | `Mathlib.LinAlg.transpose_twice` | `claim Mathlib.LinAlg.transpose_twice levels(u)(A: Type[u], r: Nat, c: Nat, m: Matrix(A, r, c)): Matrix.Equiv(Matrix.transpose(Matrix.transpose(m)), m)` |
| `claim` | `Mathlib.LinAlg.vec_scale_idx` | `claim Mathlib.LinAlg.vec_scale_idx levels(u, v)(R: Type[u], A: Type[v], n: Nat, times: R -> A -> A, s: R, vec: Vector(A, n), i: Fin(n)): Vector.scale(times, s, vec)(i) = times(s, vec(i))` |
| `claim` | `Mathlib.LinAlg.mat_transpose_add` | `claim Mathlib.LinAlg.mat_transpose_add levels(u)(A: Type[u], r: Nat, c: Nat, plus: A -> A -> A, a: Matrix(A, r, c), b: Matrix(A, r, c)): Matrix.Equiv(Matrix.transpose(Matrix.add(plus, a, b)), Matrix.add(plus, Matrix.transpose(a), Matrix.transpose(b)))` |
