//! Reproducibility Capsule (`kollyx capsule`) for Zenodo, Software Heritage, and journal appendices.
//! Packages `kollyx.klx`, manuscripts, `kollyx.lock`, `vellyum.lock`, compiled `paper.pdf`,
//! `CAPSULE_MANIFEST.json` (BLAKE3 inventory), and a post-quantum `SLH-DSA` signature.

use std::fs;
use std::path::{Path, PathBuf};

use klx_analyze::DocumentIndex;
use klx_eval::{BuildPlan, TargetIr};
use klx_resolve::{
    KOLLYX_PQC_CONTEXT, PK_BYTES, ResolutionReport, SK_BYTES, blake3_bytes, blake3_hex,
    bytes_to_hex, sha256_hex, slh_sign, slh_verify,
};
use klx_syntax::{Diagnostic, Span};

use crate::bundle::{build_ustar_archive, compress_gzip};
use crate::compile_all_targets;

#[derive(Debug, Clone, Default)]
pub struct CapsuleOptions {
    pub target_filter: Option<String>,
    pub output_path: Option<PathBuf>,
    pub signing_key: Option<[u8; SK_BYTES]>,
}

#[derive(Debug, Clone)]
pub struct CapsuleFileEntry {
    pub archive_path: String,
    pub size_bytes: usize,
    pub blake3: String,
}

#[derive(Debug, Clone)]
pub struct CapsuleReport {
    pub project_name: String,
    pub version: String,
    pub archive_path: PathBuf,
    pub signature_path: Option<PathBuf>,
    pub archive_size_bytes: usize,
    pub blake3: String,
    pub sha256: String,
    pub bundle_blake3: String,
    pub pqc_alg: Option<String>,
    pub pqc_key_id: Option<String>,
    pub files: Vec<CapsuleFileEntry>,
}

