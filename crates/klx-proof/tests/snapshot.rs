//! A session written as a snapshot and read back behaves as the original.

use klx_proof::{Session, check_source};

const LIBRARY: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data Bool { false: Bool; true: Bool; }
data Nat { zero: Nat; succ(n: Nat): Nat; }
@[accelerate]
define add(m: Nat, n: Nat): Nat => Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);
class Add levels(u)(A: Type[u]) { add: A -> A -> A; }
instance Nat.instAdd: Add(Nat) => Add.mk(Nat, add);
@[simp]
claim add_zero(n: Nat): Eq(add(n, Nat.zero), n) => Eq.refl(n);
assume extra: Eq(Nat.zero, Nat.zero);
claim uses_extra: Eq(Nat.zero, Nat.zero) => extra;
"#;

const CLIENT: &str = r#"
claim big: add(1000000, 2000000) = 3000000 { reflexive; }
claim notation: Add.add(2, 3) = 5 { reflexive; }
claim simplified(n: Nat): add(n, Nat.zero) = n { simp; }
define pred(n: Nat): Nat => match n { | zero => Nat.zero | succ(k) => k };
claim pred_big: pred(1000) = 999 { reflexive; }
"#;

#[test]
fn a_restored_session_checks_what_the_original_checks() {
    let mut session = Session::new();
    let library = session.check(LIBRARY).unwrap();
    let bytes = session.write_snapshot(&library).unwrap();

    let (mut restored, recorded) = Session::read_snapshot(&bytes).unwrap();
    assert_eq!(recorded, library);
    // Axiom tracking survives the round trip.
    let uses_extra = recorded.iter().find(|c| c.name == "uses_extra").unwrap();
    assert_eq!(uses_extra.axioms, vec!["extra".to_string()]);

    let from_snapshot = restored.check(CLIENT).unwrap();
    let from_source = check_source(&format!("{LIBRARY}{CLIENT}")).unwrap();
    assert_eq!(from_snapshot[..], from_source[library.len()..]);

    // Names from the snapshot are taken, as they would be.
    let duplicate = restored.check("define add: Nat => Nat.zero;").unwrap_err();
    assert!(
        duplicate.message.contains("already declared"),
        "{duplicate}"
    );
}

#[test]
fn damaged_snapshots_are_rejected() {
    let mut session = Session::new();
    let library = session.check(LIBRARY).unwrap();
    let bytes = session.write_snapshot(&library).unwrap();
    assert!(Session::read_snapshot(&bytes[..bytes.len() / 2]).is_err());
    assert!(Session::read_snapshot(&[]).is_err());
    let mut wrong_magic = bytes.clone();
    wrong_magic[0] ^= 0xff;
    assert!(Session::read_snapshot(&wrong_magic).is_err());
    let mut trailing = bytes;
    trailing.push(0);
    assert!(Session::read_snapshot(&trailing).is_err());
}
