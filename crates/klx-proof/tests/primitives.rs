use klx_proof::check_source;

const PRELUDE: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data Nat { zero: Nat; succ(n: Nat): Nat; }
"#;

#[test]
fn primitive_quot_declares_computing_quotients() {
    let source = format!(
        r#"{PRELUDE}
primitive Quot;
define Mod2: Nat -> Nat -> Prop => fn(a, b) => a = b;
define first(q: Quot(Mod2)): Nat => Quot.lift(fn(n: Nat) => n, fn(a, b, h: Mod2(a, b)) => h, q);
claim computes: first(Quot.mk(Mod2, Nat.succ(Nat.zero))) = Nat.succ(Nat.zero) {{ reflexive; }}
"#
    );
    let checked =
        check_source(&source).unwrap_or_else(|e| panic!("{}", e.render(&source, "quot.kxp")));
    let quot = checked.iter().find(|d| d.name == "Quot").unwrap();
    assert_eq!(quot.declared, ["Quot", "Quot.mk", "Quot.lift", "Quot.ind"]);
    assert!(checked.iter().all(|d| d.axioms.is_empty()));
}

#[test]
fn rejects_unknown_primitives_and_quotients_without_eq() {
    let err = check_source("primitive Reals;").unwrap_err();
    assert!(
        err.render("primitive Reals;", "p.kxp")
            .contains("unknown primitive `Reals`")
    );
    let err = check_source("primitive Quot;").unwrap_err();
    assert!(
        err.render("primitive Quot;", "p.kxp")
            .contains("kernel rejected `Quot`")
    );
    let source = "define Eq levels(u)(A: Sort[u], a: A, b: A): Type => Prop; primitive Quot;";
    let err = check_source(source).unwrap_err();
    assert!(
        err.render(source, "p.kxp")
            .contains("kernel rejected `Quot`")
    );
}

#[test]
fn functional_constructors_eliminate_with_functional_hypotheses() {
    let source = format!(
        r#"{PRELUDE}
data Acc(A: Type, r: A -> A -> Prop): A -> Prop {{
    intro(x: A, h: given(y: A) -> r(y, x) -> Acc(A, r, y)): Acc(A, r, x);
}}
claim Acc.irrefl(A: Type, r: A -> A -> Prop, x: A, h: Acc(A, r, x), rxx: r(x, x)): Eq(Nat.zero, Nat.succ(Nat.zero)) =>
    (Acc.rec(fn(z, hz, ih) => fn(rzz) => ih(z, rzz, rzz), h) : r(x, x) -> Eq(Nat.zero, Nat.succ(Nat.zero)))(rxx);
data Tree {{ leaf: Tree; node(children: Nat -> Tree): Tree; }}
define depth(t: Tree): Nat => Tree.rec(Nat.zero, fn(c, ih) => Nat.succ(ih(Nat.zero)), t);
claim two: depth(Tree.node(fn(n) => Tree.node(fn(m) => Tree.leaf))) = Nat.succ(Nat.succ(Nat.zero)) {{ reflexive; }}
"#
    );
    check_source(&source).unwrap_or_else(|e| panic!("{}", e.render(&source, "acc.kxp")));
}

#[test]
fn inline_allow_suppresses_proof_warnings() {
    let source = r#"
assume P: Prop;
assume ax: P;
claim noisy(unused_h: P): P {
    derive dead_step: P => ax;
    conclude ax;
}
@allow(PW001, PW002, PW003)
claim silenced(unused_h: P): P {
    derive dead_step: P => ax;
    conclude ax;
}
"#;
    let mut session = klx_proof::Session::new();
    session
        .check(source)
        .unwrap_or_else(|e| panic!("{}", e.render(source, "allow.kxp")));
    let codes: Vec<&str> = session.warnings().iter().map(|w| w.code).collect();
    assert_eq!(codes, vec!["PW001", "PW002", "PW003"]);
}
