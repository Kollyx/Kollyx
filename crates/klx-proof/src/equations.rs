//! Definitions by equations: `define f: A -> B -> C | p, q => e | …;`.
//!
//! The equations are compiled into an ordinary term before elaboration, so the
//! result is checked by the elaborator and then by the kernel like any other
//! definition. Matching on an argument of an inductive type becomes a call of
//! its recursor, `I.rec(fn(fields, ihs) => …, x)`, whose motive the
//! elaborator infers from the expected type. Structural recursion uses the
//! induction hypotheses: when the recursor splits argument `j`, a call
//! `f(a₁, …, aₖ)` whose `j`-th argument is a recursive field of the matched
//! constructor (and whose earlier arguments are passed unchanged) becomes that
//! field's hypothesis applied to the later arguments. The arguments after `j`
//! are bound inside each case, so the hypotheses quantify over them.

use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use crate::{
    ElabError,
    elab::Ctx,
    engine::{Elab, Head, Tm, Val, var},
    syntax::{Binder, Decl, Equation, Expr, Icit, LetBinding, Pattern, Span, Tactic},
};

/// A matched argument or constructor field, bound to `name` in the output.
#[derive(Clone)]
struct Column {
    name: String,
    /// The inductive family of its type, when it has one.
    inductive: Option<String>,
    /// For a `match` on an expression that is not a variable: the expression,
    /// eliminated in place of `name` so the motive abstracts it.
    major: Option<Expr>,
}

#[derive(Clone)]
struct Row {
    id: usize,
    patterns: Vec<Pattern>,
    body: Expr,
    /// Pattern variables already matched, and the column each one names.
    renames: Vec<(String, String)>,
    span: Span,
}

/// A constructor's fields (binder name, inductive of the field's type), its
/// recursive fields, and whether each recursive field is functional.
type Fields = (Vec<(String, Option<String>)>, Vec<usize>, Vec<bool>);

/// What a pattern means for a column of a given type.
enum Shape {
    Wild,
    Var(String),
    Ctor(String, Vec<Pattern>),
}

/// The recursion of the definition: the split argument and the calls it allows.
struct Recursion {
    column: usize,
}

struct Compiler<'a> {
    function: &'a str,
    /// Explicit parameters before `:`, which recursive calls repeat.
    fixed: Vec<String>,
    /// Every name used by a pattern variable (fresh names avoid them).
    pattern_vars: BTreeSet<String>,
    used_rows: BTreeSet<usize>,
    span: Span,
    counter: usize,
    /// `equations` or `cases`, for diagnostics.
    noun: &'static str,
}

