//! Dependency manager: `vellyum.toml` manifest and non-default install sources.
//!
//! By default every dependency is downloaded from the Vellyum registry
//! (`https://api.vellyum.com/packages`). Other sources must be requested explicitly:
//!
//! * `kollyx install --git <url> [--rev <ref>]` — clone a Git repository
//! * `kollyx install --external <url|path>` — fetch a `.vlypkg` package
//!
//! The manifest (`vellyum.toml`) records every dependency together with its source:
//!
//! ```toml
//! [package]
//! name = "my-app"
//! version = "0.1.0"
//!
//! [dependencies]
//! core-math = "^0.2.0"
//! linear-algebra = { git = "https://github.com/acme/linear-algebra", rev = "v0.5.0" }
//! extra = { external = "https://example.com/extra-1.0.0.vlypkg" }
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use klx_resolve::{blake3_bytes, blake3_hex};
use klx_syntax::{Diagnostic, Span};

use crate::pm::{
    InstallOptions, InstallReport, KpmRegistry, LOCKFILE, LockedPackage, decompress_gzip,
    extract_ustar_archive, http_get_bytes, install_packages_with_options,
    parse_klx_dependencies_fallback, read_lockfile, semver_matches, unwrap_vlypkg_payload,
    update_kpm_lockfile,
};

/// File name of the dependency manifest, located at the project root.
pub const MANIFEST_FILE: &str = "vellyum.toml";

/// Where a dependency is downloaded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DependencySource {
    /// Vellyum registry (default) with a SemVer requirement (`*` = latest).
    Registry(String),
    /// Git repository (`--git`), optionally pinned to a branch, tag or commit.
    Git { url: String, rev: Option<String> },
    /// Arbitrary archive URL or local path (`--external`).
    External(String),
}

/// In-memory representation of `vellyum.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DependencyManifest {
    pub name: Option<String>,
    pub version: Option<String>,
    pub readme: Option<String>,
    pub changelog: Option<String>,
    pub dependencies: BTreeMap<String, DependencySource>,
    pub slices: BTreeMap<String, Vec<String>>,
}

fn manifest_err(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error("E0990", MANIFEST_FILE, Span::NONE, msg.into())
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => {}
        }
    }
    line
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    t.strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(t)
        .to_string()
}

fn parse_inline_table(raw: &str) -> Result<BTreeMap<String, String>, String> {
    let inner = raw
        .trim()
        .strip_prefix('{')
        .and_then(|r| r.strip_suffix('}'))
        .ok_or_else(|| format!("expected inline table `{{ ... }}`, found `{}`", raw))?;
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    for c in inner.chars() {
        match c {
            '"' => {
                in_str = !in_str;
                cur.push(c);
            }
            ',' if !in_str => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur);
    }
    let mut map = BTreeMap::new();
    for part in parts {
        let (k, v) = part
            .split_once('=')
            .ok_or_else(|| format!("expected `key = \"value\"`, found `{}`", part.trim()))?;
        map.insert(k.trim().to_string(), unquote(v));
    }
    Ok(map)
}

