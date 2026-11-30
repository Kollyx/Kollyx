use klx_kernel::{ErrorKind, Kernel, Level, Term, TermId};

fn sort(kernel: &mut Kernel, level: Level) -> TermId {
    kernel.alloc(Term::Sort(level))
}

fn pi(kernel: &mut Kernel, domain: TermId, codomain: TermId) -> TermId {
    kernel.alloc(Term::Pi { domain, codomain })
}

fn lam(kernel: &mut Kernel, domain: TermId, body: TermId) -> TermId {
    kernel.alloc(Term::Lam { domain, body })
}

fn app(kernel: &mut Kernel, function: TermId, argument: TermId) -> TermId {
    kernel.alloc(Term::App { function, argument })
}

fn constant(kernel: &mut Kernel, name: &str, levels: Vec<Level>) -> TermId {
    kernel.alloc(Term::Const {
        name: name.into(),
        levels,
    })
}

fn vars<const N: usize>(kernel: &mut Kernel) -> [TermId; N] {
    core::array::from_fn(|index| kernel.alloc(Term::Var(index)))
}

fn bind(
    kernel: &mut Kernel,
    domains: &[TermId],
    body: TermId,
    binder: fn(&mut Kernel, TermId, TermId) -> TermId,
) -> TermId {
    domains
        .iter()
        .rev()
        .fold(body, |body, domain| binder(kernel, *domain, body))
}

#[test]
fn checks_and_infers_identity() {
    let mut kernel = Kernel::new();
    let type0 = sort(&mut kernel, Level::Zero.succ());
    let [v0, v1] = vars(&mut kernel);
    let signature = bind(&mut kernel, &[type0, v0], v1, pi);
    let identity = bind(&mut kernel, &[type0, v0], v0, lam);

    kernel.check(identity, signature, 0).unwrap();
    let inferred = kernel.infer(identity, 0).unwrap();
    assert!(kernel.definitionally_equal(signature, inferred, 0).unwrap());
}

#[test]
fn checks_modus_ponens_and_hypothetical_syllogism() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let [v0, v1, v2, v3, v4] = vars(&mut kernel);

    let p_to_q = pi(&mut kernel, v1, v1);
    let modus_domains = [prop, prop, p_to_q, v2];
    let signature = bind(&mut kernel, &modus_domains, v2, pi);
    let h_p = app(&mut kernel, v1, v0);
    let proof = bind(&mut kernel, &modus_domains, h_p, lam);
    kernel.check(proof, signature, 0).unwrap();
    kernel.check(signature, prop, 0).unwrap();

    let p_to_q = pi(&mut kernel, v2, v2);
    let q_to_r = pi(&mut kernel, v2, v2);
    let syllogism_domains = [prop, prop, prop, p_to_q, q_to_r, v4];
    let signature = bind(&mut kernel, &syllogism_domains, v3, pi);
    let f_p = app(&mut kernel, v2, v0);
    let g_f_p = app(&mut kernel, v1, f_p);
    let proof = bind(&mut kernel, &syllogism_domains, g_f_p, lam);
    kernel.check(proof, signature, 0).unwrap();
    kernel.check(signature, prop, 0).unwrap();
}

#[test]
fn reduces_beta_delta_and_zeta_with_polymorphic_definitions() {
    let mut kernel = Kernel::new();
    let sort_u = sort(&mut kernel, Level::Param(0));
    let [v0, v1] = vars(&mut kernel);
    let ty = bind(&mut kernel, &[sort_u, v0], v1, pi);
    let body = bind(&mut kernel, &[sort_u, v0], v0, lam);
    kernel.define("id", 1, ty, body).unwrap();

    let prop = sort(&mut kernel, Level::Zero);
    kernel.declare_axiom("P", 0, prop).unwrap();
    let p = constant(&mut kernel, "P", vec![]);
    kernel.declare_axiom("proof", 0, p).unwrap();
    let proof = constant(&mut kernel, "proof", vec![]);
    let identity = constant(&mut kernel, "id", vec![Level::Zero]);
    let applied_to_p = app(&mut kernel, identity, p);
    let application = app(&mut kernel, applied_to_p, v0);
    let let_proof = kernel.alloc(Term::Let {
        ty: p,
        value: proof,
        body: application,
    });

    kernel.check(let_proof, p, 0).unwrap();
    assert!(kernel.definitionally_equal(let_proof, proof, 0).unwrap());
    let normal = kernel.normalize(let_proof, 0).unwrap();
    assert_eq!(kernel.term(normal), kernel.term(proof));
}

