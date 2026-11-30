//! Kernel micro-benchmark mirroring `Bench.lean`: the same terms built
//! directly (no elaborator), timing `check` only.
//!
//! `cargo run --release -p klx-kernel --example bench_vs_lean`

use std::time::{Duration, Instant};

use klx_kernel::{Kernel, Level, Term, TermId};

fn sort(k: &mut Kernel, l: Level) -> TermId {
    k.alloc(Term::Sort(l))
}
fn pi(k: &mut Kernel, domain: TermId, codomain: TermId) -> TermId {
    k.alloc(Term::Pi { domain, codomain })
}
fn lam(k: &mut Kernel, domain: TermId, body: TermId) -> TermId {
    k.alloc(Term::Lam { domain, body })
}
fn app(k: &mut Kernel, function: TermId, argument: TermId) -> TermId {
    k.alloc(Term::App { function, argument })
}
fn constant(k: &mut Kernel, name: &str, levels: Vec<Level>) -> TermId {
    k.alloc(Term::Const {
        name: name.into(),
        levels,
    })
}

fn run(n: usize) -> (Duration, Duration) {
    let mut k = Kernel::new();
    k.set_stack_budget(400 << 20);
    let prop = sort(&mut k, Level::Zero);
    let sort_u = sort(&mut k, Level::Param(0));
    let v0 = k.alloc(Term::Var(0));
    let v1 = k.alloc(Term::Var(1));
    let inner_ty = pi(&mut k, v0, v1);
    let id_ty = pi(&mut k, sort_u, inner_ty);
    let inner = lam(&mut k, v0, v0);
    let id_body = lam(&mut k, sort_u, inner);
    k.define("id", 1, id_ty, id_body).unwrap();
    k.declare_axiom("P", 0, prop).unwrap();
    let p = constant(&mut k, "P", vec![]);
    k.declare_axiom("p", 0, p).unwrap();
    let id = constant(&mut k, "id", vec![Level::Zero]);
    let id_p = app(&mut k, id, p);
    let proof = constant(&mut k, "p", vec![]);
    let apps = (0..n).fold(proof, |t, _| app(&mut k, id_p, t));
    let lams = (0..n).fold(v0, |b, _| lam(&mut k, p, b));
    let lams_ty = (0..n).fold(p, |b, _| pi(&mut k, p, b));

    let t0 = Instant::now();
    k.check(apps, p, 0).unwrap();
    let t1 = Instant::now();
    k.check(lams, lams_ty, 0).unwrap();
    (t1 - t0, t1.elapsed())
}

fn main() {
    for n in [800usize, 1600, 3200, 6400] {
        let mut runs: Vec<(Duration, Duration)> = (0..5)
            .map(|_| {
                std::thread::Builder::new()
                    .stack_size(512 << 20)
                    .spawn(move || run(n))
                    .unwrap()
                    .join()
                    .unwrap()
            })
            .collect();
        runs.sort();
        let (apps, _) = runs[2];
        let mut lams: Vec<Duration> = runs.iter().map(|r| r.1).collect();
        lams.sort();
        println!(
            "KOLLYX depth={n:>5} apps={:>7.3} ms lambdas={:>7.3} ms (median of 5)",
            apps.as_secs_f64() * 1e3,
            lams[2].as_secs_f64() * 1e3
        );
    }
}
