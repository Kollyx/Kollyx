//! Typed parameters for `fn` / `macro` / `template`, and the `template` TeX engine.
//!
//! Everything here runs while the `.klx` program is evaluated (`kollyx check` / `kollyx build`),
//! before any TeX is emitted, so a wrongly typed argument, a malformed `\label` key, an unknown
//! citation key, or an unbalanced TeX block is reported as a compile-time diagnostic.

use std::collections::BTreeMap;

use klx_syntax::{Diagnostic, Expr, Param, Span, TypeExpr, suggest_closest};

use crate::Value;

pub const TYPE_NAMES: &[&str] = &[
    "string", "int", "bool", "tex", "label", "cite", "quantity", "list", "map", "any",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamType {
    Any,
    String,
    Int,
    Bool,
    Tex,
    Label,
    Cite,
    Map,
    List(Box<ParamType>),
    /// `quantity` (any dimension) or `quantity<m/s>`: the dimension and the unit as written.
    Quantity(Option<(klx_syntax::units::Dim, String)>),
    /// User-defined `struct` or `enum` type name.
    Named(String),
}

impl std::fmt::Display for ParamType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Any => write!(f, "any"),
            Self::String => write!(f, "string"),
            Self::Int => write!(f, "int"),
            Self::Bool => write!(f, "bool"),
            Self::Tex => write!(f, "tex"),
            Self::Label => write!(f, "label"),
            Self::Cite => write!(f, "cite"),
            Self::Map => write!(f, "map"),
            Self::List(inner) => write!(f, "list<{}>", inner),
            Self::Quantity(None) => write!(f, "quantity"),
            Self::Quantity(Some((_, u))) => write!(f, "quantity<{}>", u),
            Self::Named(n) => write!(f, "{}", n),
        }
    }
}

impl ParamType {
    /// Value bound to an optional parameter (`T?`) that was omitted and has no default.
    pub fn empty_value(&self) -> Value {
        match self {
            Self::Int => Value::Int(0),
            Self::Bool => Value::Bool(false),
            Self::Tex => Value::Tex(String::new()),
            Self::Map => Value::Map(BTreeMap::new()),
            Self::List(_) => Value::List(Vec::new()),
            Self::Quantity(Some((_, unit))) => crate::Quantity::with_unit(0.0, unit)
                .map(Value::Quantity)
                .unwrap_or_else(|_| Value::Quantity(crate::Quantity::dimensionless(0.0))),
            Self::Quantity(None) => Value::Quantity(crate::Quantity::dimensionless(0.0)),
            _ => Value::String(String::new()),
        }
    }

    fn contains_cite(&self) -> bool {
        match self {
            Self::Cite => true,
            Self::List(inner) => inner.contains_cite(),
            _ => false,
        }
    }
}

/// A `template` declaration after type resolution, placeholder parsing and scope checks.
#[derive(Debug, Clone)]
pub struct CompiledTemplate {
    pub name: String,
    pub params: Vec<ResolvedParam>,
    pub nodes: Vec<Node>,
    pub file: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedParam {
    pub name: String,
    pub ty: ParamType,
    pub optional: bool,
    pub default: Option<Expr>,
    pub span: Span,
}

pub fn value_type_name(v: &Value) -> &'static str {
    match v {
        Value::String(_) => "string",
        Value::Int(_) => "int",
        Value::Bool(_) => "bool",
        Value::Tex(_) => "tex",
        Value::Quantity(_) => "quantity",
        Value::Struct { .. } => "struct",
        Value::Enum { .. } => "enum",
        Value::List(_) => "list",
        Value::Map(_) => "map",
    }
}

pub fn resolve_type_with_defs(
    te: &TypeExpr,
    file: &str,
    nested: bool,
    known_types: Option<&std::collections::BTreeSet<String>>,
) -> Result<(ParamType, bool), Diagnostic> {
    match te {
        TypeExpr::Optional(inner, span) => {
            if nested {
                return Err(Diagnostic::error(
                    "E0230",
                    file,
                    *span,
                    format!(
                        "optional marker `?` is only allowed on the outermost type (`{}`)",
                        te
                    ),
                )
                .with_hint("write `list<T>?` instead of `list<T?>`"));
            }
            let (ty, _) = resolve_type_with_defs(inner, file, true, known_types)?;
            Ok((ty, true))
        }
        TypeExpr::List(inner, _) => {
            let (ty, _) = resolve_type_with_defs(inner, file, true, known_types)?;
            Ok((ParamType::List(Box::new(ty)), false))
        }
        TypeExpr::Quantity(None, _) => Ok((ParamType::Quantity(None), false)),
        TypeExpr::Quantity(Some(unit), span) => {
            let u = klx_syntax::units::parse_unit(unit).map_err(|e| {
                Diagnostic::error("E0230", file, *span, format!("invalid unit in `quantity<{}>`: {}", unit, e))
                    .with_hint("write the unit of the expected dimension, e.g. `quantity<m/s>` or `quantity<N>`")
            })?;
            Ok((ParamType::Quantity(Some((u.dim, unit.clone()))), false))
        }
        TypeExpr::Named(name, span) => {
            let ty = match name.as_str() {
                "any" => ParamType::Any,
                "string" | "str" => ParamType::String,
                "int" => ParamType::Int,
                "bool" => ParamType::Bool,
                "tex" => ParamType::Tex,
                "label" => ParamType::Label,
                "cite" => ParamType::Cite,
                "map" => ParamType::Map,
                "list" => ParamType::List(Box::new(ParamType::Any)),
                other if known_types.is_some_and(|kt| kt.contains(other)) => {
                    ParamType::Named(other.to_string())
                }
                other => {
                    let mut d = Diagnostic::error(
                        "E0230",
                        file,
                        *span,
                        format!("unknown parameter type `{}`", other),
                    )
                    .with_label("not a Kollyx type");
                    d = match suggest_closest(other, TYPE_NAMES.iter().copied()) {
                        Some(c) => d.with_hint(format!("did you mean `{}`?", c)),
                        None => d.with_hint(format!("available types: {}", TYPE_NAMES.join(", "))),
                    };
                    return Err(d);
                }
            };
            Ok((ty, false))
        }
    }
}

