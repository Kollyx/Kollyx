use std::collections::BTreeSet;

use klx_kernel::{
    DEFAULT_MAX_DEPTH, DEFAULT_STACK_BUDGET, DeclKind, ErrorKind, Kernel, Level, Term, TermId,
};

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

/// η: a function equals its expansion `λ x. f x`, in both directions and
/// under binders. `A : Type` keeps proof irrelevance out of the picture.
#[test]
fn conversion_has_eta_for_functions() {
    let mut kernel = Kernel::new();
    let type0 = sort(&mut kernel, Level::Zero.succ());
    kernel.declare_axiom("A", 0, type0).unwrap();
    let a = constant(&mut kernel, "A", vec![]);
    let a_to_a = pi(&mut kernel, a, a);
    kernel.declare_axiom("f", 0, a_to_a).unwrap();
    kernel.declare_axiom("g", 0, a_to_a).unwrap();
    let f = constant(&mut kernel, "f", vec![]);
    let g = constant(&mut kernel, "g", vec![]);

    let [v0, v1] = vars(&mut kernel);
    let f_x = app(&mut kernel, f, v0);
    let expanded = lam(&mut kernel, a, f_x);
    kernel.check(expanded, a_to_a, 0).unwrap();
    assert!(kernel.definitionally_equal(f, expanded, 0).unwrap());
    assert!(kernel.definitionally_equal(expanded, f, 0).unwrap());
    // Different functions stay different after expansion.
    assert!(!kernel.definitionally_equal(g, expanded, 0).unwrap());

    // Two-argument expansion: `h ≡ λ x y. h x y`.
    let a_to_a_to_a = pi(&mut kernel, a, a_to_a);
    kernel.declare_axiom("h", 0, a_to_a_to_a).unwrap();
    let h = constant(&mut kernel, "h", vec![]);
    let h_x = app(&mut kernel, h, v1);
    let h_x_y = app(&mut kernel, h_x, v0);
    let inner = lam(&mut kernel, a, h_x_y);
    let expanded_twice = lam(&mut kernel, a, inner);
    assert!(kernel.definitionally_equal(h, expanded_twice, 0).unwrap());
    // `λ x. h x ≡ h` (η on the partially applied function).
    let h_v0 = app(&mut kernel, h, v0);
    let partially = lam(&mut kernel, a, h_v0);
    assert!(kernel.definitionally_equal(partially, h, 0).unwrap());
}

/// Definitional proof irrelevance: proofs of the same proposition are equal,
/// also inside dependent types; values of a `Type` are not, and proofs of
/// different propositions are not.
#[test]
fn proofs_of_the_same_proposition_are_definitionally_equal() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let type0 = sort(&mut kernel, Level::Zero.succ());
    kernel.declare_axiom("P", 0, prop).unwrap();
    kernel.declare_axiom("Q", 0, prop).unwrap();
    let proposition = constant(&mut kernel, "P", vec![]);
    let other = constant(&mut kernel, "Q", vec![]);
    kernel.declare_axiom("p", 0, proposition).unwrap();
    kernel.declare_axiom("q", 0, proposition).unwrap();
    kernel.declare_axiom("r", 0, other).unwrap();
    let p = constant(&mut kernel, "p", vec![]);
    let q = constant(&mut kernel, "q", vec![]);
    let r = constant(&mut kernel, "r", vec![]);
    assert!(kernel.definitionally_equal(p, q, 0).unwrap());
    assert!(!kernel.definitionally_equal(p, r, 0).unwrap());

    let family_ty = pi(&mut kernel, proposition, prop);
    kernel.declare_axiom("Family", 0, family_ty).unwrap();
    let family = constant(&mut kernel, "Family", vec![]);
    let left = app(&mut kernel, family, p);
    let right = app(&mut kernel, family, q);
    assert!(kernel.definitionally_equal(left, right, 0).unwrap());

    // Proofs of an implication are functions: irrelevance applies under η.
    let p_to_p = pi(&mut kernel, proposition, proposition);
    kernel.declare_axiom("k", 0, p_to_p).unwrap();
    let k = constant(&mut kernel, "k", vec![]);
    let [v0] = vars(&mut kernel);
    let identity = lam(&mut kernel, proposition, v0);
    assert!(kernel.definitionally_equal(k, identity, 0).unwrap());

    // Elements of a `Type` keep their identity.
    kernel.declare_axiom("X", 0, type0).unwrap();
    let x_ty = constant(&mut kernel, "X", vec![]);
    kernel.declare_axiom("a", 0, x_ty).unwrap();
    kernel.declare_axiom("b", 0, x_ty).unwrap();
    let a = constant(&mut kernel, "a", vec![]);
    let b = constant(&mut kernel, "b", vec![]);
    assert!(!kernel.definitionally_equal(a, b, 0).unwrap());
    let x_family_ty = pi(&mut kernel, x_ty, prop);
    kernel.declare_axiom("XFamily", 0, x_family_ty).unwrap();
    let x_family = constant(&mut kernel, "XFamily", vec![]);
    let left = app(&mut kernel, x_family, a);
    let right = app(&mut kernel, x_family, b);
    assert!(!kernel.definitionally_equal(left, right, 0).unwrap());
}

