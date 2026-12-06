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

#[test]
fn custom_infix_prefix_and_notation_with_precedence() {
    let source = concat!(
        include_str!("../stdlib/eq.kxp"),
        r#"
data Nat {
    zero: Nat;
    succ(n: Nat): Nat;
}

define add(m: Nat, n: Nat): Nat =>
    Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);

define flip_add(m: Nat, n: Nat): Nat =>
    add(n, m);

define bump(n: Nat): Nat =>
    Nat.succ(n);

define dvd(a: Nat, b: Nat): Prop =>
    a = b;

infixl 65 "⊕" => add;
infixr 70 "^" => flip_add;
prefix 75 "~" => bump;
infix 50 "∣" => dvd;

// (~Nat.zero) ⊕ (Nat.zero ^ Nat.succ(Nat.zero)) = add(1, 1) = 2
claim test_prec: (~Nat.zero ⊕ Nat.zero ^ Nat.succ(Nat.zero)) = Nat.succ(Nat.succ(Nat.zero)) =>
    Eq.refl(Nat.succ(Nat.succ(Nat.zero)));

claim test_divides: Nat.zero ∣ Nat.zero =>
    Eq.refl(Nat.zero);
"#
    );
    let checked =
        check_source(source).unwrap_or_else(|e| panic!("{}", e.render(source, "custom.kxp")));
    assert!(checked.iter().any(|d| d.name == "test_prec"));
    assert!(checked.iter().any(|d| d.name == "test_divides"));
}

#[cfg(feature = "std")]
#[test]
fn custom_notations_propagate_across_imports() {
    let tmp = std::env::temp_dir().join(format!(
        "klx_proof_notation_import_{}_{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    std::fs::write(
        tmp.join("ops.kxp"),
        r#"
import "std:eq";

data Nat {
    zero: Nat;
    succ(n: Nat): Nat;
}

define same(a: Nat, b: Nat): Prop =>
    a = b;

pub infix 50 "∣" => same;
"#,
    )
    .unwrap();

    let main_path = tmp.join("main.kxp");
    std::fs::write(
        &main_path,
        r#"
import "./ops.kxp";

claim zero_divides_zero: Nat.zero ∣ Nat.zero =>
    Eq.refl(Nat.zero);
"#,
    )
    .unwrap();

    let checked = klx_proof::check_file(&main_path).unwrap();
    assert!(
        checked
            .declarations
            .iter()
            .any(|d| d.name == "zero_divides_zero")
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
