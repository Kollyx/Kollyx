//! Built-in Language Server Protocol (`kollyx lsp`) over stdio JSON-RPC 2.0.
//!
//! Supports `.klx` (including `trait`, `impl`, `profile`/`use`, `struct`, `enum`,
//! and `.kxp` typed bridge imports) and `.kxp` (including `infixl`/`infixr`/
//! `infix`/`prefix`/`notation`, kernel-checked diagnostics, and hover types).

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use klx_eval::{EvalContext, Evaluator};
use klx_syntax::{Lexer, Parser, Stmt};

use crate::json_escape;

#[derive(Default)]
struct LspState {
    docs: BTreeMap<String, String>,
    diag_cache: BTreeMap<String, (String, Vec<String>)>,
    shutdown_requested: bool,
}

pub fn run_lsp_stdio() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());
    let mut state = LspState::default();

    loop {
        let msg = match read_lsp_message(&mut reader) {
            Ok(Some(m)) => m,
            Ok(None) => break,
            Err(_) => break,
        };
        let Some(obj) = JsonVal::parse(&msg).ok().and_then(|v| v.into_obj()) else {
            continue;
        };
        let id = obj.get("id").cloned();
        let method = obj
            .get("method")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let params = obj.get("params");

        let should_exit = handle_rpc_message(&mut state, id, method, params, &mut writer);
        let _ = writer.flush();
        if should_exit {
            break;
        }
    }
    0
}

fn read_lsp_message<R: BufRead + Read>(reader: &mut R) -> io::Result<Option<String>> {
    let mut content_len: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_len = rest.trim().parse::<usize>().ok();
        }
    }
    let Some(len) = content_len else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn write_lsp_message<W: Write>(writer: &mut W, payload: &str) -> io::Result<()> {
    write!(
        writer,
        "Content-Length: {}\r\n\r\n{}",
        payload.len(),
        payload
    )
}

fn handle_rpc_message<W: Write>(
    state: &mut LspState,
    id: Option<JsonVal>,
    method: &str,
    params: Option<&JsonVal>,
    writer: &mut W,
) -> bool {
    match method {
        "initialize" => {
            let result = concat!(
                r#"{"capabilities":{"textDocumentSync":2,"#,
                r#""completionProvider":{"triggerCharacters":[".",":","@"]},"#,
                r#""hoverProvider":true,"#,
                r#""definitionProvider":true,"#,
                r#""codeActionProvider":true,"#,
                r#""documentSymbolProvider":true,"#,
                r#""documentFormattingProvider":true},"#,
                r#""serverInfo":{"name":"kollyx-lsp","version":"0.1.0"}}"#
            );
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{}}}"#,
                        id_val.to_json(),
                        result
                    ),
                );
            }
        }
        "shutdown" => {
            state.shutdown_requested = true;
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":null}}"#,
                        id_val.to_json()
                    ),
                );
            }
        }
        "exit" => return true,
        "textDocument/didOpen" => {
            if let Some(td) = params.and_then(|p| p.get("textDocument"))
                && let (Some(uri), Some(text)) = (
                    td.get("uri").and_then(|v| v.as_str()),
                    td.get("text").and_then(|v| v.as_str()),
                )
            {
                state.docs.insert(uri.to_string(), text.to_string());
                publish_diagnostics_cached(state, writer, uri, text);
            }
        }
        "textDocument/didChange" => {
            if let Some(p) = params
                && let Some(uri) = p
                    .get("textDocument")
                    .and_then(|td| td.get("uri"))
                    .and_then(|v| v.as_str())
                && let Some(changes) = p.get("contentChanges").and_then(|c| c.as_arr())
            {
                let mut doc = state.docs.get(uri).cloned().unwrap_or_default();
                apply_content_changes(&mut doc, changes);
                state.docs.insert(uri.to_string(), doc.clone());
                publish_diagnostics_cached(state, writer, uri, &doc);
            }
        }
        "textDocument/didClose" => {
            if let Some(uri) = params
                .and_then(|p| p.get("textDocument"))
                .and_then(|td| td.get("uri"))
                .and_then(|v| v.as_str())
            {
                state.docs.remove(uri);
                state.diag_cache.remove(uri);
            }
        }
        "textDocument/completion" => {
            let items_json = params
                .and_then(|p| p.get("textDocument"))
                .and_then(|td| td.get("uri"))
                .and_then(|v| v.as_str())
                .and_then(|uri| state.docs.get(uri).map(|text| complete_document(uri, text)))
                .unwrap_or_else(|| "[]".to_string());
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{}}}"#,
                        id_val.to_json(),
                        items_json
                    ),
                );
            }
        }
        "textDocument/hover" => {
            let hover_json = params
                .and_then(|p| {
                    let uri = p.get("textDocument")?.get("uri")?.as_str()?;
                    let line = p.get("position")?.get("line")?.as_u64()? as usize;
                    let ch = p.get("position")?.get("character")?.as_u64()? as usize;
                    let text = state.docs.get(uri)?;
                    hover_document(uri, text, line, ch)
                })
                .unwrap_or_else(|| "null".to_string());
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{}}}"#,
                        id_val.to_json(),
                        hover_json
                    ),
                );
            }
        }
        "textDocument/definition" => {
            let def_json = params
                .and_then(|p| {
                    let uri = p.get("textDocument")?.get("uri")?.as_str()?;
                    let line = p.get("position")?.get("line")?.as_u64()? as usize;
                    let ch = p.get("position")?.get("character")?.as_u64()? as usize;
                    let text = state.docs.get(uri)?;
                    goto_definition(uri, text, line, ch)
                })
                .unwrap_or_else(|| "null".to_string());
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{}}}"#,
                        id_val.to_json(),
                        def_json
                    ),
                );
            }
        }
        "textDocument/codeAction" => {
            let actions_json = params
                .and_then(|p| {
                    let uri = p.get("textDocument")?.get("uri")?.as_str()?;
                    let text = state.docs.get(uri)?;
                    Some(code_actions_for_request(uri, text, p))
                })
                .unwrap_or_else(|| "[]".to_string());
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{}}}"#,
                        id_val.to_json(),
                        actions_json
                    ),
                );
            }
        }
        "kollyx/goal" | "$/kollyx/goal" => {
            let goal_json = params
                .and_then(|p| {
                    let uri = p.get("textDocument")?.get("uri")?.as_str()?;
                    let line = p.get("position")?.get("line")?.as_u64()? as usize;
                    let ch = p.get("position")?.get("character")?.as_u64()? as usize;
                    let text = state.docs.get(uri)?;
                    goal_at_cursor(uri, text, line, ch)
                })
                .unwrap_or_else(|| "null".to_string());
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{}}}"#,
                        id_val.to_json(),
                        goal_json
                    ),
                );
            }
        }
        "textDocument/documentSymbol" => {
            let syms_json = params
                .and_then(|p| p.get("textDocument"))
                .and_then(|td| td.get("uri"))
                .and_then(|v| v.as_str())
                .and_then(|uri| state.docs.get(uri).map(|text| document_symbols(uri, text)))
                .unwrap_or_else(|| "[]".to_string());
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{}}}"#,
                        id_val.to_json(),
                        syms_json
                    ),
                );
            }
        }
        "textDocument/formatting" => {
            let edits_json = params
                .and_then(|p| p.get("textDocument"))
                .and_then(|td| td.get("uri"))
                .and_then(|v| v.as_str())
                .and_then(|uri| state.docs.get(uri).map(|text| format_document(uri, text)))
                .unwrap_or_else(|| "[]".to_string());
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{}}}"#,
                        id_val.to_json(),
                        edits_json
                    ),
                );
            }
        }
        _ => {
            if let Some(id_val) = id {
                let _ = write_lsp_message(
                    writer,
                    &format!(
                        r#"{{"jsonrpc":"2.0","id":{},"error":{{"code":-32601,"message":"method not found"}}}}"#,
                        id_val.to_json()
                    ),
                );
            }
        }
    }
    false
}

