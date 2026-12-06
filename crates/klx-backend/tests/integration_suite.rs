//! End-to-end integration test suite for `klx-backend`, `klx-resolve`, `klx-pdf`, `klx-eval`, and `klx-syntax`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use klx_analyze::analyze_plan;
use klx_backend::{
    CapsuleOptions, KpmRegistry, PublishOptions, YankOptions, build_registry_chain,
    build_reproducibility_capsule, compile_all_targets, generate_and_save_ml_kem_keypair,
    install_packages, install_packages_with_kem, install_packages_with_mirrors, publish_project,
    search_registry_with_mirrors, sync_registry, yank_package,
};
use klx_eval::{
    EvalContext, Evaluator, FormalBinding, FormalSpec, FormalStatus, ProverKind, TargetIr,
};
use klx_resolve::{
    HashAlgorithm, blake3_hex, hash_prover_artifacts, load_cached_formal_hashes, ml_kem_decaps,
    ml_kem_encaps, ml_kem_keygen, resolve_plan,
};
use klx_syntax::{Span, parse_str};

fn fresh_tmp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn dsl_fn_macro_dark_pdf_and_web_paper_end_to_end() {
    let tmp = fresh_tmp_dir("klx_integ_dsl_dark_pdf");
    let klx = r#"
        fn make_title(subj, num) {
            return subj + " — Lecture " + num;
        }

        macro build_paper(target_name, subj, num) {
            paper target_name {
                title: make_title(subj, num);
                authors: ["C. Almeida"];
                journal: "ams";
                theme: "dark";
                outputs: [pdf, web-paper];
            }
        }

        build_paper("adic_notes", "Adic Spaces", 4);
    "#;

    let prog = parse_str(klx, "kollyx.klx").unwrap();
    let plan = Evaluator::new(EvalContext::default(), &tmp, "kollyx.klx")
        .eval_program(&prog)
        .unwrap();
    assert_eq!(plan.targets.len(), 1);
    if let TargetIr::Paper(p) = &plan.targets[0] {
        assert_eq!(p.name, "adic_notes");
        assert_eq!(p.title, "Adic Spaces — Lecture 4");
        assert!(p.dark_mode);
    } else {
        panic!("expected PaperTarget");
    }

    let res = resolve_plan(&plan, klx, "kollyx.klx", &tmp, true).unwrap();
    let (index, _) = analyze_plan(&plan, &tmp).unwrap();
    let artifacts = compile_all_targets(&plan, &index, &res, &tmp, None).unwrap();

    let pdf_art = artifacts.iter().find(|a| a.kind == "pdf").unwrap();
    let pdf_bytes = fs::read(&pdf_art.path).unwrap();
    let pdf_str = String::from_utf8_lossy(&pdf_bytes);
    assert!(pdf_bytes.starts_with(b"%PDF-1.4"));
    assert!(pdf_str.contains("0.067 0.082 0.118 rg"));

    let html_art = artifacts.iter().find(|a| a.kind == "web-paper").unwrap();
    let html_str = fs::read_to_string(&html_art.path).unwrap();
    assert!(html_str.contains("Adic Spaces"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn kpm_mirrors_semver_transitive_yank_and_sync_end_to_end() {
    let tmp = fresh_tmp_dir("klx_integ_kpm_mirrors");
    let reg_dir = tmp.join("primary_reg");
    let reg = KpmRegistry::LocalDir(reg_dir.clone());

    // Publish leaf@0.2.5 and mid@1.1.2 -> leaf@^0.2.0
    let leaf_dir = tmp.join("leaf");
    fs::create_dir_all(&leaf_dir).unwrap();
    let leaf_klx = r#"package core-alg { version: "0.2.5"; kind: "package"; }"#;
    fs::write(leaf_dir.join("kollyx.klx"), leaf_klx).unwrap();
    let lp = parse_str(leaf_klx, "kollyx.klx").unwrap();
    let lplan = Evaluator::new(EvalContext::default(), &leaf_dir, "kollyx.klx")
        .eval_program(&lp)
        .unwrap();
    let lres = resolve_plan(&lplan, leaf_klx, "kollyx.klx", &leaf_dir, false).unwrap();
    let (lidx, _) = analyze_plan(&lplan, &leaf_dir).unwrap();
    publish_project(
        &leaf_dir.join("kollyx.klx"),
        &lplan,
        &lidx,
        &lres,
        &leaf_dir,
        &PublishOptions {
            kind_override: None,
            registry: reg.clone(),
            mirrors: Vec::new(),
            token: None,
            signing_key: None,
            encrypt_for: Vec::new(),
            hash_alg: HashAlgorithm::Blake3,
            dry_run: false,
        },
    )
    .unwrap();

    let mid_dir = tmp.join("mid");
    fs::create_dir_all(&mid_dir).unwrap();
    let mid_klx = r#"
        package sheaf-kit { version: "1.1.2"; kind: "package"; }
        dependencies { core-alg: "^0.2.0"; }
    "#;
    fs::write(mid_dir.join("kollyx.klx"), mid_klx).unwrap();
    let mp = parse_str(mid_klx, "kollyx.klx").unwrap();
    let mplan = Evaluator::new(EvalContext::default(), &mid_dir, "kollyx.klx")
        .eval_program(&mp)
        .unwrap();
    let mres = resolve_plan(&mplan, mid_klx, "kollyx.klx", &mid_dir, false).unwrap();
    let (midx, _) = analyze_plan(&mplan, &mid_dir).unwrap();
    publish_project(
        &mid_dir.join("kollyx.klx"),
        &mplan,
        &midx,
        &mres,
        &mid_dir,
        &PublishOptions {
            kind_override: None,
            registry: reg.clone(),
            mirrors: Vec::new(),
            token: None,
            signing_key: None,
            encrypt_for: Vec::new(),
            hash_alg: HashAlgorithm::Sha256,
            dry_run: false,
        },
    )
    .unwrap();

    // Mirror sync
    let mirror_dir = tmp.join("mirror_reg");
    let sync_rep = sync_registry(&reg, &mirror_dir).unwrap();
    assert_eq!(sync_rep.synced_count, 2);

    // Search & install via failover chain (dead primary -> mirror)
    let chain = build_registry_chain(
        Some("http://127.0.0.1:1"),
        &[mirror_dir.to_string_lossy().to_string()],
        &tmp,
    );
    let (found, used) = search_registry_with_mirrors(Some("sheaf-kit"), &chain).unwrap();
    assert_eq!(found.len(), 1);
    assert!(used.contains("mirror_reg"));

    let consumer = tmp.join("consumer");
    fs::create_dir_all(&consumer).unwrap();
    let installed =
        install_packages_with_mirrors(Some("sheaf-kit@~1.1"), None, &chain, &consumer).unwrap();
    assert_eq!(installed.len(), 2);
    assert_eq!(installed[0].name, "sheaf-kit");
    assert_eq!(installed[1].name, "core-alg");

    // Yank core-alg@0.2.5. A withdrawn version is skipped by fresh resolution
    // (including as a transitive dependency). It still installs when pinned by
    // `=version` or by an existing `vellyum.lock` entry with the same digest.
    yank_package(
        "core-alg@0.2.5",
        &tmp,
        &YankOptions {
            registry: reg.clone(),
            mirrors: Vec::new(),
            reason: "Critical proof correction".to_string(),
            signing_key: None,
            token: None,
            undo: false,
        },
    )
    .unwrap();

    let fresh = tmp.join("fresh_after_yank");
    fs::create_dir_all(&fresh).unwrap();
    assert!(install_packages(Some("core-alg@0.2.5"), None, &reg, &fresh).is_err());
    assert!(install_packages(Some("sheaf-kit@~1.1"), None, &reg, &fresh).is_err());

    let pinned = install_packages(Some("core-alg@=0.2.5"), None, &reg, &fresh).unwrap();
    let pinned_core = pinned.iter().find(|r| r.name == "core-alg").unwrap();
    assert_eq!(pinned_core.version, "0.2.5");
    assert!(pinned_core.warnings.iter().any(|w| {
        !w.security
            && w.message.contains("was yanked")
            && w.message.contains("Critical proof correction")
    }));

    let locked = install_packages(Some("core-alg@0.2.5"), None, &reg, &consumer).unwrap();
    assert_eq!(
        locked
            .iter()
            .find(|r| r.name == "core-alg")
            .map(|r| r.version.as_str()),
        Some("0.2.5")
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn ml_kem_private_exam_encryption_and_access_control() {
    let tmp = fresh_tmp_dir("klx_integ_ml_kem");
    let kp = ml_kem_keygen();
    let (ct, ss1) = ml_kem_encaps(&kp.encapsulation_key).unwrap();
    let ss2 = ml_kem_decaps(&kp.decapsulation_key, &ct);
    assert_eq!(ss1, ss2);

    let (team_a, _, _) = generate_and_save_ml_kem_keypair(&tmp.join("a_keys")).unwrap();
    let (outsider, _, _) = generate_and_save_ml_kem_keypair(&tmp.join("out_keys")).unwrap();

    let reg = KpmRegistry::LocalDir(tmp.join("reg"));
    let exam_dir = tmp.join("exam_src");
    fs::create_dir_all(&exam_dir).unwrap();
    let klx = r#"package midterm-2026 { version: "1.0.0"; kind: "paper"; }"#;
    fs::write(exam_dir.join("kollyx.klx"), klx).unwrap();
    let prog = parse_str(klx, "kollyx.klx").unwrap();
    let plan = Evaluator::new(EvalContext::default(), &exam_dir, "kollyx.klx")
        .eval_program(&prog)
        .unwrap();
    let res = resolve_plan(&plan, klx, "kollyx.klx", &exam_dir, false).unwrap();
    let (idx, _) = analyze_plan(&plan, &exam_dir).unwrap();

    let pub_rep = publish_project(
        &exam_dir.join("kollyx.klx"),
        &plan,
        &idx,
        &res,
        &exam_dir,
        &PublishOptions {
            kind_override: None,
            registry: reg.clone(),
            mirrors: Vec::new(),
            token: None,
            signing_key: None,
            encrypt_for: vec![team_a.encapsulation_key],
            hash_alg: HashAlgorithm::Blake3,
            dry_run: false,
        },
    )
    .unwrap();
    assert!(pub_rep.entry.encrypted);

    let ok_dir = tmp.join("team_a_install");
    fs::create_dir_all(&ok_dir).unwrap();
    let ok_res = install_packages_with_kem(
        Some("midterm-2026@1.0.0"),
        None,
        std::slice::from_ref(&reg),
        &ok_dir,
        Some(&team_a.decapsulation_key),
    );
    assert!(ok_res.is_ok());

    let bad_dir = tmp.join("outsider_install");
    fs::create_dir_all(&bad_dir).unwrap();
    let bad_res = install_packages_with_kem(
        Some("midterm-2026@1.0.0"),
        None,
        std::slice::from_ref(&reg),
        &bad_dir,
        Some(&outsider.decapsulation_key),
    );
    assert!(bad_res.is_err());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn reproducibility_capsule_and_formal_cache_lockfile() {
    let tmp = fresh_tmp_dir("klx_integ_capsule_formal");
    let olean_dir = tmp.join(".lake").join("build").join("lib");
    fs::create_dir_all(&olean_dir).unwrap();
    let olean_path = olean_dir.join("Adic.olean");
    let olean_bytes = b"OLEAN-V4-MOCK-BINARY";
    fs::write(&olean_path, olean_bytes).unwrap();
    let expected_b3 = blake3_hex(olean_bytes);

    let mut bindings = BTreeMap::new();
    bindings.insert("thm:adic".to_string(), "Adic.compact".to_string());
    let mut rich = BTreeMap::new();
    rich.insert(
        "thm:adic".to_string(),
        FormalBinding {
            label: "thm:adic".to_string(),
            decl: "Adic.compact".to_string(),
            prover: ProverKind::Lean4,
            status: FormalStatus::Verified,
            axioms: Vec::new(),
            source_file: None,
        },
    );
    let fspec = FormalSpec {
        name: "adic_lean".to_string(),
        prover: ProverKind::Lean4,
        toolchain: "leanprover/lean4:v4.12.0".to_string(),
        repo: ".".to_string(),
        repo_span: Span::NONE,
        rev: "main".to_string(),
        bindings,
        rich_bindings: rich,
        span: Span::NONE,
    };

    let (_, b_hashes) = hash_prover_artifacts(&[olean_path], &fspec).unwrap();
    let cache_dir = tmp.join(".kollyx").join("formal_cache");
    fs::create_dir_all(&cache_dir).unwrap();
    fs::write(
        cache_dir.join("adic_lean.blake3"),
        format!("thm:adic={}\n", b_hashes["thm:adic"]),
    )
    .unwrap();
    assert_eq!(
        load_cached_formal_hashes(&tmp, "adic_lean")
            .get("thm:adic")
            .map(String::as_str),
        Some(expected_b3.as_str())
    );

    let klx = r#"
        package cap-test { version: "0.1.0"; kind: "paper"; }
        paper main { title: "Capsule Paper"; outputs: [pdf]; }
    "#;
    let klx_path = tmp.join("kollyx.klx");
    fs::write(&klx_path, klx).unwrap();
    let prog = parse_str(klx, "kollyx.klx").unwrap();
    let mut plan = Evaluator::new(EvalContext::default(), &tmp, "kollyx.klx")
        .eval_program(&prog)
        .unwrap();
    plan.formal_sets.insert("adic_lean".to_string(), fspec);

    let res = resolve_plan(&plan, klx, "kollyx.klx", &tmp, true).unwrap();
    let lock_txt = fs::read_to_string(tmp.join("kollyx.lock")).unwrap();
    assert!(lock_txt.contains(&expected_b3));

    let (idx, _) = analyze_plan(&plan, &tmp).unwrap();
    let cap = build_reproducibility_capsule(
        &klx_path,
        &plan,
        &idx,
        &res,
        &tmp,
        &CapsuleOptions::default(),
    )
    .unwrap();
    assert!(cap.archive_path.exists());
    assert!(cap.files.iter().any(|f| f.archive_path == "paper.pdf"));
    assert!(cap.files.iter().any(|f| f.archive_path == "kollyx.lock"));

    let _ = fs::remove_dir_all(&tmp);
}
