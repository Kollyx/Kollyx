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

#[test]
fn mutual_and_nested_inductives_elaborate_and_compute() {
    let source = format!(
        r#"{PRELUDE}
// Mutual inductive: Even and Odd
mutual {{
    data Even: Nat -> Prop {{
        zero: Even(Nat.zero);
        succ(implicit n: Nat, h: Odd(n)): Even(Nat.succ(n));
    }}
    data Odd: Nat -> Prop {{
        succ(implicit n: Nat, h: Even(n)): Odd(Nat.succ(n));
    }}
}}

claim two_even: Even(Nat.succ(Nat.succ(Nat.zero))) =>
    Even.succ(Odd.succ(Even.zero));

// Mutual inductive in Type with mutual recursor & iota reduction
mutual {{
    data Expr: Type {{
        lit(n: Nat): Expr;
        neg(e: Expr): Expr;
        fromStmt(s: Stmt): Expr;
    }}
    data Stmt: Type {{
        ret(e: Expr): Stmt;
    }}
}}

define expr_size(e: Expr): Nat =>
    Expr.rec(
        fn(n) => Nat.succ(Nat.zero),
        fn(inner, ih) => Nat.succ(ih),
        fn(s, ih) => Nat.succ(ih),
        fn(inner, ih) => ih,
        e
    );

claim size_stmt_expr: expr_size(Expr.fromStmt(Stmt.ret(Expr.lit(Nat.zero)))) = Nat.succ(Nat.succ(Nat.zero)) {{
    reflexive;
}}

// Nested inductive: Rose tree using List(Rose(A))
data List(A: Type): Type {{
    nil: List(A);
    cons(head: A, tail: List(A)): List(A);
}}

data Rose(A: Type): Type {{
    leaf(x: A): Rose(A);
    node(children: List(Rose(A))): Rose(A);
}}

define is_leaf(A: Type, r: Rose(A)): Nat =>
    Rose.rec(
        fn(x) => Nat.succ(Nat.zero),
        fn(cs) => Nat.zero,
        r
    );

claim rose_leaf_check: is_leaf(Nat, Rose.leaf(Nat, Nat.zero)) = Nat.succ(Nat.zero) {{
    reflexive;
}}

// Auto-generated `List.All` from nested inductive `Rose` allows direct structural induction on children
claim rose_children_all(P: Rose(Nat) -> Prop, cs: List(Rose(Nat)), h: List.All(Rose(Nat), P, cs)):
    List.All(Rose(Nat), P, cs) {{
    induction h {{
        case nil {{
            conclude List.All.nil(Rose(Nat), P);
        }}
        case cons(head, tail, hp, htail, ih) {{
            conclude List.All.cons(Rose(Nat), P, head, tail, hp, ih);
        }}
    }}
}}
"#
    );
    check_source(&source).unwrap_or_else(|e| panic!("{}", e.render(&source, "mutual_nested.kxp")));
}
