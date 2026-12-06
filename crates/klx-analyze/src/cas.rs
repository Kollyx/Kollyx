use klx_eval::{BuildPlan, VerifyCheckIr, VerifyCheckKind};
use klx_syntax::{Diagnostic, Span};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct CasCheckSummary {
    pub suite_name: String,
    pub check_name: String,
    pub category: &'static str,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct CasVerificationReport {
    pub results: Vec<CasCheckSummary>,
    pub diagnostics: Vec<Diagnostic>,
}

impl CasVerificationReport {
    pub fn total_checks(&self) -> usize {
        self.results.len()
    }

    pub fn passed_checks(&self) -> usize {
        self.results.iter().filter(|r| r.passed).count()
    }
}

pub fn run_symbolic_verifications(plan: &BuildPlan, file_name: &str) -> CasVerificationReport {
    let mut report = CasVerificationReport::default();

    for suite in &plan.verify_suites {
        for chk in &suite.checks {
            let (passed, category, detail, maybe_diag) =
                verify_single_check(&suite.name, chk, file_name);
            report.results.push(CasCheckSummary {
                suite_name: suite.name.clone(),
                check_name: chk.name.clone(),
                category,
                passed,
                detail,
            });
            if let Some(d) = maybe_diag {
                report.diagnostics.push(d);
            }
        }
    }

    report
}

fn verify_single_check(
    suite_name: &str,
    chk: &VerifyCheckIr,
    file_name: &str,
) -> (bool, &'static str, String, Option<Diagnostic>) {
    match &chk.kind {
        VerifyCheckKind::Identity {
            lhs,
            rhs,
            vars,
            domain_min,
            domain_max,
        } => verify_identity(
            suite_name,
            &chk.name,
            lhs,
            rhs,
            vars,
            *domain_min,
            *domain_max,
            chk.span,
            file_name,
        ),
        VerifyCheckKind::Series {
            formula,
            var,
            oeis,
            expected,
            terms,
            offset,
        } => verify_series(
            suite_name,
            &chk.name,
            formula,
            var,
            oeis.as_deref(),
            expected,
            *terms,
            *offset,
            chk.span,
            file_name,
        ),
        VerifyCheckKind::Matrix { expr, dims, expect } => verify_matrix_dims(
            suite_name, &chk.name, expr, dims, *expect, chk.span, file_name,
        ),
        VerifyCheckKind::Units { lhs, rhs, vars } => {
            verify_physical_units(suite_name, &chk.name, lhs, rhs, vars, chk.span, file_name)
        }
    }
}

// ============================================================================
// 1. Symbolic Algebraic Identity & Counterexample Search Engine
// ============================================================================

fn verify_identity(
    suite_name: &str,
    check_name: &str,
    lhs_raw: &str,
    rhs_raw: &str,
    explicit_vars: &[String],
    domain_min: i64,
    domain_max: i64,
    span: Span,
    file_name: &str,
) -> (bool, &'static str, String, Option<Diagnostic>) {
    let lhs_norm = normalize_latex_math(lhs_raw);
    let rhs_norm = normalize_latex_math(rhs_raw);

    let lhs_ast = match parse_cas_expr(&lhs_norm) {
        Ok(ast) => ast,
        Err(err) => {
            let d = Diagnostic::error(
                "E0420",
                file_name,
                span,
                format!(
                    "invalid symbolic expression in `{}.{}` lhs `{}`: {}",
                    suite_name, check_name, lhs_raw, err
                ),
            );
            return (
                false,
                "identity",
                format!("parse error in `{}`", lhs_raw),
                Some(d),
            );
        }
    };
    let rhs_ast = match parse_cas_expr(&rhs_norm) {
        Ok(ast) => ast,
        Err(err) => {
            let d = Diagnostic::error(
                "E0420",
                file_name,
                span,
                format!(
                    "invalid symbolic expression in `{}.{}` rhs `{}`: {}",
                    suite_name, check_name, rhs_raw, err
                ),
            );
            return (
                false,
                "identity",
                format!("parse error in `{}`", rhs_raw),
                Some(d),
            );
        }
    };

    let mut vars = if explicit_vars.is_empty() {
        let mut set = Vec::new();
        collect_cas_vars(&lhs_ast, &mut set);
        collect_cas_vars(&rhs_ast, &mut set);
        set
    } else {
        explicit_vars.to_vec()
    };
    vars.sort();
    vars.dedup();

    let lo = domain_min.min(domain_max);
    let hi = domain_min.max(domain_max);

    let valuations = build_valuation_grid(&vars, lo, hi);
    let mut tested_points = 0usize;

    for env in &valuations {
        let Some(lv) = eval_cas_expr(&lhs_ast, env) else {
            continue;
        };
        let Some(rv) = eval_cas_expr(&rhs_ast, env) else {
            continue;
        };
        if !lv.is_finite() || !rv.is_finite() {
            continue;
        }
        tested_points += 1;
        let diff = (lv - rv).abs();
        let tol = 1e-7 * (1.0 + lv.abs().max(rv.abs()));
        if diff > tol {
            let assign_str = env
                .iter()
                .map(|(k, v)| format!("{} = {}", k, format_num(*v)))
                .collect::<Vec<_>>()
                .join(", ");
            let diag = Diagnostic::error(
                "E0420",
                file_name,
                span,
                format!(
                    "symbolic identity `{}.{}` failed: `{}` != `{}`",
                    suite_name, check_name, lhs_raw, rhs_raw
                ),
            )
            .with_label(format!(
                "counterexample at ({}) -> lhs = {}, rhs = {} (Δ = {})",
                assign_str,
                format_num(lv),
                format_num(rv),
                format_num(diff)
            ))
            .with_hint(
                "fix the closed-form algebraic expression or restrict the domain in `@verify`",
            );
            return (
                false,
                "identity",
                format!(
                    "counterexample at {}: lhs={} != rhs={}",
                    assign_str,
                    format_num(lv),
                    format_num(rv)
                ),
                Some(diag),
            );
        }
    }

    (
        true,
        "identity",
        format!(
            "`{} == {}` verified across {} grid point(s) ({})",
            lhs_raw,
            rhs_raw,
            tested_points.max(1),
            if vars.is_empty() {
                "constant".to_string()
            } else {
                format!("{} in {}..={}", vars.join(","), lo, hi)
            }
        ),
        None,
    )
}

