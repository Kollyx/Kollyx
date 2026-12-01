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
