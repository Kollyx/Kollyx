//! The Phase 2 milestone: arithmetic and commutativity of addition written
//! in the `.kxp` proof language, elaborated and re-checked by the kernel.

use klx_proof::{DeclKind, Session, check_source};

// Exercise the source-only API as well as the file-based CLI integration test.
const ARITH: &str = concat!(
    include_str!("../stdlib/nat.kxp"),
    "\n",
    include_str!("../stdlib/eq.kxp"),
);

fn arithmetic_source() -> String {
    let mut source = ARITH.to_owned();
    for module in [
        include_str!("../stdlib/arith.kxp"),
        include_str!("../examples/arith.kxp"),
    ] {
        for line in module.lines().filter(|line| !line.starts_with("import ")) {
            source.push_str(line);
            source.push('\n');
        }
    }
    source
}

#[test]
fn checks_commutativity_of_addition_written_in_kxp() {
    let src = arithmetic_source();
    let checked = check_source(&src).unwrap_or_else(|e| panic!("{}", e.render(&src, "arith.kxp")));
    let names: Vec<&str> = checked.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Nat",
            "Eq",
            "add",
            "add_zero",
            "congr_succ",
            "eq_symm",
            "eq_trans",
            "zero_add",
            "succ_add",
            "add_comm"
        ]
    );
    let nat = &checked[0];
    assert_eq!(nat.kind, DeclKind::Inductive);
    assert_eq!(nat.declared, ["Nat", "Nat.zero", "Nat.succ", "Nat.rec"]);
    // Every theorem is proved from the definitions alone.
    for c in &checked {
        assert!(
            c.axioms.is_empty(),
            "`{}` depends on {:?}",
            c.name,
            c.axioms
        );
    }
}

#[test]
fn checks_dependent_signatures_calls_and_universe_parameters() {
    let src = r#"
data Nat { zero: Nat; }
assume value: Nat;
/* One /* nested */ comment. */
define id levels(u)(implicit A: Sort[u], x: A): A => x;
define identity: given(A: Type) -> A -> A => fn(A: Type, x: A) => x;
define value_copy: Nat => identity(Nat)(value);
define zero_copy: Nat => explicit id(Nat)((Nat.zero: Nat));
define raised levels(u, v)(A: Sort[max(u, imax(v, u + 1))], x: A): A => x;
"#;
    let checked = check_source(src).unwrap_or_else(|e| panic!("{}", e.render(src, "syntax.kxp")));
    assert_eq!(checked.len(), 7);
    assert_eq!(checked[4].axioms, ["value"]);
    assert!(checked[5].axioms.is_empty());
}

#[test]
fn reports_missing_delimiters_and_legacy_declarations() {
    for (src, expected) in [
        (
            "data Nat { zero: Nat }",
            "expected `;` after the constructor",
        ),
        (
            "define f(a: Type b: Type): Type => a;",
            "expected `,` or `)` after a parameter",
        ),
        (
            "claim bad: Prop { reflexive }",
            "expected `;` after `reflexive`",
        ),
        (
            "claim bad: Prop { reflexive;",
            "expected `}` to close the proof",
        ),
        (
            "theorem bad : Prop := by rfl",
            "expected a declaration (`data`, `inductive`, `structure`, `class`, `define`, `instance`, `claim`, `assume`, or `primitive`)",
        ),
        (
            "primitive Quot",
            "expected `;` after the primitive",
        ),
        (
            "define bad: Sort[u => Prop;",
            "expected `]` after the universe level",
        ),
    ] {
        let error = check_source(src).expect_err(src);
        assert!(
            error.message.contains(expected),
            "{}",
            error.render(src, "syntax.kxp")
        );
    }
}

fn error_of(extra: &str) -> String {
    let src = format!("{}\n{extra}", arithmetic_source());
    let error = check_source(&src).expect_err("expected an error");
    error.render(&src, "test.kxp")
}

#[test]
fn simplifies_until_no_rule_applies() {
    let mut session = Session::new();
    session.check(&arithmetic_source()).unwrap();
    let source = r#"
claim nested_zero(n: Nat): add(Nat.zero, add(Nat.zero, add(n, Nat.zero))) = n {
    simplify add_zero, zero_add;
}
claim under_binder(n: Nat): given(k: Nat) -> add(Nat.zero, n) = n {
    simplify zero_add(n);
    take k;
    reflexive;
}
claim after_simplifying(n: Nat, P: Prop, h: given(k: Nat) -> add(Nat.zero, k) = k -> P): P {
    simplify zero_add;
    conclude h(n, zero_add(n));
}
"#;
    let checked = session
        .check(source)
        .unwrap_or_else(|error| panic!("{}", error.render(source, "simplify.kxp")));
    assert!(checked.iter().all(|claim| claim.axioms.is_empty()));
}