fn build_valuation_grid(vars: &[String], lo: i64, hi: i64) -> Vec<BTreeMap<String, f64>> {
    if vars.is_empty() {
        return vec![BTreeMap::new()];
    }
    let span = (hi - lo + 1).max(1);
    // Keep combinatorial grid fast even for 3+ variables
    let step = if vars.len() >= 3 && span > 5 {
        ((span as usize) / 5).max(1) as i64
    } else {
        1
    };

    let mut grid = vec![BTreeMap::new()];
    for v in vars {
        let mut next = Vec::new();
        let mut cur = lo;
        while cur <= hi {
            for base in &grid {
                let mut cloned = base.clone();
                cloned.insert(v.clone(), cur as f64);
                next.push(cloned);
            }
            cur += step;
        }
        grid = next;
    }
    grid
}

// ============================================================================
// 2. OEIS Sequence & Series Expansion Verifier
// ============================================================================

fn verify_series(
    suite_name: &str,
    check_name: &str,
    formula_raw: &str,
    var: &str,
    oeis_ref: Option<&str>,
    explicit_expected: &[i64],
    terms: usize,
    offset: i64,
    span: Span,
    file_name: &str,
) -> (bool, &'static str, String, Option<Diagnostic>) {
    let norm = normalize_latex_math(formula_raw);
    let ast = match parse_cas_expr(&norm) {
        Ok(a) => a,
        Err(e) => {
            let d = Diagnostic::error(
                "E0421",
                file_name,
                span,
                format!(
                    "invalid series formula `{}` in `{}.{}`: {}",
                    formula_raw, suite_name, check_name, e
                ),
            );
            return (
                false,
                "series",
                format!("parse error in `{}`", formula_raw),
                Some(d),
            );
        }
    };

    let (target_seq, seq_label): (Vec<i64>, String) = if !explicit_expected.is_empty() {
        (explicit_expected.to_vec(), "explicit sequence".to_string())
    } else if let Some(oref) = oeis_ref {
        let clean_id = oref.trim().trim_start_matches("oeis:").to_uppercase();
        if let Some((seq, title)) = lookup_oeis_sequence(&clean_id) {
            (seq.to_vec(), format!("oeis:{} ({})", clean_id, title))
        } else {
            let d = Diagnostic::error(
                "E0421",
                file_name,
                span,
                format!("unknown OEIS sequence `{}` in `@verify` block `{}.{}`", oref, suite_name, check_name),
            )
            .with_hint("supported built-in OEIS sequences: A000108 (Catalan), A000045 (Fibonacci), A000142 (Factorial), A000217 (Triangular), A000079 (Powers of 2), A000110 (Bell), A000040 (Primes), or supply `expected: [...]`");
            return (
                false,
                "series",
                format!("unknown OEIS ID `{}`", oref),
                Some(d),
            );
        }
    } else {
        let d = Diagnostic::error(
            "E0421",
            file_name,
            span,
            format!(
                "series verification `{}.{}` requires `oeis: \"oeis:A000108\"` or `expected: [...]`",
                suite_name, check_name
            ),
        );
        return (
            false,
            "series",
            "missing `oeis` or `expected`".to_string(),
            Some(d),
        );
    };

    let check_count = terms.min(target_seq.len());
    let mut computed_terms = Vec::with_capacity(check_count);

    for idx in 0..check_count {
        let n_val = offset + (idx as i64);
        let mut env = BTreeMap::new();
        env.insert(var.to_string(), n_val as f64);
        let Some(val) = eval_cas_expr(&ast, &env) else {
            let d = Diagnostic::error(
                "E0421",
                file_name,
                span,
                format!(
                    "failed to evaluate series formula `{}` at {} = {}",
                    formula_raw, var, n_val
                ),
            );
            return (
                false,
                "series",
                format!("evaluation failed at {}={}", var, n_val),
                Some(d),
            );
        };
        let rounded = val.round() as i64;
        let expected_val = target_seq[idx];
        if (val - (expected_val as f64)).abs() > 1e-5 {
            let d = Diagnostic::error(
                "E0421",
                file_name,
                span,
                format!(
                    "series formula `{}` diverged from {} at term {} = {}",
                    formula_raw, seq_label, var, n_val
                ),
            )
            .with_label(format!(
                "at {} = {}: formula yielded {}, but {} expects {}",
                var,
                n_val,
                format_num(val),
                seq_label,
                expected_val
            ))
            .with_hint(
                "check the generating function / closed-form binomial factor or index offset",
            );
            return (
                false,
                "series",
                format!(
                    "diverged at {}={}: got {}, expected {}",
                    var, n_val, rounded, expected_val
                ),
                Some(d),
            );
        }
        computed_terms.push(rounded);
    }

    let preview: Vec<String> = computed_terms
        .iter()
        .take(7)
        .map(ToString::to_string)
        .collect();
    (
        true,
        "series",
        format!(
            "first {} terms of `{}` match {} [{}...]",
            check_count,
            formula_raw,
            seq_label,
            preview.join(", ")
        ),
        None,
    )
}

