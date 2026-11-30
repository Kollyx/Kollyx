use klx_proof::{Session, check_source};

const LOGIC: &str = r#"
data Bool { no: Bool; yes: Bool; }
data Flag: Bool -> Bool -> Prop {
    off(mark: Bool): Flag(mark, Bool.no);
    on: Flag(Bool.yes, Bool.yes);
}
data Both(A: Prop, B: Prop): Prop {
    pair(left: A, right: B): Both(A, B);
}
data Empty: Prop {}
define Alias(P: Prop): Prop => P;
"#;

#[test]
fn builds_local_proofs_and_focuses_on_each_constructor_argument() {
    let source = format!(
        r#"{LOGIC}
claim pair(A: Prop, B: Prop, left: A, right: B): Both(A, B) {{
    derive first: Alias(A) {{ reshape A; recall; }}
    derive second: B => _;
    focus {{ recall; }}
    construct;
    focus {{ conclude first; }}
    focus {{ conclude second; }}
}}
claim indexed: Flag(Bool.yes, Bool.yes) {{ construct; }}
claim capture(A: Prop, outer: A): A {{
    derive outer: A => outer;
    recall;
}}
"#,
    );
    let checked =
        check_source(&source).unwrap_or_else(|e| panic!("{}", e.render(&source, "local.kxp")));
    let claims = &checked[checked.len() - 3..];
    assert!(claims.iter().all(|claim| claim.axioms.is_empty()));
}

#[test]
fn intermediate_proofs_track_axioms_when_used() {
    let checked = check_source(
        r#"
assume P: Prop;
assume witness: P;
claim uses: P { derive intermediate: P => witness; recall; }
"#,
    )
    .unwrap();
    assert_eq!(checked[2].axioms, ["P", "witness"]);
}

#[test]
fn rejects_incorrect_local_proofs_and_unfinished_focus() {
    let mut session = Session::new();
    session.check(LOGIC).unwrap();
    for (source, expected) in [
        (
            "claim bad(A: Prop): A { recall; }",
            "no hypothesis matching",
        ),
        (
            "claim bad(A: Prop): A { construct; }",
            "expected an inductive goal",
        ),
        ("claim bad: Empty { construct; }", "no constructor matching"),
        (
            "claim bad(A: Prop, B: Prop, h: A): B { reshape A; recall; }",
            "type mismatch",
        ),
        (
            "claim bad(A: Prop): A { reshape Bool.no; }",
            "expected a type",
        ),
        (
            "claim bad(A: Prop): A { derive h: A => h; recall; }",
            "unknown identifier `h`",
        ),
        (
            "claim bad(A: Prop): A { derive h: A {} recall; }",
            "unsolved goals (1)",
        ),
        (
            "claim bad(A: Prop): Both(A, A) { construct; focus {} recall; }",
            "unsolved goals (1)",
        ),
        (
            "claim bad(A: Prop, h: A): Both(A, A) { construct; focus { recall; recall; } }",
            "no goals to solve",
        ),
    ] {
        let error = session.check(source).expect_err(source);
        assert!(
            error.message.contains(expected),
            "{}",
            error.render(source, "local.kxp")
        );
        assert!(session.kernel().declaration("bad").is_none());
    }
}

#[test]
fn infers_universe_levels_hidden_inside_max_and_imax() {
    // `f = g` for functions lives in `Sort[imax(u, v)]`: passing it to a lemma
    // with fresh universe levels needs `imax(?a, ?b) =?= imax(u, v)`.
    let source = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
claim Eq.trans levels(u)(implicit A: Sort[u], implicit x: A, implicit y: A, implicit z: A, h: x = y, k: y = z):
    x = z => Eq.rec(h, k);
claim congrArg levels(u, v)(implicit A: Sort[u], implicit B: Sort[v], implicit a: A, implicit b: A,
    f: A -> B, h: a = b): f(a) = f(b) => Eq.rec(Eq.refl(f(a)), h);
claim congrFun levels(u, v)(implicit A: Sort[u], implicit B: Sort[v], implicit f: A -> B, implicit g: A -> B,
    h: f = g, a: A): f(a) = g(a) => Eq.rec(Eq.refl(f(a)), h);
claim congr levels(u, v)(implicit A: Sort[u], implicit B: Sort[v], implicit f: A -> B, implicit g: A -> B,
    implicit a: A, implicit b: A, hf: f = g, hab: a = b): f(a) = g(b) =>
    Eq.trans(congrFun(hf, a), congrArg(g, hab));
"#;
    let checked =
        check_source(source).unwrap_or_else(|e| panic!("{}", e.render(source, "congr.kxp")));
    assert_eq!(checked.last().unwrap().name, "congr");
}
