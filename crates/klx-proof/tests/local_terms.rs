//! `let`, `have`, and `match` inside terms.

use klx_proof::check_source;

const PRELUDE: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data Bool { false: Bool; true: Bool; }
data Nat { zero: Nat; succ(n: Nat): Nat; }
data List(A: Type) { nil: List(A); cons(head: A, tail: List(A)): List(A); }
data And(a: Prop, b: Prop): Prop { intro(left: a, right: b): And(a, b); }
define add: Nat -> Nat -> Nat
    | m, zero => m
    | m, succ(n) => Nat.succ(add(m, n));
"#;

fn check(body: &str) -> Result<(), String> {
    let source = format!("{PRELUDE}{body}");
    check_source(&source)
        .map(|_| ())
        .map_err(|e| e.render(&source, "local.kxp"))
}

fn error(body: &str) -> String {
    check(body).expect_err("expected an error")
}

#[test]
fn let_is_transparent_to_the_body_and_the_kernel() {
    check(
        r#"
define two: Nat => let one: Nat => Nat.succ(Nat.zero); Nat.succ(one);
claim two_is: two = Nat.succ(Nat.succ(Nat.zero)) { reflexive; }
claim by_value(n: Nat): Eq(add(n, Nat.zero), n) =>
    let z => Nat.zero;
    let h: Eq(add(n, z), n) => Eq.refl(n);
    h;
claim in_steps: Nat.succ(Nat.zero) = Nat.succ(Nat.zero) =>
    let x => Nat.zero;
    proof { reflexive; };
"#,
    )
    .unwrap();
}

#[test]
fn have_hides_the_value() {
    check(
        r#"
claim both(P: Prop, Q: Prop, p: P, q: Q): And(Q, P) =>
    have hq: Q => q;
    have hp: P { conclude p; }
    And.intro(Q, P, hq, hp);
"#,
    )
    .unwrap();
    let message = error(
        r#"
claim opaque: Nat.zero = Nat.zero =>
    have z: Nat => Nat.zero;
    (Eq.refl(z) : Nat.zero = Nat.zero);
"#,
    );
    assert!(message.contains("type mismatch"), "{message}");
}

#[test]
fn match_on_variables_and_expressions() {
    check(
        r#"
define pred(n: Nat): Nat => match n { | zero => Nat.zero | succ(k) => k };
claim pred_three: pred(Nat.succ(Nat.succ(Nat.succ(Nat.zero)))) = Nat.succ(Nat.succ(Nat.zero)) {
    reflexive;
}
define isZero(n: Nat): Bool => match add(n, Nat.zero) { | zero => Bool.true | _ => Bool.false };
claim yes: isZero(Nat.zero) = Bool.true { reflexive; }
claim no: isZero(Nat.succ(Nat.zero)) = Bool.false { reflexive; }
define both(a: Bool, b: Bool): Bool => match a, b {
    | true, true => Bool.true
    | _, _ => Bool.false
};
claim tt: both(Bool.true, Bool.true) = Bool.true { reflexive; }
claim tf: both(Bool.true, Bool.false) = Bool.false { reflexive; }
define headOr(implicit A: Type, d: A, xs: List(A)): A => match xs {
    | nil => d
    | cons(x, _) => x
};
claim head_is: headOr(Nat.zero, List.cons(Nat, Nat.succ(Nat.zero), List.nil(Nat))) = Nat.succ(Nat.zero) {
    reflexive;
}
define depth(n: Nat): Nat => match n { | succ(succ(m)) => m | other => other };
claim nested: depth(Nat.succ(Nat.succ(Nat.zero))) = Nat.zero { reflexive; }
claim rest: depth(Nat.succ(Nat.zero)) = Nat.succ(Nat.zero) { reflexive; }
"#,
    )
    .unwrap();
}

#[test]
fn match_refines_the_expected_type() {
    check(
        r#"
claim cases_on(n: Nat): Eq(add(n, Nat.zero), n) => match n {
    | zero => Eq.refl(Nat.zero)
    | succ(k) => Eq.refl(Nat.succ(k))
};
"#,
    )
    .unwrap();
}

#[test]
fn match_inside_equations_proofs_and_recursion() {
    check(
        r#"
claim swap(P: Prop, Q: Prop, h: And(P, Q)): And(Q, P) => match h {
    | intro(p, q) => And.intro(Q, P, q, p)
};
define half: Nat -> Nat
    | zero => Nat.zero
    | succ(n) => match n { | zero => Nat.zero | succ(_) => Nat.succ(half(n)) };
claim half_four: half(Nat.succ(Nat.succ(Nat.succ(Nat.succ(Nat.zero))))) = Nat.succ(Nat.succ(Nat.succ(Nat.zero))) {
    reflexive;
}
"#,
    )
    .unwrap();
}

#[test]
fn match_reports_missing_redundant_and_misshaped_cases() {
    let missing = error(r#"define f(n: Nat): Nat => match n { | zero => Nat.zero };"#);
    assert!(
        missing.contains("the cases do not cover every case: none matches `Nat.succ`"),
        "{missing}"
    );
    let redundant =
        error(r#"define f(n: Nat): Nat => match n { | _ => Nat.zero | zero => Nat.zero };"#);
    assert!(redundant.contains("this case is never used"), "{redundant}");
    let arity = error(r#"define f(n: Nat): Nat => match n { | zero, zero => Nat.zero | _ => n };"#);
    assert!(arity.contains("the `match` has 1 value(s)"), "{arity}");
    let empty = error(r#"define f(n: Nat): Nat => match n { };"#);
    assert!(empty.contains("expected `|`"), "{empty}");
}

#[test]
fn local_names_shadow_and_are_scoped() {
    check(
        r#"
define shadow(n: Nat): Nat => let n => Nat.succ(n); let n => Nat.succ(n); n;
claim shadow_two: shadow(Nat.zero) = Nat.succ(Nat.succ(Nat.zero)) { reflexive; }
define inner(n: Nat): Nat => match n { | zero => let k => Nat.zero; k | succ(k) => k };
"#,
    )
    .unwrap();
    let message =
        error(r#"define out(n: Nat): Nat => Nat.succ(let k => n; k) ; define bad: Nat => k;"#);
    assert!(message.contains("unknown identifier `k`"), "{message}");
}

#[test]
fn nested_match_patterns_and_nested_missing_witness() {
    check(
        r#"
define two_or_more(xs: List(Nat)): Nat =>
    match xs {
        | nil => Nat.zero
        | cons(x, nil) => x
        | cons(x, cons(y, rest)) => y
    };
claim check_two: two_or_more(List.cons(Nat, Nat.zero, List.cons(Nat, Nat.succ(Nat.zero), List.nil(Nat)))) = Nat.succ(Nat.zero) {
    reflexive;
}
"#,
    )
    .unwrap();

    let missing_nested = error(
        r#"
define bad(xs: List(Nat)): Nat =>
    match xs {
        | nil => Nat.zero
        | cons(x, cons(y, rest)) => y
    };
"#,
    );
    assert!(
        missing_nested.contains("List.cons(_, List.nil)"),
        "{missing_nested}"
    );
}