#[test]
fn reads_back_variables_under_binders_and_substitutes_let_in_types() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let [v0, v1, v2] = vars(&mut kernel);
    // λ P p, let x : P := p; λ q : P, x
    let inner = lam(&mut kernel, v2, v1);
    let binding = kernel.alloc(Term::Let {
        ty: v1,
        value: v0,
        body: inner,
    });
    let proof = bind(&mut kernel, &[prop, v0], binding, lam);
    let expected = bind(&mut kernel, &[prop, v0, v1], v1, lam);
    let normal = kernel.normalize(proof, 0).unwrap();
    assert_eq!(
        kernel.display_term(normal).to_string(),
        kernel.display_term(expected).to_string()
    );

    kernel.declare_axiom("P", 0, prop).unwrap();
    let p = constant(&mut kernel, "P", vec![]);
    kernel.declare_axiom("proof", 0, p).unwrap();
    let witness = constant(&mut kernel, "proof", vec![]);
    let inner = kernel.alloc(Term::Let {
        ty: v0,
        value: witness,
        body: v0,
    });
    let nested = kernel.alloc(Term::Let {
        ty: prop,
        value: p,
        body: inner,
    });
    let inferred = kernel.infer(nested, 0).unwrap();
    assert_eq!(kernel.term(inferred), kernel.term(p));
}

#[test]
fn impredicative_product_changes_universe_on_instantiation() {
    let mut kernel = Kernel::new();
    let zero = Level::Zero;
    let one = zero.clone().succ();
    let two = one.clone().succ();
    let u = Level::Param(0);
    let prop = sort(&mut kernel, zero.clone());
    let type0 = sort(&mut kernel, one.clone());
    let type1 = sort(&mut kernel, two.clone());
    let sort_u = sort(&mut kernel, u.clone());
    kernel.declare_axiom("Codomain", 1, sort_u).unwrap();

    let codomain = constant(&mut kernel, "Codomain", vec![u.clone()]);
    let product = pi(&mut kernel, type0, codomain);
    let signature = sort(&mut kernel, two.imax(u));
    kernel.define("forall_any", 1, signature, product).unwrap();

    let at_prop = constant(&mut kernel, "forall_any", vec![zero]);
    kernel.check(at_prop, prop, 0).unwrap();
    let at_type = constant(&mut kernel, "forall_any", vec![one]);
    kernel.check(at_type, type1, 0).unwrap();
    assert!(matches!(
        kernel.check(at_type, prop, 0).unwrap_err().kind,
        ErrorKind::TypeMismatch { .. }
    ));

    let [v0] = vars(&mut kernel);
    let contradiction = pi(&mut kernel, prop, v0);
    let arbitrarily_high = sort(
        &mut kernel,
        (0..8).fold(Level::Zero, |level, _| level.succ()),
    );
    let product = pi(&mut kernel, arbitrarily_high, contradiction);
    kernel.check(product, prop, 0).unwrap();
}

#[test]
fn compares_universe_expressions_as_functions_of_their_parameters() {
    let u = Level::Param(0);
    let v = Level::Param(1);
    let w = Level::Param(2);
    let one = Level::Zero.succ();
    let max = u.clone().max(v.clone());

    assert!(max.equivalent(&v.clone().max(u.clone())));
    assert!(
        max.clone()
            .succ()
            .equivalent(&u.clone().succ().max(v.clone().succ()))
    );
    assert!(
        u.clone()
            .succ()
            .max(u.clone())
            .equivalent(&u.clone().succ())
    );
    assert!(!u.clone().imax(v.clone()).equivalent(&max));
    assert!(
        !u.clone()
            .imax(v.clone())
            .equivalent(&u.clone().imax(w.clone()))
    );
    assert!(
        u.clone()
            .imax(v.clone().max(w.clone()))
            .equivalent(&u.clone().imax(v.clone()).max(u.imax(w)))
    );
    assert!(one.clone().imax(v.clone()).equivalent(&v));
    assert!(!v.equivalent(&v.clone().max(one)));
}

#[test]
fn substitutes_universe_arguments_under_global_references() {
    let mut kernel = Kernel::new();
    let [u, v] = [Level::Param(0), Level::Param(1)];
    let ty = sort(&mut kernel, u.clone().max(v.clone()));
    kernel.declare_axiom("Opaque", 2, ty).unwrap();
    let body = constant(&mut kernel, "Opaque", vec![v, u]);
    kernel.define("relay", 2, ty, body).unwrap();

    let zero = Level::Zero;
    let one = zero.clone().succ();
    let relay = constant(&mut kernel, "relay", vec![zero.clone(), one.clone()]);
    let opaque = constant(&mut kernel, "Opaque", vec![one, zero]);
    assert!(kernel.definitionally_equal(relay, opaque, 0).unwrap());

    let first = Level::Param(0).max(Level::Param(1));
    let swapped = Level::Param(1).max(Level::Param(0));
    let left = constant(&mut kernel, "Opaque", vec![first, Level::Zero]);
    let right = constant(&mut kernel, "Opaque", vec![swapped, Level::Zero]);
    assert!(kernel.definitionally_equal(left, right, 2).unwrap());
}