fn uri_to_path(uri: &str) -> PathBuf {
    let raw = uri
        .strip_prefix("file:///")
        .or_else(|| uri.strip_prefix("file://"));
    match raw {
        Some(p) => PathBuf::from(p.replace("%3A", ":").replace("%20", " ")),
        None => PathBuf::from(uri),
    }
}

fn offset_to_lsp_pos(text: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(text.len());
    let prefix = &text[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count();
    let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = text[line_start..clamped].chars().count();
    (line, col)
}

fn lsp_pos_to_offset(text: &str, line: usize, character: usize) -> usize {
    let mut cur_line = 0usize;
    let mut line_start = 0usize;
    for (idx, ch) in text.char_indices() {
        if cur_line == line {
            break;
        }
        if ch == '\n' {
            cur_line += 1;
            line_start = idx + 1;
        }
    }
    if cur_line < line {
        return text.len();
    }
    let mut offset = line_start;
    for (col, (idx, _)) in text[line_start..].char_indices().enumerate() {
        if col >= character {
            return line_start + idx;
        }
        offset = line_start + idx;
    }
    offset.max(line_start)
}

fn word_at_position(text: &str, line: usize, character: usize) -> Option<String> {
    let off = lsp_pos_to_offset(text, line, character);
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'.';
    let mut start = off.min(bytes.len());
    while start > 0 && is_word(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = off.min(bytes.len());
    while end < bytes.len() && is_word(bytes[end]) {
        end += 1;
    }
    if start < end {
        Some(text[start..end].to_string())
    } else {
        None
    }
}

fn diag_json(
    text: &str,
    start_off: usize,
    end_off: usize,
    severity: u8,
    code: &str,
    message: &str,
) -> String {
    let (sl, sc) = offset_to_lsp_pos(text, start_off);
    let (el, ec) = offset_to_lsp_pos(text, end_off.max(start_off));
    format!(
        r#"{{"range":{{"start":{{"line":{sl},"character":{sc}}},"end":{{"line":{el},"character":{ec}}}}},"severity":{severity},"code":"{}","source":"kollyx","message":"{}"}}"#,
        json_escape(code),
        json_escape(message)
    )
}

fn collect_diagnostics(uri: &str, text: &str) -> Vec<String> {
    let path = uri_to_path(uri);
    let file_str = path.to_string_lossy().to_string();
    let mut diags = Vec::new();

    if path.extension().and_then(|e| e.to_str()) == Some("kxp") {
        let mut session = klx_proof::Session::new();
        let (_checked, errors) = session.check_all(text);
        for err in errors {
            diags.push(diag_json(
                text,
                err.span.start,
                err.span.end,
                1,
                "KXP",
                &err.message,
            ));
        }
        for w in session.warnings() {
            diags.push(diag_json(
                text,
                w.span.start,
                w.span.end,
                2,
                w.code,
                &w.message,
            ));
        }
        return diags;
    }

    if path.extension().and_then(|e| e.to_str()) == Some("klx") {
        let tokens = match Lexer::new(text, &file_str).tokenize() {
            Ok(t) => t,
            Err(e) => {
                diags.push(diag_json(
                    text,
                    e.span.start,
                    e.span.end,
                    1,
                    e.code,
                    &e.message,
                ));
                return diags;
            }
        };
        let program = match Parser::new(tokens, &file_str)
            .with_source(text)
            .parse_program()
        {
            Ok(p) => p,
            Err(e) => {
                diags.push(diag_json(
                    text,
                    e.span.start,
                    e.span.end,
                    1,
                    e.code,
                    &e.message,
                ));
                return diags;
            }
        };
        if let Err(e) = klx_eval::typed::static_check_program(&program, &file_str) {
            diags.push(diag_json(
                text,
                e.span.start,
                e.span.end,
                1,
                e.code,
                &e.message,
            ));
            return diags;
        }
        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let ctx = EvalContext {
            disable_compute: true,
            ..EvalContext::default()
        };
        let mut ev = Evaluator::new(ctx, base_dir, &file_str);
        for st in &program.statements {
            if let Err(e) = ev.eval_stmt(st, None) {
                diags.push(diag_json(
                    text,
                    e.span.start,
                    e.span.end,
                    1,
                    e.code,
                    &e.message,
                ));
                break;
            }
        }
        if !ev.plan.verify_suites.is_empty() {
            let cas = klx_analyze::run_symbolic_verifications(&ev.plan, &file_str);
            for d in &cas.diagnostics {
                diags.push(diag_json(
                    text,
                    d.span.start,
                    d.span.end,
                    1,
                    d.code,
                    &d.message,
                ));
            }
        }
    }

    diags
}

fn apply_content_changes(doc: &mut String, changes: &[JsonVal]) {
    for change in changes {
        let Some(new_text) = change.get("text").and_then(|v| v.as_str()) else {
            continue;
        };
        if let Some(range) = change.get("range")
            && let (Some(sl), Some(sc), Some(el), Some(ec)) = (
                range
                    .get("start")
                    .and_then(|p| p.get("line"))
                    .and_then(|v| v.as_u64()),
                range
                    .get("start")
                    .and_then(|p| p.get("character"))
                    .and_then(|v| v.as_u64()),
                range
                    .get("end")
                    .and_then(|p| p.get("line"))
                    .and_then(|v| v.as_u64()),
                range
                    .get("end")
                    .and_then(|p| p.get("character"))
                    .and_then(|v| v.as_u64()),
            )
        {
            let start_off = lsp_pos_to_offset(doc, sl as usize, sc as usize);
            let end_off = lsp_pos_to_offset(doc, el as usize, ec as usize).max(start_off);
            if start_off <= doc.len() && end_off <= doc.len() {
                doc.replace_range(start_off..end_off, new_text);
            }
        } else {
            *doc = new_text.to_string();
        }
    }
}

fn publish_diagnostics_cached<W: Write>(
    state: &mut LspState,
    writer: &mut W,
    uri: &str,
    text: &str,
) {
    let digest = klx_eval::blake3::blake3_hex(text.as_bytes());
    let diags = if let Some((cached_hash, cached_diags)) = state.diag_cache.get(uri)
        && cached_hash == &digest
    {
        cached_diags.clone()
    } else {
        let computed = collect_diagnostics(uri, text);
        state
            .diag_cache
            .insert(uri.to_string(), (digest, computed.clone()));
        computed
    };
    let payload = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{{"uri":"{}","diagnostics":[{}]}}}}"#,
        json_escape(uri),
        diags.join(",")
    );
    let _ = write_lsp_message(writer, &payload);
}