/// Rust's default stack size on WebAssembly.
const WASM_STACK: usize = 1 << 20;

fn on_stack<T: Send + 'static>(size: usize, f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(size)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

/// Ways a term can nest: each exercises a different recursion in the kernel.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// `id P (id P (… p))`: inference, β-reduction and δ-unfolding of `id`.
    Applications,
    /// `λ (_ : P). λ (_ : P). … #0`: readback of the inferred Π type.
    Lambdas,
    /// `P → P → … → P`: sort inference under binders.
    Products,
    /// `let _ : P := p; let … ; #0`: ζ-reduction and checking under lets.
    Lets,
    /// `d_n := d_{n-1}`, …, `d_0 := p`: each definition is shallow, and
    /// normalizing `d_n` unfolds the whole chain (δ) iteratively, so any
    /// length fits the budget.
    Definitions,
}

const SHAPES: [Shape; 5] = [
    Shape::Applications,
    Shape::Lambdas,
    Shape::Products,
    Shape::Lets,
    Shape::Definitions,
];

/// Builds a term nested `depth` levels deep, then checks and normalizes it.
fn check_shape(kernel: &mut Kernel, shape: Shape, depth: usize) -> Result<(), ErrorKind> {
    let prop = sort(kernel, Level::Zero);
    kernel.declare_axiom("P", 0, prop).unwrap();
    let p = constant(kernel, "P", vec![]);
    kernel.declare_axiom("p", 0, p).unwrap();
    let proof = constant(kernel, "p", vec![]);
    let [v0, v1] = vars(kernel);

    let (term, ty) = match shape {
        Shape::Applications => {
            let sort_u = sort(kernel, Level::Param(0));
            let id_ty = bind(kernel, &[sort_u, v0], v1, pi);
            let id_body = bind(kernel, &[sort_u, v0], v0, lam);
            kernel.define("id", 1, id_ty, id_body).unwrap();
            let id = constant(kernel, "id", vec![Level::Zero]);
            let id_p = app(kernel, id, p);
            let term = (0..depth).fold(proof, |term, _| app(kernel, id_p, term));
            (term, Some(p))
        }
        Shape::Lambdas => (
            (0..depth.max(1)).fold(v0, |body, _| lam(kernel, p, body)),
            None,
        ),
        Shape::Products => (
            (0..depth).fold(p, |body, _| pi(kernel, p, body)),
            Some(prop),
        ),
        Shape::Lets => {
            let term = (0..depth.max(1)).fold(v0, |body, _| {
                kernel.alloc(Term::Let {
                    ty: p,
                    value: proof,
                    body,
                })
            });
            (term, Some(p))
        }
        Shape::Definitions => {
            let mut previous = String::from("p");
            for index in 0..depth {
                let name = format!("d{index}");
                let body = constant(kernel, &previous, vec![]);
                kernel
                    .define(name.as_str(), 0, p, body)
                    .map_err(|e| e.kind)?;
                previous = name;
            }
            (constant(kernel, &previous, vec![]), Some(p))
        }
    };
    match ty {
        Some(ty) => kernel.check(term, ty, 0),
        None => kernel.infer(term, 0).map(|_| ()),
    }
    .map_err(|e| e.kind)?;
    kernel.normalize(term, 0).map(|_| ()).map_err(|e| e.kind)
}

fn is_depth_error(kind: &ErrorKind) -> bool {
    matches!(kind, ErrorKind::DepthExceeded { .. })
}

/// Nesting that fits the default stack budget in every build profile.
const MODERATE_DEPTH: usize = 40;

#[test]
fn moderately_nested_terms_fit_the_default_budget() {
    for shape in SHAPES {
        on_stack(WASM_STACK, move || {
            let mut kernel = Kernel::new();
            check_shape(&mut kernel, shape, MODERATE_DEPTH)
                .unwrap_or_else(|kind| panic!("{shape:?} at depth {MODERATE_DEPTH}: {kind:?}"));
        });
    }
}