pub fn lookup_oeis_sequence(id: &str) -> Option<(&'static [i64], &'static str)> {
    match id {
        "A000108" => Some((
            &[
                1, 1, 2, 5, 14, 42, 132, 429, 1430, 4862, 16796, 58786, 208012,
            ],
            "Catalan numbers C_n = binomial(2n,n)/(n+1)",
        )),
        "A000045" => Some((
            &[0, 1, 1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233],
            "Fibonacci numbers F_n",
        )),
        "A000142" => Some((
            &[1, 1, 2, 6, 24, 120, 720, 5040, 40320, 362880, 3628800],
            "Factorial numbers n!",
        )),
        "A000217" => Some((
            &[0, 1, 3, 6, 10, 15, 21, 28, 36, 45, 55, 66, 78],
            "Triangular numbers n(n+1)/2",
        )),
        "A000079" => Some((
            &[1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048],
            "Powers of 2: 2^n",
        )),
        "A000110" => Some((
            &[1, 1, 2, 5, 15, 52, 203, 877, 4140, 21147],
            "Bell numbers B_n",
        )),
        "A000040" => Some((
            &[2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37],
            "Prime numbers",
        )),
        "A000290" => Some((
            &[0, 1, 4, 9, 16, 25, 36, 49, 64, 81, 100, 121],
            "Square numbers n^2",
        )),
        _ => None,
    }
}

// ============================================================================
// 3. Matrix Dimension Typechecker
// ============================================================================

fn verify_matrix_dims(
    suite_name: &str,
    check_name: &str,
    expr_raw: &str,
    dims: &BTreeMap<String, (usize, usize)>,
    expect: Option<(usize, usize)>,
    span: Span,
    file_name: &str,
) -> (bool, &'static str, String, Option<Diagnostic>) {
    match eval_matrix_shape(expr_raw, dims) {
        Ok((r, c)) => {
            if let Some((er, ec)) = expect {
                if (r, c) != (er, ec) {
                    let d = Diagnostic::error(
                        "E0422",
                        file_name,
                        span,
                        format!(
                            "matrix dimension mismatch in `{}.{}`: `{}` has shape ({}×{}), expected ({}×{})",
                            suite_name, check_name, expr_raw, r, c, er, ec
                        ),
                    )
                    .with_label(format!("inferred ({}×{}) != expected ({}×{})", r, c, er, ec));
                    return (
                        false,
                        "matrix",
                        format!("shape ({}×{}) != expected ({}×{})", r, c, er, ec),
                        Some(d),
                    );
                }
            }
            (
                true,
                "matrix",
                format!("`{}` is well-typed with dimension ({}×{})", expr_raw, r, c),
                None,
            )
        }
        Err(err_msg) => {
            let d = Diagnostic::error(
                "E0422",
                file_name,
                span,
                format!(
                    "incompatible matrix dimensions in `{}.{}` (`{}`): {}",
                    suite_name, check_name, expr_raw, err_msg
                ),
            )
            .with_label(err_msg.clone())
            .with_hint("for matrix multiplication A * B, cols(A) must equal rows(B); for A + B, shapes must be identical");
            (false, "matrix", err_msg, Some(d))
        }
    }
}

fn eval_matrix_shape(
    expr: &str,
    dims: &BTreeMap<String, (usize, usize)>,
) -> Result<(usize, usize), String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err("empty matrix expression".to_string());
    }

    // Split top-level `+` or `-`
    if let Some((left, right)) = split_top_level_op(trimmed, &['+', '-']) {
        let (lr, lc) = eval_matrix_shape(left, dims)?;
        let (rr, rc) = eval_matrix_shape(right, dims)?;
        if (lr, lc) != (rr, rc) {
            return Err(format!(
                "cannot add/subtract `{}` ({}×{}) and `{}` ({}×{})",
                left.trim(),
                lr,
                lc,
                right.trim(),
                rr,
                rc
            ));
        }
        return Ok((lr, lc));
    }

    // Split top-level `*`
    if let Some((left, right)) = split_top_level_op(trimmed, &['*']) {
        let (lr, lc) = eval_matrix_shape(left, dims)?;
        let (rr, rc) = eval_matrix_shape(right, dims)?;
        if lc != rr {
            return Err(format!(
                "inner dimension mismatch in `{}` ({}×{}) * `{}` ({}×{}): {} != {}",
                left.trim(),
                lr,
                lc,
                right.trim(),
                rr,
                rc,
                lc,
                rr
            ));
        }
        return Ok((lr, rc));
    }

    // Parenthesized `( ... )`
    if trimmed.starts_with('(') && trimmed.ends_with(')') && is_outer_parens(trimmed) {
        return eval_matrix_shape(&trimmed[1..trimmed.len() - 1], dims);
    }

    // Transpose `A^T` or `A'`
    if let Some(base) = trimmed
        .strip_suffix("^T")
        .or_else(|| trimmed.strip_suffix('\''))
    {
        let (r, c) = eval_matrix_shape(base, dims)?;
        return Ok((c, r));
    }

    // Power `A^k`
    if let Some(caret) = trimmed.rfind('^') {
        let base = trimmed[..caret].trim();
        let exp = trimmed[caret + 1..].trim();
        if exp == "T" {
            let (r, c) = eval_matrix_shape(base, dims)?;
            return Ok((c, r));
        }
        let (r, c) = eval_matrix_shape(base, dims)?;
        if r != c {
            return Err(format!(
                "matrix power `{}` requires a square matrix, but `{}` is ({}×{})",
                trimmed, base, r, c
            ));
        }
        return Ok((r, c));
    }

    if let Some(&(r, c)) = dims.get(trimmed) {
        Ok((r, c))
    } else {
        Err(format!(
            "unknown matrix symbol `{}` (declare its shape in `dims: {{ \"{}\": [r, c]; }}`)",
            trimmed, trimmed
        ))
    }
}

// ============================================================================
// 4. Physical Units & SI Dimensional Analysis Engine (siunitx)
// ============================================================================

use klx_syntax::units::{DIMENSIONLESS, Dim, describe_dim, format_dim, parse_unit};

