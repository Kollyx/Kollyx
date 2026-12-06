//! Real academic metadata fetcher for `kollyx cite` (arXiv Atom XML, Crossref DOI JSON, OpenLibrary ISBN JSON).
//! The citation resolver uses `curl` for HTTPS requests.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use klx_syntax::{Diagnostic, Span};

use crate::blake3::blake3_hex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CiteScheme {
    Arxiv,
    Doi,
    Isbn,
}

impl CiteScheme {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Arxiv => "arxiv",
            Self::Doi => "doi",
            Self::Isbn => "isbn",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiteMetadata {
    pub scheme: CiteScheme,
    pub reference: String,
    pub cite_key: String,
    pub title: String,
    pub authors: Vec<String>,
    pub year: String,
    pub venue: Option<String>,
    pub url: String,
    pub blake3: String,
    pub bibtex: String,
}

/// Detects whether `raw` is an arXiv ID, DOI, or ISBN and normalizes it.
pub fn parse_cite_identifier(raw: &str) -> Result<(CiteScheme, String), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty citation identifier".to_string());
    }

    if let Some(rest) = trimmed.strip_prefix("arxiv:") {
        return Ok((CiteScheme::Arxiv, rest.trim().to_string()));
    }
    if let Some(rest) = trimmed.strip_prefix("doi:") {
        return Ok((CiteScheme::Doi, rest.trim().to_string()));
    }
    if let Some(rest) = trimmed.strip_prefix("isbn:") {
        return Ok((CiteScheme::Isbn, rest.trim().to_string()));
    }
    if let Some(rest) = trimmed
        .strip_prefix("https://arxiv.org/abs/")
        .or_else(|| trimmed.strip_prefix("http://arxiv.org/abs/"))
        .or_else(|| trimmed.strip_prefix("https://arxiv.org/pdf/"))
    {
        let clean = rest.trim_end_matches(".pdf").trim_matches('/');
        return Ok((CiteScheme::Arxiv, clean.to_string()));
    }
    if let Some(rest) = trimmed
        .strip_prefix("https://doi.org/")
        .or_else(|| trimmed.strip_prefix("http://doi.org/"))
    {
        return Ok((CiteScheme::Doi, rest.trim().to_string()));
    }

    // DOI always starts with `10.<digits>/`
    if trimmed.starts_with("10.") && trimmed.contains('/') {
        return Ok((CiteScheme::Doi, trimmed.to_string()));
    }

    // ISBN-10 or ISBN-13 (digits and hyphens, optional trailing X, length 10 or 13 digits)
    let compact: String = trimmed.chars().filter(|c| *c != '-' && *c != ' ').collect();
    if (compact.len() == 10 || compact.len() == 13)
        && compact
            .chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || (i == 9 && (c == 'X' || c == 'x')))
    {
        return Ok((CiteScheme::Isbn, trimmed.to_string()));
    }

    // arXiv new-style `YYMM.NNNNN[vN]` or old-style `archive/YYMMNNN`
    if is_likely_arxiv_id(trimmed) {
        return Ok((CiteScheme::Arxiv, trimmed.to_string()));
    }

    Err(format!(
        "could not detect identifier type for `{}` (use `doi:...`, `arxiv:...`, or `isbn:...`)",
        trimmed
    ))
}

