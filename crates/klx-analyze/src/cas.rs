use std::collections::BTreeMap;
use klx_eval::{BuildPlan, VerifyCheckIr, VerifyCheckKind};
use klx_syntax::{Diagnostic, Span};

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
            let (passed, category, detail, maybe_diag) = verify_single_check(&suite.name, chk, file_name);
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
        VerifyCheckKind::Matrix { expr, dims, expect } => {
            verify_matrix_dims(suite_name, &chk.name, expr, dims, *expect, chk.span, file_name)
        }
        VerifyCheckKind::Units { lhs, rhs } => {
            verify_physical_units(suite_name, &chk.name, lhs, rhs, chk.span, file_name)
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
                format!("invalid symbolic expression in `{}.{}` lhs `{}`: {}", suite_name, check_name, lhs_raw, err),
            );
            return (false, "identity", format!("parse error in `{}`", lhs_raw), Some(d));
        }
    };
    let rhs_ast = match parse_cas_expr(&rhs_norm) {
        Ok(ast) => ast,
        Err(err) => {
            let d = Diagnostic::error(
                "E0420",
                file_name,
                span,
                format!("invalid symbolic expression in `{}.{}` rhs `{}`: {}", suite_name, check_name, rhs_raw, err),
            );
            return (false, "identity", format!("parse error in `{}`", rhs_raw), Some(d));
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
            .with_hint("fix the closed-form algebraic expression or restrict the domain in `@verify`");
            return (
                false,
                "identity",
                format!("counterexample at {}: lhs={} != rhs={}", assign_str, format_num(lv), format_num(rv)),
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
                format!("invalid series formula `{}` in `{}.{}`: {}", formula_raw, suite_name, check_name, e),
            );
            return (false, "series", format!("parse error in `{}`", formula_raw), Some(d));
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
            return (false, "series", format!("unknown OEIS ID `{}`", oref), Some(d));
        }
    } else {
        let d = Diagnostic::error(
            "E0421",
            file_name,
            span,
            format!("series verification `{}.{}` requires `oeis: \"oeis:A000108\"` or `expected: [...]`", suite_name, check_name),
        );
        return (false, "series", "missing `oeis` or `expected`".to_string(), Some(d));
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
                format!("failed to evaluate series formula `{}` at {} = {}", formula_raw, var, n_val),
            );
            return (false, "series", format!("evaluation failed at {}={}", var, n_val), Some(d));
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
            .with_hint("check the generating function / closed-form binomial factor or index offset");
            return (
                false,
                "series",
                format!("diverged at {}={}: got {}, expected {}", var, n_val, rounded, expected_val),
                Some(d),
            );
        }
        computed_terms.push(rounded);
    }

    let preview: Vec<String> = computed_terms.iter().take(7).map(ToString::to_string).collect();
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
            &[1, 1, 2, 5, 14, 42, 132, 429, 1430, 4862, 16796, 58786, 208012],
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
    if let Some(base) = trimmed.strip_suffix("^T").or_else(|| trimmed.strip_suffix('\'')) {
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
        Err(format!("unknown matrix symbol `{}` (declare its shape in `dims: {{ \"{}\": [r, c]; }}`)", trimmed, trimmed))
    }
}

// ============================================================================
// 4. Physical Units & SI Dimensional Analysis Engine (siunitx)
// ============================================================================

/// 7-dimensional SI base exponent vector: [m, kg, s, A, K, mol, cd]
type SiDim = [i32; 7];

fn verify_physical_units(
    suite_name: &str,
    check_name: &str,
    lhs_raw: &str,
    rhs_raw: &str,
    span: Span,
    file_name: &str,
) -> (bool, &'static str, String, Option<Diagnostic>) {
    let lhs_dim = match parse_unit_dimensions(lhs_raw) {
        Ok(d) => d,
        Err(e) => {
            let diag = Diagnostic::error(
                "E0423",
                file_name,
                span,
                format!("invalid physical unit `{}` in `{}.{}`: {}", lhs_raw, suite_name, check_name, e),
            );
            return (false, "units", e, Some(diag));
        }
    };
    let rhs_dim = match parse_unit_dimensions(rhs_raw) {
        Ok(d) => d,
        Err(e) => {
            let diag = Diagnostic::error(
                "E0423",
                file_name,
                span,
                format!("invalid physical unit `{}` in `{}.{}`: {}", rhs_raw, suite_name, check_name, e),
            );
            return (false, "units", e, Some(diag));
        }
    };

    if lhs_dim != rhs_dim {
        let lhs_str = format_si_dim(&lhs_dim);
        let rhs_str = format_si_dim(&rhs_dim);
        let diag = Diagnostic::error(
            "E0423",
            file_name,
            span,
            format!(
                "physical unit / dimensional mismatch in `{}.{}`: `{}` ({}) != `{}` ({})",
                suite_name, check_name, lhs_raw, lhs_str, rhs_raw, rhs_str
            ),
        )
        .with_label(format!("SI basis `{}` != `{}`", lhs_str, rhs_str))
        .with_hint("both sides of a physical equation must have identical SI base exponents [m, kg, s, A, K, mol, cd]");
        return (
            false,
            "units",
            format!("dimension mismatch: {} != {}", lhs_str, rhs_str),
            Some(diag),
        );
    }

    let dim_str = format_si_dim(&lhs_dim);
    (
        true,
        "units",
        format!("`{}` == `{}` dimensionally homogeneous ({})", lhs_raw, rhs_raw, dim_str),
        None,
    )
}

