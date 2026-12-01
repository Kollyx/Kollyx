use klx_proof::check_source;

const PRELUDE: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data Nat { zero: Nat; succ(n: Nat): Nat; }
define plus(m: Nat, n: Nat): Nat => Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);
class Zero levels(u)(A: Type[u]) { zero: A; }
class One levels(u)(A: Type[u]) { one: A; }
class Add levels(u)(A: Type[u]) { add: A -> A -> A; }
class OfNat levels(u)(A: Type[u]) { ofNat: Nat -> A; }
instance Nat.instZero: Zero(Nat) => Zero.mk(Nat, Nat.zero);
instance Nat.instOne: One(Nat) => One.mk(Nat, Nat.succ(Nat.zero));
instance Nat.instAdd: Add(Nat) => Add.mk(Nat, plus);
instance Nat.instOfNat: OfNat(Nat) => OfNat.mk(Nat, fn(n) => n);
"#;

fn check(body: &str) -> Result<Vec<klx_proof::Checked>, String> {
    let source = format!("{PRELUDE}{body}");
    check_source(&source).map_err(|e| e.render(&source, "classes.kxp"))
}

#[test]
fn structures_get_a_constructor_and_dependent_projections() {
    let checked = check(
        r#"
structure Pair(A: Type, B: Type) { first: A; second: B; }
claim second: Pair.second(Pair.mk(Nat, Nat, Nat.zero, Nat.succ(Nat.zero))) = Nat.succ(Nat.zero) { reflexive; }
structure Positive { value: Nat; nonzero: given(h: value = Nat.zero) -> Eq(Nat.zero, Nat.succ(Nat.zero)); }
claim nonzero(p: Positive, h: Positive.value(p) = Nat.zero): Eq(Nat.zero, Nat.succ(Nat.zero)) => Positive.nonzero(p, h);
"#,
    )
    .unwrap();
    let pair = checked.iter().find(|d| d.name == "Pair").unwrap();
    assert_eq!(
        pair.declared,
        ["Pair", "Pair.mk", "Pair.rec", "Pair.first", "Pair.second"]
    );
}

#[test]
fn notation_numerals_and_instance_search() {
    check(
        r#"
claim sum: 2 + 3 = 5 { reflexive; }
claim zero_right(n: Nat): n + 0 = n { reflexive; }
class Monoid levels(u)(A: Type[u]) { op: A -> A -> A; unit: A; unit_op: given(a: A) -> op(unit, a) = a; }
instance Monoid.toAdd levels(u)(implicit A: Type[u], instance m: Monoid(A)): Add(A) => Add.mk(A, Monoid.op);
claim generic(A: Type, instance m: Monoid(A), a: A): Monoid.unit + a = a => Monoid.unit_op(a);
"#,
    )
    .unwrap();
}

#[test]
fn reports_missing_and_undetermined_instances() {
    for (body, expected) in [
        (
            "data Bool { no: Bool; yes: Bool; }\ndefine bad(b: Bool): Bool => b + b;",
            "no instance of `Add(Bool)`",
        ),
        (
            "define bad: Prop => Eq(Add.add, Add.add);",
            "cannot choose an instance",
        ),
        (
            "data Bool { no: Bool; yes: Bool; }\ninstance bad: Bool => Bool.no;",
            "an instance must have a class type",
        ),
        ("structure S { x: Nat; ", "expected a field name"),
    ] {
        let error = check(body).unwrap_err();
        assert!(error.contains(expected), "{body}\n{error}");
    }
}