#[test]
fn skips_unchanged_matches_and_rules_with_unresolved_premises() {
    let mut session = Session::new();
    session.check(&arithmetic_source()).unwrap();
    let source = r#"
assume choose(a: Nat, b: Nat): Nat;
assume collapse(a: Nat, b: Nat): choose(a, b) = choose(a, a);
assume P: Prop;
assume guarded(n: Nat, witness: P): add(Nat.zero, n) = n;
claim stutter(a: Nat, b: Nat):
    add(choose(a, a), choose(a, b)) = add(choose(a, a), choose(a, a)) {
    simplify collapse;
}
claim no_premise(n: Nat): add(Nat.zero, n) = n {
    simplify guarded, zero_add;
}
claim supplied(n: Nat, witness: P): add(Nat.zero, n) = n {
    simplify guarded(n, witness);
}
"#;
    let checked = session
        .check(source)
        .unwrap_or_else(|error| panic!("{}", error.render(source, "simplify.kxp")));
    assert!(checked[5].axioms.is_empty());
    assert!(checked[6].axioms.iter().any(|name| name == "guarded"));
}

#[test]
fn reports_cycles_bounded_growth_and_invalid_rules() {
    for (source, expected) in [
        (
            "claim cycle(a: Nat, b: Nat, h: a = b): a = Nat.zero { simplify h, reverse h; }",
            "`simplify` found a rewrite cycle",
        ),
        (
            "assume grow(n: Nat): Nat.succ(n) = Nat.succ(Nat.succ(n));\n\
             claim unbounded(n: Nat): Nat.succ(n) = n { simplify grow; }",
            "`simplify` exceeded its limit",
        ),
        (
            "claim invalid(n: Nat): n = n { simplify Nat.zero; }",
            "expected a proof of equality",
        ),
        (
            "claim invalid(n: Nat): n = n { simplify reverse zero_add; }",
            "needs a fixed outer symbol",
        ),
    ] {
        let message = error_of(source);
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn tactics_solve_holes_and_premises_in_order() {
    let mut session = Session::new();
    session.check(&arithmetic_source()).unwrap();
    let source = r#"
claim step(a: Nat, b: Nat, h: a = b): Nat.succ(a) = Nat.succ(b) {
    use congr_succ;
    conclude h;
}

claim symmetry(a: Nat, b: Nat): a = b -> b = a {
    take h; conclude eq_symm(_); conclude h;
}

claim compose(a: Nat, b: Nat, c: Nat, h: a = b, j: b = c): a = c {
    conclude explicit eq_trans(a, b, c, _, _);
    conclude h;
    conclude j;
}

claim implicit_intro: given(implicit a: Nat) -> a = a { take; reflexive; }

claim positional(n: Nat): add(Nat.zero, n) = n {
    split n;
    reflexive;
    take k, ih;
    rewrite ih;
}
"#;
    let checked = session
        .check(source)
        .unwrap_or_else(|e| panic!("{}", e.render(source, "tactics.kxp")));
    assert_eq!(checked.len(), 5);
    assert!(checked.iter().all(|c| c.axioms.is_empty()));
}

#[test]
fn rewrites_in_either_direction_and_under_binders() {
    let mut session = Session::new();
    session.check(&arithmetic_source()).unwrap();
    let source = r#"
claim backwards(a: Nat, b: Nat, h: a = b): Nat.succ(a) = Nat.succ(b) {
    rewrite reverse h;
}

claim infer_rewrite_argument(n: Nat): Nat.succ(add(n, Nat.zero)) = Nat.succ(n) {
    rewrite add_zero;
}

claim select_rewrite_occurrence(m: Nat, n: Nat):
    add(m, Nat.succ(n)) = add(add(m, Nat.succ(n)), Nat.zero) {
    rewrite add_zero;
}

claim under_binder(a: Nat, b: Nat, h: a = b): given(k: Nat) -> add(a, k) = add(b, k) {
    rewrite h;
    take k;
    reflexive;
}

define transport(A: Type, B: Type, h: A = B, b: B): A => proof {
    rewrite h;
    conclude b;
};

claim nested(m: Nat, n: Nat): add(m, n) = add(m, n) {
    split m {
        case zero {
            split n {
                case zero { reflexive; }
                case succ(k, ih) { reflexive; }
            }
        }
        case succ(k, ih) { reflexive; }
    }
}

claim indexed_induction(a: Nat, b: Nat, h: a = b): b = a {
    split h { case refl { reflexive; } }
}
"#;
    let checked = session
        .check(source)
        .unwrap_or_else(|e| panic!("{}", e.render(source, "tactics.kxp")));
    assert_eq!(checked.len(), 7);
    assert!(checked.iter().all(|c| c.axioms.is_empty()));
}

#[test]
fn tactics_report_failures_and_pending_goal_contexts() {
    let mut session = Session::new();
    session.check(&arithmetic_source()).unwrap();
    let errors = [
        (
            "claim bad(n: Nat): add(Nat.zero, n) = n { reflexive; }",
            "type mismatch",
        ),
        ("claim bad(n: Nat): n = n { conclude n; }", "type mismatch"),
        (
            "claim bad(n: Nat): n = n { use Nat.succ; }",
            "type mismatch",
        ),
        (
            "claim bad(n: Nat): n = n { rewrite n; }",
            "expected a proof of equality",
        ),
        (
            "claim bad(n: Nat): n = n { rewrite succ_add(n, n); }",
            "found no occurrence",
        ),
        (
            "claim bad(n: Nat): n = n { split Nat.zero; }",
            "requires a local variable",
        ),
        (
            "claim bad(A: Type, a: A): a = a { split a; }",
            "requires an inductive type",
        ),
        (
            "claim bad(n: Nat): n = n { split n { case missing { reflexive; } } }",
            "unknown induction case",
        ),
        (
            "claim bad(n: Nat): n = n { split n { case zero { reflexive; } case Nat.zero { reflexive; } } }",
            "duplicate induction case",
        ),
        (
            "claim bad(n: Nat): n = n { split n { case zero(k) { reflexive; } } }",
            "too many binders",
        ),
        (
            "claim bad(n: Nat): n = n { reflexive; reflexive; }",
            "no goals to solve",
        ),
        (
            "claim bad(n: Nat): n = n { conclude; reflexive; }",
            "expected an expression",
        ),
    ];
    for (source, expected) in errors {
        let error = session.check(source).expect_err(source);
        assert!(
            error.message.contains(expected),
            "{}",
            error.render(source, "tactics.kxp")
        );
        assert!(session.kernel().declaration("bad").is_none());
    }

    let source =
        "claim bad(a: Nat, b: Nat, c: Nat): a = c { conclude explicit eq_trans(a, b, c, _, _); }";
    let error = session.check(source).unwrap_err();
    assert!(
        error.message.contains("unsolved goals (2)"),
        "{}",
        error.message
    );
    assert!(error.message.contains("b : Nat"), "{}", error.message);
    assert!(
        error
            .message
            .contains("goal 1\n  a : Nat\n  b : Nat\n  c : Nat\n  ⊢ a = b"),
        "{}",
        error.message
    );
    assert!(error.message.contains("⊢ b = c"), "{}", error.message);

    let source = "claim bad(n: Nat): n = n { split n { case zero { conclude _; } case succ(k, ih) { conclude _; } } }";
    let error = session.check(source).unwrap_err();
    assert!(
        error.message.contains("unsolved goals (2)"),
        "{}",
        error.message
    );
    assert!(error.message.contains("ih : k = k"), "{}", error.message);
    assert!(
        error.message.contains("⊢ Nat.succ(k) = Nat.succ(k)"),
        "{}",
        error.message
    );
}

#[test]
fn reports_wrong_proofs_with_location_and_types() {
    // The step forgets the final symmetry: `succ k + m` ends up on the wrong side.
    let message = error_of(
        "claim bad_comm(m: Nat, n: Nat): add(m, n) = add(n, m) =>\n  Nat.rec(eq_symm(zero_add(m)), fn(k, ih) => eq_trans(congr_succ(ih), succ_add(k, m)), n);\n",
    );
    assert!(message.contains("type mismatch"), "{message}");
    assert!(message.contains("test.kxp:"), "{message}");

    // `0 + n = n` is not true by computation alone.
    let message = error_of("claim bad(n: Nat): add(Nat.zero, n) = n => Eq.refl(n);\n");
    assert!(message.contains("type mismatch"), "{message}");
}

#[test]
fn reports_elaboration_errors_clearly() {
    let message = error_of("claim t: Nat => missing;\n");
    assert!(
        message.contains("unknown identifier `missing`"),
        "{message}"
    );
    let message = error_of("define x: Nat => Nat.succ(Nat.zero, Nat.zero);\n");
    assert!(message.contains("too many arguments"), "{message}");
    let message = error_of("claim t(n: Nat): n = n => Nat.rec(Eq.refl(Nat.zero), n);\n");
    assert!(message.contains("takes 2 case(s)"), "{message}");
    let message = error_of("define add: Nat => Nat.zero;\n");
    assert!(message.contains("already declared"), "{message}");
    let message = check_source("define x: Sort[v] => Prop;").unwrap_err();
    assert!(
        message.message.contains("unknown universe `v`"),
        "{}",
        message.message
    );
    let message = check_source("claim t: Nat =>").unwrap_err();
    assert!(
        message.message.contains("expected an expression"),
        "{}",
        message.message
    );
}

/// The kernel has the last word: inductive declarations it rejects are
/// reported as such, and a session keeps what was checked before an error.
#[test]
fn kernel_rejections_are_reported_and_sessions_accumulate() {
    let message = error_of("data Bad { mk(f: Bad -> Nat): Bad; }\n");
    assert!(message.contains("kernel rejected `Bad`"), "{message}");
    assert!(message.contains("strict positivity"), "{message}");

    let mut session = Session::new();
    session.check(&arithmetic_source()).unwrap();
    let more = session
        .check(&format!(
            "claim two_plus_three: add({TWO}, {THREE}) = add({THREE}, {TWO}) => add_comm({TWO}, {THREE});"
        ))
        .unwrap();
    assert_eq!(more[0].name, "two_plus_three");
    assert!(session.kernel().declaration("add_comm").is_some());
}

const TWO: &str = "Nat.succ(Nat.succ(Nat.zero))";
const THREE: &str = "Nat.succ(Nat.succ(Nat.succ(Nat.zero)))";
const ONE: &str = "Nat.succ(Nat.zero)";

/// Lazy δ: definitions stay folded during unification, so implicit arguments
/// are found under them (`add(?m, ?n) =?= add(2, 3)`) instead of comparing the
/// computed values (`5 = 5`), which would hide them.
#[test]
fn implicit_arguments_are_found_under_definitions() {
    let mut session = Session::new();
    session.check(&arithmetic_source()).unwrap();
    session
        .check(&format!(
            "claim t: add({TWO}, {THREE}) = add({THREE}, {TWO}) => add_comm(_, _);"
        ))
        .unwrap_or_else(|e| panic!("{}", e.message));
}

/// `add(?x, 0) =?= add(1, 1)`: comparing arguments first assigns `?x := 1`, then
/// fails on `0 =?= 1`; that assignment must be undone before unfolding both
/// sides, which finds `?x := 2`.
#[test]
fn failed_argument_comparisons_are_rolled_back_before_unfolding() {
    let mut session = Session::new();
    session.check(&arithmetic_source()).unwrap();
    session
        .check(&format!(
            "claim t: add({ONE}, {ONE}) = add({TWO}, Nat.zero) => Eq.refl(add(_, Nat.zero));"
        ))
        .unwrap_or_else(|e| panic!("{}", e.message));
    // A genuinely false equation is still rejected after unfolding.
    let error = session
        .check(&format!(
            "claim f: add({ONE}, {ONE}) = add({THREE}, Nat.zero) => Eq.refl(add(_, Nat.zero));"
        ))
        .unwrap_err();
    assert!(error.message.contains("type mismatch"), "{}", error.message);
}

/// Folded definitions keep messages readable: `add(Nat.zero, n)`, not the
/// recursor it unfolds to.
#[test]
fn error_messages_show_definitions_folded() {
    let message = error_of("claim bad(n: Nat): add(Nat.zero, n) = n => Eq.refl(n);\n");
    assert!(message.contains("add(0, n)"), "{message}");
    assert!(!message.contains("Nat.rec"), "{message}");
}