fn is_likely_arxiv_id(s: &str) -> bool {
    if let Some((left, right)) = s.split_once('.') {
        if left.len() == 4
            && left.chars().all(|c| c.is_ascii_digit())
            && !right.is_empty()
            && right.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return true;
        }
    }
    if let Some((cat, num)) = s.split_once('/') {
        if !cat.is_empty()
            && cat.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
            && num.len() >= 7
            && num.chars().take(7).all(|c| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

/// Fetches real metadata from arXiv, Crossref, or OpenLibrary using `curl`.
pub fn fetch_citation_metadata(raw_id: &str) -> Result<CiteMetadata, Diagnostic> {
    let (scheme, reference) = parse_cite_identifier(raw_id).map_err(|msg| {
        Diagnostic::error("E0320", "kollyx cite", Span::NONE, msg)
            .with_hint("examples: `kollyx cite 10.1007/BF02684747`, `kollyx cite arxiv:1111.4914v1`, `kollyx cite 978-0387902449`")
    })?;

    match scheme {
        CiteScheme::Arxiv => {
            let api_url = format!("https://export.arxiv.org/api/query?id_list={}", reference);
            let body = curl_get_text(&api_url)?;
            parse_arxiv_atom_xml(&reference, &body)
                .map_err(|msg| Diagnostic::error("E0321", "kollyx cite", Span::NONE, msg))
        }
        CiteScheme::Doi => {
            let api_url = format!("https://api.crossref.org/works/{}", reference);
            let body = curl_get_text(&api_url)?;
            parse_crossref_json(&reference, &body)
                .map_err(|msg| Diagnostic::error("E0321", "kollyx cite", Span::NONE, msg))
        }
        CiteScheme::Isbn => {
            let clean_isbn: String = reference
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            let api_url = format!(
                "https://openlibrary.org/api/books?bibkeys=ISBN:{}&format=json&jscmd=data",
                clean_isbn
            );
            let body = curl_get_text(&api_url)?;
            parse_openlibrary_json(&reference, &clean_isbn, &body)
                .map_err(|msg| Diagnostic::error("E0321", "kollyx cite", Span::NONE, msg))
        }
    }
}

fn curl_get_text(url: &str) -> Result<String, Diagnostic> {
    let output = Command::new("curl")
        .arg("-sS")
        .arg("-f")
        .arg("-L")
        .arg("-H")
        .arg("User-Agent: kollyx-cli/0.1 (https://kollyx.org)")
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| {
            Diagnostic::error(
                "E0322",
                "kollyx cite",
                Span::NONE,
                format!("failed to invoke `curl` for `{}`: {}", url, e),
            )
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(Diagnostic::error(
            "E0322",
            "kollyx cite",
            Span::NONE,
            format!("HTTP request failed for `{}`: {}", url, stderr),
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn parse_arxiv_atom_xml(reference: &str, xml: &str) -> Result<CiteMetadata, String> {
    let entry_start = xml
        .find("<entry>")
        .ok_or_else(|| format!("arXiv entry not found for `{}`", reference))?;
    let entry_end = xml[entry_start..]
        .find("</entry>")
        .map(|e| entry_start + e)
        .unwrap_or(xml.len());
    let entry = &xml[entry_start..entry_end];

    let title = extract_xml_tag(entry, "title")
        .map(|t| collapse_whitespace(&t))
        .filter(|t| !t.is_empty())
        .ok_or_else(|| format!("arXiv response missing title for `{}`", reference))?;

    let mut authors = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = entry[cursor..].find("<author>") {
        let a_start = cursor + rel;
        let a_end = entry[a_start..]
            .find("</author>")
            .map(|e| a_start + e)
            .unwrap_or(entry.len());
        if let Some(name) = extract_xml_tag(&entry[a_start..a_end], "name") {
            let clean = collapse_whitespace(&name);
            if !clean.is_empty() {
                authors.push(clean);
            }
        }
        cursor = a_end;
    }
    if authors.is_empty() {
        authors.push("Unknown Author".to_string());
    }

    let year = extract_xml_tag(entry, "published")
        .and_then(|p| p.get(0..4).map(|y| y.to_string()))
        .filter(|y| y.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or_else(|| "2026".to_string());

    let url = format!("https://arxiv.org/abs/{}", reference);
    let cite_key = make_cite_key(&authors, &year, &title);
    let blake3 = blake3_hex(xml.as_bytes());
    let bibtex = format!(
        "@misc{{{key},\n  title = {{{title}}},\n  author = {{{authors}}},\n  year = {{{year}}},\n  eprint = {{{eprint}}},\n  archivePrefix = {{arXiv}},\n  url = {{{url}}}\n}}",
        key = cite_key,
        title = title,
        authors = authors.join(" and "),
        year = year,
        eprint = reference,
        url = url
    );

    Ok(CiteMetadata {
        scheme: CiteScheme::Arxiv,
        reference: reference.to_string(),
        cite_key,
        title,
        authors,
        year,
        venue: Some("arXiv".to_string()),
        url,
        blake3,
        bibtex,
    })
}

pub fn parse_crossref_json(doi: &str, raw_json: &str) -> Result<CiteMetadata, String> {
    let msg_pos = raw_json
        .find("\"message\"")
        .ok_or_else(|| format!("Crossref response missing `message` for DOI `{}`", doi))?;
    let body = &raw_json[msg_pos..];

    let title = extract_json_first_array_str(body, "title")
        .or_else(|| extract_json_simple_str(body, "title"))
        .map(|t| collapse_whitespace(&t))
        .filter(|t| !t.is_empty())
        .ok_or_else(|| format!("Crossref response missing title for DOI `{}`", doi))?;

    let authors = extract_crossref_authors(body);
    let venue = extract_json_first_array_str(body, "container-title")
        .or_else(|| extract_json_simple_str(body, "publisher"));

    let year = extract_crossref_year(body).unwrap_or_else(|| "2026".to_string());
    let url = format!("https://doi.org/{}", doi);
    let cite_key = make_cite_key(&authors, &year, &title);
    let blake3 = blake3_hex(raw_json.as_bytes());
    let journal = venue.as_deref().unwrap_or("Crossref");

    let bibtex = format!(
        "@article{{{key},\n  title = {{{title}}},\n  author = {{{authors}}},\n  journal = {{{journal}}},\n  year = {{{year}}},\n  doi = {{{doi}}},\n  url = {{{url}}}\n}}",
        key = cite_key,
        title = title,
        authors = authors.join(" and "),
        journal = journal,
        year = year,
        doi = doi,
        url = url
    );

    Ok(CiteMetadata {
        scheme: CiteScheme::Doi,
        reference: doi.to_string(),
        cite_key,
        title,
        authors,
        year,
        venue,
        url,
        blake3,
        bibtex,
    })
}

pub fn parse_openlibrary_json(
    original_isbn: &str,
    clean_isbn: &str,
    raw_json: &str,
) -> Result<CiteMetadata, String> {
    let key_pat = format!("\"ISBN:{}\"", clean_isbn);
    let start = raw_json
        .find(&key_pat)
        .ok_or_else(|| format!("ISBN `{}` not found on OpenLibrary", original_isbn))?;
    let body = &raw_json[start..];

    let title = extract_json_simple_str(body, "title")
        .map(|t| collapse_whitespace(&t))
        .filter(|t| !t.is_empty())
        .ok_or_else(|| format!("OpenLibrary response missing title for `{}`", original_isbn))?;

    let authors = extract_named_objects(body, "authors");
    let authors = if authors.is_empty() {
        vec!["Unknown Author".to_string()]
    } else {
        authors
    };
    let publishers = extract_named_objects(body, "publishers");
    let venue = publishers.into_iter().next();

    let year = extract_json_simple_str(body, "publish_date")
        .and_then(|d| find_4_digit_year(&d))
        .unwrap_or_else(|| "2024".to_string());

    let url = format!("https://openlibrary.org/isbn/{}", clean_isbn);
    let cite_key = make_cite_key(&authors, &year, &title);
    let blake3 = blake3_hex(raw_json.as_bytes());
    let publisher = venue.as_deref().unwrap_or("Publisher");

    let bibtex = format!(
        "@book{{{key},\n  title = {{{title}}},\n  author = {{{authors}}},\n  publisher = {{{publisher}}},\n  year = {{{year}}},\n  isbn = {{{isbn}}},\n  url = {{{url}}}\n}}",
        key = cite_key,
        title = title,
        authors = authors.join(" and "),
        publisher = publisher,
        year = year,
        isbn = original_isbn,
        url = url
    );

    Ok(CiteMetadata {
        scheme: CiteScheme::Isbn,
        reference: original_isbn.to_string(),
        cite_key,
        title,
        authors,
        year,
        venue,
        url,
        blake3,
        bibtex,
    })
}

/// Inserts `<cite_key> = <scheme>:<ref> !blake3("...") !bib("<bib_path>");` into `kollyx.klx`
/// and caches the verified BLAKE3 digest in `.kollyx/cite_cache/`.
pub fn insert_source_into_klx(
    klx_path: &Path,
    meta: &CiteMetadata,
    bib_path: &str,
) -> Result<(String, bool), Diagnostic> {
    let source_line = format!(
        "{} = {}:{} !blake3(\"{}\") !bib(\"{}\");",
        meta.cite_key,
        meta.scheme.as_str(),
        meta.reference,
        meta.blake3,
        bib_path
    );

    if let Some(parent) = klx_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        let cache_dir = parent.join(".kollyx").join("cite_cache");
        let _ = fs::create_dir_all(&cache_dir);
        let cache_file = cache_dir.join(format!("{}.blake3", meta.cite_key));
        let _ = fs::write(
            cache_file,
            format!(
                "{}:{}={}\n",
                meta.scheme.as_str(),
                meta.reference,
                meta.blake3
            ),
        );
    }

    let existing =
        fs::read_to_string(klx_path).map_err(|e| Diagnostic::file_error("E0323", klx_path, &e))?;

    let target_ref = format!("{}:{}", meta.scheme.as_str(), meta.reference);
    if existing.contains(&target_ref) {
        return Ok((source_line, false));
    }

    let updated = if let Some(s_pos) = find_sources_block_start(&existing) {
        if let Some(close_rel) = existing[s_pos..].find('}') {
            let insert_at = s_pos + close_rel;
            let prefix = existing[..insert_at].trim_end_matches([' ', '\t']);
            let needs_nl = !prefix.ends_with('\n');
            let mut out = String::with_capacity(existing.len() + source_line.len() + 16);
            out.push_str(&existing[..insert_at]);
            if needs_nl {
                out.push('\n');
            }
            out.push_str("    ");
            out.push_str(&source_line);
            out.push('\n');
            out.push_str(&existing[insert_at..]);
            out
        } else {
            format!(
                "{}\n\nsources refs {{\n    {}\n}}\n",
                existing.trim_end(),
                source_line
            )
        }
    } else {
        format!(
            "{}\n\nsources refs {{\n    {}\n}}\n",
            existing.trim_end(),
            source_line
        )
    };

    fs::write(klx_path, updated.as_bytes())
        .map_err(|e| Diagnostic::file_error("E0323", klx_path, &e))?;

    Ok((source_line, true))
}

fn find_sources_block_start(src: &str) -> Option<usize> {
    let mut offset = 0usize;
    for line in src.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("sources ") && trimmed.contains('{') {
            return Some(offset + line.len());
        }
        offset += line.len() + 1;
    }
    None
}

/// Looks up a cached real BLAKE3 digest saved by `kollyx cite`.
pub fn load_cached_cite_blake3(base_dir: &Path, scheme: &str, reference: &str) -> Option<String> {
    let cache_dir = base_dir.join(".kollyx").join("cite_cache");
    let prefix = format!("{}:{}=", scheme, reference);
    let entries = fs::read_dir(cache_dir).ok()?;
    for e in entries.flatten() {
        if let Ok(content) = fs::read_to_string(e.path()) {
            if let Some(hash) = content.trim().strip_prefix(&prefix) {
                if hash.len() == 64 {
                    return Some(hash.to_string());
                }
            }
        }
    }
    None
}

// ============================================================================
// Minimal Pure-Rust XML / JSON / Key Helpers
// ============================================================================

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}", tag);
    let pos = xml.find(&open)?;
    let gt = xml[pos..].find('>')? + pos + 1;
    let close = format!("</{}>", tag);
    let end = xml[gt..].find(&close)? + gt;
    Some(xml[gt..end].to_string())
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_json_simple_str(obj: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\"", key);
    let pos = obj.find(&pat)? + pat.len();
    let colon = obj[pos..].find(':')? + pos + 1;
    let rest = obj[colon..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut esc = false;
    for ch in rest[1..].chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn extract_json_first_array_str(obj: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\"", key);
    let pos = obj.find(&pat)? + pat.len();
    let colon = obj[pos..].find(':')? + pos + 1;
    let rest = obj[colon..].trim_start();
    if !rest.starts_with('[') {
        return None;
    }
    let q1 = rest.find('"')? + 1;
    let mut out = String::new();
    let mut esc = false;
    for ch in rest[q1..].chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn extract_crossref_authors(body: &str) -> Vec<String> {
    let mut authors = Vec::new();
    let Some(pos) = body.find("\"author\"") else {
        return vec!["Unknown Author".to_string()];
    };
    let Some(open) = body[pos..].find('[') else {
        return vec!["Unknown Author".to_string()];
    };
    let Some(close) = body[pos + open..].find(']') else {
        return vec!["Unknown Author".to_string()];
    };
    let arr = &body[pos + open..pos + open + close + 1];
    let mut cursor = 0usize;
    while let Some(obj_rel) = arr[cursor..].find('{') {
        let o_start = cursor + obj_rel;
        let Some(o_end_rel) = arr[o_start..].find('}') else {
            break;
        };
        let obj = &arr[o_start..o_start + o_end_rel + 1];
        let given = extract_json_simple_str(obj, "given").unwrap_or_default();
        let family = extract_json_simple_str(obj, "family").unwrap_or_default();
        let full = format!("{} {}", given, family).trim().to_string();
        if !full.is_empty() {
            authors.push(full);
        }
        cursor = o_start + o_end_rel + 1;
    }
    if authors.is_empty() {
        authors.push("Unknown Author".to_string());
    }
    authors
}

fn extract_crossref_year(body: &str) -> Option<String> {
    for key in ["published-print", "published-online", "issued", "created"] {
        if let Some(pos) = body.find(&format!("\"{}\"", key)) {
            if let Some(dp) = body[pos..].find("\"date-parts\"") {
                let slice = &body[pos + dp..];
                if let Some(y) = find_4_digit_year(slice) {
                    return Some(y);
                }
            }
        }
    }
    None
}

fn extract_named_objects(body: &str, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(pos) = body.find(&format!("\"{}\"", key)) else {
        return out;
    };
    let Some(open) = body[pos..].find('[') else {
        return out;
    };
    let Some(close) = body[pos + open..].find(']') else {
        return out;
    };
    let arr = &body[pos + open..pos + open + close + 1];
    let mut cursor = 0usize;
    while let Some(obj_rel) = arr[cursor..].find('{') {
        let o_start = cursor + obj_rel;
        let Some(o_end_rel) = arr[o_start..].find('}') else {
            break;
        };
        let obj = &arr[o_start..o_start + o_end_rel + 1];
        if let Some(name) = extract_json_simple_str(obj, "name") {
            if !name.trim().is_empty() {
                out.push(name.trim().to_string());
            }
        }
        cursor = o_start + o_end_rel + 1;
    }
    out
}

fn find_4_digit_year(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    for w in bytes.windows(4) {
        if w.iter().all(|b| b.is_ascii_digit()) {
            let y = std::str::from_utf8(w).ok()?;
            if y.starts_with("19") || y.starts_with("20") || y.starts_with("18") {
                return Some(y.to_string());
            }
        }
    }
    None
}

fn make_cite_key(authors: &[String], year: &str, title: &str) -> String {
    let last_name = authors
        .first()
        .and_then(|a| a.split_whitespace().last())
        .unwrap_or("ref");
    let clean_author: String = last_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let title_word: String = title
        .split_whitespace()
        .find(|w| w.len() >= 4)
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let base = if clean_author.is_empty() {
        "ref".to_string()
    } else {
        clean_author
    };
    if title_word.is_empty() {
        format!("{}{}", base, year)
    } else {
        format!("{}{}_{}", base, year, title_word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_identifiers_and_real_api_payloads() {
        assert_eq!(
            parse_cite_identifier("10.1007/BF02684747").unwrap(),
            (CiteScheme::Doi, "10.1007/BF02684747".to_string())
        );
        assert_eq!(
            parse_cite_identifier("arxiv:1111.4914v1").unwrap(),
            (CiteScheme::Arxiv, "1111.4914v1".to_string())
        );
        assert_eq!(
            parse_cite_identifier("978-0387902449").unwrap(),
            (CiteScheme::Isbn, "978-0387902449".to_string())
        );

        let arxiv_xml = r#"<feed><entry><title>Perfectoid Spaces</title><published>2011-11-21T18:00:00Z</published><author><name>Peter Scholze</name></author></entry></feed>"#;
        let m1 = parse_arxiv_atom_xml("1111.4914v1", arxiv_xml).unwrap();
        assert_eq!(m1.title, "Perfectoid Spaces");
        assert_eq!(m1.authors, vec!["Peter Scholze"]);
        assert_eq!(m1.year, "2011");
        assert_eq!(m1.blake3.len(), 64);

        let crossref_json = r#"{"status":"ok","message":{"title":["Éléments de géométrie algébrique"],"container-title":["Publications Mathématiques de l'IHÉS"],"published-print":{"date-parts":[[1967]]},"author":[{"given":"Alexandre","family":"Grothendieck"}]}}"#;
        let m2 = parse_crossref_json("10.1007/BF02684747", crossref_json).unwrap();
        assert_eq!(m2.authors, vec!["Alexandre Grothendieck"]);
        assert_eq!(m2.year, "1967");
        assert_eq!(
            m2.venue.as_deref(),
            Some("Publications Mathématiques de l'IHÉS")
        );

        let openlib_json = r#"{"ISBN:9780387902449":{"title":"Algebraic Geometry","authors":[{"name":"Robin Hartshorne"}],"publishers":[{"name":"Springer-Verlag"}],"publish_date":"1977"}}"#;
        let m3 = parse_openlibrary_json("978-0387902449", "9780387902449", openlib_json).unwrap();
        assert_eq!(m3.title, "Algebraic Geometry");
        assert_eq!(m3.authors, vec!["Robin Hartshorne"]);
        assert_eq!(m3.year, "1977");
    }
}
