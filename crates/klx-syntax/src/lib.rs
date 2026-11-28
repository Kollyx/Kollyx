pub mod ast;
pub mod diag;
pub mod lexer;
pub mod parser;

pub use ast::*;
pub use diag::{edit_distance, locate_line, suggest_closest, Diagnostic, Severity, Span};
pub use lexer::{Lexer, Token, TokenKind};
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
}