/// Deep terms must be rejected with an error on a WebAssembly-sized stack,
/// never by overflowing it — in the unoptimized builds CI runs, too.
#[test]
fn deep_terms_fail_with_a_depth_error_instead_of_overflowing() {
    for shape in SHAPES {
        if matches!(shape, Shape::Definitions) {
            // Unfolding is a loop, not a recursion: a deep chain checks.
            on_stack(WASM_STACK, move || {
                let mut kernel = Kernel::new();
                check_shape(&mut kernel, shape, 3_000).unwrap();
            });
            continue;
        }
        let kind = on_stack(WASM_STACK, move || {
            let mut kernel = Kernel::new();
            check_shape(&mut kernel, shape, 3_000).unwrap_err()
        });
        assert_eq!(
            kind,
            ErrorKind::DepthExceeded {
                stack_budget: DEFAULT_STACK_BUDGET,
                max_depth: DEFAULT_MAX_DEPTH,
            },
            "{shape:?}"
        );
    }
}

#[test]
fn depth_errors_explain_the_limits_and_leave_the_kernel_usable() {
    let mut kernel = Kernel::new();
    kernel.set_max_depth(16);
    assert_eq!(kernel.max_depth(), 16);
    let error = check_shape(&mut kernel, Shape::Applications, 64).unwrap_err();
    assert!(is_depth_error(&error), "{error:?}");

    // The failed check does not leak depth into later ones.
    let prop = sort(&mut kernel, Level::Zero);
    let type0 = sort(&mut kernel, Level::Zero.succ());
    for _ in 0..4 {
        kernel.check(prop, type0, 0).unwrap();
    }

    let p = constant(&mut kernel, "P", vec![]);
    let deep = (0..64).fold(p, |body, _| pi(&mut kernel, p, body));
    let message = kernel.infer(deep, 0).unwrap_err().to_string();
    assert!(message.contains("16 nested steps"), "{message}");
    assert!(message.contains("set_stack_budget"), "{message}");

    // A tiny stack budget is enforced as well.
    let mut kernel = Kernel::new();
    kernel.set_stack_budget(32 * 1024);
    assert_eq!(kernel.stack_budget(), 32 * 1024);
    let error = check_shape(&mut kernel, Shape::Products, 2_000).unwrap_err();
    assert!(is_depth_error(&error), "{error:?}");
}

/// A host with a larger stack can raise the budget and check deeper terms.
#[test]
fn raising_the_budget_admits_deeper_terms_on_a_larger_stack() {
    for shape in SHAPES {
        on_stack(64 << 20, move || {
            let mut kernel = Kernel::new();
            kernel.set_stack_budget(48 << 20);
            check_shape(&mut kernel, shape, 400)
                .unwrap_or_else(|kind| panic!("{shape:?} at depth 400: {kind:?}"));
        });
    }
}

/// Checking must stay linear in the nesting depth for every shape. Before,
/// nested lambdas re-read their type at every binder and nested applications
/// re-evaluated their argument at every level (800 levels: ~2 s and ~0.3 s
/// in release; 3 000 would take minutes in debug). Now 3 000 levels take
/// milliseconds; the bound only catches a return to super-linear behaviour.
#[test]
fn checking_scales_linearly_with_nesting() {
    for shape in SHAPES {
        let elapsed = on_stack(256 << 20, move || {
            let mut kernel = Kernel::new();
            kernel.set_stack_budget(200 << 20);
            let start = std::time::Instant::now();
            check_shape(&mut kernel, shape, 3_000).unwrap();
            start.elapsed()
        });
        assert!(
            elapsed < std::time::Duration::from_secs(20),
            "{shape:?}: 3 000 levels took {elapsed:?}"
        );
    }
}