impl DependencyManifest {
    pub fn parse(src: &str) -> Result<Self, Diagnostic> {
        let mut manifest = Self::default();
        let mut section = String::new();
        for (idx, raw_line) in src.lines().enumerate() {
            let line = strip_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(sec) = line.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
                section = sec.trim().to_string();
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| manifest_err(format!("line {}: expected `key = value`", idx + 1)))?;
            let key = key.trim().trim_matches('"').to_string();
            let value = value.trim();
            match section.as_str() {
                "package" => match key.as_str() {
                    "name" => manifest.name = Some(unquote(value)),
                    "version" => manifest.version = Some(unquote(value)),
                    "readme" => manifest.readme = Some(unquote(value)),
                    "changelog" => manifest.changelog = Some(unquote(value)),
                    _ => {}
                },
                "dependencies" => {
                    let source = if value.starts_with('{') {
                        let table = parse_inline_table(value)
                            .map_err(|e| manifest_err(format!("line {}: {}", idx + 1, e)))?;
                        if let Some(url) = table.get("git") {
                            DependencySource::Git {
                                url: url.clone(),
                                rev: table.get("rev").cloned(),
                            }
                        } else if let Some(url) = table.get("external") {
                            DependencySource::External(url.clone())
                        } else if let Some(v) = table.get("version") {
                            DependencySource::Registry(v.clone())
                        } else {
                            return Err(manifest_err(format!(
                                "line {}: dependency `{}` needs `git`, `external` or `version`",
                                idx + 1,
                                key
                            )));
                        }
                    } else {
                        DependencySource::Registry(unquote(value))
                    };
                    manifest.dependencies.insert(key, source);
                }
                "slices" => {
                    let inner = value
                        .strip_prefix('[')
                        .and_then(|r| r.strip_suffix(']'))
                        .ok_or_else(|| {
                            manifest_err(format!(
                                "line {}: expected `[...]` list for slice `{}`",
                                idx + 1,
                                key
                            ))
                        })?;
                    let files: Vec<String> = inner
                        .split(',')
                        .map(str::trim)
                        .filter(|p| !p.is_empty())
                        .map(unquote)
                        .collect();
                    manifest.slices.insert(key, files);
                }
                _ => {}
            }
        }
        Ok(manifest)
    }

    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        if self.name.is_some()
            || self.version.is_some()
            || self.readme.is_some()
            || self.changelog.is_some()
        {
            out.push_str("[package]\n");
            if let Some(n) = &self.name {
                out.push_str(&format!("name = \"{}\"\n", n));
            }
            if let Some(v) = &self.version {
                out.push_str(&format!("version = \"{}\"\n", v));
            }
            if let Some(r) = &self.readme {
                out.push_str(&format!("readme = \"{}\"\n", r));
            }
            if let Some(c) = &self.changelog {
                out.push_str(&format!("changelog = \"{}\"\n", c));
            }
            out.push('\n');
        }
        out.push_str("[dependencies]\n");
        for (name, src) in &self.dependencies {
            let key_str = if name.contains(['@', '/']) {
                format!("\"{}\"", name)
            } else {
                name.clone()
            };
            match src {
                DependencySource::Registry(req) => {
                    out.push_str(&format!("{} = \"{}\"\n", key_str, req));
                }
                DependencySource::Git { url, rev } => match rev {
                    Some(r) => out.push_str(&format!(
                        "{} = {{ git = \"{}\", rev = \"{}\" }}\n",
                        key_str, url, r
                    )),
                    None => out.push_str(&format!("{} = {{ git = \"{}\" }}\n", key_str, url)),
                },
                DependencySource::External(url) => {
                    out.push_str(&format!("{} = {{ external = \"{}\" }}\n", key_str, url));
                }
            }
        }
        if !self.slices.is_empty() {
            out.push_str("\n[slices]\n");
            for (slice, files) in &self.slices {
                let arr = files
                    .iter()
                    .map(|f| format!("\"{}\"", f))
                    .collect::<Vec<_>>()
                    .join(", ");
                out.push_str(&format!("{} = [{}]\n", slice, arr));
            }
        }
        out
    }

    /// Loads `<base_dir>/vellyum.toml`; `Ok(None)` when the file does not exist.
    pub fn load(base_dir: &Path) -> Result<Option<Self>, Diagnostic> {
        let path = base_dir.join(MANIFEST_FILE);
        if !path.exists() {
            return Ok(None);
        }
        let src =
            fs::read_to_string(&path).map_err(|e| Diagnostic::file_error("E0991", &path, &e))?;
        Self::parse(&src).map(Some)
    }

    pub fn save(&self, base_dir: &Path) -> Result<PathBuf, Diagnostic> {
        let path = base_dir.join(MANIFEST_FILE);
        fs::write(&path, self.to_toml().as_bytes())
            .map_err(|e| Diagnostic::file_error("E0991", &path, &e))?;
        Ok(path)
    }
}

/// Records (or updates) a dependency in `<base_dir>/vellyum.toml`, creating the file if needed.
pub fn add_dependency_to_manifest(
    base_dir: &Path,
    name: &str,
    source: DependencySource,
) -> Result<PathBuf, Diagnostic> {
    let mut manifest = DependencyManifest::load(base_dir)?.unwrap_or_default();
    manifest.dependencies.insert(name.to_string(), source);
    manifest.save(base_dir)
}

