use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgSpec {
    Mandatory,                // m -> {arg}
    Optional(Option<String>), // o or O{default} -> [arg]
    Star,                     // s -> optional *
}

#[derive(Debug, Clone)]
pub struct MacroDef {
    pub name: String,
    pub specs: Vec<ArgSpec>,
    pub body: String,
}

/// Parses and expands:
/// - `\newcommand`, `\renewcommand`, `\providecommand` (with optional default value `\newcommand{\foo}[2][default]{...}`)
/// - `xparse` commands: `\NewDocumentCommand`, `\RenewDocumentCommand`, `\ProvideDocumentCommand`, `\DeclareDocumentCommand` (`m`, `o`, `O{def}`, `s`, `\IfBooleanTF`, `\IfValueTF`)
/// - `mathtools` paired delimiters: `\DeclarePairedDelimiter{\norm}{\lVert}{\rVert}` (including starred auto-scaling `\norm*{x}`)
/// - `\DeclareMathOperator` and `\DeclareMathOperator*`
/// - Conditional compilation: `\begin{comment}...\end{comment}`, `\newboolean`, `\setboolean`, `\ifthenelse`, `\iftrue`/`\iffalse`, and `\includeonly`
pub fn extract_and_expand_macros(source: &str) -> String {
    let without_comments_env = strip_comment_environments(source);
    let mut macros = BTreeMap::new();
    let mut booleans: BTreeMap<String, bool> = BTreeMap::new();
    let mut include_only: Option<BTreeSet<String>> = None;
    let mut cleaned_lines = Vec::new();

    for line in without_comments_env.lines() {
        let uncommented = strip_line_comment(line);
        let trimmed = uncommented.trim();

        if let Some(only_set) = try_parse_includeonly(trimmed) {
            include_only = Some(only_set);
            continue;
        }
        if try_parse_boolean_decl(trimmed, &mut booleans) {
            continue;
        }
        if let Some(def) = try_parse_newcommand(trimmed) {
            macros.insert(def.name.clone(), def);
            continue;
        }
        if let Some(def) = try_parse_xparse_command(trimmed) {
            macros.insert(def.name.clone(), def);
            continue;
        }
        if let Some((base_def, star_def)) = try_parse_paired_delimiter(trimmed) {
            macros.insert(base_def.name.clone(), base_def);
            macros.insert(star_def.name.clone(), star_def);
            continue;
        }
        if let Some(def) = try_parse_declare_math_operator(trimmed) {
            macros.insert(def.name.clone(), def);
            continue;
        }
        cleaned_lines.push(uncommented);
    }

    let joined = cleaned_lines.join("\n");
    let cond_evaluated =
        evaluate_conditionals_and_includes(&joined, &booleans, include_only.as_ref());
    expand_macros_in_text(&cond_evaluated, &macros, 0)
}

fn strip_comment_environments(src: &str) -> String {
    let mut out = src.to_string();

    // 1. Strip LaTeX `\begin{comment} ... \end{comment}`
    while let Some(start) = out.find("\\begin{comment}") {
        if let Some(end_rel) = out[start..].find("\\end{comment}") {
            out.replace_range(start..start + end_rel + "\\end{comment}".len(), "");
        } else {
            out.truncate(start);
            break;
        }
    }

    // 2. Strip HTML/Markdown `<!-- ... -->` block comments
    while let Some(start) = out.find("<!--") {
        if let Some(end_rel) = out[start + 4..].find("-->") {
            out.replace_range(start..start + 4 + end_rel + 3, "");
        } else {
            out.truncate(start);
            break;
        }
    }

    // 3. Strip nested C/Rust-style `/* ... /* nested */ ... */` block comments
    strip_nested_c_block_comments(&out)
}

fn strip_nested_c_block_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut depth = 0usize;

    while i < len {
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth += 1;
            i += 2;
            continue;
        }
        if depth > 0 {
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn strip_line_comment(line: &str) -> String {
    let trimmed = line.trim_start();
    // Preserve internal Kollyx formal coverage/badge directives for `packages::preprocess_packages`
    if trimmed.starts_with("% \\klxformal") {
        return line.to_string();
    }

    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        // LaTeX `%` line comment (ignoring escaped `\%`)
        if bytes[i] == b'%' && !is_escaped_byte(bytes, i) {
            return line[..i].to_string();
        }
        // C/Rust `//` line comment (ignoring URL schemes `https://` and LaTeX `\\`)
        if i + 1 < bytes.len()
            && bytes[i] == b'/'
            && bytes[i + 1] == b'/'
            && (i == 0 || (bytes[i - 1] != b':' && bytes[i - 1] != b'\\'))
        {
            return line[..i].to_string();
        }
    }
    line.to_string()
}