/// Result types are instantiated with deferred arguments. When the type does
/// depend on the argument, it is evaluated on demand and compared as usual.
#[test]
fn dependent_result_types_use_the_deferred_argument() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let sort_u = sort(&mut kernel, Level::Param(0));
    let [v0, v1] = vars(&mut kernel);
    let id_ty = bind(&mut kernel, &[sort_u, v0], v1, pi);
    let id_body = bind(&mut kernel, &[sort_u, v0], v0, lam);
    kernel.define("id", 1, id_ty, id_body).unwrap();

    // `P : Type` (not a proposition), so `p` and `q` are not proof-irrelevant.
    let type0 = sort(&mut kernel, Level::Zero.succ());
    kernel.declare_axiom("P", 0, type0).unwrap();
    let p_ty = constant(&mut kernel, "P", vec![]);
    kernel.declare_axiom("p", 0, p_ty).unwrap();
    kernel.declare_axiom("q", 0, p_ty).unwrap();
    let family_ty = pi(&mut kernel, p_ty, prop);
    kernel.declare_axiom("B", 0, family_ty).unwrap();
    let family = constant(&mut kernel, "B", vec![]);
    // f : Π (x : P), B x
    let b_x = app(&mut kernel, family, v0);
    let f_ty = pi(&mut kernel, p_ty, b_x);
    kernel.declare_axiom("f", 0, f_ty).unwrap();

    let p = constant(&mut kernel, "p", vec![]);
    let q = constant(&mut kernel, "q", vec![]);
    let id = constant(&mut kernel, "id", vec![Level::Zero.succ()]);
    let id_p = app(&mut kernel, id, p_ty);
    let id_p_p = app(&mut kernel, id_p, p);
    let f = constant(&mut kernel, "f", vec![]);
    // f (id P p) : B (id P p), which reduces to B p.
    let applied = app(&mut kernel, f, id_p_p);
    let b_p = app(&mut kernel, family, p);
    let b_q = app(&mut kernel, family, q);
    kernel.check(applied, b_p, 0).unwrap();
    let inferred = kernel.infer(applied, 0).unwrap();
    assert!(kernel.definitionally_equal(inferred, b_p, 0).unwrap());

    let error = kernel.check(applied, b_q, 0).unwrap_err();
    assert!(matches!(error.kind, ErrorKind::TypeMismatch { .. }));
    // Definitions stay folded in messages, as written: `B (id P p)`.
    assert!(error.to_string().contains("(B ((id"), "{error}");
}

/// Types and values of closed subterms are cached for the duration of one
/// call. A shared closed subterm used at top level and under binders gets the
/// same type everywhere, failures are not cached, and nothing leaks into a
/// later call with different universe parameters.
#[test]
fn closed_term_caches_do_not_change_results() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let sort_u = sort(&mut kernel, Level::Param(0));
    let [v0, v1] = vars(&mut kernel);
    let id_ty = bind(&mut kernel, &[sort_u, v0], v1, pi);
    let id_body = bind(&mut kernel, &[sort_u, v0], v0, lam);
    kernel.define("id", 1, id_ty, id_body).unwrap();
    kernel.declare_axiom("P", 0, prop).unwrap();
    let p = constant(&mut kernel, "P", vec![]);
    kernel.declare_axiom("p", 0, p).unwrap();
    let proof = constant(&mut kernel, "p", vec![]);
    let id = constant(&mut kernel, "id", vec![Level::Zero]);
    let id_p = app(&mut kernel, id, p);

    // `λ (x : P). id P (id P x)` uses the closed `id P` under a binder and
    // `(that λ) (id P p)` uses it at top level too.
    let inner = app(&mut kernel, id_p, v0);
    let outer = app(&mut kernel, id_p, inner);
    let function = lam(&mut kernel, p, outer);
    let id_p_p = app(&mut kernel, id_p, proof);
    let whole = app(&mut kernel, function, id_p_p);
    kernel.check(whole, p, 0).unwrap();
    let normal = kernel.normalize(whole, 0).unwrap();
    assert_eq!(kernel.term(normal), kernel.term(proof));

    // A closed subterm that fails is reported every time it is reached.
    let bad = app(&mut kernel, id_p, prop); // `Prop` is not a proof of `P`
    let pair = app(&mut kernel, function, bad);
    for _ in 0..2 {
        assert!(matches!(
            kernel.check(pair, p, 0).unwrap_err().kind,
            ErrorKind::TypeMismatch { .. }
        ));
    }

    // The cache lives for one call: universe parameters are re-checked.
    let sort_param = sort(&mut kernel, Level::Param(0));
    kernel.infer(sort_param, 1).unwrap();
    assert_eq!(
        kernel.infer(sort_param, 0).unwrap_err().kind,
        ErrorKind::UnboundUniverse(0)
    );
}

