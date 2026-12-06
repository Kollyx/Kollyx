//! Real `@formal` prover execution (`lake build` for Lean 4, `coqc` for Coq/Rocq)
//! and cryptographic BLAKE3 hashing of compiled `.olean` / `.vo` artifacts for `kollyx.lock`.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use klx_eval::{BuildPlan, FormalSpec, ProverKind};
use klx_syntax::Diagnostic;

use crate::blake3::blake3_hex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProverRunStatus {
    NativeVerified,
    Verified {
        command: String,
        artifact_count: usize,
        combined_blake3: String,
    },
    ArtifactsCached {
        artifact_count: usize,
        combined_blake3: String,
    },
    Skipped(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormalProverResult {
    pub formal_name: String,
    pub prover: ProverKind,
    pub work_dir: PathBuf,
    pub status: ProverRunStatus,
    pub binding_hashes: BTreeMap<String, String>,
}

/// Report native proofs already checked during evaluation, and run local external provers.
/// Digests of external artifacts are cached for `kollyx.lock`.
pub fn verify_formal_provers(
    plan: &BuildPlan,
    base_dir: &Path,
) -> Result<Vec<FormalProverResult>, Diagnostic> {
    let mut results = Vec::new();

    for (name, fspec) in &plan.formal_sets {
        let res = match fspec.prover {
            ProverKind::Kollyx => FormalProverResult {
                formal_name: name.clone(),
                prover: fspec.prover,
                work_dir: base_dir.to_path_buf(),
                status: ProverRunStatus::NativeVerified,
                binding_hashes: native_binding_hashes(plan, fspec, base_dir),
            },
            ProverKind::Lean4 => verify_lean4_set(name, fspec, base_dir)?,
            ProverKind::CoqRocq => verify_coq_set(name, fspec, base_dir)?,
            ProverKind::IsabelleHol => FormalProverResult {
                formal_name: name.to_string(),
                prover: fspec.prover,
                work_dir: base_dir.to_path_buf(),
                status: ProverRunStatus::Skipped(
                    "Isabelle/HOL CLI execution not configured locally".to_string(),
                ),
                binding_hashes: BTreeMap::new(),
            },
        };

        if fspec.prover != ProverKind::Kollyx && !res.binding_hashes.is_empty() {
            save_formal_cache(base_dir, name, &res.binding_hashes);
        }
        results.push(res);
    }

    Ok(results)
}

pub(crate) fn native_binding_hashes(
    plan: &BuildPlan,
    fspec: &FormalSpec,
    base_dir: &Path,
) -> BTreeMap<String, String> {
    let mut hashes_by_root = BTreeMap::new();
    let mut hashes = BTreeMap::new();
    for binding in fspec
        .rich_bindings
        .values()
        .filter(|binding| binding.prover == ProverKind::Kollyx)
    {
        let Some(file) = &binding.source_file else {
            continue;
        };
        let Some(proof) = plan.native_proofs.get(&base_dir.join(file)) else {
            continue;
        };
        let hash = hashes_by_root.entry(file).or_insert_with(|| {
            let mut input = b"kollyx:kxp:sources:v1\0".to_vec();
            // Hash what was checked, including dependencies, independent of checkout location.
            for source in &proof.sources {
                input.extend_from_slice(blake3_hex(source.text.as_bytes()).as_bytes());
            }
            blake3_hex(&input)
        });
        hashes.insert(binding.label.clone(), hash.clone());
    }
    hashes
}

fn find_lean_project_dir(fspec: &FormalSpec, base_dir: &Path) -> Option<PathBuf> {
    let candidates = [
        base_dir.to_path_buf(),
        base_dir.join(&fspec.repo),
        base_dir.join("formal"),
        base_dir.join("lean"),
    ];
    for c in candidates {
        if c.join("lakefile.lean").exists() || c.join("lakefile.toml").exists() {
            return Some(c);
        }
    }
    None
}

fn find_coq_project_dir(fspec: &FormalSpec, base_dir: &Path) -> Option<PathBuf> {
    let candidates = [
        base_dir.to_path_buf(),
        base_dir.join(&fspec.repo),
        base_dir.join("formal"),
        base_dir.join("coq"),
    ];
    for c in candidates {
        if c.join("_CoqProject").exists() || !collect_files_with_ext(&c, "v").is_empty() {
            return Some(c);
        }
    }
    None
}

fn verify_lean4_set(
    name: &str,
    fspec: &FormalSpec,
    base_dir: &Path,
) -> Result<FormalProverResult, Diagnostic> {
    let Some(work_dir) = find_lean_project_dir(fspec, base_dir) else {
        return Ok(FormalProverResult {
            formal_name: name.to_string(),
            prover: ProverKind::Lean4,
            work_dir: base_dir.to_path_buf(),
            status: ProverRunStatus::Skipped(
                "no local `lakefile.lean` / `lakefile.toml` found".to_string(),
            ),
            binding_hashes: BTreeMap::new(),
        });
    };

    let mut ran_lake = false;
    match Command::new("lake")
        .arg("build")
        .current_dir(&work_dir)
        .output()
    {
        Ok(out) => {
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let stdout = String::from_utf8_lossy(&out.stdout);
                return Err(Diagnostic::error(
                    "E0340",
                    "kollyx check",
                    fspec.span,
                    format!(
                        "`lake build` failed for `@formal {}` in `{}`:\n{}{}",
                        name,
                        work_dir.display(),
                        stdout,
                        stderr
                    ),
                ));
            }
            ran_lake = true;
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            // Fall through: check if pre-built `.olean` files already exist in `.lake/build`
        }
        Err(e) => {
            return Err(Diagnostic::error(
                "E0340",
                "kollyx check",
                fspec.span,
                format!("failed to execute `lake build`: {}", e),
            ));
        }
    }

    let olean_root = work_dir.join(".lake").join("build");
    let olean_files = collect_files_with_ext(&olean_root, "olean");
    if olean_files.is_empty() {
        let reason = if ran_lake {
            "no `.olean` artifacts emitted under `.lake/build`".to_string()
        } else {
            "`lake` binary not found in PATH and no pre-built `.olean` artifacts exist".to_string()
        };
        return Ok(FormalProverResult {
            formal_name: name.to_string(),
            prover: ProverKind::Lean4,
            work_dir,
            status: ProverRunStatus::Skipped(reason),
            binding_hashes: BTreeMap::new(),
        });
    }

    let (combined_blake3, binding_hashes) = hash_prover_artifacts(&olean_files, fspec)?;
    let status = if ran_lake {
        ProverRunStatus::Verified {
            command: "lake build".to_string(),
            artifact_count: olean_files.len(),
            combined_blake3,
        }
    } else {
        ProverRunStatus::ArtifactsCached {
            artifact_count: olean_files.len(),
            combined_blake3,
        }
    };

    Ok(FormalProverResult {
        formal_name: name.to_string(),
        prover: ProverKind::Lean4,
        work_dir,
        status,
        binding_hashes,
    })
}

fn verify_coq_set(
    name: &str,
    fspec: &FormalSpec,
    base_dir: &Path,
) -> Result<FormalProverResult, Diagnostic> {
    let Some(work_dir) = find_coq_project_dir(fspec, base_dir) else {
        return Ok(FormalProverResult {
            formal_name: name.to_string(),
            prover: ProverKind::CoqRocq,
            work_dir: base_dir.to_path_buf(),
            status: ProverRunStatus::Skipped("no local Coq `.v` files found".to_string()),
            binding_hashes: BTreeMap::new(),
        });
    };

    let v_files = collect_files_with_ext(&work_dir, "v");
    let mut ran_coqc = false;
    for vf in &v_files {
        match Command::new("coqc").arg(vf).current_dir(&work_dir).output() {
            Ok(out) => {
                if !out.status.success() {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    return Err(Diagnostic::error(
                        "E0341",
                        "kollyx check",
                        fspec.span,
                        format!("`coqc {}` failed:\n{}", vf.display(), stderr),
                    ));
                }
                ran_coqc = true;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => break,
            Err(e) => {
                return Err(Diagnostic::error(
                    "E0341",
                    "kollyx check",
                    fspec.span,
                    format!("failed to execute `coqc`: {}", e),
                ));
            }
        }
    }

    let vo_files = collect_files_with_ext(&work_dir, "vo");
    if vo_files.is_empty() {
        let reason = if ran_coqc {
            "no `.vo` artifacts emitted by `coqc`".to_string()
        } else {
            "`coqc` binary not found in PATH and no pre-built `.vo` artifacts exist".to_string()
        };
        return Ok(FormalProverResult {
            formal_name: name.to_string(),
            prover: ProverKind::CoqRocq,
            work_dir,
            status: ProverRunStatus::Skipped(reason),
            binding_hashes: BTreeMap::new(),
        });
    }

    let (combined_blake3, binding_hashes) = hash_prover_artifacts(&vo_files, fspec)?;
    let status = if ran_coqc {
        ProverRunStatus::Verified {
            command: "coqc".to_string(),
            artifact_count: vo_files.len(),
            combined_blake3,
        }
    } else {
        ProverRunStatus::ArtifactsCached {
            artifact_count: vo_files.len(),
            combined_blake3,
        }
    };

    Ok(FormalProverResult {
        formal_name: name.to_string(),
        prover: ProverKind::CoqRocq,
        work_dir,
        status,
        binding_hashes,
    })
}

pub fn hash_prover_artifacts(
    artifact_paths: &[PathBuf],
    fspec: &FormalSpec,
) -> Result<(String, BTreeMap<String, String>), Diagnostic> {
    let mut per_file: Vec<(String, String)> = Vec::new();
    let mut combined_buf = Vec::new();

    for path in artifact_paths {
        let bytes = fs::read(path).map_err(|e| Diagnostic::file_error("E0342", path, &e))?;
        let digest = blake3_hex(&bytes);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        combined_buf.extend_from_slice(stem.as_bytes());
        combined_buf.push(b':');
        combined_buf.extend_from_slice(digest.as_bytes());
        combined_buf.push(b'\n');
        per_file.push((stem, digest));
    }

    let combined = blake3_hex(&combined_buf);
    let mut binding_hashes = BTreeMap::new();
    for (label, decl) in &fspec.bindings {
        let decl_root = decl.split('.').next().unwrap_or(decl).to_ascii_lowercase();
        let matched = per_file
            .iter()
            .find(|(stem, _)| *stem == decl_root || decl.to_ascii_lowercase().contains(stem))
            .map(|(_, h)| h.clone())
            .unwrap_or_else(|| combined.clone());
        binding_hashes.insert(label.clone(), matched);
    }

    Ok((combined, binding_hashes))
}

fn collect_files_with_ext(root: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !root.exists() {
        return out;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|e| e == ext) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

fn save_formal_cache(base_dir: &Path, formal_name: &str, hashes: &BTreeMap<String, String>) {
    let cache_dir = base_dir.join(".kollyx").join("formal_cache");
    if fs::create_dir_all(&cache_dir).is_err() {
        return;
    }
    let mut body = String::new();
    for (label, hash) in hashes {
        body.push_str(&format!("{}={}\n", label, hash));
    }
    let _ = fs::write(
        cache_dir.join(format!("{}.blake3", formal_name)),
        body.as_bytes(),
    );
}

pub fn load_cached_formal_hashes(base_dir: &Path, formal_name: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let path = base_dir
        .join(".kollyx")
        .join("formal_cache")
        .join(format!("{}.blake3", formal_name));
    let Ok(raw) = fs::read_to_string(path) else {
        return map;
    };
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let hash = v.trim();
            if hash.len() == 64 {
                map.insert(k.trim().to_string(), hash.to_string());
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use klx_eval::FormalBinding;
    use klx_syntax::Span;

    #[test]
    fn hashes_real_olean_artifacts_and_populates_formal_cache() {
        let tmp = std::env::temp_dir().join("klx_formal_olean_test");
        let _ = fs::remove_dir_all(&tmp);
        let olean_dir = tmp.join(".lake").join("build").join("lib");
        fs::create_dir_all(&olean_dir).unwrap();
        fs::write(tmp.join("lakefile.lean"), "-- dummy lakefile\n").unwrap();

        let olean_bytes = b"LEAN4-OLEAN-BINARY-PAYLOAD-TEST";
        let olean_path = olean_dir.join("Perfectoid.olean");
        fs::write(&olean_path, olean_bytes).unwrap();
        let expected_hash = blake3_hex(olean_bytes);

        let mut bindings = BTreeMap::new();
        bindings.insert(
            "thm:main".to_string(),
            "Perfectoid.fundamental_theorem".to_string(),
        );
        let mut rich_bindings = BTreeMap::new();
        rich_bindings.insert(
            "thm:main".to_string(),
            FormalBinding {
                label: "thm:main".to_string(),
                decl: "Perfectoid.fundamental_theorem".to_string(),
                prover: ProverKind::Lean4,
                status: klx_eval::FormalStatus::Verified,
                axioms: Vec::new(),
                source_file: None,
            },
        );

        let mut formal_sets = BTreeMap::new();
        formal_sets.insert(
            "perfectoid_lean".to_string(),
            FormalSpec {
                name: "perfectoid_lean".to_string(),
                prover: ProverKind::Lean4,
                toolchain: "leanprover/lean4:v4.12.0".to_string(),
                repo: ".".to_string(),
                repo_span: Span::NONE,
                rev: "main".to_string(),
                bindings,
                rich_bindings,
                span: Span::NONE,
            },
        );

        let (combined, binding_hashes) =
            hash_prover_artifacts(&[olean_path], &formal_sets["perfectoid_lean"]).unwrap();
        assert_eq!(combined.len(), 64);
        assert_eq!(
            binding_hashes.get("thm:main").map(String::as_str),
            Some(expected_hash.as_str())
        );

        save_formal_cache(&tmp, "perfectoid_lean", &binding_hashes);
        let cached = load_cached_formal_hashes(&tmp, "perfectoid_lean");
        assert_eq!(
            cached.get("thm:main").map(String::as_str),
            Some(expected_hash.as_str())
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