fn verify_physical_units(
    suite_name: &str,
    check_name: &str,
    lhs_raw: &str,
    rhs_raw: &str,
    vars: &BTreeMap<String, String>,
    span: Span,
    file_name: &str,
) -> (bool, &'static str, String, Option<Diagnostic>) {
    let fail = |msg: String, detail: String, hint: Option<&str>| {
        let mut d = Diagnostic::error("E0423", file_name, span, msg);
        if let Some(h) = hint {
            d = d.with_hint(h.to_string());
        }
        (false, "units", detail, Some(d))
    };

    if vars.is_empty() {
        // Unit-vs-unit homogeneity: `lhs: "kg * m^2 / s^2"; rhs: "N * m";`
        let parse = |raw: &str| parse_unit(raw).map(|u| u.dim);
        let lhs_dim = match parse(lhs_raw) {
            Ok(d) => d,
            Err(e) => {
                return fail(
                    format!(
                        "invalid physical unit `{}` in `{}.{}`: {}",
                        lhs_raw, suite_name, check_name, e
                    ),
                    e,
                    None,
                );
            }
        };
        let rhs_dim = match parse(rhs_raw) {
            Ok(d) => d,
            Err(e) => {
                return fail(
                    format!(
                        "invalid physical unit `{}` in `{}.{}`: {}",
                        rhs_raw, suite_name, check_name, e
                    ),
                    e,
                    None,
                );
            }
        };
        if lhs_dim != rhs_dim {
            let (l, r) = (format_dim(&lhs_dim), format_dim(&rhs_dim));
            let (_, _, detail, mut diag) = fail(
                format!(
                    "physical unit / dimensional mismatch in `{}.{}`: `{}` ({}) != `{}` ({})",
                    suite_name, check_name, lhs_raw, l, rhs_raw, r
                ),
                format!("dimension mismatch: {} != {}", l, r),
                Some(
                    "both sides of a physical equation must have identical SI base exponents [m, kg, s, A, K, mol, cd]",
                ),
            );
            diag = diag.map(|d| d.with_label(format!("SI basis `{}` != `{}`", l, r)));
            return (false, "units", detail, diag);
        }
        return (
            true,
            "units",
            format!(
                "`{}` == `{}` dimensionally homogeneous ({})",
                lhs_raw,
                rhs_raw,
                format_dim(&lhs_dim)
            ),
            None,
        );
    }

    // Equation mode: infer the dimension of every term from the declared symbol units.
    let mut env: BTreeMap<String, Dim> = BTreeMap::new();
    for (sym, unit) in vars {
        match parse_unit(unit) {
            Ok(u) => {
                env.insert(sym.clone(), u.dim);
            }
            Err(e) => {
                return fail(
                    format!(
                        "invalid unit `{}` for symbol `{}` in `{}.{}`: {}",
                        unit, sym, suite_name, check_name, e
                    ),
                    e,
                    None,
                );
            }
        }
    }
    let side = |raw: &str| -> Result<Dim, String> {
        let norm = insert_implicit_mul(&strip_tex_commands(&normalize_latex_math(raw)));
        let ast = parse_cas_expr(&norm).map_err(|e| format!("cannot parse `{}`: {}", raw, e))?;
        infer_dim(&ast, &env)
    };
    let lhs_dim = match side(lhs_raw) {
        Ok(d) => d,
        Err(e) => {
            return fail(
                format!(
                    "dimensional error in `{}.{}` (left side `{}`): {}",
                    suite_name, check_name, lhs_raw, e
                ),
                e,
                Some(
                    "terms joined by `+`/`-` must share a dimension; arguments of exp/log/sin/… must be dimensionless",
                ),
            );
        }
    };
    let rhs_dim = match side(rhs_raw) {
        Ok(d) => d,
        Err(e) => {
            return fail(
                format!(
                    "dimensional error in `{}.{}` (right side `{}`): {}",
                    suite_name, check_name, rhs_raw, e
                ),
                e,
                Some(
                    "terms joined by `+`/`-` must share a dimension; arguments of exp/log/sin/… must be dimensionless",
                ),
            );
        }
    };
    if lhs_dim != rhs_dim {
        let (l, r) = (describe_dim(&lhs_dim), describe_dim(&rhs_dim));
        let (_, _, detail, diag) = fail(
            format!(
                "equation `{} = {}` in `{}.{}` is not dimensionally homogeneous: left side is {}, right side is {}",
                lhs_raw, rhs_raw, suite_name, check_name, l, r
            ),
            format!("dimension mismatch: {} != {}", l, r),
            Some("check the units declared in `vars` or a missing factor in the equation"),
        );
        let diag = diag.map(|d| {
            d.with_label(format!(
                "{} != {}",
                format_dim(&lhs_dim),
                format_dim(&rhs_dim)
            ))
        });
        return (false, "units", detail, diag);
    }
    (
        true,
        "units",
        format!(
            "`{} = {}` dimensionally homogeneous ({})",
            lhs_raw,
            rhs_raw,
            describe_dim(&lhs_dim)
        ),
        None,
    )
}

