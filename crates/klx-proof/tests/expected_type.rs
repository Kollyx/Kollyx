use klx_proof::check_source;

/// Implicit parameters that only the result type determines, as `P` and `Q`
/// in `intro`. Lambdas passed as arguments have no annotations, so they can
/// only be checked once the expected type has been propagated.
const CONNECTIVES: &str = r#"
data False: Prop {}
data And(P: Prop, Q: Prop): Prop { intro(left: P, right: Q): And(P, Q); }
data Or(P: Prop, Q: Prop): Prop { left(p: P): Or(P, Q); right(q: Q): Or(P, Q); }
define Iff(P: Prop, Q: Prop): Prop => And(P -> Q, Q -> P);
claim Iff.intro(implicit P: Prop, implicit Q: Prop, mp: P -> Q, mpr: Q -> P): Iff(P, Q) =>
    And.intro(P -> Q, Q -> P, mp, mpr);
claim Or.inl(implicit P: Prop, implicit Q: Prop, h: P): Or(P, Q) => Or.left(P, Q, h);
claim Or.inr(implicit P: Prop, implicit Q: Prop, h: Q): Or(P, Q) => Or.right(P, Q, h);
claim Or.elim(implicit P: Prop, implicit Q: Prop, implicit R: Prop, h: Or(P, Q), l: P -> R, r: Q -> R): R =>
    Or.rec(l, r, h);
"#;

#[test]
fn propagates_the_expected_type_into_unannotated_lambda_arguments() {
    let source = format!(
        r#"{CONNECTIVES}
claim or_comm(P: Prop, Q: Prop): Iff(Or(P, Q), Or(Q, P)) =>
    Iff.intro(
        fn(h) => Or.elim(h, fn(p) => Or.inr(p), fn(q) => Or.inl(q)),
        fn(h) => Or.elim(h, fn(q) => Or.inr(q), fn(p) => Or.inl(p)));
claim or_assoc(P: Prop, Q: Prop, R: Prop, h: Or(Or(P, Q), R)): Or(P, Or(Q, R)) =>
    Or.elim(h, fn(pq) => Or.elim(pq, fn(p) => Or.inl(p), fn(q) => Or.inr(Or.inl(q))),
        fn(r) => Or.inr(Or.inr(r)));
"#
    );
    let checked =
        check_source(&source).unwrap_or_else(|e| panic!("{}", e.render(&source, "expected.kxp")));
    assert!(checked.iter().all(|d| d.axioms.is_empty()));
}

#[test]
fn reports_argument_errors_after_propagating_the_expected_type() {
    let source = format!(
        r#"{CONNECTIVES}
claim bad(P: Prop, Q: Prop): Iff(Or(P, Q), Or(Q, P)) =>
    Iff.intro(fn(h) => h, fn(h) => h);
"#
    );
    let err = check_source(&source).unwrap_err();
    assert!(
        err.render(&source, "bad.kxp").contains("type mismatch"),
        "{}",
        err.render(&source, "bad.kxp")
    );
}
