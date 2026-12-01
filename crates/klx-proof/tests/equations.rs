use klx_proof::check_source;

const PRELUDE: &str = r#"
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop { refl: Eq(a, a); }
data Bool { false: Bool; true: Bool; }
data Nat { zero: Nat; succ(n: Nat): Nat; }
data List(A: Type) { nil: List(A); cons(head: A, tail: List(A)): List(A); }
"#;

fn check(body: &str) -> Result<(), String> {
    let source = format!("{PRELUDE}{body}");
    check_source(&source)
        .map(|_| ())
        .map_err(|e| e.render(&source, "eq.kxp"))
}

#[test]
fn structural_recursion_compiles_to_the_recursor_and_computes() {
    check(
        r#"
define add: Nat -> Nat -> Nat
    | m, zero => m
    | m, succ(n) => Nat.succ(add(m, n));
define mul: Nat -> Nat -> Nat
    | zero, n => Nat.zero
    | succ(m), n => add(mul(m, n), n);
define two: Nat => Nat.succ(Nat.succ(Nat.zero));
claim four: mul(two, two) = add(two, two) { reflexive; }
claim congr_succ(implicit a: Nat, implicit b: Nat, h: Eq(a, b)): Eq(Nat.succ(a), Nat.succ(b)) =>
    Eq.rec(Eq.refl(Nat.succ(a)), h);
claim zero_add: given(n: Nat) -> Eq(add(Nat.zero, n), n)
    | zero => Eq.refl(Nat.zero)
    | succ(k) => congr_succ(zero_add(k));
"#,
    )
    .unwrap();
}

#[test]
fn nested_patterns_wildcards_parameters_and_several_columns() {
    check(
        r#"
define isTwo: Nat -> Bool
    | succ(succ(zero)) => Bool.true
    | _ => Bool.false;
claim yes: isTwo(Nat.succ(Nat.succ(Nat.zero))) = Bool.true { reflexive; }
claim no: isTwo(Nat.succ(Nat.zero)) = Bool.false { reflexive; }
define and: Bool -> Bool -> Bool
    | true, true => Bool.true
    | _, _ => Bool.false;
claim tf: and(Bool.true, Bool.false) = Bool.false { reflexive; }
define map(implicit A: Type, implicit B: Type, f: A -> B): List(A) -> List(B)
    | nil => List.nil(B)
    | cons(x, xs) => List.cons(B, f(x), map(f, xs));
define one: List(Nat) => List.cons(Nat, Nat.zero, List.nil(Nat));
claim mapped: map(Nat.succ, one) = List.cons(Nat, Nat.succ(Nat.zero), List.nil(Nat)) { reflexive; }
"#,
    )
    .unwrap();
}

#[test]
fn rejects_missing_redundant_nonlinear_and_non_structural_equations() {
    for (body, expected) in [
        (
            "define f: Nat -> Nat\n    | zero => Nat.zero;",
            "none matches `Nat.succ`",
        ),
        (
            "define f: Nat -> Nat\n    | n => n\n    | zero => Nat.zero;",
            "never used",
        ),
        (
            "define f: Nat -> Nat -> Nat\n    | n, n => n;",
            "`n` appears twice",
        ),
        ("define f: Nat -> Nat\n    | zero, m => m;", "takes only 1"),
        (
            "define f: Nat -> Nat\n    | succ(n) => f(Nat.succ(n))\n    | zero => Nat.zero;",
            "recurses structurally",
        ),
        (
            "define f: Nat -> Nat\n    | succ(succ(n)) => f(n)\n    | _ => Nat.zero;",
            "recurses structurally",
        ),
        (
            "define f: Nat -> Nat\n    | cons(a, b) => Nat.zero;",
            "not a constructor of `Nat`",
        ),
        (
            "define f: Nat -> Nat\n    | zero, => Nat.zero;",
            "expected a pattern",
        ),
    ] {
        let error = check(body).unwrap_err();
        assert!(error.contains(expected), "{body}\n{error}");
    }
}
