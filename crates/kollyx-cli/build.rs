use std::env;
use std::fs;
use std::path::PathBuf;

use klx_analyze::analyze_plan;
use klx_eval::{EvalContext, Evaluator};
use klx_syntax::{Severity, parse_str};

/// Verifies syntax and schemas for `.klx`, `.tex`, and `.md` files during compilation.
fn main() {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string()));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(&manifest_dir)
        .to_path_buf();

    let klx_path = workspace_root.join("kollyx.klx");
    println!("cargo:rerun-if-changed={}", klx_path.display());

    for subdir in ["shared", "src", "exams", "examples"] {
        let dir_path = workspace_root.join(subdir);
        if dir_path.exists() {
            println!("cargo:rerun-if-changed={}", dir_path.display());
            if let Ok(entries) = fs::read_dir(&dir_path) {
                for entry in entries.flatten() {
                    println!("cargo:rerun-if-changed={}", entry.path().display());
                }
            }
        }
    }

    if !klx_path.exists() {
        return;
    }

    let Ok(dsl_source) = fs::read_to_string(&klx_path) else {
        return;
    };

    let file_label = "kollyx.klx";
    let program = match parse_str(&dsl_source, file_label) {
        Ok(p) => p,
        Err(diag) => {
            eprintln!(
                "\n[Kollyx Compile-Time Syntax Error]\n{}\n",
                diag.render(&dsl_source)
            );
            std::process::exit(1);
        }
    };

    let plan = match Evaluator::new(EvalContext::default(), &workspace_root, file_label)
        .eval_program(&program)
    {
        Ok(pl) => pl,
        Err(diag) => {
            eprintln!(
                "\n[Kollyx Compile-Time Schema Error]\n{}\n",
                diag.render(&dsl_source)
            );
            std::process::exit(1);
        }
    };

    match analyze_plan(&plan, &workspace_root) {
        Ok((_, diags)) => {
            // If the user temporarily deleted/moved manuscript files (`E0400`), skip manuscript-level check in build.rs
            if diags.iter().any(|d| d.code == "E0400") {
                return;
            }
            let mut has_syntax_err = false;
            for d in &diags {
                if d.severity == Severity::Error {
                    eprintln!(
                        "\n[Kollyx Compile-Time Manuscript Error]\n{}\n",
                        d.render(&dsl_source)
                    );
                    has_syntax_err = true;
                }
            }
            if has_syntax_err {
                std::process::exit(1);
            }
        }
        Err(diag) => {
            eprintln!(
                "\n[Kollyx Compile-Time Analysis Error]\n{}\n",
                diag.render(&dsl_source)
            );
            std::process::exit(1);
        }
    }
}
