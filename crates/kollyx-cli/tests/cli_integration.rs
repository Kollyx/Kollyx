//! End-to-end CLI integration tests invoking the compiled `kollyx` binary.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn kollyx_bin() -> &'static str {
    env!("CARGO_BIN_EXE_kollyx")
}

fn fresh_tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cli_init_check_build_dark_and_capsule() {
    let tmp = fresh_tmp("klx_cli_integ_build");
    let proj = tmp.join("my_paper");

    let init_out = Command::new(kollyx_bin())
        .args(["init", "paper", "--dir"])
        .arg(&proj)
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "kollyx init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(proj.join("kollyx.klx").exists());

    let check_out = Command::new(kollyx_bin())
        .current_dir(&proj)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(
        check_out.status.success(),
        "kollyx check failed: {}",
        String::from_utf8_lossy(&check_out.stderr)
    );

    let build_out = Command::new(kollyx_bin())
        .current_dir(&proj)
        .args(["build", "--offline", "--dark"])
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "kollyx build --dark failed: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );

    let cap_out = Command::new(kollyx_bin())
        .current_dir(&proj)
        .args(["capsule"])
        .output()
        .unwrap();
    assert!(
        cap_out.status.success(),
        "kollyx capsule failed: {}",
        String::from_utf8_lossy(&cap_out.stderr)
    );
    let cap_stdout = String::from_utf8_lossy(&cap_out.stdout);
    assert!(cap_stdout.contains("Reproducibility Capsule packaged"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_standalone_pdf_dark_and_lint_rules() {
    let tmp = fresh_tmp("klx_cli_integ_pdf");
    let tex_path = tmp.join("note.tex");
    let out_pdf = tmp.join("note_dark.pdf");
    fs::write(
        &tex_path,
        r#"\documentclass{article}
\title{Dark Mode Note}
\author{C. Almeida}
\begin{document}
\maketitle
\section{Introduction}
Let $A$ be a Huber ring: $A^{\circ}$ is power-bounded.
\end{document}
"#,
    )
    .unwrap();

    let pdf_out = Command::new(kollyx_bin())
        .arg("pdf")
        .arg(&tex_path)
        .arg("--dark")
        .arg("-o")
        .arg(&out_pdf)
        .output()
        .unwrap();
    assert!(
        pdf_out.status.success(),
        "kollyx pdf --dark failed: {}",
        String::from_utf8_lossy(&pdf_out.stderr)
    );
    let bytes = fs::read(&out_pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(String::from_utf8_lossy(&bytes).contains("0.067 0.082 0.118 rg"));

    let lint_out = Command::new(kollyx_bin())
        .args(["lint", "--rules"])
        .output()
        .unwrap();
    assert!(lint_out.status.success());
    assert!(String::from_utf8_lossy(&lint_out.stdout).contains("L101"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_kpm_publish_search_install_yank_and_trust() {
    let tmp = fresh_tmp("klx_cli_integ_kpm");
    let reg_dir = tmp.join("registry");
    let pkg_dir = tmp.join("pkg_src");
    let consumer_dir = tmp.join("consumer");
    let trust_file = tmp.join("trusted_keys.toml");
    fs::create_dir_all(&pkg_dir).unwrap();
    fs::create_dir_all(&consumer_dir).unwrap();

    fs::write(
        pkg_dir.join("kollyx.klx"),
        r#"package cli-alg { version: "0.1.0"; kind: "package"; description: "CLI test pkg"; }"#,
    )
    .unwrap();

    let pub_out = Command::new(kollyx_bin())
        .current_dir(&pkg_dir)
        .args(["publish", "--registry"])
        .arg(&reg_dir)
        .output()
        .unwrap();
    assert!(
        pub_out.status.success(),
        "kollyx publish failed: {}",
        String::from_utf8_lossy(&pub_out.stderr)
    );
    assert!(String::from_utf8_lossy(&pub_out.stdout).contains("BLAKE3:"));

    let search_out = Command::new(kollyx_bin())
        .args(["search", "cli-alg", "--registry"])
        .arg(&reg_dir)
        .output()
        .unwrap();
    assert!(search_out.status.success());
    assert!(String::from_utf8_lossy(&search_out.stdout).contains("cli-alg"));

    let inst_out = Command::new(kollyx_bin())
        .current_dir(&consumer_dir)
        .args(["install", "cli-alg@^0.1.0", "--registry"])
        .arg(&reg_dir)
        .arg("--trust-store")
        .arg(&trust_file)
        .output()
        .unwrap();
    assert!(
        inst_out.status.success(),
        "kollyx install failed: {}",
        String::from_utf8_lossy(&inst_out.stderr)
    );
    assert!(
        consumer_dir
            .join(".kollyx/packages/cli-alg/0.1.0/kollyx.klx")
            .exists()
    );
    assert!(
        consumer_dir
            .join(".kollyx/cache/cli-alg-0.1.0.vlypkg")
            .exists()
    );
    assert!(
        consumer_dir
            .join(".kollyx/packages/cli-alg/0.1.0/docs/index.md")
            .exists()
    );
    assert!(
        consumer_dir
            .join(".kollyx/packages/cli-alg/0.1.0/docs/kollyx.md")
            .exists()
    );

    // Default (Vellyum registry) installs are recorded in `vellyum.toml`.
    let manifest = fs::read_to_string(consumer_dir.join("vellyum.toml")).unwrap();
    assert!(
        manifest.contains("cli-alg = \"^0.1.0\""),
        "manifest: {}",
        manifest
    );

    // The resolved graph is pinned in `vellyum.lock`; a frozen (`--locked`) install reproduces it.
    let lock_path = consumer_dir.join("vellyum.lock");
    let lock_txt = fs::read_to_string(&lock_path).unwrap();
    assert!(
        lock_txt.contains("name = \"cli-alg\""),
        "lock: {}",
        lock_txt
    );
    assert!(
        lock_txt.contains("version = \"0.1.0\""),
        "lock: {}",
        lock_txt
    );
    let locked_out = Command::new(kollyx_bin())
        .current_dir(&consumer_dir)
        .args(["install", "--locked", "--registry"])
        .arg(&reg_dir)
        .arg("--trust-store")
        .arg(&trust_file)
        .output()
        .unwrap();
    assert!(
        locked_out.status.success(),
        "kollyx install --locked failed: {}",
        String::from_utf8_lossy(&locked_out.stderr)
    );

    // A digest that differs from the locked one is rejected as an integrity mismatch.
    let tampered: String = lock_txt
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("blake3 = ") {
                format!("blake3 = \"{}\"", "0".repeat(64))
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&lock_path, tampered).unwrap();
    let tamper_out = Command::new(kollyx_bin())
        .current_dir(&consumer_dir)
        .args(["install", "--registry"])
        .arg(&reg_dir)
        .arg("--trust-store")
        .arg(&trust_file)
        .output()
        .unwrap();
    assert!(!tamper_out.status.success());
    assert!(
        String::from_utf8_lossy(&tamper_out.stderr).contains("integrity mismatch"),
        "stderr: {}",
        String::from_utf8_lossy(&tamper_out.stderr)
    );

    // `--external` installs an archive from a path/URL and records its source.
    let ext_dir = tmp.join("ext_consumer");
    fs::create_dir_all(&ext_dir).unwrap();
    let ext_out = Command::new(kollyx_bin())
        .current_dir(&ext_dir)
        .args(["install", "--external"])
        .arg(consumer_dir.join(".kollyx/cache/cli-alg-0.1.0.vlypkg"))
        .output()
        .unwrap();
    assert!(
        ext_out.status.success(),
        "kollyx install --external failed: {}",
        String::from_utf8_lossy(&ext_out.stderr)
    );
    assert!(
        ext_dir
            .join(".kollyx/packages/cli-alg/0.1.0/kollyx.klx")
            .exists()
    );
    let ext_manifest = fs::read_to_string(ext_dir.join("vellyum.toml")).unwrap();
    assert!(
        ext_manifest.contains("external = "),
        "manifest: {}",
        ext_manifest
    );

    // `kollyx install` with only a `vellyum.toml` restores every recorded dependency.
    let _ = fs::remove_dir_all(ext_dir.join(".kollyx/packages"));
    let restore_out = Command::new(kollyx_bin())
        .current_dir(&ext_dir)
        .args(["install"])
        .output()
        .unwrap();
    assert!(
        restore_out.status.success(),
        "kollyx install (manifest) failed: {}",
        String::from_utf8_lossy(&restore_out.stderr)
    );
    assert!(
        ext_dir
            .join(".kollyx/packages/cli-alg/0.1.0/kollyx.klx")
            .exists()
    );

    // `--locked` refuses dependencies that are not pinned in `vellyum.lock`.
    let _ = fs::remove_file(ext_dir.join("vellyum.lock"));
    let unpinned_out = Command::new(kollyx_bin())
        .current_dir(&ext_dir)
        .args(["install", "--locked"])
        .output()
        .unwrap();
    assert!(!unpinned_out.status.success());
    assert!(
        String::from_utf8_lossy(&unpinned_out.stderr).contains("not pinned"),
        "stderr: {}",
        String::from_utf8_lossy(&unpinned_out.stderr)
    );

    let yank_out = Command::new(kollyx_bin())
        .args(["yank", "cli-alg@0.1.0", "--registry"])
        .arg(&reg_dir)
        .args(["--reason", "Test retraction"])
        .output()
        .unwrap();
    assert!(yank_out.status.success());
    assert!(String::from_utf8_lossy(&yank_out.stdout).contains("Yanked cli-alg@0.1.0"));

    let trust_out = Command::new(kollyx_bin())
        .args(["trust", "--list", "--trust-store"])
        .arg(&trust_file)
        .output()
        .unwrap();
    assert!(trust_out.status.success());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_module_imports_resolve_packages_pin_versions_and_reject_cycles() {
    let tmp = fresh_tmp("klx_cli_module_imports");
    let pkgs = tmp.join(".kollyx/packages/mathlib");
    fs::create_dir_all(pkgs.join("0.1.0/geometry")).unwrap();
    fs::create_dir_all(pkgs.join("0.2.0")).unwrap();

    fs::write(
        pkgs.join("0.1.0/kollyx.klx"),
        "package mathlib { version: \"0.1.0\"; }\n",
    )
    .unwrap();
    fs::write(pkgs.join("0.1.0/vectors.klx"), "@pi = 3;\n").unwrap();
    fs::write(pkgs.join("0.1.0/geometry/mod.klx"), "@unit = 1;\n").unwrap();
    // 0.2.0 is deliberately broken: it must only be loaded when `vellyum.lock` does not pin 0.1.0.
    fs::write(
        pkgs.join("0.2.0/kollyx.klx"),
        "package mathlib { version: \"0.2.0\"; }\n",
    )
    .unwrap();
    fs::write(pkgs.join("0.2.0/vectors.klx"), "@@ broken\n").unwrap();

    let run_doc = |dir: &PathBuf| {
        Command::new(kollyx_bin())
            .current_dir(dir)
            .args(["doc"])
            .output()
            .unwrap()
    };
    let app = "package app { version: \"0.1.0\"; kind: \"package\"; description: \"app\"; }\n";

    // Without a lockfile the highest installed version (0.2.0) is used -> broken module is reported.
    fs::write(
        tmp.join("kollyx.klx"),
        format!("import \"mathlib/vectors\" as v;\n{}", app),
    )
    .unwrap();
    assert!(!run_doc(&tmp).status.success());

    // `vellyum.lock` pins 0.1.0, so the same bare import now resolves to the healthy version.
    fs::write(
        tmp.join("vellyum.lock"),
        "version = 1\n\n[[package]]\nname = \"mathlib\"\nversion = \"0.1.0\"\nkind = \"package\"\nregistry = \"https://api.vellyum.com/packages\"\nblake3 = \"\"\n",
    )
    .unwrap();
    let pinned = run_doc(&tmp);
    assert!(
        pinned.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&pinned.stderr)
    );

    // Explicit version, package root, and `dir/mod.klx` submodules.
    fs::write(
        tmp.join("kollyx.klx"),
        format!(
            "import \"mathlib@0.1.0/vectors\" as v;\nimport \"mathlib/geometry\" as g;\nimport \"pkg:mathlib\" as m;\n{}",
            app
        ),
    )
    .unwrap();
    let multi = run_doc(&tmp);
    assert!(
        multi.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&multi.stderr)
    );

    // Unknown module inside an installed package.
    fs::write(
        tmp.join("kollyx.klx"),
        format!("import \"mathlib/missing\" as x;\n{}", app),
    )
    .unwrap();
    let missing = run_doc(&tmp);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("not found"));

    // Circular relative imports are detected instead of recursing forever.
    fs::write(tmp.join("a.klx"), "import \"./b.klx\" as b;\n").unwrap();
    fs::write(tmp.join("b.klx"), "import \"./a.klx\" as a;\n").unwrap();
    fs::write(
        tmp.join("kollyx.klx"),
        format!("import \"./a.klx\" as a;\n{}", app),
    )
    .unwrap();
    let cyc = run_doc(&tmp);
    assert!(!cyc.status.success());
    assert!(
        String::from_utf8_lossy(&cyc.stderr).contains("circular import"),
        "stderr: {}",
        String::from_utf8_lossy(&cyc.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_doc_generates_markdown_directory() {
    let tmp = std::env::temp_dir().join("klx_cli_doc_dir_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("shared")).unwrap();

    fs::write(
        tmp.join("kollyx.klx"),
        r#"//! Root module documentation for doc-demo.
package doc-demo {
    version: "0.1.0";
    kind: "package";
    description: "Doc Demo";
    authors: ["Kollyx"];
    license: "MIT";
}

/// Main algebraic paper target.
paper main {
    journal: "ams";
    outputs: ["pdf"];
}
"#,
    )
    .unwrap();

    fs::write(
        tmp.join("shared/lemmas.klx"),
        r#"//! Shared lemmas module.
/// Helper lemma for commutativity.
paper lemma_helper {
    journal: "ams";
    outputs: ["pdf"];
}
"#,
    )
    .unwrap();

    let doc_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["doc"])
        .output()
        .unwrap();
    assert!(
        doc_out.status.success(),
        "kollyx doc failed: {}",
        String::from_utf8_lossy(&doc_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&doc_out.stdout);
    assert!(
        stdout.contains("kollyx doc: generated"),
        "stdout: {}",
        stdout
    );

    assert!(tmp.join("docs/index.md").exists());
    assert!(tmp.join("docs/api.md").exists());
    assert!(tmp.join("docs/kollyx.md").exists());
    assert!(tmp.join("docs/shared/lemmas.md").exists());

    let index_md = fs::read_to_string(tmp.join("docs/index.md")).unwrap();
    assert!(index_md.contains("doc-demo"));
    assert!(index_md.contains("shared/lemmas.md"));

    let lemmas_md = fs::read_to_string(tmp.join("docs/shared/lemmas.md")).unwrap();
    assert!(lemmas_md.contains("Shared lemmas module."));
    assert!(lemmas_md.contains("Helper lemma for commutativity."));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_doc_compiles_and_executes_doctests() {
    let tmp = fresh_tmp("klx_cli_doctests");
    fs::write(
        tmp.join("kollyx.klx"),
        r#"//! Module with doctests.
//! ```klx
//! # let base = 5;
//! fn sq(x) { return x * x; }
//! assert_eq(sq(base), 25);
//! ```
//!
//! ```klx,ignore
//! @@ skipped
//! ```
package doctest-demo {
    version: "0.1.0";
    kind: "package";
    description: "Doctest demo";
}

/// Checks `should_fail` doctests too.
/// ```klx,should_fail
/// assert(1 == 2);
/// ```
let ok = 1;
"#,
    )
    .unwrap();

    let ok_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["doc"])
        .output()
        .unwrap();
    assert!(
        ok_out.status.success(),
        "kollyx doc doctests failed: {}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(
        stdout.contains("doctest result: ok. 2 passed; 0 failed; 1 ignored"),
        "stdout: {}",
        stdout
    );
    let doc_md = fs::read_to_string(tmp.join("docs/kollyx.md")).unwrap();
    assert!(
        !doc_md.contains("let base = 5;"),
        "hidden `# ` line leaked into docs"
    );

    // Failing doctest must exit non-zero unless `--no-test` is passed.
    fs::write(
        tmp.join("kollyx.klx"),
        r#"/// ```klx
/// assert_eq(2, 3);
/// ```
package doctest-demo { version: "0.1.0"; kind: "package"; description: "Doctest fail"; }
"#,
    )
    .unwrap();

    let fail_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["doc"])
        .output()
        .unwrap();
    assert!(!fail_out.status.success());
    assert!(
        String::from_utf8_lossy(&fail_out.stderr).contains("FAILED"),
        "stderr: {}",
        String::from_utf8_lossy(&fail_out.stderr)
    );

    let skip_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["doc", "--no-test"])
        .output()
        .unwrap();
    assert!(skip_out.status.success());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_typed_templates_expand_into_manuscript_and_reject_bad_arguments() {
    let tmp = fresh_tmp("klx_cli_typed_templates");
    fs::create_dir_all(tmp.join("src")).unwrap();
    let klx = r#"
sources refs {
    scholze12 = arxiv:1111.4914v1 !pin;
}

template theorem_block(label: label, title: string, statement: tex, proof: tex, refs: list<cite> = []) ```tex
\begin{theorem}[{{title}}]\label{{{label}}}
{{statement}}
\end{theorem}
\begin{proof}
{{proof}}{{#if refs}} See~\cite{{{refs}}}.{{/if}}
\end{proof}
```

@main_thm = theorem_block(
    label: "thm:main",
    title: "Main result",
    statement: ```tex
        Every adic space admits étale descent.
    ```,
    proof: "Glue along the cover.",
    refs: [scholze12],
);

paper main {
    title: "Templates";
    inputs: ["src/main.tex"];
    outputs: [pdf];
}
"#;
    fs::write(tmp.join("kollyx.klx"), klx).unwrap();
    fs::write(
        tmp.join("src/main.tex"),
        "\\section{Intro}\nAs shown in Theorem~\\ref{thm:main}.\n\\klxuse{main_thm}\n",
    )
    .unwrap();

    let build_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["build", "--offline"])
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "kollyx build failed: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );
    let tex = fs::read_to_string(tmp.join("dist/main/main.tex")).unwrap();
    assert!(
        tex.contains(r"\begin{theorem}[Main result]\label{thm:main}"),
        "{}",
        tex
    );
    assert!(
        tex.contains(r"Glue along the cover. See~\cite{scholze12}."),
        "{}",
        tex
    );
    assert!(!tex.contains(r"\klxuse"), "every \\klxuse must be expanded");

    // A mistyped argument is a compile-time error pointing at the argument.
    fs::write(
        tmp.join("kollyx.klx"),
        klx.replace("title: \"Main result\"", "title: 42"),
    )
    .unwrap();
    let check_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(!check_out.status.success());
    let stderr = String::from_utf8_lossy(&check_out.stderr);
    let stdout = String::from_utf8_lossy(&check_out.stdout);
    assert!(
        stderr.contains("E0220") || stdout.contains("E0220"),
        "stderr: {}\nstdout: {}",
        stderr,
        stdout
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_let_constants_interpolation_build_vars_and_defines() {
    let tmp = fresh_tmp("klx_cli_let_constants");
    fs::create_dir_all(tmp.join("src")).unwrap();
    fs::write(
        tmp.join("kollyx.klx"),
        r#"
let year = 2026;
let edition = "1st";

paper report {
    title: "Report ${year} (${edition} ed., built ${build.date})";
    inputs: ["src/main.tex"];
    outputs: [pdf];
    variant ams {
        journal: ams;
        out_dir: "dist/report_${year}";
    }
}
"#,
    )
    .unwrap();
    fs::write(tmp.join("src/main.tex"), "\\section{Intro}\nHello.\n").unwrap();

    let build_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .env("SOURCE_DATE_EPOCH", "1796040000") // 2026-11-30T12:00:00Z
        .args([
            "build",
            "--offline",
            "-D",
            "year=2027",
            "--define",
            "edition=2nd",
        ])
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "kollyx build failed: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );
    let tex = fs::read_to_string(tmp.join("dist/report_2027/report.tex")).unwrap();
    assert!(
        tex.contains("Report 2027 (2nd ed., built 2026-11-30)"),
        "{}",
        tex
    );

    // `-D` must name a declared constant and match its type.
    for (define, code) in [("yaer=2027", "E0242"), ("year=next", "E0241")] {
        let out = Command::new(kollyx_bin())
            .current_dir(&tmp)
            .args(["check", "--offline", "-D", define])
            .output()
            .unwrap();
        assert!(!out.status.success(), "`-D {}` should fail", define);
        let all = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            all.contains(code),
            "expected {} for `-D {}`: {}",
            code,
            define,
            all
        );
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_checks_kxp_files_with_the_native_kernel() {
    let arith = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../klx-proof/examples/arith.kxp");
    let out = Command::new(kollyx_bin())
        .arg("prove")
        .arg(&arith)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout
            .lines()
            .any(|line| line.contains("claim") && line.contains("add_comm")),
        "{stdout}"
    );
    assert!(stdout.contains("10 declaration(s)"), "{stdout}");

    let tmp = fresh_tmp("klx_cli_prove");
    let bad = tmp.join("bad.kxp");
    fs::write(
        &bad,
        "data Nat {\n    zero: Nat;\n}\nclaim t: Nat => missing;\n",
    )
    .unwrap();
    // A `.kxp` path alone selects `prove`.
    let out = Command::new(kollyx_bin()).arg(&bad).output().unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(":4:17: error: unknown identifier `missing`"),
        "{stderr}"
    );

    // Every error is reported, each with its position, and checking continues.
    fs::write(
        &bad,
        "data Nat {
    zero: Nat;
}
claim a: Nat => missing;
claim b: Nat => (;
claim c: Nat => other;
define d: Nat => Nat.zero;
",
    )
    .unwrap();
    let out = Command::new(kollyx_bin()).arg(&bad).output().unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(":4:17: error: unknown identifier `missing`"),
        "{stderr}"
    );
    assert!(stderr.contains(":5:"), "{stderr}");
    assert!(
        stderr.contains(":6:17: error: unknown identifier `other`"),
        "{stderr}"
    );
    assert!(stderr.contains("3 error(s)"), "{stderr}");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_loads_the_embedded_math_stdlib_from_an_independent_project() {
    let tmp = fresh_tmp("klx_cli_embedded_stdlib");
    let source = include_str!("../../klx-proof/examples/stdlib.kxp");
    let entry = tmp.join("math.kxp");
    fs::write(&entry, format!("import \"std:core\";\n{source}")).unwrap();
    let prove = || {
        Command::new(kollyx_bin())
            .current_dir(&tmp)
            .args(["prove", "math.kxp"])
            .output()
            .unwrap()
    };
    let out = prove();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    for name in [
        "int_cancel",
        "half_plus_half",
        "member",
        "nat_monoid",
        "zero_cauchy",
        "real_approximation",
        "dot_product",
        "array_update",
        "rectangular_product",
        "matrix_vector",
    ] {
        assert!(
            stdout
                .lines()
                .any(|line| line.contains(name) && line.contains("(no axioms)")),
            "{name}: {stdout}"
        );
    }

    fs::write(
        &entry,
        "import \"std:linalg\";\n\
        define ones: Vector(Nat, Nat.one) => fn(i) => Nat.one;\n\
        define bad: Nat => Array.get(ones, Fin.last(Nat.one));\n",
    )
    .unwrap();
    let out = prove();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && stderr.contains("type mismatch"),
        "{stderr}"
    );

    fs::write(&entry, "import \"std:missing\";\n").unwrap();
    let out = prove();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && stderr.contains("unknown standard module `missing`"),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_uses_lean_style_stdlib_lemmas_and_tracks_the_classical_axiom() {
    let tmp = fresh_tmp("klx_cli_lean_stdlib");
    let entry = tmp.join("lean.kxp");
    fs::write(
        &entry,
        "import \"std:core\";\n\
        claim mul_swap(a: Nat, b: Nat, c: Nat): Nat.mul(Nat.mul(a, b), c) = Nat.mul(Nat.mul(b, a), c) {\n\
            rewrite Nat.mul_comm(a, b);\n\
        }\n\
        claim pair_back(p: Prod(Nat, Bool)): Prod.swap(Prod.swap(p)) = p => Prod.swap_swap(p);\n\
        claim lengths(xs: List(Nat), ys: List(Nat)):\n\
            List.length(List.append(xs, ys)) = List.length(List.append(ys, xs)) {\n\
            rewrite List.length_append(xs, ys), List.length_append(ys, xs), Nat.add_comm(List.length(xs), List.length(ys));\n\
        }\n\
        claim one_le_three: Nat.Le(Nat.one, Nat.succ(Nat.succ(Nat.one))) =>\n\
            Nat.le_trans(Nat.le_succ(Nat.one), Nat.le_succ(Nat.succ(Nat.one)));\n\
        claim id_injective: Function.Injective(fn(n: Nat) => n) => Function.injective_id(Nat);\n",
    )
    .unwrap();
    let prove = || {
        Command::new(kollyx_bin())
            .current_dir(&tmp)
            .args(["prove", "lean.kxp"])
            .output()
            .unwrap()
    };
    let out = prove();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    // `std:core` and everything proved from it are axiom-free.
    assert!(!stdout.contains("axioms: "), "{stdout}");
    for name in [
        "mul_swap",
        "pair_back",
        "lengths",
        "one_le_three",
        "id_injective",
        "Nat.mul_assoc",
        "congrArg",
    ] {
        assert!(
            stdout.lines().any(|line| line.contains(name)),
            "{name}: {stdout}"
        );
    }

    // Classical reasoning is opt-in, and the kernel reports the axiom it uses.
    fs::write(
        &entry,
        "import \"std:classical\";\n\
        claim dne(P: Prop, h: Not(Not(P))): P => Classical.not_not(h);\n\
        claim intuitionistic(P: Prop, h: P): Not(Not(P)) => not_not_intro(h);\n",
    )
    .unwrap();
    let out = prove();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = |name: &str| {
        stdout
            .lines()
            .find(|l| l.contains(name))
            .unwrap_or("")
            .to_string()
    };
    assert!(line(" dne ").contains("axioms: Classical.em"), "{stdout}");
    assert!(line("intuitionistic").contains("(no axioms)"), "{stdout}");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_uses_the_mathlib_style_modules_and_reports_their_axioms() {
    let tmp = fresh_tmp("klx_cli_mathlib_stdlib");
    let entry = tmp.join("math.kxp");
    fs::write(
        &entry,
        "import \"std:divisibility\";\n\
        import \"std:lists\";\n\
        import \"std:groups\";\n\
        import \"std:relations\";\n\
        claim six_even: Nat.Even(add(Nat.two, add(Nat.two, Nat.two))) =>\n\
            Nat.even_add(Nat.even_mul_two(Nat.one), Nat.even_add(Nat.even_mul_two(Nat.one), Nat.even_mul_two(Nat.one)));\n\
        claim dvd_chain(a: Nat, b: Nat, c: Nat): Nat.Dvd(a, Nat.mul(Nat.mul(a, b), c)) =>\n\
            Nat.dvd_mul_of_dvd_left(Nat.dvd_mul_right(a, b), c);\n\
        claim prime: Nat.Prime(Nat.two) => Nat.prime_two;\n\
        claim back(xs: List(Nat)): List.reverse(List.reverse(xs)) = xs => List.reverse_reverse(xs);\n\
        claim bounded(n: Nat): Nat.Le(n, Nat.max(n, Nat.zero)) => Nat.le_max_left(n, Nat.zero);\n\
        claim cancel(A: Type, op: A -> A -> A, e: A, inv: A -> A, g: Group(A, op, e, inv), a: A):\n\
            inv(inv(a)) = a => Group.inv_inv(g, a);\n\
        claim closure(r: Nat -> Nat -> Prop, a: Nat, b: Nat, h: r(a, b)): ReflTransGen(Nat, r, a, b) =>\n\
            ReflTransGen.single(h);\n",
    )
    .unwrap();
    let prove = || {
        Command::new(kollyx_bin())
            .current_dir(&tmp)
            .args(["prove", "math.kxp"])
            .output()
            .unwrap()
    };
    let out = prove();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("axioms: "), "{stdout}");
    for name in [
        "six_even",
        "dvd_chain",
        "prime",
        "back",
        "bounded",
        "cancel",
        "closure",
        "Nat.strong_induction",
    ] {
        assert!(
            stdout.lines().any(|line| line.contains(name)),
            "{name}: {stdout}"
        );
    }

    // propext, Quot.sound and choice are axioms, reported wherever they are used.
    fs::write(
        &entry,
        "import \"std:extensionality\";\n\
        import \"std:classical\";\n\
        claim sets_equal(s: Set(Nat), t: Set(Nat)): Set.union(s, t) = Set.union(t, s) => Set.union_comm_eq(s, t);\n\
        define pick(h: Nonempty(Nat)): Nat => Classical.choice(h);\n\
        claim pointwise(s: Set(Nat), t: Set(Nat)): Set.Equiv(Set.union(s, t), Set.union(t, s)) => Set.union_comm(s, t);\n",
    )
    .unwrap();
    let out = prove();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = |name: &str| {
        stdout
            .lines()
            .find(|l| l.contains(name))
            .unwrap_or("")
            .to_string()
    };
    assert!(line("sets_equal").contains("propext"), "{stdout}");
    assert!(line(" pick ").contains("Classical.choice"), "{stdout}");
    assert!(line("pointwise").contains("(no axioms)"), "{stdout}");
    // `funext` is a theorem of `std:quot`, so it depends on `Quot.sound`, not on an axiom of its own.
    assert!(
        line("sets_equal").contains("Quot.sound") && !line("sets_equal").contains("funext"),
        "{stdout}"
    );

    // Well-founded induction, quotients, and the ring laws of Int, Rat and Real.
    fs::write(
        &entry,
        "import \"std:wellfounded\";\n\
        import \"std:quot\";\n\
        import \"std:rat_value\";\n\
        import \"std:real_value\";\n\
        claim nat_wf: WellFounded(Nat, Nat.Lt) => Nat.lt_wf;\n\
        claim int_ring: Ring(Int, Int.add, Int.mul, Int.zero, Int.one, Int.neg) => Int.ring;\n\
        claim distrib(a: Int, b: Int, c: Int): Int.mul(a, Int.add(b, c)) = Int.add(Int.mul(a, b), Int.mul(a, c)) =>\n\
            Int.left_distrib(a, b, c);\n\
        claim rat_sum(a: Rat, b: Rat, c: Rat): Rat.add(Rat.add(a, b), c) = Rat.add(a, Rat.add(b, c)) =>\n\
            Rat.add_assoc(a, b, c);\n\
        claim rat_equiv(a: Rat, b: Rat, c: Rat, h: Rat.Equiv(a, b), k: Rat.Equiv(b, c)): Rat.Equiv(a, c) =>\n\
            Rat.equiv_trans(h, k);\n\
        claim real_comm(a: Real, b: Real): Real.ApproxEq(Real.mul(a, b), Real.mul(b, a)) => Real.mul_comm(a, b);\n\
        claim real_equiv: Equivalence(Real, Real.Equiv) => Real.equivalence;\n\
        claim real_cauchy(x: Real): Real.Cauchy(Real.approximants(x), Real.modulus(x)) => Real.approximants_cauchy(x);\n\
        claim rat_value_ring: Ring(Rat.Value, Rat.Value.add, Rat.Value.mul, Rat.Value.zero, Rat.Value.one, Rat.Value.neg) => Rat.Value.ring;\n\
        claim real_value_ring: Ring(Real.Value, Real.Value.add, Real.Value.mul, Real.Value.zero, Real.Value.one, Real.Value.neg) => Real.Value.ring;\n\
        define half: Rat => Rat.fraction(Int.one, Nat.one);\n\
        claim halves: Rat.Value.add(Rat.Value.ofFraction(half), Rat.Value.ofFraction(half)) = Rat.Value.one {\n\
            use Rat.Value.sound;\n\
            reflexive;\n\
        }\n\
        define classes: Type => Quot(fn(a: Nat, b: Nat) => a = b);\n\
        claim lifted: Quot.lift(fn(n: Nat) => n, fn(a, b, h: a = b) => h, Quot.mk(fn(a: Nat, b: Nat) => a = b, Nat.two)) = Nat.two {\n\
            reflexive;\n\
        }\n",
    )
    .unwrap();
    let out = prove();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = |name: &str| {
        stdout
            .lines()
            .find(|l| l.contains(name))
            .unwrap_or("")
            .to_string()
    };
    for name in [
        "nat_wf",
        "int_ring",
        "distrib",
        "rat_sum",
        "rat_equiv",
        "real_comm",
        "real_equiv",
        "real_cauchy",
        "lifted",
    ] {
        assert!(line(name).contains("(no axioms)"), "{name}: {stdout}");
    }
    for name in ["rat_value_ring", "real_value_ring", "halves"] {
        assert!(
            line(name).contains("(axioms: Quot.sound)"),
            "{name}: {stdout}"
        );
    }
    assert!(line("primitive Quot").contains("(no axioms)"), "{stdout}");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_uses_classes_instances_and_notation() {
    let tmp = fresh_tmp("klx_cli_classes");
    let entry = tmp.join("classes.kxp");
    fs::write(
        &entry,
        "import \"std:int_ring\";
        claim nat_sum: 2 + 3 = 5 { reflexive; }
        claim int_arith: (2 : Int) * 3 - 7 = -1 { reflexive; }
        claim int_square(a: Int, b: Int): (a + b) * (a + b) = a * a + (a * b + b * a) + b * b =>
            CommRing.square_of_sum(a, b);
        claim generic(A: Type, instance r: CommRing(A), a: A): a * 0 + a = a {
            rewrite CommRing.mul_zero(a), CommRing.zero_add(a);
        }
        structure Point { x: Int; y: Int; }
        define Point.add(p: Point, q: Point): Point => Point.mk(Point.x(p) + Point.x(q), Point.y(p) + Point.y(q));
        instance Point.instAdd: Add(Point) => Add.mk(Point, Point.add);
        claim point_x(p: Point, q: Point): Point.x(p + q) = Point.x(p) + Point.x(q) { reflexive; }
",
    )
    .unwrap();
    let out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "classes.kxp"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    for name in [
        "nat_sum",
        "int_arith",
        "int_square",
        "generic",
        "point_x",
        "Int.commRing",
    ] {
        assert!(
            stdout
                .lines()
                .any(|l| l.contains(name) && l.contains("(no axioms)")),
            "{name}: {stdout}"
        );
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_automates_with_decide_simp_generalizing_and_cases() {
    let tmp = fresh_tmp("klx_cli_automation");
    let entry = tmp.join("auto.kxp");
    fs::write(
        &entry,
        "import \"std:decidable\";
        import \"std:lists\";
        import \"std:classes\";
        claim small: 2 + 3 = 5 ∧ ¬(4 = 5) ∧ (3 : Nat) ≤ 7 { decide; }
        claim lists(xs: List(Nat)): List.length(List.append(xs, List.nil(Nat))) = add(List.length(xs), 0) { simp; }
        claim ring(A: Type, instance r: CommRing(A), a: A): (a + 0) * 1 = a { simp; }
        claim false_claim: (7 : Nat) ≤ 3 { decide; }
",
    )
    .unwrap();
    let out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "auto.kxp"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("auto.kxp:7:") && stderr.contains("is false"),
        "{stderr}"
    );
    assert!(stderr.contains("1 error(s)"), "{stderr}");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_ring_and_omega_produce_kernel_checked_proofs() {
    let tmp = fresh_tmp("klx_cli_ring_omega");
    let entry = tmp.join("arith.kxp");
    fs::write(
        &entry,
        "import \"std:ring\";
        claim cube(a: Int, b: Int): (a + b) * (a + b) * (a + b) = a * a * a + 3 * (a * a * b) + 3 * (a * b * b) + b * b * b { ring; }
        claim generic(A: Type, instance r: CommRing(A), x: A, y: A): (x + y) * (x - y) = x * x - y * y { ring; }
        claim naturals(n: Nat): (n + 1) * (n + 1) = n * n + 2 * n + 1 { ring; }
        claim linear(x: Nat, y: Nat, h1: x + y ≤ 10, h2: 3 ≤ x): y ≤ 7 { omega; }
        claim strict(a: Nat, b: Nat, h: a = b + 3): b < a { omega; }
        claim impossible(a: Nat, h: a + 2 ≤ 1): False { omega; }
        claim wrong(a: Int, b: Int): (a + b) * (a + b) = a * a + b * b { ring; }
        claim unprovable(a: Nat, b: Nat): a ≤ b { omega; }
",
    )
    .unwrap();
    let out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "arith.kxp"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("arith.kxp:8:") && stderr.contains("different polynomials"),
        "{stderr}"
    );
    assert!(
        stderr.contains("arith.kxp:9:") && stderr.contains("`omega` could not prove"),
        "{stderr}"
    );
    assert!(stderr.contains("2 error(s)"), "{stderr}");
    let _ = fs::remove_dir_all(&tmp);
}

/// Accepts `count` HTTP requests on a free local port, answers `200 OK`, and
/// returns the port and a handle yielding each request's header block.
fn capture_http_headers(count: usize) -> (u16, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..count {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            let text = String::from_utf8_lossy(&raw).to_string();
            seen.push(text.split("\r\n\r\n").next().unwrap_or("").to_string());
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
        seen
    });
    (port, handle)
}

fn bearer(headers: &str) -> Option<&str> {
    headers
        .lines()
        .find_map(|l| l.strip_prefix("Authorization: Bearer "))
}

#[test]
fn registry_tokens_come_from_the_flag_the_environment_or_kollyx_login() {
    let tmp = fresh_tmp("klx_cli_login");
    let home = tmp.join("home");
    fs::create_dir_all(&home).unwrap();
    let kollyx = |args: &[&str], env_token: Option<&str>, stdin: Option<&str>| {
        use std::io::Write;
        let mut cmd = Command::new(kollyx_bin());
        cmd.current_dir(&tmp)
            .args(args)
            // No signing key and no project: only the token matters here.
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env_remove("KOLLYX_REGISTRY")
            .env_remove("KOLLYX_TOKEN")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if let Some(t) = env_token {
            cmd.env("KOLLYX_TOKEN", t);
        }
        let mut child = cmd.spawn().unwrap();
        if let Some(text) = stdin {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(text.as_bytes())
                .unwrap();
        }
        drop(child.stdin.take());
        child.wait_with_output().unwrap()
    };

    // Errors that need no credential store.
    let out = kollyx(
        &["login", "--registry", "./local-registry", "--token", "x"],
        None,
        None,
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("E0996"));
    let out = kollyx(
        &["login", "--registry", "http://127.0.0.1:9"],
        None,
        Some(""),
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no token was given"));

    // `--token` beats `KOLLYX_TOKEN`, which beats nothing.
    let (port, server) = capture_http_headers(2);
    let registry = format!("http://127.0.0.1:{port}");
    let yank = [
        "yank",
        "demo@1.0.0",
        "--registry",
        registry.as_str(),
        "--reason",
        "test",
    ];
    assert!(kollyx(&yank, Some("from-env"), None).status.success());
    let mut with_flag = yank.to_vec();
    with_flag.extend(["--token", "from-flag"]);
    assert!(kollyx(&with_flag, Some("from-env"), None).status.success());
    let seen = server.join().unwrap();
    assert_eq!(bearer(&seen[0]), Some("from-env"), "{seen:?}");
    assert_eq!(bearer(&seen[1]), Some("from-flag"), "{seen:?}");

    // `kollyx login` stores the token in the system store; `yank` then sends it
    // with no flag. Windows always has Credential Manager; elsewhere the
    // keychain or Secret Service may be missing on CI, so it is opt-in.
    if cfg!(windows) || std::env::var("KOLLYX_TEST_CREDENTIAL_STORE").as_deref() == Ok("1") {
        let (port, server) = capture_http_headers(1);
        let registry = format!("http://127.0.0.1:{port}");
        let login = kollyx(
            &["login", "--registry", registry.as_str()],
            None,
            Some("stored-token\n"),
        );
        assert!(
            login.status.success(),
            "{}",
            String::from_utf8_lossy(&login.stderr)
        );
        let yank = [
            "yank",
            "demo@1.0.0",
            "--registry",
            registry.as_str(),
            "--reason",
            "test",
        ];
        let out = kollyx(&yank, None, None);
        let logout = kollyx(&["logout", "--registry", registry.as_str()], None, None);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(bearer(&server.join().unwrap()[0]), Some("stored-token"));
        assert!(String::from_utf8_lossy(&logout.stdout).contains("Removed the token"));
        let again = kollyx(&["logout", "--registry", registry.as_str()], None, None);
        assert!(String::from_utf8_lossy(&again.stdout).contains("No token was stored"));
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn stdlib_reference_examples_are_checked_by_the_kernel() {
    // Every ```kxp block that starts with an `import` in docs/verification/stdlib/
    // is a complete file and must pass the same checker used by `kollyx prove`.
    let docs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/verification/stdlib");
    let tmp = fresh_tmp("klx_cli_stdlib_reference");
    let mut checked = 0;
    let mut pages: Vec<_> = fs::read_dir(&docs)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    pages.sort();
    for page in pages
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
    {
        let text = fs::read_to_string(page).unwrap().replace("\r\n", "\n");
        let blocks = text.split("```kxp\n").skip(1);
        let page_name = page.file_stem().unwrap().to_string_lossy().to_string();
        let mut index = 0;
        for rest in blocks {
            let block = rest.split("\n```").next().unwrap();
            index += 1;
            if !block.starts_with("import ") {
                continue;
            }
            let file = tmp.join(format!("{page_name}_{index}.kxp"));
            fs::write(&file, block).unwrap();
            let result = klx_proof::check_file(&file);
            assert!(
                result.is_ok(),
                "{page_name}.md example {index} failed:\n{}",
                result
                    .err()
                    .map_or_else(String::new, |error| error.to_string())
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 17,
        "only {checked} examples found in {}",
        docs.display()
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn proof_and_bridge_guide_examples_are_checked_by_the_kernel() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tmp = fresh_tmp("klx_cli_guide_kxp");
    let mut checked = 0usize;
    for dir in [
        repo_root.join("docs/verification"),
        repo_root.join("docs/proof-bridge"),
    ] {
        let mut pages: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        pages.sort();
        for page in pages
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "md"))
        {
            let text = fs::read_to_string(page).unwrap().replace("\r\n", "\n");
            let page_name = page.file_stem().unwrap().to_string_lossy().to_string();
            for (index, rest) in text.split("```kxp\n").skip(1).enumerate() {
                let block = rest.split("\n```").next().unwrap();
                if !block.contains("import ") {
                    continue;
                }
                let file = tmp.join(format!("{page_name}_{}.kxp", index + 1));
                fs::write(&file, block).unwrap();
                let result = klx_proof::check_file(&file);
                assert!(
                    result.is_ok(),
                    "{} example {} failed:\n{}",
                    page.display(),
                    index + 1,
                    result
                        .err()
                        .map_or_else(String::new, |error| error.to_string())
                );
                checked += 1;
            }
        }
    }
    assert!(checked >= 19, "only {checked} kxp guide examples found");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn docs_internal_links_resolve_with_exact_case() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut md_files = vec![repo_root.join("README.md")];
    fn collect_md(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for entry in entries {
            if entry.is_dir() {
                collect_md(&entry, out);
            } else if entry.extension().is_some_and(|e| e == "md") {
                out.push(entry);
            }
        }
    }
    collect_md(&repo_root.join("docs"), &mut md_files);

    let mut broken = Vec::new();
    for file in &md_files {
        let raw = fs::read_to_string(file).unwrap().replace("\r\n", "\n");
        let mut in_fence = false;
        let mut fence_len = 0usize;
        for (line_no, line) in raw.lines().enumerate() {
            let trimmed = line.trim();
            let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
            if ticks >= 3 {
                if !in_fence {
                    in_fence = true;
                    fence_len = ticks;
                    continue;
                } else if ticks >= fence_len && trimmed[ticks..].trim().is_empty() {
                    in_fence = false;
                    continue;
                }
            }
            if in_fence {
                continue;
            }
            // Strip inline code spans (`...`, ``...``) before scanning for `[text](target)`.
            let mut plain = String::with_capacity(line.len());
            let line_bytes = line.as_bytes();
            let mut k = 0usize;
            let mut in_ticks = 0usize;
            while k < line_bytes.len() {
                if line_bytes[k] == b'`' {
                    let start = k;
                    while k < line_bytes.len() && line_bytes[k] == b'`' {
                        k += 1;
                    }
                    let count = k - start;
                    if in_ticks == 0 {
                        in_ticks = count;
                    } else if count == in_ticks {
                        in_ticks = 0;
                    }
                    continue;
                }
                let ch = line[k..].chars().next().unwrap();
                if in_ticks == 0 {
                    plain.push(ch);
                }
                k += ch.len_utf8();
            }
            let bytes = plain.as_bytes();
            let mut pos = 0;
            while let Some(open_rel) = plain[pos..].find("](") {
                let target_start = pos + open_rel + 2;
                let Some(close_rel) = bytes[target_start..].iter().position(|&b| b == b')') else {
                    break;
                };
                let target = plain[target_start..target_start + close_rel].trim();
                pos = target_start + close_rel + 1;
                if target.is_empty()
                    || target.starts_with("http://")
                    || target.starts_with("https://")
                    || target.starts_with("mailto:")
                    || target.starts_with('#')
                {
                    continue;
                }
                let path_part = target.split('#').next().unwrap_or("");
                if path_part.is_empty() {
                    continue;
                }
                let base_dir = if path_part.starts_with('/') {
                    &repo_root
                } else {
                    file.parent().unwrap()
                };
                let rel = path_part.trim_start_matches('/');
                let mut cur = base_dir.to_path_buf();
                let mut ok = true;
                for comp in std::path::Path::new(rel).components() {
                    match comp {
                        std::path::Component::CurDir => {}
                        std::path::Component::ParentDir => {
                            cur = cur.parent().unwrap_or(&cur).to_path_buf();
                        }
                        std::path::Component::Normal(name) => {
                            let name_str = name.to_string_lossy();
                            let found = cur.is_dir()
                                && fs::read_dir(&cur)
                                    .unwrap()
                                    .filter_map(Result::ok)
                                    .any(|e| e.file_name().to_string_lossy() == name_str);
                            if !found {
                                ok = false;
                                break;
                            }
                            cur.push(name);
                        }
                        _ => {}
                    }
                }
                if ok && cur.is_dir() {
                    ok = cur.join("index.md").is_file();
                } else if ok {
                    ok = cur.exists();
                }
                if !ok {
                    broken.push(format!("{}:{} -> {target}", file.display(), line_no + 1));
                }
            }
        }
    }
    assert!(
        broken.is_empty(),
        "Broken or case-mismatched internal documentation links:\n{}",
        broken.join("\n")
    );
}

#[test]
fn docs_klx_and_kxs_blocks_parse_cleanly() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut md_files = Vec::new();
    fn collect_md(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for entry in entries {
            if entry.is_dir() {
                collect_md(&entry, out);
            } else if entry.extension().is_some_and(|e| e == "md") {
                out.push(entry);
            }
        }
    }
    collect_md(&repo_root.join("docs"), &mut md_files);

    let mut klx_checked = 0usize;
    let mut kxs_checked = 0usize;
    let mut failures = Vec::new();

    for file in md_files {
        let raw = fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
        let lines: Vec<&str> = raw.lines().collect();
        let mut i = 0usize;
        while i < lines.len() {
            let trimmed = lines[i].trim();
            let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
            if ticks >= 3 {
                let lang = trimmed[ticks..].split_whitespace().next().unwrap_or("");
                i += 1;
                let mut body = Vec::new();
                while i < lines.len() {
                    let close = lines[i].trim();
                    let ct = close.bytes().take_while(|&b| b == b'`').count();
                    if ct >= ticks && close[ct..].trim().is_empty() {
                        break;
                    }
                    body.push(lines[i]);
                    i += 1;
                }
                let code = body.join("\n");
                if matches!(lang, "klx" | "kollyx") {
                    // Skip illustrative fragments with ellipsis/placeholder syntax.
                    if !code.contains("...")
                        && !code.contains("<name>")
                        && !code.contains("<target_name>")
                    {
                        if let Err(err) = klx_syntax::parse_str(&code, file.display().to_string()) {
                            failures.push(format!(
                                "{}: `klx` parse error: {}",
                                file.display(),
                                err.message
                            ));
                        } else {
                            klx_checked += 1;
                        }
                    }
                } else if lang == "kxs" {
                    if let Err(err) = klx_pdf::StyleSheet::parse(&code) {
                        failures.push(format!("{}: `kxs` parse error: {err}", file.display()));
                    } else {
                        kxs_checked += 1;
                    }
                }
            }
            i += 1;
        }
    }

    assert!(klx_checked >= 20, "only {klx_checked} klx blocks checked");
    assert!(kxs_checked >= 1, "only {kxs_checked} kxs blocks checked");
    assert!(
        failures.is_empty(),
        "Documentation `.klx`/`.kxs` parse failures:\n{}",
        failures.join("\n")
    );
}

#[test]
fn cli_prove_handles_repeated_relative_imports_and_reports_cycles() {
    let tmp = fresh_tmp("klx_cli_proof_imports");
    fs::create_dir_all(tmp.join("nested")).unwrap();
    fs::write(tmp.join("base.kxp"), "data Nat { zero: Nat; }\n").unwrap();
    fs::write(
        tmp.join("nested/helper.kxp"),
        "import \"../base.kxp\";\ndefine zero: Nat => Nat.zero;\n",
    )
    .unwrap();
    let root = tmp.join("main.kxp");
    fs::write(
        &root,
        "import \"./base.kxp\";\nimport \"nested/helper.kxp\";\ndefine example: Nat => zero;\n",
    )
    .unwrap();
    let run = || {
        Command::new(kollyx_bin())
            .arg("prove")
            .arg(&root)
            .output()
            .unwrap()
    };
    let out = run();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("3 declaration(s)"));

    fs::write(tmp.join("base.kxp"), "import \"./main.kxp\";\n").unwrap();
    let out = run();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("base.kxp:1:8: error: import cycle"),
        "{error}"
    );
    assert!(error.matches("main.kxp").count() >= 2, "{error}");

    fs::write(tmp.join("base.kxp"), "import \"./missing.kxp\";\n").unwrap();
    let out = run();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("cannot import `./missing.kxp`"),
        "{error}"
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_formal_checks_native_claims_and_locks_their_imports() {
    let tmp = fresh_tmp("klx_cli_native_formal");
    let spec = r#"
@formal native {
    prover: "kollyx";
    repo: "main.kxp";
    bindings: {
        "thm:identity": "identity";
        "thm:conditional": { decl: "conditional"; status: "verified"; };
    };
}
paper demo {
    title: "Proofs";
    inputs: ["paper.tex"];
    outputs: [web-paper];
    variant ams { journal: ams; out_dir: "dist/ams"; }
}
"#;
    fs::write(tmp.join("kollyx.klx"), spec).unwrap();
    fs::write(
        tmp.join("paper.tex"),
        r"
\begin{theorem}[Identity]\label{thm:identity}
Every proposition implies itself.
\end{theorem}
\begin{theorem}[Conditional]\label{thm:conditional}
The assumed proposition holds.
\end{theorem}
",
    )
    .unwrap();
    let foundation = tmp.join("foundation.kxp");
    fs::write(&foundation, "assume P: Prop;\nassume witness: P;\n").unwrap();
    fs::write(tmp.join("main.kxp"), "import \"./foundation.kxp\";\nclaim identity(A: Prop): A -> A { take h; conclude h; }\nclaim conditional: P => witness;\n").unwrap();
    let run = |args: &[&str]| {
        Command::new(kollyx_bin())
            .current_dir(&tmp)
            .args(args)
            .output()
            .unwrap()
    };
    let out = run(&["check", "--offline"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("[Kollyx]:")
            && stdout.contains("axiom-dependent")
            && stdout.contains("axioms: P, witness"),
        "{stdout}"
    );

    let out = run(&["build", "--offline"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = fs::read_to_string(tmp.join("dist/ams/demo.html")).unwrap();
    assert!(
        html.contains("Kollyx (verified)")
            && html.contains("Kollyx (axiom-dependent)")
            && html.contains("Axioms: P, witness")
    );
    let lock = fs::read_to_string(tmp.join("kollyx.lock")).unwrap();
    assert!(lock.contains("proof_source_blake3") && lock.contains("toolchain = \"kollyx\""));
    let out = run(&["check", "--offline", "--locked"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    fs::write(
        &foundation,
        "// New source hash\nassume P: Prop;\nassume witness: P;\n",
    )
    .unwrap();
    let out = run(&["check", "--offline", "--locked"]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("E0308"));

    fs::write(
        tmp.join("kollyx.klx"),
        spec.replace("\"identity\"", "\"witness\""),
    )
    .unwrap();
    let out = run(&["check", "--offline"]);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("must be a checked `claim`"),
        "{error}"
    );

    fs::write(tmp.join("kollyx.klx"), spec).unwrap();
    fs::write(&foundation, "define bad: Prop => missing;\n").unwrap();
    let out = run(&["check", "--offline"]);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("E0343") && error.contains("foundation.kxp:1:21"),
        "{error}"
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_reuses_checked_standard_modules_from_the_cache() {
    let tmp = fresh_tmp("klx_cli_proof_cache");
    let cache = tmp.join("cache");
    let entry = tmp.join("cached.kxp");
    fs::write(
        &entry,
        "import \"std:arith\";\nclaim four: add(2, 2) = 4 { reflexive; }\n",
    )
    .unwrap();
    let prove = |cache: &std::path::Path, extra: &[&str]| {
        Command::new(kollyx_bin())
            .current_dir(&tmp)
            .env("KOLLYX_CACHE_DIR", cache)
            .env_remove("KOLLYX_PROOF_CACHE")
            .arg("prove")
            .args(extra)
            .arg("cached.kxp")
            .output()
            .unwrap()
    };
    let snapshots = |cache: &std::path::Path| -> Vec<PathBuf> {
        fs::read_dir(cache.join("proofs"))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "snapshot"))
                    .collect()
            })
            .unwrap_or_default()
    };

    let succeeded = |out: &std::process::Output| {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };

    // `--no-cache` checks from source and writes nothing.
    let uncached = prove(&cache, &["--no-cache"]);
    succeeded(&uncached);
    assert!(snapshots(&cache).is_empty());

    // The first run writes a snapshot; the next one reads it. Same output.
    let cold = prove(&cache, &[]);
    succeeded(&cold);
    assert_eq!(snapshots(&cache).len(), 1);
    let warm = prove(&cache, &[]);
    succeeded(&warm);
    assert_eq!(cold.stdout, uncached.stdout);
    assert_eq!(warm.stdout, uncached.stdout);

    // A damaged snapshot is ignored and rebuilt.
    let file = snapshots(&cache).remove(0);
    let mut bytes = fs::read(&file).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    fs::write(&file, &bytes).unwrap();
    let repaired = prove(&cache, &[]);
    succeeded(&repaired);
    assert_eq!(repaired.stdout, uncached.stdout);
    assert_ne!(fs::read(&file).unwrap(), bytes);

    // Errors in the file itself are reported the same way with a warm cache.
    fs::write(
        &entry,
        "import \"std:arith\";\nclaim five: add(2, 2) = 5 { reflexive; }\n",
    )
    .unwrap();
    let warm_error = prove(&cache, &[]);
    let source_error = prove(&cache, &["--no-cache"]);
    assert!(!warm_error.status.success());
    assert_eq!(warm_error.stderr, source_error.stderr);
    assert_eq!(warm_error.stdout, source_error.stdout);

    // `KOLLYX_PROOF_CACHE=off` disables it too.
    let other = tmp.join("other-cache");
    let out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .env("KOLLYX_CACHE_DIR", &other)
        .env("KOLLYX_PROOF_CACHE", "off")
        .args(["prove", "cached.kxp"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(snapshots(&other).is_empty());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_pub_encapsulation_for_klx_and_kxp() {
    let tmp = fresh_tmp("klx_cli_pub_encapsulation");
    let pkg_dir = tmp.join(".kollyx/packages/privlib/0.1.0");
    fs::create_dir_all(&pkg_dir).unwrap();

    fs::write(
        pkg_dir.join("kollyx.klx"),
        r#"package privlib { version: "0.1.0"; }
let secret_scale = 3;
pub let public_factor = 2;

fn helper(x: int) {
    return x * secret_scale;
}

pub fn compute(x: int) {
    return helper(x) + public_factor;
}

template internal_tpl(body: tex) ```tex
\emph{{{body}}}
```

pub template public_tpl(body: tex) ```tex
\textbf{{{body}}}
```
"#,
    )
    .unwrap();

    // Public items work (including `pub fn` calling private `helper` and reading private `let`).
    fs::write(
        tmp.join("kollyx.klx"),
        r#"import "privlib" as p;
package consumer { version: "0.1.0"; kind: "package"; description: "pub test"; }
let out_val = p.compute(4);
@frag = p.public_tpl(body: "ok");
/// ```klx
/// assert_eq(14, 14);
/// ```
paper main {
    title: "Result ${out_val}";
    outputs: [pdf];
}
"#,
    )
    .unwrap();

    let ok_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(
        ok_out.status.success(),
        "public import failed: {}",
        String::from_utf8_lossy(&ok_out.stderr)
    );

    // Selective imports (`import { compute, public_factor as pf, public_tpl } from "privlib";`)
    fs::write(
        tmp.join("kollyx.klx"),
        r#"import { compute, public_factor as pf, public_tpl } from "privlib";
package consumer { version: "0.1.0"; kind: "package"; description: "selective import"; }
let out_val = compute(4) + pf;
@frag = public_tpl(body: "selective");
paper main {
    title: "Selective ${out_val}";
    outputs: [pdf];
}
"#,
    )
    .unwrap();
    let sel_ok = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(
        sel_ok.status.success(),
        "selective import failed: {}",
        String::from_utf8_lossy(&sel_ok.stderr)
    );

    // Selective import of a private symbol fails with E0270.
    fs::write(
        tmp.join("kollyx.klx"),
        r#"import { helper } from "privlib";
"#,
    )
    .unwrap();
    let sel_priv = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(!sel_priv.status.success());
    let err_sel_priv = String::from_utf8_lossy(&sel_priv.stderr);
    assert!(
        err_sel_priv.contains("E0270") && err_sel_priv.contains("private"),
        "{err_sel_priv}"
    );

    // Selective import of an unknown symbol fails with E0271.
    fs::write(
        tmp.join("kollyx.klx"),
        r#"import { does_not_exist } from "privlib";
"#,
    )
    .unwrap();
    let sel_missing = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(!sel_missing.status.success());
    let err_sel_missing = String::from_utf8_lossy(&sel_missing.stderr);
    assert!(
        err_sel_missing.contains("E0271") && err_sel_missing.contains("not found"),
        "{err_sel_missing}"
    );

    // Private `fn` fails with E0270.
    fs::write(
        tmp.join("kollyx.klx"),
        r#"import "privlib" as p;
let bad = p.helper(4);
"#,
    )
    .unwrap();
    let priv_fn = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(!priv_fn.status.success());
    let err_fn = String::from_utf8_lossy(&priv_fn.stderr);
    assert!(
        err_fn.contains("E0270") && err_fn.contains("private"),
        "{err_fn}"
    );

    // Private `let` fails with E0270.
    fs::write(
        tmp.join("kollyx.klx"),
        r#"import "privlib" as p;
let bad = p.secret_scale;
"#,
    )
    .unwrap();
    let priv_let = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(!priv_let.status.success());
    let err_let = String::from_utf8_lossy(&priv_let.stderr);
    assert!(
        err_let.contains("E0270") && err_let.contains("private"),
        "{err_let}"
    );

    // Private `template` fails with E0270.
    fs::write(
        tmp.join("kollyx.klx"),
        r#"import "privlib" as p;
@bad = p.internal_tpl(body: "x");
"#,
    )
    .unwrap();
    let priv_tpl = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["check", "--offline"])
        .output()
        .unwrap();
    assert!(!priv_tpl.status.success());
    let err_tpl = String::from_utf8_lossy(&priv_tpl.stderr);
    assert!(
        err_tpl.contains("E0270") && err_tpl.contains("private"),
        "{err_tpl}"
    );

    // `.kxp` `pub claim` vs private `claim`:
    fs::write(
        tmp.join("lemmas.kxp"),
        r#"claim hidden_id(A: Prop): A -> A { take h; conclude h; }
pub claim public_id(A: Prop): A -> A { conclude hidden_id(A); }
"#,
    )
    .unwrap();
    fs::write(
        tmp.join("use_pub.kxp"),
        r#"import "./lemmas.kxp";
claim ok(P: Prop): P -> P { conclude public_id(P); }
"#,
    )
    .unwrap();
    let kxp_ok = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "use_pub.kxp"])
        .output()
        .unwrap();
    assert!(
        kxp_ok.status.success(),
        "pub claim import failed: {}",
        String::from_utf8_lossy(&kxp_ok.stderr)
    );

    fs::write(
        tmp.join("use_priv.kxp"),
        r#"import "./lemmas.kxp";
claim bad(P: Prop): P -> P { conclude hidden_id(P); }
"#,
    )
    .unwrap();
    let kxp_priv = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "use_priv.kxp"])
        .output()
        .unwrap();
    assert!(!kxp_priv.status.success());
    let kxp_err = String::from_utf8_lossy(&kxp_priv.stderr);
    assert!(kxp_err.contains("is private to"), "{kxp_err}");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_test_runs_static_doctests_cas_and_formal_in_one_report() {
    let tmp = fresh_tmp("klx_cli_unified_test");

    fs::write(
        tmp.join("proofs.kxp"),
        "claim id(A: Prop): A -> A { take h; conclude h; }\n",
    )
    .unwrap();
    fs::write(
        tmp.join("paper.tex"),
        "\\begin{theorem}[Identity]\\label{thm:id}\nEvery proposition implies itself.\n\\end{theorem}\n",
    )
    .unwrap();
    fs::write(
        tmp.join("kollyx.klx"),
        r#"//! ```klx
//! assert_eq(2 + 3, 5);
//! ```
package test-demo {
    version: "0.1.0";
    kind: "package";
    description: "Unified test command";
}

@verify alg {
    identity sq_sum { lhs: "(a + b)^2"; rhs: "a^2 + 2*a*b + b^2"; }
}

@formal native {
    prover: "kollyx";
    repo: "proofs.kxp";
    bindings: { "thm:id": "id"; };
}

paper main {
    inputs: ["paper.tex"];
    outputs: [pdf];
}
"#,
    )
    .unwrap();

    let ok_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["test"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(
        ok_out.status.success(),
        "kollyx test failed:\nstdout: {}\nstderr: {}",
        stdout,
        String::from_utf8_lossy(&ok_out.stderr)
    );
    assert!(stdout.contains("[static]   PASS"), "{stdout}");
    assert!(
        stdout.contains("[doctests] PASS (1 passed, 0 failed, 0 ignored)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("[cas]      PASS (1/1 checks passed)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("[formal]   PASS (1/1 set(s) checked)"),
        "{stdout}"
    );
    assert!(stdout.contains("test result: ok."), "{stdout}");

    // Failing doctest causes non-zero exit with `test result: FAILED.`
    fs::write(
        tmp.join("kollyx.klx"),
        r#"//! ```klx
//! assert_eq(1, 2);
//! ```
package test-demo { version: "0.1.0"; kind: "package"; description: "Unified test fail"; }
"#,
    )
    .unwrap();
    let fail_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["test"])
        .output()
        .unwrap();
    assert!(!fail_out.status.success());
    let fail_stdout = String::from_utf8_lossy(&fail_out.stdout);
    assert!(fail_stdout.contains("[doctests] FAIL"), "{fail_stdout}");
    assert!(
        fail_stdout.contains("test result: FAILED."),
        "{fail_stdout}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_prove_emits_proof_time_warnings_and_respects_strict() {
    let tmp = fresh_tmp("klx_cli_proof_warnings");
    let file = tmp.join("warn.kxp");

    fs::write(
        &file,
        r#"assume Ax: Prop;
assume ax_witness: Ax;

claim uses_axiom: Ax {
    conclude ax_witness;
}

claim unused_ctx(P: Prop, unused_h: P, Q: Prop): P -> Q -> Q {
    take unused_p;
    take h;
    conclude h;
}

claim dead_derive(P: Prop): P -> P {
    derive dead_step: P -> P {
        take x;
        conclude x;
    }
    take p;
    conclude p;
}
"#,
    )
    .unwrap();

    // Without `--strict`: warnings are emitted to stderr, exit code is 0.
    let ok_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "warn.kxp"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&ok_out.stderr);
    assert!(ok_out.status.success(), "stderr: {stderr}");
    assert!(
        stderr.contains("warning[PW001]"),
        "expected PW001 (axiom): {stderr}"
    );
    assert!(
        stderr.contains("warning[PW002]"),
        "expected PW002 (unused hypothesis): {stderr}"
    );
    assert!(
        stderr.contains("warning[PW003]"),
        "expected PW003 (dead derive step): {stderr}"
    );

    // With `--strict`: warnings fail with non-zero exit code.
    let strict_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "--strict", "warn.kxp"])
        .output()
        .unwrap();
    assert!(!strict_out.status.success());
    let strict_err = String::from_utf8_lossy(&strict_out.stderr);
    assert!(strict_err.contains("--strict"), "{strict_err}");

    // Clean proof without axioms, unused hypotheses, or dead steps passes `--strict` cleanly.
    fs::write(
        &file,
        "claim clean(P: Prop): P -> P { take p; conclude p; }\n",
    )
    .unwrap();
    let clean_out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "--strict", "warn.kxp"])
        .output()
        .unwrap();
    assert!(
        clean_out.status.success(),
        "clean proof failed under --strict: {}",
        String::from_utf8_lossy(&clean_out.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_inductive_and_induction_tactic_check_structural_recursion() {
    let tmp = fresh_tmp("klx_cli_inductive_kw");
    let file = tmp.join("ind.kxp");

    fs::write(
        &file,
        r#"import "std:core";

inductive MyNat: Type {
    zero: MyNat;
    succ(n: MyNat): MyNat;
}

define plus: MyNat -> MyNat -> MyNat
    | MyNat.zero, m => m
    | MyNat.succ(k), m => MyNat.succ(plus(k, m));

claim plus_zero_right(n: MyNat): plus(n, MyNat.zero) = n {
    induction n {
        case zero {
            reflexive;
        }
        case succ(k, ih) {
            rewrite ih;
        }
    }
}
"#,
    )
    .unwrap();

    let out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "ind.kxp"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "kollyx prove with inductive/induction failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("MyNat") && stdout.contains("plus_zero_right"),
        "{stdout}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_small_tactics_left_right_assumption_split_rewrite() {
    let tmp = fresh_tmp("klx_cli_small_tactics");
    let file = tmp.join("tactics.kxp");

    fs::write(
        &file,
        r#"import "std:core";

claim or_left(P: Prop, Q: Prop): P -> Or(P, Q) {
    take hp;
    left;
    assumption;
}

claim or_right(P: Prop, Q: Prop): Q -> Or(P, Q) {
    take hq;
    right;
    assumption;
}

claim or_comm_tactics(P: Prop, Q: Prop): Or(P, Q) -> Or(Q, P) {
    take h;
    split h {
        case left(hp) {
            right;
            assumption;
        }
        case right(hq) {
            left;
            assumption;
        }
    }
}
"#,
    )
    .unwrap();

    let out = Command::new(kollyx_bin())
        .current_dir(&tmp)
        .args(["prove", "tactics.kxp"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "kollyx prove small tactics failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("or_left")
            && stdout.contains("or_right")
            && stdout.contains("or_comm_tactics"),
        "{stdout}"
    );

    let _ = fs::remove_dir_all(&tmp);
}