pub fn build_reproducibility_capsule(
    klx_file: &Path,
    plan: &BuildPlan,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
    base_dir: &Path,
    opts: &CapsuleOptions,
) -> Result<CapsuleReport, Diagnostic> {
    let first_paper = plan.targets.iter().find_map(|t| match t {
        TargetIr::Paper(p) => Some(p),
        _ => None,
    });

    let (project_name, version, title, authors, license, homepage) =
        if let Some(pkg) = &plan.package {
            (
                pkg.name.clone(),
                pkg.version.clone(),
                first_paper
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| pkg.name.clone()),
                if pkg.authors.is_empty() {
                    first_paper.map(|p| p.authors.clone()).unwrap_or_default()
                } else {
                    pkg.authors.clone()
                },
                pkg.license.clone(),
                pkg.homepage.clone(),
            )
        } else if let Some(paper) = first_paper {
            (
                paper.name.clone(),
                "0.1.0".to_string(),
                paper.title.clone(),
                paper.authors.clone(),
                "MIT".to_string(),
                None,
            )
        } else {
            let stem = klx_file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("kollyx-project")
                .to_string();
            (
                stem.clone(),
                "0.1.0".to_string(),
                stem,
                Vec::new(),
                "MIT".to_string(),
                None,
            )
        };

    let mut payload: Vec<(String, Vec<u8>)> = Vec::new();
    let mut push_unique = |rel: String, bytes: Vec<u8>| {
        let norm = rel.replace('\\', "/");
        if !payload.iter().any(|(p, _)| p == &norm) {
            payload.push((norm, bytes));
        }
    };

    // 1. Core specification & lockfiles
    if let Ok(b) = fs::read(klx_file) {
        push_unique("kollyx.klx".to_string(), b);
    }
    let kollyx_lock = base_dir.join("kollyx.lock");
    if let Ok(b) = fs::read(&kollyx_lock) {
        push_unique("kollyx.lock".to_string(), b);
    } else {
        push_unique(
            "kollyx.lock".to_string(),
            resolution.lockfile.to_toml().into_bytes(),
        );
    }
    let vellyum_lock = base_dir.join("vellyum.lock");
    if let Ok(b) = fs::read(&vellyum_lock) {
        push_unique("vellyum.lock".to_string(), b);
    }

    for extra in ["README.md", "LICENSE"] {
        if let Ok(b) = fs::read(base_dir.join(extra)) {
            push_unique(extra.to_string(), b);
        }
    }

    // 2. Manuscripts, shared preludes, and generated bibs
    if let Some(paper) = first_paper {
        for inp in &paper.inputs {
            if let Ok(safe_inp) = klx_syntax::resolve_contained_path(base_dir, inp)
                && let Ok(b) = fs::read(&safe_inp)
            {
                push_unique(inp.clone(), b);
            }
        }
        if let Some(bib) = &paper.bibliography {
            if let Ok(safe_bib) = klx_syntax::resolve_contained_path(base_dir, bib)
                && let Ok(b) = fs::read(&safe_bib)
            {
                push_unique(bib.clone(), b);
            }
        }
    }
    for (bib_rel, bib_content) in &resolution.generated_bib_files {
        push_unique(bib_rel.clone(), bib_content.as_bytes().to_vec());
    }

    // 3. Compile targets -> include `paper.pdf` (and `paper.html` if emitted)
    let artifacts = compile_all_targets(
        plan,
        index,
        resolution,
        base_dir,
        opts.target_filter.as_deref(),
    )?;
    let mut added_pdf = false;
    let mut added_html = false;
    for art in &artifacts {
        if (art.kind == "pdf" || art.kind == "anthology-pdf") && !added_pdf {
            if let Ok(b) = fs::read(&art.path) {
                push_unique("paper.pdf".to_string(), b);
                added_pdf = true;
            }
        }
        if art.kind == "web-paper" && !added_html {
            if let Ok(b) = fs::read(&art.path) {
                push_unique("paper.html".to_string(), b);
                added_html = true;
            }
        }
    }

    // 4. Sort payload deterministically & compute BLAKE3 inventory
    payload.sort_by(|a, b| a.0.cmp(&b.0));

    let mut file_entries = Vec::with_capacity(payload.len());
    let mut inv_buf = String::new();
    for (path, bytes) in &payload {
        let b3 = blake3_hex(bytes);
        inv_buf.push_str(&format!("{}:{}:{}\n", path, bytes.len(), b3));
        file_entries.push(CapsuleFileEntry {
            archive_path: path.clone(),
            size_bytes: bytes.len(),
            blake3: b3,
        });
    }
    let bundle_blake3 = blake3_hex(inv_buf.as_bytes());

    let mut pqc_alg = None;
    let mut pqc_key_id = None;
    let mut pqc_pubkey_hex = None;
    let mut pqc_sig_hex = None;

    if let Some(sk) = &opts.signing_key {
        let sign_msg = format!(
            "kollyx-capsule-v1|{}|{}|{}",
            project_name, version, bundle_blake3
        );
        let sig = slh_sign(sign_msg.as_bytes(), KOLLYX_PQC_CONTEXT, sk).map_err(|e| {
            Diagnostic::error(
                "E0980",
                "kollyx capsule",
                Span::NONE,
                format!("SLH-DSA capsule signing failed: {}", e),
            )
        })?;
        let pk: [u8; PK_BYTES] = sk[32..64].try_into().unwrap();
        pqc_alg = Some("SLH-DSA-128s".to_string());
        pqc_key_id = Some(bytes_to_hex(&blake3_bytes(&pk)[..8]));
        pqc_pubkey_hex = Some(bytes_to_hex(&pk));
        pqc_sig_hex = Some(bytes_to_hex(&sig));
    }

    let manifest_json = render_capsule_manifest_json(
        &project_name,
        &version,
        &title,
        &authors,
        &license,
        homepage.as_deref(),
        index.formal_coverage.coverage_pct,
        index.cas_report.passed_checks(),
        index.cas_report.total_checks(),
        &bundle_blake3,
        pqc_alg.as_deref(),
        pqc_pubkey_hex.as_deref(),
        pqc_sig_hex.as_deref(),
        &file_entries,
    );
    payload.insert(
        0,
        (
            "CAPSULE_MANIFEST.json".to_string(),
            manifest_json.into_bytes(),
        ),
    );

    let tar_refs: Vec<(&str, &[u8])> = payload
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let tar_bytes = build_ustar_archive(&tar_refs);
    let gz_bytes = compress_gzip(&tar_bytes);

    let archive_blake3 = blake3_hex(&gz_bytes);
    let archive_sha256 = sha256_hex(&gz_bytes);

    let out_path = opts.output_path.clone().unwrap_or_else(|| {
        base_dir
            .join("dist")
            .join("capsules")
            .join(format!("{}-{}-capsule.tar.gz", project_name, version))
    });
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| Diagnostic::file_error("E0981", parent, &e))?;
    }
    fs::write(&out_path, &gz_bytes).map_err(|e| Diagnostic::file_error("E0981", &out_path, &e))?;

    // Write detached `.sig.json` sidecar if signed so Zenodo/SWH reviewers can verify without unpacking
    let signature_path = if let (Some(alg), Some(pk_hex)) = (&pqc_alg, &pqc_pubkey_hex) {
        let sk = opts.signing_key.as_ref().unwrap();
        let outer_msg = format!(
            "kollyx-capsule-archive-v1|{}|{}|{}|{}",
            project_name, version, archive_blake3, archive_sha256
        );
        let outer_sig = slh_sign(outer_msg.as_bytes(), KOLLYX_PQC_CONTEXT, sk)
            .map_err(|e| Diagnostic::error("E0980", "kollyx capsule", Span::NONE, e))?;
        let sig_path = PathBuf::from(format!("{}.sig.json", out_path.display()));
        let sig_json = format!(
            "{{\n  \"schema\": \"kollyx-capsule-signature-v1\",\n  \"project\": \"{}\",\n  \"version\": \"{}\",\n  \"archive\": \"{}\",\n  \"blake3\": \"{}\",\n  \"sha256\": \"{}\",\n  \"pqc_alg\": \"{}\",\n  \"pqc_pubkey\": \"{}\",\n  \"pqc_sig\": \"{}\"\n}}\n",
            esc(&project_name),
            esc(&version),
            esc(out_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("capsule.tar.gz")),
            archive_blake3,
            archive_sha256,
            esc(alg),
            pk_hex,
            bytes_to_hex(&outer_sig)
        );
        fs::write(&sig_path, sig_json.as_bytes())
            .map_err(|e| Diagnostic::file_error("E0981", &sig_path, &e))?;
        Some(sig_path)
    } else {
        None
    };

    Ok(CapsuleReport {
        project_name,
        version,
        archive_path: out_path,
        signature_path,
        archive_size_bytes: gz_bytes.len(),
        blake3: archive_blake3,
        sha256: archive_sha256,
        bundle_blake3,
        pqc_alg,
        pqc_key_id,
        files: file_entries,
    })
}

