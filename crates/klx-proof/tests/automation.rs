use klx_proof::check_source;

const PRELUDE: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data Or(P: Prop, Q: Prop): Prop { left(p: P): Or(P, Q); right(q: Q): Or(P, Q); }
data Nat { zero: Nat; succ(n: Nat): Nat; }
define add(m: Nat, n: Nat): Nat => Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);
claim congr_succ(implicit a: Nat, implicit b: Nat, h: a = b): Nat.succ(a) = Nat.succ(b) => Eq.rec(Eq.refl(Nat.succ(a)), h);
@[simp]
claim add_zero(n: Nat): add(n, Nat.zero) = n => Eq.refl(n);
@[simp]
claim zero_add: given(n: Nat) -> add(Nat.zero, n) = n
    | zero => Eq.refl(Nat.zero)
    | succ(k) => congr_succ(zero_add(k));
claim succ_add: given(m: Nat, n: Nat) -> add(Nat.succ(m), n) = Nat.succ(add(m, n))
    | m, zero => Eq.refl(Nat.succ(m))
    | m, succ(k) => congr_succ(succ_add(m, k));
"#;

fn check(body: &str) -> Result<(), String> {
    let source = format!("{PRELUDE}{body}");
    check_source(&source)
        .map(|_| ())
        .map_err(|e| e.render(&source, "a.kxp"))
}

#[test]
fn simp_rewrites_with_marked_lemmas_and_listed_rules() {
    check("claim s(n: Nat): add(Nat.zero, add(n, Nat.zero)) = n { simp; }").unwrap();
    check("claim s(m: Nat, n: Nat, h: m = Nat.zero): add(n, m) = n { simp [h]; }").unwrap();
}

#[test]
fn split_generalizing_quantifies_the_hypothesis() {
    check(
        r#"
claim comm(m: Nat): given(n: Nat) -> add(m, n) = add(n, m) {
    take n;
    split m generalizing n {
        case zero { conclude zero_add(n); }
        case succ(k, ih) { rewrite succ_add(k, n), ih(n); }
    }
}
"#,
    )
    .unwrap();
}

#[test]
fn cases_eliminates_a_hypothesis() {
    check(
        r#"
claim swap(P: Prop, Q: Prop, h: Or(P, Q)): Or(Q, P) {
    cases h {
        case left(p) { conclude Or.right(Q, P, p); }
        case right(q) { conclude Or.left(Q, P, q); }
    }
}
"#,
    )
    .unwrap();
}

#[test]
fn reports_misuse() {
    for (body, expected) in [
        (
            "@[fast]\nclaim t: Nat.zero = Nat.zero => Eq.refl(Nat.zero);",
            "unknown attribute `fast`",
        ),
        (
            "@[simp]\ndefine d: Nat => Nat.zero;",
            "`@[simp]` marks theorems",
        ),
        (
            "claim t: Nat.zero = Nat.zero { decide; }",
            "`decide` needs the `Decidable` class",
        ),
        (
            "claim t(n: Nat): n = n { split n generalizing n; }",
            "cannot be generalized",
        ),
        (
            "claim t(n: Nat): n = n { ring; }",
            "`ring` needs its library: import `std:ring`",
        ),
        (
            "claim t(n: Nat): n = n { omega; }",
            "`omega` needs `std:ring`",
        ),
    ] {
        let error = check(body).unwrap_err();
        assert!(error.contains(expected), "{body}\n{error}");
    }
}

#[test]
fn simp_closes_trivial_refl_and_true_goals() {
    check(
        "
data True: Prop { intro: True; }
claim simp_refl(n: Nat): n = n { simp; }
claim simp_true: True { simp; }
claim simp_local_eq(a: Nat, b: Nat, h: a = b): a = b { simp; }
claim rw_closes_via_recall(P: Nat -> Prop, a: Nat, b: Nat, heq: a = b, hp: P(b)): P(a) {
    rewrite heq;
    conclude hp;
}
claim search_finds_lemma(n: Nat): add(n, Nat.zero) = n { search; }
claim suggest_finds_hyp(P: Prop, h: P): P { suggest; }
",
    )
    .unwrap();
}

#[cfg(feature = "std")]
#[test]
fn ring_and_omega_work_across_rings_and_int_linear_arithmetic() {
    let dir = std::env::temp_dir().join(format!("klx-proof-tactics-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("tactics_test.kxp");
    let src = r#"
import "std:ring";
import "std:rat_value";
import "std:real_value";

// `ring` on `Nat`, `Int`, `Rat.Value`, and `Real.Value`
claim nat_ring_id(a: Nat, b: Nat): Nat.mul(Nat.add(a, b), Nat.add(a, Nat.one)) =
    Nat.add(Nat.add(Nat.mul(a, a), Nat.mul(a, b)), Nat.add(a, b)) {
    ring;
}
claim int_ring_id(x: Int, y: Int): Int.mul(Int.sub(x, y), Int.add(x, y)) =
    Int.sub(Int.mul(x, x), Int.mul(y, y)) {
    ring;
}
claim rat_ring_id(x: Rat.Value, y: Rat.Value):
    Rat.Value.mul(Rat.Value.add(x, Rat.Value.one), Rat.Value.sub(y, Rat.Value.zero)) =
    Rat.Value.add(Rat.Value.mul(x, y), y) {
    ring;
}
claim real_ring_id(x: Real.Value, y: Real.Value):
    Real.Value.add(Real.Value.mul(x, y), Real.Value.neg(Real.Value.mul(y, x))) =
    Real.Value.zero {
    ring;
}

// `omega` on `Int` linear inequalities, strict inequalities, equalities, and contradictions
claim int_omega_le(a: Int, b: Int, c: Int, h1: Int.Le(a, b), h2: Int.Le(b, c)):
    Int.Le(a, Int.add(c, Int.one)) {
    omega;
}
claim int_omega_lt(a: Int, b: Int, h1: Int.Lt(a, b)): Int.Lt(a, Int.add(b, Int.one)) {
    omega;
}
claim int_omega_eq(a: Int, b: Int, h1: Int.Le(a, b), h2: Int.Le(b, a)): a = b {
    omega;
}
claim int_omega_contra(a: Int, b: Int, h1: Int.Lt(a, b), h2: Int.Le(b, a)): False {
    omega;
}
"#;
    std::fs::write(&path, src).unwrap();
    let res = klx_proof::check_file(&path);
    let _ = std::fs::remove_file(&path);
    res.unwrap_or_else(|e| panic!("tactics test failed: {e}"));
}