fn is_escaped_byte(bytes: &[u8], idx: usize) -> bool {
    let mut bs = 0usize;
    let mut j = idx;
    while j > 0 && bytes[j - 1] == b'\\' {
        bs += 1;
        j -= 1;
    }
    bs % 2 == 1
}

fn try_parse_includeonly(line: &str) -> Option<BTreeSet<String>> {
    let rest = line.strip_prefix("\\includeonly")?.trim_start();
    let (list_str, _) = read_braced(rest)?;
    let set = list_str
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    Some(set)
}

fn try_parse_boolean_decl(line: &str, booleans: &mut BTreeMap<String, bool>) -> bool {
    if let Some(rest) = line.strip_prefix("\\newboolean") {
        if let Some((name, _)) = read_braced(rest.trim_start()) {
            booleans.insert(name.trim().to_string(), false);
            return true;
        }
    }
    if let Some(rest) = line.strip_prefix("\\setboolean") {
        if let Some((name, after1)) = read_braced(rest.trim_start()) {
            if let Some((val, _)) = read_braced(after1.trim_start()) {
                booleans.insert(
                    name.trim().to_string(),
                    val.trim().eq_ignore_ascii_case("true"),
                );
                return true;
            }
        }
    }
    false
}

fn evaluate_conditionals_and_includes(
    text: &str,
    booleans: &BTreeMap<String, bool>,
    include_only: Option<&BTreeSet<String>>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    let bytes = text.as_bytes();

    while pos < bytes.len() {
        if bytes[pos] == b'\\' {
            let rest = &text[pos..];

            // \include{chapter_name} filtered by \includeonly
            if let Some(after_inc) = rest.strip_prefix("\\include") {
                if !after_inc.starts_with("only") && !after_inc.starts_with("graphics") {
                    if let Some((target, after)) = read_braced(after_inc.trim_start()) {
                        let t_name = target.trim();
                        if let Some(allowed) = include_only {
                            if !allowed.contains(t_name) {
                                pos = text.len() - after.len();
                                continue;
                            }
                        }
                    }
                }
            }

            // \ifthenelse{cond}{then}{else}
            if let Some(after_ite) = rest.strip_prefix("\\ifthenelse") {
                if let Some((cond_str, a1)) = read_braced(after_ite.trim_start()) {
                    if let Some((then_branch, a2)) = read_braced(a1.trim_start()) {
                        if let Some((else_branch, a3)) = read_braced(a2.trim_start()) {
                            let cond_val = eval_ifthen_condition(cond_str.trim(), booleans);
                            out.push_str(if cond_val { &then_branch } else { &else_branch });
                            pos = text.len() - a3.len();
                            continue;
                        }
                    }
                }
            }

            // \iftrue ... \else ... \fi and \iffalse ... \else ... \fi
            for (prefix, take_first) in [("\\iftrue", true), ("\\iffalse", false)] {
                if let Some(after_if) = rest.strip_prefix(prefix) {
                    if let Some(fi_rel) = after_if.find("\\fi") {
                        let block = &after_if[..fi_rel];
                        let chosen = if let Some(else_rel) = block.find("\\else") {
                            if take_first {
                                &block[..else_rel]
                            } else {
                                &block[else_rel + 5..]
                            }
                        } else if take_first {
                            block
                        } else {
                            ""
                        };
                        out.push_str(chosen.trim());
                        pos += prefix.len() + fi_rel + 3;
                        break;
                    }
                }
            }
            if pos < bytes.len() && text.len() - pos != rest.len() {
                continue;
            }
        }

        let ch = text[pos..].chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }

    out
}

fn eval_ifthen_condition(cond: &str, booleans: &BTreeMap<String, bool>) -> bool {
    if let Some(after_b) = cond.strip_prefix("\\boolean") {
        if let Some((bname, _)) = read_braced(after_b.trim_start()) {
            return booleans.get(bname.trim()).copied().unwrap_or(false);
        }
    }
    if let Some(after_eq) = cond.strip_prefix("\\equal") {
        if let Some((lhs, a1)) = read_braced(after_eq.trim_start()) {
            if let Some((rhs, _)) = read_braced(a1.trim_start()) {
                return lhs.trim() == rhs.trim();
            }
        }
    }
    cond.contains("true")
}

