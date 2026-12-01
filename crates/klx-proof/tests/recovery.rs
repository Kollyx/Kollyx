use klx_proof::Session;

const PRELUDE: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data Nat { zero: Nat; succ(n: Nat): Nat; }
"#;

fn check_all(body: &str) -> (Vec<String>, Vec<String>) {
    let source = format!("{PRELUDE}{body}");
    let (checked, errors) = Session::new().check_all(&source);
    (
        checked.into_iter().map(|c| c.name).collect(),
        errors
            .into_iter()
            .map(|e| e.render(&source, "r.kxp"))
            .collect(),
    )
}

#[test]
fn reports_every_error_and_keeps_checking() {
    let (checked, errors) = check_all(
        r#"
claim wrong: Nat.zero = Nat.succ(Nat.zero) { reflexive; }
claim syntax(n: Nat): n = { reflexive; }
claim unknown: Nat => missing;
claim fine: Nat.zero = Nat.zero { reflexive; }
"#,
    );
    assert_eq!(errors.len(), 3, "{errors:#?}");
    assert!(errors[0].contains("r.kxp:5:"), "{}", errors[0]);
    assert!(
        errors[1].contains("r.kxp:6:") && errors[1].contains("expected an expression"),
        "{}",
        errors[1]
    );
    assert!(
        errors[2].contains("unknown identifier `missing`"),
        "{}",
        errors[2]
    );
    assert!(checked.contains(&"fine".to_string()), "{checked:?}");
}

#[test]
fn a_failed_declaration_stays_usable_through_its_statement() {
    let (checked, errors) = check_all(
        r#"
claim lemma(n: Nat): n = n { }
claim later(n: Nat): n = n => lemma(n);
"#,
    );
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        errors[0].contains("unsolved goals (1)") && errors[0].contains("⊢ n = n"),
        "{}",
        errors[0]
    );
    // `later` is checked against the statement of `lemma`, so it reports no error of its own.
    assert!(checked.contains(&"later".to_string()), "{checked:?}");
}

#[test]
fn the_first_error_api_is_unchanged() {
    let error =
        klx_proof::check_source(&format!("{PRELUDE}claim a: Nat => x;\nclaim b: Nat => y;"))
            .unwrap_err();
    assert!(error.message.contains("`x`"), "{}", error.message);
}