/// Resolves declared parameters, rejecting unknown types and duplicate names.
pub fn resolve_params(params: &[Param], file: &str) -> Result<Vec<ResolvedParam>, Diagnostic> {
    resolve_params_with_types(params, file, None)
}

pub fn resolve_params_with_types(
    params: &[Param],
    file: &str,
    known_types: Option<&std::collections::BTreeSet<String>>,
) -> Result<Vec<ResolvedParam>, Diagnostic> {
    let mut out: Vec<ResolvedParam> = Vec::with_capacity(params.len());
    for p in params {
        if out.iter().any(|r| r.name == p.name) {
            return Err(Diagnostic::error(
                "E0231",
                file,
                p.span,
                format!("duplicate parameter `{}`", p.name),
            ));
        }
        let (ty, optional) = match &p.ty {
            Some(te) => resolve_type_with_defs(te, file, false, known_types)?,
            None => (ParamType::Any, false),
        };
        if let Some(def) = &p.default {
            if let Some(lit) = literal_value(def) {
                if let Err(reason) = check_value(&ty, lit) {
                    return Err(Diagnostic::error(
                        "E0220",
                        file,
                        def.span(),
                        format!(
                            "default value of parameter `{}` does not match its type `{}`",
                            p.name, ty
                        ),
                    )
                    .with_label(reason));
                }
            }
        }
        out.push(ResolvedParam {
            name: p.name.clone(),
            ty,
            optional: optional || p.default.is_some(),
            default: p.default.clone(),
            span: p.span,
        });
    }
    Ok(out)
}

/// Statically known value of a literal expression (used by the pre-evaluation checker).
pub fn literal_value(e: &Expr) -> Option<Value> {
    match e {
        Expr::String(s, _) => Some(Value::String(s.clone())),
        Expr::Int(i, _) => Some(Value::Int(*i)),
        Expr::Bool(b, _) => Some(Value::Bool(*b)),
        Expr::Tex(t, _) => Some(Value::Tex(t.clone())),
        Expr::Quantity { number, unit, .. } => crate::Quantity::parse(number, unit)
            .ok()
            .map(Value::Quantity),
        Expr::List(items, _) => items
            .iter()
            .map(literal_value)
            .collect::<Option<Vec<_>>>()
            .map(Value::List),
        _ => None,
    }
}

pub fn is_valid_label(s: &str) -> bool {
    let Some((prefix, key)) = s.split_once(':') else {
        return false;
    };
    !prefix.is_empty()
        && prefix.chars().all(|c| c.is_ascii_alphabetic())
        && !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/'))
}

fn is_valid_cite_key(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/'))
}

fn found(v: &Value) -> String {
    match v {
        Value::String(s) => format!("found `string` (\"{}\")", s),
        Value::Int(i) => format!("found `int` ({})", i),
        Value::Bool(b) => format!("found `bool` ({})", b),
        Value::Quantity(q) => format!(
            "found `{}` [{}]",
            q,
            klx_syntax::units::describe_dim(&q.dim)
        ),
        other => format!("found `{}`", value_type_name(other)),
    }
}

