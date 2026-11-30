-- Lean 4 counterpart of `bench_vs_lean.rs`: the same terms, timing kernel checking (`addDecl`) only.
-- Run with `lean crates/klx-kernel/examples/bench_vs_lean.lean` (Lean 4 from elan).
import Lean
open Lean Elab Command

set_option Elab.async false

axiom BP : Prop
axiom bp : BP

/-- `id BP (id BP (… bp))`, nested `n` times. -/
def nestedApps (n : Nat) : Expr := Id.run do
  let mut e := mkConst ``bp
  for _ in [0:n] do
    e := mkApp2 (mkConst ``id [levelZero]) (mkConst ``BP) e
  return e

/-- `λ (_ : BP) … (_ : BP), #0` and its type `BP → … → BP → BP`. -/
def nestedLams (n : Nat) : Expr × Expr := Id.run do
  let mut v := mkBVar 0
  let mut t := mkConst ``BP
  for _ in [0:n] do
    v := mkLambda `x .default (mkConst ``BP) v
    t := mkForall `x .default (mkConst ``BP) t
  return (v, t)

/-- Time `addDecl` only: the term is built beforehand, so this is kernel checking. -/
def timeKernel (name : Name) (type value : Expr) : CommandElabM Float := do
  let decl := Declaration.thmDecl { name, levelParams := [], type, value }
  let t0 ← IO.monoNanosNow
  liftCoreM <| addDecl decl
  let t1 ← IO.monoNanosNow
  return (t1 - t0).toFloat / 1e6

elab "#bench_kernel " n:num : command => do
  let n := n.getNat
  let apps ← timeKernel (Name.mkSimple s!"apps{n}") (mkConst ``BP) (nestedApps n)
  let (v, t) := nestedLams n
  let lams ← timeKernel (Name.mkSimple s!"lams{n}") t v
  logInfo m!"LEAN depth={n} apps={apps} ms lambdas={lams} ms"

#bench_kernel 800
#bench_kernel 1600
#bench_kernel 3200
#bench_kernel 6400
