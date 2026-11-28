use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct MacroDef {
    pub name: String,
    pub arity: usize,
    pub body: String,
}

/// Parses `\newcommand`, `\renewcommand`, and `\DeclareMathOperator` definitions
/// and expands all user macros across the LaTeX document.
pub fn extract_and_expand_macros(source: &str) -> String {
    let mut macros = BTreeMap::new();
    let mut cleaned_lines = Vec::new();

    for line in source.lines() {
        // Strip pure LaTeX comments (unescaped %)
        let uncommented = strip_line_comment(line);
        let trimmed = uncommented.trim();

        if let Some(def) = try_parse_newcommand(trimmed) {
            macros.insert(def.name.clone(), def);
            continue;
        }
        if let Some(def) = try_parse_declare_math_operator(trimmed) {
            macros.insert(def.name.clone(), def);
            continue;
        }
        cleaned_lines.push(uncommented);
    }

    let joined = cleaned_lines.join("\n");
    expand_macros_in_text(&joined, &macros, 0)
}

fn strip_line_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'%' && (i == 0 || bytes[i - 1] != b'\\') {
            return line[..i].to_string();
        }
    }
    line.to_string()
}

fn try_parse_newcommand(line: &str) -> Option<MacroDef> {
    let rest = line
        .strip_prefix("\\newcommand")
        .or_else(|| line.strip_prefix("\\renewcommand"))?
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

    let (body, _) = read_braced(cursor)?;
    Some(MacroDef { name, arity, body })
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
        arity: 0,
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
                    let mut args = Vec::with_capacity(def.arity);
                    let mut ok = true;
                    for _ in 0..def.arity {
                        let trimmed_rest = rest.trim_start();
                        if let Some((arg, after)) = read_braced(trimmed_rest) {
                            args.push(arg);
                            rest = after;
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        let mut expanded = def.body.clone();
                        for (idx, arg) in args.iter().enumerate() {
                            let placeholder = format!("#{}", idx + 1);
                            expanded = expanded.replace(&placeholder, arg);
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