/// Checks `v` against `ty`, returning the (possibly coerced) value or a human-readable reason.
/// Coercions: `string` → `tex`, any scalar → `any`.
pub fn check_value(ty: &ParamType, v: Value) -> Result<Value, String> {
    match (ty, v) {
        (ParamType::Any, v) => Ok(v),
        (ParamType::String, Value::String(s)) => Ok(Value::String(s)),
        (ParamType::Int, Value::Int(i)) => Ok(Value::Int(i)),
        (ParamType::Bool, Value::Bool(b)) => Ok(Value::Bool(b)),
        (ParamType::Map, Value::Map(m)) => Ok(Value::Map(m)),
        (ParamType::Quantity(None), Value::Quantity(q)) => Ok(Value::Quantity(q)),
        (ParamType::Quantity(None), Value::Int(i)) => {
            Ok(Value::Quantity(crate::Quantity::dimensionless(i as f64)))
        }
        (ParamType::Quantity(Some((dim, _))), Value::Int(i))
            if *dim == klx_syntax::units::DIMENSIONLESS =>
        {
            Ok(Value::Quantity(crate::Quantity::dimensionless(i as f64)))
        }
        (ParamType::Quantity(Some((dim, unit))), Value::Quantity(q)) => {
            if q.dim == *dim {
                Ok(Value::Quantity(q))
            } else {
                Err(format!(
                    "expected `quantity<{}>` [{}], found `{}` [{}]",
                    unit,
                    klx_syntax::units::describe_dim(dim),
                    q,
                    klx_syntax::units::describe_dim(&q.dim)
                ))
            }
        }
        (ParamType::Tex, Value::Tex(t) | Value::String(t)) => {
            check_tex_balance(&t).map_err(|e| format!("TeX block is malformed: {}", e))?;
            Ok(Value::Tex(t))
        }
        (ParamType::Label, Value::String(s)) => {
            if is_valid_label(&s) {
                Ok(Value::String(s))
            } else {
                Err(format!(
                    "`{}` is not a valid label (expected `prefix:key`, e.g. `thm:main-result`)",
                    s
                ))
            }
        }
        (ParamType::Cite, Value::String(s)) => {
            if is_valid_cite_key(&s) {
                Ok(Value::String(s))
            } else {
                Err(format!("`{}` is not a valid citation key", s))
            }
        }
        (ParamType::List(inner), Value::List(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.into_iter().enumerate() {
                out.push(check_value(inner, item).map_err(|e| format!("element #{}: {}", i, e))?);
            }
            Ok(Value::List(out))
        }
        (ParamType::Named(expected), Value::Struct { type_name, fields }) => {
            if type_name == *expected {
                Ok(Value::Struct { type_name, fields })
            } else {
                Err(format!("expected `{}`, found `{}`", expected, type_name))
            }
        }
        (
            ParamType::Named(expected),
            Value::Enum {
                type_name,
                variant,
                fields,
            },
        ) => {
            if type_name == *expected {
                Ok(Value::Enum {
                    type_name,
                    variant,
                    fields,
                })
            } else {
                Err(format!(
                    "expected `{}`, found `{}.{}`",
                    expected, type_name, variant
                ))
            }
        }
        (ty, v) => Err(format!("expected `{}`, {}", ty, found(&v))),
    }
}

/// Collects citation keys inside a value checked against `ty` (for deferred `sources` lookup).
pub fn collect_cites(ty: &ParamType, v: &Value, out: &mut Vec<String>) {
    if !ty.contains_cite() {
        return;
    }
    match (ty, v) {
        (ParamType::Cite, Value::String(s)) => out.push(s.clone()),
        (ParamType::List(inner), Value::List(items)) => {
            for it in items {
                collect_cites(inner, it, out);
            }
        }
        _ => {}
    }
}

/// Verifies balanced `{}` and matching `\begin{env}` / `\end{env}` pairs (comments and `\{` ignored).
pub fn check_tex_balance(tex: &str) -> Result<(), String> {
    let bytes = tex.as_bytes();
    let mut depth: i64 = 0;
    let mut envs: Vec<String> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                let rest = tex.get(i..).unwrap_or("");
                let mut matched = false;
                for (kw, open) in [("\\begin{", true), ("\\end{", false)] {
                    if let Some(after) = rest.strip_prefix(kw) {
                        if let Some(close) = after.find('}') {
                            let env = after[..close].trim().to_string();
                            if open {
                                envs.push(env);
                            } else {
                                match envs.pop() {
                                    Some(top) if top == env => {}
                                    Some(top) => {
                                        return Err(format!(
                                            "`\\end{{{}}}` closes `\\begin{{{}}}`",
                                            env, top
                                        ));
                                    }
                                    None => {
                                        return Err(format!(
                                            "`\\end{{{}}}` without matching `\\begin`",
                                            env
                                        ));
                                    }
                                }
                            }
                            i += kw.len() + close + 1;
                            matched = true;
                            break;
                        }
                    }
                }
                if !matched {
                    i += 2; // skip escaped char (`\{`, `\}`, `\%`, `\\`) or the command's first letter
                }
                continue;
            }
            b'%' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth < 0 {
                    return Err("unbalanced `}`".to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    if depth > 0 {
        return Err(format!("{} unclosed `{{`", depth));
    }
    if let Some(env) = envs.pop() {
        return Err(format!("`\\begin{{{}}}` is never closed", env));
    }
    Ok(())
}

/// Escapes TeX special characters in plain `string` values interpolated into templates.
pub fn escape_latex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '{' | '}' | '&' | '%' | '$' | '#' | '_' => {
                out.push('\\');
                out.push(c);
            }
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            _ => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Template body: `{{name}}`, `{{#if name}}…{{else}}…{{/if}}`, `{{#each list as item}}…{{/each}}`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Var(String),
    If {
        cond: String,
        then: Vec<Node>,
        els: Vec<Node>,
    },
    Each {
        list: String,
        item: String,
        body: Vec<Node>,
    },
}

enum Tag {
    Var(String),
    If(String),
    Else,
    EndIf,
    Each(String, String),
    EndEach,
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_path_name(s: &str) -> bool {
    !s.is_empty() && s.split('.').all(is_name)
}

fn parse_tag(raw: &str) -> Result<Tag, String> {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix("#if ") {
        let n = rest.trim();
        return if is_path_name(n) {
            Ok(Tag::If(n.into()))
        } else {
            Err(format!("invalid `{{{{#if}}}}` condition `{}`", n))
        };
    }
    if let Some(rest) = t.strip_prefix("#each ") {
        let parts: Vec<&str> = rest.split_whitespace().collect();
        return match parts.as_slice() {
            [list, "as", item] if is_name(list) && is_name(item) => {
                Ok(Tag::Each((*list).into(), (*item).into()))
            }
            _ => Err(format!(
                "expected `{{{{#each <list> as <item>}}}}`, found `{{{{{}}}}}`",
                t
            )),
        };
    }
    match t {
        "else" => Ok(Tag::Else),
        "/if" => Ok(Tag::EndIf),
        "/each" => Ok(Tag::EndEach),
        n if is_path_name(n) => Ok(Tag::Var(n.into())),
        other => Err(format!("invalid placeholder `{{{{{}}}}}`", other)),
    }
}

/// Splits a template body into nodes. `{{{x}}}` is read as a literal `{` followed by `{{x}}` and `}`,
/// so `\label{{{label}}}` works as expected.
pub fn parse_template_body(body: &str) -> Result<Vec<Node>, String> {
    let mut tokens: Vec<Result<Tag, String>> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut rest = body;
    while let Some(pos) = rest.find("{{") {
        let mut open = pos;
        while rest[open + 2..].starts_with('{') {
            open += 1;
        }
        text.push_str(&rest[..open]);
        let inner_start = open + 2;
        let Some(close_rel) = rest[inner_start..].find("}}") else {
            return Err("unclosed `{{` placeholder".to_string());
        };
        texts.push(std::mem::take(&mut text));
        tokens.push(parse_tag(&rest[inner_start..inner_start + close_rel]));
        rest = &rest[inner_start + close_rel + 2..];
    }
    text.push_str(rest);
    texts.push(text);

    // Interleave: texts[0] tag[0] texts[1] tag[1] ... texts[n]
    let mut stack: Vec<(Vec<Node>, Option<Tag>, Vec<Node>)> = vec![(Vec::new(), None, Vec::new())];
    let mut in_else: Vec<bool> = vec![false];
    let push = |stack: &mut Vec<(Vec<Node>, Option<Tag>, Vec<Node>)>, in_else: &[bool], n: Node| {
        let top = stack.last_mut().expect("stack never empty");
        if *in_else.last().unwrap_or(&false) {
            top.2.push(n);
        } else {
            top.0.push(n);
        }
    };
    for (i, t) in texts.into_iter().enumerate() {
        if !t.is_empty() {
            push(&mut stack, &in_else, Node::Text(t));
        }
        let Some(tag) = tokens.get(i) else { break };
        let tag = match tag {
            Ok(tag) => tag,
            Err(e) => return Err(e.clone()),
        };
        match tag {
            Tag::Var(n) => push(&mut stack, &in_else, Node::Var(n.clone())),
            Tag::If(c) => {
                stack.push((Vec::new(), Some(Tag::If(c.clone())), Vec::new()));
                in_else.push(false);
            }
            Tag::Each(l, it) => {
                stack.push((
                    Vec::new(),
                    Some(Tag::Each(l.clone(), it.clone())),
                    Vec::new(),
                ));
                in_else.push(false);
            }
            Tag::Else => match stack.last() {
                Some((_, Some(Tag::If(_)), _)) if !in_else.last().copied().unwrap_or(false) => {
                    *in_else.last_mut().unwrap() = true;
                }
                _ => return Err("`{{else}}` outside of `{{#if}}`".to_string()),
            },
            Tag::EndIf => {
                let (then, open, els) = stack.pop().unwrap();
                in_else.pop();
                match open {
                    Some(Tag::If(cond)) => push(&mut stack, &in_else, Node::If { cond, then, els }),
                    _ => return Err("`{{/if}}` without matching `{{#if}}`".to_string()),
                }
            }
            Tag::EndEach => {
                let (body, open, _) = stack.pop().unwrap();
                in_else.pop();
                match open {
                    Some(Tag::Each(list, item)) => {
                        push(&mut stack, &in_else, Node::Each { list, item, body })
                    }
                    _ => return Err("`{{/each}}` without matching `{{#each}}`".to_string()),
                }
            }
        }
        if stack.is_empty() {
            return Err("unbalanced template block".to_string());
        }
    }
    if stack.len() > 1 {
        return Err(match stack.last().and_then(|s| s.1.as_ref()) {
            Some(Tag::Each(l, _)) => {
                format!("`{{{{#each {}}}}}` is never closed with `{{{{/each}}}}`", l)
            }
            Some(Tag::If(c)) => format!("`{{{{#if {}}}}}` is never closed with `{{{{/if}}}}`", c),
            _ => "unclosed template block".to_string(),
        });
    }
    Ok(stack.pop().unwrap().0)
}

/// Checks that every placeholder refers to a parameter (or an enclosing `#each` item) and that
/// `#each` iterates over a list-typed parameter. Returns the first problem with a suggestion.
pub fn check_template_scope(
    nodes: &[Node],
    scope: &BTreeMap<String, ParamType>,
) -> Result<(), (String, Option<String>)> {
    let unknown = |name: &str, scope: &BTreeMap<String, ParamType>| {
        let hint = suggest_closest(name, scope.keys().map(String::as_str))
            .map(|c| format!("did you mean `{}`?", c));
        (
            format!(
                "placeholder `{{{{{}}}}}` does not name a template parameter",
                name
            ),
            hint,
        )
    };
    for n in nodes {
        match n {
            Node::Text(_) => {}
            Node::Var(name) => {
                let root = name.split('.').next().unwrap_or(name);
                if !scope.contains_key(name) && !(name.contains('.') && scope.contains_key(root)) {
                    return Err(unknown(name, scope));
                }
            }
            Node::If { cond, then, els } => {
                let root = cond.split('.').next().unwrap_or(cond);
                if !scope.contains_key(cond) && !(cond.contains('.') && scope.contains_key(root)) {
                    return Err(unknown(cond, scope));
                }
                check_template_scope(then, scope)?;
                check_template_scope(els, scope)?;
            }
            Node::Each { list, item, body } => {
                let elem = match scope.get(list) {
                    None => return Err(unknown(list, scope)),
                    Some(ParamType::List(inner)) => (**inner).clone(),
                    Some(ParamType::Any) => ParamType::Any,
                    Some(other) => {
                        return Err((
                            format!(
                                "`{{{{#each {}}}}}` iterates over a `{}`, expected a `list<T>`",
                                list, other
                            ),
                            Some(format!("declare `{}: list<...>`", list)),
                        ));
                    }
                };
                let mut inner = scope.clone();
                inner.insert(item.clone(), elem);
                check_template_scope(body, &inner)?;
            }
        }
    }
    Ok(())
}

/// Declaration-time TeX check: the text around placeholders must be balanced, and so must each
/// `{{#if}}` / `{{else}}` branch and each `{{#each}}` body on its own.
pub fn check_static_balance(nodes: &[Node]) -> Result<(), String> {
    let mut skeleton = String::new();
    for n in nodes {
        match n {
            Node::Text(t) => skeleton.push_str(t),
            Node::Var(_) => {}
            Node::If { cond, then, els } => {
                check_static_balance(then)
                    .map_err(|e| format!("in `{{{{#if {}}}}}`: {}", cond, e))?;
                check_static_balance(els)
                    .map_err(|e| format!("in `{{{{else}}}}` of `{}`: {}", cond, e))?;
            }
            Node::Each { list, body, .. } => {
                check_static_balance(body)
                    .map_err(|e| format!("in `{{{{#each {}}}}}`: {}", list, e))?;
            }
        }
    }
    check_tex_balance(&skeleton)
}

fn interpolate(ty: &ParamType, v: &Value) -> Result<String, String> {
    Ok(match (ty, v) {
        (_, Value::Tex(t)) => t.clone(),
        // Quantities are typeset with siunitx: `SI{5}{m/s}`.
        (_, Value::Quantity(q)) => q.to_siunitx(),
        (ParamType::String, Value::String(s)) => escape_latex(s),
        (_, Value::String(s)) => s.clone(),
        (_, Value::Int(i)) => i.to_string(),
        (_, Value::Bool(b)) => b.to_string(),
        (ty, Value::List(items)) => {
            let elem = match ty {
                ParamType::List(inner) => (**inner).clone(),
                _ => ParamType::Any,
            };
            items
                .iter()
                .map(|it| interpolate(&elem, it))
                .collect::<Result<Vec<_>, _>>()?
                .join(",")
        }
        (_, Value::Map(_)) => return Err("a `map` cannot be interpolated into TeX".to_string()),
        (_, Value::Struct { type_name, .. }) => {
            return Err(format!(
                "struct `{}` cannot be interpolated directly (access a field like `{{{{x.name}}}}`)",
                type_name
            ));
        }
        (_, Value::Enum { .. }) => v.as_string(),
    })
}

/// Renders template nodes with already type-checked arguments.
fn lookup_ctx_path(
    ctx: &BTreeMap<String, (Value, ParamType)>,
    path: &str,
) -> Option<(Value, ParamType)> {
    if let Some(hit) = ctx.get(path) {
        return Some(hit.clone());
    }
    let mut parts = path.split('.');
    let root = parts.next()?;
    let (mut cur, _) = ctx.get(root)?.clone();
    for seg in parts {
        cur = match cur {
            Value::Struct { fields, .. } | Value::Enum { fields, .. } | Value::Map(fields) => {
                fields.get(seg)?.clone()
            }
            _ => return None,
        };
    }
    Some((cur, ParamType::Any))
}

pub fn render_nodes(
    nodes: &[Node],
    ctx: &BTreeMap<String, (Value, ParamType)>,
) -> Result<String, String> {
    let mut out = String::new();
    for n in nodes {
        match n {
            Node::Text(t) => out.push_str(t),
            Node::Var(name) => {
                let (v, ty) = lookup_ctx_path(ctx, name)
                    .ok_or_else(|| format!("unbound placeholder `{}`", name))?;
                out.push_str(
                    &interpolate(&ty, &v).map_err(|e| format!("`{{{{{}}}}}`: {}", name, e))?,
                );
            }
            Node::If { cond, then, els } => {
                let truthy = lookup_ctx_path(ctx, cond)
                    .map(|(v, _)| v.as_bool())
                    .unwrap_or(false);
                out.push_str(&render_nodes(if truthy { then } else { els }, ctx)?);
            }
            Node::Each { list, item, body } => {
                let Some((Value::List(items), ty)) = ctx.get(list) else {
                    return Err(format!("`{{{{#each {}}}}}` expects a list", list));
                };
                let elem = match ty {
                    ParamType::List(inner) => (**inner).clone(),
                    _ => ParamType::Any,
                };
                for it in items {
                    let mut inner = ctx.clone();
                    inner.insert(item.clone(), (it.clone(), elem.clone()));
                    out.push_str(&render_nodes(body, &inner)?);
                }
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Argument matching (positional + named) shared by evaluation and the static checker
// ---------------------------------------------------------------------------

/// Matches call arguments to parameters. Returns, per parameter, the argument expression (named
/// arguments are unwrapped). Reports too many / unknown / duplicate / missing / misplaced arguments.
pub fn match_args<'a>(
    kind: &str,
    callee: &str,
    params: &[ResolvedParam],
    args: &'a [Expr],
    call_span: Span,
    file: &str,
) -> Result<Vec<Option<&'a Expr>>, Diagnostic> {
    let mut slots: Vec<Option<&'a Expr>> = vec![None; params.len()];
    let mut seen_named = false;
    let mut positional = 0usize;
    let positional_total = args
        .iter()
        .filter(|a| !matches!(a, Expr::NamedArg { .. }))
        .count();
    for a in args {
        match a {
            Expr::NamedArg { name, value, span } => {
                seen_named = true;
                let Some(idx) = params.iter().position(|p| p.name == *name) else {
                    let mut d = Diagnostic::error(
                        "E0222",
                        file,
                        *span,
                        format!("{} `{}` has no parameter named `{}`", kind, callee, name),
                    )
                    .with_label("unknown argument");
                    d = match suggest_closest(name, params.iter().map(|p| p.name.as_str())) {
                        Some(c) => d.with_hint(format!("did you mean `{}`?", c)),
                        None => d.with_hint(format!(
                            "parameters: {}",
                            params
                                .iter()
                                .map(|p| p.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )),
                    };
                    return Err(d);
                };
                if slots[idx].is_some() {
                    return Err(Diagnostic::error(
                        "E0223",
                        file,
                        *span,
                        format!(
                            "argument `{}` of {} `{}` is given more than once",
                            name, kind, callee
                        ),
                    ));
                }
                slots[idx] = Some(value);
            }
            other => {
                if seen_named {
                    return Err(Diagnostic::error(
                        "E0221",
                        file,
                        other.span(),
                        "positional argument after a named argument",
                    )
                    .with_hint("put positional arguments first, or name this one too"));
                }
                if positional >= params.len() {
                    return Err(Diagnostic::error(
                        "E0213",
                        file,
                        call_span,
                        format!(
                            "{} `{}` expects {} argument(s), got {}",
                            kind,
                            callee,
                            params.len(),
                            positional_total
                        ),
                    ));
                }
                slots[positional] = Some(other);
                positional += 1;
            }
        }
    }
    let missing: Vec<String> = params
        .iter()
        .zip(&slots)
        .filter(|(p, s)| s.is_none() && !p.optional)
        .map(|(p, _)| format!("`{}: {}`", p.name, p.ty))
        .collect();
    if !missing.is_empty() {
        return Err(Diagnostic::error(
            "E0224",
            file,
            call_span,
            format!("{} `{}` is missing required argument(s): {}", kind, callee, missing.join(", ")),
        )
        .with_hint("pass them positionally or by name (`name: value`), or mark the parameter optional (`T?` / `= default`)"));
    }
    Ok(slots)
}

pub fn type_error(
    kind: &str,
    callee: &str,
    param: &ResolvedParam,
    span: Span,
    file: &str,
    reason: String,
) -> Diagnostic {
    Diagnostic::error(
        "E0220",
        file,
        span,
        format!(
            "mismatched type for argument `{}` of {} `{}`: expected `{}`",
            param.name, kind, callee, param.ty
        ),
    )
    .with_label(reason)
}

/// Pre-evaluation pass: checks every call site of the `fn` / `macro` / `template` declarations of
/// this file — including calls inside `if` branches and loops that will never run — for arity,
/// argument names and the types of literal arguments.
pub fn static_check_program(program: &klx_syntax::Program, file: &str) -> Result<(), Diagnostic> {
    use klx_syntax::Stmt;
    let mut known_types = std::collections::BTreeSet::new();
    for st in &program.statements {
        match st {
            Stmt::StructDef(s) => {
                known_types.insert(s.name.clone());
            }
            Stmt::EnumDef(e) => {
                known_types.insert(e.name.clone());
            }
            _ => {}
        }
    }

    let mut sigs: BTreeMap<String, (&'static str, Vec<ResolvedParam>)> = BTreeMap::new();
    let mut structs: BTreeMap<String, Vec<ResolvedParam>> = BTreeMap::new();
    let mut enums: BTreeMap<String, BTreeMap<String, Vec<ResolvedParam>>> = BTreeMap::new();
    let kt_opt = (!known_types.is_empty()).then_some(&known_types);

    for st in &program.statements {
        match st {
            Stmt::StructDef(s) => {
                structs.insert(
                    s.name.clone(),
                    resolve_params_with_types(&s.fields, file, kt_opt)?,
                );
            }
            Stmt::EnumDef(e) => {
                let mut vs = BTreeMap::new();
                for v in &e.variants {
                    vs.insert(
                        v.name.clone(),
                        resolve_params_with_types(&v.fields, file, kt_opt)?,
                    );
                }
                enums.insert(e.name.clone(), vs);
            }
            Stmt::FnDef(f) => {
                sigs.insert(
                    f.name.clone(),
                    (
                        "function",
                        resolve_params_with_types(&f.params, file, kt_opt)?,
                    ),
                );
            }
            Stmt::MacroDef(m) => {
                sigs.insert(
                    m.name.clone(),
                    ("macro", resolve_params_with_types(&m.params, file, kt_opt)?),
                );
            }
            Stmt::TemplateDef(t) => {
                sigs.insert(
                    t.name.clone(),
                    (
                        "template",
                        resolve_params_with_types(&t.params, file, kt_opt)?,
                    ),
                );
            }
            Stmt::TraitDef(tr) => {
                for m in &tr.methods {
                    let _ = resolve_params_with_types(&m.params, file, kt_opt)?;
                }
            }
            Stmt::ImplDef(imp) => {
                for m in &imp.methods {
                    let resolved = resolve_params_with_types(&m.params, file, kt_opt)?;
                    if !resolved.first().is_some_and(|p| p.name == "self") {
                        sigs.insert(
                            format!("{}.{}", imp.target_type, m.name),
                            ("method", resolved),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    if sigs.is_empty() && structs.is_empty() && enums.is_empty() {
        return Ok(());
    }
    let mut checker = StaticChecker {
        sigs: &sigs,
        structs: &structs,
        enums: &enums,
        file,
    };
    for st in &program.statements {
        checker.stmt(st)?;
    }
    Ok(())
}

struct StaticChecker<'a> {
    sigs: &'a BTreeMap<String, (&'static str, Vec<ResolvedParam>)>,
    structs: &'a BTreeMap<String, Vec<ResolvedParam>>,
    enums: &'a BTreeMap<String, BTreeMap<String, Vec<ResolvedParam>>>,
    file: &'a str,
}

impl StaticChecker<'_> {
    fn static_expr_value(&self, e: &Expr) -> Option<Value> {
        if let Some(v) = literal_value(e) {
            return Some(v);
        }
        match e {
            Expr::StructInit { name, fields, .. } => {
                let type_name = name.join(".");
                if !self.structs.contains_key(&type_name) {
                    return None;
                }
                let mut map = BTreeMap::new();
                for kv in fields {
                    map.insert(kv.key.clone(), self.static_expr_value(&kv.value)?);
                }
                Some(Value::Struct {
                    type_name,
                    fields: map,
                })
            }
            Expr::MemberAccess(parts, _) if parts.len() == 2 => {
                if self
                    .enums
                    .get(&parts[0])
                    .is_some_and(|vs| vs.contains_key(&parts[1]))
                {
                    Some(Value::Enum {
                        type_name: parts[0].clone(),
                        variant: parts[1].clone(),
                        fields: BTreeMap::new(),
                    })
                } else {
                    None
                }
            }
            Expr::Call { name, .. } if name.len() == 2 => {
                if self
                    .enums
                    .get(&name[0])
                    .is_some_and(|vs| vs.contains_key(&name[1]))
                {
                    Some(Value::Enum {
                        type_name: name[0].clone(),
                        variant: name[1].clone(),
                        fields: BTreeMap::new(),
                    })
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn call(&mut self, name: &[String], args: &[Expr], span: Span) -> Result<(), Diagnostic> {
        for a in args {
            self.expr(a)?;
        }
        if name.len() == 2 {
            if let Some(variants) = self.enums.get(&name[0]) {
                let vname = &name[1];
                let Some(vfields) = variants.get(vname) else {
                    return Err(Diagnostic::error(
                        "E0235",
                        self.file,
                        span,
                        format!("enum `{}` has no variant `{}`", name[0], vname),
                    ));
                };
                let callee = format!("{}.{}", name[0], vname);
                let slots = match_args("enum variant", &callee, vfields, args, span, self.file)?;
                for (p, slot) in vfields.iter().zip(slots) {
                    let Some(e) = slot else { continue };
                    if let Some(v) = self.static_expr_value(e) {
                        if let Err(reason) = check_value(&p.ty, v) {
                            return Err(type_error(
                                "enum variant",
                                &callee,
                                p,
                                e.span(),
                                self.file,
                                reason,
                            ));
                        }
                    }
                }
                return Ok(());
            }
        }
        let key = name.join(".");
        let Some((kind, params)) = self.sigs.get(&key) else {
            return Ok(());
        };
        let slots = match_args(kind, &key, params, args, span, self.file)?;
        for (p, slot) in params.iter().zip(slots) {
            let Some(e) = slot else { continue };
            if let Some(v) = self.static_expr_value(e) {
                if let Err(reason) = check_value(&p.ty, v) {
                    return Err(type_error(kind, &key, p, e.span(), self.file, reason));
                }
            }
        }
        Ok(())
    }

    fn struct_init(
        &mut self,
        name: &[String],
        fields: &[klx_syntax::KvPair],
        span: Span,
    ) -> Result<(), Diagnostic> {
        for kv in fields {
            self.expr(&kv.value)?;
        }
        let key = name.join(".");
        let Some(params) = self.structs.get(&key) else {
            return Ok(());
        };
        let as_args: Vec<Expr> = fields
            .iter()
            .map(|kv| Expr::NamedArg {
                name: kv.key.clone(),
                value: Box::new(kv.value.clone()),
                span: kv.span,
            })
            .collect();
        let slots = match_args("struct", &key, params, &as_args, span, self.file)?;
        for (p, slot) in params.iter().zip(slots) {
            let Some(e) = slot else { continue };
            if let Some(v) = self.static_expr_value(e) {
                if let Err(reason) = check_value(&p.ty, v) {
                    return Err(type_error("struct", &key, p, e.span(), self.file, reason));
                }
            }
        }
        Ok(())
    }

    fn stmt(&mut self, st: &klx_syntax::Stmt) -> Result<(), Diagnostic> {
        use klx_syntax::Stmt;
        match st {
            Stmt::VarDecl(v) => self.expr(&v.value),
            Stmt::Formal(f) => f.properties.iter().try_for_each(|kv| self.expr(&kv.value)),
            Stmt::Package(p) => p.properties.iter().try_for_each(|kv| self.expr(&kv.value)),
            Stmt::Dependencies(d) => d.entries.iter().try_for_each(|kv| self.expr(&kv.value)),
            Stmt::Verify(v) => v.body.iter().try_for_each(|b| self.body(b)),
            Stmt::Data(d) => d.entries.iter().try_for_each(|e| self.expr(&e.path)),
            Stmt::Compute(c) => c.body.iter().try_for_each(|b| self.body(b)),
            Stmt::Target(t) => t.body.iter().try_for_each(|b| self.body(b)),
            Stmt::ProfileDef(p) => p.body.iter().try_for_each(|b| self.body(b)),
            Stmt::For(f) => self.for_stmt(f),
            Stmt::If(i) | Stmt::When(i) => self.if_stmt(i),
            Stmt::Match(m) => self.match_stmt(m),
            Stmt::FnDef(f) => f.body.iter().try_for_each(|s| self.scoped(s)),
            Stmt::MacroDef(m) => m.body.iter().try_for_each(|s| self.scoped(s)),
            Stmt::TraitDef(tr) => tr.methods.iter().try_for_each(|m| {
                m.default_body
                    .iter()
                    .flatten()
                    .try_for_each(|s| self.scoped(s))
            }),
            Stmt::ImplDef(imp) => imp
                .methods
                .iter()
                .try_for_each(|m| m.body.iter().try_for_each(|s| self.scoped(s))),
            Stmt::Call(c) => self.call(&c.name, &c.args, c.span),
            Stmt::Return(Some(e), _) => self.expr(e),
            _ => Ok(()),
        }
    }

    fn for_stmt(&mut self, f: &klx_syntax::ForStmt) -> Result<(), Diagnostic> {
        self.expr(&f.iterable)?;
        f.body.iter().try_for_each(|s| self.scoped(s))
    }

    fn if_stmt(&mut self, i: &klx_syntax::IfStmt) -> Result<(), Diagnostic> {
        self.expr(&i.condition)?;
        i.then_branch.iter().try_for_each(|s| self.scoped(s))?;
        i.else_branch.iter().try_for_each(|s| self.scoped(s))
    }

    fn match_stmt(&mut self, m: &klx_syntax::MatchStmt) -> Result<(), Diagnostic> {
        self.expr(&m.expr)?;
        for arm in &m.arms {
            for pat in arm.patterns.iter().flatten() {
                self.match_pattern(pat)?;
            }
            arm.body.iter().try_for_each(|s| self.scoped(s))?;
        }
        Ok(())
    }

    fn match_pattern(&mut self, pat: &klx_syntax::Expr) -> Result<(), Diagnostic> {
        match pat {
            klx_syntax::Expr::Ident(_, _) => Ok(()),
            klx_syntax::Expr::List(items, _) => {
                items.iter().try_for_each(|i| self.match_pattern(i))
            }
            klx_syntax::Expr::StructInit { fields, .. } => fields
                .iter()
                .try_for_each(|kv| self.match_pattern(&kv.value)),
            klx_syntax::Expr::Call { args, .. } => args.iter().try_for_each(|a| match a {
                klx_syntax::Expr::NamedArg { value, .. } => self.match_pattern(value),
                other => self.match_pattern(other),
            }),
            other => self.expr(other),
        }
    }

    fn scoped(&mut self, s: &klx_syntax::ScopedItem) -> Result<(), Diagnostic> {
        match s {
            klx_syntax::ScopedItem::Stmt(st) => self.stmt(st),
            klx_syntax::ScopedItem::Body(b) => self.body(b),
        }
    }

    fn body(&mut self, b: &klx_syntax::BodyItem) -> Result<(), Diagnostic> {
        use klx_syntax::BodyItem;
        match b {
            BodyItem::Property(kv) => self.expr(&kv.value),
            BodyItem::NestedBlock { label, body, .. } => {
                if let Some(l) = label {
                    self.expr(l)?;
                }
                body.iter().try_for_each(|b| self.body(b))
            }
            BodyItem::For(f) => self.for_stmt(f),
            BodyItem::If(i) | BodyItem::When(i) => self.if_stmt(i),
            BodyItem::Match(m) => self.match_stmt(m),
        }
    }

    fn expr(&mut self, e: &Expr) -> Result<(), Diagnostic> {
        match e {
            Expr::Call { name, args, span } => self.call(name, args, *span),
            Expr::NamedArg { value, .. } => self.expr(value),
            Expr::Interp(parts, _) => parts.iter().try_for_each(|p| match p {
                klx_syntax::InterpPart::Expr(e) => self.expr(e),
                klx_syntax::InterpPart::Lit(_) => Ok(()),
            }),
            Expr::List(items, _) => items.iter().try_for_each(|i| self.expr(i)),
            Expr::Map(pairs, _) => pairs.iter().try_for_each(|kv| self.expr(&kv.value)),
            Expr::StructInit { name, fields, span } => self.struct_init(name, fields, *span),
            Expr::Range { start, end, .. } => {
                self.expr(start)?;
                self.expr(end)
            }
            Expr::Binary { lhs, rhs, .. } => {
                self.expr(lhs)?;
                self.expr(rhs)
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tex_balance_detects_mismatches() {
        assert!(check_tex_balance(r"\begin{theorem}x \{ y\end{theorem}").is_ok());
        assert!(check_tex_balance(r"% { comment only").is_ok());
        assert!(
            check_tex_balance(r"\frac{a}{b")
                .unwrap_err()
                .contains("unclosed")
        );
        assert!(
            check_tex_balance(r"\begin{theorem}x\end{proof}")
                .unwrap_err()
                .contains("closes")
        );
        assert!(
            check_tex_balance(r"\begin{proof}")
                .unwrap_err()
                .contains("never closed")
        );
    }

    #[test]
    fn template_body_parses_triple_braces_and_blocks() {
        let nodes =
            parse_template_body(r"\label{{{label}}}{{#if refs}}\cite{{{refs}}}{{else}}-{{/if}}")
                .unwrap();
        assert_eq!(nodes[0], Node::Text(r"\label{".into()));
        assert_eq!(nodes[1], Node::Var("label".into()));
        assert_eq!(nodes[2], Node::Text("}".into()));
        assert!(matches!(nodes[3], Node::If { .. }));
        assert!(
            parse_template_body("{{#if x}}open")
                .unwrap_err()
                .contains("never closed")
        );
        assert!(parse_template_body("{{/each}}").is_err());
    }

    #[test]
    fn labels_and_escaping() {
        assert!(is_valid_label("thm:etale-descent"));
        assert!(!is_valid_label("etale descent"));
        assert!(!is_valid_label(":x"));
        assert_eq!(escape_latex("A & B_1"), r"A \& B\_1");
    }
}