fn is_safe_component(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
}

fn install_err(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error("E0992", "kollyx install", Span::NONE, msg.into())
}

/// Extracts `(name, version)` from the `package <name> { version: "..."; }` block of a `.klx` file.
pub fn parse_klx_identity(src: &str) -> (Option<String>, Option<String>) {
    let Some(idx) = src.find("package ") else {
        return (None, None);
    };
    let after = &src[idx + "package ".len()..];
    let name: String = after
        .trim_start()
        .trim_start_matches('"')
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != '{' && *c != '"')
        .collect();
    let block_end = after.find('}').unwrap_or(after.len());
    let block = &after[..block_end];
    let version = block.find("version").and_then(|v| {
        let rest = &block[v + "version".len()..];
        let q1 = rest.find('"')?;
        let tail = &rest[q1 + 1..];
        let q2 = tail.find('"')?;
        Some(tail[..q2].to_string())
    });
    ((!name.is_empty()).then_some(name), version)
}

fn remove_dir_force(dir: &Path) {
    fn clear_readonly(p: &Path) {
        if let Ok(meta) = fs::metadata(p) {
            let mut perm = meta.permissions();
            if perm.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perm.set_readonly(false);
                let _ = fs::set_permissions(p, perm);
            }
        }
        if p.is_dir()
            && let Ok(rd) = fs::read_dir(p)
        {
            for e in rd.flatten() {
                clear_readonly(&e.path());
            }
        }
    }
    clear_readonly(dir);
    let _ = fs::remove_dir_all(dir);
}

fn collect_repo_files(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() {
            if matches!(fname, ".git" | ".kollyx" | "target" | "node_modules") {
                continue;
            }
            collect_repo_files(root, &p, out);
        } else if let Ok(bytes) = fs::read(&p) {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, bytes));
        }
    }
}

