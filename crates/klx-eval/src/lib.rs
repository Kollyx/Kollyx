#![allow(clippy::result_large_err, clippy::type_complexity)]

pub mod blake3;
pub mod hir;
pub mod quantity;
pub mod typed;

pub use quantity::Quantity;

pub use hir::*;
pub use typed::CompiledTemplate;

/// Computes a deterministic `(version, blake3_hex)` fingerprint of the embedded `klx-proof` stdlib.
pub fn stdlib_fingerprint() -> (&'static str, String) {
    let mut entries: Vec<(&str, &str)> = klx_proof::stdlib_sources().to_vec();
    entries.sort_by_key(|(name, _)| *name);
    let mut buf = Vec::new();
    for (name, src) in entries {
        buf.extend_from_slice(name.as_bytes());
        buf.push(0);
        buf.extend_from_slice(src.as_bytes());
        buf.push(0);
    }
    (klx_proof::stdlib_version(), blake3::blake3_hex(&buf))
}

use klx_syntax::{
    BinaryOp, BodyItem, CallStmt, ComputeBlock, DataBlock, Diagnostic, Expr, FnDecl, ForStmt,
    FormalDecl, IfStmt, KvPair, MacroDecl, Modifier, PackageDecl, PreludeBlock, Program,
    ScopedItem, SourceBlock, Span, Stmt, TargetBlock, TargetKind, TemplateDecl, VerifyDecl,
    parse_str, suggest_closest,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    String(String),
    Int(i64),
    Bool(bool),
    /// TeX produced by a ```tex block, a `tex`-typed argument, or a `template` expansion.
    Tex(String),
    /// `9.81`, `5 m/s`, `100 km/h` — number with a physical dimension.
    Quantity(Quantity),
    /// `Author { name: "Ada", ... }`
    Struct {
        type_name: String,
        fields: BTreeMap<String, Value>,
    },
    /// `Track.Research` or `Track.Short(pages: 4)`
    Enum {
        type_name: String,
        variant: String,
        fields: BTreeMap<String, Value>,
    },
    List(Vec<Value>),
    Map(BTreeMap<String, Value>),
}

impl Value {
    pub fn as_string(&self) -> String {
        match self {
            Self::String(s) | Self::Tex(s) => s.clone(),
            Self::Quantity(q) => q.to_string(),
            Self::Struct { type_name, fields } => {
                let inner = fields
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, v.as_string()))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{} {{ {} }}", type_name, inner)
            }
            Self::Enum {
                type_name,
                variant,
                fields,
            } => {
                if fields.is_empty() {
                    format!("{}.{}", type_name, variant)
                } else {
                    let inner = fields
                        .iter()
                        .map(|(k, v)| format!("{}: {}", k, v.as_string()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{}.{}({})", type_name, variant, inner)
                }
            }
            Self::Int(i) => i.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::List(items) => items
                .iter()
                .map(Self::as_string)
                .collect::<Vec<_>>()
                .join(", "),
            Self::Map(_) => "<map>".to_string(),
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Int(i) => *i != 0,
            Self::String(s) => !s.is_empty(),
            Self::Tex(t) => !t.trim().is_empty(),
            Self::Quantity(q) => q.si != 0.0,
            Self::Struct { .. } | Self::Enum { .. } => true,
            Self::List(l) => !l.is_empty(),
            Self::Map(m) => !m.is_empty(),
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::String(s) => s.parse().ok(),
            Self::Quantity(q) if q.is_dimensionless() && q.si.fract() == 0.0 => Some(q.si as i64),
            _ => None,
        }
    }

    pub fn as_string_vec(&self) -> Vec<String> {
        match self {
            Self::List(items) => items.iter().map(Self::as_string).collect(),
            other => vec![other.as_string()],
        }
    }
}

fn scoped_to_body_items(items: &[ScopedItem]) -> Vec<BodyItem> {
    items
        .iter()
        .filter_map(|s| match s {
            ScopedItem::Body(b) => Some(b.clone()),
            ScopedItem::Stmt(Stmt::If(i)) => Some(BodyItem::If(i.clone())),
            ScopedItem::Stmt(Stmt::When(w)) => Some(BodyItem::When(w.clone())),
            ScopedItem::Stmt(Stmt::Match(m)) => Some(BodyItem::Match(m.clone())),
            ScopedItem::Stmt(_) => None,
        })
        .collect()
}

fn traverse_value_fields(mut cur: Value, segs: &[String]) -> Option<Value> {
    for seg in segs {
        cur = match &cur {
            Value::Struct { fields, .. } | Value::Enum { fields, .. } | Value::Map(fields) => {
                fields.get(seg)?.clone()
            }
            _ => return None,
        };
    }
    Some(cur)
}

pub struct Evaluator {
    pub ctx: EvalContext,
    pub base_dir: PathBuf,
    pub file: String,
    pub vars: BTreeMap<String, Value>,
    pub fns: BTreeMap<String, FnDecl>,
    pub macros: BTreeMap<String, MacroDecl>,
    pub templates: BTreeMap<String, CompiledTemplate>,
    /// `label` arguments already emitted by template expansions (duplicate `\label` detection).
    pub labels_seen: BTreeMap<String, String>,
    /// `cite` arguments awaiting lookup in the declared `sources` blocks: (key, file, span).
    pub pending_cites: Vec<(String, String, Span)>,
    pub call_depth: usize,
    pub eval_steps: usize,
    pub started_at: std::time::Instant,
    pub plan: BuildPlan,
    pub docs: BTreeMap<usize, String>,
    pub cur_file: String,
    /// Directory of the module currently being evaluated (relative imports resolve against it).
    pub cur_dir: PathBuf,
    /// Canonical paths of the modules currently being imported (cycle detection).
    pub import_stack: Vec<PathBuf>,
    /// `let` constants in declaration order, with the value each one shadowed (scope restore).
    pub const_stack: Vec<(String, Option<Value>)>,
    /// Index in `const_stack` where the innermost scope (`fn`/`macro` body, loop iteration) starts.
    pub const_scope_start: usize,
    /// `-D name=value` overrides that matched a `let`.
    pub defines_used: std::collections::BTreeSet<String>,
    /// Non-`pub` symbols from imported modules: `qualified_key -> (kind, origin_file, bare_name)`.
    pub private_symbols: BTreeMap<String, (&'static str, String, String)>,
    /// Origin `(module_ns, file)` for functions, macros, templates, and `let` constants.
    pub symbol_origins: BTreeMap<String, (Option<String>, String)>,
    /// Active module namespace while executing a function or macro from an imported module.
    pub cur_module_ns: Option<String>,
    /// Counter for generating unique internal namespaces for cached/selective imports.
    pub next_import_id: usize,
    /// Declared `struct` types (`name -> resolved fields`).
    pub struct_defs: BTreeMap<String, Vec<typed::ResolvedParam>>,
    /// Declared `enum` types (`name -> variant -> resolved fields`).
    pub enum_defs: BTreeMap<String, BTreeMap<String, Vec<typed::ResolvedParam>>>,
    /// Declared `trait` interfaces (`name -> TraitDecl`).
    pub traits: BTreeMap<String, klx_syntax::TraitDecl>,
    /// Inherent and trait methods attached to `struct` / `enum` types (`type_key -> method_name -> FnDecl`).
    pub type_methods: BTreeMap<String, BTreeMap<String, FnDecl>>,
    /// Trait implementations (`(trait_key, type_key) -> method_name -> FnDecl`).
    pub trait_impls: BTreeMap<(String, String), BTreeMap<String, FnDecl>>,
    /// Composable publication/style profiles (`name -> ProfileDecl`).
    pub profiles: BTreeMap<String, klx_syntax::ProfileDecl>,
    /// Import-once cache keyed by canonical module path (`A -> B, C` and `B, C -> D` evaluates `D` once).
    pub module_cache: BTreeMap<PathBuf, CachedModule>,
    /// Number of times each canonical module path was evaluated (1 for cached modules).
    pub module_eval_counts: BTreeMap<PathBuf, usize>,
    /// Verified `.kxp` definitions imported into this evaluator for direct execution.
    pub kxp_fns: BTreeMap<String, KxpBridgeFn>,
}

#[derive(Clone)]
pub struct KxpBridgeFn {
    pub session: std::rc::Rc<klx_proof::Session>,
    pub decl_name: String,
}

impl std::fmt::Debug for KxpBridgeFn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KxpBridgeFn")
            .field("decl_name", &self.decl_name)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct CachedModule {
    pub mod_ns: String,
    pub origin_file: String,
}

impl Evaluator {
    pub fn new(ctx: EvalContext, base_dir: impl Into<PathBuf>, file: impl Into<String>) -> Self {
        let base_dir: PathBuf = base_dir.into();
        Self {
            ctx,
            cur_dir: base_dir.clone(),
            import_stack: Vec::new(),
            const_stack: Vec::new(),
            const_scope_start: 0,
            defines_used: std::collections::BTreeSet::new(),
            private_symbols: BTreeMap::new(),
            symbol_origins: BTreeMap::new(),
            cur_module_ns: None,
            next_import_id: 0,
            struct_defs: BTreeMap::new(),
            enum_defs: BTreeMap::new(),
            traits: BTreeMap::new(),
            type_methods: BTreeMap::new(),
            trait_impls: BTreeMap::new(),
            profiles: BTreeMap::new(),
            module_cache: BTreeMap::new(),
            module_eval_counts: BTreeMap::new(),
            kxp_fns: BTreeMap::new(),
            base_dir,
            file: file.into(),
            vars: BTreeMap::new(),
            fns: BTreeMap::new(),
            macros: BTreeMap::new(),
            templates: BTreeMap::new(),
            labels_seen: BTreeMap::new(),
            pending_cites: Vec::new(),
            call_depth: 0,
            eval_steps: 0,
            started_at: std::time::Instant::now(),
            plan: BuildPlan::default(),
            docs: BTreeMap::new(),
            cur_file: String::new(),
        }
    }

    pub fn eval_program(mut self, program: &Program) -> Result<BuildPlan, Diagnostic> {
        self.docs = program.docs.clone();
        self.cur_file = self.file.clone();
        self.plan.module_doc = program.module_doc.clone();
        typed::static_check_program(program, &self.file)?;
        for stmt in &program.statements {
            self.eval_stmt(stmt, None)?;
        }
        self.check_pending_cites()?;
        self.check_unused_defines()?;
        Ok(self.plan)
    }

    /// `cite`-typed arguments must name a key declared in some `sources` block (in any order).
    fn check_pending_cites(&self) -> Result<(), Diagnostic> {
        let known: Vec<&str> = self
            .plan
            .source_blocks
            .values()
            .flatten()
            .map(|s| s.id.as_str())
            .collect();
        for (key, file, span) in &self.pending_cites {
            if known.contains(&key.as_str()) {
                continue;
            }
            let mut d = Diagnostic::error(
                "E0225",
                file,
                *span,
                format!("unknown citation key `{}`", key),
            )
            .with_label("not declared in any `sources` block");
            d = match suggest_closest(key, known.iter().copied()) {
                Some(c) => d.with_hint(format!("did you mean `{}`?", c)),
                None => d.with_hint(format!(
                    "declare it: `sources refs {{ {} = doi:...; }}`",
                    key
                )),
            };
            return Err(d);
        }
        Ok(())
    }

    /// Every `-D name=value` must name a top-level `let` constant.
    fn check_unused_defines(&self) -> Result<(), Diagnostic> {
        for name in self.ctx.defines.keys() {
            if self.defines_used.contains(name) {
                continue;
            }
            let consts: Vec<&str> = self.const_stack.iter().map(|(n, _)| n.as_str()).collect();
            let mut d = Diagnostic::error(
                "E0242",
                "kollyx -D",
                Span::NONE,
                format!(
                    "`-D {}=...` does not match any top-level `let` constant",
                    name
                ),
            );
            d = match suggest_closest(name, consts.iter().copied()) {
                Some(c) => d.with_hint(format!("did you mean `-D {}=...`?", c)),
                None => d.with_hint(format!(
                    "declare it in `{}`: `let {} = ...;`",
                    self.file, name
                )),
            };
            return Err(d);
        }
        Ok(())
    }

    /// Converts a `-D name=value` string to the type of the constant's declared value.
    fn apply_define(
        &self,
        name: &str,
        raw: &str,
        declared: Value,
        span: Span,
    ) -> Result<Value, Diagnostic> {
        let bad = |expected: &str| {
            Diagnostic::error(
                "E0241",
                &self.cur_file,
                span,
                format!(
                    "`-D {}={}` does not match the type of constant `{}`: expected `{}`",
                    name, raw, name, expected
                ),
            )
            .with_label("constant declared here")
        };
        Ok(match declared {
            Value::Int(_) => Value::Int(raw.trim().parse().map_err(|_| bad("int"))?),
            Value::Bool(_) => match raw.trim() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => return Err(bad("bool")),
            },
            Value::String(_) => Value::String(raw.to_string()),
            Value::Tex(_) => Value::Tex(raw.to_string()),
            Value::List(_) => return Err(bad("list (lists cannot be overridden from the CLI)")),
            Value::Map(_) => return Err(bad("map (maps cannot be overridden from the CLI)")),
            Value::Struct { .. } | Value::Enum { .. } => {
                return Err(bad(
                    "struct/enum (compound values cannot be overridden from the CLI)",
                ));
            }
            // `-D speed=120` keeps the declared unit; `-D "speed=120 km/h"` names one.
            Value::Quantity(q) => {
                let raw = raw.trim();
                // Longest numeric prefix (`120`, `3e8`, `1.5`); the rest is the unit.
                let split = (1..=raw.len())
                    .rev()
                    .find(|&i| raw.is_char_boundary(i) && raw[..i].parse::<f64>().is_ok())
                    .unwrap_or(0);
                let (num, rest) = (raw[..split].trim(), raw[split..].trim());
                let unit = if rest.is_empty() {
                    q.unit.as_str()
                } else {
                    rest
                };
                let expected = format!(
                    "quantity<{}>",
                    if q.unit.is_empty() { "1" } else { &q.unit }
                );
                let parsed = Quantity::parse(num, unit).map_err(|_| bad(&expected))?;
                if parsed.dim != q.dim {
                    return Err(bad(&expected));
                }
                Value::Quantity(parsed)
            }
        })
    }

    /// Opens a `let` scope (fn/macro body, loop iteration); returns the token for `exit_const_scope`.
    fn enter_const_scope(&mut self) -> (usize, usize) {
        let saved = (self.const_stack.len(), self.const_scope_start);
        self.const_scope_start = self.const_stack.len();
        saved
    }

    /// Drops the constants declared since `enter_const_scope`, restoring what they shadowed.
    fn exit_const_scope(&mut self, saved: (usize, usize)) {
        while self.const_stack.len() > saved.0 {
            let (name, shadowed) = self.const_stack.pop().expect("len checked");
            match shadowed {
                Some(v) => {
                    self.vars.insert(name, v);
                }
                None => {
                    self.vars.remove(&name);
                }
            }
        }
        self.const_scope_start = saved.1;
    }