/// Dimension of a CAS expression given the dimensions of its symbols.
fn infer_dim(expr: &CasExpr, env: &BTreeMap<String, Dim>) -> Result<Dim, String> {
    let show = |d: &Dim| describe_dim(d);
    match expr {
        CasExpr::Num(_) => Ok(DIMENSIONLESS),
        CasExpr::Var(v) => match env.get(v) {
            Some(d) => Ok(*d),
            None if matches!(v.as_str(), "pi" | "PI" | "e") => Ok(DIMENSIONLESS),
            None => Err(format!("symbol `{}` has no unit in `vars`", v)),
        },
        CasExpr::UnaryNeg(inner) => infer_dim(inner, env),
        CasExpr::Binary { op, lhs, rhs } => {
            let l = infer_dim(lhs, env)?;
            match op {
                '+' | '-' => {
                    let r = infer_dim(rhs, env)?;
                    if l != r {
                        return Err(format!(
                            "cannot {} `{}` [{}] and `{}` [{}]",
                            if *op == '+' { "add" } else { "subtract" },
                            cas_to_string(lhs),
                            show(&l),
                            cas_to_string(rhs),
                            show(&r)
                        ));
                    }
                    Ok(l)
                }
                '*' | '/' => {
                    let r = infer_dim(rhs, env)?;
                    let sign = if *op == '*' { 1 } else { -1 };
                    let mut out = l;
                    for i in 0..7 {
                        out[i] += sign * r[i];
                    }
                    Ok(out)
                }
                '^' => {
                    let r = infer_dim(rhs, env)?;
                    if r != DIMENSIONLESS {
                        return Err(format!(
                            "exponent `{}` must be dimensionless, found {}",
                            cas_to_string(rhs),
                            show(&r)
                        ));
                    }
                    if l == DIMENSIONLESS {
                        return Ok(DIMENSIONLESS);
                    }
                    let e = eval_cas_expr(rhs, &BTreeMap::new()).ok_or_else(|| {
                        format!(
                            "`{}` [{}] is raised to a symbolic power `{}`; only constant exponents are allowed",
                            cas_to_string(lhs),
                            show(&l),
                            cas_to_string(rhs)
                        )
                    })?;
                    scale_dim(&l, e).ok_or_else(|| {
                        format!(
                            "`{}` [{}] ^ {} gives a fractional dimension",
                            cas_to_string(lhs),
                            show(&l),
                            e
                        )
                    })
                }
                other => Err(format!("unsupported operator `{}`", other)),
            }
        }
        CasExpr::Call { func, args } => {
            let dims: Vec<Dim> = args
                .iter()
                .map(|a| infer_dim(a, env))
                .collect::<Result<_, _>>()?;
            match func.as_str() {
                "sqrt" => {
                    let d = dims.first().copied().unwrap_or(DIMENSIONLESS);
                    scale_dim(&d, 0.5)
                        .ok_or_else(|| format!("sqrt of {} gives a fractional dimension", show(&d)))
                }
                "cbrt" => {
                    let d = dims.first().copied().unwrap_or(DIMENSIONLESS);
                    scale_dim(&d, 1.0 / 3.0)
                        .ok_or_else(|| format!("cbrt of {} gives a fractional dimension", show(&d)))
                }
                "abs" | "min" | "max" => {
                    let first = dims.first().copied().unwrap_or(DIMENSIONLESS);
                    if let Some(bad) = dims.iter().find(|d| **d != first) {
                        return Err(format!(
                            "`{}` mixes {} and {}",
                            func,
                            show(&first),
                            show(bad)
                        ));
                    }
                    Ok(first)
                }
                _ => {
                    // exp, log, ln, sin, cos, tan, … and combinatorial functions need pure numbers.
                    if let Some((a, d)) = args.iter().zip(&dims).find(|(_, d)| **d != DIMENSIONLESS)
                    {
                        return Err(format!(
                            "argument `{}` of `{}` must be dimensionless, found {}",
                            cas_to_string(a),
                            func,
                            show(d)
                        ));
                    }
                    Ok(DIMENSIONLESS)
                }
            }
        }
    }
}

/// `\pi`, `\sqrt(…)`, `\exp`, `\left(` … → `pi`, `sqrt(…)`, `exp`, `(`: drop the backslash of TeX
/// commands (and the sizing commands entirely) so the CAS parser sees plain names.
fn strip_tex_commands(s: &str) -> String {
    let mut out = s.to_string();
    for sizing in ["\\left", "\\right", "\\,", "\\;", "\\!"] {
        out = out.replace(sizing, if sizing.len() > 2 { "" } else { " " });
    }
    out.replace('\\', "")
}

