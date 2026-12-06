#![cfg(feature = "std")]

use klx_proof::check_file;
use std::fs;
use std::path::PathBuf;

fn assert_axioms(src: &str, name: &str, expected: &[&str]) {
    let dir = std::env::temp_dir().join(format!("klx-proof-axioms-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(format!("{name}.kxp"));
    fs::write(&path, src).unwrap();
    let checked = check_file(&path).unwrap_or_else(|e| panic!("failed to check `{name}`: {e}"));
    let _ = fs::remove_file(&path);
    let decl = checked
        .declarations
        .iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("missing declaration `{name}`"));
    let actual: Vec<&str> = decl.axioms.iter().map(String::as_str).collect();
    assert_eq!(actual, expected, "unexpected axioms for `{name}`");
}

#[test]
fn algebra_order_sets_and_analysis_are_axiom_free() {
    // Algebra
    assert_axioms(
        r#"
import "std:algebra";
import "std:groups";
claim alg_monoid: Monoid(Nat, Nat.add, Nat.zero) => Nat.addMonoid;
"#,
        "alg_monoid",
        &[],
    );

    // Order
    assert_axioms(
        r#"
import "std:order";
claim ord_antisymm(a: Nat, b: Nat, h1: Nat.Le(a, b), h2: Nat.Le(b, a)): a = b => Nat.le_antisymm(h1, h2);
"#,
        "ord_antisymm",
        &[],
    );
    assert_axioms(
        r#"
import "std:order";
claim ord_lt_trans(a: Nat, b: Nat, c: Nat, h1: Nat.Lt(a, b), h2: Nat.Lt(b, c)): Nat.Lt(a, c) => Nat.lt_trans(h1, h2);
"#,
        "ord_lt_trans",
        &[],
    );

    // Sets
    assert_axioms(
        r#"
import "std:sets";
claim set_trans levels(u)(A: Type[u], s: Set(A), t: Set(A), w: Set(A),
    st: Set.Subset(s, t), tw: Set.Subset(t, w)): Set.Subset(s, w) => Set.subset_trans(st, tw);
"#,
        "set_trans",
        &[],
    );

    // Analysis
    assert_axioms(
        r#"
import "std:analysis";
claim ana_const_tendsto(q: Rat): Real.Tendsto(Real.constSeq(q), q, Real.zeroModulus) => Real.const_tendsto(q);
"#,
        "ana_const_tendsto",
        &[],
    );
    assert_axioms(
        r#"
import "std:analysis";
claim ana_equiv_refl(x: Real): Real.Equiv(x, x) => Real.equiv_refl(x);
"#,
        "ana_equiv_refl",
        &[],
    );
    assert_axioms(
        r#"
import "std:analysis";
claim ana_add_zero(x: Real): Real.Equiv(Real.add(x, Real.zero), x) => Real.add_zero_real(x);
"#,
        "ana_add_zero",
        &[],
    );

    // Int order lemmas (constructive, 0 axioms)
    assert_axioms(
        r#"
import "std:int_ring";
claim int_order_trust(a: Int, b: Int, c: Int, h1: Int.Le(a, b), h2: Int.Le(b, c)): Int.Le(a, c) =>
    Int.le_trans(h1, h2);
"#,
        "int_order_trust",
        &[],
    );
}

#[test]
fn trust_checks_detect_custom_assumptions_and_quot_axioms() {
    assert_axioms(
        r#"
import "std:core";
assume OracleProp: Prop;
assume custom_oracle: OracleProp;
claim uses_oracle: OracleProp => custom_oracle;
"#,
        "uses_oracle",
        &["OracleProp", "custom_oracle"],
    );

    assert_axioms(
        r#"
import "std:rat_value";
claim rat_quot_sound(a: Rat, b: Rat, h: Rat.Equiv(a, b)): Rat.Value.ofFraction(a) = Rat.Value.ofFraction(b) =>
    Rat.Value.sound(h);
"#,
        "rat_quot_sound",
        &["Quot.sound"],
    );
}

#[test]
fn classical_quot_and_extensionality_report_exact_axioms() {
    assert_axioms(
        r#"
import "std:classical";
claim cls_dne(P: Prop, h: Not(Not(P))): P => Classical.not_not(h);
"#,
        "cls_dne",
        &["Classical.em"],
    );

    assert_axioms(
        r#"
import "std:extensionality";
claim ext_prop(A: Prop, B: Prop, h: Iff(A, B)): A = B => propext(h);
"#,
        "ext_prop",
        &["propext"],
    );
}

#[test]
fn trusted_stdlib_tour_example_checks_and_tracks_axioms() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join("trusted_stdlib_tour.kxp");
    let checked = check_file(&path).expect("trusted_stdlib_tour.kxp should check");
    for name in [
        "ex_nat_monoid",
        "ex_group_monoid",
        "ex_order_antisymm",
        "ex_lt_trans",
        "ex_set_refl",
        "ex_set_trans",
        "ex_const_converges",
        "ex_real_equiv_refl",
    ] {
        let decl = checked
            .declarations
            .iter()
            .find(|d| d.name == name)
            .unwrap();
        assert!(
            decl.axioms.is_empty(),
            "`{name}` leaked axioms: {:?}",
            decl.axioms
        );
    }
    let cls = checked
        .declarations
        .iter()
        .find(|d| d.name == "ex_classical_dne")
        .unwrap();
    assert_eq!(cls.axioms, vec!["Classical.em".to_string()]);
}

#[test]
fn all_stdlib_modules_check_in_kernel() {
    let modules = klx_proof::stdlib_sources();
    let imports = modules
        .iter()
        .map(|(name, _)| format!("import \"std:{name}\";\n"))
        .collect::<String>();
    let path =
        std::env::temp_dir().join(format!("klx-proof-all-stdlib-{}.kxp", std::process::id()));
    fs::write(&path, imports).expect("write stdlib import list");
    let checked = check_file(&path)
        .unwrap_or_else(|error| panic!("failed to check embedded standard library: {error}"));
    let _ = fs::remove_file(&path);

    let checked_modules = checked
        .sources
        .iter()
        .filter_map(|source| source.path.to_str()?.strip_prefix("std:"))
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        checked_modules.len(),
        modules.len(),
        "the combined check must load every embedded stdlib module"
    );
}
