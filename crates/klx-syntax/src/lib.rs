pub mod ast;
pub mod diag;
pub mod doc;
pub mod lexer;
pub mod parser;
pub mod units;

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

    fn kinds(src: &str) -> Vec<TokenKind> {
        Lexer::new(src, "q.klx").tokenize().unwrap().into_iter().map(|t| t.kind).collect()
    }

    fn qty(number: &str, unit: &str) -> TokenKind {
        TokenKind::Quantity { number: number.into(), unit: unit.into() }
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
        assert_eq!(kinds("2 m*3")[..3], [qty("2", "m"), TokenKind::Star, TokenKind::IntLit(3)]);
        assert_eq!(kinds("f(5 m)")[2..4], [qty("5", "m"), TokenKind::RParen]);
        // Ranges keep working.
        assert_eq!(kinds("1..=4")[..3], [TokenKind::IntLit(1), TokenKind::DotDotEq, TokenKind::IntLit(4)]);
        assert!(parse_str("let v = 5 m/s;\nlet x = -2^2 * (1 + 2);", "q.klx").is_ok());
    }
}
