//! Natural number literals and `@[accelerate]` in `.kxp`.

use klx_proof::check_source;

const PRELUDE: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data Bool { false: Bool; true: Bool; }
data Nat { zero: Nat; succ(n: Nat): Nat; }
@[accelerate]
define add(m: Nat, n: Nat): Nat => Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);
@[accelerate]
define mul(m: Nat, n: Nat): Nat => Nat.rec(Nat.zero, fn(k, ih) => add(ih, m), n);
define slow_mul(m: Nat, n: Nat): Nat => Nat.rec(Nat.zero, fn(k, ih) => add(ih, m), n);
"#;

fn check(body: &str) -> Result<(), String> {
    let source = format!("{PRELUDE}{body}");
    check_source(&source)
        .map(|_| ())
        .map_err(|e| e.render(&source, "literals.kxp"))
}

#[test]
fn numerals_are_literals_equal_to_their_unary_form() {
    check(
        r#"
claim three: 3 = Nat.succ(Nat.succ(Nat.succ(Nat.zero))) { reflexive; }
claim zero: 0 = Nat.zero { reflexive; }
define pred(n: Nat): Nat => match n { | zero => 0 | succ(k) => k };
claim pred_big: pred(1000000) = 999999 { reflexive; }
claim small: add(2, 3) = 5 { reflexive; }
claim on_variable(n: Nat): add(n, 2) = Nat.succ(Nat.succ(n)) { reflexive; }
claim huge: add(340282366920938463463374607431768211454, 1) = 340282366920938463463374607431768211455 {
    reflexive;
}
"#,
    )
    .unwrap();
}

#[test]
fn accelerated_operations_compute_large_values() {
    check(
        r#"
claim million: mul(1000, 1000) = 1000000 { reflexive; }
claim big: mul(123456789, 987654321) = 121932631112635269 { reflexive; }
claim with_unary: add(Nat.succ(Nat.zero), 999) = 1000 { reflexive; }
"#,
    )
    .unwrap();
    let message = check(r#"claim wrong: mul(1000, 1000) = 1000001 { reflexive; }"#).unwrap_err();
    assert!(message.contains("error"), "{message}");
}

#[test]
fn accelerate_rejects_impostors_and_non_definitions() {
    let impostor = check(
        r#"
@[accelerate]
define twice(m: Nat, n: Nat): Nat => Nat.rec(m, fn(k, ih) => Nat.succ(Nat.succ(ih)), n);
"#,
    )
    .unwrap_err();
    assert!(impostor.contains("cannot accelerate `twice`"), "{impostor}");
    let claim = check(
        r#"
@[accelerate]
claim fact: Eq(Nat.zero, Nat.zero) => Eq.refl(Nat.zero);
"#,
    )
    .unwrap_err();
    assert!(
        claim.contains("`@[accelerate]` marks definitions"),
        "{claim}"
    );
    let unknown = check("@[fast]\ndefine f: Nat => 0;").unwrap_err();
    assert!(unknown.contains("unknown attribute `fast`"), "{unknown}");
}

#[test]
fn unaccelerated_definitions_still_compute_small_values() {
    check(r#"claim six: slow_mul(2, 3) = 6 { reflexive; }"#).unwrap();
}

#[test]
fn numbers_beyond_128_bits_are_rejected() {
    let message = check("define big: Nat => 340282366920938463463374607431768211456;").unwrap_err();
    assert!(message.contains("too large"), "{message}");
}

#[cfg(feature = "std")]
#[test]
fn accelerated_div_mod_and_succ_on_large_literals() {
    let source = r#"
import "std:naturals";

claim succ_big: Nat.succ(999999999999) = 1000000000000 { reflexive; }
claim div_big: Nat.div(1000000000000, 7) = 142857142857 { reflexive; }
claim mod_big: Nat.mod(1000000000000, 7) = 1 { reflexive; }
claim div_zero: Nat.div(1000000, 0) = 0 { reflexive; }
claim mod_zero: Nat.mod(1000000, 0) = 1000000 { reflexive; }
"#;
    let dir = std::env::temp_dir().join(format!(
        "klx_nat_div_mod_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("divmod.kxp");
    std::fs::write(&path, source).unwrap();
    klx_proof::check_file(&path).unwrap_or_else(|e| panic!("{e}"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "std")]
#[test]
fn accelerated_int_arithmetic_on_large_literals() {
    let source = r#"
import "std:integers";

claim int_add_big:
    Int.add(Int.nonneg(1000000000000), Int.negSucc(249999999999)) = Int.nonneg(750000000000)
{ reflexive; }

claim int_mul_big:
    Int.mul(Int.nonneg(1000000), Int.negSucc(999999)) = Int.negSucc(999999999999)
{ reflexive; }

claim int_div_big:
    Int.div(Int.negSucc(999999999999), Int.nonneg(7)) = Int.negSucc(142857142856)
{ reflexive; }

claim int_mod_big:
    Int.mod(Int.negSucc(999999999999), Int.nonneg(7)) = 1
{ reflexive; }

claim int_eqb_big:
    Int.eqb(Int.negSucc(999999999999), Int.negSucc(999999999999)) = Bool.true
{ reflexive; }
"#;
    let dir = std::env::temp_dir().join(format!(
        "klx_int_big_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("int_big.kxp");
    std::fs::write(&path, source).unwrap();
    klx_proof::check_file(&path).unwrap_or_else(|e| panic!("{e}"));
    let _ = std::fs::remove_dir_all(&dir);
}
