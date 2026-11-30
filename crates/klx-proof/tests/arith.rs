//! The Phase 2 milestone: arithmetic and commutativity of addition written
//! in the `.kxp` proof language, elaborated and re-checked by the kernel.

use klx_proof::{DeclKind, Session, check_source};

const ARITH: &str = include_str!("../examples/arith.kxp");

#[test]
fn checks_commutativity_of_addition_written_in_kxp() {
    let checked =
        check_source(ARITH).unwrap_or_else(|e| panic!("{}", e.render(ARITH, "arith.kxp")));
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

fn error_of(extra: &str) -> String {
    let src = format!("{ARITH}\n{extra}");
    let error = check_source(&src).expect_err("expected an error");
    error.render(&src, "test.kxp")
}

#[test]
fn reports_wrong_proofs_with_location_and_types() {
    // The step forgets the final symmetry: `succ k + m` ends up on the wrong side.
    let message = error_of(
        "theorem bad_comm (m n : Nat) : add m n = add n m :=\n  Nat.rec (eq_symm (zero_add m))\n    (fun k ih => eq_trans (congr_succ ih) (succ_add k m))\n    n\n",
    );
    assert!(message.contains("type mismatch"), "{message}");
    assert!(message.contains("test.kxp:"), "{message}");

    // `0 + n = n` is not true by computation alone.
    let message = error_of("theorem bad (n : Nat) : add Nat.zero n = n := Eq.refl n\n");
    assert!(message.contains("type mismatch"), "{message}");
}

#[test]
fn reports_elaboration_errors_clearly() {
    let message = error_of("theorem t : Nat := missing\n");
    assert!(
        message.contains("unknown identifier `missing`"),
        "{message}"
    );
    let message = error_of("def x : Nat := Nat.succ Nat.zero Nat.zero\n");
    assert!(message.contains("too many arguments"), "{message}");
    let message = error_of("theorem t (n : Nat) : n = n := Nat.rec (Eq.refl Nat.zero) n\n");
    assert!(message.contains("takes 2 case(s)"), "{message}");
    let message = error_of("def add : Nat := Nat.zero\n");
    assert!(message.contains("already declared"), "{message}");
    let message = check_source("def x : Sort v := Prop").unwrap_err();
    assert!(
        message.message.contains("unknown universe `v`"),
        "{}",
        message.message
    );
    let message = check_source("theorem t : Nat :=").unwrap_err();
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
    let message = error_of("inductive Bad : Type where\n  | mk : (Bad → Nat) → Bad\n");
    assert!(message.contains("kernel rejected `Bad`"), "{message}");
    assert!(message.contains("strict positivity"), "{message}");

    let mut session = Session::new();
    session.check(ARITH).unwrap();
    let two = "(Nat.succ (Nat.succ Nat.zero))";
    let three = "(Nat.succ (Nat.succ (Nat.succ Nat.zero)))";
    let more = session
        .check(&format!(
            "theorem two_plus_three : add {two} {three} = add {three} {two} :=\n  add_comm {two} {three}\n"
        ))
        .unwrap();
    assert_eq!(more[0].name, "two_plus_three");
    assert!(session.kernel().declaration("add_comm").is_some());
}

/// Known limit: definitions are unfolded eagerly during unification, so an
/// argument cannot be recovered from a computed value (`add ?m ?n` against
/// `5`). Such arguments must be written explicitly.
#[test]
fn arguments_hidden_by_computation_must_be_explicit() {
    let mut session = Session::new();
    session.check(ARITH).unwrap();
    let two = "(Nat.succ (Nat.succ Nat.zero))";
    let three = "(Nat.succ (Nat.succ (Nat.succ Nat.zero)))";
    let error = session
        .check(&format!(
            "theorem t : add {two} {three} = add {three} {two} := add_comm _ _\n"
        ))
        .unwrap_err();
    assert!(error.message.contains("type mismatch"), "{}", error.message);
}