fn try_parse_newcommand(line: &str) -> Option<MacroDef> {
    let rest = line
        .strip_prefix("\\newcommand")
        .or_else(|| line.strip_prefix("\\renewcommand"))
        .or_else(|| line.strip_prefix("\\providecommand"))?
        .trim_start()
        .trim_start_matches('*')
        .trim_start();

    let (name_raw, after_name) = read_braced(rest)?;
    let name = name_raw.trim().trim_start_matches('\\').to_string();
    let mut cursor = after_name.trim_start();

    let mut arity = 0usize;
    if cursor.starts_with('[') {
        if let Some(close) = cursor.find(']') {
            arity = cursor[1..close].trim().parse().unwrap_or(0);
            cursor = cursor[close + 1..].trim_start();
        }
    }

    let mut default_first: Option<String> = None;
    if cursor.starts_with('[') {
        if let Some(close) = cursor.find(']') {
            default_first = Some(cursor[1..close].to_string());
            cursor = cursor[close + 1..].trim_start();
        }
    }

    let (body, _) = read_braced(cursor)?;
    let mut specs = Vec::with_capacity(arity);
    for i in 0..arity {
        if i == 0 && default_first.is_some() {
            specs.push(ArgSpec::Optional(default_first.clone()));
        } else {
            specs.push(ArgSpec::Mandatory);
        }
    }
    Some(MacroDef { name, specs, body })
}

/// Parses `xparse` declarations: `\NewDocumentCommand{\foo}{s O{default} m}{...}`
fn try_parse_xparse_command(line: &str) -> Option<MacroDef> {
    let rest = line
        .strip_prefix("\\NewDocumentCommand")
        .or_else(|| line.strip_prefix("\\RenewDocumentCommand"))
        .or_else(|| line.strip_prefix("\\ProvideDocumentCommand"))
        .or_else(|| line.strip_prefix("\\DeclareDocumentCommand"))?
        .trim_start();

    let (name_raw, after_name) = read_braced(rest)?;
    let name = name_raw.trim().trim_start_matches('\\').to_string();
    let (spec_str, after_spec) = read_braced(after_name.trim_start())?;
    let (body, _) = read_braced(after_spec.trim_start())?;

    let specs = parse_xparse_arg_specs(&spec_str);
    Some(MacroDef { name, specs, body })
}

fn parse_xparse_arg_specs(spec_str: &str) -> Vec<ArgSpec> {
    let mut specs = Vec::new();
    let mut pos = 0usize;
    let bytes = spec_str.as_bytes();

    while pos < bytes.len() {
        let ch = bytes[pos];
        match ch {
            b'm' => {
                specs.push(ArgSpec::Mandatory);
                pos += 1;
            }
            b'o' => {
                specs.push(ArgSpec::Optional(None));
                pos += 1;
            }
            b's' => {
                specs.push(ArgSpec::Star);
                pos += 1;
            }
            b'O' => {
                pos += 1;
                let rem = spec_str[pos..].trim_start();
                if let Some((def_val, after)) = read_braced(rem) {
                    specs.push(ArgSpec::Optional(Some(def_val)));
                    pos = spec_str.len() - after.len();
                } else {
                    specs.push(ArgSpec::Optional(None));
                }
            }
            _ => {
                pos += 1;
            }
        }
    }
    specs
}

/// Parses `\DeclarePairedDelimiter{\norm}{\lVert}{\rVert}` into both `\norm{x}` and `\norm*{x}`.
fn try_parse_paired_delimiter(line: &str) -> Option<(MacroDef, MacroDef)> {
    let rest = line.strip_prefix("\\DeclarePairedDelimiter")?.trim_start();
    let (name_raw, a1) = read_braced(rest)?;
    let (left_d, a2) = read_braced(a1.trim_start())?;
    let (right_d, _) = read_braced(a2.trim_start())?;

    let name = name_raw.trim().trim_start_matches('\\').to_string();
    let l = left_d.trim();
    let r = right_d.trim();

    let base_def = MacroDef {
        name: name.clone(),
        specs: vec![ArgSpec::Star, ArgSpec::Optional(None), ArgSpec::Mandatory],
        body: format!("\\left{} #3 \\right{}", l, r),
    };
    let star_def = MacroDef {
        name: format!("{}*", name),
        specs: vec![ArgSpec::Mandatory],
        body: format!("\\left{} #1 \\right{}", l, r),
    };
    Some((base_def, star_def))
}

