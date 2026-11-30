//! Inductive families: Nat, Eq, Or, False, And, Vec; ι-reduction; proofs by
//! induction; and rejection of malformed declarations.

use std::collections::BTreeSet;

use klx_kernel::{
    ConstructorDecl, DeclKind, ErrorKind, InductiveDecl, Kernel, Level, Term, TermId,
};

/// Terms with named variables, compiled to de Bruijn indices.
#[derive(Clone)]
enum E {
    V(&'static str),
    C(&'static str, Vec<Level>),
    S(Level),
    App(Box<E>, Box<E>),
    Lam(&'static str, Box<E>, Box<E>),
    Pi(&'static str, Box<E>, Box<E>),
}

fn v(name: &'static str) -> E {
    E::V(name)
}
fn c(name: &'static str) -> E {
    E::C(name, vec![])
}
fn cl(name: &'static str, levels: Vec<Level>) -> E {
    E::C(name, levels)
}
fn sort(level: Level) -> E {
    E::S(level)
}
fn prop() -> E {
    sort(Level::Zero)
}
fn ty() -> E {
    sort(one())
}
fn one() -> Level {
    Level::Zero.succ()
}
fn app(function: E, args: impl IntoIterator<Item = E>) -> E {
    args.into_iter()
        .fold(function, |f, a| E::App(Box::new(f), Box::new(a)))
}
fn lam(name: &'static str, domain: E, body: E) -> E {
    E::Lam(name, Box::new(domain), Box::new(body))
}
fn pi(name: &'static str, domain: E, body: E) -> E {
    E::Pi(name, Box::new(domain), Box::new(body))
}
fn arrow(domain: E, codomain: E) -> E {
    pi("_", domain, codomain)
}

fn build(kernel: &mut Kernel, e: &E) -> TermId {
    fn go(kernel: &mut Kernel, e: &E, scope: &mut Vec<&'static str>) -> TermId {
        let term = match e {
            E::V(name) => {
                let position = scope
                    .iter()
                    .rposition(|n| n == name)
                    .unwrap_or_else(|| panic!("unbound `{name}`"));
                Term::Var(scope.len() - 1 - position)
            }
            E::C(name, levels) => Term::Const {
                name: (*name).into(),
                levels: levels.clone(),
            },
            E::S(level) => Term::Sort(level.clone()),
            E::App(f, a) => Term::App {
                function: go(kernel, f, scope),
                argument: go(kernel, a, scope),
            },
            E::Lam(name, domain, body) | E::Pi(name, domain, body) => {
                let domain_id = go(kernel, domain, scope);
                scope.push(name);
                let body_id = go(kernel, body, scope);
                scope.pop();
                if matches!(e, E::Lam(..)) {
                    Term::Lam {
                        domain: domain_id,
                        body: body_id,
                    }
                } else {
                    Term::Pi {
                        domain: domain_id,
                        codomain: body_id,
                    }
                }
            }
        };
        kernel.alloc(term)
    }
    go(kernel, e, &mut Vec::new())
}

fn inductive(
    kernel: &mut Kernel,
    name: &str,
    universe_params: usize,
    num_params: usize,
    ty: E,
    ctors: Vec<(&str, E)>,
) -> Result<(), klx_kernel::Error> {
    let ty = build(kernel, &ty);
    let constructors = ctors
        .into_iter()
        .map(|(n, t)| ConstructorDecl {
            name: n.into(),
            ty: build(kernel, &t),
        })
        .collect();
    kernel.declare_inductive(InductiveDecl {
        name: name.into(),
        universe_params,
        num_params,
        ty,
        constructors,
    })
}

fn nat(kernel: &mut Kernel) {
    inductive(
        kernel,
        "Nat",
        0,
        0,
        ty(),
        vec![
            ("Nat.zero", c("Nat")),
            ("Nat.succ", arrow(c("Nat"), c("Nat"))),
        ],
    )
    .unwrap();
}

fn numeral(n: usize) -> E {
    (0..n).fold(c("Nat.zero"), |t, _| app(c("Nat.succ"), [t]))
}

/// `add m n` by recursion on `n`: `m + 0 = m`, `m + succ k = succ (m + k)`.
fn define_add(kernel: &mut Kernel) {
    let add_ty = build(kernel, &arrow(c("Nat"), arrow(c("Nat"), c("Nat"))));
    let add = build(
        kernel,
        &lam(
            "m",
            c("Nat"),
            lam(
                "n",
                c("Nat"),
                app(
                    cl("Nat.rec", vec![one()]),
                    [
                        lam("_", c("Nat"), c("Nat")),
                        v("m"),
                        lam(
                            "k",
                            c("Nat"),
                            lam("ih", c("Nat"), app(c("Nat.succ"), [v("ih")])),
                        ),
                        v("n"),
                    ],
                ),
            ),
        ),
    );
    kernel.define("add", 0, add_ty, add).unwrap();
}

fn eq(kernel: &mut Kernel) {
    // Eq.{u} : Π {α : Sort u} (a : α), α → Prop  (params α a, index b)
    let u = || sort(Level::Param(0));
    inductive(
        kernel,
        "Eq",
        1,
        2,
        pi("α", u(), pi("a", v("α"), arrow(v("α"), prop()))),
        vec![(
            "Eq.refl",
            pi(
                "α",
                u(),
                pi(
                    "a",
                    v("α"),
                    app(cl("Eq", vec![Level::Param(0)]), [v("α"), v("a"), v("a")]),
                ),
            ),
        )],
    )
    .unwrap();
}

/// `Eq Nat a b`.
fn eq_nat(a: E, b: E) -> E {
    app(cl("Eq", vec![one()]), [c("Nat"), a, b])
}

#[test]
fn nat_recursor_has_the_expected_type() {
    let mut kernel = Kernel::new();
    nat(&mut kernel);
    assert_eq!(kernel.declaration("Nat").unwrap().kind, DeclKind::Inductive);
    assert_eq!(
        kernel.declaration("Nat.succ").unwrap().kind,
        DeclKind::Constructor
    );
    let rec = kernel.declaration("Nat.rec").unwrap();
    assert_eq!(rec.kind, DeclKind::Recursor);
    assert_eq!(rec.universe_params, 1);
    assert_eq!(kernel.recursor_of("Nat"), Some("Nat.rec"));
    assert_eq!(kernel.large_elimination("Nat"), Some(true));

    // Π (motive : Nat → Sort u) (z : motive zero)
    //   (s : Π (n : Nat), motive n → motive (succ n)) (t : Nat), motive t
    let motive_sort = sort(Level::Param(0));
    let expected = build(
        &mut kernel,
        &pi(
            "motive",
            arrow(c("Nat"), motive_sort),
            pi(
                "z",
                app(v("motive"), [c("Nat.zero")]),
                pi(
                    "s",
                    pi(
                        "n",
                        c("Nat"),
                        arrow(
                            app(v("motive"), [v("n")]),
                            app(v("motive"), [app(c("Nat.succ"), [v("n")])]),
                        ),
                    ),
                    pi("t", c("Nat"), app(v("motive"), [v("t")])),
                ),
            ),
        ),
    );
    assert!(kernel.definitionally_equal(rec.ty, expected, 1).unwrap());
}

#[test]
fn recursion_on_nat_computes_by_iota_reduction() {
    let mut kernel = Kernel::new();
    nat(&mut kernel);
    define_add(&mut kernel);

    let sum = build(&mut kernel, &app(c("add"), [numeral(2), numeral(3)]));
    let five = build(&mut kernel, &numeral(5));
    let nat_ty = build(&mut kernel, &c("Nat"));
    kernel.check(sum, nat_ty, 0).unwrap();
    assert!(kernel.definitionally_equal(sum, five, 0).unwrap());
    let normal = kernel.normalize(sum, 0).unwrap();
    assert_eq!(
        kernel.display_term(normal).to_string(),
        kernel.display_term(five).to_string()
    );
    let four = build(&mut kernel, &numeral(4));
    assert!(!kernel.definitionally_equal(sum, four, 0).unwrap());

    // `n + 0 ≡ n` by computation, for a variable `n`; `0 + n` is stuck.
    let add_zero = build(
        &mut kernel,
        &lam("n", c("Nat"), app(c("add"), [v("n"), c("Nat.zero")])),
    );
    let zero_add = build(
        &mut kernel,
        &lam("n", c("Nat"), app(c("add"), [c("Nat.zero"), v("n")])),
    );
    let identity = build(&mut kernel, &lam("n", c("Nat"), v("n")));
    assert!(kernel.definitionally_equal(add_zero, identity, 0).unwrap());
    assert!(!kernel.definitionally_equal(zero_add, identity, 0).unwrap());

    // Predecessor ignores its induction hypothesis (built lazily, never forced).
    let pred_ty = build(&mut kernel, &arrow(c("Nat"), c("Nat")));
    let pred = build(
        &mut kernel,
        &lam(
            "n",
            c("Nat"),
            app(
                cl("Nat.rec", vec![one()]),
                [
                    lam("_", c("Nat"), c("Nat")),
                    c("Nat.zero"),
                    lam("k", c("Nat"), lam("_", c("Nat"), v("k"))),
                    v("n"),
                ],
            ),
        ),
    );
    kernel.define("pred", 0, pred_ty, pred).unwrap();
    let pred_20 = build(&mut kernel, &app(c("pred"), [numeral(20)]));
    let nineteen = build(&mut kernel, &numeral(19));
    assert!(kernel.definitionally_equal(pred_20, nineteen, 0).unwrap());
}

/// The Phase 3 milestone: `n + 0 = n` and `0 + n = n`, the latter by
/// induction on `n` with `Eq.rec` for the congruence step — and no axioms.
#[test]
fn proves_add_zero_and_zero_add_by_induction() {
    let mut kernel = Kernel::new();
    nat(&mut kernel);
    define_add(&mut kernel);
    eq(&mut kernel);
    assert_eq!(kernel.large_elimination("Eq"), Some(true));
    let refl = |a: E| app(cl("Eq.refl", vec![one()]), [c("Nat"), a]);

    // add_zero : Π n, n + 0 = n   — by computation.
    let statement = build(
        &mut kernel,
        &pi(
            "n",
            c("Nat"),
            eq_nat(app(c("add"), [v("n"), c("Nat.zero")]), v("n")),
        ),
    );
    let proof = build(&mut kernel, &lam("n", c("Nat"), refl(v("n"))));
    kernel
        .declare_theorem("add_zero", 0, statement, proof)
        .unwrap();

    // congr_succ : Π a b, a = b → succ a = succ b   — by Eq.rec.
    let statement = build(
        &mut kernel,
        &pi(
            "a",
            c("Nat"),
            pi(
                "b",
                c("Nat"),
                arrow(
                    eq_nat(v("a"), v("b")),
                    eq_nat(app(c("Nat.succ"), [v("a")]), app(c("Nat.succ"), [v("b")])),
                ),
            ),
        ),
    );
    let proof = build(
        &mut kernel,
        &lam(
            "a",
            c("Nat"),
            lam(
                "b",
                c("Nat"),
                lam(
                    "h",
                    eq_nat(v("a"), v("b")),
                    app(
                        cl("Eq.rec", vec![one(), Level::Zero]),
                        [
                            c("Nat"),
                            v("a"),
                            lam(
                                "b'",
                                c("Nat"),
                                lam(
                                    "_",
                                    eq_nat(v("a"), v("b'")),
                                    eq_nat(
                                        app(c("Nat.succ"), [v("a")]),
                                        app(c("Nat.succ"), [v("b'")]),
                                    ),
                                ),
                            ),
                            refl(app(c("Nat.succ"), [v("a")])),
                            v("b"),
                            v("h"),
                        ],
                    ),
                ),
            ),
        ),
    );
    kernel
        .declare_theorem("congr_succ", 0, statement, proof)
        .unwrap();

    // zero_add : Π n, 0 + n = n   — by induction on n.
    let statement = build(
        &mut kernel,
        &pi(
            "n",
            c("Nat"),
            eq_nat(app(c("add"), [c("Nat.zero"), v("n")]), v("n")),
        ),
    );
    let proof = build(
        &mut kernel,
        &lam(
            "n",
            c("Nat"),
            app(
                cl("Nat.rec", vec![Level::Zero]),
                [
                    lam(
                        "k",
                        c("Nat"),
                        eq_nat(app(c("add"), [c("Nat.zero"), v("k")]), v("k")),
                    ),
                    refl(c("Nat.zero")),
                    lam(
                        "k",
                        c("Nat"),
                        lam(
                            "ih",
                            eq_nat(app(c("add"), [c("Nat.zero"), v("k")]), v("k")),
                            app(
                                c("congr_succ"),
                                [app(c("add"), [c("Nat.zero"), v("k")]), v("k"), v("ih")],
                            ),
                        ),
                    ),
                    v("n"),
                ],
            ),
        ),
    );
    kernel
        .declare_theorem("zero_add", 0, statement, proof)
        .unwrap();
    assert_eq!(kernel.axioms_of("zero_add"), Some(&BTreeSet::new()));

    // A wrong induction step is rejected: `ih` alone does not prove the step.
    let bad = build(
        &mut kernel,
        &lam(
            "n",
            c("Nat"),
            app(
                cl("Nat.rec", vec![Level::Zero]),
                [
                    lam(
                        "k",
                        c("Nat"),
                        eq_nat(app(c("add"), [c("Nat.zero"), v("k")]), v("k")),
                    ),
                    refl(c("Nat.zero")),
                    lam(
                        "k",
                        c("Nat"),
                        lam(
                            "ih",
                            eq_nat(app(c("add"), [c("Nat.zero"), v("k")]), v("k")),
                            v("ih"),
                        ),
                    ),
                    v("n"),
                ],
            ),
        ),
    );
    let error = kernel
        .declare_theorem("bad_zero_add", 0, statement, bad)
        .unwrap_err();
    assert!(
        matches!(error.kind, ErrorKind::TypeMismatch { .. }),
        "{error}"
    );
}

/// Indexed family with a recursive field: `Vec A n`, and `length` by recursion.
#[test]
fn indexed_families_compute_with_index_arguments() {
    let mut kernel = Kernel::new();
    nat(&mut kernel);
    let vec_of = |a: E, n: E| app(c("Vec"), [a, n]);
    inductive(
        &mut kernel,
        "Vec",
        0,
        1,
        pi("A", ty(), arrow(c("Nat"), ty())),
        vec![
            ("Vec.nil", pi("A", ty(), vec_of(v("A"), c("Nat.zero")))),
            (
                "Vec.cons",
                pi(
                    "A",
                    ty(),
                    pi(
                        "n",
                        c("Nat"),
                        pi(
                            "a",
                            v("A"),
                            pi(
                                "tail",
                                vec_of(v("A"), v("n")),
                                vec_of(v("A"), app(c("Nat.succ"), [v("n")])),
                            ),
                        ),
                    ),
                ),
            ),
        ],
    )
    .unwrap();

    // length A n v = Vec.rec A (λ _ _. Nat) zero (λ n a tail ih. succ ih) n v
    let length_ty = build(
        &mut kernel,
        &pi(
            "A",
            ty(),
            pi("n", c("Nat"), arrow(vec_of(v("A"), v("n")), c("Nat"))),
        ),
    );
    let length = build(
        &mut kernel,
        &lam(
            "A",
            ty(),
            lam(
                "n",
                c("Nat"),
                lam(
                    "v",
                    vec_of(v("A"), v("n")),
                    app(
                        cl("Vec.rec", vec![one()]),
                        [
                            v("A"),
                            lam("m", c("Nat"), lam("_", vec_of(v("A"), v("m")), c("Nat"))),
                            c("Nat.zero"),
                            lam(
                                "m",
                                c("Nat"),
                                lam(
                                    "a",
                                    v("A"),
                                    lam(
                                        "tail",
                                        vec_of(v("A"), v("m")),
                                        lam("ih", c("Nat"), app(c("Nat.succ"), [v("ih")])),
                                    ),
                                ),
                            ),
                            v("n"),
                            v("v"),
                        ],
                    ),
                ),
            ),
        ),
    );
    kernel.define("length", 0, length_ty, length).unwrap();

    // [zero, zero, zero] : Vec Nat 3
    let cons = |n: usize, tail: E| app(c("Vec.cons"), [c("Nat"), numeral(n), c("Nat.zero"), tail]);
    let three = cons(2, cons(1, cons(0, app(c("Vec.nil"), [c("Nat")]))));
    let term = build(
        &mut kernel,
        &app(c("length"), [c("Nat"), numeral(3), three]),
    );
    let expected = build(&mut kernel, &numeral(3));
    let nat_ty = build(&mut kernel, &c("Nat"));
    kernel.check(term, nat_ty, 0).unwrap();
    assert!(kernel.definitionally_equal(term, expected, 0).unwrap());

    // The index is checked: a 3-element vector is not a `Vec Nat 2`.
    let wrong = build(
        &mut kernel,
        &app(
            c("length"),
            [
                c("Nat"),
                numeral(2),
                cons(2, cons(1, cons(0, app(c("Vec.nil"), [c("Nat")])))),
            ],
        ),
    );
    assert!(matches!(
        kernel.check(wrong, nat_ty, 0).unwrap_err().kind,
        ErrorKind::TypeMismatch { .. }
    ));
}

/// Propositions eliminate only into `Prop`, except syntactic subsingletons.
#[test]
fn propositions_eliminate_into_prop_unless_subsingletons() {
    let mut kernel = Kernel::new();
    nat(&mut kernel);
    inductive(&mut kernel, "False", 0, 0, prop(), vec![]).unwrap();
    inductive(
        &mut kernel,
        "And",
        0,
        2,
        pi("A", prop(), pi("B", prop(), prop())),
        vec![(
            "And.intro",
            pi(
                "A",
                prop(),
                pi(
                    "B",
                    prop(),
                    arrow(v("A"), arrow(v("B"), app(c("And"), [v("A"), v("B")]))),
                ),
            ),
        )],
    )
    .unwrap();
    inductive(
        &mut kernel,
        "Or",
        0,
        2,
        pi("A", prop(), pi("B", prop(), prop())),
        vec![
            (
                "Or.inl",
                pi(
                    "A",
                    prop(),
                    pi("B", prop(), arrow(v("A"), app(c("Or"), [v("A"), v("B")]))),
                ),
            ),
            (
                "Or.inr",
                pi(
                    "A",
                    prop(),
                    pi("B", prop(), arrow(v("B"), app(c("Or"), [v("A"), v("B")]))),
                ),
            ),
        ],
    )
    .unwrap();
    // ∃ n : Nat, P n — its witness is data, so no large elimination.
    inductive(
        &mut kernel,
        "Exists",
        0,
        1,
        pi("P", arrow(c("Nat"), prop()), prop()),
        vec![(
            "Exists.intro",
            pi(
                "P",
                arrow(c("Nat"), prop()),
                pi(
                    "w",
                    c("Nat"),
                    arrow(app(v("P"), [v("w")]), app(c("Exists"), [v("P")])),
                ),
            ),
        )],
    )
    .unwrap();

    assert_eq!(kernel.large_elimination("False"), Some(true));
    assert_eq!(kernel.large_elimination("And"), Some(true));
    assert_eq!(kernel.large_elimination("Or"), Some(false));
    assert_eq!(kernel.large_elimination("Exists"), Some(false));
    assert_eq!(kernel.declaration("Or.rec").unwrap().universe_params, 0);
    assert_eq!(kernel.declaration("False.rec").unwrap().universe_params, 1);

    // `Or.rec` with a motive into `Type` does not type-check.
    let bad = build(
        &mut kernel,
        &lam(
            "A",
            prop(),
            lam(
                "B",
                prop(),
                lam(
                    "h",
                    app(c("Or"), [v("A"), v("B")]),
                    app(
                        c("Or.rec"),
                        [
                            v("A"),
                            v("B"),
                            lam("_", app(c("Or"), [v("A"), v("B")]), c("Nat")),
                            lam("_", v("A"), c("Nat.zero")),
                            lam("_", v("B"), c("Nat.zero")),
                            v("h"),
                        ],
                    ),
                ),
            ),
        ),
    );
    assert!(matches!(
        kernel.infer(bad, 0).unwrap_err().kind,
        ErrorKind::TypeMismatch { .. }
    ));

    // `False.rec` proves anything (ex falso), into any universe.
    let ex_falso_ty = build(&mut kernel, &arrow(c("False"), c("Nat")));
    let ex_falso = build(
        &mut kernel,
        &lam(
            "h",
            c("False"),
            app(
                cl("False.rec", vec![one()]),
                [lam("_", c("False"), c("Nat")), v("h")],
            ),
        ),
    );
    kernel.define("ex_falso", 0, ex_falso_ty, ex_falso).unwrap();
}

fn reason(error: &klx_kernel::Error) -> String {
    match &error.kind {
        ErrorKind::InvalidInductive { reason, .. } => reason.clone(),
        other => panic!("expected InvalidInductive, got {other:?}"),
    }
}

/// Malformed declarations are rejected and leave the environment unchanged.
#[test]
fn rejects_malformed_inductive_declarations() {
    let mut kernel = Kernel::new();
    nat(&mut kernel);

    // Not strictly positive: `Bad` occurs to the left of an arrow.
    let error = inductive(
        &mut kernel,
        "Bad",
        0,
        0,
        ty(),
        vec![("Bad.mk", arrow(arrow(c("Bad"), c("Nat")), c("Bad")))],
    )
    .unwrap_err();
    assert!(reason(&error).contains("strict positivity"), "{error}");
    assert!(kernel.declaration("Bad").is_none());
    assert!(kernel.declaration("Bad.mk").is_none());
    assert!(kernel.declaration("Bad.rec").is_none());

    // Functional recursive argument (W-type style): not supported yet.
    let error = inductive(
        &mut kernel,
        "Tree",
        0,
        0,
        ty(),
        vec![("Tree.node", arrow(arrow(c("Nat"), c("Tree")), c("Tree")))],
    )
    .unwrap_err();
    assert!(reason(&error).contains("functional"), "{error}");

    // A constructor must return the family.
    let error = inductive(
        &mut kernel,
        "Wrong",
        0,
        0,
        ty(),
        vec![("Wrong.mk", c("Nat"))],
    )
    .unwrap_err();
    assert!(reason(&error).contains("must return"), "{error}");

    // Parameters must be passed through unchanged and in order.
    let error = inductive(
        &mut kernel,
        "Pair",
        0,
        2,
        pi("A", ty(), pi("B", ty(), ty())),
        vec![(
            "Pair.swap",
            pi("A", ty(), pi("B", ty(), app(c("Pair"), [v("B"), v("A")]))),
        )],
    )
    .unwrap_err();
    assert!(reason(&error).contains("must return"), "{error}");

    // Universe: a `Type`-valued field does not fit in `Type`.
    let error = inductive(
        &mut kernel,
        "Big",
        0,
        0,
        ty(),
        vec![("Big.mk", arrow(ty(), c("Big")))],
    )
    .unwrap_err();
    assert!(reason(&error).contains("larger"), "{error}");
    // …but it does in `Prop` (impredicative), e.g. `∃ T : Type, True`-like.
    inductive(
        &mut kernel,
        "Small",
        0,
        0,
        prop(),
        vec![("Small.mk", arrow(ty(), c("Small")))],
    )
    .unwrap();

    // Names must be fresh.
    let error = inductive(&mut kernel, "Nat", 0, 0, ty(), vec![]).unwrap_err();
    assert!(matches!(error.kind, ErrorKind::DuplicateConstant(_)));
    let error = inductive(
        &mut kernel,
        "Twin",
        0,
        0,
        ty(),
        vec![("Twin.mk", c("Twin")), ("Twin.mk", c("Twin"))],
    )
    .unwrap_err();
    assert!(matches!(error.kind, ErrorKind::DuplicateConstant(_)));
    assert!(kernel.declaration("Twin").is_none());
}
