use klx_proof::Session;

fn session() -> Session {
    let mut session = Session::new();
    session.check(include_str!("../stdlib/eq.kxp")).unwrap();
    let (_, logic) = include_str!("../stdlib/logic.kxp")
        .split_once('\n')
        .unwrap();
    session.check(logic).unwrap();
    session
}

#[test]
fn equality_chains_check_each_link_and_queue_holes_in_order() {
    let source = r#"
define Same(A: Type, a: A, b: A): Prop => a = b;
claim compose(A: Type, a: A, b: A, c: A, d: A, ab: a = b, bc: b = c, cd: c = d):
    Same(A, a, d) {
    chain {
        to b => ab;
        to c { recall; }
        to d => _;
    }
    recall;
}
claim one_step(A: Type, a: A): a = a { chain { to a { reflexive; } } }
"#;
    let checked = session()
        .check(source)
        .unwrap_or_else(|e| panic!("{}", e.render(source, "chain.kxp")));
    assert!(checked.iter().all(|d| d.axioms.is_empty()));
}

#[test]
fn choose_rolls_back_incomplete_proofs_and_assignments_shared_with_other_goals() {
    let source = r#"
data Bit { off: Bit; on: Bit; }
data Mark: Bit -> Prop { yes: Mark(Bit.on); }
data Pick: Prop { intro(value: Bit, evidence: Mark(value)): Pick; }
assume abandoned: True;
claim pair(P: Prop, h: P): And(True, P) {
    choose { construct; conclude abandoned; } or { construct; conclude True.intro; recall; }
}
claim witness: Pick {
    construct;
    choose { conclude Bit.off; recall; } or { conclude Bit.on; }
    construct;
}
"#;
    let checked = session()
        .check(source)
        .unwrap_or_else(|e| panic!("{}", e.render(source, "choose.kxp")));
    assert!(
        checked[checked.len() - 2..]
            .iter()
            .all(|d| d.axioms.is_empty())
    );
}

#[test]
fn contradict_eliminates_false_into_propositions_and_data() {
    let source = r#"
define Impossible: Prop => False;
claim direct(P: Prop, h: Impossible): P { contradict; }
define from_conflict levels(u)(A: Sort[u], P: Prop, Q: Prop,
    p: P, wrong: Not(Q), notP: Not(P)): A => proof { contradict; };
"#;
    let checked = session()
        .check(source)
        .unwrap_or_else(|e| panic!("{}", e.render(source, "contradict.kxp")));
    assert!(checked.iter().all(|d| d.axioms.is_empty()));
}

#[test]
fn reports_invalid_chains_and_failed_search() {
    let mut session = session();
    for (source, expected) in [
        (
            "claim bad: True { chain {} }",
            "needs at least one `to` step",
        ),
        (
            "claim bad: True { chain { to True => True.intro; } }",
            "expected an equality goal",
        ),
        (
            "claim bad(A: Type, a: A, b: A): a = b { chain { to a { reflexive; } } }",
            "ends at the wrong term",
        ),
        (
            "claim bad(A: Type, a: A, b: A, h: b = a): a = b { chain { to b => h; } }",
            "type mismatch",
        ),
        ("claim bad: True { choose { construct; } }", "expected `or`"),
        (
            "claim bad(P: Prop): P { choose { recall; } or { conclude _; } }",
            "branch 2: unsolved goals (1)",
        ),
        (
            "claim bad(P: Prop, Q: Prop, h: P, k: Not(Q)): False { contradict; }",
            "found no `False` hypothesis or contradictory pair",
        ),
    ] {
        let error = session.check(source).expect_err(source);
        assert!(
            error.message.contains(expected),
            "{}",
            error.render(source, "reasoning.kxp")
        );
        assert!(session.kernel().declaration("bad").is_none());
    }
}