    /// `build.*` variables: build date (from `SOURCE_DATE_EPOCH` when set), CLI mode, version.
    fn build_var(&self, field: &str, span: Span) -> Result<Value, Diagnostic> {
        let epoch = self.ctx.build_epoch.unwrap_or_else(build_epoch_now);
        let (y, m, d) = civil_from_unix(epoch);
        Ok(match field {
            "year" => Value::Int(y),
            "month" => Value::Int(m as i64),
            "day" => Value::Int(d as i64),
            "date" => Value::String(format!("{:04}-{:02}-{:02}", y, m, d)),
            "timestamp" => Value::Int(epoch),
            "target" => Value::String(self.ctx.target_filter.clone().unwrap_or_default()),
            "anonymize" => Value::Bool(self.ctx.anonymize),
            "solutions" => Value::Bool(self.ctx.solutions),
            "kollyx_version" => Value::String(env!("CARGO_PKG_VERSION").to_string()),
            other => {
                let mut diag = Diagnostic::error(
                    "E0243",
                    &self.cur_file,
                    span,
                    format!("unknown build variable `build.{}`", other),
                )
                .with_label("not a build variable");
                diag = match suggest_closest(other, BUILD_VARS.iter().copied()) {
                    Some(c) => diag.with_hint(format!("did you mean `build.{}`?", c)),
                    None => diag.with_hint(format!(
                        "available: {}",
                        BUILD_VARS
                            .iter()
                            .map(|v| format!("build.{}", v))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                };
                return Err(diag);
            }
        })
    }

    fn known_type_names(&self) -> std::collections::BTreeSet<String> {
        let mut names = std::collections::BTreeSet::new();
        for k in self.struct_defs.keys().chain(self.enum_defs.keys()) {
            names.insert(k.clone());
            if let Some(ns) = &self.cur_module_ns
                && let Some(bare) = k.strip_prefix(&format!("{}.", ns))
            {
                names.insert(bare.to_string());
            }
        }
        names
    }

    fn resolve_type_key(&self, key: &str) -> String {
        if let Some(ns) = &self.cur_module_ns {
            let q = format!("{}.{}", ns, key);
            if self.struct_defs.contains_key(&q)
                || self.enum_defs.contains_key(&q)
                || self.traits.contains_key(&q)
                || self.profiles.contains_key(&q)
            {
                return q;
            }
        }
        key.to_string()
    }

    fn compile_template(&self, t: &TemplateDecl) -> Result<CompiledTemplate, Diagnostic> {
        let file = self.cur_file.clone();
        let kt = self.known_type_names();
        let params =
            typed::resolve_params_with_types(&t.params, &file, (!kt.is_empty()).then_some(&kt))?;
        let nodes = typed::parse_template_body(&t.body).map_err(|e| {
            Diagnostic::error(
                "E0232",
                &file,
                t.body_span,
                format!("invalid template `{}`: {}", t.name, e),
            )
        })?;
        let scope: BTreeMap<String, typed::ParamType> = params
            .iter()
            .map(|p| (p.name.clone(), p.ty.clone()))
            .collect();
        if let Err((msg, hint)) = typed::check_template_scope(&nodes, &scope) {
            let mut d = Diagnostic::error(
                "E0233",
                &file,
                t.body_span,
                format!("template `{}`: {}", t.name, msg),
            );
            if let Some(h) = hint {
                d = d.with_hint(h);
            }
            return Err(d);
        }
        typed::check_static_balance(&nodes).map_err(|e| {
            Diagnostic::error(
                "E0234",
                &file,
                t.body_span,
                format!("template `{}` has malformed TeX: {}", t.name, e),
            )
        })?;
        Ok(CompiledTemplate {
            name: t.name.clone(),
            params,
            nodes,
            file,
        })
    }

    /// Matches, evaluates and type-checks the arguments of a typed call.
    fn bind_args(
        &mut self,
        kind: &str,
        callee: &str,
        params: &[typed::ResolvedParam],
        args: &[Expr],
        span: Span,
    ) -> Result<Vec<(String, Value, typed::ParamType)>, Diagnostic> {
        let file = self.cur_file.clone();
        let slots = typed::match_args(kind, callee, params, args, span, &file)?;
        let mut out = Vec::with_capacity(params.len());
        for (p, slot) in params.iter().zip(slots) {
            let (raw, arg_span) = match (slot, &p.default) {
                (Some(e), _) => (self.eval_expr(e)?, e.span()),
                (None, Some(def)) => (self.eval_expr(def)?, def.span()),
                (None, None) => (p.ty.empty_value(), span),
            };
            let v = typed::check_value(&p.ty, raw)
                .map_err(|reason| typed::type_error(kind, callee, p, arg_span, &file, reason))?;
            let mut cites = Vec::new();
            typed::collect_cites(&p.ty, &v, &mut cites);
            for c in cites {
                self.pending_cites.push((c, file.clone(), arg_span));
            }
            out.push((p.name.clone(), v, p.ty.clone()));
        }
        Ok(out)
    }

    fn check_visibility(&self, key: &str, span: Span) -> Result<(), Diagnostic> {
        if let Some((kind, origin_file, bare)) = self.private_symbols.get(key)
            && self.cur_file != *origin_file
        {
            let kw = match *kind {
                "function" => "fn",
                "template" => "template",
                "macro" => "macro",
                "constant" => "let",
                other => other,
            };
            return Err(Diagnostic::error(
                "E0270",
                &self.cur_file,
                span,
                format!("{} `{}` is private", kind, key),
            )
            .with_hint(format!(
                "mark it with `pub {} {}` in `{}` to export it",
                kw, bare, origin_file
            )));
        }
        Ok(())
    }

    fn resolve_var_key(&self, key: &str) -> String {
        if let Some(ns) = &self.cur_module_ns {
            let q = format!("{}.{}", ns, key);
            if self.vars.contains_key(&q) {
                return q;
            }
        }
        key.to_string()
    }

    fn resolve_callable_key(&self, key: &str) -> String {
        if let Some(ns) = &self.cur_module_ns {
            let q = format!("{}.{}", ns, key);
            if self.fns.contains_key(&q)
                || self.templates.contains_key(&q)
                || self.macros.contains_key(&q)
            {
                return q;
            }
        }
        key.to_string()
    }

    fn eval_template_call(
        &mut self,
        key: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, Diagnostic> {
        self.check_visibility(key, span)?;
        let tpl = self.templates.get(key).cloned().ok_or_else(|| {
            Diagnostic::error(
                "E0211",
                &self.cur_file,
                span,
                format!("undefined template `{}`", key),
            )
        })?;
        let bound = self.bind_args("template", key, &tpl.params, args, span)?;
        for (name, v, ty) in &bound {
            if *ty != typed::ParamType::Label {
                continue;
            }
            let label = v.as_string();
            if label.is_empty() {
                continue;
            }
            if let Some(prev) = self.labels_seen.get(&label) {
                return Err(Diagnostic::error(
                    "E0226",
                    &self.cur_file,
                    span,
                    format!(
                        "duplicate label `{}` (argument `{}` of template `{}`)",
                        label, name, key
                    ),
                )
                .with_note(format!(
                    "first defined by an expansion of template `{}`",
                    prev
                ))
                .with_hint("every `label` passed to a template must be unique in the project"));
            }
            self.labels_seen.insert(label, key.to_string());
        }
        let ctx: BTreeMap<String, (Value, typed::ParamType)> =
            bound.into_iter().map(|(n, v, t)| (n, (v, t))).collect();
        let out = typed::render_nodes(&tpl.nodes, &ctx).map_err(|e| {
            Diagnostic::error(
                "E0228",
                &self.cur_file,
                span,
                format!("cannot expand template `{}`: {}", key, e),
            )
        })?;
        typed::check_tex_balance(&out).map_err(|e| {
            Diagnostic::error(
                "E0229",
                &self.cur_file,
                span,
                format!(
                    "expansion of template `{}` produces malformed TeX: {}",
                    key, e
                ),
            )
            .with_note(format!("template declared in `{}`", tpl.file))
        })?;
        Ok(Value::Tex(out))
    }

    fn resolve_import(&self, imp: &klx_syntax::ImportStmt) -> Result<PathBuf, Diagnostic> {
        let raw = imp.path.as_str();
        let pkg_spec = raw
            .strip_prefix("pkg:")
            .or_else(|| raw.strip_prefix("kpm:"))
            .or_else(|| is_bare_package_specifier(raw).then_some(raw));
        if let Some(spec) = pkg_spec {
            return resolve_installed_pkg_entry(&self.base_dir, spec).ok_or_else(|| {
                Diagnostic::error(
                    "E0201",
                    &self.file,
                    imp.span,
                    format!("installed Vellyum package module `{}` not found in `.kollyx/packages/`", spec),
                )
                .with_hint(format!(
                    "run `kollyx install {}` first (syntax: `import \"name[@ver][/module]\" as alias;`)",
                    spec.split(['/', '@']).next().unwrap_or(spec)
                ))
            });
        }
        let mut p = self.cur_dir.join(raw);
        if !p.exists() {
            for cand in [self.base_dir.join(raw), Path::new(".").join(raw)] {
                if cand.exists() {
                    p = cand;
                    break;
                }
            }
        }
        Ok(p)
    }

    fn bind_cached_module(
        &mut self,
        cached: &CachedModule,
        imp: &klx_syntax::ImportStmt,
        ns: Option<&str>,
    ) -> Result<(), Diagnostic> {
        let prefix_dot = format!("{}.", cached.mod_ns);
        if !imp.items.is_empty() {
            for item in &imp.items {
                let src_key = format!("{}.{}", cached.mod_ns, item.name);
                self.check_visibility(&src_key, item.span)?;
                let dst_local = item.alias.as_deref().unwrap_or(&item.name);
                let dst_key = match ns {
                    Some(p) => format!("{}.{}", p, dst_local),
                    None => dst_local.to_string(),
                };
                if !self.copy_symbol(&src_key, &dst_key) {
                    return Err(Diagnostic::error(
                        "E0271",
                        &self.cur_file,
                        item.span,
                        format!("symbol `{}` not found in `{}`", item.name, imp.path),
                    )
                    .with_hint(format!(
                        "check the exported names in `{}`",
                        cached.origin_file
                    )));
                }
            }
            return Ok(());
        }

        let dst_prefix = match (ns, &imp.alias) {
            (Some(p), Some(a)) => Some(format!("{}.{}", p, a)),
            (Some(p), None) => Some(p.to_string()),
            (None, a) => a.clone(),
        };
        let remap = |k: &str| -> Option<String> {
            let rest = k.strip_prefix(&prefix_dot)?;
            Some(match &dst_prefix {
                Some(dp) => format!("{}.{}", dp, rest),
                None => rest.to_string(),
            })
        };

        let fns: Vec<_> = self
            .fns
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in fns {
            self.fns.insert(dk, v);
        }
        let kxp_fns: Vec<_> = self
            .kxp_fns
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in kxp_fns {
            self.kxp_fns.insert(dk, v);
        }
        let sdefs: Vec<_> = self
            .struct_defs
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in sdefs {
            self.struct_defs.insert(dk, v);
        }
        let edefs: Vec<_> = self
            .enum_defs
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in edefs {
            self.enum_defs.insert(dk, v);
        }
        let traits: Vec<_> = self
            .traits
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in traits {
            self.traits.insert(dk, v);
        }
        let tmethods: Vec<_> = self
            .type_methods
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in tmethods {
            self.type_methods.entry(dk).or_default().extend(v);
        }
        let timpls: Vec<_> = self
            .trait_impls
            .iter()
            .filter_map(|((tr, ty), v)| {
                let ntr = remap(tr).unwrap_or_else(|| tr.clone());
                let nty = remap(ty).unwrap_or_else(|| ty.clone());
                (remap(tr).is_some() || remap(ty).is_some()).then_some(((ntr, nty), v.clone()))
            })
            .collect();
        for (k, v) in timpls {
            self.trait_impls.insert(k, v);
        }
        let profs: Vec<_> = self
            .profiles
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in profs {
            self.profiles.insert(dk, v);
        }
        let tpls: Vec<_> = self
            .templates
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in tpls {
            self.templates.insert(dk, v);
        }
        let macros: Vec<_> = self
            .macros
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in macros {
            self.macros.insert(dk, v);
        }
        let vars: Vec<_> = self
            .vars
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in vars {
            self.vars.insert(dk, v);
        }
        let preludes: Vec<_> = self
            .plan
            .preludes
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, mut v) in preludes {
            v.name = dk.clone();
            self.plan.preludes.insert(dk, v);
        }
        let frags: Vec<_> = self
            .plan
            .fragments
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, mut v) in frags {
            v.name = dk.clone();
            self.plan.fragments.insert(dk, v);
        }
        let origins: Vec<_> = self
            .symbol_origins
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in origins {
            self.symbol_origins.insert(dk, v);
        }
        let privs: Vec<_> = self
            .private_symbols
            .iter()
            .filter_map(|(k, v)| remap(k).map(|dk| (dk, v.clone())))
            .collect();
        for (dk, v) in privs {
            self.private_symbols.insert(dk, v);
        }
        Ok(())
    }

    fn copy_symbol(&mut self, src_key: &str, dst_key: &str) -> bool {
        let mut found = false;
        if let Some(f) = self.fns.get(src_key).cloned() {
            self.fns.insert(dst_key.to_string(), f);
            found = true;
        }
        if let Some(kf) = self.kxp_fns.get(src_key).cloned() {
            self.kxp_fns.insert(dst_key.to_string(), kf);
            found = true;
        }
        if let Some(sd) = self.struct_defs.get(src_key).cloned() {
            self.struct_defs.insert(dst_key.to_string(), sd);
            found = true;
        }
        if let Some(ed) = self.enum_defs.get(src_key).cloned() {
            self.enum_defs.insert(dst_key.to_string(), ed);
            found = true;
        }
        if let Some(tr) = self.traits.get(src_key).cloned() {
            self.traits.insert(dst_key.to_string(), tr);
            found = true;
        }
        if let Some(tm) = self.type_methods.get(src_key).cloned() {
            self.type_methods
                .entry(dst_key.to_string())
                .or_default()
                .extend(tm);
            found = true;
        }
        if let Some(pr) = self.profiles.get(src_key).cloned() {
            self.profiles.insert(dst_key.to_string(), pr);
            found = true;
        }
        if let Some(t) = self.templates.get(src_key).cloned() {
            self.templates.insert(dst_key.to_string(), t);
            found = true;
        }
        if let Some(m) = self.macros.get(src_key).cloned() {
            self.macros.insert(dst_key.to_string(), m);
            found = true;
        }
        if let Some(v) = self.vars.get(src_key).cloned() {
            self.vars.insert(dst_key.to_string(), v);
            found = true;
        }
        if let Some(mut p) = self.plan.preludes.get(src_key).cloned() {
            p.name = dst_key.to_string();
            self.plan.preludes.insert(dst_key.to_string(), p);
            found = true;
        }
        if let Some(mut fr) = self.plan.fragments.get(src_key).cloned() {
            fr.name = dst_key.to_string();
            self.plan.fragments.insert(dst_key.to_string(), fr);
            found = true;
        }
        if let Some(orig) = self.symbol_origins.get(src_key).cloned() {
            self.symbol_origins.insert(dst_key.to_string(), orig);
        }
        found
    }

    fn import_kxp_module(
        &mut self,
        resolved_path: &Path,
        canonical: &Path,
        imp: &klx_syntax::ImportStmt,
    ) -> Result<CachedModule, Diagnostic> {
        let (checked, session) =
            klx_proof::check_file_with_session(resolved_path, klx_proof::ProveOptions::default())
                .map_err(|e| {
                Diagnostic::error(
                    "E0201",
                    &self.cur_file,
                    imp.span,
                    format!("failed to verify `{}`: {}", imp.path, e),
                )
                .with_label("proof module failed kernel verification")
                .with_note(format!("resolved path: `{}`", resolved_path.display()))
            })?;

        self.plan
            .native_proofs
            .entry(canonical.to_path_buf())
            .or_insert_with(|| checked.clone());

        let session = std::rc::Rc::new(session);
        let imported_file = resolved_path.to_string_lossy().to_string();
        let mod_ns = format!("__mod_{}", self.next_import_id);
        self.next_import_id += 1;

        for decl in &checked.declarations {
            if session.is_private(&decl.name) {
                continue;
            }
            let qualified_key = format!("{}.{}", mod_ns, decl.name);
            let ty_text = session.decl_type_text(&decl.name);
            let tex = format_kxp_decl_tex(decl, ty_text.as_deref());
            self.vars
                .insert(qualified_key.clone(), Value::Tex(tex.clone()));
            self.plan.fragments.insert(
                qualified_key.clone(),
                FragmentIr {
                    name: qualified_key.clone(),
                    tex,
                    file: imported_file.clone(),
                    span: imp.span,
                },
            );
            if session.is_definitional(&decl.name) {
                self.kxp_fns.insert(
                    qualified_key,
                    KxpBridgeFn {
                        session: session.clone(),
                        decl_name: decl.name.clone(),
                    },
                );
            }
        }

        Ok(CachedModule {
            mod_ns,
            origin_file: imported_file,
        })
    }

    fn eval_kxp_call(
        &mut self,
        kxp_fn: &KxpBridgeFn,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, Diagnostic> {
        let mut bridge_args = Vec::with_capacity(args.len());
        for arg in args {
            if let Expr::NamedArg { name, .. } = arg {
                return Err(Diagnostic::error(
                    "E0220",
                    &self.cur_file,
                    span,
                    format!(
                        "named argument `{}` is not supported when calling verified `.kxp` definition `{}`",
                        name, kxp_fn.decl_name
                    ),
                ));
            }
            let val = self.eval_expr(arg)?;
            let bv = match val {
                Value::Int(n) if n >= 0 => klx_proof::BridgeValue::Nat(n as u128),
                Value::Int(n) => {
                    return Err(Diagnostic::error(
                        "E0221",
                        &self.cur_file,
                        span,
                        format!(
                            "verified `.kxp` definition `{}` expects non-negative `Nat`, got `{}`",
                            kxp_fn.decl_name, n
                        ),
                    ));
                }
                Value::Bool(b) => klx_proof::BridgeValue::Bool(b),
                Value::String(s) | Value::Tex(s) => klx_proof::BridgeValue::Expr(s),
                other => {
                    return Err(Diagnostic::error(
                        "E0221",
                        &self.cur_file,
                        span,
                        format!(
                            "cannot pass `{}` to verified `.kxp` definition `{}`",
                            other.as_string(),
                            kxp_fn.decl_name
                        ),
                    ));
                }
            };
            bridge_args.push(bv);
        }

        let res = kxp_fn
            .session
            .eval_call(&kxp_fn.decl_name, &bridge_args)
            .map_err(|msg| {
                Diagnostic::error(
                    "E0222",
                    &self.cur_file,
                    span,
                    format!(
                        "failed to evaluate `.kxp` definition `{}`: {}",
                        kxp_fn.decl_name, msg
                    ),
                )
            })?;

        match res {
            klx_proof::BridgeValue::Nat(n) => i64::try_from(n).map(Value::Int).map_err(|_| {
                Diagnostic::error(
                    "E0222",
                    &self.cur_file,
                    span,
                    format!(
                        "`.kxp` definition `{}` returned `{}` which overflows 64-bit `Int`",
                        kxp_fn.decl_name, n
                    ),
                )
            }),
            klx_proof::BridgeValue::Bool(b) => Ok(Value::Bool(b)),
            klx_proof::BridgeValue::Expr(s) => Ok(Value::Tex(format!("${}$", kxp_math_to_tex(&s)))),
        }
    }

    pub fn eval_stmt(&mut self, stmt: &Stmt, ns: Option<&str>) -> Result<(), Diagnostic> {
        self.record_doc_for_stmt(stmt, ns);
        match stmt {
            Stmt::Import(imp) => {
                let resolved_path = self.resolve_import(imp)?;
                let canonical =
                    fs::canonicalize(&resolved_path).unwrap_or_else(|_| resolved_path.clone());
                if self.import_stack.contains(&canonical) {
                    let mut chain: Vec<String> = self
                        .import_stack
                        .iter()
                        .map(|p| {
                            p.file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("?")
                                .to_string()
                        })
                        .collect();
                    chain.push(
                        canonical
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("?")
                            .to_string(),
                    );
                    return Err(Diagnostic::error(
                        "E0202",
                        &self.file,
                        imp.span,
                        format!("circular import detected: {}", chain.join(" -> ")),
                    )
                    .with_hint(
                        "break the cycle by moving shared declarations into a third module",
                    ));
                }
                let cached = if let Some(existing) = self.module_cache.get(&canonical).cloned() {
                    existing
                } else if resolved_path.extension().and_then(|e| e.to_str()) == Some("kxp") {
                    let entry = self.import_kxp_module(&resolved_path, &canonical, imp)?;
                    *self
                        .module_eval_counts
                        .entry(canonical.to_path_buf())
                        .or_insert(0) += 1;
                    self.module_cache.insert(canonical, entry.clone());
                    entry
                } else {
                    let src = self.read_project_string(
                        &resolved_path,
                        imp.span,
                        "E0201",
                        &format!("failed to import `{}`", imp.path),
                    )?;
                    let imported_prog = parse_str(&src, resolved_path.to_string_lossy())?;
                    typed::static_check_program(&imported_prog, &resolved_path.to_string_lossy())?;
                    let imported_file = resolved_path.to_string_lossy().to_string();
                    let mod_ns = format!("__mod_{}", self.next_import_id);
                    self.next_import_id += 1;

                    let saved_docs = std::mem::replace(&mut self.docs, imported_prog.docs.clone());
                    let saved_file = std::mem::replace(&mut self.cur_file, imported_file.clone());
                    let saved_dir = std::mem::replace(
                        &mut self.cur_dir,
                        resolved_path
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(|| self.base_dir.clone()),
                    );
                    self.import_stack.push(canonical.clone());

                    let mut result = Ok(());
                    for sub_stmt in &imported_prog.statements {
                        if let Err(e) = self.eval_stmt(sub_stmt, Some(&mod_ns)) {
                            result = Err(e);
                            break;
                        }
                    }
                    self.import_stack.pop();
                    self.docs = saved_docs;
                    self.cur_file = saved_file;
                    self.cur_dir = saved_dir;
                    result?;

                    *self
                        .module_eval_counts
                        .entry(canonical.to_path_buf())
                        .or_insert(0) += 1;
                    let entry = CachedModule {
                        mod_ns,
                        origin_file: imported_file,
                    };
                    self.module_cache.insert(canonical, entry.clone());
                    entry
                };

                self.bind_cached_module(&cached, imp, ns)?;
            }
            Stmt::Prelude(p) => self.eval_prelude(p, ns),
            Stmt::VarDecl(v) => {
                let key = match ns {
                    Some(prefix) => format!("{}.{}", prefix, v.name),
                    None => v.name.clone(),
                };
                if let Some(idx) = self.const_stack.iter().rposition(|(n, _)| *n == key) {
                    if !v.is_const {
                        return Err(Diagnostic::error(
                            "E0240",
                            &self.cur_file,
                            v.span,
                            format!("cannot assign to constant `{}`", key),
                        )
                        .with_label("declared with `let`, which is immutable")
                        .with_hint(format!(
                            "declare a new name, or make it a variable: `@{} = ...;` instead of `let`",
                            key
                        )));
                    }
                    if idx >= self.const_scope_start {
                        return Err(Diagnostic::error(
                            "E0240",
                            &self.cur_file,
                            v.span,
                            format!("constant `{}` is already defined in this scope", key),
                        )
                        .with_hint("`let` constants are immutable; pick another name"));
                    }
                }
                let mut val = self.eval_expr(&v.value)?;
                if v.is_const {
                    if let Some(raw) = self.ctx.defines.get(&key).cloned()
                        && self.const_scope_start == 0
                        && self.call_depth == 0
                    {
                        val = self.apply_define(&key, &raw, val, v.span)?;
                        self.defines_used.insert(key.clone());
                    }
                    let shadowed = self.vars.get(&key).cloned();
                    self.const_stack.push((key.clone(), shadowed));
                }
                if let Value::Tex(tex) = &val {
                    self.plan.fragments.insert(
                        key.clone(),
                        FragmentIr {
                            name: key.clone(),
                            tex: tex.clone(),
                            file: self.cur_file.clone(),
                            span: v.span,
                        },
                    );
                }
                self.symbol_origins
                    .insert(key.clone(), (ns.map(str::to_string), self.cur_file.clone()));
                if v.is_const {
                    if !self.import_stack.is_empty() && !v.is_pub {
                        self.private_symbols.insert(
                            key.clone(),
                            ("constant", self.cur_file.clone(), v.name.clone()),
                        );
                    } else {
                        self.private_symbols.remove(&key);
                    }
                }
                self.vars.insert(key, val);
            }
            Stmt::Formal(f) => self.eval_formal(f)?,
            Stmt::Verify(v) => self.eval_verify(v)?,
            Stmt::Package(p) => self.eval_package(p)?,
            Stmt::Dependencies(d) => self.eval_dependencies(d)?,
            Stmt::Sources(s) => self.eval_sources(s),
            Stmt::Data(d) => self.eval_data(d)?,
            Stmt::Compute(c) => self.eval_compute(c)?,
            Stmt::Target(t) => self.eval_target(t)?,
            Stmt::For(f) => self.eval_top_for(f, ns)?,
            Stmt::If(i) | Stmt::When(i) => self.eval_top_if(i, ns)?,
            Stmt::Match(m) => self.eval_top_match(m, ns)?,
            Stmt::TemplateDef(t) => {
                let key = match ns {
                    Some(prefix) => format!("{}.{}", prefix, t.name),
                    None => t.name.clone(),
                };
                let compiled = self.compile_template(t)?;
                self.symbol_origins
                    .insert(key.clone(), (ns.map(str::to_string), self.cur_file.clone()));
                if !self.import_stack.is_empty() && !t.is_pub {
                    self.private_symbols.insert(
                        key.clone(),
                        ("template", self.cur_file.clone(), t.name.clone()),
                    );
                } else {
                    self.private_symbols.remove(&key);
                }
                self.templates.insert(key, compiled);
            }
            Stmt::FnDef(f) => {
                let kt = self.known_type_names();
                typed::resolve_params_with_types(
                    &f.params,
                    &self.cur_file,
                    (!kt.is_empty()).then_some(&kt),
                )?;
                let key = match ns {
                    Some(prefix) => format!("{}.{}", prefix, f.name),
                    None => f.name.clone(),
                };
                self.symbol_origins
                    .insert(key.clone(), (ns.map(str::to_string), self.cur_file.clone()));
                if !self.import_stack.is_empty() && !f.is_pub {
                    self.private_symbols.insert(
                        key.clone(),
                        ("function", self.cur_file.clone(), f.name.clone()),
                    );
                } else {
                    self.private_symbols.remove(&key);
                }
                self.fns.insert(key, f.clone());
            }
            Stmt::MacroDef(m) => {
                let kt = self.known_type_names();
                typed::resolve_params_with_types(
                    &m.params,
                    &self.cur_file,
                    (!kt.is_empty()).then_some(&kt),
                )?;
                let key = match ns {
                    Some(prefix) => format!("{}.{}", prefix, m.name),
                    None => m.name.clone(),
                };
                self.symbol_origins
                    .insert(key.clone(), (ns.map(str::to_string), self.cur_file.clone()));
                if !self.import_stack.is_empty() && !m.is_pub {
                    self.private_symbols.insert(
                        key.clone(),
                        ("macro", self.cur_file.clone(), m.name.clone()),
                    );
                } else {
                    self.private_symbols.remove(&key);
                }
                self.macros.insert(key, m.clone());
            }
            Stmt::StructDef(s) => {
                let mut kt = self.known_type_names();
                kt.insert(s.name.clone());
                let resolved =
                    typed::resolve_params_with_types(&s.fields, &self.cur_file, Some(&kt))?;
                let key = match ns {
                    Some(prefix) => format!("{}.{}", prefix, s.name),
                    None => s.name.clone(),
                };
                self.symbol_origins
                    .insert(key.clone(), (ns.map(str::to_string), self.cur_file.clone()));
                if !self.import_stack.is_empty() && !s.is_pub {
                    self.private_symbols.insert(
                        key.clone(),
                        ("struct", self.cur_file.clone(), s.name.clone()),
                    );
                } else {
                    self.private_symbols.remove(&key);
                }
                self.struct_defs.insert(key, resolved);
            }
            Stmt::EnumDef(e) => {
                let mut kt = self.known_type_names();
                kt.insert(e.name.clone());
                let mut variants = BTreeMap::new();
                for v in &e.variants {
                    let resolved =
                        typed::resolve_params_with_types(&v.fields, &self.cur_file, Some(&kt))?;
                    variants.insert(v.name.clone(), resolved);
                }
                let key = match ns {
                    Some(prefix) => format!("{}.{}", prefix, e.name),
                    None => e.name.clone(),
                };
                self.symbol_origins
                    .insert(key.clone(), (ns.map(str::to_string), self.cur_file.clone()));
                if !self.import_stack.is_empty() && !e.is_pub {
                    self.private_symbols
                        .insert(key.clone(), ("enum", self.cur_file.clone(), e.name.clone()));
                } else {
                    self.private_symbols.remove(&key);
                }
                self.enum_defs.insert(key, variants);
            }
            Stmt::TraitDef(tr) => {
                let kt = self.known_type_names();
                for m in &tr.methods {
                    let _ = typed::resolve_params_with_types(
                        &m.params,
                        &self.cur_file,
                        (!kt.is_empty()).then_some(&kt),
                    )?;
                }
                let key = match ns {
                    Some(prefix) => format!("{}.{}", prefix, tr.name),
                    None => tr.name.clone(),
                };
                self.symbol_origins
                    .insert(key.clone(), (ns.map(str::to_string), self.cur_file.clone()));
                if !self.import_stack.is_empty() && !tr.is_pub {
                    self.private_symbols.insert(
                        key.clone(),
                        ("trait", self.cur_file.clone(), tr.name.clone()),
                    );
                } else {
                    self.private_symbols.remove(&key);
                }
                self.traits.insert(key, tr.clone());
            }
            Stmt::ImplDef(imp) => {
                self.eval_impl_def(imp, ns)?;
            }
            Stmt::ProfileDef(p) => {
                let key = match ns {
                    Some(prefix) => format!("{}.{}", prefix, p.name),
                    None => p.name.clone(),
                };
                self.symbol_origins
                    .insert(key.clone(), (ns.map(str::to_string), self.cur_file.clone()));
                if !self.import_stack.is_empty() && !p.is_pub {
                    self.private_symbols.insert(
                        key.clone(),
                        ("profile", self.cur_file.clone(), p.name.clone()),
                    );
                } else {
                    self.private_symbols.remove(&key);
                }
                self.profiles.insert(key, p.clone());
            }
            Stmt::Call(c) => {
                self.eval_call_stmt(c, ns)?;
            }
            Stmt::Return(_, span) => {
                return Err(Diagnostic::error(
                    "E0210",
                    &self.file,
                    *span,
                    "`return` is only valid inside a `fn` body",
                ));
            }
        }
        Ok(())
    }

    fn eval_prelude(&mut self, p: &PreludeBlock, ns: Option<&str>) {
        let name = match ns {
            Some(prefix) => format!("{}.{}", prefix, p.name),
            None => p.name.clone(),
        };
        self.plan.preludes.insert(
            name.clone(),
            PreludeIr {
                name,
                raw_tex: p.raw_tex.clone(),
                span: p.span,
            },
        );
    }

    fn record_doc_for_stmt(&mut self, stmt: &Stmt, ns: Option<&str>) {
        let (kind, name, start) = match stmt {
            Stmt::Prelude(p) => ("prelude", p.name.clone(), p.span.start),
            Stmt::VarDecl(v) if v.is_const => ("const", v.name.clone(), v.span.start),
            Stmt::VarDecl(v) => ("var", format!("@{}", v.name), v.span.start),
            Stmt::Formal(f) => ("formal", f.name.clone(), f.span.start),
            Stmt::Verify(v) => ("verify", v.name.clone(), v.span.start),
            Stmt::Package(p) => ("package", p.name.clone(), p.span.start),
            Stmt::Sources(s) => ("sources", s.name.clone(), s.span.start),
            Stmt::Data(d) => ("data", d.name.clone(), d.span.start),
            Stmt::Compute(c) => ("compute", c.name.clone(), c.span.start),
            Stmt::Target(t) => (t.kind.as_str(), t.name.clone(), t.span.start),
            Stmt::FnDef(f) => ("fn", signature(&f.name, &f.params), f.span.start),
            Stmt::MacroDef(m) => ("macro", signature(&m.name, &m.params), m.span.start),
            Stmt::TemplateDef(t) => ("template", signature(&t.name, &t.params), t.span.start),
            _ => return,
        };
        let qualified = match ns {
            Some(prefix) => format!("{}.{}", prefix, name),
            None => name,
        };
        self.record_item_doc(kind, qualified, start);
    }

    fn record_item_doc(&mut self, kind: &str, name: String, start: usize) {
        if self
            .plan
            .item_docs
            .iter()
            .any(|d| d.kind == kind && d.name == name)
        {
            return;
        }
        let doc = self.docs.get(&start).cloned();
        self.plan.item_docs.push(ItemDoc {
            kind: kind.to_string(),
            name,
            doc,
            file: self.cur_file.clone(),
        });
    }

    fn eval_package(&mut self, p: &PackageDecl) -> Result<(), Diagnostic> {
        let mut version = "0.1.0".to_string();
        let mut kind = PackageKind::Package;
        let mut description = String::new();
        let mut authors = Vec::new();
        let mut license = "MIT".to_string();
        let mut homepage = None;
        let mut keywords = Vec::new();
        let mut registry = None;
        let mut mirrors = Vec::new();
        let mut entry = "kollyx.klx".to_string();

        for kv in &p.properties {
            let val = self.eval_expr(&kv.value)?;
            match kv.key.as_str() {
                "version" => version = val.as_string(),
                "kind" => kind = PackageKind::parse(&val.as_string()),
                "description" => description = val.as_string(),
                "authors" | "author" => authors = val.as_string_vec(),
                "license" => license = val.as_string(),
                "home" | "homepage" => homepage = Some(val.as_string()),
                "keywords" => keywords = val.as_string_vec(),
                "registry" => registry = Some(val.as_string()),
                "mirrors" | "mirror" => mirrors = val.as_string_vec(),
                "entry" | "main" => entry = val.as_string(),
                unknown => {
                    let allowed = [
                        "version",
                        "kind",
                        "description",
                        "authors",
                        "license",
                        "home",
                        "homepage",
                        "keywords",
                        "registry",
                        "mirrors",
                        "mirror",
                        "entry",
                    ];
                    let mut diag = Diagnostic::error(
                        "E0210",
                        &self.file,
                        kv.span,
                        format!("unknown property `{}` in `package` block", unknown),
                    );
                    if let Some(c) = suggest_closest(unknown, allowed) {
                        diag = diag.with_hint(format!("did you mean `{}`?", c));
                    }
                    return Err(diag);
                }
            }
        }

        self.plan.package = Some(PackageMetaIr {
            name: p.name.clone(),
            version,
            kind,
            description,
            authors,
            license,
            homepage,
            keywords,
            registry,
            mirrors,
            entry,
            span: p.span,
        });
        Ok(())
    }

    fn eval_dependencies(&mut self, d: &klx_syntax::DependenciesBlock) -> Result<(), Diagnostic> {
        for kv in &d.entries {
            let val = self.eval_expr(&kv.value)?;
            self.plan.dependencies.push(DependencySpec {
                name: kv.key.clone(),
                version_req: val.as_string(),
                span: kv.span,
            });
        }
        Ok(())
    }

    fn eval_formal(&mut self, f: &FormalDecl) -> Result<(), Diagnostic> {
        let mut toolchain = None;
        let mut explicit_prover: Option<ProverKind> = None;
        let mut repo = String::new();
        let mut repo_span = f.span;
        let mut rev = "HEAD".to_string();
        let mut raw_bindings = BTreeMap::new();

        for kv in &f.properties {
            let val = self.eval_expr(&kv.value)?;
            match kv.key.as_str() {
                "prover" => explicit_prover = Some(ProverKind::parse(&val.as_string())),
                "toolchain" => toolchain = Some(val.as_string()),
                "repo" => {
                    repo = val.as_string();
                    repo_span = kv.value.span();
                }
                "rev" => rev = val.as_string(),
                "bindings" => {
                    if let Value::Map(m) = val {
                        raw_bindings = m;
                    } else {
                        return Err(Diagnostic::error(
                            "E0213",
                            &self.file,
                            kv.value.span(),
                            "type mismatch for `bindings` in `@formal`: expected map `{ \"label\": \"Decl\"; }`",
                        ));
                    }
                }
                unknown => {
                    let allowed = ["prover", "toolchain", "repo", "rev", "bindings"];
                    let mut diag = Diagnostic::error(
                        "E0210",
                        &self.file,
                        kv.span,
                        format!("unknown property `{}` in `@formal` block", unknown),
                    );
                    if let Some(c) = suggest_closest(unknown, allowed) {
                        diag = diag.with_hint(format!("did you mean `{}`?", c));
                    } else {
                        diag =
                            diag.with_hint(format!("allowed properties: {}", allowed.join(", ")));
                    }
                    return Err(diag);
                }
            }
        }

        let default_prover = explicit_prover
            .unwrap_or_else(|| ProverKind::parse(toolchain.as_deref().unwrap_or("")));
        let toolchain = toolchain.unwrap_or_else(|| match default_prover {
            ProverKind::Kollyx => "kollyx".into(),
            _ => "leanprover/lean4:stable".into(),
        });
        let mut bindings = BTreeMap::new();
        let mut rich_bindings = BTreeMap::new();

        for (label, val) in raw_bindings {
            match val {
                Value::Map(m) => {
                    let decl = m
                        .get("decl")
                        .or_else(|| m.get("theorem"))
                        .or_else(|| m.get("name"))
                        .map(Value::as_string)
                        .unwrap_or_else(|| label.clone());
                    let prover = m
                        .get("prover")
                        .map(|v| ProverKind::parse(&v.as_string()))
                        .unwrap_or(default_prover);
                    let mut status = m
                        .get("status")
                        .map(|v| FormalStatus::parse(&v.as_string()))
                        .unwrap_or(FormalStatus::Verified);
                    let axioms = m
                        .get("axioms")
                        .map(Value::as_string_vec)
                        .unwrap_or_default();
                    if !axioms.is_empty() && status == FormalStatus::Verified {
                        status = FormalStatus::AxiomDependent;
                    }
                    let source_file = m
                        .get("file")
                        .or_else(|| m.get("source"))
                        .map(Value::as_string);
                    if let Some(sf) = &source_file
                        && prover != ProverKind::Kollyx
                        && let Some(extracted_status) = self.inspect_proof_file_status(sf, &decl)
                    {
                        status = extracted_status;
                    }
                    bindings.insert(label.clone(), decl.clone());
                    rich_bindings.insert(
                        label.clone(),
                        FormalBinding {
                            label,
                            decl,
                            prover,
                            status,
                            axioms,
                            source_file,
                        },
                    );
                }
                other => {
                    let raw_str = other.as_string();
                    let (decl, status, prover_override) =
                        parse_inline_formal_binding(&raw_str, default_prover);
                    bindings.insert(label.clone(), decl.clone());
                    rich_bindings.insert(
                        label.clone(),
                        FormalBinding {
                            label,
                            decl,
                            prover: prover_override,
                            status,
                            axioms: Vec::new(),
                            source_file: None,
                        },
                    );
                }
            }
        }

        for binding in rich_bindings
            .values_mut()
            .filter(|binding| binding.prover == ProverKind::Kollyx)
        {
            self.check_native_binding(binding, &repo, repo_span)?;
        }

        self.plan.formal_sets.insert(
            f.name.clone(),
            FormalSpec {
                name: f.name.clone(),
                prover: default_prover,
                toolchain,
                repo,
                repo_span,
                rev,
                bindings,
                rich_bindings,
                span: f.span,
            },
        );
        Ok(())
    }

    fn check_native_binding(
        &mut self,
        binding: &mut FormalBinding,
        repo: &str,
        span: Span,
    ) -> Result<(), Diagnostic> {
        let entry = binding.source_file.as_deref().unwrap_or(repo);
        let path = self.base_dir.join(entry);
        let error = |message: String| {
            Diagnostic::error(
                "E0343",
                &self.cur_file,
                span,
                format!("Kollyx proof for `{}`: {message}", binding.label),
            )
        };
        if Path::new(entry).extension().is_none_or(|ext| ext != "kxp") {
            return Err(error(
                "expected a local `.kxp` entry point in `repo` or the binding's `file`".into(),
            ));
        }
        let checked = match self.plan.native_proofs.entry(path) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let proof = klx_proof::check_file_with(
                    entry.key(),
                    klx_proof::ProveOptions {
                        emit_snapshot: true,
                        ..klx_proof::ProveOptions::default()
                    },
                )
                .map_err(|cause| error(cause.to_string()))?;
                entry.insert(proof)
            }
        };
        let decl = checked
            .declarations
            .iter()
            .find(|decl| decl.name == binding.decl)
            .ok_or_else(|| {
                error(format!(
                    "claim `{}` was not found in `{entry}` or its imports",
                    binding.decl
                ))
            })?;
        if decl.kind != klx_proof::DeclKind::Theorem {
            return Err(error(format!(
                "`{}` must be a checked `claim`",
                binding.decl
            )));
        }
        binding.axioms.clone_from(&decl.axioms);
        binding.status = if binding.axioms.is_empty() {
            FormalStatus::Verified
        } else {
            FormalStatus::AxiomDependent
        };
        binding.source_file = Some(entry.to_string());
        Ok(())
    }