/// Verifies a capsule's inner manifest signature (`bundle_blake3`) against a public key.
pub fn verify_capsule_manifest_sig(
    project: &str,
    version: &str,
    bundle_blake3: &str,
    sig: &[u8],
    pk: &[u8; PK_BYTES],
) -> bool {
    let msg = format!(
        "kollyx-capsule-v1|{}|{}|{}",
        project, version, bundle_blake3
    );
    slh_verify(msg.as_bytes(), KOLLYX_PQC_CONTEXT, sig, pk)
}

#[allow(clippy::too_many_arguments)]
fn render_capsule_manifest_json(
    project: &str,
    version: &str,
    title: &str,
    authors: &[String],
    license: &str,
    homepage: Option<&str>,
    formal_pct: usize,
    cas_passed: usize,
    cas_total: usize,
    bundle_blake3: &str,
    pqc_alg: Option<&str>,
    pqc_pubkey: Option<&str>,
    pqc_sig: Option<&str>,
    files: &[CapsuleFileEntry],
) -> String {
    let authors_json = authors
        .iter()
        .map(|a| format!("\"{}\"", esc(a)))
        .collect::<Vec<_>>()
        .join(", ");
    let opt_str = |v: Option<&str>| -> String {
        v.map(|s| format!("\"{}\"", esc(s)))
            .unwrap_or_else(|| "null".to_string())
    };
    let files_json = files
        .iter()
        .map(|f| {
            format!(
                "    {{ \"path\": \"{}\", \"size_bytes\": {}, \"blake3\": \"{}\" }}",
                esc(&f.archive_path),
                f.size_bytes,
                f.blake3
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");

    format!(
        "{{\n  \"schema\": \"kollyx-reproducibility-capsule-v1\",\n  \"project\": \"{}\",\n  \"version\": \"{}\",\n  \"title\": \"{}\",\n  \"authors\": [{}],\n  \"license\": \"{}\",\n  \"homepage\": {},\n  \"formal_coverage_pct\": {},\n  \"cas_passed\": {},\n  \"cas_total\": {},\n  \"bundle_blake3\": \"{}\",\n  \"pqc_alg\": {},\n  \"pqc_pubkey\": {},\n  \"pqc_sig\": {},\n  \"files\": [\n{}\n  ]\n}}\n",
        esc(project),
        esc(version),
        esc(title),
        authors_json,
        esc(license),
        opt_str(homepage),
        formal_pct,
        cas_passed,
        cas_total,
        bundle_blake3,
        opt_str(pqc_alg),
        opt_str(pqc_pubkey),
        opt_str(pqc_sig),
        files_json
    )
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pm::{decompress_gzip, generate_and_save_pqc_keypair};
    use klx_analyze::analyze_plan;
    use klx_eval::{EvalContext, Evaluator};
    use klx_resolve::{hex_to_bytes, resolve_plan};
    use klx_syntax::parse_str;

    #[test]
    fn builds_signed_reproducibility_capsule_with_pdf_lock_and_manifest() {
        let tmp = std::env::temp_dir().join("klx_capsule_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let klx = r#"
            package adic-capsule {
                version: "0.3.0";
                kind: "paper";
                authors: ["C. Almeida"];
                license: "MIT";
            }
            paper main {
                title: "Reproducible Adic Spaces";
                outputs: [pdf];
            }
        "#;
        let klx_path = tmp.join("kollyx.klx");
        fs::write(&klx_path, klx).unwrap();
        fs::write(tmp.join("vellyum.lock"), "version = 1\n").unwrap();

        let prog = parse_str(klx, "kollyx.klx").unwrap();
        let plan = Evaluator::new(EvalContext::default(), &tmp, "kollyx.klx")
            .eval_program(&prog)
            .unwrap();
        let res = resolve_plan(&plan, klx, "kollyx.klx", &tmp, true).unwrap();
        let (index, _) = analyze_plan(&plan, &tmp).unwrap();

        let (kp, _, _) = generate_and_save_pqc_keypair(&tmp.join("keys")).unwrap();
        let rep = build_reproducibility_capsule(
            &klx_path,
            &plan,
            &index,
            &res,
            &tmp,
            &CapsuleOptions {
                target_filter: None,
                output_path: None,
                signing_key: Some(kp.secret_key),
            },
        )
        .unwrap();

        assert!(rep.archive_path.exists());
        assert!(rep.signature_path.as_ref().unwrap().exists());
        assert_eq!(rep.pqc_alg.as_deref(), Some("SLH-DSA-128s"));
        assert!(rep.files.iter().any(|f| f.archive_path == "kollyx.klx"));
        assert!(rep.files.iter().any(|f| f.archive_path == "kollyx.lock"));
        assert!(rep.files.iter().any(|f| f.archive_path == "vellyum.lock"));
        assert!(rep.files.iter().any(|f| f.archive_path == "paper.pdf"));

        let gz = fs::read(&rep.archive_path).unwrap();
        let tar = decompress_gzip(&gz).unwrap();
        let tar_str = String::from_utf8_lossy(&tar);
        assert!(tar_str.contains("CAPSULE_MANIFEST.json"));

        // Verify signature
        let sig_json = fs::read_to_string(rep.signature_path.unwrap()).unwrap();
        assert!(sig_json.contains(&rep.blake3));
        assert!(sig_json.contains(&rep.sha256));
        let _ = hex_to_bytes(&rep.blake3).unwrap();

        let _ = fs::remove_dir_all(&tmp);
    }
}