impl Elab {
    /// Compiles the equations of `d` into a body for the declared type `ret`
    /// (in the context of the parameters before `:`).
    pub(crate) fn compile_equations(
        &mut self,
        ctx: &Ctx,
        d: &Decl,
        ret: &Tm,
    ) -> Result<Expr, ElabError> {
        let arity = d.equations[0].patterns.len();
        for eq in &d.equations {
            if eq.patterns.len() != arity {
                return Err(ElabError::new(
                    eq.span,
                    format!(
                        "this equation has {} pattern(s), but the first one has {arity}",
                        eq.patterns.len()
                    ),
                ));
            }
        }

        // The matched arguments: the first `arity` binders of the declared type.
        let mut ty = self.eval_in(ctx, ret);
        let mut inductives = Vec::new();
        let mut binder_names = Vec::new();
        for i in 0..arity {
            let forced = self.whnf(&ty);
            let Val::Pi(name, icit, domain, clo) = &*forced else {
                return Err(ElabError::new(
                    d.ty.span(),
                    format!(
                        "the equations match {arity} argument(s), but the type of `{}` takes only {i}",
                        d.name
                    ),
                ));
            };
            if icit.inferred() {
                return Err(ElabError::new(
                    d.ty.span(),
                    "equations match explicit arguments; move implicit parameters before `:`",
                ));
            }
            inductives.push(self.inductive_head(domain));
            binder_names.push(name.clone());
            ty = self.inst(clo, var(ctx.depth() + i));
        }

        let mut compiler = Compiler {
            function: &d.name,
            fixed: d
                .binders
                .iter()
                .filter(|b| b.icit == Icit::Explicit)
                .map(|b| b.name.clone())
                .collect(),
            pattern_vars: BTreeSet::new(),
            used_rows: BTreeSet::new(),
            span: d.span,
            counter: 0,
            noun: "equations",
        };
        for eq in &d.equations {
            for p in &eq.patterns {
                collect_vars(p, &mut compiler.pattern_vars);
            }
        }
        let rows: Vec<Row> = d
            .equations
            .iter()
            .enumerate()
            .map(|(id, eq)| Row {
                id,
                patterns: eq.patterns.clone(),
                body: eq.body.clone(),
                renames: Vec::new(),
                span: eq.span,
            })
            .collect();

        // Column names: the first variable written for the argument, if free.
        let mut scope: Vec<String> = ctx.names.clone();
        let mut columns = Vec::new();
        for (i, inductive) in inductives.into_iter().enumerate() {
            let base = rows
                .iter()
                .find_map(|r| match &r.patterns[i] {
                    Pattern::Name(n, _)
                        if self.constructor_named(inductive.as_deref(), n).is_none() =>
                    {
                        Some(n.clone())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| readable(&binder_names[i], "x"));
            let name = compiler.fresh(&base, &scope);
            scope.push(name.clone());
            columns.push(Column {
                name,
                inductive,
                major: None,
            });
        }

        for row in &rows {
            let mut seen = BTreeSet::new();
            for (column, pattern) in columns.iter().zip(&row.patterns) {
                self.check_linear(column.inductive.as_deref(), pattern, &mut seen)?;
            }
        }
        let recursion = self.find_recursion(&mut compiler, &columns, &rows)?;
        let body = match recursion {
            // Columns are bound lazily: when they are matched, or at a leaf. A
            // column not yet bound stays in the expected type, so the recursor's
            // motive generalizes it (a hypothesis `h: P(t)` follows a split of `t`).
            None => self
                .compile_rows(&mut compiler, &columns, rows, &scope, None, 0)
                .map_err(|e| e.into_elab_error(compiler.noun, compiler.span))?,
            Some(rec) => {
                let outer: Vec<Column> = columns[..=rec.column].to_vec();
                let inner_scope: Vec<String> =
                    scope[..scope.len() - (columns.len() - rec.column - 1)].to_vec();
                let tree = self
                    .split(
                        &mut compiler,
                        &columns,
                        rows,
                        rec.column,
                        &inner_scope,
                        Some(&rec),
                        rec.column + 1,
                    )
                    .map_err(|e| e.into_elab_error(compiler.noun, compiler.span))?;
                lambda(&outer, tree, d.span)
            }
        };

        for (row, eq) in d.equations.iter().enumerate() {
            if !compiler.used_rows.contains(&row) {
                return Err(ElabError::new(
                    eq.span,
                    "this equation is never used: the equations before it already cover its patterns",
                ));
            }
        }
        let mut leftover = None;
        visit(&body, &mut Vec::new(), &mut |e, _| {
            if let Expr::Var(n, s) | Expr::Explicit(n, s) = e
                && n == &d.name
                && leftover.is_none()
            {
                leftover = Some(*s);
            }
            None
        });
        if let Some(span) = leftover {
            return Err(ElabError::new(
                span,
                format!(
                    "`{}` calls itself here in a way that is not structural recursion: each recursive call must \
                     pass, at the same argument position, a variable bound by a recursive field of the constructor \
                     matched there, and pass the earlier arguments unchanged",
                    d.name
                ),
            ));
        }
        Ok(body)
    }

    /// Compiles `match a, b { | p, q => e | … }` into recursor calls. A
    /// scrutinee that is a variable in scope is matched in place. Any other
    /// expression is named by a `let` for the pattern variables and
    /// eliminated as written, so the motive abstracts it in the expected type.
    pub(crate) fn compile_match(
        &mut self,
        ctx: &Ctx,
        scrutinees: &[Expr],
        arms: &[Equation],
        span: Span,
    ) -> Result<Expr, ElabError> {
        let arity = scrutinees.len();
        for arm in arms {
            if arm.patterns.len() != arity {
                return Err(ElabError::new(
                    arm.span,
                    format!(
                        "this case has {} pattern(s), but the `match` has {arity} value(s)",
                        arm.patterns.len()
                    ),
                ));
            }
        }
        let mut compiler = Compiler {
            function: "",
            fixed: Vec::new(),
            pattern_vars: BTreeSet::new(),
            used_rows: BTreeSet::new(),
            span,
            counter: 0,
            noun: "cases",
        };
        for arm in arms {
            for p in &arm.patterns {
                collect_vars(p, &mut compiler.pattern_vars);
            }
        }
        let mut scope: Vec<String> = ctx.names.clone();
        let mut columns = Vec::new();
        let mut named = Vec::new();
        for scrutinee in scrutinees {
            let inductive = self.probe(|this| {
                let mut ctx = ctx.clone();
                this.infer(&mut ctx, scrutinee).map(|(t, ty)| {
                    let (_, ty) = this.insert_implicits(&ctx, t, ty, scrutinee.span());
                    this.inductive_head(&ty)
                })
            })?;
            match scrutinee {
                Expr::Var(n, _) if ctx.lookup(n).is_some() => columns.push(Column {
                    name: n.clone(),
                    inductive,
                    major: None,
                }),
                _ => {
                    let name = compiler.fresh_avoiding_patterns("x", &scope);
                    scope.push(name.clone());
                    named.push((name.clone(), scrutinee.clone()));
                    columns.push(Column {
                        name,
                        inductive,
                        major: Some(scrutinee.clone()),
                    });
                }
            }
        }
        let rows: Vec<Row> = arms
            .iter()
            .enumerate()
            .map(|(id, arm)| Row {
                id,
                patterns: arm.patterns.clone(),
                body: arm.body.clone(),
                renames: Vec::new(),
                span: arm.span,
            })
            .collect();
        for row in &rows {
            let mut seen = BTreeSet::new();
            for (column, pattern) in columns.iter().zip(&row.patterns) {
                self.check_linear(column.inductive.as_deref(), pattern, &mut seen)?;
            }
        }
        let bound = columns.len();
        let tree = self
            .compile_rows(&mut compiler, &columns, rows, &scope, None, bound)
            .map_err(|e| e.into_elab_error(compiler.noun, compiler.span))?;
        for (row, arm) in arms.iter().enumerate() {
            if !compiler.used_rows.contains(&row) {
                return Err(ElabError::new(
                    arm.span,
                    "this case is never used: the cases before it already cover its patterns",
                ));
            }
        }
        Ok(named.into_iter().rev().fold(tree, |body, (name, value)| {
            Expr::Let(
                Box::new(LetBinding {
                    name,
                    ty: None,
                    value,
                    body,
                    opaque: false,
                }),
                span,
            )
        }))
    }

    /// The inductive family at the head of a type, if any.
    fn inductive_head(&self, ty: &crate::engine::V) -> Option<String> {
        match &*self.whnf(ty) {
            Val::Rigid(Head::Const(name, _), _)
                if self.sigs.contains_key(&format!("{name}.rec")) =>
            {
                Some(name.clone())
            }
            _ => None,
        }
    }

    fn constructors_of(&self, inductive: &str) -> Vec<String> {
        self.sigs
            .get(&format!("{inductive}.rec"))
            .and_then(|s| s.recursor.as_ref())
            .map(|r| r.constructors.clone())
            .unwrap_or_default()
    }

    /// The constructor `name` (written `succ` or `Nat.succ`) of `inductive`.
    fn constructor_named(&self, inductive: Option<&str>, name: &str) -> Option<String> {
        let inductive = inductive?;
        self.constructors_of(inductive).into_iter().find(|c| {
            c == name
                || c.strip_prefix(inductive)
                    .and_then(|rest| rest.strip_prefix('.'))
                    == Some(name)
        })
    }

    fn shape(&self, column: &Column, pattern: &Pattern) -> Result<Shape, ElabError> {
        match pattern {
            Pattern::Wild(_) => Ok(Shape::Wild),
            Pattern::Name(n, _) => Ok(
                match self.constructor_named(column.inductive.as_deref(), n) {
                    Some(c) => Shape::Ctor(c, Vec::new()),
                    None => Shape::Var(n.clone()),
                },
            ),
            Pattern::Ctor(n, args, span) => {
                match self.constructor_named(column.inductive.as_deref(), n) {
                    Some(c) => Ok(Shape::Ctor(c, args.clone())),
                    None => Err(ElabError::new(
                        *span,
                        match &column.inductive {
                            Some(i) => format!("`{n}` is not a constructor of `{i}`"),
                            None => format!(
                                "cannot match `{n}(…)` here: the argument's type is not an inductive type"
                            ),
                        },
                    )),
                }
            }
        }
    }

    /// Field binders of a constructor: (Pi binder name, inductive of its type), recursive fields.
    fn constructor_fields(&self, ctor: &str) -> Fields {
        let sig = &self.sigs[ctor];
        let meta = sig.constructor.as_ref().expect("constructor");
        let params = self
            .sigs
            .values()
            .find_map(|s| {
                s.recursor
                    .as_ref()
                    .filter(|r| r.constructors.iter().any(|c| c == ctor))
            })
            .map_or(0, |r| r.num_params);
        let mut fields = Vec::new();
        let mut ty: &Tm = &sig.ty;
        let mut position = 0;
        while let Tm::Pi(name, _, domain, codomain) = ty {
            if position >= params && fields.len() < meta.num_fields {
                let head = tm_head(domain).filter(|h| self.sigs.contains_key(&format!("{h}.rec")));
                fields.push((name.clone(), head));
            }
            position += 1;
            ty = codomain;
        }
        let functional = meta.ih_builders.iter().map(|b| b.is_some()).collect();
        (fields, meta.recursive.clone(), functional)
    }

    /// A variable may appear only once in the patterns of one equation.
    fn check_linear(
        &self,
        inductive: Option<&str>,
        p: &Pattern,
        seen: &mut BTreeSet<String>,
    ) -> Result<(), ElabError> {
        match p {
            Pattern::Wild(_) => Ok(()),
            Pattern::Name(n, s) => {
                if self.constructor_named(inductive, n).is_some() || seen.insert(n.clone()) {
                    Ok(())
                } else {
                    Err(ElabError::new(
                        *s,
                        format!("`{n}` appears twice in the patterns of this equation"),
                    ))
                }
            }
            Pattern::Ctor(n, args, _) => {
                let Some(ctor) = self.constructor_named(inductive, n) else {
                    return Ok(());
                };
                let (fields, _, _) = self.constructor_fields(&ctor);
                for (arg, (_, field)) in args.iter().zip(&fields) {
                    self.check_linear(field.as_deref(), arg, seen)?;
                }
                Ok(())
            }
        }
    }

    /// The argument on which the equations recurse structurally, if they recurse.
    fn find_recursion(
        &self,
        compiler: &mut Compiler<'_>,
        columns: &[Column],
        rows: &[Row],
    ) -> Result<Option<Recursion>, ElabError> {
        let any_call = rows
            .iter()
            .any(|r| !calls_of(&r.body, compiler.function).is_empty());
        if !any_call {
            return Ok(None);
        }
        for j in 0..columns.len() {
            if columns[j].inductive.is_none() {
                continue;
            }
            if rows
                .iter()
                .all(|row| self.calls_are_structural(compiler, columns, row, j))
            {
                return Ok(Some(Recursion { column: j }));
            }
        }
        let span = rows
            .iter()
            .flat_map(|r| calls_of(&r.body, compiler.function))
            .next()
            .map_or(compiler.span, |(_, s)| s);
        Err(ElabError::new(
            span,
            format!(
                "cannot find an argument on which `{}` recurses structurally: each recursive call must pass, at \
                 one argument position, a variable bound by a recursive field of the constructor matched there \
                 (as `n` in `succ(n)`), and pass the earlier arguments unchanged. Use `WellFounded.fix` from \
                 `std:wellfounded` for other recursion",
                compiler.function
            ),
        ))
    }

    fn calls_are_structural(
        &self,
        compiler: &Compiler<'_>,
        columns: &[Column],
        row: &Row,
        j: usize,
    ) -> bool {
        let calls = calls_of(&row.body, compiler.function);
        if calls.is_empty() {
            return true;
        }
        let Ok(Shape::Ctor(ctor, args)) = self.shape(&columns[j], &row.patterns[j]) else {
            return false;
        };
        let (_, recursive, functional) = self.constructor_fields(&ctor);
        let fixed = compiler.fixed.len();
        calls.iter().all(|(call_args, _)| {
            call_args.len() == fixed + columns.len()
                && call_args[..fixed]
                    .iter()
                    .zip(&compiler.fixed)
                    .all(|(a, f)| matches!(a, Expr::Var(n, _) if n == f))
                && (0..j).all(|i| {
                    match (
                        &call_args[fixed + i],
                        self.shape(&columns[i], &row.patterns[i]),
                    ) {
                        (Expr::Var(n, _), Ok(Shape::Var(v))) => n == &v,
                        _ => false,
                    }
                })
                && match &call_args[fixed + j] {
                    Expr::Var(n, _) => recursive.iter().zip(&functional).any(|(field, f)| {
                        !f && matches!(args.get(*field), Some(Pattern::Name(v, _)) if v == n)
                    }),
                    _ => false,
                }
        })
    }

    fn compile_rows(
        &mut self,
        compiler: &mut Compiler<'_>,
        columns: &[Column],
        rows: Vec<Row>,
        scope: &[String],
        missing: Option<(usize, &str)>,
        bound: usize,
    ) -> Result<Expr, MatchErr> {
        let Some(first) = rows.first() else {
            return Err(match missing {
                Some((col, pat)) => MatchErr::Missing {
                    col: Some(col),
                    pat: pat.to_string(),
                },
                None => MatchErr::Missing {
                    col: None,
                    pat: "_".to_string(),
                },
            });
        };
        let mut split_at = None;
        for (c, (column, pattern)) in columns.iter().zip(&first.patterns).enumerate() {
            if let Shape::Ctor(..) = self.shape(column, pattern).map_err(MatchErr::Elab)? {
                split_at = Some(c);
                break;
            }
        }
        match split_at {
            Some(c) if c >= bound => {
                let tree = self.split(compiler, columns, rows, c, scope, None, c + 1)?;
                Ok(lambda(&columns[bound..=c], tree, compiler.span))
            }
            Some(c) => self.split(compiler, columns, rows, c, scope, None, bound),
            None => {
                let row = rows.into_iter().next().expect("non-empty");
                compiler.used_rows.insert(row.id);
                let mut renames = row.renames.clone();
                for (column, pattern) in columns.iter().zip(&row.patterns) {
                    if let Shape::Var(v) = self.shape(column, pattern).map_err(MatchErr::Elab)? {
                        renames.push((v, column.name.clone()));
                    }
                }
                let map: BTreeMap<String, String> =
                    renames.into_iter().filter(|(a, b)| a != b).collect();
                Ok(lambda(
                    &columns[bound.min(columns.len())..],
                    rename(&row.body, &map),
                    compiler.span,
                ))
            }
        }
    }

    /// `I.rec(case₁, …, x)` on column `c`. With `recursion`, this is the
    /// structural split: the columns after `c` are bound inside each case and
    /// recursive calls become induction hypotheses.
    #[allow(clippy::too_many_arguments)]
    fn split(
        &mut self,
        compiler: &mut Compiler<'_>,
        columns: &[Column],
        rows: Vec<Row>,
        c: usize,
        scope: &[String],
        recursion: Option<&Recursion>,
        bound: usize,
    ) -> Result<Expr, MatchErr> {
        let span = compiler.span;
        let inductive = columns[c].inductive.clone().ok_or_else(|| {
            MatchErr::Elab(ElabError::new(
                rows[0].patterns[c].span(),
                "cannot match a constructor here: the argument's type is not an inductive type",
            ))
        })?;
        let mut cases = Vec::new();
        for ctor in self.constructors_of(&inductive) {
            let (fields, recursive, _) = self.constructor_fields(&ctor);
            let mut case_scope = scope.to_vec();
            // Field names: the first variable written for the field, or the constructor's binder name.
            let mut field_columns = Vec::new();
            for (k, (binder, field_inductive)) in fields.iter().enumerate() {
                let written =
                    rows.iter()
                        .find_map(|r| match self.shape(&columns[c], &r.patterns[c]) {
                            Ok(Shape::Ctor(name, args)) if name == ctor => match args.get(k) {
                                Some(Pattern::Name(n, _))
                                    if self
                                        .constructor_named(field_inductive.as_deref(), n)
                                        .is_none() =>
                                {
                                    Some(n.clone())
                                }
                                _ => None,
                            },
                            _ => None,
                        });
                let base = written.unwrap_or_else(|| readable(binder, "a"));
                let name = compiler.fresh(&base, &case_scope);
                case_scope.push(name.clone());
                field_columns.push(Column {
                    name,
                    inductive: field_inductive.clone(),
                    major: None,
                });
            }
            let mut ih_names = Vec::new();
            for field in &recursive {
                let base = format!("ih_{}", field_columns[*field].name);
                let name = compiler.fresh_avoiding_patterns(&base, &case_scope);
                case_scope.push(name.clone());
                ih_names.push(name);
            }

            // Specialize the rows to this constructor.
            let mut case_rows = Vec::new();
            for row in &rows {
                let (field_patterns, rename_to) = match self
                    .shape(&columns[c], &row.patterns[c])
                    .map_err(MatchErr::Elab)?
                {
                    Shape::Ctor(name, args) if name == ctor => {
                        if args.len() != fields.len() {
                            return Err(MatchErr::Elab(ElabError::new(
                                row.patterns[c].span(),
                                format!(
                                    "`{ctor}` takes {} field(s), but the pattern has {}",
                                    fields.len(),
                                    args.len()
                                ),
                            )));
                        }
                        (args, None)
                    }
                    Shape::Ctor(..) => continue,
                    Shape::Var(v) => (vec![Pattern::Wild(span); fields.len()], Some(v)),
                    Shape::Wild => (vec![Pattern::Wild(span); fields.len()], None),
                };
                let mut body = row.body.clone();
                if let Some(rec) = recursion {
                    body = replace_calls(
                        &body,
                        compiler,
                        rec.column,
                        &field_patterns,
                        &recursive,
                        &ih_names,
                    );
                }
                let mut renames = row.renames.clone();
                if let Some(v) = rename_to {
                    renames.push((v, columns[c].name.clone()));
                }
                let mut patterns = row.patterns.clone();
                patterns.splice(c..=c, field_patterns);
                case_rows.push(Row {
                    id: row.id,
                    patterns,
                    body,
                    renames,
                    span: row.span,
                });
            }
            let mut case_columns = columns.to_vec();
            case_columns.splice(c..=c, field_columns.clone());

            // The fields take the place of column `c`, which is bound; the
            // columns after the bound ones stay pending inside the case.
            let case_bound = bound - 1 + fields.len();
            let inner_res = match recursion {
                None => self.compile_rows(
                    compiler,
                    &case_columns,
                    case_rows,
                    &case_scope,
                    Some((c, &ctor)),
                    case_bound,
                ),
                Some(_) => {
                    let mut later_scope = case_scope.clone();
                    later_scope.extend(columns[c + 1..].iter().map(|col| col.name.clone()));
                    self.compile_rows(
                        compiler,
                        &case_columns,
                        case_rows,
                        &later_scope,
                        Some((c, &ctor)),
                        case_bound,
                    )
                }
            };
            let inner = match inner_res {
                Ok(expr) => expr,
                Err(MatchErr::Missing {
                    col: Some(sub_col),
                    pat: sub_pat,
                }) => {
                    if fields.is_empty() || (sub_col == c && sub_pat == ctor) {
                        return Err(MatchErr::Missing {
                            col: Some(c),
                            pat: if sub_col == c { sub_pat } else { ctor },
                        });
                    } else if sub_col >= c && sub_col < c + fields.len() {
                        let field_idx = sub_col - c;
                        let parts: Vec<&str> = (0..fields.len())
                            .map(|i| {
                                if i == field_idx {
                                    sub_pat.as_str()
                                } else {
                                    "_"
                                }
                            })
                            .collect();
                        return Err(MatchErr::Missing {
                            col: Some(c),
                            pat: format!("{ctor}({})", parts.join(", ")),
                        });
                    } else {
                        let adj_col = if sub_col > c {
                            sub_col - fields.len() + 1
                        } else {
                            sub_col
                        };
                        return Err(MatchErr::Missing {
                            col: Some(adj_col),
                            pat: sub_pat,
                        });
                    }
                }
                Err(other) => return Err(other),
            };
            let mut binders: Vec<Column> = field_columns;
            binders.extend(ih_names.into_iter().map(|name| Column {
                name,
                inductive: None,
                major: None,
            }));
            cases.push(lambda(&binders, inner, span));
        }
        let mut args = cases;
        args.push(
            columns[c]
                .major
                .clone()
                .unwrap_or_else(|| Expr::Var(columns[c].name.clone(), span)),
        );
        Ok(Expr::App(
            Box::new(Expr::Var(format!("{inductive}.rec"), span)),
            args,
            span,
        ))
    }
}

enum MatchErr {
    Missing { col: Option<usize>, pat: String },
    Elab(ElabError),
}

impl MatchErr {
    fn into_elab_error(self, noun: &str, span: Span) -> ElabError {
        match self {
            MatchErr::Missing { col: Some(_), pat } => ElabError::new(
                span,
                format!("the {noun} do not cover every case: none matches `{pat}` here"),
            ),
            MatchErr::Missing { col: None, .. } => {
                ElabError::new(span, format!("the {noun} do not cover every case"))
            }
            MatchErr::Elab(e) => e,
        }
    }
}

impl Compiler<'_> {
    /// `base`, or `base_N` when `base` is taken in `scope` or is the function itself.
    fn fresh(&mut self, base: &str, scope: &[String]) -> String {
        if !scope.iter().any(|s| s == base)
            && base != self.function
            && !self.fixed.iter().any(|f| f == base)
        {
            return base.to_string();
        }
        loop {
            self.counter += 1;
            let name = format!("{base}_{}", self.counter);
            if !scope.contains(&name) && !self.pattern_vars.contains(&name) {
                return name;
            }
        }
    }

    fn fresh_avoiding_patterns(&mut self, base: &str, scope: &[String]) -> String {
        if !self.pattern_vars.contains(base) {
            return self.fresh(base, scope);
        }
        loop {
            self.counter += 1;
            let name = format!("{base}_{}", self.counter);
            if !scope.contains(&name) && !self.pattern_vars.contains(&name) {
                return name;
            }
        }
    }
}

/// A name readable in goals: the binder's own name unless it is a placeholder.
fn readable(name: &str, fallback: &str) -> String {
    if name.is_empty() || name == "_" || name == "x" {
        fallback.to_string()
    } else {
        name.to_string()
    }
}

fn tm_head(t: &Tm) -> Option<String> {
    match t {
        Tm::Const(name, _) => Some(name.clone()),
        Tm::App(f, _) => tm_head(f),
        _ => None,
    }
}

fn collect_vars(p: &Pattern, out: &mut BTreeSet<String>) {
    match p {
        Pattern::Wild(_) => {}
        Pattern::Name(n, _) => {
            out.insert(n.clone());
        }
        Pattern::Ctor(_, args, _) => args.iter().for_each(|a| collect_vars(a, out)),
    }
}

fn lambda(binders: &[Column], body: Expr, span: Span) -> Expr {
    if binders.is_empty() {
        return body;
    }
    Expr::Lam(
        binders
            .iter()
            .map(|b| Binder {
                name: b.name.clone(),
                icit: Icit::Explicit,
                ty: None,
                span,
            })
            .collect(),
        Box::new(body),
        span,
    )
}

/// Every call `f(args…)` in `e`, with its span.
fn calls_of(e: &Expr, f: &str) -> Vec<(Vec<Expr>, Span)> {
    let mut calls = Vec::new();
    visit(e, &mut Vec::new(), &mut |e, _| {
        if let Expr::App(head, args, span) = e
            && matches!(&**head, Expr::Var(n, _) if n == f)
        {
            calls.push((args.clone(), *span));
        }
        None
    });
    calls
}

/// Replaces structural calls `f(fixed…, earlier…, field, later…)` by `ih(later…)`.
fn replace_calls(
    body: &Expr,
    compiler: &Compiler<'_>,
    column: usize,
    field_patterns: &[Pattern],
    recursive: &[usize],
    ih_names: &[String],
) -> Expr {
    let fixed = compiler.fixed.len();
    let function = compiler.function;
    map(body, &mut Vec::new(), &mut |e, _| {
        let Expr::App(head, args, span) = e else {
            return None;
        };
        if !matches!(&**head, Expr::Var(n, _) if n == function) || args.len() <= fixed + column {
            return None;
        }
        let Expr::Var(arg, _) = &args[fixed + column] else {
            return None;
        };
        let r = recursive.iter().position(
            |field| matches!(field_patterns.get(*field), Some(Pattern::Name(v, _)) if v == arg),
        )?;
        let later: Vec<Expr> = args[fixed + column + 1..].to_vec();
        let ih = Expr::Var(ih_names[r].clone(), *span);
        Some(if later.is_empty() {
            ih
        } else {
            Expr::App(Box::new(ih), later, *span)
        })
    })
}

/// Simultaneous renaming of free variables.
fn rename(body: &Expr, map_names: &BTreeMap<String, String>) -> Expr {
    if map_names.is_empty() {
        return body.clone();
    }
    map(body, &mut Vec::new(), &mut |e, bound| match e {
        Expr::Var(n, s) if !bound.contains(n) => map_names.get(n).map(|m| Expr::Var(m.clone(), *s)),
        Expr::Explicit(n, s) if !bound.contains(n) => {
            map_names.get(n).map(|m| Expr::Explicit(m.clone(), *s))
        }
        _ => None,
    })
}

pub(crate) type Callback<'c> = dyn FnMut(&Expr, &[String]) -> Option<Expr> + 'c;

fn visit(e: &Expr, bound: &mut Vec<String>, f: &mut Callback<'_>) {
    let _ = map(e, bound, f);
}

/// Rebuilds `e`, replacing every subterm for which `f` returns `Some`.
/// `bound` holds the names bound around the subterm (λ, Π, and proof-step names).
pub(crate) fn map(e: &Expr, bound: &mut Vec<String>, f: &mut Callback<'_>) -> Expr {
    if let Some(replaced) = f(e, bound) {
        return replaced;
    }
    match e {
        Expr::Var(..)
        | Expr::Explicit(..)
        | Expr::Sort(..)
        | Expr::Hole(..)
        | Expr::Num(..)
        | Expr::NatLit(..)
        | Expr::Term(..) => e.clone(),
        Expr::App(head, args, s) => Expr::App(
            Box::new(map(head, bound, f)),
            args.iter().map(|a| map(a, bound, f)).collect(),
            *s,
        ),
        Expr::Lam(binders, body, s) | Expr::Pi(binders, body, s) => {
            let depth = bound.len();
            let mut new_binders = Vec::new();
            for b in binders {
                new_binders.push(Binder {
                    ty: b.ty.as_ref().map(|t| map(t, bound, f)),
                    ..b.clone()
                });
                bound.push(b.name.clone());
            }
            let body = map(body, bound, f);
            bound.truncate(depth);
            if matches!(e, Expr::Lam(..)) {
                Expr::Lam(new_binders, Box::new(body), *s)
            } else {
                Expr::Pi(new_binders, Box::new(body), *s)
            }
        }
        Expr::Ascribe(a, b, s) => {
            Expr::Ascribe(Box::new(map(a, bound, f)), Box::new(map(b, bound, f)), *s)
        }
        Expr::Eq(a, b, s) => Expr::Eq(Box::new(map(a, bound, f)), Box::new(map(b, bound, f)), *s),
        Expr::By(tactics, s) => Expr::By(map_tactics(tactics, bound, f), *s),
        Expr::Let(binding, s) => {
            let ty = binding.ty.as_ref().map(|t| map(t, bound, f));
            let value = map(&binding.value, bound, f);
            bound.push(binding.name.clone());
            let body = map(&binding.body, bound, f);
            bound.pop();
            Expr::Let(
                Box::new(LetBinding {
                    name: binding.name.clone(),
                    ty,
                    value,
                    body,
                    opaque: binding.opaque,
                }),
                *s,
            )
        }
        Expr::Match(scrutinees, arms, s) => {
            let scrutinees = scrutinees.iter().map(|e| map(e, bound, f)).collect();
            let arms = arms
                .iter()
                .map(|arm| {
                    let depth = bound.len();
                    let mut vars = BTreeSet::new();
                    for p in &arm.patterns {
                        collect_vars(p, &mut vars);
                    }
                    bound.extend(vars);
                    let body = map(&arm.body, bound, f);
                    bound.truncate(depth);
                    Equation {
                        patterns: arm.patterns.clone(),
                        body,
                        span: arm.span,
                    }
                })
                .collect();
            Expr::Match(scrutinees, arms, *s)
        }
    }
}

fn map_tactics(tactics: &[Tactic], bound: &mut Vec<String>, f: &mut Callback<'_>) -> Vec<Tactic> {
    let depth = bound.len();
    let mut out = Vec::new();
    for t in tactics {
        let mapped = match t {
            Tactic::Intro(names, s) => {
                bound.extend(names.iter().map(|(n, _)| n.clone()));
                Tactic::Intro(names.clone(), *s)
            }
            Tactic::Exact(e, s) => Tactic::Exact(map(e, bound, f), *s),
            Tactic::Apply(e, s) => Tactic::Apply(map(e, bound, f), *s),
            Tactic::Reshape(e, s) => Tactic::Reshape(map(e, bound, f), *s),
            Tactic::Derive {
                name,
                ty,
                proof,
                span,
            } => {
                let derived = Tactic::Derive {
                    name: name.clone(),
                    ty: map(ty, bound, f),
                    proof: map(proof, bound, f),
                    span: *span,
                };
                bound.push(name.clone());
                derived
            }
            Tactic::Focus(ts, s) => Tactic::Focus(map_tactics(ts, bound, f), *s),
            Tactic::Choose(branches, s) => Tactic::Choose(
                branches
                    .iter()
                    .map(|ts| map_tactics(ts, bound, f))
                    .collect(),
                *s,
            ),
            Tactic::Chain(steps, s) => Tactic::Chain(
                steps
                    .iter()
                    .map(|step| crate::syntax::ChainStep {
                        endpoint: map(&step.endpoint, bound, f),
                        proof: map(&step.proof, bound, f),
                    })
                    .collect(),
                *s,
            ),
            Tactic::Rw(rules, s) | Tactic::Simplify(rules, s) => {
                let rules = rules
                    .iter()
                    .map(|r| crate::syntax::RwRule {
                        reverse: r.reverse,
                        rule: map(&r.rule, bound, f),
                    })
                    .collect();
                if matches!(t, Tactic::Rw(..)) {
                    Tactic::Rw(rules, *s)
                } else {
                    Tactic::Simplify(rules, *s)
                }
            }
            Tactic::Induction {
                var,
                var_span,
                cases,
                generalizing,
                span,
            } => {
                let var = match f(&Expr::Var(var.clone(), *var_span), bound) {
                    Some(Expr::Var(n, _)) => n,
                    _ => var.clone(),
                };
                let cases = cases
                    .iter()
                    .map(|case| {
                        let inner = bound.len();
                        bound.extend(case.names.iter().map(|(n, _)| n.clone()));
                        let tactics = map_tactics(&case.tactics, bound, f);
                        bound.truncate(inner);
                        crate::syntax::Case {
                            tactics,
                            ..case.clone()
                        }
                    })
                    .collect();
                Tactic::Induction {
                    var,
                    var_span: *var_span,
                    cases,
                    generalizing: generalizing.clone(),
                    span: *span,
                }
            }
            Tactic::Simp(rules, s) => Tactic::Simp(
                rules
                    .iter()
                    .map(|r| crate::syntax::RwRule {
                        reverse: r.reverse,
                        rule: map(&r.rule, bound, f),
                    })
                    .collect(),
                *s,
            ),
            Tactic::Rfl(_)
            | Tactic::Recall(_)
            | Tactic::Construct(_)
            | Tactic::Left(_)
            | Tactic::Right(_)
            | Tactic::Contradict(_)
            | Tactic::Decide(_)
            | Tactic::Ring(_)
            | Tactic::Omega(_)
            | Tactic::Search(_) => t.clone(),
        };
        out.push(mapped);
    }
    bound.truncate(depth);
    out
}
