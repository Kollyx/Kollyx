use klx_proof::check_source;

const LOGIC: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data False: Prop {}
data And(P: Prop, Q: Prop): Prop { intro(left: P, right: Q): And(P, Q); }
data Or(P: Prop, Q: Prop): Prop { left(p: P): Or(P, Q); right(q: Q): Or(P, Q); }
define Not(P: Prop): Prop => P -> False;
define Iff(P: Prop, Q: Prop): Prop => And(P -> Q, Q -> P);
data Nat { zero: Nat; succ(n: Nat): Nat; }
define add(m: Nat, n: Nat): Nat => Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);
"#;

fn error_of(body: &str) -> String {
    let source = format!("{LOGIC}{body}");
    let error = check_source(&source).expect_err(body);
    error.render(&source, "notation.kxp")
}

#[test]
fn numerals_are_unary_naturals_without_the_classes() {
    let source = format!("{LOGIC}claim five: add(2, 3) = 5 {{ reflexive; }}\n");
    check_source(&source).unwrap_or_else(|e| panic!("{}", e.render(&source, "n.kxp")));
}

#[test]
fn connectives_parse_with_their_precedence() {
    let source = format!(
        r"{LOGIC}
claim and_or(P: Prop, Q: Prop, R: Prop, h: P ∧ Q ∨ R): Or(And(P, Q), R) => h;
claim right_assoc(P: Prop, Q: Prop, R: Prop, h: P /\ Q /\ R): And(P, And(Q, R)) => h;
claim ascii(P: Prop, Q: Prop, h: P \/ Q <-> Q): Iff(Or(P, Q), Q) => h;
claim not_eq(n: Nat, h: n != Nat.zero): Not(n = Nat.zero) => h;
claim implication(P: Prop, Q: Prop, h: P ∧ Q -> P): And(P, Q) -> P => h;
"
    );
    check_source(&source).unwrap_or_else(|e| panic!("{}", e.render(&source, "n.kxp")));
}

#[test]
fn goals_print_numerals_and_operators() {
    let message = error_of(
        "claim g(P: Prop, Q: Prop, n: Nat): And(Not(P), Or(Q, Not(n = 3))) { reflexive; }",
    );
    assert!(message.contains("⊢ ¬P ∧ (Q ∨ n ≠ 3)"), "{message}");
    let message = error_of("claim g(P: Prop, Q: Prop): Iff(And(P, Q), Not(Not(P))) { reflexive; }");
    assert!(message.contains("⊢ P ∧ Q ↔ ¬¬P"), "{message}");
    let message = error_of(
        "claim g(n: Nat): add(n, Nat.succ(Nat.succ(Nat.zero))) = Nat.succ(n) { reflexive; }",
    );
    assert!(message.contains("⊢ add(n, 2) = Nat.succ(n)"), "{message}");
}

#[test]
fn numerals_need_nat_or_the_classes() {
    let source = "data Unit { unit: Unit; }\ndefine bad: Unit => 3;";
    let error = check_source(source).unwrap_err();
    assert!(
        error
            .render(source, "n.kxp")
            .contains("numerals need `Nat`")
    );
}