fn names(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Theorems are checked like definitions but never unfolded, and they must
/// state a proposition. A rejected theorem leaves the environment unchanged.
#[test]
fn theorems_are_opaque_and_must_state_propositions() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let type0 = sort(&mut kernel, Level::Zero.succ());
    kernel.declare_axiom("P", 0, prop).unwrap();
    let p_ty = constant(&mut kernel, "P", vec![]);
    kernel.declare_axiom("p", 0, p_ty).unwrap();
    let p = constant(&mut kernel, "p", vec![]);

    kernel.declare_theorem("t", 0, p_ty, p).unwrap();
    kernel.define("d", 0, p_ty, p).unwrap();
    let info = kernel.declaration("t").unwrap();
    assert_eq!(info.kind, DeclKind::Theorem);
    assert_eq!((info.ty, info.body), (p_ty, Some(p)));
    assert_eq!(kernel.declaration("d").unwrap().kind, DeclKind::Definition);
    assert_eq!(kernel.declaration("p").unwrap().kind, DeclKind::Axiom);
    assert!(kernel.declaration("missing").is_none());

    // δ unfolds the definition but not the theorem…
    let t = constant(&mut kernel, "t", vec![]);
    let d = constant(&mut kernel, "d", vec![]);
    let normal = kernel.normalize(d, 0).unwrap();
    assert_eq!(kernel.term(normal), kernel.term(p));
    let normal = kernel.normalize(t, 0).unwrap();
    assert_eq!(kernel.term(normal), kernel.term(t));
    // …and proof irrelevance still identifies it with any other proof of `P`.
    assert!(kernel.definitionally_equal(t, p, 0).unwrap());

    // The statement must be a proposition.
    kernel.declare_axiom("A", 0, type0).unwrap();
    let a_ty = constant(&mut kernel, "A", vec![]);
    kernel.declare_axiom("a", 0, a_ty).unwrap();
    let a = constant(&mut kernel, "a", vec![]);
    let error = kernel.declare_theorem("bad", 0, a_ty, a).unwrap_err();
    assert!(
        matches!(error.kind, ErrorKind::TheoremNotProp { .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains("must state a proposition"));
    assert!(kernel.declaration("bad").is_none());
    // A wrong proof is a type error, as for definitions.
    let error = kernel.declare_theorem("wrong", 0, p_ty, a).unwrap_err();
    assert!(matches!(error.kind, ErrorKind::TypeMismatch { .. }));
}

/// `axioms_of` lists the axioms a declaration depends on, through its type,
/// its body, and other declarations — what `@formal` reports as
/// axiom-dependent.
#[test]
fn tracks_the_axioms_a_declaration_depends_on() {
    let mut kernel = Kernel::new();
    let prop = sort(&mut kernel, Level::Zero);
    let sort_u = sort(&mut kernel, Level::Param(0));
    let [v0, v1] = vars(&mut kernel);
    let id_ty = bind(&mut kernel, &[sort_u, v0], v1, pi);
    let id_body = bind(&mut kernel, &[sort_u, v0], v0, lam);
    kernel.define("id", 1, id_ty, id_body).unwrap();
    assert_eq!(kernel.axioms_of("id"), Some(&BTreeSet::new()));

    kernel.declare_axiom("P", 0, prop).unwrap();
    let p_ty = constant(&mut kernel, "P", vec![]);
    kernel.declare_axiom("p", 0, p_ty).unwrap();
    assert_eq!(kernel.axioms_of("P"), Some(&names(&["P"])));
    assert_eq!(kernel.axioms_of("p"), Some(&names(&["P", "p"])));

    // A theorem proved with `id P p` depends on `P` and `p`, not on `id`.
    let id = constant(&mut kernel, "id", vec![Level::Zero]);
    let id_p = app(&mut kernel, id, p_ty);
    let p = constant(&mut kernel, "p", vec![]);
    let proof = app(&mut kernel, id_p, p);
    kernel.declare_theorem("t", 0, p_ty, proof).unwrap();
    assert_eq!(kernel.axioms_of("t"), Some(&names(&["P", "p"])));

    // Dependencies propagate through other declarations.
    let t = constant(&mut kernel, "t", vec![]);
    kernel.define("u", 0, p_ty, t).unwrap();
    assert_eq!(kernel.axioms_of("u"), Some(&names(&["P", "p"])));

    // `P → P` is provable from no axiom other than `P` in its statement.
    let p_to_p = pi(&mut kernel, p_ty, p_ty);
    let identity = lam(&mut kernel, p_ty, v0);
    kernel
        .declare_theorem("self_implication", 0, p_to_p, identity)
        .unwrap();
    assert_eq!(kernel.axioms_of("self_implication"), Some(&names(&["P"])));
    assert_eq!(kernel.axioms_of("missing"), None);
}
