pub mod ast;
pub mod diag;
pub mod doc;
pub mod lexer;
pub mod parser;

pub use ast::*;
pub use diag::{edit_distance, locate_line, suggest_closest, Diagnostic, Severity, Span};
pub use doc::{extract_doc_comments, DocComment};
pub use lexer::{Lexer, StrPart, Token, TokenKind};
pub use parser::{parse_str, Parser};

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
}