    fn inspect_proof_file_status(&self, rel_path: &str, _decl: &str) -> Option<FormalStatus> {
        let full = self.base_dir.join(rel_path);
        let content = fs::read_to_string(full).ok()?;
        if content.contains("sorry") || content.contains("Admitted") || content.contains("oops") {
            Some(FormalStatus::Incomplete)
        } else if content.contains("axiom ")
            || content.contains("Axiom ")
            || content.contains("Classical.choice")
        {
            Some(FormalStatus::AxiomDependent)
        } else {
            Some(FormalStatus::Verified)
        }
    }

    fn eval_verify(&mut self, v: &VerifyDecl) -> Result<(), Diagnostic> {
        let mut top_props = BTreeMap::new();
        let mut top_spans = BTreeMap::new();
        let mut blocks = Vec::new();
        self.collect_body_items(&v.body, &mut top_props, &mut top_spans, &mut blocks)?;

        let mut checks = Vec::new();

        // 1. If top-level properties specify a direct check (e.g. `@check_eq foo { lhs: "..."; rhs: "..."; }`)
        if !top_props.is_empty()
            && let Some(chk) =
                self.build_verify_check(&v.kind_keyword, &v.name, &top_props, v.span)?
        {
            checks.push(chk);
        }

        // 2. Process nested verification blocks (`identity ...`, `series ...`, `matrix ...`, `units ...`, `check_eq ...`)
        for (b_kind, b_label, b_props, b_span) in blocks {
            let chk_name = b_label.unwrap_or_else(|| format!("{}_{}", v.name, checks.len() + 1));
            if let Some(chk) = self.build_verify_check(&b_kind, &chk_name, &b_props, b_span)? {
                checks.push(chk);
            }
        }

        self.plan.verify_suites.push(VerifySuiteIr {
            name: v.name.clone(),
            checks,
            span: v.span,
        });
        Ok(())
    }