fn try_parse_declare_math_operator(line: &str) -> Option<MacroDef> {
    let rest = line
        .strip_prefix("\\DeclareMathOperator*")
        .or_else(|| line.strip_prefix("\\DeclareMathOperator"))?
        .trim_start();
    let (name_raw, after_name) = read_braced(rest)?;
    let name = name_raw.trim().trim_start_matches('\\').to_string();
    let (op_text, _) = read_braced(after_name.trim_start())?;
    Some(MacroDef {
        name,
        specs: Vec::new(),
        body: format!("\\operatorname{{{}}}", op_text.trim()),
    })
}

fn expand_macros_in_text(text: &str, macros: &BTreeMap<String, MacroDef>, depth: usize) -> String {
    if depth > 8 || macros.is_empty() {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let cmd_start = i + 1;
            let mut cmd_end = cmd_start;
            while cmd_end < bytes.len() && bytes[cmd_end].is_ascii_alphabetic() {
                cmd_end += 1;
            }
            if cmd_end > cmd_start {
                let cmd_name = &text[cmd_start..cmd_end];
                if let Some(def) = macros.get(cmd_name) {
                    let mut rest = &text[cmd_end..];
                    let mut args: Vec<Option<String>> = Vec::with_capacity(def.specs.len());
                    let mut ok = true;

                    for spec in &def.specs {
                        let trimmed_rest = rest.trim_start();
                        match spec {
                            ArgSpec::Star => {
                                if let Some(after_star) = trimmed_rest.strip_prefix('*') {
                                    args.push(Some("*".to_string()));
                                    rest = after_star;
                                } else {
                                    args.push(None);
                                }
                            }
                            ArgSpec::Optional(default_val) => {
                                if trimmed_rest.starts_with('[') {
                                    if let Some(close) = trimmed_rest.find(']') {
                                        args.push(Some(trimmed_rest[1..close].to_string()));
                                        rest = &trimmed_rest[close + 1..];
                                    } else {
                                        args.push(default_val.clone());
                                    }
                                } else {
                                    args.push(default_val.clone());
                                }
                            }
                            ArgSpec::Mandatory => {
                                if let Some((arg, after)) = read_braced(trimmed_rest) {
                                    args.push(Some(arg));
                                    rest = after;
                                } else {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                    }

                    if ok {
                        let mut expanded = evaluate_xparse_conditionals(&def.body, &args);
                        for (idx, arg_opt) in args.iter().enumerate() {
                            let placeholder = format!("#{}", idx + 1);
                            let val = arg_opt.as_deref().unwrap_or("");
                            expanded = expanded.replace(&placeholder, val);
                        }
                        let recursive = expand_macros_in_text(&expanded, macros, depth + 1);
                        out.push_str(&recursive);
                        i = text.len() - rest.len();
                        continue;
                    }
                }
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn evaluate_xparse_conditionals(body: &str, args: &[Option<String>]) -> String {
    let mut out = body.to_string();
    for cmd in ["\\IfBooleanTF", "\\IfValueTF"] {
        while let Some(pos) = out.find(cmd) {
            let after = &out[pos + cmd.len()..];
            if let Some((arg_ref, a1)) = read_braced(after.trim_start()) {
                if let Some((t_branch, a2)) = read_braced(a1.trim_start()) {
                    if let Some((f_branch, a3)) = read_braced(a2.trim_start()) {
                        let idx = arg_ref
                            .trim()
                            .trim_start_matches('#')
                            .parse::<usize>()
                            .unwrap_or(1)
                            .saturating_sub(1);
                        let is_present = args.get(idx).and_then(|o| o.as_ref()).is_some();
                        let replacement = if is_present { t_branch } else { f_branch };
                        let end_pos = out.len() - a3.len();
                        out.replace_range(pos..end_pos, &replacement);
                        continue;
                    }
                }
            }
            break;
        }
    }
    out
}

pub fn read_braced(s: &str) -> Option<(String, &str)> {
    if !s.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return Some((s[1..idx].to_string(), &s[idx + 1..]));
            }
        }
    }
    None
}