#[test]
fn rejects_type_in_type_and_implicit_cumulativity() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let type0 = sort(&mut kernel, Level::Zero.succ());
    let type1 = sort(&mut kernel, Level::Zero.succ().succ());
    let type2 = sort(&mut kernel, Level::Zero.succ().succ().succ());
    kernel.check(prop, type0, 0).unwrap();
    kernel.check(type0, type1, 0).unwrap();
    for expected in [type0, type2] {
        assert!(matches!(
            kernel.check(type0, expected, 0).unwrap_err().kind,
            ErrorKind::TypeMismatch { .. }
        ));
    }

    let sort_u = sort(&mut kernel, Level::Param(0));
    let higher = sort(&mut kernel, Level::Param(0).succ());
    kernel.check(sort_u, higher, 1).unwrap();
    assert!(matches!(
        kernel.check(sort_u, sort_u, 1).unwrap_err().kind,
        ErrorKind::TypeMismatch { .. }
    ));
}

#[test]
fn conversion_keeps_distinct_proofs_distinct_in_dependent_types() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    kernel.declare_axiom("P", 0, prop).unwrap();
    let proposition = constant(&mut kernel, "P", vec![]);
    kernel.declare_axiom("p", 0, proposition).unwrap();
    kernel.declare_axiom("q", 0, proposition).unwrap();
    let p = constant(&mut kernel, "p", vec![]);
    let q = constant(&mut kernel, "q", vec![]);
    assert!(!kernel.definitionally_equal(p, q, 0).unwrap());

    let family_ty = pi(&mut kernel, proposition, prop);
    kernel.declare_axiom("Family", 0, family_ty).unwrap();
    let family = constant(&mut kernel, "Family", vec![]);
    let left = app(&mut kernel, family, p);
    let right = app(&mut kernel, family, q);
    assert!(!kernel.definitionally_equal(left, right, 0).unwrap());
}

#[test]
fn rejects_bad_terms_and_reports_the_local_context() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let [v0, v1] = vars(&mut kernel);
    let bad = lam(&mut kernel, prop, v1);
    let error = kernel.infer(bad, 0).unwrap_err();
    assert_eq!(error.term, v1);
    assert_eq!(error.kind, ErrorKind::UnboundVariable(1));
    assert_eq!(error.context, ["Prop"]);
    assert!(error.to_string().contains("#0: Prop"));

    let bad = app(&mut kernel, prop, prop);
    assert!(matches!(
        kernel.normalize(bad, 0).unwrap_err().kind,
        ErrorKind::ExpectedFunction { .. }
    ));
    let bad = lam(&mut kernel, prop, v0);
    assert!(matches!(
        kernel.check(prop, bad, 0).unwrap_err().kind,
        ErrorKind::ExpectedSort { .. }
    ));
    let free_universe = sort(&mut kernel, Level::Param(0));
    assert_eq!(
        kernel.infer(free_universe, 0).unwrap_err().kind,
        ErrorKind::UnboundUniverse(0)
    );

    let foreign = sort(&mut Kernel::new(), Level::Zero);
    let bad = pi(&mut kernel, prop, foreign);
    assert_eq!(
        kernel.infer(bad, 0).unwrap_err().kind,
        ErrorKind::ForeignTerm
    );
}

#[test]
fn declarations_are_checked_before_the_environment_changes() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let self_reference = constant(&mut kernel, "P", vec![]);
    assert_eq!(
        kernel
            .define("P", 0, prop, self_reference)
            .unwrap_err()
            .kind,
        ErrorKind::UnknownConstant("P".into())
    );
    assert!(kernel.infer(self_reference, 0).is_err());
    kernel.declare_axiom("P", 0, prop).unwrap();
    assert_eq!(
        kernel.declare_axiom("P", 0, prop).unwrap_err().kind,
        ErrorKind::DuplicateConstant("P".into())
    );
    kernel.check(self_reference, prop, 0).unwrap();

    let bad_arity = constant(&mut kernel, "P", vec![Level::Zero]);
    assert_eq!(
        kernel.infer(bad_arity, 0).unwrap_err().kind,
        ErrorKind::UniverseArity {
            name: "P".into(),
            expected: 0,
            found: 1,
        }
    );
}