    fn build_verify_check(
        &self,
        kind_hint: &str,
        name: &str,
        props: &BTreeMap<String, Value>,
        span: Span,
    ) -> Result<Option<VerifyCheckIr>, Diagnostic> {
        // Determine check kind from block keyword or properties
        if kind_hint == "series" || props.contains_key("oeis") || props.contains_key("formula") {
            let formula = props
                .get("formula")
                .or_else(|| props.get("lhs"))
                .or_else(|| props.get("expr"))
                .map(Value::as_string)
                .unwrap_or_default();
            let var = props
                .get("var")
                .map(Value::as_string)
                .unwrap_or_else(|| "n".to_string());
            let oeis = props.get("oeis").map(Value::as_string);
            let expected = match props.get("expected").or_else(|| props.get("sequence")) {
                Some(Value::List(items)) => items.iter().filter_map(Value::as_int).collect(),
                _ => Vec::new(),
            };
            let terms = props
                .get("terms")
                .and_then(Value::as_int)
                .unwrap_or(8)
                .max(1) as usize;
            let offset = props.get("offset").and_then(Value::as_int).unwrap_or(0);
            return Ok(Some(VerifyCheckIr {
                name: name.to_string(),
                kind: VerifyCheckKind::Series {
                    formula,
                    var,
                    oeis,
                    expected,
                    terms,
                    offset,
                },
                span,
            }));
        }

        if kind_hint == "matrix" || props.contains_key("dims") {
            let expr = props
                .get("expr")
                .or_else(|| props.get("lhs"))
                .map(Value::as_string)
                .unwrap_or_default();
            let mut dims = BTreeMap::new();
            if let Some(Value::Map(m)) = props.get("dims") {
                for (mat_name, d_val) in m {
                    if let Value::List(pair) = d_val
                        && pair.len() == 2
                        && let (Some(r), Some(c)) = (pair[0].as_int(), pair[1].as_int())
                    {
                        dims.insert(mat_name.clone(), (r.max(1) as usize, c.max(1) as usize));
                    }
                }
            }
            let expect = match props.get("expect").or_else(|| props.get("rhs")) {
                Some(Value::List(pair)) if pair.len() == 2 => {
                    if let (Some(r), Some(c)) = (pair[0].as_int(), pair[1].as_int()) {
                        Some((r.max(1) as usize, c.max(1) as usize))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            return Ok(Some(VerifyCheckIr {
                name: name.to_string(),
                kind: VerifyCheckKind::Matrix { expr, dims, expect },
                span,
            }));
        }

        if kind_hint == "units"
            || kind_hint == "siunitx"
            || kind_hint == "dimensions"
            || props.contains_key("units")
            || props.contains_key("equation")
        {
            let mut lhs = props
                .get("lhs")
                .or_else(|| props.get("from"))
                .map(Value::as_string)
                .unwrap_or_default();
            let mut rhs = props
                .get("rhs")
                .or_else(|| props.get("to"))
                .or_else(|| props.get("expect"))
                .map(Value::as_string)
                .unwrap_or_default();
            if let Some(eq) = props.get("equation") {
                let eq = eq.as_string();
                let parts: Vec<&str> = eq.split('=').filter(|p| !p.trim().is_empty()).collect();
                if parts.len() != 2 {
                    return Err(Diagnostic::error(
                        "E0423",
                        &self.cur_file,
                        span,
                        format!("equation `{}` in `{}` must have exactly one `=`", eq, name),
                    )
                    .with_hint("write it as `equation: \"E = m * c^2\";`"));
                }
                lhs = parts[0].trim().to_string();
                rhs = parts[1].trim().to_string();
            }
            // `vars: { F: "N"; v: 3 m/s; }` — a unit string or a quantity (its unit is used).
            let mut vars = BTreeMap::new();
            if let Some(v) = props.get("vars") {
                let Value::Map(m) = v else {
                    return Err(Diagnostic::error(
                        "E0423",
                        &self.cur_file,
                        span,
                        format!(
                            "`vars` of units check `{}` must be a map of symbol → unit",
                            name
                        ),
                    )
                    .with_hint("e.g. `vars: { F: \"N\"; m: \"kg\"; a: \"m/s^2\"; };`"));
                };
                for (sym, val) in m {
                    let unit = match val {
                        Value::Quantity(q) if q.unit.is_empty() => "1".to_string(),
                        Value::Quantity(q) => q.unit.clone(),
                        Value::Int(_) => "1".to_string(),
                        other => other.as_string(),
                    };
                    vars.insert(sym.clone(), unit);
                }
            } else if props.contains_key("equation") {
                return Err(Diagnostic::error(
                    "E0423",
                    &self.cur_file,
                    span,
                    format!("units check `{}` has an `equation` but no `vars`", name),
                )
                .with_hint("declare the unit of every symbol: `vars: { F: \"N\"; m: \"kg\"; a: \"m/s^2\"; };`"));
            }
            return Ok(Some(VerifyCheckIr {
                name: name.to_string(),
                kind: VerifyCheckKind::Units { lhs, rhs, vars },
                span,
            }));
        }

        if props.contains_key("lhs") && props.contains_key("rhs") {
            let lhs = props.get("lhs").map(Value::as_string).unwrap_or_default();
            let rhs = props.get("rhs").map(Value::as_string).unwrap_or_default();
            let vars = props
                .get("vars")
                .or_else(|| props.get("var"))
                .map(Value::as_string_vec)
                .unwrap_or_default();
            let (domain_min, domain_max) = match props.get("domain") {
                Some(Value::List(items)) if !items.is_empty() => {
                    let first = items.first().and_then(Value::as_int).unwrap_or(0);
                    let last = items.last().and_then(Value::as_int).unwrap_or(10);
                    (first, last)
                }
                _ => (
                    props.get("min").and_then(Value::as_int).unwrap_or(1),
                    props.get("max").and_then(Value::as_int).unwrap_or(8),
                ),
            };
            return Ok(Some(VerifyCheckIr {
                name: name.to_string(),
                kind: VerifyCheckKind::Identity {
                    lhs,
                    rhs,
                    vars,
                    domain_min,
                    domain_max,
                },
                span,
            }));
        }

        Ok(None)
    }

    fn eval_sources(&mut self, s: &SourceBlock) {
        let mut specs = Vec::new();
        for entry in &s.entries {
            self.record_item_doc("source", entry.id.clone(), entry.span.start);
            let mut retries = 1;
            let mut expected_blake3 = None;
            let mut expected_sha256 = None;
            let mut emit_bib = None;
            let mut pinned = false;

            for m in &entry.modifiers {
                match m {
                    Modifier::Retry(n) => retries = *n,
                    Modifier::Blake3(h) => expected_blake3 = Some(h.clone()),
                    Modifier::Sha256(h) => expected_sha256 = Some(h.clone()),
                    Modifier::Bib(path) => emit_bib = Some(path.clone()),
                    Modifier::Pin => pinned = true,
                }
            }

            specs.push(SourceSpec {
                id: entry.id.clone(),
                chain: entry.chain.clone(),
                retries,
                expected_blake3,
                expected_sha256,
                emit_bib,
                pinned,
                span: entry.span,
            });
        }
        self.plan.source_blocks.insert(s.name.clone(), specs);
    }

    fn eval_data(&mut self, d: &DataBlock) -> Result<(), Diagnostic> {
        let mut map_entries = BTreeMap::new();
        for entry in &d.entries {
            self.record_item_doc("data", format!("{}.{}", d.name, entry.id), entry.span.start);
            let rel_path = self.eval_expr(&entry.path)?.as_string();
            let full_path =
                klx_syntax::resolve_contained_path(&self.base_dir, &rel_path).map_err(|e| {
                    Diagnostic::error(
                        "E0501",
                        &self.cur_file,
                        entry.span,
                        format!("data entry `{}.{}` rejected path: {}", d.name, entry.id, e),
                    )
                })?;
            let bytes = self.read_project_bytes(
                &full_path,
                entry.span,
                "E0501",
                &format!(
                    "data entry `{}.{}` could not read `{}`",
                    d.name, entry.id, rel_path
                ),
            )?;
            let actual_blake3 = blake3::blake3_hex(&bytes);
            if let Some(expected) = &entry.expected_blake3
                && !actual_blake3.eq_ignore_ascii_case(expected)
            {
                return Err(Diagnostic::error(
                        "E0502",
                        &self.cur_file,
                        entry.span,
                        format!(
                            "data integrity check failed for `{}.{}` (`{}`): expected BLAKE3 `{}`, got `{}`",
                            d.name, entry.id, rel_path, expected, actual_blake3
                        ),
                    )
                    .with_label("data file changed silently")
                    .with_hint("restore the original data file or update `!blake3(\"...\")`"));
            }

            let qualified = format!("{}.{}", d.name, entry.id);
            let ir = DataEntryIr {
                id: qualified.clone(),
                path: rel_path,
                expected_blake3: entry.expected_blake3.clone(),
                actual_blake3,
                span: entry.span,
            };
            self.plan.data_entries.insert(qualified.clone(), ir.clone());
            if d.name == "default" {
                self.plan.data_entries.insert(entry.id.clone(), ir);
            }
            map_entries.insert(entry.id.clone(), Value::String(format!("data:{qualified}")));
        }
        self.vars.insert(d.name.clone(), Value::Map(map_entries));
        Ok(())
    }

    fn check_file_read_policy(&self, resolved_path: &Path, span: Span) -> Result<(), Diagnostic> {
        match self.ctx.file_access {
            FileAccessPolicy::ProjectOnly => {}
            FileAccessPolicy::Disabled => {
                return Err(Diagnostic::error(
                    "E0256",
                    &self.cur_file,
                    span,
                    format!(
                        "file read `{}` blocked: file access is disabled under current security policy",
                        resolved_path.display()
                    ),
                ));
            }
            FileAccessPolicy::Allowlist => {
                let canon_target =
                    fs::canonicalize(resolved_path).unwrap_or_else(|_| resolved_path.to_path_buf());
                let allowed = self.ctx.allowed_read_paths.iter().any(|entry| {
                    let p = Path::new(entry);
                    let candidate = if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        self.base_dir.join(p)
                    };
                    let canon_allowed = fs::canonicalize(&candidate).unwrap_or(candidate);
                    canon_target.starts_with(&canon_allowed)
                });
                if !allowed {
                    return Err(Diagnostic::error(
                        "E0256",
                        &self.cur_file,
                        span,
                        format!(
                            "file read `{}` blocked: path is not in `--allow-read` allowlist",
                            resolved_path.display()
                        ),
                    ));
                }
            }
        }
        if self.ctx.max_file_bytes > 0
            && let Ok(meta) = fs::metadata(resolved_path)
            && meta.len() > self.ctx.max_file_bytes as u64
        {
            return Err(Diagnostic::error(
                "E0257",
                &self.cur_file,
                span,
                format!(
                    "file `{}` ({} bytes) exceeds `--max-file-bytes` limit ({} bytes)",
                    resolved_path.display(),
                    meta.len(),
                    self.ctx.max_file_bytes
                ),
            ));
        }
        Ok(())
    }

    fn read_project_bytes(
        &self,
        resolved_path: &Path,
        span: Span,
        diag_code: &'static str,
        context: &str,
    ) -> Result<Vec<u8>, Diagnostic> {
        self.check_file_read_policy(resolved_path, span)?;
        fs::read(resolved_path).map_err(|e| {
            Diagnostic::error(
                diag_code,
                &self.cur_file,
                span,
                format!("{}: {}", context, e),
            )
        })
    }

    fn read_project_string(
        &self,
        resolved_path: &Path,
        span: Span,
        diag_code: &'static str,
        context: &str,
    ) -> Result<String, Diagnostic> {
        self.check_file_read_policy(resolved_path, span)?;
        fs::read_to_string(resolved_path).map_err(|e| {
            Diagnostic::error(
                diag_code,
                &self.cur_file,
                span,
                format!("{}: {}", context, e),
            )
        })
    }

    fn resolve_compute_input(
        &self,
        raw: &str,
        span: Span,
    ) -> Result<(String, String, Vec<u8>), Diagnostic> {
        let key_or_path = raw.strip_prefix("data:").unwrap_or(raw);
        let (rel_path, expected_hash) = if let Some(entry) = self.plan.data_entries.get(key_or_path)
        {
            (entry.path.clone(), Some(entry.actual_blake3.clone()))
        } else {
            (key_or_path.to_string(), None)
        };
        let full_path =
            klx_syntax::resolve_contained_path(&self.base_dir, &rel_path).map_err(|e| {
                Diagnostic::error(
                    "E0503",
                    &self.cur_file,
                    span,
                    format!("compute input `{}` rejected path: {}", rel_path, e),
                )
            })?;
        let bytes = self.read_project_bytes(
            &full_path,
            span,
            "E0503",
            &format!("compute input `{}` could not be read", rel_path),
        )?;
        let actual_hash = blake3::blake3_hex(&bytes);
        if let Some(exp) = expected_hash
            && actual_hash != exp
        {
            return Err(Diagnostic::error(
                "E0502",
                &self.cur_file,
                span,
                format!(
                    "compute input `{}` changed silently during build (expected BLAKE3 `{}`, got `{}`)",
                    rel_path, exp, actual_hash
                ),
            ));
        }
        Ok((rel_path, actual_hash, bytes))
    }

    fn eval_compute(&mut self, c: &ComputeBlock) -> Result<(), Diagnostic> {
        let mut props = BTreeMap::new();
        let mut prop_spans = BTreeMap::new();
        let mut items = Vec::new();
        self.collect_body_items(&c.body, &mut props, &mut prop_spans, &mut items)?;

        let mut kind = "table".to_string();
        let mut caption: Option<String> = None;
        let mut label: Option<String> = None;
        let mut x_col: Option<String> = None;
        let mut y_col: Option<String> = None;
        let mut run_cmd: Option<String> = None;
        let mut output_name = c.name.clone();
        let mut columns: Vec<String> = Vec::new();
        let mut input_refs: Vec<String> = Vec::new();

        for (key, val) in props {
            match key.as_str() {
                "from" | "data" => input_refs.push(val.as_string()),
                "inputs" => match val {
                    Value::List(vs) => {
                        for v in vs {
                            input_refs.push(v.as_string());
                        }
                    }
                    other => input_refs.push(other.as_string()),
                },
                "kind" => kind = val.as_string(),
                "caption" => caption = Some(val.as_string()),
                "label" => label = Some(val.as_string()),
                "x" => x_col = Some(val.as_string()),
                "y" => y_col = Some(val.as_string()),
                "run" => run_cmd = Some(val.as_string()),
                "output" => output_name = val.as_string(),
                "columns" => match val {
                    Value::List(vs) => columns = vs.into_iter().map(|v| v.as_string()).collect(),
                    other => columns.push(other.as_string()),
                },
                other => {
                    let span = prop_spans.get(&key).copied().unwrap_or(c.span);
                    return Err(Diagnostic::error(
                        "E0504",
                        &self.cur_file,
                        span,
                        format!("unknown property `{}` in `compute {}`", other, c.name),
                    ));
                }
            }
        }

        if input_refs.is_empty() {
            return Err(Diagnostic::error(
                "E0505",
                &self.cur_file,
                c.span,
                format!("`compute {}` requires `from:` or `inputs:`", c.name),
            ));
        }

        let mut resolved_inputs = Vec::new();
        let mut key_material = format!(
            "v2|{}|{}|{}|{}|{}|{}|{}|",
            kind,
            run_cmd.as_deref().unwrap_or(""),
            caption.as_deref().unwrap_or(""),
            label.as_deref().unwrap_or(""),
            x_col.as_deref().unwrap_or(""),
            y_col.as_deref().unwrap_or(""),
            columns.join(",")
        );
        for iref in &input_refs {
            let (path, hash, bytes) = self.resolve_compute_input(iref, c.span)?;
            key_material.push_str(&format!("{}:{}|", path, hash));
            resolved_inputs.push((path, bytes));
        }

        let cache_key = blake3::blake3_hex(key_material.as_bytes());
        let cache_dir = self.base_dir.join(".kollyx").join("cache").join("compute");
        let cache_path = cache_dir.join(format!("{}.tex", cache_key));

        let (tex, cache_hit) = if let Ok(cached) = fs::read_to_string(&cache_path) {
            (cached, true)
        } else {
            let rendered = if let Some(cmd_str) = &run_cmd {
                if self.ctx.disable_compute
                    || self.ctx.compute_isolation == ComputeIsolation::Disabled
                    || std::env::var("KOLLYX_DISABLE_COMPUTE").as_deref() == Ok("1")
                {
                    return Err(Diagnostic::error(
                        "E0507",
                        &self.cur_file,
                        c.span,
                        "external `compute.run` commands are disabled in safe/LSP mode",
                    ));
                }
                run_compute_command(
                    &self.base_dir,
                    cmd_str,
                    &resolved_inputs,
                    &self.ctx,
                    &self.cur_file,
                    c.span,
                )?
            } else {
                let raw_text = String::from_utf8_lossy(&resolved_inputs[0].1);
                let (headers, rows) = parse_delimited_rows(&raw_text);
                match kind.as_str() {
                    "table" => render_compute_table(
                        &headers,
                        &rows,
                        &columns,
                        caption.as_deref(),
                        label.as_deref(),
                    ),
                    "chart" | "plot" | "bar" | "line" => render_compute_chart(
                        &headers,
                        &rows,
                        x_col.as_deref(),
                        y_col.as_deref(),
                        &kind,
                        caption.as_deref(),
                        label.as_deref(),
                    ),
                    other => {
                        return Err(Diagnostic::error(
                            "E0506",
                            &self.cur_file,
                            c.span,
                            format!(
                                "unknown `compute` kind `{}` (expected `table`, `chart`, `plot`, `bar`, or `line`)",
                                other
                            ),
                        ));
                    }
                }
            };
            let _ = fs::create_dir_all(&cache_dir);
            let _ = fs::write(&cache_path, &rendered);
            (rendered, false)
        };

        self.plan.fragments.insert(
            output_name.clone(),
            FragmentIr {
                name: output_name.clone(),
                tex: tex.clone(),
                file: self.cur_file.clone(),
                span: c.span,
            },
        );
        self.plan.compute_artifacts.insert(
            output_name.clone(),
            ComputeArtifactIr {
                name: output_name,
                kind,
                cache_key,
                cache_hit,
                inputs: resolved_inputs.into_iter().map(|(p, _)| p).collect(),
                tex,
                span: c.span,
            },
        );
        Ok(())
    }

    fn eval_top_for(&mut self, f: &ForStmt, ns: Option<&str>) -> Result<(), Diagnostic> {
        let items = self.eval_iterable(&f.iterable)?;
        let prev = self.vars.get(&f.var).cloned();
        for item in items {
            self.vars.insert(f.var.clone(), item);
            // Each iteration is its own `let` scope.
            let scope = self.enter_const_scope();
            for scoped in &f.body {
                match scoped {
                    ScopedItem::Stmt(st) => self.eval_stmt(st, ns)?,
                    ScopedItem::Body(BodyItem::For(inner_f)) => self.eval_top_for(inner_f, ns)?,
                    ScopedItem::Body(BodyItem::If(inner_i) | BodyItem::When(inner_i)) => {
                        self.eval_top_if(inner_i, ns)?
                    }
                    ScopedItem::Body(BodyItem::Match(inner_m)) => {
                        self.eval_top_match(inner_m, ns)?
                    }
                    ScopedItem::Body(_) => {}
                }
            }
            self.exit_const_scope(scope);
        }
        if let Some(old) = prev {
            self.vars.insert(f.var.clone(), old);
        } else {
            self.vars.remove(&f.var);
        }
        Ok(())
    }

    fn eval_top_if(&mut self, i: &IfStmt, ns: Option<&str>) -> Result<(), Diagnostic> {
        let cond = self.eval_expr(&i.condition)?.as_bool();
        let branch = if cond { &i.then_branch } else { &i.else_branch };
        for scoped in branch {
            match scoped {
                ScopedItem::Stmt(st) => self.eval_stmt(st, ns)?,
                ScopedItem::Body(BodyItem::For(inner_f)) => self.eval_top_for(inner_f, ns)?,
                ScopedItem::Body(BodyItem::If(inner_i) | BodyItem::When(inner_i)) => {
                    self.eval_top_if(inner_i, ns)?
                }
                ScopedItem::Body(BodyItem::Match(inner_m)) => self.eval_top_match(inner_m, ns)?,
                ScopedItem::Body(_) => {}
            }
        }
        Ok(())
    }

    fn eval_top_match(
        &mut self,
        m: &klx_syntax::MatchStmt,
        ns: Option<&str>,
    ) -> Result<(), Diagnostic> {
        let val = self.eval_expr(&m.expr)?;
        for arm in &m.arms {
            if let Some(bindings) = self.match_arm_matches(&val, &arm.patterns)? {
                let saved = self.bind_match_scope(bindings);
                let res = (|| -> Result<(), Diagnostic> {
                    for scoped in &arm.body {
                        match scoped {
                            ScopedItem::Stmt(st) => self.eval_stmt(st, ns)?,
                            ScopedItem::Body(BodyItem::For(inner_f)) => {
                                self.eval_top_for(inner_f, ns)?
                            }
                            ScopedItem::Body(BodyItem::If(inner_i) | BodyItem::When(inner_i)) => {
                                self.eval_top_if(inner_i, ns)?
                            }
                            ScopedItem::Body(BodyItem::Match(inner_m)) => {
                                self.eval_top_match(inner_m, ns)?
                            }
                            ScopedItem::Body(_) => {}
                        }
                    }
                    Ok(())
                })();
                self.exit_const_scope(saved);
                res?;
                break;
            }
        }
        Ok(())
    }

    fn bind_match_scope(&mut self, bindings: Vec<(String, Value)>) -> (usize, usize) {
        let saved = self.enter_const_scope();
        for (name, v) in bindings {
            let shadowed = self.vars.get(&name).cloned();
            self.const_stack.push((name.clone(), shadowed));
            self.vars.insert(name, v);
        }
        saved
    }

    fn match_arm_matches(
        &mut self,
        val: &Value,
        patterns: &[Option<Expr>],
    ) -> Result<Option<Vec<(String, Value)>>, Diagnostic> {
        for pat in patterns {
            let Some(pexpr) = pat else {
                return Ok(Some(Vec::new())); // `_` wildcard
            };
            let mut bindings = Vec::new();
            if self.match_pattern(val, pexpr, false, &mut bindings)? {
                return Ok(Some(bindings));
            }
        }
        Ok(None)
    }

    fn match_pattern(
        &mut self,
        val: &Value,
        pexpr: &Expr,
        bind_bare_ident: bool,
        bindings: &mut Vec<(String, Value)>,
    ) -> Result<bool, Diagnostic> {
        match pexpr {
            Expr::Ident(name, _) if name == "_" => Ok(true),
            Expr::Ident(name, _) => {
                if !bind_bare_ident && let Some(existing) = self.vars.get(name) {
                    return Ok(*val == *existing || val.as_string() == existing.as_string());
                }
                bindings.push((name.clone(), val.clone()));
                Ok(true)
            }
            Expr::List(pats, _) => {
                let Value::List(vals) = val else {
                    return Ok(false);
                };
                if pats.len() != vals.len() {
                    return Ok(false);
                }
                for (v, p) in vals.iter().zip(pats) {
                    if !self.match_pattern(v, p, true, bindings)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Expr::StructInit {
                name: pat_name,
                fields: pat_fields,
                ..
            } => {
                let Value::Struct {
                    type_name: vtype,
                    fields: vfields,
                } = val
                else {
                    return Ok(false);
                };
                let pat_type = pat_name.last().map(String::as_str).unwrap_or("");
                if pat_type != vtype && pat_name.join(".") != *vtype {
                    return Ok(false);
                }
                for kv in pat_fields {
                    let Some(fval) = vfields.get(&kv.key) else {
                        return Ok(false);
                    };
                    if !self.match_pattern(fval, &kv.value, true, bindings)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Expr::Call { name, args, .. } => {
                let Value::Enum {
                    type_name,
                    variant,
                    fields,
                } = val
                else {
                    let pv = self.eval_expr(pexpr)?;
                    return Ok(*val == pv || val.as_string() == pv.as_string());
                };
                let name_matches =
                    (name.len() == 2 && name[0] == *type_name && name[1] == *variant)
                        || (name.len() == 1 && name[0] == *variant);
                if !name_matches {
                    return Ok(false);
                }
                let param_order: Vec<String> = self
                    .enum_defs
                    .get(type_name)
                    .and_then(|vs| vs.get(variant))
                    .map(|ps| ps.iter().map(|p| p.name.clone()).collect())
                    .unwrap_or_else(|| fields.keys().cloned().collect());
                for (idx, arg) in args.iter().enumerate() {
                    let (fname, val_expr): (&str, &Expr) = match arg {
                        Expr::NamedArg { name: n, value, .. } => (n.as_str(), value.as_ref()),
                        other => match param_order.get(idx) {
                            Some(n) => (n.as_str(), other),
                            None => return Ok(false),
                        },
                    };
                    let Some(fval) = fields.get(fname) else {
                        return Ok(false);
                    };
                    if !self.match_pattern(fval, val_expr, true, bindings)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => {
                let pv = self.eval_expr(pexpr)?;
                Ok(*val == pv || val.as_string() == pv.as_string())
            }
        }
    }

    fn eval_call_stmt(&mut self, c: &CallStmt, ns: Option<&str>) -> Result<(), Diagnostic> {
        if let Some(res) = self.try_eval_method_call(&c.name, &c.args, c.span)? {
            let _ = res;
            return Ok(());
        }
        let raw_key = c.name.join(".");
        let key = self.resolve_callable_key(&raw_key);
        if let Some(m) = self.macros.get(&key).cloned() {
            self.check_visibility(&key, c.span)?;
            return self.eval_macro_call(&key, &m, &c.args, c.span, ns);
        }
        if let Some(kf) = self.kxp_fns.get(&key).cloned() {
            let _ = self.eval_kxp_call(&kf, &c.args, c.span)?;
            return Ok(());
        }
        if self.fns.contains_key(&key) {
            let _ = self.eval_fn_call(&key, &c.args, c.span)?;
            return Ok(());
        }
        if self.templates.contains_key(&key) {
            self.check_visibility(&key, c.span)?;
            return Err(Diagnostic::error(
                "E0227",
                &self.cur_file,
                c.span,
                format!("template `{}` expands to TeX, but its result is discarded", key),
            )
            .with_hint(format!(
                "bind it to a fragment: `@my_block = {}(...);` and place it with `\\klxuse{{my_block}}`",
                key
            )));
        }
        if key == "assert" {
            if c.args.is_empty() || c.args.len() > 2 {
                return Err(Diagnostic::error(
                    "E0260",
                    &self.cur_file,
                    c.span,
                    "`assert` expects 1 or 2 arguments: `assert(cond[, message])`",
                ));
            }
            let cond = self.eval_expr(&c.args[0])?;
            if !cond.as_bool() {
                let msg = if let Some(m_expr) = c.args.get(1) {
                    self.eval_expr(m_expr)?.as_string()
                } else {
                    "assertion failed".to_string()
                };
                return Err(Diagnostic::error("E0260", &self.cur_file, c.span, msg));
            }
            return Ok(());
        }
        if key == "assert_eq" {
            if c.args.len() < 2 || c.args.len() > 3 {
                return Err(Diagnostic::error(
                    "E0261",
                    &self.cur_file,
                    c.span,
                    "`assert_eq` expects 2 or 3 arguments: `assert_eq(left, right[, message])`",
                ));
            }
            let left = self.eval_expr(&c.args[0])?;
            let right = self.eval_expr(&c.args[1])?;
            if left != right {
                let msg = if let Some(m_expr) = c.args.get(2) {
                    format!(
                        "assertion failed: `{}` != `{}` ({})",
                        left.as_string(),
                        right.as_string(),
                        self.eval_expr(m_expr)?.as_string()
                    )
                } else {
                    format!(
                        "assertion failed: `{}` != `{}`",
                        left.as_string(),
                        right.as_string()
                    )
                };
                return Err(Diagnostic::error("E0261", &self.cur_file, c.span, msg));
            }
            return Ok(());
        }
        Err(Diagnostic::error(
            "E0211",
            &self.file,
            c.span,
            format!("undefined macro or function `{}`", key),
        ))
    }

    fn eval_macro_call(
        &mut self,
        key: &str,
        m: &MacroDecl,
        args: &[Expr],
        span: Span,
        ns: Option<&str>,
    ) -> Result<(), Diagnostic> {
        if self.call_depth >= self.ctx.max_recursion_depth {
            return Err(Diagnostic::error(
                "E0212",
                &self.file,
                span,
                format!(
                    "maximum macro/fn recursion depth ({}) exceeded in `{}`",
                    self.ctx.max_recursion_depth, m.name
                ),
            ));
        }
        let kt = self.known_type_names();
        let params = typed::resolve_params_with_types(
            &m.params,
            &self.cur_file,
            (!kt.is_empty()).then_some(&kt),
        )?;
        let bound = self.bind_args("macro", &m.name, &params, args, span)?;
        let mut saved: Vec<(String, Option<Value>)> = Vec::with_capacity(bound.len());
        for (param, val, _) in bound {
            saved.push((param.clone(), self.vars.insert(param, val)));
        }
        let (mod_ns, mod_file) = self
            .symbol_origins
            .get(key)
            .cloned()
            .unwrap_or_else(|| (ns.map(str::to_string), self.cur_file.clone()));
        let saved_ns = std::mem::replace(&mut self.cur_module_ns, mod_ns);
        let saved_file = std::mem::replace(&mut self.cur_file, mod_file);
        self.call_depth += 1;
        let scope = self.enter_const_scope();
        let mut res = Ok(());
        for scoped in &m.body {
            res = match scoped {
                ScopedItem::Stmt(st) => self.eval_stmt(st, ns),
                ScopedItem::Body(BodyItem::For(inner_f)) => self.eval_top_for(inner_f, ns),
                ScopedItem::Body(BodyItem::If(inner_i)) => self.eval_top_if(inner_i, ns),
                ScopedItem::Body(_) => Ok(()),
            };
            if res.is_err() {
                break;
            }
        }
        self.exit_const_scope(scope);
        self.call_depth -= 1;
        self.cur_file = saved_file;
        self.cur_module_ns = saved_ns;
        for (param, old) in saved {
            if let Some(v) = old {
                self.vars.insert(param, v);
            } else {
                self.vars.remove(&param);
            }
        }
        res
    }

    fn eval_impl_def(
        &mut self,
        imp: &klx_syntax::ImplDecl,
        ns: Option<&str>,
    ) -> Result<(), Diagnostic> {
        let target_key = match ns {
            Some(prefix) => {
                let q = format!("{}.{}", prefix, imp.target_type);
                if self.struct_defs.contains_key(&q)
                    || self.enum_defs.contains_key(&q)
                    || self.traits.contains_key(&q)
                    || self.profiles.contains_key(&q)
                {
                    q
                } else {
                    self.resolve_type_key(&imp.target_type)
                }
            }
            None => self.resolve_type_key(&imp.target_type),
        };
        if !self.struct_defs.contains_key(&target_key) && !self.enum_defs.contains_key(&target_key)
        {
            return Err(Diagnostic::error(
                "E0236",
                &self.cur_file,
                imp.span,
                format!("cannot `impl` for unknown type `{}`", imp.target_type),
            )
            .with_hint("declare the `struct` or `enum` before its `impl` block"));
        }

        let kt = self.known_type_names();
        let mut impl_methods = BTreeMap::new();
        for m in &imp.methods {
            let _ = typed::resolve_params_with_types(
                &m.params,
                &self.cur_file,
                (!kt.is_empty()).then_some(&kt),
            )?;
            let method_origin_key = format!("{}.{}", target_key, m.name);
            self.symbol_origins.insert(
                method_origin_key,
                (ns.map(str::to_string), self.cur_file.clone()),
            );
            impl_methods.insert(m.name.clone(), m.clone());
        }

        if let Some(tr_name) = &imp.trait_name {
            let trait_key = match ns {
                Some(prefix) => {
                    let q = format!("{}.{}", prefix, tr_name);
                    if self.traits.contains_key(&q) {
                        q
                    } else {
                        self.resolve_type_key(tr_name)
                    }
                }
                None => self.resolve_type_key(tr_name),
            };
            self.check_visibility(&trait_key, imp.span)?;
            let tr = self.traits.get(&trait_key).cloned().ok_or_else(|| {
                Diagnostic::error(
                    "E0237",
                    &self.cur_file,
                    imp.span,
                    format!("unknown trait `{}` in `impl` block", tr_name),
                )
            })?;

            // Check that every provided method belongs to the trait
            for (mname, mdecl) in &impl_methods {
                let Some(sig) = tr.methods.iter().find(|s| s.name == *mname) else {
                    return Err(Diagnostic::error(
                        "E0238",
                        &self.cur_file,
                        mdecl.span,
                        format!("method `{}` is not a member of trait `{}`", mname, tr.name),
                    ));
                };
                if mdecl.params.len() != sig.params.len() {
                    return Err(Diagnostic::error(
                        "E0238",
                        &self.cur_file,
                        mdecl.span,
                        format!(
                            "method `{}` in `impl {} for {}` has {} parameter(s), but trait `{}` expects {}",
                            mname,
                            tr.name,
                            imp.target_type,
                            mdecl.params.len(),
                            tr.name,
                            sig.params.len()
                        ),
                    ));
                }
            }

            // Fill in default methods or error on missing required methods
            for sig in &tr.methods {
                if !impl_methods.contains_key(&sig.name) {
                    if let Some(default_body) = &sig.default_body {
                        let method_origin_key = format!("{}.{}", target_key, sig.name);
                        self.symbol_origins.insert(
                            method_origin_key,
                            (ns.map(str::to_string), self.cur_file.clone()),
                        );
                        impl_methods.insert(
                            sig.name.clone(),
                            FnDecl {
                                name: sig.name.clone(),
                                params: sig.params.clone(),
                                return_ty: sig.return_ty.clone(),
                                body: default_body.clone(),
                                is_pub: imp.is_pub,
                                span: sig.span,
                            },
                        );
                    } else {
                        return Err(Diagnostic::error(
                            "E0239",
                            &self.cur_file,
                            imp.span,
                            format!(
                                "missing method `{}` in `impl {} for {}`",
                                sig.name, tr.name, imp.target_type
                            ),
                        )
                        .with_hint(format!(
                            "implement `fn {}(...) {{ ... }}` inside the `impl` block",
                            sig.name
                        )));
                    }
                }
            }

            self.trait_impls
                .insert((trait_key, target_key.clone()), impl_methods.clone());
        }

        self.type_methods
            .entry(target_key)
            .or_default()
            .extend(impl_methods);
        Ok(())
    }

    fn resolve_member_receiver(&self, parts: &[String]) -> Option<Value> {
        if parts.is_empty() {
            return None;
        }
        let joined = parts.join(".");
        if let Some(v) = self.vars.get(&joined).cloned() {
            return Some(v);
        }
        let root_val = self.vars.get(&self.resolve_var_key(&parts[0])).cloned()?;
        if parts.len() == 1 {
            Some(root_val)
        } else {
            traverse_value_fields(root_val, &parts[1..])
        }
    }

    fn try_eval_method_call(
        &mut self,
        name: &[String],
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Value>, Diagnostic> {
        if name.len() < 2 {
            return Ok(None);
        }
        let method_name = &name[name.len() - 1];
        let prefix_parts = &name[..name.len() - 1];

        // 1. Associated function call on a type: `Type.method(...)` or `mod.Type.method(...)`
        let type_raw = prefix_parts.join(".");
        let resolved_type = self.resolve_type_key(&type_raw);
        if let Some(mdecl) = self
            .type_methods
            .get(&resolved_type)
            .and_then(|ms| ms.get(method_name))
            .cloned()
        {
            let origin_key = format!("{}.{}", resolved_type, method_name);
            return self
                .execute_fn_decl(&origin_key, &mdecl, None, args, span)
                .map(Some);
        }

        // 2. Instance method call on a struct/enum value: `val.method(...)`
        if let Some(recv_val) = self.resolve_member_receiver(prefix_parts) {
            let ty_name = match &recv_val {
                Value::Struct { type_name, .. } | Value::Enum { type_name, .. } => {
                    Some(type_name.clone())
                }
                _ => None,
            };
            if let Some(ty) = ty_name {
                let resolved_recv_ty = self.resolve_type_key(&ty);
                let found = self
                    .type_methods
                    .get(&resolved_recv_ty)
                    .and_then(|ms| ms.get(method_name))
                    .cloned()
                    .or_else(|| {
                        self.type_methods
                            .get(&ty)
                            .and_then(|ms| ms.get(method_name))
                            .cloned()
                    });
                if let Some(mdecl) = found {
                    let origin_key = format!("{}.{}", resolved_recv_ty, method_name);
                    return self
                        .execute_fn_decl(&origin_key, &mdecl, Some(recv_val), args, span)
                        .map(Some);
                }
            }
        }

        Ok(None)
    }

    fn eval_fn_call(&mut self, key: &str, args: &[Expr], span: Span) -> Result<Value, Diagnostic> {
        self.check_visibility(key, span)?;
        let f = self.fns.get(key).cloned().ok_or_else(|| {
            Diagnostic::error(
                "E0211",
                &self.file,
                span,
                format!("undefined function `{}`", key),
            )
        })?;
        self.execute_fn_decl(key, &f, None, args, span)
    }

    fn execute_fn_decl(
        &mut self,
        origin_key: &str,
        f: &FnDecl,
        receiver: Option<Value>,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, Diagnostic> {
        if self.call_depth >= self.ctx.max_recursion_depth {
            return Err(Diagnostic::error(
                "E0212",
                &self.file,
                span,
                format!(
                    "maximum fn recursion depth ({}) exceeded in `{}`",
                    self.ctx.max_recursion_depth, origin_key
                ),
            ));
        }
        let kt = self.known_type_names();
        let params = typed::resolve_params_with_types(
            &f.params,
            &self.cur_file,
            (!kt.is_empty()).then_some(&kt),
        )?;
        let mut saved: Vec<(String, Option<Value>)> = Vec::new();
        let bind_params = match receiver {
            Some(recv_val) => {
                if !params.first().is_some_and(|p| p.name == "self") {
                    return Err(Diagnostic::error(
                        "E0213",
                        &self.file,
                        span,
                        format!(
                            "`{}` is an associated function without `self` and cannot be called on a value",
                            origin_key
                        ),
                    ));
                }
                saved.push((
                    "self".to_string(),
                    self.vars.insert("self".to_string(), recv_val),
                ));
                &params[1..]
            }
            None => {
                if params.first().is_some_and(|p| p.name == "self") {
                    return Err(Diagnostic::error(
                        "E0213",
                        &self.file,
                        span,
                        format!("method `{}` requires a `self` receiver value", origin_key),
                    ));
                }
                &params[..]
            }
        };
        let bound = self.bind_args("function", &f.name, bind_params, args, span)?;
        for (param, val, _) in bound {
            saved.push((param.clone(), self.vars.insert(param, val)));
        }
        let (mod_ns, mod_file) = self
            .symbol_origins
            .get(origin_key)
            .cloned()
            .unwrap_or_else(|| (self.cur_module_ns.clone(), self.cur_file.clone()));
        let saved_ns = std::mem::replace(&mut self.cur_module_ns, mod_ns);
        let saved_file = std::mem::replace(&mut self.cur_file, mod_file);
        self.call_depth += 1;
        let scope = self.enter_const_scope();
        let ret = self.eval_fn_body(&f.body);
        self.exit_const_scope(scope);
        self.call_depth -= 1;
        self.cur_file = saved_file;
        self.cur_module_ns = saved_ns;
        for (param, old) in saved {
            if let Some(v) = old {
                self.vars.insert(param, v);
            } else {
                self.vars.remove(&param);
            }
        }
        let result_val = match ret? {
            Some(v) => v,
            None => Value::String(String::new()),
        };
        if let Some(ret_ty_expr) = &f.return_ty {
            let (expected_ty, _optional) = typed::resolve_type_with_defs(
                ret_ty_expr,
                &self.cur_file,
                false,
                (!kt.is_empty()).then_some(&kt),
            )?;
            if let Err(reason) = typed::check_value(&expected_ty, result_val.clone()) {
                return Err(Diagnostic::error(
                    "E0230",
                    &self.cur_file,
                    span,
                    format!(
                        "return value of `{}` does not match declared return type `{}`: {}",
                        origin_key, expected_ty, reason
                    ),
                ));
            }
        }
        Ok(result_val)
    }

    fn eval_fn_body(&mut self, items: &[ScopedItem]) -> Result<Option<Value>, Diagnostic> {
        for scoped in items {
            match scoped {
                ScopedItem::Stmt(Stmt::Return(expr_opt, _)) => {
                    let v = match expr_opt {
                        Some(e) => self.eval_expr(e)?,
                        None => Value::Bool(true),
                    };
                    return Ok(Some(v));
                }
                ScopedItem::Stmt(Stmt::If(i)) => {
                    let cond = self.eval_expr(&i.condition)?.as_bool();
                    let branch = if cond { &i.then_branch } else { &i.else_branch };
                    if let Some(ret) = self.eval_fn_body(branch)? {
                        return Ok(Some(ret));
                    }
                }
                ScopedItem::Stmt(Stmt::For(f)) => {
                    let items_list = self.eval_iterable(&f.iterable)?;
                    let prev = self.vars.get(&f.var).cloned();
                    for item in items_list {
                        self.vars.insert(f.var.clone(), item);
                        let scope = self.enter_const_scope();
                        let body_ret = self.eval_fn_body(&f.body)?;
                        self.exit_const_scope(scope);
                        if let Some(ret) = body_ret {
                            if let Some(old) = prev {
                                self.vars.insert(f.var.clone(), old);
                            } else {
                                self.vars.remove(&f.var);
                            }
                            return Ok(Some(ret));
                        }
                    }
                    if let Some(old) = prev {
                        self.vars.insert(f.var.clone(), old);
                    } else {
                        self.vars.remove(&f.var);
                    }
                }
                ScopedItem::Stmt(st) => self.eval_stmt(st, None)?,
                ScopedItem::Body(BodyItem::If(i) | BodyItem::When(i)) => {
                    let cond = self.eval_expr(&i.condition)?.as_bool();
                    let branch = if cond { &i.then_branch } else { &i.else_branch };
                    if let Some(ret) = self.eval_fn_body(branch)? {
                        return Ok(Some(ret));
                    }
                }
                ScopedItem::Body(BodyItem::Match(m)) => {
                    let val = self.eval_expr(&m.expr)?;
                    for arm in &m.arms {
                        if let Some(bindings) = self.match_arm_matches(&val, &arm.patterns)? {
                            let saved = self.bind_match_scope(bindings);
                            let res = self.eval_fn_body(&arm.body);
                            self.exit_const_scope(saved);
                            if let Some(ret) = res? {
                                return Ok(Some(ret));
                            }
                            break;
                        }
                    }
                }
                ScopedItem::Body(_) => {}
            }
        }
        Ok(None)
    }

    fn merge_target_maps(
        dst_props: &mut BTreeMap<String, Value>,
        dst_spans: &mut BTreeMap<String, Span>,
        dst_blocks: &mut Vec<(String, Option<String>, BTreeMap<String, Value>, Span)>,
        src_props: BTreeMap<String, Value>,
        src_spans: BTreeMap<String, Span>,
        src_blocks: Vec<(String, Option<String>, BTreeMap<String, Value>, Span)>,
    ) {
        for (k, v) in src_props {
            if k == "prelude" {
                let mut merged = dst_props
                    .get("prelude")
                    .map(Value::as_string_vec)
                    .unwrap_or_default();
                for item in v.as_string_vec() {
                    if !merged.contains(&item) {
                        merged.push(item);
                    }
                }
                dst_props.insert(
                    k,
                    Value::List(merged.into_iter().map(Value::String).collect()),
                );
            } else {
                dst_props.insert(k, v);
            }
        }
        for (k, sp) in src_spans {
            dst_spans.insert(k, sp);
        }
        dst_blocks.extend(src_blocks);
    }

    fn expand_profile_into(
        &mut self,
        raw_name: &str,
        props: &mut BTreeMap<String, Value>,
        prop_spans: &mut BTreeMap<String, Span>,
        blocks: &mut Vec<(String, Option<String>, BTreeMap<String, Value>, Span)>,
        active: &mut Vec<String>,
        span: Span,
    ) -> Result<(), Diagnostic> {
        let key = self.resolve_type_key(raw_name);
        self.check_visibility(&key, span)?;
        let prof = self.profiles.get(&key).cloned().ok_or_else(|| {
            Diagnostic::error(
                "E0236",
                &self.cur_file,
                span,
                format!("unknown profile `{}`", raw_name),
            )
            .with_hint("declare it with `profile name { ... }` or import it from another module")
        })?;
        if active.contains(&key) {
            return Err(Diagnostic::error(
                "E0202",
                &self.cur_file,
                span,
                format!("cyclic profile inheritance involving `{}`", raw_name),
            ));
        }
        active.push(key.clone());

        for parent in &prof.parents {
            let pname = parent.join(".");
            self.expand_profile_into(&pname, props, prop_spans, blocks, active, span)?;
        }

        let mut p_props = BTreeMap::new();
        let mut p_spans = BTreeMap::new();
        let mut p_blocks = Vec::new();
        self.collect_body_items_with_variant(
            &prof.body,
            &mut p_props,
            &mut p_spans,
            &mut p_blocks,
            None,
        )?;
        for nested_key in ["profile", "use"] {
            if let Some(val) = p_props.remove(nested_key) {
                p_spans.remove(nested_key);
                for pname in val.as_string_vec() {
                    self.expand_profile_into(&pname, props, prop_spans, blocks, active, span)?;
                }
            }
        }
        Self::merge_target_maps(props, prop_spans, blocks, p_props, p_spans, p_blocks);
        active.pop();
        Ok(())
    }

    fn eval_target(&mut self, t: &TargetBlock) -> Result<(), Diagnostic> {
        let resolved_name = match self.vars.get(&t.name) {
            Some(Value::String(s)) if !s.trim().is_empty() => s.clone(),
            _ => t.name.clone(),
        };
        let mut t_owned = t.clone();
        t_owned.name = resolved_name;
        let t = &t_owned;

        let mut own_props = BTreeMap::new();
        let mut own_spans = BTreeMap::new();
        let mut own_blocks = Vec::new();
        self.collect_body_items_with_variant(
            &t.body,
            &mut own_props,
            &mut own_spans,
            &mut own_blocks,
            None,
        )?;

        let mut profile_refs: Vec<String> =
            t.profiles.iter().map(|parts| parts.join(".")).collect();
        for key in ["profile", "use"] {
            if let Some(val) = own_props.remove(key) {
                own_spans.remove(key);
                profile_refs.extend(val.as_string_vec());
            }
        }

        let mut props = BTreeMap::new();
        let mut prop_spans = BTreeMap::new();
        let mut blocks = Vec::new();
        if !profile_refs.is_empty() {
            let mut active = Vec::new();
            for pref in &profile_refs {
                self.expand_profile_into(
                    pref,
                    &mut props,
                    &mut prop_spans,
                    &mut blocks,
                    &mut active,
                    t.span,
                )?;
            }
        }
        Self::merge_target_maps(
            &mut props,
            &mut prop_spans,
            &mut blocks,
            own_props,
            own_spans,
            own_blocks,
        );

        self.validate_target_schema(t.kind, &t.name, &props, &prop_spans, &blocks)?;

        match t.kind {
            TargetKind::Paper => {
                let mut title = props
                    .get("title")
                    .map(Value::as_string)
                    .unwrap_or_else(|| t.name.clone());
                let anonymize = self.ctx.anonymize
                    || props.get("anonymize").map(Value::as_bool).unwrap_or(false);
                let mut authors = props
                    .get("authors")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| vec!["Anonymous".to_string()]);
                let acknowledgments = props
                    .get("acknowledgments")
                    .map(Value::as_bool)
                    .unwrap_or(!anonymize);
                let strip_git_metadata = props
                    .get("strip_git_metadata")
                    .map(Value::as_bool)
                    .unwrap_or(anonymize);
                let mut inputs = props
                    .get("inputs")
                    .map(Value::as_string_vec)
                    .unwrap_or_default();
                let mut preludes = props
                    .get("prelude")
                    .map(Value::as_string_vec)
                    .unwrap_or_default();
                let bibliography = props.get("bibliography").map(Value::as_string);
                let formal = props.get("formal").map(Value::as_string);
                let journal = props
                    .get("journal")
                    .and_then(|v| JournalPreset::parse(&v.as_string()))
                    .unwrap_or(JournalPreset::Ams);
                let outputs = props
                    .get("outputs")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| vec!["pdf".to_string()])
                    .into_iter()
                    .filter_map(|s| OutputFormat::parse(&s))
                    .collect::<Vec<_>>();

                let mut variants = Vec::new();
                let mut glossary = None;
                let mut web = WebConfig::default();

                for (kind, label, bprops, _) in blocks {
                    match kind.as_str() {
                        "variant" => {
                            let j = bprops
                                .get("journal")
                                .and_then(|v| JournalPreset::parse(&v.as_string()))
                                .or_else(|| label.as_deref().and_then(JournalPreset::parse))
                                .unwrap_or(journal);
                            let vname = label.unwrap_or_else(|| j.as_str().to_string());
                            let out_dir = bprops
                                .get("out_dir")
                                .map(Value::as_string)
                                .unwrap_or_else(|| format!("dist/{}", vname));

                            let mut vprops = BTreeMap::new();
                            let mut vspans = BTreeMap::new();
                            let mut vblocks = Vec::new();
                            self.collect_body_items_with_variant(
                                &t.body,
                                &mut vprops,
                                &mut vspans,
                                &mut vblocks,
                                Some((&vname, j.as_str())),
                            )?;

                            let v_title = vprops
                                .get("title")
                                .map(Value::as_string)
                                .filter(|s| s != &title);
                            let v_authors = vprops
                                .get("authors")
                                .map(Value::as_string_vec)
                                .filter(|a| a != &authors);
                            let v_inputs = vprops
                                .get("inputs")
                                .map(Value::as_string_vec)
                                .filter(|i| i != &inputs);
                            let v_preludes = vprops
                                .get("prelude")
                                .map(Value::as_string_vec)
                                .filter(|p| p != &preludes);

                            variants.push(PaperVariant {
                                name: vname,
                                journal: j,
                                out_dir,
                                title: v_title,
                                authors: v_authors,
                                inputs: v_inputs,
                                preludes: v_preludes,
                            });
                        }
                        "glossary" => {
                            glossary = Some(GlossaryConfig {
                                extract_symbols: bprops
                                    .get("extract_symbols")
                                    .map(Value::as_bool)
                                    .unwrap_or(true),
                                detect_conflicts: bprops
                                    .get("detect_conflicts")
                                    .map(Value::as_bool)
                                    .unwrap_or(true),
                                output: bprops
                                    .get("output")
                                    .map(Value::as_string)
                                    .unwrap_or_else(|| "dist/glossary.tex".to_string()),
                            });
                        }
                        "web" => {
                            if let Some(hp) = bprops.get("hover_popovers") {
                                web.hover_popovers = hp.as_string_vec();
                            }
                            if let Some(mr) = bprops.get("math_renderer") {
                                web.math_renderer = mr.as_string();
                            }
                        }
                        _ => {}
                    }
                }

                if variants.is_empty() {
                    let active_v = self
                        .ctx
                        .target_filter
                        .clone()
                        .unwrap_or_else(|| journal.as_str().to_string());
                    let mut vprops = BTreeMap::new();
                    let mut vspans = BTreeMap::new();
                    let mut vblocks = Vec::new();
                    self.collect_body_items_with_variant(
                        &t.body,
                        &mut vprops,
                        &mut vspans,
                        &mut vblocks,
                        Some((&active_v, journal.as_str())),
                    )?;
                    if let Some(v) = vprops.get("title") {
                        title = v.as_string();
                    }
                    if let Some(v) = vprops.get("authors") {
                        authors = v.as_string_vec();
                    }
                    if let Some(v) = vprops.get("inputs") {
                        inputs = v.as_string_vec();
                    }
                    if let Some(v) = vprops.get("prelude") {
                        preludes = v.as_string_vec();
                    }
                }

                let style_source = self.resolve_style_source(&props, &prop_spans)?;
                self.plan.targets.push(TargetIr::Paper(PaperTarget {
                    name: t.name.clone(),
                    title,
                    authors,
                    anonymize,
                    acknowledgments,
                    strip_git_metadata,
                    inputs,
                    preludes,
                    bibliography,
                    formal,
                    journal,
                    dark_mode: props.get("dark").map(Value::as_bool).unwrap_or(false)
                        || props
                            .get("theme")
                            .map(|v| v.as_string().eq_ignore_ascii_case("dark"))
                            .unwrap_or(false),
                    outputs,
                    variants,
                    glossary,
                    web,
                    style_source,
                }));
            }
            TargetKind::Extract => {
                let from_target = props.get("from").map(Value::as_string).unwrap_or_default();
                let include_envs = props
                    .get("include_envs")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| {
                        vec![
                            "theorem".to_string(),
                            "lemma".to_string(),
                            "definition".to_string(),
                        ]
                    });
                let strip_envs = props
                    .get("strip_envs")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| vec!["proof".to_string()]);
                let outputs = props
                    .get("outputs")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| vec!["pdf".to_string()])
                    .into_iter()
                    .filter_map(|s| OutputFormat::parse(&s))
                    .collect();
                let out_file = props
                    .get("out_file")
                    .map(Value::as_string)
                    .unwrap_or_else(|| format!("dist/{}", t.name));

                self.plan.targets.push(TargetIr::Extract(ExtractTarget {
                    name: t.name.clone(),
                    from_target,
                    include_envs,
                    strip_envs,
                    outputs,
                    out_file,
                }));
            }
            TargetKind::Anthology => {
                let title = props
                    .get("title")
                    .map(Value::as_string)
                    .unwrap_or_else(|| t.name.clone());
                let members = props
                    .get("members")
                    .map(Value::as_string_vec)
                    .unwrap_or_default();
                let auto_toc = props.get("auto_toc").map(Value::as_bool).unwrap_or(true);
                let merge_bibliography = props
                    .get("merge_bibliography")
                    .map(Value::as_bool)
                    .unwrap_or(true);
                let unify_glossary = props
                    .get("unify_glossary")
                    .map(Value::as_bool)
                    .unwrap_or(true);
                let journal = props
                    .get("journal")
                    .and_then(|v| JournalPreset::parse(&v.as_string()))
                    .unwrap_or(JournalPreset::Ams);
                let outputs = props
                    .get("outputs")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| vec!["pdf".to_string()])
                    .into_iter()
                    .filter_map(|s| OutputFormat::parse(&s))
                    .collect();
                let out_file = props
                    .get("out_file")
                    .map(Value::as_string)
                    .unwrap_or_else(|| format!("dist/{}", t.name));

                self.plan.targets.push(TargetIr::Anthology(AnthologyTarget {
                    name: t.name.clone(),
                    title,
                    members,
                    auto_toc,
                    merge_bibliography,
                    unify_glossary,
                    journal,
                    outputs,
                    out_file,
                }));
            }
            TargetKind::Exam => {
                let seed = props.get("seed").and_then(Value::as_int).unwrap_or(42) as u64;
                let bank = props.get("bank").map(Value::as_string).unwrap_or_default();
                let pick = props.get("pick").and_then(Value::as_int).unwrap_or(5) as usize;
                let shuffle_questions = props
                    .get("shuffle_questions")
                    .map(Value::as_bool)
                    .unwrap_or(true);
                let shuffle_choices = props
                    .get("shuffle_choices")
                    .map(Value::as_bool)
                    .unwrap_or(true);
                let include_solutions = props
                    .get("include_solutions")
                    .map(Value::as_bool)
                    .unwrap_or(self.ctx.solutions);
                let omr_sheet = props.get("omr_sheet").map(Value::as_bool).unwrap_or(true);
                let answer_key = props
                    .get("answer_key")
                    .map(Value::as_string)
                    .or_else(|| Some("dist/exams/answer_key".to_string()));
                let journal = props
                    .get("journal")
                    .and_then(|v| JournalPreset::parse(&v.as_string()))
                    .unwrap_or(JournalPreset::Abnt);
                let out_file = props
                    .get("out_file")
                    .map(Value::as_string)
                    .unwrap_or_else(|| format!("dist/exams/{}_{}.pdf", t.name, seed));

                self.plan.targets.push(TargetIr::Exam(ExamTarget {
                    name: format!("{}_{}", t.name, seed),
                    seed,
                    bank,
                    pick,
                    shuffle_questions,
                    shuffle_choices,
                    include_solutions,
                    omr_sheet,
                    answer_key,
                    journal,
                    out_file,
                }));
            }
            TargetKind::Slides => {
                let from_target = props.get("from").map(Value::as_string).unwrap_or_default();
                let title = props.get("title").map(Value::as_string);
                let theme = props
                    .get("theme")
                    .map(Value::as_string)
                    .unwrap_or_else(|| "metropolis".to_string());
                let aspect_ratio = props
                    .get("aspect_ratio")
                    .map(Value::as_string)
                    .unwrap_or_else(|| "16:9".to_string());
                let include_envs = props
                    .get("include_envs")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| {
                        vec![
                            "definition".to_string(),
                            "lemma".to_string(),
                            "theorem".to_string(),
                            "corollary".to_string(),
                            "equation".to_string(),
                        ]
                    });
                let outputs = props
                    .get("outputs")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| vec!["pdf".to_string(), "web-paper".to_string()])
                    .into_iter()
                    .filter_map(|s| OutputFormat::parse(&s))
                    .collect();
                let out_file = props
                    .get("out_file")
                    .map(Value::as_string)
                    .unwrap_or_else(|| format!("dist/slides/{}", t.name));

                let style_source = self.resolve_style_source(&props, &prop_spans)?;
                self.plan.targets.push(TargetIr::Slides(SlidesTarget {
                    name: t.name.clone(),
                    from_target,
                    title,
                    theme,
                    aspect_ratio,
                    include_envs,
                    outputs,
                    out_file,
                    style_source,
                }));
            }
            TargetKind::Atlas => {
                let title = props
                    .get("title")
                    .map(Value::as_string)
                    .unwrap_or_else(|| t.name.clone());
                let theme = props
                    .get("theme")
                    .map(Value::as_string)
                    .unwrap_or_else(|| "default".to_string());
                let styles = props
                    .get("styles")
                    .map(Value::as_string_vec)
                    .unwrap_or_default();
                if theme == "custom" && styles.is_empty() {
                    return Err(Diagnostic::error(
                        "E0320",
                        &self.cur_file,
                        prop_spans.get("theme").copied().unwrap_or(t.span),
                        format!(
                            "atlas `{}` sets `theme: \"custom\"`, which requires a non-empty `styles: [...]` list",
                            t.name
                        ),
                    ));
                }
                let modes = props
                    .get("modes")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| vec!["light".to_string(), "dark".to_string()]);
                let default_mode = props
                    .get("default_mode")
                    .map(Value::as_string)
                    .unwrap_or_else(|| {
                        if modes.iter().any(|m| m == "light") {
                            "light".to_string()
                        } else {
                            modes
                                .first()
                                .cloned()
                                .unwrap_or_else(|| "light".to_string())
                        }
                    });
                if !modes.is_empty() && !modes.iter().any(|m| m == &default_mode) {
                    return Err(Diagnostic::error(
                        "E0321",
                        &self.cur_file,
                        prop_spans.get("default_mode").copied().unwrap_or(t.span),
                        format!(
                            "atlas `{}` sets `default_mode: \"{}\"`, which is not listed in `modes: {:?}`",
                            t.name, default_mode, modes
                        ),
                    ));
                }
                let auto_toc = props.get("auto_toc").map(Value::as_bool).unwrap_or(true);
                let merge_bibliography = props
                    .get("merge_bibliography")
                    .map(Value::as_bool)
                    .unwrap_or(true);
                let unify_glossary = props
                    .get("unify_glossary")
                    .map(Value::as_bool)
                    .unwrap_or(true);
                let journal = props
                    .get("journal")
                    .and_then(|v| JournalPreset::parse(&v.as_string()))
                    .unwrap_or(JournalPreset::Ams);
                let outputs = props
                    .get("outputs")
                    .map(Value::as_string_vec)
                    .unwrap_or_else(|| vec!["pdf".to_string(), "web-paper".to_string()])
                    .into_iter()
                    .filter_map(|s| OutputFormat::parse(&s))
                    .collect();
                let input_dir = props
                    .get("input_dir")
                    .map(Value::as_string)
                    .unwrap_or_else(|| "docs/".to_string());
                let out_dir = props
                    .get("out_dir")
                    .map(Value::as_string)
                    .unwrap_or_else(|| format!("docs/atlas/{}", t.name));

                self.plan.targets.push(TargetIr::Atlas(AtlasTarget {
                    name: t.name.clone(),
                    title,
                    theme,
                    styles,
                    modes,
                    default_mode,
                    auto_toc,
                    merge_bibliography,
                    unify_glossary,
                    journal,
                    outputs,
                    input_dir,
                    out_dir,
                }));
            }
        }
        Ok(())
    }

    fn resolve_style_source(
        &self,
        props: &BTreeMap<String, Value>,
        spans: &BTreeMap<String, Span>,
    ) -> Result<Option<String>, Diagnostic> {
        let Some(val) = props.get("style") else {
            return Ok(None);
        };
        let raw = val.as_string();
        if raw.contains('{') {
            return Ok(Some(raw));
        }
        let style_span = spans.get("style").copied().unwrap_or(Span::NONE);
        let path = klx_syntax::resolve_contained_path(&self.cur_dir, &raw).map_err(|e| {
            Diagnostic::error(
                "E0201",
                &self.cur_file,
                style_span,
                format!("stylesheet `{}` rejected path: {}", raw, e),
            )
        })?;
        let text = self.read_project_string(
            &path,
            style_span,
            "E0201",
            &format!("failed to read stylesheet `{}`", raw),
        )?;
        Ok(Some(text))
    }

    fn validate_target_schema(
        &self,
        kind: TargetKind,
        target_name: &str,
        props: &BTreeMap<String, Value>,
        prop_spans: &BTreeMap<String, Span>,
        blocks: &[(String, Option<String>, BTreeMap<String, Value>, Span)],
    ) -> Result<(), Diagnostic> {
        let allowed_props: &[&str] = match kind {
            TargetKind::Paper => &[
                "title",
                "authors",
                "acknowledgments",
                "strip_git_metadata",
                "inputs",
                "prelude",
                "bibliography",
                "formal",
                "journal",
                "theme",
                "dark",
                "anonymize",
                "style",
                "outputs",
            ],
            TargetKind::Extract => &["from", "include_envs", "strip_envs", "outputs", "out_file"],
            TargetKind::Anthology => &[
                "title",
                "members",
                "auto_toc",
                "merge_bibliography",
                "unify_glossary",
                "journal",
                "outputs",
                "out_file",
            ],
            TargetKind::Exam => &[
                "seed",
                "bank",
                "pick",
                "shuffle_questions",
                "shuffle_choices",
                "include_solutions",
                "omr_sheet",
                "answer_key",
                "journal",
                "out_file",
            ],
            TargetKind::Slides => &[
                "from",
                "title",
                "theme",
                "aspect_ratio",
                "include_envs",
                "style",
                "outputs",
                "out_file",
            ],
            TargetKind::Atlas => &[
                "title",
                "theme",
                "styles",
                "modes",
                "default_mode",
                "auto_toc",
                "merge_bibliography",
                "unify_glossary",
                "journal",
                "outputs",
                "input_dir",
                "out_dir",
            ],
        };

        for (key, &span) in prop_spans {
            if !allowed_props.contains(&key.as_str()) {
                let mut diag = Diagnostic::error(
                    "E0210",
                    &self.file,
                    span,
                    format!(
                        "unknown property `{}` in `{} {}` block",
                        key,
                        kind.as_str(),
                        target_name
                    ),
                )
                .with_label("invalid property name for this target kind");
                if let Some(closest) = suggest_closest(key, allowed_props.iter().copied()) {
                    diag = diag.with_hint(format!("did you mean `{}`?", closest));
                } else {
                    diag = diag.with_hint(format!(
                        "valid properties for `{}`: {}",
                        kind.as_str(),
                        allowed_props.join(", ")
                    ));
                }
                return Err(diag);
            }
        }

        // Validate `journal` preset values if present
        if let Some(j_val) = props.get("journal") {
            let j_str = j_val.as_string();
            if JournalPreset::parse(&j_str).is_none() {
                let span = prop_spans.get("journal").copied().unwrap_or(Span::NONE);
                let presets = ["ams", "arxiv", "ieee", "abnt"];
                let mut diag = Diagnostic::error(
                    "E0211",
                    &self.file,
                    span,
                    format!("invalid journal preset `{}`", j_str),
                )
                .with_label("unsupported journal target");
                if let Some(c) = suggest_closest(&j_str, presets) {
                    diag = diag.with_hint(format!("did you mean `journal: {};`?", c));
                } else {
                    diag = diag.with_hint("valid journal presets: `ams`, `arxiv`, `ieee`, `abnt`");
                }
                return Err(diag);
            }
        }

        // Validate `outputs` format values if present
        if let Some(out_val) = props.get("outputs") {
            let span = prop_spans.get("outputs").copied().unwrap_or(Span::NONE);
            for fmt_str in out_val.as_string_vec() {
                if OutputFormat::parse(&fmt_str).is_none() {
                    let fmts = ["pdf", "web-paper"];
                    let mut diag = Diagnostic::error(
                        "E0212",
                        &self.file,
                        span,
                        format!("invalid output format `{}` in `outputs`", fmt_str),
                    )
                    .with_label("unsupported output target format");
                    if let Some(c) = suggest_closest(&fmt_str, fmts) {
                        diag = diag.with_hint(format!("did you mean `{}`?", c));
                    } else {
                        diag = diag.with_hint("supported output formats: `pdf`, `web-paper`");
                    }
                    return Err(diag);
                }
            }
        }

        // Validate integer types on `seed` and `pick` in `exam`
        for int_key in ["seed", "pick"] {
            if let Some(v) = props.get(int_key)
                && v.as_int().is_none()
            {
                let span = prop_spans.get(int_key).copied().unwrap_or(Span::NONE);
                return Err(Diagnostic::error(
                    "E0213",
                    &self.file,
                    span,
                    format!(
                        "type mismatch for `{}`: expected integer, found `{}`",
                        int_key,
                        v.as_string()
                    ),
                )
                .with_label("expected integer expression"));
            }
        }

        // Validate nested blocks inside `paper`
        for (b_kind, b_label, b_props, b_span) in blocks {
            match b_kind.as_str() {
                "variant" => {
                    if let Some(j_val) = b_props.get("journal") {
                        let js = j_val.as_string();
                        if JournalPreset::parse(&js).is_none() {
                            return Err(Diagnostic::error(
                                "E0211",
                                &self.file,
                                *b_span,
                                format!("invalid journal preset `{}` in `variant` block", js),
                            )
                            .with_hint("valid journal presets: `ams`, `arxiv`, `ieee`, `abnt`"));
                        }
                    } else if let Some(lbl) = b_label
                        && JournalPreset::parse(lbl).is_none()
                    {
                        return Err(Diagnostic::error(
                            "E0211",
                            &self.file,
                            *b_span,
                            format!("invalid variant preset `{}`", lbl),
                        )
                        .with_hint("valid journal presets: `ams`, `arxiv`, `ieee`, `abnt`"));
                    }
                }
                "glossary" | "web" => {}
                unknown_blk => {
                    let allowed_blks = ["variant", "glossary", "web"];
                    let mut diag = Diagnostic::error(
                        "E0210",
                        &self.file,
                        *b_span,
                        format!(
                            "unknown nested block `{}` inside `{}`",
                            unknown_blk,
                            kind.as_str()
                        ),
                    );
                    if let Some(c) = suggest_closest(unknown_blk, allowed_blks) {
                        diag = diag.with_hint(format!("did you mean `{}`?", c));
                    } else {
                        diag =
                            diag.with_hint("allowed nested blocks: `variant`, `glossary`, `web`");
                    }
                    return Err(diag);
                }
            }
        }

        Ok(())
    }

    fn collect_body_items(
        &mut self,
        items: &[BodyItem],
        props: &mut BTreeMap<String, Value>,
        prop_spans: &mut BTreeMap<String, Span>,
        blocks: &mut Vec<(String, Option<String>, BTreeMap<String, Value>, Span)>,
    ) -> Result<(), Diagnostic> {
        self.collect_body_items_with_variant(items, props, prop_spans, blocks, None)
    }

    fn collect_body_items_with_variant(
        &mut self,
        items: &[BodyItem],
        props: &mut BTreeMap<String, Value>,
        prop_spans: &mut BTreeMap<String, Span>,
        blocks: &mut Vec<(String, Option<String>, BTreeMap<String, Value>, Span)>,
        variant_ctx: Option<(&str, &str)>,
    ) -> Result<(), Diagnostic> {
        let saved_vj = if let Some((vname, jname)) = variant_ctx {
            let prev_v = self
                .vars
                .insert("variant".to_string(), Value::String(vname.to_string()));
            let prev_j = self
                .vars
                .insert("journal".to_string(), Value::String(jname.to_string()));
            Some((prev_v, prev_j))
        } else {
            None
        };
        let res = self.collect_body_items_inner(items, props, prop_spans, blocks, variant_ctx);
        if let Some((prev_v, prev_j)) = saved_vj {
            match prev_v {
                Some(v) => {
                    self.vars.insert("variant".to_string(), v);
                }
                None => {
                    self.vars.remove("variant");
                }
            }
            match prev_j {
                Some(j) => {
                    self.vars.insert("journal".to_string(), j);
                }
                None => {
                    self.vars.remove("journal");
                }
            }
        }
        res
    }

    fn collect_body_items_inner(
        &mut self,
        items: &[BodyItem],
        props: &mut BTreeMap<String, Value>,
        prop_spans: &mut BTreeMap<String, Span>,
        blocks: &mut Vec<(String, Option<String>, BTreeMap<String, Value>, Span)>,
        variant_ctx: Option<(&str, &str)>,
    ) -> Result<(), Diagnostic> {
        for item in items {
            match item {
                BodyItem::Property(KvPair { key, value, span }) => {
                    let val = self.eval_expr(value)?;
                    props.insert(key.clone(), val);
                    prop_spans.insert(key.clone(), *span);
                }
                BodyItem::NestedBlock {
                    kind,
                    label,
                    body,
                    span,
                } => {
                    let lbl = match label {
                        Some(expr) => Some(self.eval_expr(expr)?.as_string()),
                        None => None,
                    };
                    let mut sub_props = BTreeMap::new();
                    let mut sub_spans = BTreeMap::new();
                    let mut sub_blocks = Vec::new();
                    self.collect_body_items(body, &mut sub_props, &mut sub_spans, &mut sub_blocks)?;
                    blocks.push((kind.clone(), lbl, sub_props, *span));
                }
                BodyItem::For(f) => {
                    let iter_vals = self.eval_iterable(&f.iterable)?;
                    let prev = self.vars.get(&f.var).cloned();
                    for v in iter_vals {
                        self.vars.insert(f.var.clone(), v);
                        let body_only: Vec<BodyItem> = f
                            .body
                            .iter()
                            .filter_map(|s| match s {
                                ScopedItem::Body(b) => Some(b.clone()),
                                ScopedItem::Stmt(_) => None,
                            })
                            .collect();
                        self.collect_body_items(&body_only, props, prop_spans, blocks)?;
                    }
                    if let Some(old) = prev {
                        self.vars.insert(f.var.clone(), old);
                    } else {
                        self.vars.remove(&f.var);
                    }
                }
                BodyItem::If(i) => {
                    let cond = self.eval_expr(&i.condition)?.as_bool();
                    let branch = if cond { &i.then_branch } else { &i.else_branch };
                    let body_only = scoped_to_body_items(branch);
                    self.collect_body_items_inner(
                        &body_only,
                        props,
                        prop_spans,
                        blocks,
                        variant_ctx,
                    )?;
                }
                BodyItem::When(w) => {
                    if variant_ctx.is_some() {
                        let cond = self.eval_expr(&w.condition)?.as_bool();
                        let branch = if cond { &w.then_branch } else { &w.else_branch };
                        let body_only = scoped_to_body_items(branch);
                        self.collect_body_items_inner(
                            &body_only,
                            props,
                            prop_spans,
                            blocks,
                            variant_ctx,
                        )?;
                    }
                }
                BodyItem::Match(m) => {
                    if variant_ctx.is_some() {
                        let val = self.eval_expr(&m.expr)?;
                        for arm in &m.arms {
                            if let Some(bindings) = self.match_arm_matches(&val, &arm.patterns)? {
                                let saved = self.bind_match_scope(bindings);
                                let body_only = scoped_to_body_items(&arm.body);
                                let res = self.collect_body_items_inner(
                                    &body_only,
                                    props,
                                    prop_spans,
                                    blocks,
                                    variant_ctx,
                                );
                                self.exit_const_scope(saved);
                                res?;
                                break;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn eval_iterable(&mut self, expr: &Expr) -> Result<Vec<Value>, Diagnostic> {
        let val = self.eval_expr(expr)?;
        match val {
            Value::List(items) => Ok(items),
            other => Err(Diagnostic::error(
                "E0202",
                &self.file,
                expr.span(),
                format!(
                    "expected iterable list or range in `for` loop, found `{}`",
                    other.as_string()
                ),
            )),
        }
    }

    pub fn eval_expr(&mut self, expr: &Expr) -> Result<Value, Diagnostic> {
        if self.ctx.eval_timeout_ms > 0
            && (self.started_at.elapsed().as_millis() as u64) > self.ctx.eval_timeout_ms
        {
            return Err(Diagnostic::error(
                "E0255",
                &self.cur_file,
                Span::NONE,
                format!(
                    "evaluation time limit exceeded (>{} ms)",
                    self.ctx.eval_timeout_ms
                ),
            ));
        }
        self.eval_steps = self.eval_steps.saturating_add(1);
        if self.ctx.max_eval_steps > 0 && self.eval_steps > self.ctx.max_eval_steps {
            return Err(Diagnostic::error(
                "E0254",
                &self.cur_file,
                Span::NONE,
                format!(
                    "evaluation step limit exceeded ({} steps, max {})",
                    self.eval_steps, self.ctx.max_eval_steps
                ),
            ));
        }
        match expr {
            Expr::String(s, _) => Ok(Value::String(s.clone())),
            Expr::Int(i, _) => Ok(Value::Int(*i)),
            Expr::Bool(b, _) => Ok(Value::Bool(*b)),
            Expr::Tex(t, _) => Ok(Value::Tex(t.clone())),
            Expr::Quantity { number, unit, span } => Quantity::parse(number, unit)
                .map(Value::Quantity)
                .map_err(|e| self.qty_diag(e, *span)),
            Expr::Interp(parts, _) => {
                let mut out = String::new();
                for part in parts {
                    match part {
                        klx_syntax::InterpPart::Lit(s) => out.push_str(s),
                        klx_syntax::InterpPart::Expr(e) => match self.eval_expr(e)? {
                            Value::Map(_) => {
                                return Err(Diagnostic::error(
                                    "E0244",
                                    &self.cur_file,
                                    e.span(),
                                    "a `map` cannot be interpolated into a string",
                                )
                                .with_hint("interpolate one of its fields instead"));
                            }
                            v => out.push_str(&v.as_string()),
                        },
                    }
                }
                Ok(Value::String(out))
            }
            Expr::NamedArg { name, span, .. } => Err(Diagnostic::error(
                "E0221",
                &self.cur_file,
                *span,
                format!("named argument `{}:` is only allowed inside a call", name),
            )),
            Expr::Ident(name, span) => {
                let resolved = self.resolve_var_key(name);
                if let Some(v) = self.vars.get(&resolved).cloned() {
                    self.check_visibility(&resolved, *span)?;
                    Ok(v)
                } else {
                    Ok(Value::String(name.clone()))
                }
            }
            Expr::VarRef(path, span) => {
                let raw_key = path.join(".");
                let key = self.resolve_var_key(&raw_key);
                if let Some(v) = self.vars.get(&key).cloned() {
                    self.check_visibility(&key, *span)?;
                    Ok(v)
                } else if path.len() >= 2 {
                    let root_key = self.resolve_var_key(&path[0]);
                    if let Some(root_val) = self.vars.get(&root_key).cloned() {
                        self.check_visibility(&root_key, *span)?;
                        if let Some(val) = traverse_value_fields(root_val, &path[1..]) {
                            return Ok(val);
                        }
                    }
                    Err(Diagnostic::error(
                        "E0203",
                        &self.file,
                        *span,
                        format!("undefined field or variable `@{}`", raw_key),
                    ))
                } else {
                    let mut diag = Diagnostic::error(
                        "E0203",
                        &self.file,
                        *span,
                        format!("undefined variable `@{}`", raw_key),
                    )
                    .with_label("not found in scope");
                    if let Some(closest) =
                        suggest_closest(&raw_key, self.vars.keys().map(String::as_str))
                    {
                        diag = diag.with_hint(format!("did you mean `@{}`?", closest));
                    } else if !self.vars.is_empty() {
                        let available: Vec<String> =
                            self.vars.keys().map(|k| format!("@{}", k)).collect();
                        diag = diag
                            .with_hint(format!("available variables: {}", available.join(", ")));
                    }
                    Err(diag)
                }
            }
            Expr::CliFlag(flag, _) => match flag.as_str() {
                "anonymize" => Ok(Value::Bool(self.ctx.anonymize)),
                "solutions" => Ok(Value::Bool(self.ctx.solutions)),
                "locked" => Ok(Value::Bool(self.ctx.locked)),
                "target" => Ok(Value::String(
                    self.ctx
                        .target_filter
                        .clone()
                        .unwrap_or_else(|| "ams".to_string()),
                )),
                _ => Ok(Value::Bool(false)),
            },
            Expr::MemberAccess(parts, span) => {
                let joined = parts.join(".");
                if let Some(v) = self.vars.get(&joined).cloned() {
                    self.check_visibility(&joined, *span)?;
                    Ok(v)
                } else if parts.len() >= 2 {
                    if let Some(root_val) = self.vars.get(&self.resolve_var_key(&parts[0])).cloned()
                        && let Some(val) = traverse_value_fields(root_val, &parts[1..])
                    {
                        return Ok(val);
                    }
                    let enum_key = parts[..parts.len() - 1].join(".");
                    let resolved_enum = self.resolve_type_key(&enum_key);
                    if let Some(variants) = self.enum_defs.get(&resolved_enum).cloned() {
                        self.check_visibility(&resolved_enum, *span)?;
                        let vname = &parts[parts.len() - 1];
                        let Some(vfields) = variants.get(vname) else {
                            return Err(Diagnostic::error(
                                "E0235",
                                &self.cur_file,
                                *span,
                                format!("enum `{}` has no variant `{}`", enum_key, vname),
                            ));
                        };
                        let callee = format!("{}.{}", enum_key, vname);
                        let bound = self.bind_args("enum variant", &callee, vfields, &[], *span)?;
                        let fields = bound.into_iter().map(|(n, v, _)| (n, v)).collect();
                        let bare_enum = resolved_enum
                            .rsplit('.')
                            .next()
                            .unwrap_or(&enum_key)
                            .to_string();
                        return Ok(Value::Enum {
                            type_name: bare_enum,
                            variant: vname.clone(),
                            fields,
                        });
                    }
                    if parts.len() == 2 && parts[0] == "build" {
                        self.build_var(&parts[1], *span)
                    } else {
                        Ok(Value::String(joined))
                    }
                } else if parts.len() == 2 && parts[0] == "build" {
                    self.build_var(&parts[1], *span)
                } else {
                    Ok(Value::String(joined))
                }
            }
            Expr::Call { name, args, span } => {
                let raw_key = name.join(".");
                if name.len() >= 2 {
                    let enum_key = name[..name.len() - 1].join(".");
                    let resolved_enum = self.resolve_type_key(&enum_key);
                    if let Some(variants) = self.enum_defs.get(&resolved_enum).cloned() {
                        self.check_visibility(&resolved_enum, *span)?;
                        let vname = &name[name.len() - 1];
                        if let Some(vfields) = variants.get(vname).cloned() {
                            let callee = format!("{}.{}", enum_key, vname);
                            let bound =
                                self.bind_args("enum variant", &callee, &vfields, args, *span)?;
                            let fields = bound.into_iter().map(|(n, v, _)| (n, v)).collect();
                            let bare_enum = resolved_enum
                                .rsplit('.')
                                .next()
                                .unwrap_or(&enum_key)
                                .to_string();
                            return Ok(Value::Enum {
                                type_name: bare_enum,
                                variant: vname.clone(),
                                fields,
                            });
                        }
                        // Fall through to associated method lookup if not a variant name
                    }
                }
                if let Some(res) = self.try_eval_method_call(name, args, *span)? {
                    return Ok(res);
                }
                let key = self.resolve_callable_key(&raw_key);
                if self.templates.contains_key(&key) && !self.fns.contains_key(&key) {
                    return self.eval_template_call(&key, args, *span);
                }
                if let Some(kf) = self.kxp_fns.get(&key).cloned() {
                    return self.eval_kxp_call(&kf, args, *span);
                }
                if !self.fns.contains_key(&key)
                    && let Some(res) = self.eval_builtin(&key, args, *span)
                {
                    return res;
                }
                self.eval_fn_call(&key, args, *span)
            }
            Expr::StructInit { name, fields, span } => {
                let raw_key = name.join(".");
                let resolved_key = self.resolve_type_key(&raw_key);
                self.check_visibility(&resolved_key, *span)?;
                let params = self
                    .struct_defs
                    .get(&resolved_key)
                    .cloned()
                    .ok_or_else(|| {
                        Diagnostic::error(
                            "E0230",
                            &self.cur_file,
                            *span,
                            format!("unknown struct `{}`", raw_key),
                        )
                    })?;
                let as_args: Vec<Expr> = fields
                    .iter()
                    .map(|kv| Expr::NamedArg {
                        name: kv.key.clone(),
                        value: Box::new(kv.value.clone()),
                        span: kv.span,
                    })
                    .collect();
                let bound = self.bind_args("struct", &raw_key, &params, &as_args, *span)?;
                let map = bound.into_iter().map(|(n, v, _)| (n, v)).collect();
                let bare_name = resolved_key
                    .rsplit('.')
                    .next()
                    .unwrap_or(&raw_key)
                    .to_string();
                Ok(Value::Struct {
                    type_name: bare_name,
                    fields: map,
                })
            }
            Expr::List(items, _) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval_expr(item)?);
                }
                Ok(Value::List(out))
            }
            Expr::Map(pairs, _) => {
                let mut map = BTreeMap::new();
                for kv in pairs {
                    map.insert(kv.key.clone(), self.eval_expr(&kv.value)?);
                }
                Ok(Value::Map(map))
            }
            Expr::Range {
                start,
                end,
                inclusive,
                span,
            } => {
                let s = self.eval_expr(start)?.as_int().ok_or_else(|| {
                    Diagnostic::error("E0204", &self.file, *span, "range start must be an integer")
                })?;
                let e = self.eval_expr(end)?.as_int().ok_or_else(|| {
                    Diagnostic::error("E0204", &self.file, *span, "range end must be an integer")
                })?;
                let max_range_len = self.ctx.max_range_len;
                let len = (e as i128) - (s as i128) + if *inclusive { 1 } else { 0 };
                if len > max_range_len {
                    return Err(Diagnostic::error(
                        "E0253",
                        &self.cur_file,
                        *span,
                        format!(
                            "range of {} elements exceeds maximum allowed size ({})",
                            len, max_range_len
                        ),
                    ));
                }
                let list = if *inclusive {
                    (s..=e).map(Value::Int).collect()
                } else {
                    (s..e).map(Value::Int).collect()
                };
                Ok(Value::List(list))
            }
            Expr::Binary { op, lhs, rhs, span } => {
                let l = self.eval_expr(lhs)?;
                let r = self.eval_expr(rhs)?;
                if (matches!(l, Value::Quantity(_)) || matches!(r, Value::Quantity(_)))
                    && let (Some(a), Some(b)) = (to_quantity(&l), to_quantity(&r))
                    && let Some(v) = self.eval_quantity_op(*op, &a, &b, *span)?
                {
                    return Ok(v);
                }
                match op {
                    BinaryOp::Add => match (&l, &r) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a + b)),
                        _ => Ok(Value::String(format!("{}{}", l.as_string(), r.as_string()))),
                    },
                    BinaryOp::Sub => match (&l, &r) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a - b)),
                        _ => Err(Diagnostic::error(
                            "E0205",
                            &self.file,
                            *span,
                            "subtraction requires numeric operands",
                        )),
                    },
                    BinaryOp::Mul | BinaryOp::Div | BinaryOp::Pow => match (&l, &r) {
                        (Value::Int(a), Value::Int(b)) => self.eval_int_op(*op, *a, *b, *span),
                        _ => Err(Diagnostic::error(
                            "E0205",
                            &self.cur_file,
                            *span,
                            format!(
                                "`{}` requires numeric operands (int or quantity), found `{}` and `{}`",
                                match op {
                                    BinaryOp::Mul => "*",
                                    BinaryOp::Div => "/",
                                    _ => "^",
                                },
                                typed::value_type_name(&l),
                                typed::value_type_name(&r)
                            ),
                        )),
                    },
                    BinaryOp::Eq => Ok(Value::Bool(l == r)),
                    BinaryOp::Ne => Ok(Value::Bool(l != r)),
                    BinaryOp::Lt => match (l.as_int(), r.as_int()) {
                        (Some(a), Some(b)) => Ok(Value::Bool(a < b)),
                        _ => Ok(Value::Bool(l.as_string() < r.as_string())),
                    },
                    BinaryOp::Gt => match (l.as_int(), r.as_int()) {
                        (Some(a), Some(b)) => Ok(Value::Bool(a > b)),
                        _ => Ok(Value::Bool(l.as_string() > r.as_string())),
                    },
                    BinaryOp::And => Ok(Value::Bool(l.as_bool() && r.as_bool())),
                    BinaryOp::Or => Ok(Value::Bool(l.as_bool() || r.as_bool())),
                }
            }
        }
    }
}