fn run_git(args: &[&str], cwd: Option<&Path>) -> Result<(), String> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(c) = cwd {
        cmd.current_dir(c);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run `git` (is it installed and on PATH?): {}", e))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

struct InstallableFiles {
    name: String,
    version: String,
    kind: String,
    files: Vec<(String, Vec<u8>)>,
    dependencies: BTreeMap<String, String>,
    digest: String,
    origin: String,
}

fn write_installed(
    base_dir: &Path,
    pkg: InstallableFiles,
    requested: Option<String>,
) -> Result<InstallReport, Diagnostic> {
    if !is_safe_component(&pkg.name) || !is_safe_component(&pkg.version) {
        return Err(install_err(format!(
            "unsafe package identity `{}@{}` (only letters, digits, `-`, `_`, `.`, `+` allowed)",
            pkg.name, pkg.version
        )));
    }
    let install_dir = base_dir
        .join(".kollyx")
        .join("packages")
        .join(&pkg.name)
        .join(&pkg.version);
    fs::create_dir_all(&install_dir)
        .map_err(|e| Diagnostic::file_error("E0971", &install_dir, &e))?;

    let mut files_extracted = 0usize;
    for (rel, content) in &pkg.files {
        if crate::pm::is_dangerous_package_file(rel) {
            return Err(install_err(format!(
                "blocked potentially dangerous executable/script `{}` inside `.vlypkg` `{}`",
                rel, pkg.name
            )));
        }
        let Ok(out_p) = klx_syntax::resolve_contained_write_path(&install_dir, rel) else {
            continue;
        };
        if let Some(parent) = out_p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::write(&out_p, content).is_ok() {
            files_extracted += 1;
        }
    }

    Ok(InstallReport {
        dependencies: pkg
            .dependencies
            .iter()
            .map(|(n, r)| format!("{}@{}", n, r))
            .collect(),
        name: pkg.name,
        version: pkg.version,
        requested_req: requested,
        kind: pkg.kind,
        blake3: pkg.digest,
        pqc_verified: false,
        pqc_key_id: None,
        registry_used: pkg.origin,
        install_dir,
        files_extracted,
        warnings: Vec::new(),
    })
}

/// Installs a package from a Git repository (`kollyx install --git <url> [--rev <ref>]`).
///
/// The repository is cloned with the system `git`, `.git` is dropped, and the files are placed in
/// `.kollyx/packages/<name>/<version>/`. The package identity comes from `kollyx.klx`
/// (`package <name> { version: "..."; }`), falling back to `name_hint` / the repository name.
pub fn install_git_package(
    name_hint: Option<&str>,
    url: &str,
    rev: Option<&str>,
    base_dir: &Path,
) -> Result<InstallReport, Diagnostic> {
    if url.trim().is_empty() || url.starts_with('-') {
        return Err(install_err(format!("invalid git URL `{}`", url)));
    }
    if rev.is_some_and(|r| r.is_empty() || r.starts_with('-')) {
        return Err(install_err("invalid git revision"));
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp =
        base_dir
            .join(".kollyx")
            .join("tmp")
            .join(format!("git-{}-{}", std::process::id(), nanos));
    fs::create_dir_all(tmp.parent().unwrap_or(base_dir))
        .map_err(|e| Diagnostic::file_error("E0971", &tmp, &e))?;
    let tmp_str = tmp.to_string_lossy().to_string();

    let clone_result = match rev {
        None => run_git(&["clone", "--depth", "1", "--", url, &tmp_str], None),
        Some(r) => run_git(
            &["clone", "--depth", "1", "--branch", r, "--", url, &tmp_str],
            None,
        )
        .or_else(|_| {
            // `rev` may be a commit hash: full clone + checkout.
            remove_dir_force(&tmp);
            run_git(&["clone", "--", url, &tmp_str], None)
                .and_then(|_| run_git(&["checkout", "--detach", r], Some(&tmp)))
        }),
    };
    if let Err(e) = clone_result {
        remove_dir_force(&tmp);
        return Err(install_err(format!("`git clone {}` failed: {}", url, e))
            .with_hint("check the URL, your network access and the `--rev` value"));
    }

    let mut files = Vec::new();
    collect_repo_files(&tmp, &tmp, &mut files);
    remove_dir_force(&tmp);

    let klx_src = files
        .iter()
        .find(|(p, _)| p == "kollyx.klx")
        .map(|(_, b)| String::from_utf8_lossy(b).to_string())
        .unwrap_or_default();
    let (klx_name, klx_version) = parse_klx_identity(&klx_src);
    let repo_name = url
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("git-package")
        .trim_end_matches(".git")
        .to_string();
    let name = klx_name
        .or_else(|| name_hint.map(str::to_string))
        .unwrap_or(repo_name);
    let version = klx_version
        .or_else(|| rev.map(str::to_string))
        .unwrap_or_else(|| "git".to_string());

    let mut digest_input = Vec::new();
    for (p, b) in &files {
        digest_input.extend_from_slice(p.as_bytes());
        digest_input.extend_from_slice(b);
    }
    let dependencies = parse_klx_dependencies_fallback(&klx_src);

    let report = write_installed(
        base_dir,
        InstallableFiles {
            name,
            version,
            kind: "package".to_string(),
            files,
            dependencies,
            digest: blake3_hex(&blake3_bytes(&digest_input)),
            origin: format!(
                "git+{}{}",
                url,
                rev.map(|r| format!("#{}", r)).unwrap_or_default()
            ),
        },
        rev.map(str::to_string),
    )?;
    update_kpm_lockfile(base_dir, std::slice::from_ref(&report));
    Ok(report)
}

/// Installs a package from an arbitrary archive (`kollyx install --external <url|path>`).
///
/// Accepts only a `.vlypkg` container, from an `http(s)://` URL or a local path.
/// External archives are not covered by the Vellyum trust store, so no PQC signature is verified.
pub fn install_external_package(
    name_hint: Option<&str>,
    source: &str,
    base_dir: &Path,
) -> Result<InstallReport, Diagnostic> {
    let is_remote = source.starts_with("http://") || source.starts_with("https://");
    let raw = if is_remote {
        http_get_bytes(source)?
    } else {
        fs::read(source).map_err(|e| Diagnostic::file_error("E0993", Path::new(source), &e))?
    };

    let (payload, _) = unwrap_vlypkg_payload(&raw).map_err(|e| {
        install_err(format!(
            "invalid `.vlypkg` container in `{}`: {}",
            source, e
        ))
    })?;
    let tar = decompress_gzip(&payload).map_err(|e| {
        install_err(format!(
            "`{}` has a corrupt `.vlypkg` payload ({})",
            source, e
        ))
    })?;
    let files = extract_ustar_archive(&tar);
    if files.is_empty() {
        return Err(install_err(format!(
            "archive `{}` contains no files",
            source
        )));
    }

    let klx_src = files
        .iter()
        .find(|(p, _)| p == "kollyx.klx")
        .map(|(_, b)| String::from_utf8_lossy(b).to_string())
        .unwrap_or_default();
    let (klx_name, klx_version) = parse_klx_identity(&klx_src);

    // Fallback identity from the `<name>-<version>.vlypkg` file name.
    let stem = source
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim_end_matches(".vlypkg")
        .to_string();
    let (stem_name, stem_version) = match stem.rfind('-') {
        Some(i)
            if stem[i + 1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit()) =>
        {
            (Some(stem[..i].to_string()), Some(stem[i + 1..].to_string()))
        }
        _ => ((!stem.is_empty()).then(|| stem.clone()), None),
    };

    let name = klx_name
        .or_else(|| name_hint.map(str::to_string))
        .or(stem_name)
        .ok_or_else(|| install_err("could not determine the package name; pass it explicitly"))?;
    let version = klx_version
        .or(stem_version)
        .unwrap_or_else(|| "external".to_string());
    let dependencies = parse_klx_dependencies_fallback(&klx_src);

    let report = write_installed(
        base_dir,
        InstallableFiles {
            name,
            version,
            kind: "package".to_string(),
            files,
            dependencies,
            digest: blake3_hex(&blake3_bytes(&raw)),
            origin: format!("external:{}", source),
        },
        None,
    )?;
    update_kpm_lockfile(base_dir, std::slice::from_ref(&report));
    Ok(report)
}

fn registry_spec(name: &str, req: &str) -> String {
    let r = req.trim();
    if r.is_empty() || r == "*" {
        name.to_string()
    } else {
        format!("{}@{}", name, r)
    }
}

fn is_registry_origin(lp: &LockedPackage) -> bool {
    !lp.registry.starts_with("git+") && !lp.registry.starts_with("external:")
}

/// Turns a `name` + requirement into an install spec, pinned to the `vellyum.lock` version when
/// that version still satisfies the requirement. Under `--locked`, an unpinned dependency is an error.
fn pin_spec(
    lock: &BTreeMap<String, LockedPackage>,
    name: &str,
    req: &str,
    locked: bool,
) -> Result<String, Diagnostic> {
    match lock.get(name) {
        Some(lp) if is_registry_origin(lp) && semver_matches(&lp.version, req) => {
            Ok(format!("{}@={}", name, lp.version))
        }
        _ if locked => Err(Diagnostic::error(
            "E0994",
            "kollyx install --locked",
            Span::NONE,
            format!(
                "`{}` ({}) is not pinned in `{}` or the pinned version no longer satisfies it",
                name,
                if req.trim().is_empty() {
                    "*"
                } else {
                    req.trim()
                },
                LOCKFILE
            ),
        )
        .with_hint("run `kollyx install` without `--locked` to update the lockfile")),
        _ => Ok(registry_spec(name, req)),
    }
}

/// Installs every dependency declared in `vellyum.toml`, honouring each entry's source and
/// `vellyum.lock`.
///
/// * Registry dependencies come from Vellyum (with mirrors from `registries`) and are pinned to the
///   locked version when it still satisfies the manifest requirement.
/// * `git` / `external` entries use their explicit source.
/// * Transitive dependencies of non-registry packages are resolved from the registry.
/// * A package whose digest differs from the locked one is rejected (E0995); with
///   `opts.locked`, every dependency must already be pinned (E0994).
pub fn install_manifest_dependencies(
    manifest: &DependencyManifest,
    registries: &[KpmRegistry],
    base_dir: &Path,
    opts: &InstallOptions,
) -> Result<Vec<InstallReport>, Diagnostic> {
    let lock = read_lockfile(base_dir);
    let mut pinned = manifest.clone();
    for (name, source) in pinned.dependencies.iter_mut() {
        match source {
            DependencySource::Registry(req) => {
                let spec = pin_spec(&lock, name, req, opts.locked)?;
                if let (_, Some(pinned_req)) = crate::pm::split_pkg_name_and_req(&spec) {
                    *req = pinned_req.to_string();
                }
            }
            _ if opts.locked && !lock.contains_key(name) => {
                return Err(Diagnostic::error(
                    "E0994",
                    "kollyx install --locked",
                    Span::NONE,
                    format!("`{}` is not pinned in `{}`", name, LOCKFILE),
                )
                .with_hint("run `kollyx install` without `--locked` to update the lockfile"));
            }
            _ => {}
        }
    }

    let reports =
        install_manifest_dependencies_unchecked(&pinned, &lock, registries, base_dir, opts)?;

    for r in &reports {
        let Some(lp) = lock.get(&r.name) else {
            continue;
        };
        let moving_git = lp.registry.starts_with("git+") && !opts.locked;
        if lp.version == r.version
            && !lp.blake3.is_empty()
            && !r.blake3.is_empty()
            && lp.blake3 != r.blake3
            && !moving_git
        {
            return Err(Diagnostic::error(
                "E0995",
                "kollyx install",
                Span::NONE,
                format!(
                    "integrity mismatch for `{}@{}`: `{}` pins {}, but the downloaded content hashes to {}",
                    r.name, r.version, LOCKFILE, lp.blake3, r.blake3
                ),
            )
            .with_hint("the package changed after it was locked; verify its source, then delete its entry from the lockfile to re-lock"));
        }
    }
    Ok(reports)
}

fn install_manifest_dependencies_unchecked(
    manifest: &DependencyManifest,
    lock: &BTreeMap<String, LockedPackage>,
    registries: &[KpmRegistry],
    base_dir: &Path,
    opts: &InstallOptions,
) -> Result<Vec<InstallReport>, Diagnostic> {
    let mut reports: Vec<InstallReport> = Vec::new();
    let mut done: BTreeSet<String> = BTreeSet::new();

    for (name, source) in &manifest.dependencies {
        let mut transitive: Vec<String> = Vec::new();
        match source {
            DependencySource::Registry(req) => {
                let spec = registry_spec(name, req);
                let rs =
                    install_packages_with_options(Some(&spec), None, registries, base_dir, opts)?;
                for r in rs {
                    done.insert(r.name.clone());
                    reports.push(r);
                }
                continue;
            }
            DependencySource::Git { url, rev } => {
                let r = install_git_package(Some(name), url, rev.as_deref(), base_dir)?;
                transitive.extend(r.dependencies.clone());
                done.insert(r.name.clone());
                reports.push(r);
            }
            DependencySource::External(src) => {
                let r = install_external_package(Some(name), src, base_dir)?;
                transitive.extend(r.dependencies.clone());
                done.insert(r.name.clone());
                reports.push(r);
            }
        }
        for dep_spec in transitive {
            let (dep_name_only, dep_req_opt) = crate::pm::split_pkg_name_and_req(&dep_spec);
            let dep_name = dep_name_only.to_string();
            if dep_name.is_empty()
                || done.contains(&dep_name)
                || manifest.dependencies.contains_key(&dep_name)
            {
                continue;
            }
            let dep_req = dep_req_opt.unwrap_or("*");
            let dep_install_spec = pin_spec(lock, dep_name_only, dep_req, opts.locked)?;
            let rs = install_packages_with_options(
                Some(&dep_install_spec),
                None,
                registries,
                base_dir,
                opts,
            )?;
            for r in rs {
                done.insert(r.name.clone());
                reports.push(r);
            }
        }
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_round_trips_all_source_kinds() {
        let src = r#"
# my project
[package]
name = "my-app"
version = "0.1.0"

[dependencies]
core-math = "^0.2.0"
lin-alg = { git = "https://github.com/acme/lin-alg", rev = "v0.5.0" }
extra = { external = "https://example.com/extra-1.0.0.vlypkg" }
pinned = { version = ">=1.0.0, <2.0.0" } # comment
"#;
        let m = DependencyManifest::parse(src).unwrap();
        assert_eq!(m.name.as_deref(), Some("my-app"));
        assert_eq!(
            m.dependencies["core-math"],
            DependencySource::Registry("^0.2.0".into())
        );
        assert_eq!(
            m.dependencies["lin-alg"],
            DependencySource::Git {
                url: "https://github.com/acme/lin-alg".into(),
                rev: Some("v0.5.0".into())
            }
        );
        assert_eq!(
            m.dependencies["extra"],
            DependencySource::External("https://example.com/extra-1.0.0.vlypkg".into())
        );
        assert_eq!(
            m.dependencies["pinned"],
            DependencySource::Registry(">=1.0.0, <2.0.0".into())
        );
        let again = DependencyManifest::parse(&m.to_toml()).unwrap();
        assert_eq!(m, again);
    }

    #[test]
    fn manifest_rejects_dependency_without_source() {
        assert!(DependencyManifest::parse("[dependencies]\nx = { foo = \"bar\" }\n").is_err());
    }

    #[test]
    fn parses_klx_identity() {
        let (n, v) =
            parse_klx_identity("package cli-alg { version: \"0.1.0\"; kind: \"package\"; }");
        assert_eq!(n.as_deref(), Some("cli-alg"));
        assert_eq!(v.as_deref(), Some("0.1.0"));
    }

    #[test]
    fn rejects_unsafe_git_arguments() {
        let tmp = std::env::temp_dir().join("klx_depman_unsafe");
        assert!(install_git_package(None, "--upload-pack=evil", None, &tmp).is_err());
        assert!(install_git_package(None, "https://x/y.git", Some("--evil"), &tmp).is_err());
    }

    #[test]
    fn slices_round_trip_in_vellyum_toml() {
        let mut m = DependencyManifest {
            name: Some("stdlib".to_string()),
            version: Some("0.1.0".to_string()),
            ..DependencyManifest::default()
        };
        m.slices.insert(
            "logic".to_string(),
            vec!["eq.kxp".to_string(), "logic.kxp".to_string()],
        );
        let toml = m.to_toml();
        assert!(
            toml.contains("[slices]\nlogic = [\"eq.kxp\", \"logic.kxp\"]"),
            "{toml}"
        );
        let parsed = DependencyManifest::parse(&toml).unwrap();
        assert_eq!(parsed.slices, m.slices);
    }

    #[test]
    fn package_readme_and_changelog_round_trip_in_vellyum_toml() {
        let raw = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nreadme = \"docs/README.md\"\nchangelog = \"CHANGELOG.md\"\n\n[dependencies]\n";
        let parsed = DependencyManifest::parse(raw).unwrap();
        assert_eq!(parsed.readme.as_deref(), Some("docs/README.md"));
        assert_eq!(parsed.changelog.as_deref(), Some("CHANGELOG.md"));
        let reserialized = parsed.to_toml();
        assert!(reserialized.contains("readme = \"docs/README.md\""));
        assert!(reserialized.contains("changelog = \"CHANGELOG.md\""));
        assert_eq!(DependencyManifest::parse(&reserialized).unwrap(), parsed);
    }

    #[test]
    fn scoped_dependency_round_trips_in_vellyum_toml() {
        let raw = "[dependencies]\n\"@scope/package\" = \"1.0.0\"\n";
        let parsed = DependencyManifest::parse(raw).unwrap();
        assert_eq!(
            parsed.dependencies.get("@scope/package"),
            Some(&DependencySource::Registry("1.0.0".to_string()))
        );
        let toml = parsed.to_toml();
        assert!(toml.contains("\"@scope/package\" = \"1.0.0\""), "{toml}");
        assert_eq!(DependencyManifest::parse(&toml).unwrap(), parsed);
    }
}