#[test]
fn rejects_out_of_range_universe_arguments_and_declarations() {
    let mut kernel = Kernel::new();
    let sort_u = sort(&mut kernel, Level::Param(0));
    kernel.declare_axiom("Carrier", 1, sort_u).unwrap();

    // `Carrier.{u1}` with a single parameter in scope.
    let escaping = constant(&mut kernel, "Carrier", vec![Level::Param(1)]);
    assert_eq!(
        kernel.infer(escaping, 1).unwrap_err().kind,
        ErrorKind::UnboundUniverse(1)
    );
    // The same parameter hidden inside `max` / `succ` is still caught.
    let nested = constant(
        &mut kernel,
        "Carrier",
        vec![Level::Zero.max(Level::Param(2).succ())],
    );
    assert_eq!(
        kernel.infer(nested, 2).unwrap_err().kind,
        ErrorKind::UnboundUniverse(2)
    );
    kernel.infer(nested, 3).unwrap();

    // A declaration may only mention its own universe parameters, and a
    // rejected declaration leaves the environment unchanged.
    let sort_v = sort(&mut kernel, Level::Param(1));
    assert_eq!(
        kernel.declare_axiom("Escapes", 1, sort_v).unwrap_err().kind,
        ErrorKind::UnboundUniverse(1)
    );
    let escapes = constant(&mut kernel, "Escapes", vec![Level::Zero]);
    assert_eq!(
        kernel.infer(escapes, 0).unwrap_err().kind,
        ErrorKind::UnknownConstant("Escapes".into())
    );
}

/// Documents current behaviour: conversion has no η-rule, so a function and
/// its η-expansion are different. Flip this test when η is added.
#[test]
fn conversion_has_no_eta_rule_yet() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    kernel.declare_axiom("P", 0, prop).unwrap();
    let p = constant(&mut kernel, "P", vec![]);
    let p_to_p = pi(&mut kernel, p, p);
    kernel.declare_axiom("f", 0, p_to_p).unwrap();
    let f = constant(&mut kernel, "f", vec![]);

    let [v0] = vars(&mut kernel);
    let f_x = app(&mut kernel, f, v0);
    let expanded = lam(&mut kernel, p, f_x);
    kernel.check(expanded, p_to_p, 0).unwrap();
    assert!(!kernel.definitionally_equal(f, expanded, 0).unwrap());
    // β still identifies the expansion applied to an argument with `f` applied to it.
    kernel.declare_axiom("x", 0, p).unwrap();
    let x = constant(&mut kernel, "x", vec![]);
    let left = app(&mut kernel, expanded, x);
    let right = app(&mut kernel, f, x);
    assert!(kernel.definitionally_equal(left, right, 0).unwrap());
}

/// `id P (id P (… (id P p)))` nested `depth` times, checked on a thread whose
/// stack matches Rust's default WebAssembly stack (1 MiB).
fn check_nested_identity(depth: usize) -> std::thread::Result<()> {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let mut kernel = Kernel::new();
            let sort_u = sort(&mut kernel, Level::Param(0));
            let [v0, v1] = vars(&mut kernel);
            let ty = bind(&mut kernel, &[sort_u, v0], v1, pi);
            let body = bind(&mut kernel, &[sort_u, v0], v0, lam);
            kernel.define("id", 1, ty, body).unwrap();

            let prop = sort(&mut kernel, Level::Zero);
            kernel.declare_axiom("P", 0, prop).unwrap();
            let p = constant(&mut kernel, "P", vec![]);
            kernel.declare_axiom("p", 0, p).unwrap();
            let id = constant(&mut kernel, "id", vec![Level::Zero]);
            let id_p = app(&mut kernel, id, p);
            let mut term = constant(&mut kernel, "p", vec![]);
            for _ in 0..depth {
                term = app(&mut kernel, id_p, term);
            }
            kernel.check(term, p, 0).unwrap();
            let normal = kernel.normalize(term, 0).unwrap();
            assert_eq!(
                kernel.term(normal),
                Some(&Term::Const {
                    name: "p".into(),
                    levels: vec![]
                })
            );
        })
        .unwrap()
        .join()
}

/// Checking, evaluation and readback recurse on the term structure, so nesting
/// depth is bounded by the stack. Measured on a 1 MiB stack: debug builds
/// overflow between 100 and 150 levels, release builds between 400 and 1000.
/// This pins the depth that must keep fitting (in the debug builds CI runs);
/// raise it once checking no longer recurses per level.
#[test]
fn checks_deeply_nested_terms_within_a_wasm_sized_stack() {
    check_nested_identity(KERNEL_DEPTH_BUDGET).unwrap();
}

const KERNEL_DEPTH_BUDGET: usize = 100;