impl Evaluator {
    fn qty_diag(&self, (code, msg, hint): quantity::QtyError, span: Span) -> Diagnostic {
        let mut d = Diagnostic::error(code, &self.cur_file, span, msg);
        if let Some(h) = hint {
            d = d.with_hint(h);
        }
        d
    }

    /// `int * int`, `int / int` (exact → int, otherwise a dimensionless quantity), `int ^ int`.
    fn eval_int_op(&self, op: BinaryOp, a: i64, b: i64, span: Span) -> Result<Value, Diagnostic> {
        Ok(match op {
            BinaryOp::Mul => match a.checked_mul(b) {
                Some(v) => Value::Int(v),
                None => Value::Quantity(Quantity::dimensionless(a as f64 * b as f64)),
            },
            BinaryOp::Div => {
                if b == 0 {
                    return Err(Diagnostic::error(
                        "E0250",
                        &self.cur_file,
                        span,
                        "division by zero",
                    ));
                }
                if a % b == 0 {
                    Value::Int(a / b)
                } else {
                    Value::Quantity(Quantity::dimensionless(a as f64 / b as f64))
                }
            }
            _ => match u32::try_from(b).ok().and_then(|e| a.checked_pow(e)) {
                Some(v) => Value::Int(v),
                None => Value::Quantity(Quantity::dimensionless((a as f64).powf(b as f64))),
            },
        })
    }