fn parse_unit_dimensions(raw: &str) -> Result<SiDim, String> {
    // Normalize siunitx macros like `\si{\kilogram\meter\squared\per\second\squared}` or `\SI{9.8}{\meter\per\second\squared}`
    let mut s = raw.trim().to_string();
    if let Some(pos) = s.find("\\SI{") {
        let after = &s[pos + 4..];
        if let Some(close1) = after.find('}') {
            let rest = &after[close1 + 1..];
            if let Some(open2) = rest.find('{') {
                if let Some(close2) = rest[open2 + 1..].rfind('}') {
                    s = rest[open2 + 1..open2 + 1 + close2].to_string();
                }
            }
        }
    } else if let Some(pos) = s.find("\\si{") {
        let after = &s[pos + 4..];
        if let Some(close) = after.rfind('}') {
            s = after[..close].to_string();
        }
    }

    s = s
        .replace("\\kilogram", " kg ")
        .replace("\\gram", " g ")
        .replace("\\meter", " m ")
        .replace("\\metre", " m ")
        .replace("\\second", " s ")
        .replace("\\ampere", " A ")
        .replace("\\kelvin", " K ")
        .replace("\\mole", " mol ")
        .replace("\\candela", " cd ")
        .replace("\\newton", " N ")
        .replace("\\joule", " J ")
        .replace("\\watt", " W ")
        .replace("\\pascal", " Pa ")
        .replace("\\hertz", " Hz ")
        .replace("\\coulomb", " C ")
        .replace("\\volt", " V ")
        .replace("\\ohm", " Ohm ")
        .replace("\\farad", " F ")
        .replace("\\tesla", " T ")
        .replace("\\weber", " Wb ")
        .replace("\\electronvolt", " eV ")
        .replace("\\squared", "^2 ")
        .replace("\\cubed", "^3 ")
        .replace("\\per", " / ")
        .replace('·', "*");
    while s.contains(" ^") {
        s = s.replace(" ^", "^");
    }

    // Split into numerator and denominator around `/`
    let mut total = [0i32; 7];
    let mut sign = 1i32;

    for segment in s.split('/') {
        for factor in segment.split(|c: char| c == '*' || c.is_ascii_whitespace()) {
            let f = factor.trim();
            if f.is_empty() || f == "1" {
                continue;
            }
            let (unit_name, power) = if let Some(caret) = f.find('^') {
                let u = f[..caret].trim();
                let p_str = f[caret + 1..].trim().trim_matches(|c| c == '{' || c == '}');
                let p = p_str
                    .parse::<i32>()
                    .map_err(|_| format!("invalid unit exponent `{}` in `{}`", p_str, f))?;
                (u, p)
            } else {
                (f, 1)
            };
            let base = lookup_si_unit(unit_name)?;
            for i in 0..7 {
                total[i] += sign * power * base[i];
            }
        }
        sign = -1;
    }

    Ok(total)
}

fn lookup_si_unit(u: &str) -> Result<SiDim, String> {
    // [m, kg, s, A, K, mol, cd]
    match u {
        "m" | "cm" | "mm" | "km" | "nm" => Ok([1, 0, 0, 0, 0, 0, 0]),
        "kg" | "g" | "mg" => Ok([0, 1, 0, 0, 0, 0, 0]),
        "s" | "ms" | "ns" | "min" | "h" => Ok([0, 0, 1, 0, 0, 0, 0]),
        "A" | "mA" => Ok([0, 0, 0, 1, 0, 0, 0]),
        "K" => Ok([0, 0, 0, 0, 1, 0, 0]),
        "mol" => Ok([0, 0, 0, 0, 0, 1, 0]),
        "cd" => Ok([0, 0, 0, 0, 0, 0, 1]),
        // Derived SI units
        "Hz" => Ok([0, 0, -1, 0, 0, 0, 0]),
        "N" => Ok([1, 1, -2, 0, 0, 0, 0]),
        "Pa" => Ok([-1, 1, -2, 0, 0, 0, 0]),
        "J" | "eV" | "keV" | "MeV" | "GeV" => Ok([2, 1, -2, 0, 0, 0, 0]),
        "W" => Ok([2, 1, -3, 0, 0, 0, 0]),
        "C" => Ok([0, 0, 1, 1, 0, 0, 0]),
        "V" => Ok([2, 1, -3, -1, 0, 0, 0]),
        "F" => Ok([-2, -1, 4, 2, 0, 0, 0]),
        "Ohm" | "ohm" | "Ω" => Ok([2, 1, -3, -2, 0, 0, 0]),
        "Wb" => Ok([2, 1, -2, -1, 0, 0, 0]),
        "T" => Ok([0, 1, -2, -1, 0, 0, 0]),
        other => Err(format!("unrecognized SI unit `{}`", other)),
    }
}

fn format_si_dim(dim: &SiDim) -> String {
    let names = ["m", "kg", "s", "A", "K", "mol", "cd"];
    let mut parts = Vec::new();
    for (i, &exp) in dim.iter().enumerate() {
        if exp == 1 {
            parts.push(names[i].to_string());
        } else if exp != 0 {
            parts.push(format!("{}^{}", names[i], exp));
        }
    }
    if parts.is_empty() {
        "dimensionless [1]".to_string()
    } else {
        parts.join("·")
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
                return Some((
                    rest[open + 1..open + idx].to_string(),
                    pos + open + idx + 1,
                ));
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
}
