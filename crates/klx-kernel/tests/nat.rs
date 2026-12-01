//! Natural number literals and accelerated arithmetic: literals are iterated
//! successors, only `Nat` with the expected shape has them, and only
//! definitions equal to the kernel's reference definitions compute in binary.

use klx_kernel::{ConstructorDecl, ErrorKind, InductiveDecl, Kernel, Level, NatOp, Term, TermId};

/// Terms with named variables, compiled to de Bruijn indices.
#[derive(Clone)]
enum E {
    V(&'static str),
    C(&'static str, Vec<Level>),
    S(Level),
    Lit(u128),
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
fn lit(n: u128) -> E {
    E::Lit(n)
}
fn one() -> Level {
    Level::Zero.succ()
}
fn ty() -> E {
    E::S(one())
}
fn app(function: E, args: impl IntoIterator<Item = E>) -> E {
    args.into_iter()
        .fold(function, |f, a| E::App(Box::new(f), Box::new(a)))
}
fn lam(name: &'static str, domain: E, body: E) -> E {
    E::Lam(name, Box::new(domain), Box::new(body))
}
fn arrow(domain: E, codomain: E) -> E {
    E::Pi("_", Box::new(domain), Box::new(codomain))
}
fn nat_ty() -> E {
    c("Nat")
}
fn bool_ty() -> E {
    c("Bool")
}
fn succ(n: E) -> E {
    app(c("Nat.succ"), [n])
}
fn unary(n: usize) -> E {
    (0..n).fold(c("Nat.zero"), |t, _| succ(t))
}
/// `Nat.rec.{1}(motive, zero, succ, major)`.
fn rec(motive: E, zero: E, step: E, major: E) -> E {
    app(E::C("Nat.rec", vec![one()]), [motive, zero, step, major])
}
fn bool_rec(motive: E, if_false: E, if_true: E, major: E) -> E {
    app(
        E::C("Bool.rec", vec![one()]),
        [motive, if_false, if_true, major],
    )
}
fn to_nat() -> E {
    lam("_", nat_ty(), nat_ty())
}
fn to_bool() -> E {
    lam("_", nat_ty(), bool_ty())
}
fn binary(body: E) -> E {
    lam("m", nat_ty(), lam("n", nat_ty(), body))
}
fn step(result: E, body: E) -> E {
    lam("k", nat_ty(), lam("ih", result, body))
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
            E::Lit(n) => Term::NatLit(*n),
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
    ctors: Vec<(&str, E)>,
) -> Result<(), klx_kernel::Error> {
    let ty = build(kernel, &ty());
    let constructors = ctors
        .into_iter()
        .map(|(n, t)| ConstructorDecl {
            name: n.into(),
            ty: build(kernel, &t),
        })
        .collect();
    kernel.declare_inductive(InductiveDecl {
        name: name.into(),
        universe_params: 0,
        num_params: 0,
        ty,
        constructors,
    })
}

fn declare_nat_and_bool(kernel: &mut Kernel) {
    inductive(
        kernel,
        "Nat",
        vec![
            ("Nat.zero", nat_ty()),
            ("Nat.succ", arrow(nat_ty(), nat_ty())),
        ],
    )
    .unwrap();
    inductive(
        kernel,
        "Bool",
        vec![("Bool.false", bool_ty()), ("Bool.true", bool_ty())],
    )
    .unwrap();
}

fn define(kernel: &mut Kernel, name: &str, ty: E, body: E) {
    let ty = build(kernel, &ty);
    let body = build(kernel, &body);
    kernel.define(name, 0, ty, body).unwrap();
}

fn nat2() -> E {
    arrow(nat_ty(), arrow(nat_ty(), nat_ty()))
}
fn nat2_bool() -> E {
    arrow(nat_ty(), arrow(nat_ty(), bool_ty()))
}

/// The standard library's operations, under `prefix` (`""` or `"slow."`),
/// each defined from the previous ones as in `std:naturals`.
fn define_operations(kernel: &mut Kernel, prefix: &'static str) {
    let name = |n: &str| -> &'static str { Box::leak(format!("{prefix}{n}").into_boxed_str()) };
    define(
        kernel,
        name("add"),
        nat2(),
        binary(rec(to_nat(), v("m"), step(nat_ty(), succ(v("ih"))), v("n"))),
    );
    define(
        kernel,
        name("pred"),
        arrow(nat_ty(), nat_ty()),
        lam(
            "n",
            nat_ty(),
            rec(to_nat(), c("Nat.zero"), step(nat_ty(), v("k")), v("n")),
        ),
    );
    define(
        kernel,
        name("sub"),
        nat2(),
        binary(rec(
            to_nat(),
            v("m"),
            step(nat_ty(), app(c(name("pred")), [v("ih")])),
            v("n"),
        )),
    );
    define(
        kernel,
        name("mul"),
        nat2(),
        binary(rec(
            to_nat(),
            c("Nat.zero"),
            step(nat_ty(), app(c(name("add")), [v("ih"), v("m")])),
            v("n"),
        )),
    );
    define(kernel, name("one"), nat_ty(), succ(c("Nat.zero")));
    define(
        kernel,
        name("pow"),
        nat2(),
        binary(rec(
            to_nat(),
            c(name("one")),
            step(nat_ty(), app(c(name("mul")), [v("ih"), v("m")])),
            v("n"),
        )),
    );
    let fun = arrow(nat_ty(), bool_ty());
    define(
        kernel,
        name("lebFrom"),
        arrow(nat_ty(), fun.clone()),
        lam(
            "m",
            nat_ty(),
            rec(
                lam("_", nat_ty(), fun.clone()),
                lam("k", nat_ty(), c("Bool.true")),
                lam(
                    "k",
                    nat_ty(),
                    lam(
                        "smaller",
                        fun.clone(),
                        lam(
                            "b",
                            nat_ty(),
                            rec(
                                to_bool(),
                                c("Bool.false"),
                                lam(
                                    "j",
                                    nat_ty(),
                                    lam("ih", bool_ty(), app(v("smaller"), [v("j")])),
                                ),
                                v("b"),
                            ),
                        ),
                    ),
                ),
                v("m"),
            ),
        ),
    );
    define(
        kernel,
        name("leb"),
        nat2_bool(),
        binary(app(c(name("lebFrom")), [v("m"), v("n")])),
    );
    define(
        kernel,
        name("ite"),
        arrow(bool_ty(), arrow(bool_ty(), arrow(bool_ty(), bool_ty()))),
        lam(
            "b",
            bool_ty(),
            lam(
                "yes",
                bool_ty(),
                lam(
                    "no",
                    bool_ty(),
                    bool_rec(lam("_", bool_ty(), bool_ty()), v("no"), v("yes"), v("b")),
                ),
            ),
        ),
    );
    define(
        kernel,
        name("eqb"),
        nat2_bool(),
        binary(app(
            c(name("ite")),
            [
                app(c(name("leb")), [v("m"), v("n")]),
                app(c(name("leb")), [v("n"), v("m")]),
                c("Bool.false"),
            ],
        )),
    );
    define(
        kernel,
        name("beq"),
        nat2_bool(),
        lam(
            "x",
            nat_ty(),
            rec(
                lam("_", nat_ty(), fun.clone()),
                lam(
                    "y",
                    nat_ty(),
                    rec(
                        to_bool(),
                        c("Bool.true"),
                        step(bool_ty(), c("Bool.false")),
                        v("y"),
                    ),
                ),
                lam(
                    "m",
                    nat_ty(),
                    lam(
                        "ih_m",
                        fun,
                        lam(
                            "y",
                            nat_ty(),
                            rec(
                                to_bool(),
                                c("Bool.false"),
                                lam(
                                    "n",
                                    nat_ty(),
                                    lam("ih_n", bool_ty(), app(v("ih_m"), [v("n")])),
                                ),
                                v("y"),
                            ),
                        ),
                    ),
                ),
                v("x"),
            ),
        ),
    );
}

fn equal(kernel: &mut Kernel, left: &E, right: &E) -> bool {
    let left = build(kernel, left);
    let right = build(kernel, right);
    kernel.definitionally_equal(left, right, 0).unwrap()
}

fn accelerated_kernel() -> Kernel {
    let mut kernel = Kernel::new();
    declare_nat_and_bool(&mut kernel);
    define_operations(&mut kernel, "");
    define_operations(&mut kernel, "slow.");
    let expected = [
        ("add", NatOp::Add),
        ("sub", NatOp::Sub),
        ("mul", NatOp::Mul),
        ("pow", NatOp::Pow),
        ("leb", NatOp::Leb),
        ("eqb", NatOp::Eqb),
        ("beq", NatOp::Beq),
    ];
    for (name, op) in expected {
        assert_eq!(kernel.register_nat_op(name), Ok(op), "{name}");
    }
    kernel
}

#[test]
fn literals_are_iterated_successors() {
    let mut kernel = Kernel::new();
    declare_nat_and_bool(&mut kernel);
    for n in [0, 1, 3, 7] {
        assert!(equal(&mut kernel, &lit(n), &unary(n as usize)), "{n}");
        assert!(!equal(&mut kernel, &lit(n), &unary(n as usize + 1)), "{n}");
        assert!(!equal(&mut kernel, &lit(n + 1), &lit(n)), "{n}");
    }
    let three = build(&mut kernel, &lit(3));
    let ty = kernel.infer(three, 0).unwrap();
    assert_eq!(
        kernel.term(ty),
        Some(&Term::Const {
            name: "Nat".into(),
            levels: vec![]
        })
    );
    // ι-reduction sees a constructor in a literal: `pred 5 ≡ 4` without acceleration.
    define_operations(&mut kernel, "");
    assert!(equal(&mut kernel, &app(c("pred"), [lit(5)]), &lit(4)));
    assert!(equal(
        &mut kernel,
        &app(c("add"), [lit(2), lit(3)]),
        &lit(5)
    ));
    // A literal under a successor: `succ 4 ≡ 5`.
    assert!(equal(&mut kernel, &succ(lit(4)), &lit(5)));
}

#[test]
fn literals_need_nat_with_its_exact_shape() {
    let mut kernel = Kernel::new();
    let three = build(&mut kernel, &lit(3));
    let error = kernel.infer(three, 0).unwrap_err();
    assert_eq!(error.kind, ErrorKind::NatLiteralsUnavailable);

    // Constructors in the other order would make `0` mean `succ`.
    let mut swapped = Kernel::new();
    inductive(
        &mut swapped,
        "Nat",
        vec![
            ("Nat.succ", arrow(nat_ty(), nat_ty())),
            ("Nat.zero", nat_ty()),
        ],
    )
    .unwrap();
    assert!(!swapped.nat_literals_available());

    // An extra constructor makes literals not cover the type.
    let mut extra = Kernel::new();
    inductive(
        &mut extra,
        "Nat",
        vec![
            ("Nat.zero", nat_ty()),
            ("Nat.succ", arrow(nat_ty(), nat_ty())),
            ("Nat.omega", nat_ty()),
        ],
    )
    .unwrap();
    assert!(!extra.nat_literals_available());
    let three = build(&mut extra, &lit(3));
    assert_eq!(
        extra.infer(three, 0).unwrap_err().kind,
        ErrorKind::NatLiteralsUnavailable
    );
}

#[test]
fn accelerated_operations_compute_in_binary() {
    let mut kernel = accelerated_kernel();
    let cases: [(&'static str, u128, u128, E); 9] = [
        (
            "add",
            1_000_000_000_000,
            2_000_000_000_000,
            lit(3_000_000_000_000),
        ),
        ("mul", 1_000_000, 1_000_000, lit(1_000_000_000_000)),
        ("sub", 3, 5, lit(0)),
        ("sub", 1_000_000, 1, lit(999_999)),
        ("pow", 2, 100, lit(1 << 100)),
        ("leb", 5, 3, c("Bool.false")),
        ("leb", 1_000_000, 1_000_000, c("Bool.true")),
        ("eqb", 7_000_000, 7_000_000, c("Bool.true")),
        ("beq", 7_000_000, 7_000_001, c("Bool.false")),
    ];
    for (name, m, n, expected) in cases {
        let call = app(c(name), [lit(m), lit(n)]);
        assert!(equal(&mut kernel, &call, &expected), "{name}({m}, {n})");
    }
    assert!(!equal(
        &mut kernel,
        &app(c("mul"), [lit(1_000_000), lit(1_000_000)]),
        &lit(1_000_000_000_001)
    ));
    // Unary arguments count as numbers too.
    assert!(equal(
        &mut kernel,
        &app(c("add"), [unary(2), succ(lit(999))]),
        &lit(1002)
    ));
}

#[test]
fn accelerated_operations_agree_with_their_definitions() {
    let mut kernel = accelerated_kernel();
    for name in ["add", "sub", "mul", "pow", "leb", "eqb", "beq"] {
        let slow: &'static str = Box::leak(format!("slow.{name}").into_boxed_str());
        for m in 0..5 {
            for n in 0..5 {
                let fast = app(c(name), [lit(m), lit(n)]);
                let reference = app(c(slow), [unary(m as usize), unary(n as usize)]);
                assert!(equal(&mut kernel, &fast, &reference), "{name}({m}, {n})");
            }
        }
    }
}

#[test]
fn accelerated_operations_unfold_on_variables() {
    let mut kernel = accelerated_kernel();
    // `n + 1 ≡ succ n` and `leb 0 n ≡ true` still hold by δ and ι.
    let plus_one = lam("n", nat_ty(), app(c("add"), [v("n"), lit(1)]));
    assert!(equal(
        &mut kernel,
        &plus_one,
        &lam("n", nat_ty(), succ(v("n")))
    ));
    let zero_le = lam("n", nat_ty(), app(c("leb"), [lit(0), v("n")]));
    assert!(equal(
        &mut kernel,
        &zero_le,
        &lam("n", nat_ty(), c("Bool.true"))
    ));
    // A partial application stays a function.
    let add_two = app(c("add"), [lit(2)]);
    assert!(equal(
        &mut kernel,
        &add_two,
        &lam("n", nat_ty(), app(c("slow.add"), [lit(2), v("n")]))
    ));
}

#[test]
fn impostors_are_not_accelerated() {
    let mut kernel = Kernel::new();
    declare_nat_and_bool(&mut kernel);
    // Adds two per step: computing it in binary as `+` would prove `1 + 1 = 2`
    // for a function whose value is 3.
    define(
        &mut kernel,
        "double_add",
        nat2(),
        binary(rec(
            to_nat(),
            v("m"),
            step(nat_ty(), succ(succ(v("ih")))),
            v("n"),
        )),
    );
    define(&mut kernel, "first", nat2(), binary(v("m")));
    define(&mut kernel, "always", nat2_bool(), binary(c("Bool.true")));
    for name in ["double_add", "first", "always"] {
        let error = kernel.register_nat_op(name).unwrap_err();
        assert!(
            matches!(&error.kind, ErrorKind::InvalidNatOperation { name: found, .. } if found == name),
            "{name}: {error}"
        );
    }
    let axiom_ty = build(&mut kernel, &nat2());
    kernel.declare_axiom("opaque_add", 0, axiom_ty).unwrap();
    assert!(kernel.register_nat_op("opaque_add").is_err());
    assert!(kernel.register_nat_op("missing").is_err());
    // Nothing was registered, so `double_add 1 1` is still 3.
    assert!(equal(
        &mut kernel,
        &app(c("double_add"), [lit(1), lit(1)]),
        &lit(3)
    ));
    assert_eq!(kernel.nat_op("double_add"), None);
}

#[test]
fn operations_need_nat_and_bool() {
    let mut kernel = Kernel::new();
    inductive(
        &mut kernel,
        "Nat",
        vec![
            ("Nat.zero", nat_ty()),
            ("Nat.succ", arrow(nat_ty(), nat_ty())),
        ],
    )
    .unwrap();
    // `Bool` with its constructors swapped: `leb` would answer the opposite.
    inductive(
        &mut kernel,
        "Bool",
        vec![("Bool.true", bool_ty()), ("Bool.false", bool_ty())],
    )
    .unwrap();
    define_operations(&mut kernel, "");
    assert_eq!(kernel.register_nat_op("add"), Ok(NatOp::Add));
    assert!(kernel.register_nat_op("leb").is_err());
}