    /// Arithmetic and comparisons on quantities; `None` lets the caller fall back (string `+`).
    fn eval_quantity_op(
        &self,
        op: BinaryOp,
        a: &Quantity,
        b: &Quantity,
        span: Span,
    ) -> Result<Option<Value>, Diagnostic> {
        let q = |r: Result<Quantity, quantity::QtyError>| -> Result<Option<Value>, Diagnostic> {
            r.map(|v| Some(Value::Quantity(v)))
                .map_err(|e| self.qty_diag(e, span))
        };
        let cmp = |pred: fn(std::cmp::Ordering) -> bool| -> Result<Option<Value>, Diagnostic> {
            a.compare(b)
                .map(|o| Some(Value::Bool(pred(o))))
                .map_err(|e| self.qty_diag(e, span))
        };
        match op {
            BinaryOp::Add => q(a.add(b, false)),
            BinaryOp::Sub => q(a.add(b, true)),
            BinaryOp::Mul => q(a.mul(b, false)),
            BinaryOp::Div => q(a.mul(b, true)),
            BinaryOp::Pow => {
                if !b.is_dimensionless() {
                    return Err(Diagnostic::error(
                        "E0250",
                        &self.cur_file,
                        span,
                        format!("exponent must be dimensionless, found `{}`", b),
                    ));
                }
                let e = b.si;
                if e.fract() == 0.0 && e.abs() <= 64.0 {
                    Ok(Some(Value::Quantity(a.powi(e as i32))))
                } else if a.is_dimensionless() {
                    Ok(Some(Value::Quantity(Quantity::dimensionless(a.si.powf(e)))))
                } else {
                    Err(Diagnostic::error(
                        "E0250",
                        &self.cur_file,
                        span,
                        format!(
                            "`{}` ^ {}: a dimensional quantity needs an integer exponent",
                            a, e
                        ),
                    ))
                }
            }
            BinaryOp::Eq => cmp(|o| o.is_eq()),
            BinaryOp::Ne => cmp(|o| o.is_ne()),
            BinaryOp::Lt => cmp(|o| o.is_lt()),
            BinaryOp::Gt => cmp(|o| o.is_gt()),
            BinaryOp::And | BinaryOp::Or => Ok(None),
        }
    }

    /// Built-in functions (a user `fn` with the same name takes precedence):
    /// `to(q, "km/h")`, `value(q)` / `value(q, "unit")`, `unit(q)`, `si(q)`.
    fn eval_plot_builtin(&mut self, args: &[Expr], span: Span) -> Result<Value, Diagnostic> {
        let mut named: BTreeMap<String, Value> = BTreeMap::new();
        let mut positional: Vec<Value> = Vec::new();
        for a in args {
            match a {
                Expr::NamedArg { name, value, .. } => {
                    named.insert(name.clone(), self.eval_expr(value)?);
                }
                other => {
                    positional.push(self.eval_expr(other)?);
                }
            }
        }
        let get_arg = |key: &str, pos: usize| -> Option<Value> {
            named
                .get(key)
                .cloned()
                .or_else(|| positional.get(pos).cloned())
        };

        let kind_str = get_arg("kind", 0)
            .map(|v| v.as_string())
            .unwrap_or_else(|| "line".to_string());
        let kind = match kind_str.trim().to_ascii_lowercase().as_str() {
            "line" | "lines" => hir::PlotKindIr::Line,
            "scatter" | "points" => hir::PlotKindIr::Scatter,
            "bar" | "bars" | "histogram" => hir::PlotKindIr::Bar,
            other => {
                return Err(Diagnostic::error(
                    "E0252",
                    &self.cur_file,
                    span,
                    format!(
                        "unknown plot kind `{}` (expected `line`, `scatter`, or `bar`)",
                        other
                    ),
                ));
            }
        };

        let data_val = get_arg("data", 1).ok_or_else(|| {
            Diagnostic::error(
                "E0252",
                &self.cur_file,
                span,
                "`plot(...)` requires a `data` argument (list of `[x, y]` pairs or CSV file path)",
            )
        })?;

        let x_col = get_arg("x_col", 5)
            .and_then(|v| match v {
                Value::Int(i) if i >= 0 => Some(i as usize),
                _ => None,
            })
            .unwrap_or(0);
        let y_col = get_arg("y_col", 6)
            .and_then(|v| match v {
                Value::Int(i) if i >= 0 => Some(i as usize),
                _ => None,
            })
            .unwrap_or(1);

        let mut x_unit: Option<String> = None;
        let mut y_unit: Option<String> = None;
        let points = match data_val {
            Value::List(rows) => {
                let mut pts = Vec::with_capacity(rows.len());
                for (idx, row) in rows.into_iter().enumerate() {
                    let extract_num = |v: &Value, unit_out: &mut Option<String>| -> Option<f64> {
                        match v {
                            Value::Int(i) => Some(*i as f64),
                            Value::Quantity(q) => {
                                if unit_out.is_none() && q.dim != [0; 7] {
                                    let q_str = q.to_string();
                                    if let Some(u) = q_str.split_whitespace().nth(1) {
                                        *unit_out = Some(u.to_string());
                                    }
                                }
                                Some(q.value())
                            }
                            Value::String(s) => s.trim().parse::<f64>().ok(),
                            _ => None,
                        }
                    };
                    match row {
                        Value::List(pair) if pair.len() >= 2 => {
                            let xv = extract_num(&pair[0], &mut x_unit).ok_or_else(|| {
                                Diagnostic::error(
                                    "E0252",
                                    &self.cur_file,
                                    span,
                                    "plot point x-coordinate must be numeric or quantity",
                                )
                            })?;
                            let yv = extract_num(&pair[1], &mut y_unit).ok_or_else(|| {
                                Diagnostic::error(
                                    "E0252",
                                    &self.cur_file,
                                    span,
                                    "plot point y-coordinate must be numeric or quantity",
                                )
                            })?;
                            pts.push((xv, yv));
                        }
                        other => {
                            let yv = extract_num(&other, &mut y_unit).ok_or_else(|| {
                                Diagnostic::error(
                                    "E0252",
                                    &self.cur_file,
                                    span,
                                    "plot `data` list elements must be `[x, y]` pairs or numbers",
                                )
                            })?;
                            pts.push((idx as f64, yv));
                        }
                    }
                }
                pts
            }
            Value::String(csv_path) => {
                let resolved = klx_syntax::resolve_contained_path(&self.cur_dir, &csv_path)
                    .map_err(|e| {
                        Diagnostic::error(
                            "E0201",
                            &self.cur_file,
                            span,
                            format!("plot CSV `{}` rejected path: {}", csv_path, e),
                        )
                    })?;
                let text = fs::read_to_string(&resolved).map_err(|e| {
                    Diagnostic::error(
                        "E0201",
                        &self.cur_file,
                        span,
                        format!("failed to read plot CSV `{}`: {}", csv_path, e),
                    )
                })?;
                let mut pts = Vec::new();
                for (line_idx, raw_line) in text.lines().enumerate() {
                    let line = raw_line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let cols: Vec<&str> = line.split(',').map(str::trim).collect();
                    let (Some(xs), Some(ys)) = (cols.get(x_col), cols.get(y_col)) else {
                        return Err(Diagnostic::error(
                            "E0252",
                            &self.cur_file,
                            span,
                            format!(
                                "CSV line {} missing requested columns ({}, {})",
                                line_idx + 1,
                                x_col,
                                y_col
                            ),
                        ));
                    };
                    match (xs.parse::<f64>(), ys.parse::<f64>()) {
                        (Ok(x), Ok(y)) if x.is_finite() && y.is_finite() => pts.push((x, y)),
                        _ if line_idx == 0 => continue,
                        _ => {
                            return Err(Diagnostic::error(
                                "E0252",
                                &self.cur_file,
                                span,
                                format!(
                                    "CSV line {} has non-numeric value (`{}`, `{}`)",
                                    line_idx + 1,
                                    xs,
                                    ys
                                ),
                            ));
                        }
                    }
                }
                pts
            }
            _ => {
                return Err(Diagnostic::error(
                    "E0252",
                    &self.cur_file,
                    span,
                    "`plot(...)` `data` must be a list of `[x, y]` pairs or a CSV file path",
                ));
            }
        };

        let title = get_arg("title", 2)
            .map(|v| v.as_string())
            .unwrap_or_default();
        let mut x_label = get_arg("x_label", 3)
            .map(|v| v.as_string())
            .unwrap_or_else(|| "x".to_string());
        let mut y_label = get_arg("y_label", 4)
            .map(|v| v.as_string())
            .unwrap_or_else(|| "y".to_string());
        if let Some(u) = x_unit
            && !x_label.contains('[')
        {
            x_label = format!("{} [{}]", x_label, u);
        }
        if let Some(u) = y_unit
            && !y_label.contains('[')
        {
            y_label = format!("{} [{}]", y_label, u);
        }
        let grid = get_arg("grid", 7).map(|v| v.as_bool()).unwrap_or(true);
        let series_label = get_arg("label", 8)
            .map(|v| v.as_string())
            .unwrap_or_else(|| y_label.clone());

        let id = format!("plot_{}", self.plan.plots.len() + 1);
        self.plan.plots.insert(
            id.clone(),
            hir::PlotIr {
                id: id.clone(),
                kind,
                title,
                x_label,
                y_label,
                series: vec![hir::PlotSeriesIr {
                    label: series_label,
                    points,
                }],
                grid,
            },
        );
        Ok(Value::Tex(format!("\\klxplot{{{}}}", id)))
    }

    fn eval_builtin(
        &mut self,
        key: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Result<Value, Diagnostic>> {
        if key == "plot" {
            return Some(self.eval_plot_builtin(args, span));
        }
        if !matches!(key, "to" | "value" | "unit" | "si") {
            return None;
        }
        Some((|| {
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                vals.push(self.eval_expr(a)?);
            }
            let usage = || {
                Diagnostic::error(
                    "E0252",
                    &self.cur_file,
                    span,
                    format!("invalid arguments to built-in `{}`", key),
                )
                .with_hint(match key {
                    "to" => "usage: `to(quantity, \"km/h\")`",
                    "value" => "usage: `value(quantity)` or `value(quantity, \"km/h\")`",
                    "unit" => "usage: `unit(quantity)`",
                    _ => "usage: `si(quantity)` → `\\SI{5}{m/s}`",
                })
            };
            let qty = vals.first().and_then(to_quantity).ok_or_else(usage)?;
            let target = match vals.get(1) {
                Some(Value::String(u)) => Some(u.clone()),
                Some(_) => return Err(usage()),
                None => None,
            };
            let converted = match &target {
                Some(u) => qty.to_unit(u).map_err(|e| self.qty_diag(e, span))?,
                None => qty.clone(),
            };
            Ok(match (key, vals.len()) {
                ("to", 2) => Value::Quantity(converted),
                ("value", 1 | 2) => Value::Quantity(Quantity::dimensionless(converted.value())),
                ("unit", 1) => Value::String(converted.unit.clone()),
                ("si", 1 | 2) => Value::Tex(converted.to_siunitx()),
                _ => return Err(usage()),
            })
        })())
    }
}

/// Ints act as dimensionless quantities in quantity arithmetic.
fn to_quantity(v: &Value) -> Option<Quantity> {
    match v {
        Value::Quantity(q) => Some(q.clone()),
        Value::Int(i) => Some(Quantity::dimensionless(*i as f64)),
        _ => None,
    }
}

pub const BUILD_VARS: &[&str] = &[
    "year",
    "month",
    "day",
    "date",
    "timestamp",
    "target",
    "anonymize",
    "solutions",
    "kollyx_version",
];