fn complete_document(uri: &str, text: &str) -> String {
    let path = uri_to_path(uri);
    let mut items = Vec::new();

    if path.extension().and_then(|e| e.to_str()) == Some("kxp") {
        for kw in [
            "import",
            "data",
            "define",
            "claim",
            "assume",
            "structure",
            "class",
            "instance",
            "primitive",
            "mutual",
            "pub",
            "infixl",
            "infixr",
            "infix",
            "prefix",
            "notation",
            "let",
            "have",
            "match",
            "fn",
            "given",
            "Prop",
            "Type",
            "Sort",
        ] {
            items.push(format!(r#"{{"label":"{}","kind":14}}"#, json_escape(kw)));
        }
        if let Ok(decls) = klx_proof::syntax::parse(text) {
            for d in decls {
                items.push(format!(
                    r#"{{"label":"{}","kind":3}}"#,
                    json_escape(&d.name)
                ));
            }
        }
        return format!("[{}]", items.join(","));
    }

    for kw in [
        "import",
        "from",
        "as",
        "pub",
        "let",
        "fn",
        "macro",
        "template",
        "struct",
        "enum",
        "trait",
        "impl",
        "for",
        "profile",
        "use",
        "paper",
        "exam",
        "slides",
        "extract",
        "anthology",
        "prelude",
        "sources",
        "data",
        "compute",
        "when",
        "match",
        "if",
        "else",
        "return",
        "@verify",
        "@check_eq",
        "@formal",
    ] {
        items.push(format!(r#"{{"label":"{}","kind":14}}"#, json_escape(kw)));
    }

    let file_str = path.to_string_lossy().to_string();
    if let Ok(tokens) = Lexer::new(text, &file_str).tokenize()
        && let Ok(prog) = Parser::new(tokens, &file_str)
            .with_source(text)
            .parse_program()
    {
        for st in &prog.statements {
            match st {
                Stmt::StructDef(s) => {
                    items.push(format!(
                        r#"{{"label":"{}","kind":22}}"#,
                        json_escape(&s.name)
                    ));
                }
                Stmt::EnumDef(e) => {
                    items.push(format!(
                        r#"{{"label":"{}","kind":13}}"#,
                        json_escape(&e.name)
                    ));
                }
                Stmt::TraitDef(t) => {
                    items.push(format!(
                        r#"{{"label":"{}","kind":8}}"#,
                        json_escape(&t.name)
                    ));
                }
                Stmt::ImplDef(i) => {
                    for m in &i.methods {
                        items.push(format!(
                            r#"{{"label":"{}","kind":2}}"#,
                            json_escape(&m.name)
                        ));
                    }
                }
                Stmt::ProfileDef(p) => {
                    items.push(format!(
                        r#"{{"label":"{}","kind":9}}"#,
                        json_escape(&p.name)
                    ));
                }
                Stmt::FnDef(f) => {
                    items.push(format!(
                        r#"{{"label":"{}","kind":3}}"#,
                        json_escape(&f.name)
                    ));
                }
                Stmt::TemplateDef(t) => {
                    items.push(format!(
                        r#"{{"label":"{}","kind":15}}"#,
                        json_escape(&t.name)
                    ));
                }
                Stmt::VarDecl(v) => {
                    items.push(format!(
                        r#"{{"label":"{}","kind":6}}"#,
                        json_escape(&v.name)
                    ));
                }
                _ => {}
            }
        }
    }

    format!("[{}]", items.join(","))
}

fn hover_document(uri: &str, text: &str, line: usize, ch: usize) -> Option<String> {
    let path = uri_to_path(uri);
    let offset = lsp_pos_to_offset(text, line, ch);
    let word = word_at_position(text, line, ch);

    if path.extension().and_then(|e| e.to_str()) == Some("kxp") {
        let mut session = klx_proof::Session::new();
        let _ = session.check_all(text);
        let mut sections = Vec::new();
        if let Some(ref w) = word
            && let Some(ty) = session.decl_type_text(w)
        {
            sections.push(format!("```kxp\n{w} : {ty}\n```"));
        }
        if let Some(goal) = session.goal_at(offset) {
            let mut block = String::new();
            for (h_name, h_ty) in &goal.hypotheses {
                block.push_str(&format!("{h_name} : {h_ty}\n"));
            }
            block.push_str(&format!("⊢ {}", goal.target));
            sections.push(format!("**Proof state**\n```kxp\n{block}\n```"));
        }
        if !sections.is_empty() {
            let md = sections.join("\n\n");
            return Some(format!(
                r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
                json_escape(&md)
            ));
        }
        return None;
    }

    let word = word?;

    let file_str = path.to_string_lossy().to_string();
    let tokens = Lexer::new(text, &file_str).tokenize().ok()?;
    let prog = Parser::new(tokens, &file_str)
        .with_source(text)
        .parse_program()
        .ok()?;
    let bare = word.rsplit('.').next().unwrap_or(&word);

    for st in &prog.statements {
        match st {
            Stmt::TraitDef(t) if t.name == bare => {
                let sigs = t
                    .methods
                    .iter()
                    .map(|m| {
                        format!(
                            "  fn {}({})",
                            m.name,
                            m.params
                                .iter()
                                .map(|p| p.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let md = format!("```klx\ntrait {} {{\n{}\n}}\n```", t.name, sigs);
                return Some(format!(
                    r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
                    json_escape(&md)
                ));
            }
            Stmt::ProfileDef(p) if p.name == bare => {
                let parents = if p.parents.is_empty() {
                    String::new()
                } else {
                    format!(
                        " use {}",
                        p.parents
                            .iter()
                            .map(|ps| ps.join("."))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                let md = format!("```klx\nprofile {}{}\n```", p.name, parents);
                return Some(format!(
                    r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
                    json_escape(&md)
                ));
            }
            Stmt::StructDef(s) if s.name == bare => {
                let md = format!("```klx\nstruct {} ({} fields)\n```", s.name, s.fields.len());
                return Some(format!(
                    r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
                    json_escape(&md)
                ));
            }
            Stmt::EnumDef(e) if e.name == bare => {
                let md = format!(
                    "```klx\nenum {} ({} variants)\n```",
                    e.name,
                    e.variants.len()
                );
                return Some(format!(
                    r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
                    json_escape(&md)
                ));
            }
            Stmt::FnDef(f) if f.name == bare => {
                let ret = f
                    .return_ty
                    .as_ref()
                    .map(|r| format!(": {r}"))
                    .unwrap_or_default();
                let md = format!(
                    "```klx\nfn {}({}){ret}\n```",
                    f.name,
                    f.params
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                return Some(format!(
                    r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
                    json_escape(&md)
                ));
            }
            Stmt::ImplDef(i) => {
                if let Some(m) = i.methods.iter().find(|m| m.name == bare) {
                    let ret = m
                        .return_ty
                        .as_ref()
                        .map(|r| format!(": {r}"))
                        .unwrap_or_default();
                    let md = format!(
                        "```klx\nimpl {} :: fn {}({}){ret}\n```",
                        i.target_type,
                        m.name,
                        m.params
                            .iter()
                            .map(|p| p.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    return Some(format!(
                        r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
                        json_escape(&md)
                    ));
                }
            }
            _ => {}
        }
    }

    // Hover inside `@verify` blocks (dimensional analysis & Symbolic CAS results)
    for st in &prog.statements {
        if let Stmt::Verify(v) = st
            && ((offset >= v.span.start && offset <= v.span.end) || v.name == bare)
        {
            let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
            let ctx = EvalContext {
                disable_compute: true,
                ..EvalContext::default()
            };
            let mut ev = Evaluator::new(ctx, base_dir, &file_str);
            for s in &prog.statements {
                let _ = ev.eval_stmt(s, None);
            }
            let cas = klx_analyze::run_symbolic_verifications(&ev.plan, &file_str);
            let suite_checks: Vec<_> = cas
                .results
                .iter()
                .filter(|r| r.suite_name == v.name)
                .collect();
            if !suite_checks.is_empty() {
                let passed = suite_checks.iter().filter(|r| r.passed).count();
                let mut lines = vec![format!(
                    "**@verify `{}`** ({}/{} passed)",
                    v.name,
                    passed,
                    suite_checks.len()
                )];
                for chk in suite_checks {
                    let mark = if chk.passed { "✓" } else { "✗" };
                    lines.push(format!(
                        "- {mark} `[{}]` **{}**: {}",
                        chk.category, chk.check_name, chk.detail
                    ));
                }
                let md = lines.join("\n");
                return Some(format!(
                    r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
                    json_escape(&md)
                ));
            }
        }
    }

    // Check imported `.kxp` symbols
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut ev = Evaluator::new(EvalContext::default(), base_dir, &file_str);
    for st in &prog.statements {
        if let Stmt::Import(imp) = st
            && imp.path.ends_with(".kxp")
        {
            let _ = ev.eval_stmt(st, None);
        }
    }
    if let Some(kf) = ev.kxp_fns.get(&word)
        && let Some(ty) = kf.session.decl_type_text(&kf.decl_name)
    {
        let md = format!(
            "```kxp\n// verified .kxp definition\n{} : {}\n```",
            kf.decl_name, ty
        );
        return Some(format!(
            r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
            json_escape(&md)
        ));
    }
    if let Some(frag) = ev.plan.fragments.get(&word) {
        let md = format!("```latex\n{}\n```", frag.tex.trim());
        return Some(format!(
            r#"{{"contents":{{"kind":"markdown","value":"{}"}}}}"#,
            json_escape(&md)
        ));
    }

    None
}

fn code_actions_for_request(uri: &str, text: &str, params: &JsonVal) -> String {
    let mut actions = Vec::new();
    let is_kxp = uri_to_path(uri).extension().and_then(|e| e.to_str()) == Some("kxp");

    if let Some(diags) = params
        .get("context")
        .and_then(|c| c.get("diagnostics"))
        .and_then(|d| d.as_arr())
    {
        for diag in diags {
            let code = diag.get("code").and_then(|v| v.as_str()).unwrap_or("");
            let msg = diag.get("message").and_then(|v| v.as_str()).unwrap_or("");
            let Some(range) = diag.get("range") else {
                continue;
            };
            let Some(end_pos) = range.get("end") else {
                continue;
            };
            let el = end_pos.get("line").and_then(|v| v.as_u64()).unwrap_or(0);
            let ec = end_pos
                .get("character")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);

            if msg.contains("expected ';'") || msg.contains("missing ';'") {
                actions.push(format!(
                    r#"{{"title":"Insert missing ';'","kind":"quickfix","edit":{{"changes":{{"{}":[{{"range":{{"start":{{"line":{el},"character":{ec}}},"end":{{"line":{el},"character":{ec}}}}},"newText":";"}}]}}}}}}"#,
                    json_escape(uri)
                ));
            }
            if code == "E0423" {
                actions.push(format!(
                    r#"{{"title":"Add dimensionless variable entry to `vars`","kind":"quickfix","edit":{{"changes":{{"{}":[{{"range":{{"start":{{"line":{el},"character":{ec}}},"end":{{"line":{el},"character":{ec}}}}},"newText":" /* declare unit in vars: {{ ... }} */"}}]}}}}}}"#,
                    json_escape(uri)
                ));
            }
        }
    }

    if is_kxp
        && let Some(range) = params.get("range")
        && let Some(start) = range.get("start")
    {
        let sl = start.get("line").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        if let Some(line_str) = text.lines().nth(sl)
            && let Some(col) = line_str.find("sorry")
        {
            for tactic in ["assumption", "decide", "ring"] {
                let end_col = col + "sorry".len();
                actions.push(format!(
                    r#"{{"title":"Replace 'sorry' with '{tactic}'","kind":"quickfix","edit":{{"changes":{{"{}":[{{"range":{{"start":{{"line":{sl},"character":{col}}},"end":{{"line":{sl},"character":{end_col}}}}},"newText":"{tactic}"}}]}}}}}}"#,
                    json_escape(uri)
                ));
            }
        }
    }

    format!("[{}]", actions.join(","))
}

fn location_json(uri: &str, text: &str, start: usize, end: usize) -> String {
    let (sl, sc) = offset_to_lsp_pos(text, start);
    let (el, ec) = offset_to_lsp_pos(text, end.max(start));
    format!(
        r#"{{"uri":"{}","range":{{"start":{{"line":{sl},"character":{sc}}},"end":{{"line":{el},"character":{ec}}}}}}}"#,
        json_escape(uri)
    )
}

fn goal_at_cursor(uri: &str, text: &str, line: usize, ch: usize) -> Option<String> {
    let path = uri_to_path(uri);
    if path.extension().and_then(|e| e.to_str()) != Some("kxp") {
        return None;
    }
    let offset = lsp_pos_to_offset(text, line, ch);
    let mut session = klx_proof::Session::new();
    let _ = session.check_all(text);
    let goal = session.goal_at(offset)?;
    let hyps: Vec<String> = goal
        .hypotheses
        .iter()
        .map(|(n, ty)| {
            format!(
                r#"{{"name":"{}","type":"{}"}}"#,
                json_escape(n),
                json_escape(ty)
            )
        })
        .collect();
    let (sl, sc) = offset_to_lsp_pos(text, goal.span.start);
    let (el, ec) = offset_to_lsp_pos(text, goal.span.end.max(goal.span.start));
    Some(format!(
        r#"{{"goal":"{}","hypotheses":[{}],"range":{{"start":{{"line":{sl},"character":{sc}}},"end":{{"line":{el},"character":{ec}}}}}}}"#,
        json_escape(&goal.target),
        hyps.join(",")
    ))
}

fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

fn goto_definition(uri: &str, text: &str, line: usize, ch: usize) -> Option<String> {
    let word = word_at_position(text, line, ch)?;
    let path = uri_to_path(uri);

    if path.extension().and_then(|e| e.to_str()) == Some("kxp") {
        let mut session = klx_proof::Session::new();
        let _ = session.check_all(text);
        let span = session.decl_span(&word)?;
        return Some(location_json(uri, text, span.start, span.end));
    }

    let file_str = path.to_string_lossy().to_string();
    let tokens = Lexer::new(text, &file_str).tokenize().ok()?;
    let prog = Parser::new(tokens, &file_str)
        .with_source(text)
        .parse_program()
        .ok()?;
    let bare = word.rsplit('.').next().unwrap_or(&word);

    for st in &prog.statements {
        match st {
            Stmt::TraitDef(t) if t.name == bare => {
                return Some(location_json(uri, text, t.span.start, t.span.end));
            }
            Stmt::ProfileDef(p) if p.name == bare => {
                return Some(location_json(uri, text, p.span.start, p.span.end));
            }
            Stmt::StructDef(s) if s.name == bare => {
                return Some(location_json(uri, text, s.span.start, s.span.end));
            }
            Stmt::EnumDef(e) if e.name == bare => {
                return Some(location_json(uri, text, e.span.start, e.span.end));
            }
            Stmt::FnDef(f) if f.name == bare => {
                return Some(location_json(uri, text, f.span.start, f.span.end));
            }
            Stmt::ImplDef(i) => {
                if let Some(m) = i.methods.iter().find(|m| m.name == bare) {
                    return Some(location_json(uri, text, m.span.start, m.span.end));
                }
            }
            Stmt::VarDecl(v) if v.name == bare => {
                return Some(location_json(uri, text, v.span.start, v.span.end));
            }
            Stmt::Target(t) if t.name == bare => {
                return Some(location_json(uri, text, t.span.start, t.span.end));
            }
            Stmt::Sources(s) if s.name == bare => {
                return Some(location_json(uri, text, s.span.start, s.span.end));
            }
            Stmt::Formal(f) if f.name == bare => {
                return Some(location_json(uri, text, f.span.start, f.span.end));
            }
            Stmt::Verify(v) if v.name == bare => {
                return Some(location_json(uri, text, v.span.start, v.span.end));
            }
            _ => {}
        }
    }

    // Also resolve definitions inside imported local `.kxp` files.
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    for st in &prog.statements {
        if let Stmt::Import(imp) = st
            && imp.path.ends_with(".kxp")
        {
            let target_path = base_dir.join(&imp.path);
            if let Ok(imp_src) = std::fs::read_to_string(&target_path) {
                let mut session = klx_proof::Session::new();
                let _ = session.check_all(&imp_src);
                if let Some(span) = session.decl_span(bare).or_else(|| session.decl_span(&word)) {
                    let target_uri = path_to_uri(&target_path);
                    return Some(location_json(&target_uri, &imp_src, span.start, span.end));
                }
            }
        }
    }

    None
}

fn sym_json(
    text: &str,
    name: &str,
    kind: u8,
    start: usize,
    end: usize,
    children: &[String],
) -> String {
    let (sl, sc) = offset_to_lsp_pos(text, start);
    let (el, ec) = offset_to_lsp_pos(text, end.max(start));
    let range = format!(
        r#"{{"start":{{"line":{sl},"character":{sc}}},"end":{{"line":{el},"character":{ec}}}}}"#
    );
    format!(
        r#"{{"name":"{}","kind":{kind},"range":{range},"selectionRange":{range},"children":[{}]}}"#,
        json_escape(name),
        children.join(",")
    )
}

fn document_symbols(uri: &str, text: &str) -> String {
    let path = uri_to_path(uri);
    let mut syms = Vec::new();

    if path.extension().and_then(|e| e.to_str()) == Some("kxp") {
        if let Ok(decls) = klx_proof::syntax::parse(text) {
            for d in decls {
                let kind = match d.kind {
                    klx_proof::DeclKind::Def => 12,
                    klx_proof::DeclKind::Theorem => 13,
                    klx_proof::DeclKind::Axiom => 14,
                    klx_proof::DeclKind::Inductive | klx_proof::DeclKind::Primitive => 23,
                };
                syms.push(sym_json(text, &d.name, kind, d.span.start, d.span.end, &[]));
            }
        }
        return format!("[{}]", syms.join(","));
    }

    let file_str = path.to_string_lossy().to_string();
    if let Ok(tokens) = Lexer::new(text, &file_str).tokenize()
        && let Ok(prog) = Parser::new(tokens, &file_str)
            .with_source(text)
            .parse_program()
    {
        for st in &prog.statements {
            match st {
                Stmt::StructDef(s) => {
                    syms.push(sym_json(text, &s.name, 23, s.span.start, s.span.end, &[]))
                }
                Stmt::EnumDef(e) => {
                    syms.push(sym_json(text, &e.name, 10, e.span.start, e.span.end, &[]))
                }
                Stmt::TraitDef(t) => {
                    let ch: Vec<String> = t
                        .methods
                        .iter()
                        .map(|m| sym_json(text, &m.name, 6, m.span.start, m.span.end, &[]))
                        .collect();
                    syms.push(sym_json(text, &t.name, 11, t.span.start, t.span.end, &ch));
                }
                Stmt::ImplDef(i) => {
                    let label = match &i.trait_name {
                        Some(tr) => format!("impl {} for {}", tr, i.target_type),
                        None => format!("impl {}", i.target_type),
                    };
                    let ch: Vec<String> = i
                        .methods
                        .iter()
                        .map(|m| sym_json(text, &m.name, 6, m.span.start, m.span.end, &[]))
                        .collect();
                    syms.push(sym_json(text, &label, 5, i.span.start, i.span.end, &ch));
                }
                Stmt::ProfileDef(p) => {
                    syms.push(sym_json(text, &p.name, 2, p.span.start, p.span.end, &[]))
                }
                Stmt::FnDef(f) => {
                    syms.push(sym_json(text, &f.name, 12, f.span.start, f.span.end, &[]))
                }
                Stmt::TemplateDef(t) => {
                    syms.push(sym_json(text, &t.name, 12, t.span.start, t.span.end, &[]))
                }
                Stmt::Target(t) => {
                    syms.push(sym_json(text, &t.name, 2, t.span.start, t.span.end, &[]))
                }
                _ => {}
            }
        }
    }
    format!("[{}]", syms.join(","))
}

fn format_document(uri: &str, text: &str) -> String {
    let path = uri_to_path(uri);
    if path.extension().and_then(|e| e.to_str()) != Some("klx") {
        return "[]".to_string();
    }
    let formatted = klx_analyze::format_klx_source(text);
    if formatted == text {
        return "[]".to_string();
    }
    let (el, ec) = offset_to_lsp_pos(text, text.len());
    format!(
        r#"[{{"range":{{"start":{{"line":0,"character":0}},"end":{{"line":{el},"character":{ec}}}}},"newText":"{}"}}]"#,
        json_escape(&formatted)
    )
}

// --- Minimal JSON-RPC value parser ---

#[derive(Clone, Debug)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn parse(src: &str) -> Result<Self, ()> {
        let mut p = JsonParser {
            b: src.as_bytes(),
            i: 0,
        };
        p.val()
    }
    fn into_obj(self) -> Option<BTreeMap<String, JsonVal>> {
        match self {
            Self::Obj(m) => Some(m),
            _ => None,
        }
    }
    fn get(&self, k: &str) -> Option<&JsonVal> {
        match self {
            Self::Obj(m) => m.get(k),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Num(n) if *n >= 0 => Some(*n as u64),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }
    fn to_json(&self) -> String {
        match self {
            Self::Null => "null".to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Num(n) => n.to_string(),
            Self::Str(s) => format!(r#""{}""#, json_escape(s)),
            Self::Arr(_) | Self::Obj(_) => "null".to_string(),
        }
    }
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn val(&mut self) -> Result<JsonVal, ()> {
        self.ws();
        let &ch = self.b.get(self.i).ok_or(())?;
        match ch {
            b'{' => self.obj(),
            b'[' => self.arr(),
            b'"' => self.str().map(JsonVal::Str),
            b't' if self.b[self.i..].starts_with(b"true") => {
                self.i += 4;
                Ok(JsonVal::Bool(true))
            }
            b'f' if self.b[self.i..].starts_with(b"false") => {
                self.i += 5;
                Ok(JsonVal::Bool(false))
            }
            b'n' if self.b[self.i..].starts_with(b"null") => {
                self.i += 4;
                Ok(JsonVal::Null)
            }
            b'-' | b'0'..=b'9' => {
                let start = self.i;
                if self.b[self.i] == b'-' {
                    self.i += 1;
                }
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    self.i += 1;
                    while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                        self.i += 1;
                    }
                }
                let s = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| ())?;
                Ok(JsonVal::Num(s.parse::<f64>().map_err(|_| ())? as i64))
            }
            _ => Err(()),
        }
    }
    fn str(&mut self) -> Result<String, ()> {
        self.i += 1; // opening quote
        let mut out = String::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            if c == b'"' {
                return Ok(out);
            }
            if c == b'\\' {
                let esc = *self.b.get(self.i).ok_or(())?;
                self.i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    _ => out.push(esc as char),
                }
            } else {
                out.push(c as char);
            }
        }
        Err(())
    }
    fn arr(&mut self) -> Result<JsonVal, ()> {
        self.i += 1;
        let mut out = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(JsonVal::Arr(out));
        }
        loop {
            out.push(self.val()?);
            self.ws();
            match self.b.get(self.i) {
                Some(&b',') => self.i += 1,
                Some(&b']') => {
                    self.i += 1;
                    return Ok(JsonVal::Arr(out));
                }
                _ => return Err(()),
            }
        }
    }
    fn obj(&mut self) -> Result<JsonVal, ()> {
        self.i += 1;
        let mut out = BTreeMap::new();
        self.ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(JsonVal::Obj(out));
        }
        loop {
            self.ws();
            if self.b.get(self.i) != Some(&b'"') {
                return Err(());
            }
            let k = self.str()?;
            self.ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err(());
            }
            self.i += 1;
            let v = self.val()?;
            out.insert(k, v);
            self.ws();
            match self.b.get(self.i) {
                Some(&b',') => self.i += 1,
                Some(&b'}') => {
                    self.i += 1;
                    return Ok(JsonVal::Obj(out));
                }
                _ => return Err(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_handles_new_klx_and_kxp_features() {
        let mut state = LspState::default();
        let mut out = Vec::new();

        let klx_src = r#"
struct Author { name: string; }
trait Renderable { fn to_tex(self): tex; }
impl Renderable for Author { fn to_tex(self): tex { return "\\textbf{${self.name}}"; } }
profile arxiv { journal: "arxiv"; outputs: [pdf]; }
paper p use arxiv { title: "Demo"; }
"#;
        let open_msg = format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"file:///demo.klx","text":"{}"}}}}}}"#,
            json_escape(klx_src)
        );
        let parsed = JsonVal::parse(&open_msg).unwrap().into_obj().unwrap();
        handle_rpc_message(
            &mut state,
            None,
            "textDocument/didOpen",
            parsed.get("params"),
            &mut out,
        );
        let resp = String::from_utf8(out.clone()).unwrap();
        assert!(
            resp.contains(r#""diagnostics":[]"#),
            "unexpected diags: {resp}"
        );

        let syms = document_symbols("file:///demo.klx", klx_src);
        assert!(syms.contains("Renderable"));
        assert!(syms.contains("impl Renderable for Author"));
        assert!(syms.contains("arxiv"));

        let comp = complete_document("file:///demo.klx", klx_src);
        assert!(comp.contains("trait") && comp.contains("profile") && comp.contains("to_tex"));

        let kxp_src = r#"
data Nat { zero: Nat; succ(n: Nat): Nat; }
define add(m: Nat, n: Nat): Nat => Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);
infixl 65 "⊕" => add;
"#;
        let kxp_diags = collect_diagnostics("file:///ops.kxp", kxp_src);
        assert!(kxp_diags.is_empty(), "unexpected kxp diags: {kxp_diags:?}");
        let kxp_comp = complete_document("file:///ops.kxp", kxp_src);
        assert!(kxp_comp.contains("infixl") && kxp_comp.contains("add"));

        // Incremental ranged didChange
        let mut doc = "let a = 1;\n".to_string();
        let change = JsonVal::parse(r#"{"range":{"start":{"line":0,"character":8},"end":{"line":0,"character":9}},"text":"42"}"#).unwrap();
        apply_content_changes(&mut doc, &[change]);
        assert_eq!(doc, "let a = 42;\n");

        // Go-to-definition in .klx (`Author` on line 3 -> `struct Author` on line 1)
        let def_klx = goto_definition("file:///demo.klx", klx_src, 3, 22).unwrap();
        assert!(
            def_klx.contains("file:///demo.klx") && def_klx.contains(r#""line":1"#),
            "{def_klx}"
        );

        // Goals at cursor, local hypotheses, and go-to-definition in .kxp
        let proof_src =
            "data Flag: Type { on: Flag; }\nclaim id_flag(x: Flag): Flag {\n    conclude x;\n}\n";
        let goal_json = goal_at_cursor("file:///proof.kxp", proof_src, 2, 6).unwrap();
        assert!(goal_json.contains(r#""goal":"Flag""#), "{goal_json}");
        assert!(
            goal_json.contains(r#""name":"x","type":"Flag""#),
            "{goal_json}"
        );

        let hover_kxp = hover_document("file:///proof.kxp", proof_src, 2, 6).unwrap();
        assert!(
            hover_kxp.contains("x : Flag") && hover_kxp.contains("⊢ Flag"),
            "{hover_kxp}"
        );

        let def_kxp = goto_definition("file:///proof.kxp", proof_src, 1, 18).unwrap();
        assert!(
            def_kxp.contains("file:///proof.kxp") && def_kxp.contains(r#""line":0"#),
            "{def_kxp}"
        );

        // Hover inside @verify block showing physical dimension + CAS diagnostics on E0423
        let verify_ok = "let g = 9.81 m/s^2;\n@verify phys {\n    units newton { equation: \"F = m * a\"; vars: { F: \"N\"; m: \"kg\"; a: \"m/s^2\"; }; }\n}\n";
        let verify_diags = collect_diagnostics("file:///phys.klx", verify_ok);
        assert!(verify_diags.is_empty(), "{verify_diags:?}");
        let verify_hover = hover_document("file:///phys.klx", verify_ok, 2, 12).unwrap();
        assert!(
            verify_hover.contains("@verify `phys`") && verify_hover.contains("m·kg·s^-2"),
            "{verify_hover}"
        );

        let verify_bad = "@verify phys {\n    units bad { equation: \"E = m * v\"; vars: { E: \"J\"; m: \"kg\"; v: \"m/s\"; }; }\n}\n";
        let bad_diags = collect_diagnostics("file:///bad.klx", verify_bad);
        assert!(
            bad_diags.iter().any(|d| d.contains("E0423")),
            "{bad_diags:?}"
        );

        // Code actions for missing ';' / E0423 and .kxp `sorry`
        let ca_params = JsonVal::parse(
            r#"{"textDocument":{"uri":"file:///bad.klx"},"range":{"start":{"line":1,"character":4},"end":{"line":1,"character":4}},"context":{"diagnostics":[{"code":"E0423","message":"dimension mismatch","range":{"start":{"line":1,"character":4},"end":{"line":1,"character":10}}}]}}"#,
        )
        .unwrap();
        let ca_json = code_actions_for_request("file:///bad.klx", verify_bad, &ca_params);
        assert!(ca_json.contains("vars"), "{ca_json}");

        let sorry_kxp = "claim t(x: Flag): Flag {\n    sorry;\n}\n";
        let kxp_ca_params = JsonVal::parse(
            r#"{"textDocument":{"uri":"file:///s.kxp"},"range":{"start":{"line":1,"character":4},"end":{"line":1,"character":9}},"context":{"diagnostics":[]}}"#,
        )
        .unwrap();
        let kxp_ca = code_actions_for_request("file:///s.kxp", sorry_kxp, &kxp_ca_params);
        assert!(
            kxp_ca.contains("assumption") && kxp_ca.contains("decide"),
            "{kxp_ca}"
        );
    }
}
