#![allow(clippy::result_large_err)]

pub mod ast;
pub mod diag;
pub mod doc;
pub mod lexer;
pub mod parser;
pub mod units;

pub use ast::*;
pub use diag::{Diagnostic, Severity, Span, edit_distance, locate_line, suggest_closest};
pub use doc::{DocComment, extract_doc_comments};
pub use lexer::{Lexer, StrPart, Token, TokenKind};
pub use parser::{Parser, parse_str};

/// Resolves `rel_path` strictly inside `base_dir` for reading an existing file,
/// rejecting absolute paths, `..` traversal, and symlinks escaping `base_dir`.
pub fn resolve_contained_path(
    base_dir: &std::path::Path,
    rel_path: &str,
) -> Result<std::path::PathBuf, String> {
    let rel = std::path::Path::new(rel_path);
    if rel_path.trim().is_empty()
        || rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return Err(format!(
            "path `{}` escapes project directory `{}`",
            rel_path,
            base_dir.display()
        ));
    }
    let canon_base = std::fs::canonicalize(base_dir).map_err(|e| {
        format!(
            "cannot resolve base directory `{}`: {e}",
            base_dir.display()
        )
    })?;
    let canon_full = std::fs::canonicalize(canon_base.join(rel))
        .map_err(|e| format!("cannot resolve `{rel_path}`: {e}"))?;
    if !canon_full.starts_with(&canon_base) {
        return Err(format!(
            "path `{}` resolves outside project directory `{}`",
            rel_path,
            base_dir.display()
        ));
    }
    Ok(canon_full)
}

/// Resolves `rel_path` strictly inside `base_dir` for writing a file that may not exist yet.
pub fn resolve_contained_write_path(
    base_dir: &std::path::Path,
    rel_path: &str,
) -> Result<std::path::PathBuf, String> {
    let rel = std::path::Path::new(rel_path);
    if rel_path.trim().is_empty() || rel.is_absolute() {
        return Err(format!(
            "path `{}` escapes target directory `{}`",
            rel_path,
            base_dir.display()
        ));
    }
    let mut clean_rel = std::path::PathBuf::new();
    for c in rel.components() {
        match c {
            std::path::Component::Normal(part) => clean_rel.push(part),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => {
                return Err(format!(
                    "path `{}` escapes target directory `{}`",
                    rel_path,
                    base_dir.display()
                ));
            }
        }
    }
    if clean_rel.as_os_str().is_empty() {
        return Err(format!("empty relative path `{rel_path}`"));
    }
    let canon_base = std::fs::canonicalize(base_dir).map_err(|e| {
        format!(
            "cannot resolve target directory `{}`: {e}",
            base_dir.display()
        )
    })?;
    let candidate = canon_base.join(&clean_rel);
    let mut existing = candidate.as_path();
    let mut tail = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }
    let canon_existing = std::fs::canonicalize(existing)
        .map_err(|e| format!("cannot resolve parent of `{rel_path}`: {e}"))?;
    if !canon_existing.starts_with(&canon_base) {
        return Err(format!(
            "path `{}` traverses via symlink outside target directory `{}`",
            rel_path,
            base_dir.display()
        ));
    }
    let mut safe = canon_existing;
    for part in tail.into_iter().rev() {
        safe.push(part);
    }
    Ok(safe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_complete_klx_spec() {
        let src = r#"
            import "./shared/macros.klx" as shared;
            @year = 2026;
            prelude global ```tex
            \newcommand{\Z}{\mathbb{Z}}
            ```
            @formal lean_proofs {
                toolchain: "leanprover/lean4:v4.14.0";
                bindings: {
                    "thm:main": "Adic.main_thm";
                };
            }
            sources refs {
                scholze12 = arxiv:1102.0370v3 || "https://mirror.example.org/1102.0370v3.pdf" !retry(3) !sha256("abcd") !bib;
                groth67 = doi:10.1007/BF02684747 || hal:hal-00923419 !pin;
            }
            for v in 1..=3 {
                exam midterm {
                    seed: 100 + v;
                    include_solutions: cli.solutions;
                }
            }
        "#;

        let program = parse_str(src, "test.klx").expect("should parse valid .klx");
        assert_eq!(program.statements.len(), 6);
    }

    #[test]
    fn supports_line_comments_and_nested_block_comments() {
        let src = r#"
            // C-style line comment
            # Hash-style line comment
            % LaTeX-style line comment
            /* Outer block comment
               /* Nested inner block comment with invalid tokens: @@@ $$$ {{{ */
               Still inside outer block comment
            */
            <!-- HTML/Markdown block comment -->
            @year = 2026; // inline comment
        "#;
        let program = parse_str(src, "comments.klx").expect("should parse all comment styles");
        assert_eq!(program.statements.len(), 1);

        let unclosed = "/* outer /* inner */ still open";
        let err = parse_str(unclosed, "unclosed.klx").unwrap_err();
        assert_eq!(err.code, "E0003");
    }

    fn kinds(src: &str) -> Vec<TokenKind> {
        Lexer::new(src, "q.klx")
            .tokenize()
            .unwrap()
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    fn qty(number: &str, unit: &str) -> TokenKind {
        TokenKind::Quantity {
            number: number.into(),
            unit: unit.into(),
        }
    }

    #[test]
    fn lexes_quantity_literals_without_breaking_ranges() {
        assert_eq!(kinds("5 m/s")[0], qty("5", "m/s"));
        assert_eq!(kinds("9.81 m/s^2")[0], qty("9.81", "m/s^2"));
        assert_eq!(kinds("3e8 m/s")[0], qty("3e8", "m/s"));
        assert_eq!(kinds("1.6e-19 C")[0], qty("1.6e-19", "C"));
        assert_eq!(kinds("2eV")[0], qty("2", "eV"));
        assert_eq!(kinds("8.314 J/(mol*K)")[0], qty("8.314", "J/(mol*K)"));
        assert_eq!(kinds("4.7 kΩ")[0], qty("4.7", "kΩ"));
        assert_eq!(kinds("2.5")[0], TokenKind::FloatLit("2.5".into()));
        // A space ends the unit: `10 km / 2 h` divides two quantities.
        assert_eq!(
            kinds("10 km / 2 h")[..3],
            [qty("10", "km"), TokenKind::Slash, qty("2", "h")]
        );
        // Dangling operators and unbalanced parens are not part of the unit.
        assert_eq!(
            kinds("2 m*3")[..3],
            [qty("2", "m"), TokenKind::Star, TokenKind::IntLit(3)]
        );
        assert_eq!(kinds("f(5 m)")[2..4], [qty("5", "m"), TokenKind::RParen]);
        // Ranges keep working.
        assert_eq!(
            kinds("1..=4")[..3],
            [
                TokenKind::IntLit(1),
                TokenKind::DotDotEq,
                TokenKind::IntLit(4)
            ]
        );
        assert!(parse_str("let v = 5 m/s;\nlet x = -2^2 * (1 + 2);", "q.klx").is_ok());
    }
}