/// Physics notation writes products by juxtaposition (`m v^2`, `2 pi r`): turn the whitespace
/// between two operands into `*`.
fn insert_implicit_mul(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let operand_end = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == ')' || c == '.';
    let operand_start = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '(';
    let mut out = String::with_capacity(s.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let prev = out.chars().last();
            if let (Some(p), Some(&n)) = (prev, chars.get(j)) {
                if operand_end(p) && operand_start(n) {
                    out.push_str(" * ");
                    i = j;
                    continue;
                }
            }
            out.push(' ');
            i = j;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn scale_dim(d: &Dim, e: f64) -> Option<Dim> {
    let mut out = [0i32; 7];
    for i in 0..7 {
        let v = d[i] as f64 * e;
        if (v - v.round()).abs() > 1e-9 {
            return None;
        }
        out[i] = v.round() as i32;
    }
    Some(out)
}

fn cas_to_string(e: &CasExpr) -> String {
    match e {
        CasExpr::Num(n) => format!("{}", n),
        CasExpr::Var(v) => v.clone(),
        CasExpr::UnaryNeg(i) => format!("-{}", cas_to_string(i)),
        CasExpr::Binary { op, lhs, rhs } => {
            format!("{} {} {}", cas_to_string(lhs), op, cas_to_string(rhs))
        }
        CasExpr::Call { func, args } => format!(
            "{}({})",
            func,
            args.iter()
                .map(cas_to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

// ============================================================================
// Mini-CAS Expression AST, Parser & Evaluator
// ============================================================================

#[derive(Debug, Clone)]
enum CasExpr {
    Num(f64),
    Var(String),
    UnaryNeg(Box<CasExpr>),
    Binary {
        op: char,
        lhs: Box<CasExpr>,
        rhs: Box<CasExpr>,
    },
    Call {
        func: String,
        args: Vec<CasExpr>,
    },
}

fn normalize_latex_math(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Convert `\binom{a}{b}` -> `binomial(a, b)` and `\frac{a}{b}` -> `((a)/(b))`
    while let Some(pos) = s.find("\\binom{") {
        if let Some((a, b, end_pos)) = extract_two_braced_args(&s, pos + "\\binom".len()) {
            let repl = format!("binomial({}, {})", a, b);
            s.replace_range(pos..end_pos, &repl);
        } else {
            break;
        }
    }
    while let Some(pos) = s.find("\\frac{") {
        if let Some((a, b, end_pos)) = extract_two_braced_args(&s, pos + "\\frac".len()) {
            let repl = format!("(({}) / ({}))", a, b);
            s.replace_range(pos..end_pos, &repl);
        } else {
            break;
        }
    }
    let cleaned = s
        .replace("\\cdot", "*")
        .replace("\\times", "*")
        .replace('{', "(")
        .replace('}', ")");

    // Insert explicit `*` for implicit juxtaposition after `)`: e.g. `((1)/(n+1)) binomial(2*n, n)` -> `((1)/(n+1)) * binomial(2*n, n)`
    let mut out = String::with_capacity(cleaned.len() + 8);
    let chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        out.push(chars[i]);
        if chars[i] == ')' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '(' || chars[j].is_ascii_alphanumeric()) {
                out.push_str(" * ");
            }
        }
        i += 1;
    }
    out
}

fn extract_two_braced_args(s: &str, start_brace: usize) -> Option<(String, String, usize)> {
    let (arg1, next1) = extract_one_braced(s, start_brace)?;
    let (arg2, next2) = extract_one_braced(s, next1)?;
    Some((arg1, arg2, next2))
}

fn extract_one_braced(s: &str, pos: usize) -> Option<(String, usize)> {
    let rest = &s[pos..];
    let open = rest.find('{')?;
    let mut depth = 0usize;
    for (idx, ch) in rest[open..].char_indices() {
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return Some((rest[open + 1..open + idx].to_string(), pos + open + idx + 1));
            }
        }
    }
    None
}

fn parse_cas_expr(s: &str) -> Result<CasExpr, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err("empty expression".to_string());
    }

    // 1. Lowest precedence: binary `+` or `-` outside parens
    if let Some((l, op, r)) = split_last_top_level_op(t, &['+', '-']) {
        if !l.trim().is_empty() {
            return Ok(CasExpr::Binary {
                op,
                lhs: Box::new(parse_cas_expr(l)?),
                rhs: Box::new(parse_cas_expr(r)?),
            });
        }
    }

    // 2. Unary minus
    if let Some(rest) = t.strip_prefix('-') {
        return Ok(CasExpr::UnaryNeg(Box::new(parse_cas_expr(rest)?)));
    }

    // 3. Multiplication `*` or Division `/`
    if let Some((l, op, r)) = split_last_top_level_op(t, &['*', '/']) {
        return Ok(CasExpr::Binary {
            op,
            lhs: Box::new(parse_cas_expr(l)?),
            rhs: Box::new(parse_cas_expr(r)?),
        });
    }

    // 4. Exponentiation `^`
    if let Some((l, op, r)) = split_last_top_level_op(t, &['^']) {
        return Ok(CasExpr::Binary {
            op,
            lhs: Box::new(parse_cas_expr(l)?),
            rhs: Box::new(parse_cas_expr(r)?),
        });
    }

    // 5. Outer parentheses `( ... )`
    if t.starts_with('(') && t.ends_with(')') && is_outer_parens(t) {
        return parse_cas_expr(&t[1..t.len() - 1]);
    }

    // 6. Postfix factorial `n!`
    if let Some(base) = t.strip_suffix('!') {
        if !base.trim().is_empty() {
            return Ok(CasExpr::Call {
                func: "fact".to_string(),
                args: vec![parse_cas_expr(base)?],
            });
        }
    }

    // 7. Function call `func(arg1, arg2, ...)`
    if let Some(open_p) = t.find('(') {
        if t.ends_with(')') && is_outer_parens(&t[open_p..]) {
            let fname = t[..open_p].trim();
            if !fname.is_empty() && fname.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                let inner = &t[open_p + 1..t.len() - 1];
                let raw_args = split_top_level_commas(inner);
                let mut args = Vec::with_capacity(raw_args.len());
                for a in raw_args {
                    if !a.trim().is_empty() {
                        args.push(parse_cas_expr(a)?);
                    }
                }
                return Ok(CasExpr::Call {
                    func: fname.to_string(),
                    args,
                });
            }
        }
    }

    // 8. Number literal
    if let Ok(num) = t.parse::<f64>() {
        return Ok(CasExpr::Num(num));
    }

    // 9. Implicit coefficient multiplication like `2n` or `4x`
    let first_non_digit = t
        .char_indices()
        .find(|(_, c)| !c.is_ascii_digit() && *c != '.')
        .map(|(idx, _)| idx);
    if let Some(split_idx) = first_non_digit {
        if split_idx > 0 {
            if let Ok(coeff) = t[..split_idx].parse::<f64>() {
                let rest = &t[split_idx..];
                return Ok(CasExpr::Binary {
                    op: '*',
                    lhs: Box::new(CasExpr::Num(coeff)),
                    rhs: Box::new(parse_cas_expr(rest)?),
                });
            }
        }
    }

    // 10. Variable identifier
    if t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Ok(CasExpr::Var(t.to_string()));
    }

    Err(format!("unexpected token `{}`", t))
}

