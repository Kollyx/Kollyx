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
fn tactics_solve_holes_and_premises_in_order() {
    let mut session = Session::new();
    session.check(ARITH).unwrap();
    let source = r#"
theorem step (a b : Nat) (h : a = b) : Nat.succ a = Nat.succ b := by
  apply congr_succ
  exact h

theorem reverse (a b : Nat) : a = b -> b = a := by intro h; exact eq_symm _; exact h

theorem compose (a b c : Nat) (h : a = b) (j : b = c) : a = c := by
  exact @eq_trans a b c _ _
  exact h
  exact j

theorem implicit_intro : {a : Nat} -> a = a := by intro; rfl

theorem positional (n : Nat) : add Nat.zero n = n := by
  induction n
  rfl
  intro k ih
  rw [ih]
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
    session.check(ARITH).unwrap();
    let source = r#"
theorem backwards (a b : Nat) (h : a = b) : Nat.succ a = Nat.succ b := by
  rw [<- h]

theorem infer_rewrite_argument (n : Nat) : Nat.succ (add n Nat.zero) = Nat.succ n := by
  rw [add_zero]

theorem select_rewrite_occurrence (m n : Nat) :
    add m (Nat.succ n) = add (add m (Nat.succ n)) Nat.zero := by
  rw [add_zero]

theorem under_binder (a b : Nat) (h : a = b) : (k : Nat) -> add a k = add b k := by
  rw [h]
  intro k
  rfl

def transport (A B : Type) (h : A = B) (b : B) : A := by
  rw [h]
  exact b

theorem nested (m n : Nat) : add m n = add m n := by
  induction m with
  | zero =>
    induction n with
    | zero => rfl
    | succ k ih => rfl
  | succ k ih => rfl

theorem indexed_induction (a b : Nat) (h : a = b) : b = a := by
  induction h with
  | refl => rfl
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
    session.check(ARITH).unwrap();
    let errors = [
        (
            "theorem bad (n : Nat) : add Nat.zero n = n := by rfl",
            "type mismatch",
        ),
        (
            "theorem bad (n : Nat) : n = n := by exact n",
            "type mismatch",
        ),
        (
            "theorem bad (n : Nat) : n = n := by apply Nat.succ",
            "type mismatch",
        ),
        (
            "theorem bad (n : Nat) : n = n := by rw [n]",
            "expected a proof of equality",
        ),
        (
            "theorem bad (n : Nat) : n = n := by rw [succ_add n n]",
            "found no occurrence",
        ),
        (
            "theorem bad (n : Nat) : n = n := by induction Nat.zero",
            "requires a local variable",
        ),
        (
            "theorem bad (A : Type) (a : A) : a = a := by induction a",
            "requires an inductive type",
        ),
        (
            "theorem bad (n : Nat) : n = n := by\n  induction n with\n  | missing => rfl",
            "unknown induction case",
        ),
        (
            "theorem bad (n : Nat) : n = n := by\n  induction n with\n  | zero => rfl\n  | Nat.zero => rfl",
            "duplicate induction case",
        ),
        (
            "theorem bad (n : Nat) : n = n := by\n  induction n with\n  | zero k => rfl",
            "too many binders",
        ),
        (
            "theorem bad (n : Nat) : n = n := by rfl; rfl",
            "no goals to solve",
        ),
        (
            "theorem bad (n : Nat) : n = n := by\n  exact\n  rfl",
            "expected a term after `exact`",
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

    let source = "theorem bad (a b c : Nat) : a = c := by exact @eq_trans a b c _ _";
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

    let source = "theorem bad (n : Nat) : n = n := by\n  induction n with\n  | zero => exact _\n  | succ k ih => exact _";
    let error = session.check(source).unwrap_err();
    assert!(
        error.message.contains("unsolved goals (2)"),
        "{}",
        error.message
    );
    assert!(error.message.contains("ih : k = k"), "{}", error.message);
    assert!(
        error.message.contains("⊢ Nat.succ k = Nat.succ k"),
        "{}",
        error.message
    );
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

const TWO: &str = "(Nat.succ (Nat.succ Nat.zero))";
const THREE: &str = "(Nat.succ (Nat.succ (Nat.succ Nat.zero)))";
const ONE: &str = "(Nat.succ Nat.zero)";

/// Lazy δ: definitions stay folded during unification, so implicit arguments
/// are found under them (`add ?m ?n =?= add 2 3`) instead of comparing the
/// computed values (`5 = 5`), which would hide them.
#[test]
fn implicit_arguments_are_found_under_definitions() {
    let mut session = Session::new();
    session.check(ARITH).unwrap();
    session
        .check(&format!(
            "theorem t : add {TWO} {THREE} = add {THREE} {TWO} := add_comm _ _\n"
        ))
        .unwrap_or_else(|e| panic!("{}", e.message));
}

/// `add ?x 0 =?= add 1 1`: comparing arguments first assigns `?x := 1`, then
/// fails on `0 =?= 1`; that assignment must be undone before unfolding both
/// sides, which finds `?x := 2`.
#[test]
fn failed_argument_comparisons_are_rolled_back_before_unfolding() {
    let mut session = Session::new();
    session.check(ARITH).unwrap();
    session
        .check(&format!(
            "theorem t : add {ONE} {ONE} = add {TWO} Nat.zero := Eq.refl (add _ Nat.zero)\n"
        ))
        .unwrap_or_else(|e| panic!("{}", e.message));
    // A genuinely false equation is still rejected after unfolding.
    let error = session
        .check(&format!(
            "theorem f : add {ONE} {ONE} = add {THREE} Nat.zero := Eq.refl (add _ Nat.zero)\n"
        ))
        .unwrap_err();
    assert!(error.message.contains("type mismatch"), "{}", error.message);
}

/// Folded definitions keep messages readable: `add Nat.zero n`, not the
/// recursor it unfolds to.
#[test]
fn error_messages_show_definitions_folded() {
    let message = error_of("theorem bad (n : Nat) : add Nat.zero n = n := Eq.refl n\n");
    assert!(message.contains("add Nat.zero n"), "{message}");
    assert!(!message.contains("Nat.rec"), "{message}");
}