/// Build time for `build.*`: `SOURCE_DATE_EPOCH` (reproducible builds) or the system clock.
fn build_epoch_now() -> i64 {
    if let Some(e) = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse().ok())
    {
        return e;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Proleptic Gregorian (year, month, day) in UTC for Unix seconds (H. Hinnant's algorithm).
pub fn civil_from_unix(secs: i64) -> (i64, u32, u32) {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// `name(a: int, b: list<cite>?, c = 1)` — signature shown in generated docs.
fn signature(name: &str, params: &[klx_syntax::Param]) -> String {
    let ps: Vec<String> = params
        .iter()
        .map(|p| match &p.ty {
            Some(t) => format!("{}: {}", p.name, t),
            None => p.name.clone(),
        })
        .collect();
    format!("{}({})", name, ps.join(", "))
}

pub fn evaluate_file(path: &Path, ctx: EvalContext) -> Result<BuildPlan, Diagnostic> {
    let file_str = path.to_string_lossy().to_string();
    let src = fs::read_to_string(path).map_err(|e| {
        Diagnostic::error(
            "E0200",
            &file_str,
            Span::new(0, 0),
            format!("unable to read '{}': {}", path.display(), e),
        )
    })?;
    let program = parse_str(&src, &file_str)?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    Evaluator::new(ctx, base_dir, file_str).eval_program(&program)
}

/// `true` for module specifiers that name an installed package (`core-math`, `core-math/vectors`,
/// `core-math@0.2.1/vectors`) rather than a file path (`./shared/macros.klx`).
fn is_bare_package_specifier(spec: &str) -> bool {
    !spec.is_empty()
        && !spec.starts_with('.')
        && !spec.starts_with('/')
        && !spec.contains('\\')
        && !spec.contains("://")
        && !spec.starts_with("std:")
        && !spec.starts_with("pkg:")
        && !spec.starts_with("kpm:")
        && !spec.ends_with(".klx")
        && !spec.ends_with(".tex")
}

/// Version recorded for `name` in `<base_dir>/vellyum.lock`, if any.
fn locked_package_version(base_dir: &Path, name: &str) -> Option<String> {
    let raw = fs::read_to_string(base_dir.join("vellyum.lock")).ok()?;
    let mut cur_name = String::new();
    for line in raw.lines() {
        let t = line.trim();
        if t == "[[package]]" {
            cur_name.clear();
        } else if let Some(v) = lock_str_value(t, "name") {
            cur_name = v;
        } else if let Some(v) = lock_str_value(t, "version")
            && cur_name == name
        {
            return Some(v);
        }
    }
    None
}

fn lock_str_value(line: &str, key: &str) -> Option<String> {
    let rest = line
        .strip_prefix(key)?
        .trim_start()
        .strip_prefix('=')?
        .trim();
    rest.strip_prefix('"')?
        .strip_suffix('"')
        .map(str::to_string)
}

fn version_sort_key(v: &str) -> Vec<u64> {
    v.split(['.', '-', '+'])
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

/// Resolves `name[@ver][/module]` to a `.klx` file inside `.kollyx/packages/`.
///
/// Version choice: explicit `@ver`, else the version pinned in `vellyum.lock`, else the highest
/// installed. Module choice: none → `kollyx.klx`; `sub` → `sub.klx`, `sub/mod.klx` or `sub/kollyx.klx`.
fn resolve_installed_pkg_entry(base_dir: &Path, spec: &str) -> Option<PathBuf> {
    let spec = spec.trim();
    let (head, sub) = if let Some(after_at) = spec.strip_prefix('@') {
        let scope_slash = after_at.find('/')?;
        let pkg_start = 1 + scope_slash + 1;
        match spec[pkg_start..].find('/') {
            Some(rel_slash) => (
                &spec[..pkg_start + rel_slash],
                Some(spec[pkg_start + rel_slash + 1..].trim_matches('/')).filter(|s| !s.is_empty()),
            ),
            None => (spec, None),
        }
    } else {
        match spec.split_once('/') {
            Some((h, s)) => (h, Some(s.trim_matches('/')).filter(|s| !s.is_empty())),
            None => (spec, None),
        }
    };
    let (pkg_name, req_ver) = if let Some(after_at) = head.strip_prefix('@') {
        if let Some(slash_pos) = after_at.find('/') {
            let after_slash = &after_at[slash_pos + 1..];
            let sep_rel = match (after_slash.find(':'), after_slash.find('@')) {
                (Some(c), Some(a)) => Some(c.min(a)),
                (Some(c), None) => Some(c),
                (None, Some(a)) => Some(a),
                (None, None) => None,
            };
            if let Some(ver_rel) = sep_rel {
                let split_idx = 1 + slash_pos + 1 + ver_rel;
                (head[..split_idx].trim(), Some(head[split_idx + 1..].trim()))
            } else {
                (head.trim(), None)
            }
        } else {
            (head.trim(), None)
        }
    } else {
        let sep = match (head.find(':'), head.find('@')) {
            (Some(c), Some(a)) => Some(c.min(a)),
            (Some(c), None) => Some(c),
            (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        match sep {
            Some(idx) => (head[..idx].trim(), Some(head[idx + 1..].trim())),
            None => (head.trim(), None),
        }
    };
    if pkg_name.is_empty() || pkg_name.contains("..") {
        return None;
    }
    if sub.is_some_and(|s| s.contains("..") || s.contains('\\') || s.contains(':')) {
        return None;
    }
    let mut pkg_root = base_dir.join(".kollyx").join("packages");
    for seg in pkg_name.split('/') {
        pkg_root.push(seg);
    }
    if !pkg_root.exists() {
        return None;
    }
    let entry_in = |dir: &Path| -> Option<PathBuf> {
        match sub {
            None => Some(dir.join("kollyx.klx")).filter(|p| p.exists()),
            Some(s) => [
                dir.join(format!("{}.klx", s)),
                dir.join(s).join("mod.klx"),
                dir.join(s).join("kollyx.klx"),
            ]
            .into_iter()
            .find(|p| p.exists()),
        }
    };
    if let Some(ver) = req_ver {
        if !ver.contains("..")
            && let Some(found) = entry_in(&pkg_root.join(ver))
        {
            return Some(found);
        }
    } else if let Some(locked) = locked_package_version(base_dir, pkg_name)
        && let Some(found) = entry_in(&pkg_root.join(locked))
    {
        return Some(found);
    }
    let mut versions: Vec<PathBuf> = fs::read_dir(&pkg_root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && entry_in(p).is_some())
        .collect();
    versions
        .sort_by_key(|p| version_sort_key(p.file_name().and_then(|n| n.to_str()).unwrap_or("")));
    versions.pop().and_then(|v| entry_in(&v))
}

fn parse_inline_formal_binding(
    raw: &str,
    default_prover: ProverKind,
) -> (String, FormalStatus, ProverKind) {
    let mut s = raw.trim().to_string();
    let mut prover = default_prover;
    let mut status = FormalStatus::Verified;

    // Optional prover prefix e.g. "coq:AdicFlatness.stalk_flat" or "isabelle:Adic_Vanishing.thm"
    for (prefix, pkind) in [
        ("kollyx:", ProverKind::Kollyx),
        ("lean4:", ProverKind::Lean4),
        ("lean:", ProverKind::Lean4),
        ("coq:", ProverKind::CoqRocq),
        ("rocq:", ProverKind::CoqRocq),
        ("isabelle:", ProverKind::IsabelleHol),
        ("hol:", ProverKind::IsabelleHol),
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            prover = pkind;
            s = rest.trim().to_string();
            break;
        }
    }

    // Optional trailing status tag e.g. "Decl [sorry]" / "Decl [Admitted]" / "Decl [axiom]"
    if let Some(open_b) = s.rfind('[')
        && s.ends_with(']')
        && open_b > 0
    {
        let tag = &s[open_b + 1..s.len() - 1];
        status = FormalStatus::parse(tag);
        s = s[..open_b].trim().to_string();
    }

    (s, status, prover)
}

fn read_bounded_pipe<R: std::io::Read + Send + 'static>(
    mut reader: R,
    max_bytes: usize,
) -> std::thread::JoinHandle<Result<(Vec<u8>, bool), std::io::Error>> {
    std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        let limit = max_bytes.saturating_add(1) as u64;
        (&mut reader).take(limit).read_to_end(&mut buf)?;
        let exceeded = buf.len() > max_bytes;
        if exceeded {
            buf.truncate(max_bytes);
        }
        Ok((buf, exceeded))
    })
}

fn run_compute_command(
    base_dir: &Path,
    cmd_str: &str,
    inputs: &[(String, Vec<u8>)],
    ctx: &EvalContext,
    file: &str,
    span: Span,
) -> Result<String, Diagnostic> {
    if ctx.compute_isolation == ComputeIsolation::Disabled {
        return Err(Diagnostic::error(
            "E0507",
            file,
            span,
            "external `compute.run` commands are disabled",
        ));
    }

    let strict_dir = if ctx.compute_isolation == ComputeIsolation::Strict {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("klx-compute-{}-{}", std::process::id(), nanos));
        fs::create_dir_all(&dir).map_err(|e| {
            Diagnostic::error(
                "E0507",
                file,
                span,
                format!("failed to create isolated `compute` workspace: {}", e),
            )
        })?;
        for (rel_path, bytes) in inputs {
            if let Ok(dest) = klx_syntax::resolve_contained_write_path(&dir, rel_path) {
                if let Some(parent) = dest.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(&dest, bytes);
            }
        }
        Some(dir)
    } else {
        None
    };

    let work_dir = strict_dir.as_deref().unwrap_or(base_dir);
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", cmd_str]);
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", cmd_str]);
        c
    };
    cmd.current_dir(work_dir);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());
    cmd.env_clear();

    let base_vars: &[&str] = if ctx.compute_isolation == ComputeIsolation::Strict {
        &["PATH", "SystemRoot", "SYSTEMROOT", "TEMP", "TMP"]
    } else {
        &["PATH", "SystemRoot", "SYSTEMROOT", "TEMP", "TMP", "HOME"]
    };
    for var in base_vars {
        if let Ok(val) = std::env::var(var) {
            cmd.env(var, val);
        }
    }
    for var in &ctx.compute_allow_env {
        if let Ok(val) = std::env::var(var) {
            cmd.env(var, val);
        }
    }
    cmd.env("LC_ALL", "C");
    cmd.env("LANG", "C");
    cmd.env("TZ", "UTC");
    cmd.env("SOURCE_DATE_EPOCH", "0");
    cmd.env("PYTHONHASHSEED", "0");
    cmd.env("KOLLYX_COMPUTE", "1");
    if let Some((first, _)) = inputs.first() {
        cmd.env("KOLLYX_INPUT", first);
    }
    let joined: Vec<&str> = inputs.iter().map(|(p, _)| p.as_str()).collect();
    cmd.env("KOLLYX_INPUTS", joined.join(";"));

    let mut child = cmd.spawn().map_err(|e| {
        if let Some(ref dir) = strict_dir {
            let _ = fs::remove_dir_all(dir);
        }
        Diagnostic::error(
            "E0507",
            file,
            span,
            format!("failed to execute `compute` command `{}`: {}", cmd_str, e),
        )
    })?;

    let max_bytes = ctx.compute_max_output_bytes;
    let out_handle = child.stdout.take().map(|r| read_bounded_pipe(r, max_bytes));
    let err_handle = child.stderr.take().map(|r| read_bounded_pipe(r, max_bytes));

    let started = std::time::Instant::now();
    let timeout = if ctx.compute_timeout_ms > 0 {
        Some(std::time::Duration::from_millis(ctx.compute_timeout_ms))
    } else {
        None
    };

    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if let Some(limit) = timeout
                    && started.elapsed() >= limit
                {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(ref dir) = strict_dir {
                        let _ = fs::remove_dir_all(dir);
                    }
                    return Err(Diagnostic::error(
                        "E0507",
                        file,
                        span,
                        format!(
                            "`compute` command `{}` timed out after {} ms",
                            cmd_str, ctx.compute_timeout_ms
                        ),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                if let Some(ref dir) = strict_dir {
                    let _ = fs::remove_dir_all(dir);
                }
                return Err(Diagnostic::error(
                    "E0507",
                    file,
                    span,
                    format!("failed waiting for `compute` command `{}`: {}", cmd_str, e),
                ));
            }
        }
    };

    if let Some(ref dir) = strict_dir {
        let _ = fs::remove_dir_all(dir);
    }

    let (stdout_bytes, out_exceeded) = out_handle
        .and_then(|h| h.join().ok())
        .transpose()
        .map_err(|e| {
            Diagnostic::error(
                "E0507",
                file,
                span,
                format!("failed reading `compute` stdout: {}", e),
            )
        })?
        .unwrap_or_default();
    let (stderr_bytes, err_exceeded) = err_handle
        .and_then(|h| h.join().ok())
        .transpose()
        .map_err(|e| {
            Diagnostic::error(
                "E0507",
                file,
                span,
                format!("failed reading `compute` stderr: {}", e),
            )
        })?
        .unwrap_or_default();

    if out_exceeded
        || err_exceeded
        || stdout_bytes.len().saturating_add(stderr_bytes.len()) > max_bytes
    {
        return Err(Diagnostic::error(
            "E0507",
            file,
            span,
            format!(
                "`compute` command `{}` output exceeded memory limit ({} bytes)",
                cmd_str, max_bytes
            ),
        ));
    }

    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr_bytes);
        return Err(Diagnostic::error(
            "E0507",
            file,
            span,
            format!(
                "`compute` command `{}` exited with {}: {}",
                cmd_str,
                status,
                stderr.trim()
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&stdout_bytes).to_string())
}

fn parse_delimited_rows(raw: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    let Some(header_line) = lines.next() else {
        return (Vec::new(), Vec::new());
    };
    let delim = if header_line.contains('\t') && !header_line.contains(',') {
        '\t'
    } else {
        ','
    };
    let split_row = |line: &str| -> Vec<String> {
        line.split(delim)
            .map(|c| c.trim().trim_matches('"').to_string())
            .collect()
    };
    let headers = split_row(header_line);
    let rows = lines.map(split_row).collect();
    (headers, rows)
}

fn escape_tex_cell(s: &str) -> String {
    s.replace('\\', "\\textbackslash{}")
        .replace('&', "\\&")
        .replace('%', "\\%")
        .replace('$', "\\$")
        .replace('#', "\\#")
        .replace('_', "\\_")
}

fn render_compute_table(
    headers: &[String],
    rows: &[Vec<String>],
    columns: &[String],
    caption: Option<&str>,
    label: Option<&str>,
) -> String {
    let col_indices: Vec<usize> = if columns.is_empty() {
        (0..headers.len()).collect()
    } else {
        columns
            .iter()
            .filter_map(|name| headers.iter().position(|h| h == name))
            .collect()
    };
    let col_spec = "l".repeat(col_indices.len().max(1));
    let mut out = String::from("\\begin{table}[htbp]\n\\centering\n");
    out.push_str(&format!("\\begin{{tabular}}{{{}}}\n\\hline\n", col_spec));
    let hdr_cells: Vec<String> = col_indices
        .iter()
        .filter_map(|&i| headers.get(i).map(|h| escape_tex_cell(h)))
        .collect();
    out.push_str(&hdr_cells.join(" & "));
    out.push_str(" \\\\\n\\hline\n");
    for row in rows {
        let cells: Vec<String> = col_indices
            .iter()
            .map(|&i| row.get(i).map(|c| escape_tex_cell(c)).unwrap_or_default())
            .collect();
        out.push_str(&cells.join(" & "));
        out.push_str(" \\\\\n");
    }
    out.push_str("\\hline\n\\end{tabular}\n");
    if let Some(cap) = caption {
        out.push_str(&format!("\\caption{{{}}}\n", escape_tex_cell(cap)));
    }
    if let Some(lbl) = label {
        out.push_str(&format!("\\label{{{}}}\n", lbl));
    }
    out.push_str("\\end{table}\n");
    out
}

fn render_compute_chart(
    headers: &[String],
    rows: &[Vec<String>],
    x_col: Option<&str>,
    y_col: Option<&str>,
    kind: &str,
    caption: Option<&str>,
    label: Option<&str>,
) -> String {
    let xi = x_col
        .and_then(|name| headers.iter().position(|h| h == name))
        .unwrap_or(0);
    let yi = y_col
        .and_then(|name| headers.iter().position(|h| h == name))
        .unwrap_or(1);
    let xlabel = headers
        .get(xi)
        .map(|s| escape_tex_cell(s))
        .unwrap_or_default();
    let ylabel = headers
        .get(yi)
        .map(|s| escape_tex_cell(s))
        .unwrap_or_default();
    let plot_opts = if kind == "bar" { "ybar" } else { "mark=*" };

    let mut coords = Vec::new();
    for row in rows {
        if let (Some(xv), Some(yv)) = (row.get(xi), row.get(yi)) {
            coords.push(format!("({}, {})", xv, yv));
        }
    }
    let mut out = String::from("\\begin{figure}[htbp]\n\\centering\n\\begin{tikzpicture}\n");
    out.push_str(&format!(
        "\\begin{{axis}}[xlabel={{{}}}, ylabel={{{}}}, {}]\n",
        xlabel, ylabel, plot_opts
    ));
    out.push_str(&format!(
        "\\addplot coordinates {{ {} }};\n",
        coords.join(" ")
    ));
    out.push_str("\\end{axis}\n\\end{tikzpicture}\n");
    if let Some(cap) = caption {
        out.push_str(&format!("\\caption{{{}}}\n", escape_tex_cell(cap)));
    }
    if let Some(lbl) = label {
        out.push_str(&format!("\\label{{{}}}\n", lbl));
    }
    out.push_str("\\end{figure}\n");
    out
}

fn kxp_math_to_tex(expr: &str) -> String {
    expr.replace("∀", "\\forall ")
        .replace("∃", "\\exists ")
        .replace("→", "\\to ")
        .replace("↔", "\\leftrightarrow ")
        .replace("∧", "\\land ")
        .replace("∨", "\\lor ")
        .replace("¬", "\\neg ")
        .replace("≤", "\\le ")
        .replace("≥", "\\ge ")
        .replace("≠", "\\neq ")
        .replace("×", "\\times ")
        .replace("ℕ", "\\mathbb{N}")
        .replace("ℤ", "\\mathbb{Z}")
        .replace("𝔹", "\\mathbb{B}")
}