fn collect_cas_vars(expr: &CasExpr, out: &mut Vec<String>) {
    match expr {
        CasExpr::Num(_) => {}
        CasExpr::Var(v) => {
            if !matches!(v.as_str(), "pi" | "PI" | "e") && !out.contains(v) {
                out.push(v.clone());
            }
        }
        CasExpr::UnaryNeg(inner) => collect_cas_vars(inner, out),
        CasExpr::Binary { lhs, rhs, .. } => {
            collect_cas_vars(lhs, out);
            collect_cas_vars(rhs, out);
        }
        CasExpr::Call { func, args } => {
            if matches!(func.as_str(), "sum" | "prod") && args.len() == 4 {
                // arg[1] is the bound loop variable; do not treat it as a free variable!
                let bound = match &args[1] {
                    CasExpr::Var(v) => Some(v.clone()),
                    _ => None,
                };
                let mut inner_vars = Vec::new();
                collect_cas_vars(&args[0], &mut inner_vars);
                for iv in inner_vars {
                    if Some(&iv) != bound.as_ref() && !out.contains(&iv) {
                        out.push(iv);
                    }
                }
                collect_cas_vars(&args[2], out);
                collect_cas_vars(&args[3], out);
            } else {
                for a in args {
                    collect_cas_vars(a, out);
                }
            }
        }
    }
}

fn eval_cas_expr(expr: &CasExpr, env: &BTreeMap<String, f64>) -> Option<f64> {
    match expr {
        CasExpr::Num(n) => Some(*n),
        CasExpr::Var(v) => match v.as_str() {
            "pi" | "PI" => Some(std::f64::consts::PI),
            "e" => Some(std::f64::consts::E),
            _ => env.get(v).copied(),
        },
        CasExpr::UnaryNeg(inner) => Some(-eval_cas_expr(inner, env)?),
        CasExpr::Binary { op, lhs, rhs } => {
            let l = eval_cas_expr(lhs, env)?;
            let r = eval_cas_expr(rhs, env)?;
            match op {
                '+' => Some(l + r),
                '-' => Some(l - r),
                '*' => Some(l * r),
                '/' => {
                    if r.abs() < 1e-14 {
                        None
                    } else {
                        Some(l / r)
                    }
                }
                '^' => Some(l.powf(r)),
                _ => None,
            }
        }
        CasExpr::Call { func, args } => match func.as_str() {
            "binomial" | "choose" if args.len() == 2 => {
                let n = eval_cas_expr(&args[0], env)?.round() as i64;
                let k = eval_cas_expr(&args[1], env)?.round() as i64;
                Some(binomial_f64(n, k))
            }
            "fact" | "factorial" if args.len() == 1 => {
                let n = eval_cas_expr(&args[0], env)?.round() as i64;
                Some(factorial_f64(n))
            }
            "C" | "catalan" if args.len() == 1 => {
                let n = eval_cas_expr(&args[0], env)?.round() as i64;
                if n < 0 {
                    Some(0.0)
                } else {
                    Some(binomial_f64(2 * n, n) / ((n + 1) as f64))
                }
            }
            "fib" | "fibonacci" if args.len() == 1 => {
                let n = eval_cas_expr(&args[0], env)?.round() as i64;
                Some(fibonacci_f64(n))
            }
            "abs" if args.len() == 1 => Some(eval_cas_expr(&args[0], env)?.abs()),
            "sqrt" if args.len() == 1 => {
                let v = eval_cas_expr(&args[0], env)?;
                if v < 0.0 { None } else { Some(v.sqrt()) }
            }
            "sin" if args.len() == 1 => Some(eval_cas_expr(&args[0], env)?.sin()),
            "cos" if args.len() == 1 => Some(eval_cas_expr(&args[0], env)?.cos()),
            "tan" if args.len() == 1 => Some(eval_cas_expr(&args[0], env)?.tan()),
            "exp" if args.len() == 1 => Some(eval_cas_expr(&args[0], env)?.exp()),
            "ln" | "log" if args.len() == 1 => {
                let v = eval_cas_expr(&args[0], env)?;
                if v <= 0.0 { None } else { Some(v.ln()) }
            }
            "sum" if args.len() == 4 => {
                let CasExpr::Var(iter_var) = &args[1] else {
                    return None;
                };
                let lo = eval_cas_expr(&args[2], env)?.round() as i64;
                let hi = eval_cas_expr(&args[3], env)?.round() as i64;
                let mut acc = 0.0;
                let mut local_env = env.clone();
                for k in lo..=hi {
                    local_env.insert(iter_var.clone(), k as f64);
                    acc += eval_cas_expr(&args[0], &local_env)?;
                }
                Some(acc)
            }
            "prod" if args.len() == 4 => {
                let CasExpr::Var(iter_var) = &args[1] else {
                    return None;
                };
                let lo = eval_cas_expr(&args[2], env)?.round() as i64;
                let hi = eval_cas_expr(&args[3], env)?.round() as i64;
                let mut acc = 1.0;
                let mut local_env = env.clone();
                for k in lo..=hi {
                    local_env.insert(iter_var.clone(), k as f64);
                    acc *= eval_cas_expr(&args[0], &local_env)?;
                }
                Some(acc)
            }
            _ => None,
        },
    }
}

fn binomial_f64(n: i64, k: i64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    let k = k.min(n - k);
    let mut res = 1.0;
    for i in 1..=k {
        res = res * ((n - k + i) as f64) / (i as f64);
    }
    res.round()
}

fn factorial_f64(n: i64) -> f64 {
    if n < 0 {
        return 0.0;
    }
    let mut res = 1.0;
    for i in 2..=n {
        res *= i as f64;
    }
    res
}

fn fibonacci_f64(n: i64) -> f64 {
    if n <= 0 {
        return 0.0;
    }
    let (mut a, mut b) = (0.0, 1.0);
    for _ in 1..n {
        let next = a + b;
        a = b;
        b = next;
    }
    b
}

fn format_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{:.6}", v)
    }
}

fn is_outer_parens(s: &str) -> bool {
    let mut depth = 0i32;
    for (idx, ch) in s.char_indices() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 && idx + ch.len_utf8() < s.len() {
                return false;
            }
        }
    }
    depth == 0
}

fn split_top_level_op<'a>(s: &'a str, ops: &[char]) -> Option<(&'a str, &'a str)> {
    let (l, _, r) = split_last_top_level_op(s, ops)?;
    Some((l, r))
}

fn split_last_top_level_op<'a>(s: &'a str, ops: &[char]) -> Option<(&'a str, char, &'a str)> {
    let mut depth = 0i32;
    let mut last_match = None;
    let bytes = s.as_bytes();
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ if depth == 0 && ops.contains(&ch) => {
                // Ignore unary +/- right after another operator or at start
                if (ch == '+' || ch == '-') && idx > 0 {
                    let prev = s[..idx].trim_end();
                    if prev.is_empty()
                        || prev.ends_with('+')
                        || prev.ends_with('-')
                        || prev.ends_with('*')
                        || prev.ends_with('/')
                        || prev.ends_with('^')
                    {
                        continue;
                    }
                }
                if idx > 0 && idx + 1 < bytes.len() {
                    last_match = Some((&s[..idx], ch, &s[idx + ch.len_utf8()..]));
                }
            }
            _ => {}
        }
    }
    last_match
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use klx_eval::{EvalContext, Evaluator};
    use klx_syntax::parse_str;

    #[test]
    fn verifies_identities_oeis_series_matrices_and_units_and_catches_counterexamples() {
        let valid_klx = r#"
            @verify math_suite {
                identity catalan_recurrence {
                    lhs: "(n + 2) * C(n + 1)";
                    rhs: "(4 * n + 2) * C(n)";
                    vars: ["n"];
                    domain: 0..=8;
                }
                identity gauss_sum {
                    lhs: "sum(k, k, 1, n)";
                    rhs: "n * (n + 1) / 2";
                    vars: ["n"];
                    domain: 1..=10;
                }
                series catalan_oeis {
                    formula: "binomial(2*n, n) / (n + 1)";
                    var: "n";
                    oeis: oeis:A000108;
                    terms: 9;
                }
                matrix transition_check {
                    expr: "A * B + C^T";
                    dims: {
                        "A": [2, 3];
                        "B": [3, 2];
                        "C": [2, 2];
                    };
                    expect: [2, 2];
                }
                units energy_homogeneity {
                    lhs: "kg * m^2 / s^2";
                    rhs: "N * m";
                }
            }
        "#;

        let prog = parse_str(valid_klx, "cas_test.klx").unwrap();
        let plan = Evaluator::new(EvalContext::default(), ".", "cas_test.klx")
            .eval_program(&prog)
            .unwrap();
        let report = run_symbolic_verifications(&plan, "cas_test.klx");
        assert_eq!(report.total_checks(), 5);
        assert_eq!(report.passed_checks(), 5);
        assert!(report.diagnostics.is_empty());

        // Now test counterexample detection on a false identity
        let bad_klx = r#"
            @check_eq false_binomial {
                lhs: "(a + b)^2";
                rhs: "a^2 + b^2";
                vars: ["a", "b"];
                domain: 1..=3;
            }
        "#;
        let bad_prog = parse_str(bad_klx, "bad_cas.klx").unwrap();
        let bad_plan = Evaluator::new(EvalContext::default(), ".", "bad_cas.klx")
            .eval_program(&bad_prog)
            .unwrap();
        let bad_report = run_symbolic_verifications(&bad_plan, "bad_cas.klx");
        assert_eq!(bad_report.passed_checks(), 0);
        assert_eq!(bad_report.diagnostics.len(), 1);
        assert_eq!(bad_report.diagnostics[0].code, "E0420");
    }

    fn run_units(src: &str) -> CasVerificationReport {
        let prog = parse_str(src, "units.klx").unwrap();
        let plan = Evaluator::new(EvalContext::default(), ".", "units.klx")
            .eval_program(&prog)
            .unwrap();
        run_symbolic_verifications(&plan, "units.klx")
    }

    #[test]
    fn checks_dimensional_homogeneity_of_equations() {
        let good = run_units(
            r#"
            let g = 9.81 m/s^2;
            @verify physics {
                units newton { equation: "F = m * a"; vars: { F: "N"; m: "kg"; a: "m/s^2"; }; }
                units kinetic { equation: "E = \frac{1}{2} m v^2"; vars: { E: "J"; m: "kg"; v: "km/h"; }; }
                units pendulum { equation: "T = 2 \pi \sqrt{L / g}"; vars: { T: "s"; L: "m"; g: g; }; }
                units decay { equation: "N = N0 * exp(-t / tau)"; vars: { N: "1"; N0: "1"; t: "s"; tau: "ms"; }; }
                units siunitx { lhs: "\si{\kilo\watt\hour}"; rhs: "MJ"; }
            }
            "#,
        );
        assert!(good.diagnostics.is_empty(), "{:?}", good.diagnostics);
        assert_eq!(good.passed_checks(), 5);

        let bad = run_units(
            r#"
            @verify physics {
                units momentum_as_energy { equation: "E = m * v"; vars: { E: "J"; m: "kg"; v: "m/s"; }; }
                units mixed_sum { equation: "x = v + a"; vars: { x: "m"; v: "m/s"; a: "m/s^2"; }; }
                units exp_of_time { equation: "y = exp(t)"; vars: { y: "1"; t: "s"; }; }
                units missing_symbol { equation: "F = m * a"; vars: { F: "N"; m: "kg"; }; }
            }
            "#,
        );
        assert_eq!(bad.passed_checks(), 0);
        let msgs: Vec<&str> = bad.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(bad.diagnostics.iter().all(|d| d.code == "E0423"));
        assert!(
            msgs[0].contains("left side is energy") && msgs[0].contains("right side is momentum"),
            "{}",
            msgs[0]
        );
        assert!(msgs[1].contains("cannot add `v` [velocity"), "{}", msgs[1]);
        assert!(
            msgs[2].contains("argument `t` of `exp` must be dimensionless"),
            "{}",
            msgs[2]
        );
        assert!(msgs[3].contains("symbol `a` has no unit"), "{}", msgs[3]);
    }
}