fn format_kxp_decl_tex(decl: &klx_proof::Checked, ty_text: Option<&str>) -> String {
    let env = match decl.kind {
        klx_proof::DeclKind::Theorem => "theorem",
        klx_proof::DeclKind::Axiom => "axiom",
        klx_proof::DeclKind::Def => "definition",
        klx_proof::DeclKind::Inductive | klx_proof::DeclKind::Primitive => "definition",
    };
    let name = escape_tex_cell(&decl.name);
    let body = match ty_text {
        Some(ty) => format!("${}$", kxp_math_to_tex(ty)),
        None => format!("\\texttt{{{}}}", name),
    };
    let axioms_note = if decl.axioms.is_empty() {
        String::new()
    } else {
        let list = decl
            .axioms
            .iter()
            .map(|a| escape_tex_cell(a))
            .collect::<Vec<_>>()
            .join(", ");
        format!("\\quad \\text{{(axioms: {})}}", list)
    };
    format!("\\begin{{{env}}}[{name}]\n{body}{axioms_note}\n\\end{{{env}}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_loops_conditionals_and_flags() {
        let src = r#"
            @authors = ["A. Grothendieck", "P. Deligne"];
            @journals = [ams, arxiv];

            paper main {
                title: "Etale Cohomology";
                if cli.anonymize {
                    authors: ["Anonymous"];
                } else {
                    authors: @authors;
                }
                for preset in @journals {
                    variant preset {
                        journal: preset;
                        out_dir: "dist/" + preset;
                    }
                }
            }

            for v in 1..=2 {
                exam test_v {
                    seed: 1000 + v;
                    include_solutions: cli.solutions;
                }
            }
        "#;
        let prog = parse_str(src, "eval_test.klx").unwrap();
        let ctx = EvalContext {
            anonymize: true,
            solutions: true,
            ..Default::default()
        };
        let plan = Evaluator::new(ctx, ".", "eval_test.klx")
            .eval_program(&prog)
            .unwrap();
        assert_eq!(plan.targets.len(), 3);
        if let TargetIr::Paper(p) = &plan.targets[0] {
            assert_eq!(p.authors, vec!["Anonymous".to_string()]);
            assert_eq!(p.variants.len(), 2);
            assert_eq!(p.variants[0].out_dir, "dist/ams");
            assert_eq!(p.variants[1].out_dir, "dist/arxiv");
        } else {
            panic!("expected Paper target");
        }
    }

    #[test]
    fn evaluates_dsl_functions_and_macros() {
        let src = r#"
            fn make_title(topic, part) {
                return topic + " — Part " + part;
            }

            macro make_paper(target_name, part_num, topic) {
                paper target_name {
                    title: make_title(topic, part_num);
                    journal: "ams";
                }
            }

            make_paper("paper_a", 1, "Commutative Algebra");
            make_paper("paper_b", 2, "Adic Geometry");
        "#;
        let prog = parse_str(src, "fn_macro_test.klx").unwrap();
        let plan = Evaluator::new(EvalContext::default(), ".", "fn_macro_test.klx")
            .eval_program(&prog)
            .unwrap();
        assert_eq!(plan.targets.len(), 2);
        match (&plan.targets[0], &plan.targets[1]) {
            (TargetIr::Paper(a), TargetIr::Paper(b)) => {
                assert_eq!(a.name, "paper_a");
                assert_eq!(a.title, "Commutative Algebra — Part 1");
                assert_eq!(b.name, "paper_b");
                assert_eq!(b.title, "Adic Geometry — Part 2");
            }
            _ => panic!("expected two Paper targets"),
        }
    }

    const THM_TEMPLATE: &str = r#"
        sources refs {
            scholze12 = arxiv:1111.4914v1 !pin;
            hartshorne77 = isbn:978-0387902449 !pin;
        }

        /// Theorem + proof + references, checked at compile time.
        template theorem_block(
            label: label,
            title: string,
            statement: tex,
            proof: tex,
            refs: list<cite> = [],
            remark: tex?
        ) ```tex
        \begin{theorem}[{{title}}]\label{{{label}}}
        {{statement}}
        \end{theorem}
        \begin{proof}
        {{proof}}{{#if refs}} See \cite{{{refs}}}.{{/if}}
        \end{proof}
        {{#if remark}}\begin{remark}{{remark}}\end{remark}{{/if}}
        ```
    "#;

    fn eval_src(src: &str) -> Result<BuildPlan, Diagnostic> {
        let prog = parse_str(src, "typed.klx")?;
        Evaluator::new(EvalContext::default(), ".", "typed.klx").eval_program(&prog)
    }

    fn eval_err(extra: &str) -> Diagnostic {
        eval_src(&format!("{}\n{}", THM_TEMPLATE, extra))
            .expect_err("expected a compile-time error")
    }

    #[test]
    fn expands_typed_template_into_fragment() {
        let src = format!(
            "{}\n{}",
            THM_TEMPLATE,
            r#"
            @main_thm = theorem_block(
                label: "thm:etale-descent",
                title: "Étale descent & gluing",
                statement: ```tex
                    $H^i_{\mathrm{et}}(X, \mathcal{F}) \cong H^i(\mathcal{C}, \mathcal{F})$
                ```,
                proof: "Use the spectral sequence.",
                refs: [scholze12, hartshorne77],
            );
            "#
        );
        let plan = eval_src(&src).unwrap();
        let frag = &plan.fragments["main_thm"].tex;
        assert!(
            frag.contains(r"\begin{theorem}[Étale descent \& gluing]\label{thm:etale-descent}")
        );
        assert!(frag.contains(r"\cite{scholze12,hartshorne77}"));
        assert!(frag.contains(r"\mathcal{F})$"));
        assert!(
            !frag.contains("remark"),
            "optional `remark` omitted → `#if` branch skipped"
        );
    }

    #[test]
    fn rejects_mistyped_and_malformed_arguments() {
        let d = eval_err(
            r#"@t = theorem_block(label: "Main theorem", title: "T", statement: "x", proof: "y");"#,
        );
        assert_eq!(d.code, "E0220");
        assert!(d.label.unwrap().contains("not a valid label"));

        let d = eval_err(
            r#"@t = theorem_block(label: "thm:a", title: 3, statement: "x", proof: "y");"#,
        );
        assert_eq!(d.code, "E0220");
        assert!(d.message.contains("expected `string`"));

        let d = eval_err(
            r#"@t = theorem_block(label: "thm:a", title: "T", statement: "\frac{a}{b", proof: "y");"#,
        );
        assert_eq!(d.code, "E0220");
        assert!(d.label.unwrap().contains("unclosed"));
    }

    #[test]
    fn reports_bad_names_missing_args_and_unknown_citations() {
        let d = eval_err(
            r#"@t = theorem_block(label: "thm:a", titel: "T", statement: "x", proof: "y");"#,
        );
        assert_eq!(d.code, "E0222");
        assert_eq!(d.hint.as_deref(), Some("did you mean `title`?"));

        let d = eval_err(r#"@t = theorem_block(label: "thm:a", title: "T");"#);
        assert_eq!(d.code, "E0224");
        assert!(d.message.contains("`statement: tex`") && d.message.contains("`proof: tex`"));

        let d = eval_err(
            r#"@t = theorem_block(label: "thm:a", title: "T", statement: "x", proof: "y", refs: [scholz12]);"#,
        );
        assert_eq!(d.code, "E0225");
        assert_eq!(d.hint.as_deref(), Some("did you mean `scholze12`?"));

        let d = eval_err(
            r#"@a = theorem_block(label: "thm:a", title: "T", statement: "x", proof: "y");
               @b = theorem_block(label: "thm:a", title: "U", statement: "x", proof: "y");"#,
        );
        assert_eq!(d.code, "E0226");
    }

    #[test]
    fn checks_calls_in_branches_that_never_run() {
        let d = eval_err(r#"if false { @t = theorem_block("thm:a", "T", "x", 42); }"#);
        assert_eq!(
            d.code, "E0220",
            "static pass must catch the literal `42` passed as `proof: tex`"
        );
    }

    #[test]
    fn validates_template_declarations() {
        let d = eval_src("template t(label: label) ```tex\n\\label{{{lable}}}\n```").unwrap_err();
        assert_eq!(d.code, "E0233");
        assert_eq!(d.hint.as_deref(), Some("did you mean `label`?"));

        let d = eval_src("template t(x: strng) ```tex\n{{x}}\n```").unwrap_err();
        assert_eq!(d.code, "E0230");

        let d = eval_src("template t(x: tex) ```tex\n\\begin{proof}{{x}}\n```").unwrap_err();
        assert_eq!(d.code, "E0234");

        let d = eval_src("template t(x: string) ```tex\n{{#each x as y}}{{y}}{{/each}}\n```")
            .unwrap_err();
        assert_eq!(d.code, "E0233");

        let d = eval_src("template t(x: tex) ```tex\n{{x}}\n```\nt(\"a\");").unwrap_err();
        assert_eq!(d.code, "E0227");
    }

    #[test]
    fn typed_macro_params_with_defaults_and_named_args() {
        let src = r#"
            macro make_paper(name: string, part: int, journal: string = "ams", draft: bool?) {
                paper name {
                    title: "Part " + part;
                    journal: journal;
                }
            }
            make_paper("p1", 1);
            make_paper(part: 2, name: "p2", journal: "ieee");
        "#;
        let plan = eval_src(src).unwrap();
        assert_eq!(plan.targets.len(), 2);

        let d = eval_src(&format!("{}\nmake_paper(\"p3\", \"two\");", src)).unwrap_err();
        assert_eq!(d.code, "E0220");
        let d = eval_src(&format!("{}\nmake_paper(name: \"p3\", 3);", src)).unwrap_err();
        assert_eq!(d.code, "E0221");
    }

    /// 2026-11-30T12:00:00Z
    const EPOCH_2026_11_30: i64 = 1_796_040_000;

    fn eval_with(src: &str, defines: &[(&str, &str)]) -> Result<BuildPlan, Diagnostic> {
        let prog = parse_str(src, "consts.klx")?;
        let ctx = EvalContext {
            defines: defines
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            build_epoch: Some(EPOCH_2026_11_30),
            ..Default::default()
        };
        Evaluator::new(ctx, ".", "consts.klx").eval_program(&prog)
    }

    const CONST_SRC: &str = r#"
        let year = 2026;
        let edition = "2nd";
        let authors = ["C. Almeida", "E. Noether"];

        paper report {
            title: "Annual Report ${year} (${edition} ed.)";
            authors: authors;
        }

        anthology collected {
            title: "Collected Works ${year - 1}–${year}, built ${build.date}";
            members: [report];
            out_file: "dist/collected_${year}_${build.kollyx_version}";
        }

        for v in 1..=2 {
            let seed_base = year + 100;
            exam midterm {
                seed: seed_base + v;
                bank: "bank.tex";
                out_file: "dist/exams/midterm_${year}_v${v}.pdf";
            }
        }
    "#;

    #[test]
    fn let_constants_interpolate_into_titles_file_names_and_metadata() {
        let plan = eval_with(CONST_SRC, &[]).unwrap();
        let TargetIr::Paper(p) = &plan.targets[0] else {
            panic!("paper first")
        };
        assert_eq!(p.title, "Annual Report 2026 (2nd ed.)");
        assert_eq!(
            p.authors,
            vec!["C. Almeida".to_string(), "E. Noether".to_string()]
        );
        let TargetIr::Anthology(a) = &plan.targets[1] else {
            panic!("anthology second")
        };
        assert_eq!(a.title, "Collected Works 2025–2026, built 2026-11-30");
        assert_eq!(
            a.out_file,
            format!("dist/collected_2026_{}", env!("CARGO_PKG_VERSION"))
        );
        let exams: Vec<&str> = plan
            .targets
            .iter()
            .filter_map(|t| match t {
                TargetIr::Exam(e) => Some(e.out_file.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            exams,
            [
                "dist/exams/midterm_2026_v1.pdf",
                "dist/exams/midterm_2026_v2.pdf"
            ]
        );
        let docs: Vec<&str> = plan
            .item_docs
            .iter()
            .filter(|d| d.kind == "const")
            .map(|d| d.name.as_str())
            .collect();
        assert!(docs.contains(&"year") && docs.contains(&"edition"));
    }

    #[test]
    fn cli_defines_override_constants_with_type_checks() {
        let plan = eval_with(CONST_SRC, &[("year", "2027"), ("edition", "3rd")]).unwrap();
        let TargetIr::Paper(p) = &plan.targets[0] else {
            panic!()
        };
        assert_eq!(p.title, "Annual Report 2027 (3rd ed.)");

        let d = eval_with(CONST_SRC, &[("year", "next")]).unwrap_err();
        assert_eq!(d.code, "E0241");
        assert!(d.message.contains("expected `int`"));

        let d = eval_with(CONST_SRC, &[("yaer", "2027")]).unwrap_err();
        assert_eq!(d.code, "E0242");
        assert_eq!(d.hint.as_deref(), Some("did you mean `-D year=...`?"));

        let d = eval_with(CONST_SRC, &[("authors", "x")]).unwrap_err();
        assert_eq!(d.code, "E0241");
    }

    #[test]
    fn constants_are_immutable_and_scoped() {
        let d = eval_with("let year = 2026;\n@year = 2027;", &[]).unwrap_err();
        assert_eq!(d.code, "E0240");
        assert!(d.message.contains("cannot assign"));

        let d = eval_with("let year = 2026;\nlet year = 2027;", &[]).unwrap_err();
        assert_eq!(d.code, "E0240");
        assert!(d.message.contains("already defined"));

        // A `let` inside a macro body is local to each call and does not leak.
        let src = r#"
            macro mk(name: string, n: int) {
                let label = "Part ${n}";
                paper name { title: label; }
            }
            mk("a", 1);
            mk("b", 2);
            paper c { title: "${label}"; }
        "#;
        let plan = eval_with(src, &[]).unwrap();
        let titles: Vec<String> = plan
            .targets
            .iter()
            .filter_map(|t| match t {
                TargetIr::Paper(p) => Some(p.title.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(titles, ["Part 1", "Part 2", "label"]);
    }

    #[test]
    fn build_variables_and_interpolation_errors() {
        let plan = eval_with(
            "paper p { title: \"${build.year}/${build.month}/${build.day} ${build.timestamp} [${build.target}]\"; }",
            &[],
        )
        .unwrap();
        let TargetIr::Paper(p) = &plan.targets[0] else {
            panic!()
        };
        assert_eq!(p.title, format!("2026/11/30 {} []", EPOCH_2026_11_30));

        let d = eval_with("paper p { title: \"${build.yaer}\"; }", &[]).unwrap_err();
        assert_eq!(d.code, "E0243");
        assert_eq!(d.hint.as_deref(), Some("did you mean `build.year`?"));

        let d = eval_with("let m = { a: 1; };\npaper p { title: \"${m}\"; }", &[]).unwrap_err();
        assert_eq!(d.code, "E0244");

        assert_eq!(
            parse_str("@x = \"${}\";", "e.klx").unwrap_err().code,
            "E0110"
        );
        assert_eq!(
            parse_str("@x = \"${year\";", "e.klx").unwrap_err().code,
            "E0006"
        );
        assert_eq!(
            parse_str("@x = \"${year 1}\";", "e.klx").unwrap_err().code,
            "E0110"
        );

        let plan = eval_with("paper p { title: \"literal \\${x} and \\$5\"; }", &[]).unwrap();
        let TargetIr::Paper(p) = &plan.targets[0] else {
            panic!()
        };
        assert_eq!(p.title, "literal ${x} and \\$5");
    }

    #[test]
    fn civil_dates_from_unix_seconds() {
        assert_eq!(civil_from_unix(0), (1970, 1, 1));
        assert_eq!(civil_from_unix(951_782_400), (2000, 2, 29));
        assert_eq!(civil_from_unix(EPOCH_2026_11_30), (2026, 11, 30));
        assert_eq!(civil_from_unix(-86_400), (1969, 12, 31));
    }

    fn paper_titles(plan: &BuildPlan) -> Vec<String> {
        plan.targets
            .iter()
            .filter_map(|t| match t {
                TargetIr::Paper(p) => Some(p.title.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn quantity_literals_arithmetic_and_conversions() {
        let src = r#"
            let distance = 100 km;
            let time = 2 h;
            let speed = distance / time;
            let g = 9.81 m/s^2;
            let force = 2 kg * g;
            paper p {
                title: "v = ${to(speed, "km/h")}, F = ${force}, d = ${1 km + 500 m}, a = ${(2 m)^2}, n = ${-g}";
            }
            paper q {
                title: "${value(speed, "km/h")} | ${unit(g)} | ${si(to(speed, "km/h"))} | ${10 km / 4} | ${7 / 2} | ${3e8 m/s}";
            }
            if 1 km > 500 m { paper bigger { title: "ok"; } }
        "#;
        let plan = eval_with(src, &[]).unwrap();
        assert_eq!(
            paper_titles(&plan),
            [
                "v = 50 km/h, F = 19.62 N, d = 1.5 km, a = 4 m^2, n = -9.81 m/s^2",
                "50 | m/s^2 | \\SI{50}{km/h} | 2.5 km | 3.5 | 300000000 m/s",
                "ok",
            ]
        );
    }

    #[test]
    fn dimension_mismatches_and_unknown_units_are_compile_errors() {
        let d = eval_with("let x = 3 m + 2 s;", &[]).unwrap_err();
        assert_eq!(d.code, "E0250");
        assert!(
            d.message.contains("length (m)") && d.message.contains("time (s)"),
            "{}",
            d.message
        );

        let d = eval_with("let x = 5 meters;", &[]).unwrap_err();
        assert_eq!(d.code, "E0251");
        assert!(d.message.contains("did you mean"), "{}", d.message);

        let d = eval_with("let ok = 1 km > 3 s;", &[]).unwrap_err();
        assert_eq!(d.code, "E0250");

        let d = eval_with("let v = to(5 m/s, \"kg\");", &[]).unwrap_err();
        assert_eq!(d.code, "E0250");

        let d = eval_with("let v = (2 m)^(1 s);", &[]).unwrap_err();
        assert_eq!(d.code, "E0250");
    }

    #[test]
    fn quantity_typed_parameters_and_defines() {
        let src = r#"
            macro race(name: string, v: quantity<m/s>, dist: quantity = 1 km) {
                paper name { title: "${to(v, "km/h")} over ${dist}"; }
            }
            race("a", 36 km/h);
            race(name: "b", v: 10 m/s, dist: 5 km);
        "#;
        let plan = eval_with(src, &[]).unwrap();
        assert_eq!(
            paper_titles(&plan),
            ["36 km/h over 1 km", "36 km/h over 5 km"]
        );

        // Literal arguments are checked before evaluation, even in branches that never run.
        let d = eval_with(&format!("{}\nif false {{ race(\"c\", 3 kg); }}", src), &[]).unwrap_err();
        assert_eq!(d.code, "E0220");
        assert!(
            d.label.as_deref().unwrap().contains("velocity"),
            "{:?}",
            d.label
        );

        let limit = "let limit = 100 km/h;\npaper p { title: \"${limit}\"; }";
        assert_eq!(
            paper_titles(&eval_with(limit, &[("limit", "120")]).unwrap()),
            ["120 km/h"]
        );
        assert_eq!(
            paper_titles(&eval_with(limit, &[("limit", "30 m/s")]).unwrap()),
            ["30 m/s"]
        );
        assert_eq!(
            eval_with(limit, &[("limit", "120 s")]).unwrap_err().code,
            "E0241"
        );
    }

    #[test]
    fn diamond_import_evaluates_shared_module_once() {
        let tmp = std::env::temp_dir().join("klx_eval_diamond_import_once");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        fs::write(
            tmp.join("d.klx"),
            r#"let secret = 2;
pub let shared_const = 10;
fn hidden_mul(x: int) { return x * secret; }
pub fn calc(x: int) { return hidden_mul(x) + shared_const; }
paper shared_paper { title: "Shared D"; }
"#,
        )
        .unwrap();
        fs::write(
            tmp.join("b.klx"),
            r#"import "./d.klx" as d;
pub fn from_b(x: int) { return d.calc(x) + 1; }
"#,
        )
        .unwrap();
        fs::write(
            tmp.join("c.klx"),
            r#"import { calc, shared_const } from "./d.klx";
pub fn from_c(x: int) { return calc(x) + shared_const; }
"#,
        )
        .unwrap();

        let root_src = r#"
            import "./b.klx" as b;
            import "./c.klx" as c;
            let rb = b.from_b(3);
            let rc = c.from_c(3);
            paper root { title: "b=${rb}, c=${rc}"; }
        "#;
        let prog = parse_str(root_src, "a.klx").unwrap();
        let mut ev = Evaluator::new(EvalContext::default(), &tmp, "a.klx");
        ev.docs = prog.docs.clone();
        ev.cur_file = "a.klx".to_string();
        ev.plan.module_doc = prog.module_doc.clone();
        for stmt in &prog.statements {
            ev.eval_stmt(stmt, None).unwrap();
        }

        let canon_d = fs::canonicalize(tmp.join("d.klx")).unwrap();
        assert_eq!(ev.module_eval_counts.get(&canon_d).copied(), Some(1));
        assert_eq!(paper_titles(&ev.plan), ["Shared D", "b=17, c=26"]);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn compound_struct_and_enum_types_validate_before_template_expansion() {
        let src = r#"
            struct Author {
                name: string;
                orcid: string;
                affiliation: string = "";
            }

            enum Track {
                Research,
                Short(pages: int),
                Invited(speaker: Author),
            }

            template author_card(a: Author, track: Track) ```tex
            \author{{{a.name}} ({{a.orcid}}){{#if a.affiliation}} — {{a.affiliation}}{{/if}} [{{track}}]}
            ```

            @a = Author { name: "E. Noether", orcid: "0000-0001-2345-6789" };
            @t = Track.Short(pages: 4);
            @card = author_card(a: @a, track: @t);
            @invited = Track.Invited(speaker: @a);
            paper p { title: "${@a.name} | ${@invited.speaker.orcid}"; }
        "#;
        let plan = eval_with(src, &[]).unwrap();
        assert_eq!(paper_titles(&plan), ["E. Noether | 0000-0001-2345-6789"]);
        let frag = &plan.fragments["card"].tex;
        assert!(frag.contains("E. Noether (0000-0001-2345-6789)"), "{frag}");
        assert!(frag.contains("[Track.Short(pages: 4)]"), "{frag}");

        // Compile-time validation rejects missing/unknown fields and type mismatches even in `if false`.
        let bad_missing = r#"
            struct Author { name: string; orcid: string; }
            if false { @x = Author { name: "Ada" }; }
        "#;
        assert_eq!(eval_with(bad_missing, &[]).unwrap_err().code, "E0224");

        let bad_unknown = r#"
            struct Author { name: string; orcid: string; }
            if false { @x = Author { name: "Ada", orcid: "1", email: "x" }; }
        "#;
        assert_eq!(eval_with(bad_unknown, &[]).unwrap_err().code, "E0222");

        let bad_enum = r#"
            enum Track { Research, Short(pages: int) }
            if false { @t = Track.Short(pages: "four"); }
        "#;
        assert_eq!(eval_with(bad_enum, &[]).unwrap_err().code, "E0220");

        let bad_tpl_arg = r#"
            struct Author { name: string; orcid: string; }
            struct Venue { city: string; }
            template card(a: Author) ```tex
            {{a.name}}
            ```
            if false { @c = card(a: Venue { city: "Bonn" }); }
        "#;
        assert_eq!(eval_with(bad_tpl_arg, &[]).unwrap_err().code, "E0220");
    }

    #[test]
    fn when_and_match_vary_paper_variants_without_duplicating_paper() {
        let src = r#"
            prelude base_mac ```tex
            \newcommand{\Base}{1}
            ```
            prelude arxiv_mac ```tex
            \newcommand{\Arxiv}{1}
            ```

            paper main {
                title: "Adic Descent";
                authors: ["C. Almeida"];
                inputs: ["main.tex"];
                prelude: base_mac;

                when variant == "arxiv" {
                    inputs: ["arxiv_main.tex"];
                    prelude: arxiv_mac;
                }

                match journal {
                    "ams" => { authors: ["C. Almeida (AMS)"]; }
                    "arxiv" | "ieee" => { title: "Adic Descent (Preprint)"; }
                    _ => {}
                }

                variant arxiv { journal: arxiv; out_dir: "dist/arxiv"; }
                variant ams   { journal: ams;   out_dir: "dist/ams"; }
            }
        "#;
        let plan = eval_with(src, &[]).unwrap();
        assert_eq!(plan.targets.len(), 1);
        let TargetIr::Paper(p) = &plan.targets[0] else {
            panic!("expected Paper");
        };
        assert_eq!(p.variants.len(), 2);

        let arxiv = &p.variants[0];
        assert_eq!(arxiv.name, "arxiv");
        assert_eq!(arxiv.title.as_deref(), Some("Adic Descent (Preprint)"));
        assert_eq!(arxiv.authors, None);
        assert_eq!(
            arxiv.inputs.as_deref(),
            Some(&["arxiv_main.tex".to_string()][..])
        );
        assert_eq!(
            arxiv.preludes.as_deref(),
            Some(&["arxiv_mac".to_string()][..])
        );

        let ams = &p.variants[1];
        assert_eq!(ams.name, "ams");
        assert_eq!(ams.title, None);
        assert_eq!(
            ams.authors.as_deref(),
            Some(&["C. Almeida (AMS)".to_string()][..])
        );
        assert_eq!(ams.inputs, None);
        assert_eq!(ams.preludes, None);
    }

    #[test]
    fn reproducible_data_and_compute_cache_and_fail_on_silent_change() {
        let dir = std::env::temp_dir().join(format!(
            "klx_data_compute_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let csv_bytes = b"method,latency_ms\nkollyx,12\nbaseline,48\n";
        fs::write(dir.join("bench.csv"), csv_bytes).unwrap();
        let expected_hash = blake3::blake3_hex(csv_bytes);

        let src = format!(
            r#"
            data bench {{
                results = "bench.csv" !blake3("{expected_hash}");
            }}

            compute perf_table {{
                from: bench.results;
                kind: "table";
                caption: "Latency";
                label: "tab:latency";
            }}

            compute perf_chart {{
                from: bench.results;
                kind: "bar";
                x: "method";
                y: "latency_ms";
                caption: "Latency Chart";
                label: "fig:latency";
            }}
        "#
        );

        let tokens = klx_syntax::Lexer::new(&src, "kollyx.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "kollyx.klx")
            .with_source(&src)
            .parse_program()
            .unwrap();

        // First run: cache miss, computes and writes `.kollyx/cache/compute/<key>.tex`
        let plan1 = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx")
            .eval_program(&program)
            .unwrap();
        assert!(!plan1.compute_artifacts["perf_table"].cache_hit);
        assert!(!plan1.compute_artifacts["perf_chart"].cache_hit);
        assert!(plan1.fragments["perf_table"].tex.contains("kollyx & 12"));
        assert!(
            plan1.fragments["perf_table"]
                .tex
                .contains("\\label{tab:latency}")
        );
        assert!(
            plan1.fragments["perf_chart"]
                .tex
                .contains("\\addplot coordinates { (kollyx, 12) (baseline, 48) }")
        );

        // Second run: cache hit!
        let plan2 = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx")
            .eval_program(&program)
            .unwrap();
        assert!(plan2.compute_artifacts["perf_table"].cache_hit);
        assert!(plan2.compute_artifacts["perf_chart"].cache_hit);
        assert_eq!(
            plan2.fragments["perf_table"].tex,
            plan1.fragments["perf_table"].tex
        );

        // Silent mutation of `bench.csv` must fail with E0502!
        fs::write(dir.join("bench.csv"), b"method,latency_ms\nkollyx,99\n").unwrap();
        let err = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx")
            .eval_program(&program)
            .unwrap_err();
        assert_eq!(err.code, "E0502");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compute_run_executes_and_caches_with_blake3_inputs() {
        let dir = std::env::temp_dir().join(format!(
            "klx_compute_run_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let bytes = b"x,y\n1,2\n";
        fs::write(dir.join("vals.csv"), bytes).unwrap();
        let hash = blake3::blake3_hex(bytes);

        let cmd = if cfg!(windows) {
            "echo %KOLLYX_INPUT%-%KOLLYX_COMPUTE%"
        } else {
            "printf '%s-%s' \\\"$KOLLYX_INPUT\\\" \\\"$KOLLYX_COMPUTE\\\""
        };
        let src = format!(
            r#"
            data d {{
                vals = "vals.csv" !blake3("{hash}");
            }}
            compute custom {{
                from: d.vals;
                run: "{cmd}";
            }}
        "#
        );
        let tokens = klx_syntax::Lexer::new(&src, "kollyx.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "kollyx.klx")
            .with_source(&src)
            .parse_program()
            .unwrap();

        let plan1 = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx")
            .eval_program(&program)
            .unwrap();
        assert!(!plan1.compute_artifacts["custom"].cache_hit);
        assert!(plan1.fragments["custom"].tex.contains("vals.csv-1"));

        let plan2 = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx")
            .eval_program(&program)
            .unwrap();
        assert!(plan2.compute_artifacts["custom"].cache_hit);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn match_supports_struct_enum_and_multi_key_patterns() {
        let src = r#"
            struct Author { name: string; orcid: string; }
            enum Track { Research, Short(pages: int) }

            let a = Author { name: "Ada", orcid: "0000-0001" };
            let t = Track.Short(pages: 6);
            @out = "";

            match a {
                Author { name: n, orcid: o } => {
                    @out = "${n}:${o}";
                }
                _ => {}
            }

            match t {
                Track.Short(p) => {
                    @pages = p;
                }
                Track.Research => {
                    @pages = 0;
                }
            }

            let v = "arxiv";
            let j = "ieee";
            match v, j {
                "arxiv", "ieee" => {
                    @combo = "ok";
                }
                _ => {
                    @combo = "no";
                }
            }
        "#;
        let plan = eval_with(src, &[]).unwrap();
        let _ = plan;
        let tokens = klx_syntax::Lexer::new(src, "consts.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "consts.klx")
            .with_source(src)
            .parse_program()
            .unwrap();
        let mut ev = Evaluator::new(EvalContext::default(), ".", "consts.klx");
        for s in &program.statements {
            ev.eval_stmt(s, None).unwrap();
        }
        assert_eq!(ev.vars["out"].as_string(), "Ada:0000-0001");
        assert_eq!(ev.vars["pages"], Value::Int(6));
        assert_eq!(ev.vars["combo"].as_string(), "ok");
    }

    #[test]
    fn imports_kxp_declarations_and_evaluates_verified_definitions() {
        let tmp = std::env::temp_dir().join(format!(
            "klx_kxp_bridge_test_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let kxp_path = tmp.join("proofs.kxp");
        std::fs::write(
            &kxp_path,
            r#"
import "std:eq";

data Nat {
    zero: Nat;
    succ(n: Nat): Nat;
}

define add(m: Nat, n: Nat): Nat =>
    Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);

claim add_zero(n: Nat): add(n, Nat.zero) = n =>
    Eq.refl(n);
"#,
        )
        .unwrap();

        let klx_src = r#"
import { add_zero, add } from "./proofs.kxp";

@sum = add(2, 3);
@stmt = add_zero;

@check_eq sum_check {
    lhs: "${add(2, 3)}";
    rhs: "5";
}
"#;
        let tokens = klx_syntax::Lexer::new(klx_src, "main.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "main.klx")
            .with_source(klx_src)
            .parse_program()
            .unwrap();
        let mut ev = Evaluator::new(EvalContext::default(), &tmp, "main.klx");
        for s in &program.statements {
            ev.eval_stmt(s, None).unwrap();
        }
        assert_eq!(ev.vars["sum"], Value::Int(5));
        let stmt_tex = ev.vars["stmt"].as_string();
        assert!(stmt_tex.contains("\\begin{theorem}[add\\_zero]"));
        assert!(stmt_tex.contains("\\end{theorem}"));
        assert!(ev.plan.fragments.contains_key("add_zero"));
        assert!(!ev.plan.native_proofs.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn traits_and_impl_methods_on_structs_and_enums() {
        let src = r#"
struct Author {
    name: string;
    year: int;
}

enum Status {
    Draft,
    Published(doi: string),
}

trait Renderable {
    fn to_tex(self): tex;
    fn badge(self, prefix: string = "["): string {
        return "${prefix}verified]";
    }
}

impl Author {
    fn cite_label(self): string {
        return "${self.name} (${self.year})";
    }
    fn anonymous(): Author {
        return Author { name: "Anon", year: 2026 };
    }
}

impl Renderable for Author {
    fn to_tex(self): tex {
        return "\\textbf{${self.name}}";
    }
}

impl Renderable for Status {
    fn to_tex(self): tex {
        match self {
            Status.Draft => { return "\\emph{Draft}"; }
            Status.Published(doi) => { return "DOI: ${doi}"; }
        }
    }
}

@ada = Author { name: "Ada", year: 1843 };
@anon = Author.anonymous();
@lbl = ada.cite_label();
@ada_tex = ada.to_tex();
@ada_badge = ada.badge();
@st = Status.Published(doi: "10.1000/klx");
@st_tex = st.to_tex();
"#;
        let tokens = klx_syntax::Lexer::new(src, "traits.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "traits.klx")
            .with_source(src)
            .parse_program()
            .unwrap();
        typed::static_check_program(&program, "traits.klx").unwrap();
        let mut ev = Evaluator::new(EvalContext::default(), ".", "traits.klx");
        for s in &program.statements {
            ev.eval_stmt(s, None).unwrap();
        }
        assert_eq!(ev.vars["lbl"].as_string(), "Ada (1843)");
        assert_eq!(ev.vars["ada_badge"].as_string(), "[verified]");
        assert_eq!(ev.vars["ada_tex"].as_string().trim(), "\\textbf{Ada}");
        assert_eq!(ev.vars["st_tex"].as_string().trim(), "DOI: 10.1000/klx");
        match &ev.vars["anon"] {
            Value::Struct { type_name, fields } => {
                assert_eq!(type_name, "Author");
                assert_eq!(fields["name"].as_string(), "Anon");
                assert_eq!(fields["year"], Value::Int(2026));
            }
            other => panic!("expected Author struct, got {:?}", other),
        }
    }

    #[test]
    fn rejects_missing_trait_method_and_bad_return_type() {
        let missing_src = r#"
struct Paper { title: string; }
trait Renderable {
    fn to_tex(self): tex;
}
impl Renderable for Paper {
}
"#;
        let tokens = klx_syntax::Lexer::new(missing_src, "bad_trait.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "bad_trait.klx")
            .with_source(missing_src)
            .parse_program()
            .unwrap();
        let mut ev = Evaluator::new(EvalContext::default(), ".", "bad_trait.klx");
        let err = program
            .statements
            .iter()
            .try_for_each(|s| ev.eval_stmt(s, None))
            .unwrap_err();
        assert_eq!(err.code, "E0239");

        let bad_ret_src = r#"
struct Paper { title: string; }
impl Paper {
    fn count(self): int {
        return "not an int";
    }
}
@p = Paper { title: "A" };
@c = p.count();
"#;
        let tokens = klx_syntax::Lexer::new(bad_ret_src, "bad_ret.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "bad_ret.klx")
            .with_source(bad_ret_src)
            .parse_program()
            .unwrap();
        let mut ev = Evaluator::new(EvalContext::default(), ".", "bad_ret.klx");
        let err = program
            .statements
            .iter()
            .try_for_each(|s| ev.eval_stmt(s, None))
            .unwrap_err();
        assert_eq!(err.code, "E0230");
    }

    #[test]
    fn composable_profiles_merge_preludes_and_anonymization() {
        let src = r#"
prelude base_math ```tex \newcommand{\R}{\mathbb{R}} ```
prelude arxiv_style ```tex \usepackage{microtype} ```

profile base_math_prof {
    prelude: [base_math];
    outputs: [pdf];
}

pub profile arxiv use base_math_prof {
    journal: "arxiv";
    prelude: [arxiv_style];
    outputs: [pdf, html];
    acknowledgments: true;
}

profile blind_review use arxiv {
    anonymize: true;
    acknowledgments: false;
    strip_git_metadata: true;
}

paper my_paper use blind_review {
    title: "Composable Styles";
    outputs: [pdf];
}
"#;
        let plan = eval_with(src, &[]).unwrap();
        assert_eq!(plan.targets.len(), 1);
        let TargetIr::Paper(p) = &plan.targets[0] else {
            panic!("expected Paper target");
        };
        assert_eq!(p.title, "Composable Styles");
        assert_eq!(p.journal, JournalPreset::Arxiv);
        assert!(!p.acknowledgments);
        assert!(p.strip_git_metadata);
        assert_eq!(p.outputs, vec![OutputFormat::Pdf]);
        assert_eq!(p.preludes, vec!["base_math", "arxiv_style"]);
    }

    #[test]
    fn plot_builtin_registers_plot_ir_with_units_and_fragments() {
        let src = r#"
@traj = plot(
    kind: "line",
    data: [[0 s, 0 m], [1 s, 5 m], [2 s, 10 m]],
    title: "Displacement",
    x_label: "Time",
    y_label: "Distance"
);
"#;
        let plan = eval_with(src, &[]).unwrap();
        assert_eq!(plan.plots.len(), 1);
        let p = &plan.plots["plot_1"];
        assert_eq!(p.kind, hir::PlotKindIr::Line);
        assert_eq!(p.title, "Displacement");
        assert_eq!(p.x_label, "Time [s]");
        assert_eq!(p.y_label, "Distance [m]");
        assert_eq!(
            p.series[0].points,
            vec![(0.0, 0.0), (1.0, 5.0), (2.0, 10.0)]
        );
        assert_eq!(plan.fragments["traj"].tex, "\\klxplot{plot_1}");
    }

    #[test]
    fn security_profiles_and_explicit_limits_enforce_bounds() {
        let dir = std::env::temp_dir().join(format!("klx-prof-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("in.txt"), "x").unwrap();

        // 1. Untrusted profile disables compute.run (E0507)
        let hash = blake3::blake3_hex(b"x");
        let compute_src = format!(
            r#"
data d {{
    vals = "in.txt" !blake3("{hash}");
}}
compute tbl {{
    from: d.vals;
    run: "echo hi";
}}
"#
        );
        let prog = parse_str(&compute_src, "untrusted.klx").unwrap();
        let err = Evaluator::new(
            EvalContext::from_profile(SecurityProfile::Untrusted),
            &dir,
            "untrusted.klx",
        )
        .eval_program(&prog)
        .unwrap_err();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(err.code, "E0507");

        // 2. Range limit tightened in Restricted/Untrusted (E0253)
        let range_src = r#"
let xs = 0..150000;
"#;
        let prog_range = parse_str(range_src, "range.klx").unwrap();
        let err_range = Evaluator::new(
            EvalContext::from_profile(SecurityProfile::Restricted),
            ".",
            "range.klx",
        )
        .eval_program(&prog_range)
        .unwrap_err();
        assert_eq!(err_range.code, "E0253");

        // 3. Explicit step limit (E0254)
        let steps_src = r#"
let a = 1 + 2 + 3 + 4 + 5;
"#;
        let prog_steps = parse_str(steps_src, "steps.klx").unwrap();
        let ctx_steps = EvalContext {
            max_eval_steps: 3,
            ..EvalContext::default()
        };
        let err_steps = Evaluator::new(ctx_steps, ".", "steps.klx")
            .eval_program(&prog_steps)
            .unwrap_err();
        assert_eq!(err_steps.code, "E0254");
    }

    #[test]
    fn compute_isolation_strict_and_output_timeout_limits() {
        let dir = std::env::temp_dir().join(format!("klx-sec-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("in.txt"), "hello").unwrap();

        // Output limit exceeded -> E0507
        let cmd = if cfg!(windows) {
            "echo 12345678901234567890"
        } else {
            "printf 12345678901234567890"
        };
        let mut ctx_out = EvalContext::from_profile(SecurityProfile::Restricted);
        ctx_out.compute_max_output_bytes = 8;
        let err_out = run_compute_command(
            &dir,
            cmd,
            &[("in.txt".to_string(), b"hello".to_vec())],
            &ctx_out,
            "sec.klx",
            Span::NONE,
        )
        .unwrap_err();
        assert_eq!(err_out.code, "E0507");
        assert!(
            err_out.message.contains("memory limit"),
            "{}",
            err_out.message
        );

        // Strict isolation runs in a clean scratch dir with staged inputs
        let ok_cmd = if cfg!(windows) {
            "type in.txt"
        } else {
            "cat in.txt"
        };
        let ctx_strict = EvalContext::from_profile(SecurityProfile::Restricted);
        let out = run_compute_command(
            &dir,
            ok_cmd,
            &[("in.txt".to_string(), b"hello".to_vec())],
            &ctx_strict,
            "sec.klx",
            Span::NONE,
        )
        .unwrap();
        assert!(out.contains("hello"), "{out}");

        // Timeout exceeded -> E0507
        let slow_cmd = if cfg!(windows) {
            "powershell -NoProfile -Command \"Start-Sleep -Seconds 3\""
        } else {
            "sleep 3"
        };
        let mut ctx_to = EvalContext::from_profile(SecurityProfile::Restricted);
        ctx_to.compute_timeout_ms = 50;
        let err_to =
            run_compute_command(&dir, slow_cmd, &[], &ctx_to, "sec.klx", Span::NONE).unwrap_err();
        assert_eq!(err_to.code, "E0507");
        assert!(err_to.message.contains("timed out"), "{}", err_to.message);

        // File access policy & max_file_bytes
        let data_src = format!(
            "data d {{ vals = \"in.txt\" !blake3(\"{}\"); }}",
            blake3::blake3_hex(b"hello")
        );
        let prog_data = parse_str(&data_src, "data.klx").unwrap();

        let mut ctx_disabled = EvalContext::from_profile(SecurityProfile::Untrusted);
        ctx_disabled.file_access = FileAccessPolicy::Disabled;
        let err_dis = Evaluator::new(ctx_disabled, &dir, "data.klx")
            .eval_program(&prog_data)
            .unwrap_err();
        assert_eq!(err_dis.code, "E0256");

        let mut ctx_allow = EvalContext::from_profile(SecurityProfile::Untrusted);
        ctx_allow.file_access = FileAccessPolicy::Allowlist;
        ctx_allow.allowed_read_paths = vec!["other.txt".to_string()];
        let err_allow = Evaluator::new(ctx_allow, &dir, "data.klx")
            .eval_program(&prog_data)
            .unwrap_err();
        assert_eq!(err_allow.code, "E0256");

        let mut ctx_size = EvalContext::from_profile(SecurityProfile::Untrusted);
        ctx_size.max_file_bytes = 2;
        let err_size = Evaluator::new(ctx_size, &dir, "data.klx")
            .eval_program(&prog_data)
            .unwrap_err();
        assert_eq!(err_size.code, "E0257");

        let _ = fs::remove_dir_all(&dir);
    }
}
