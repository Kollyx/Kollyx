#![allow(clippy::result_large_err)]

mod diff;
mod login;
mod lsp;
mod unit_tests;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use klx_analyze::{
    LINT_RULES, analyze_plan, apply_lint_fixes, check_latex_syntax, explain_lint_rule,
    filter_allowed_diagnostics, format_standalone_file, run_linter, run_project_formatter,
};
use klx_backend::{
    AuditSeverity, BundleOptions, CapsuleOptions, DependencyManifest, DependencySource,
    DoctestOutcome, InitOptions, InstallOptions, KpmRegistry, MANIFEST_FILE, PublishOptions,
    WatchConfig, YankOptions, add_dependency_to_manifest, audit_lockfile, build_registry_chain,
    build_reproducibility_capsule, bundle_project, check_outdated_packages, compile_all_targets,
    default_local_registry, default_pqc_key_dir, default_trust_store_path,
    generate_and_save_ml_kem_keypair, generate_and_save_pqc_keypair,
    generate_package_docs_markdown, inspect_package_info, install_external_package,
    install_git_package, install_manifest_dependencies, install_packages_with_options,
    load_ml_kem_public_key, load_ml_kem_secret_key, load_pqc_secret_key, load_trust_store,
    parse_journal_checked, parse_template_checked, pin_trusted_key, publish_project,
    remove_trusted_key, render_project_docs_markdown, run_doctests, run_watch_loop,
    scaffold_project, search_registry_with_mirrors, serve_kpm_registry, split_pkg_name_and_req,
    sync_registry, update_packages, yank_package,
};
use klx_eval::{
    ComputeIsolation, EvalContext, Evaluator, FileAccessPolicy, PackageKind, SecurityProfile,
};
use klx_pdf::{LayoutPreset, TypesetConfig, render_latex_to_pdf};
use klx_resolve::{
    HashAlgorithm, ProverRunStatus, check_urls_online, collect_plan_urls, describe_lockfile_drift,
    fetch_citation_metadata, insert_source_into_klx, resolve_plan, verify_formal_provers,
};
use klx_syntax::{Diagnostic, Severity, Span, parse_str, suggest_closest};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Build,
    Init,
    Doc,
    Bundle,
    Capsule,
    Publish,
    Install,
    Outdated,
    Update,
    Audit,
    Info,
    Search,
    Yank,
    Registry,
    Keygen,
    Trust,
    Cite,
    Watch,
    Fmt,
    Check,
    Test,
    UnitTest,
    Syntax,
    Lint,
    Urls,
    Graph,
    Lock,
    DataLock,
    Diff,
    Doctor,
    Pdf,
    Prove,
    Lsp,
    Login,
    Logout,
    Help,
}

#[derive(Debug, Clone)]
struct CliArgs {
    command: Command,
    file: PathBuf,
    output: Option<PathBuf>,
    explicit_file: bool,
    init_template: Option<String>,
    init_dir: Option<PathBuf>,
    diff_base: Option<String>,
    journal: Option<String>,
    title: Option<String>,
    author: Option<String>,
    force: bool,
    arxiv: bool,
    serve: bool,
    port: u16,
    once: bool,
    check_fmt: bool,
    anonymize: bool,
    dark: bool,
    registry: Option<String>,
    mirrors: Vec<String>,
    sync_from: Option<String>,
    pkg_spec: Option<String>,
    update_targets: Vec<String>,
    git: Option<String>,
    rev: Option<String>,
    external: Option<String>,
    no_save: bool,
    no_test: bool,
    pkg_kind: Option<String>,
    cite_as: Option<String>,
    cite_bib: Option<String>,
    yank_reason: Option<String>,
    undo: bool,
    token: Option<String>,
    signing_key: Option<PathBuf>,
    kem_key: Option<PathBuf>,
    encrypt_for: Vec<PathBuf>,
    private_pkg: bool,
    require_pqc: bool,
    no_tofu: bool,
    disable_compute: bool,
    security_profile: SecurityProfile,
    compute_isolation: Option<ComputeIsolation>,
    compute_allow_env: Vec<String>,
    compute_timeout_ms: Option<u64>,
    compute_max_output_bytes: Option<usize>,
    max_recursion_depth: Option<usize>,
    max_range_len: Option<i128>,
    max_eval_steps: Option<usize>,
    eval_timeout_ms: Option<u64>,
    file_access: Option<FileAccessPolicy>,
    allowed_read_paths: Vec<String>,
    max_file_bytes: Option<usize>,
    formal_report: Option<PathBuf>,
    unit_paths: Vec<PathBuf>,
    unit_filter: Option<String>,
    trust_store: Option<PathBuf>,
    trust_pubkey: Option<String>,
    trust_list: bool,
    trust_remove: bool,
    hash_alg: HashAlgorithm,
    dry_run: bool,
    solutions: bool,
    /// `prove --no-cache`: check the standard library from source.
    no_cache: bool,
    locked: bool,
    reproducible: bool,
    build_epoch: Option<i64>,
    update_hashes: bool,
    online: bool,
    fix: bool,
    strict: bool,
    watch_test: bool,
    output_format: String,
    list_rules: bool,
    explain_code: Option<String>,
    allowed_lints: BTreeSet<String>,
    target: Option<String>,
    only: Vec<String>,
    graph_format: String,
    /// `-D name=value` / `--define name=value` overrides for `let` constants.
    defines: BTreeMap<String, String>,
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            command: Command::Build,
            file: PathBuf::from("kollyx.klx"),
            output: None,
            explicit_file: false,
            init_template: None,
            init_dir: None,
            diff_base: None,
            journal: None,
            title: None,
            author: None,
            force: false,
            arxiv: false,
            serve: false,
            port: 4000,
            once: false,
            check_fmt: false,
            anonymize: false,
            dark: false,
            registry: None,
            mirrors: Vec::new(),
            sync_from: None,
            pkg_spec: None,
            update_targets: Vec::new(),
            git: None,
            rev: None,
            external: None,
            no_save: false,
            no_test: false,
            pkg_kind: None,
            cite_as: None,
            cite_bib: None,
            yank_reason: None,
            undo: false,
            token: None,
            signing_key: None,
            kem_key: None,
            encrypt_for: Vec::new(),
            private_pkg: false,
            require_pqc: false,
            no_tofu: false,
            disable_compute: false,
            security_profile: SecurityProfile::Standard,
            compute_isolation: None,
            compute_allow_env: Vec::new(),
            compute_timeout_ms: None,
            compute_max_output_bytes: None,
            max_recursion_depth: None,
            max_range_len: None,
            max_eval_steps: None,
            eval_timeout_ms: None,
            file_access: None,
            allowed_read_paths: Vec::new(),
            max_file_bytes: None,
            formal_report: None,
            unit_paths: Vec::new(),
            unit_filter: None,
            trust_store: None,
            trust_pubkey: None,
            trust_list: false,
            trust_remove: false,
            hash_alg: HashAlgorithm::Blake3,
            dry_run: false,
            solutions: false,
            no_cache: false,
            locked: false,
            reproducible: false,
            build_epoch: None,
            update_hashes: false,
            online: true,
            fix: false,
            strict: false,
            watch_test: false,
            output_format: "text".to_string(),
            list_rules: false,
            explain_code: None,
            allowed_lints: BTreeSet::new(),
            target: None,
            only: Vec::new(),
            graph_format: "mermaid".to_string(),
            defines: BTreeMap::new(),
        }
    }
}

fn parse_cli_args() -> Result<CliArgs, Diagnostic> {
    let mut args = env::args().skip(1);
    let mut cfg = CliArgs::default();

    if let Some(first) = args.next() {
        match first.as_str() {
            "build" => cfg.command = Command::Build,
            "doc" | "docs" => {
                cfg.command = Command::Doc;
                cfg.online = false;
            }
            "init" | "new" => {
                cfg.command = Command::Init;
                cfg.online = false;
            }
            "bundle" => {
                cfg.command = Command::Bundle;
                cfg.arxiv = true;
                cfg.online = false;
            }
            "capsule" => {
                cfg.command = Command::Capsule;
                cfg.online = false;
            }
            "publish" => {
                cfg.command = Command::Publish;
                cfg.online = false;
            }
            "install" | "add" => {
                cfg.command = Command::Install;
                cfg.online = false;
            }
            "outdated" => {
                cfg.command = Command::Outdated;
                cfg.online = false;
            }
            "update" => {
                cfg.command = Command::Update;
                cfg.online = false;
            }
            "audit" => {
                cfg.command = Command::Audit;
                cfg.online = false;
            }
            "info" => {
                cfg.command = Command::Info;
                cfg.online = false;
                if let Some(spec) = args.next() {
                    if spec.starts_with('-') {
                        apply_flag(&mut cfg, &spec, &mut args)?;
                    } else {
                        cfg.pkg_spec = Some(spec);
                    }
                }
            }
            "search" => {
                cfg.command = Command::Search;
                cfg.online = false;
                if let Some(q) = args.next() {
                    if q.starts_with('-') {
                        apply_flag(&mut cfg, &q, &mut args)?;
                    } else {
                        cfg.pkg_spec = Some(q);
                    }
                }
            }
            "yank" => {
                cfg.command = Command::Yank;
                cfg.online = false;
                if let Some(spec) = args.next() {
                    if spec.starts_with('-') {
                        apply_flag(&mut cfg, &spec, &mut args)?;
                    } else {
                        cfg.pkg_spec = Some(spec);
                    }
                }
            }
            "registry" => {
                cfg.command = Command::Registry;
                cfg.port = 4100;
                cfg.online = false;
            }
            "watch" | "serve" => {
                cfg.command = Command::Watch;
                if first == "serve" {
                    cfg.serve = true;
                }
                cfg.online = false;
            }
            "fmt" | "format" => {
                cfg.command = Command::Fmt;
                cfg.online = false;
            }
            "check" => cfg.command = Command::Check,
            "test" => {
                cfg.command = Command::Test;
                cfg.online = false;
            }
            "unit-test" | "unit" => {
                cfg.command = Command::UnitTest;
                cfg.online = false;
                while let Some(arg) = args.next() {
                    if arg.starts_with('-') {
                        apply_flag(&mut cfg, &arg, &mut args)?;
                    } else {
                        cfg.unit_paths.push(PathBuf::from(arg));
                    }
                }
            }
            "syntax" => {
                cfg.command = Command::Syntax;
                cfg.online = false;
            }
            "lint" => {
                cfg.command = Command::Lint;
                cfg.online = false;
            }
            "urls" | "ping" => {
                cfg.command = Command::Urls;
                cfg.online = true;
            }
            "keygen" => {
                cfg.command = Command::Keygen;
                cfg.online = false;
            }
            "trust" => {
                cfg.command = Command::Trust;
                cfg.online = false;
                while let Some(arg) = args.next() {
                    if arg.starts_with('-') {
                        apply_flag(&mut cfg, &arg, &mut args)?;
                    } else if cfg.pkg_spec.is_none() {
                        cfg.pkg_spec = Some(arg);
                    } else if cfg.trust_pubkey.is_none() {
                        cfg.trust_pubkey = Some(arg);
                    }
                }
            }
            "cite" => {
                cfg.command = Command::Cite;
                if let Some(id) = args.next() {
                    if id.starts_with('-') {
                        apply_flag(&mut cfg, &id, &mut args)?;
                    } else {
                        cfg.pkg_spec = Some(id);
                    }
                }
            }
            "graph" => cfg.command = Command::Graph,
            "lock" => cfg.command = Command::Lock,
            "data" => match args.next().as_deref() {
                Some("lock") => cfg.command = Command::DataLock,
                other => {
                    return Err(Diagnostic::error(
                        "E0010",
                        "cli",
                        Span::NONE,
                        format!(
                            "unknown `data` subcommand `{}` (expected `kollyx data lock`)",
                            other.unwrap_or("")
                        ),
                    ));
                }
            },
            "doctor" => {
                cfg.command = Command::Doctor;
                cfg.online = false;
            }
            "diff" => {
                cfg.command = Command::Diff;
                cfg.online = false;
            }
            "pdf" => cfg.command = Command::Pdf,
            "prove" => {
                cfg.command = Command::Prove;
                cfg.online = false;
            }
            "lsp" => {
                cfg.command = Command::Lsp;
                cfg.online = false;
            }
            "login" => {
                cfg.command = Command::Login;
                cfg.online = false;
            }
            "logout" => {
                cfg.command = Command::Logout;
                cfg.online = false;
            }
            "help" | "--help" | "-h" => {
                cfg.command = Command::Help;
                return Ok(cfg);
            }
            flag if flag.starts_with('-') => {
                apply_flag(&mut cfg, flag, &mut args)?;
            }
            path if path.ends_with(".klx") => {
                cfg.file = PathBuf::from(path);
                cfg.explicit_file = true;
            }
            path if path.ends_with(".kxp") => {
                cfg.command = Command::Prove;
                cfg.file = PathBuf::from(path);
                cfg.explicit_file = true;
            }
            path if path.ends_with(".tex") => {
                cfg.command = Command::Pdf;
                cfg.file = PathBuf::from(path);
                cfg.explicit_file = true;
            }
            unknown_cmd => {
                let cmds = [
                    "build", "init", "doc", "diff", "bundle", "capsule", "publish", "install",
                    "outdated", "update", "audit", "info", "search", "yank", "registry", "keygen",
                    "trust", "cite", "watch", "fmt", "check", "syntax", "lint", "urls", "graph",
                    "lock", "pdf", "prove", "login", "logout", "help",
                ];
                let mut diag = Diagnostic::error(
                    "E0010",
                    "cli",
                    Span::NONE,
                    format!("unknown subcommand `{}`", unknown_cmd),
                );
                if let Some(closest) = suggest_closest(unknown_cmd, cmds) {
                    diag = diag.with_hint(format!("did you mean `kollyx {}`?", closest));
                } else {
                    diag = diag.with_hint("available subcommands: `build`, `init`, `doc`, `diff`, `bundle`, `capsule`, `publish`, `install`, `outdated`, `update`, `audit`, `info`, `search`, `yank`, `registry`, `keygen`, `trust`, `cite`, `watch`, `fmt`, `check`, `syntax`, `lint`, `urls`, `graph`, `lock`, `pdf`, `prove`, `login`, `logout`, `help`");
                }
                return Err(diag);
            }
        }
    }

    while let Some(arg) = args.next() {
        if cfg.command == Command::Diff && !arg.starts_with('-') {
            if arg.ends_with(".klx") {
                cfg.file = PathBuf::from(arg);
                cfg.explicit_file = true;
            } else if cfg.diff_base.is_none() {
                cfg.diff_base = Some(arg);
            }
            continue;
        }
        apply_flag(&mut cfg, &arg, &mut args)?;
    }

    Ok(cfg)
}

fn apply_flag(
    cfg: &mut CliArgs,
    flag: &str,
    args: &mut impl Iterator<Item = String>,
) -> Result<(), Diagnostic> {
    match flag {
        "--arxiv" => cfg.arxiv = true,
        "--dry-run" => cfg.dry_run = true,
        "--registry" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0025",
                    "cli",
                    Span::NONE,
                    "missing path or URL after `--registry`",
                )
            })?;
            cfg.registry = Some(val);
        }
        "--mirror" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0028",
                    "cli",
                    Span::NONE,
                    "missing URL or path after `--mirror`",
                )
            })?;
            cfg.mirrors.push(val);
        }
        "--git" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0031",
                    "cli",
                    Span::NONE,
                    "missing repository URL after `--git`",
                )
            })?;
            cfg.git = Some(val);
        }
        "--rev" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0032",
                    "cli",
                    Span::NONE,
                    "missing branch/tag/commit after `--rev`",
                )
            })?;
            cfg.rev = Some(val);
        }
        "--external" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0033",
                    "cli",
                    Span::NONE,
                    "missing archive URL or path after `--external`",
                )
            })?;
            cfg.external = Some(val);
        }
        "--no-save" => cfg.no_save = true,
        "--no-test" => cfg.no_test = true,
        "--from" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0029",
                    "cli",
                    Span::NONE,
                    "missing upstream registry URL/path after `--from`",
                )
            })?;
            cfg.sync_from = Some(val);
        }
        "--kind" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0026",
                    "cli",
                    Span::NONE,
                    "missing `package` or `paper` after `--kind`",
                )
            })?;
            cfg.pkg_kind = Some(val);
        }
        "--token" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0027",
                    "cli",
                    Span::NONE,
                    "missing token string after `--token`",
                )
            })?;
            cfg.token = Some(val);
        }
        "--key" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0030",
                    "cli",
                    Span::NONE,
                    "missing SLH-DSA secret key path after `--key`",
                )
            })?;
            cfg.signing_key = Some(PathBuf::from(val));
        }
        "--kem-key" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0035",
                    "cli",
                    Span::NONE,
                    "missing ML-KEM secret key path after `--kem-key`",
                )
            })?;
            cfg.kem_key = Some(PathBuf::from(val));
        }
        "--encrypt-for" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0036",
                    "cli",
                    Span::NONE,
                    "missing ML-KEM public key path after `--encrypt-for`",
                )
            })?;
            cfg.encrypt_for.push(PathBuf::from(val));
        }
        "--private" => cfg.private_pkg = true,
        "--require-pqc" => cfg.require_pqc = true,
        "--no-tofu" => cfg.no_tofu = true,
        "--disable-compute" | "--no-compute" => cfg.disable_compute = true,
        "--safe" => {
            cfg.security_profile = SecurityProfile::Untrusted;
            cfg.disable_compute = true;
            cfg.require_pqc = true;
            cfg.no_tofu = true;
        }
        "--security-profile" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0038",
                    "cli",
                    Span::NONE,
                    "missing profile (`standard`, `restricted`, `untrusted`) after `--security-profile`",
                )
            })?;
            let prof = SecurityProfile::parse(&val)
                .map_err(|msg| Diagnostic::error("E0038", "cli", Span::NONE, msg))?;
            cfg.security_profile = prof;
            if prof == SecurityProfile::Untrusted {
                cfg.disable_compute = true;
                cfg.require_pqc = true;
                cfg.no_tofu = true;
            }
        }
        "--compute-isolation" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0039",
                    "cli",
                    Span::NONE,
                    "missing mode (`standard`, `strict`, `disabled`) after `--compute-isolation`",
                )
            })?;
            cfg.compute_isolation = Some(
                ComputeIsolation::parse(&val)
                    .map_err(|msg| Diagnostic::error("E0039", "cli", Span::NONE, msg))?,
            );
        }
        "--compute-allow-env" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0040",
                    "cli",
                    Span::NONE,
                    "missing env var name after `--compute-allow-env`",
                )
            })?;
            cfg.compute_allow_env.push(val);
        }
        "--compute-timeout" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0041",
                    "cli",
                    Span::NONE,
                    "missing milliseconds after `--compute-timeout`",
                )
            })?;
            let ms = val.parse::<u64>().map_err(|_| {
                Diagnostic::error(
                    "E0041",
                    "cli",
                    Span::NONE,
                    format!("invalid `--compute-timeout` value `{}`", val),
                )
            })?;
            cfg.compute_timeout_ms = Some(ms);
        }
        "--compute-max-output" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0042",
                    "cli",
                    Span::NONE,
                    "missing bytes after `--compute-max-output`",
                )
            })?;
            let bytes = val.parse::<usize>().map_err(|_| {
                Diagnostic::error(
                    "E0042",
                    "cli",
                    Span::NONE,
                    format!("invalid `--compute-max-output` value `{}`", val),
                )
            })?;
            cfg.compute_max_output_bytes = Some(bytes);
        }
        "--max-recursion" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0043",
                    "cli",
                    Span::NONE,
                    "missing depth after `--max-recursion`",
                )
            })?;
            let depth = val.parse::<usize>().map_err(|_| {
                Diagnostic::error(
                    "E0043",
                    "cli",
                    Span::NONE,
                    format!("invalid `--max-recursion` value `{}`", val),
                )
            })?;
            cfg.max_recursion_depth = Some(depth);
        }
        "--max-range" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0044",
                    "cli",
                    Span::NONE,
                    "missing limit after `--max-range`",
                )
            })?;
            let limit = val.parse::<i128>().map_err(|_| {
                Diagnostic::error(
                    "E0044",
                    "cli",
                    Span::NONE,
                    format!("invalid `--max-range` value `{}`", val),
                )
            })?;
            cfg.max_range_len = Some(limit);
        }
        "--max-steps" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0045",
                    "cli",
                    Span::NONE,
                    "missing step limit after `--max-steps`",
                )
            })?;
            let steps = val.parse::<usize>().map_err(|_| {
                Diagnostic::error(
                    "E0045",
                    "cli",
                    Span::NONE,
                    format!("invalid `--max-steps` value `{}`", val),
                )
            })?;
            cfg.max_eval_steps = Some(steps);
        }
        "--eval-timeout" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0049",
                    "cli",
                    Span::NONE,
                    "missing milliseconds after `--eval-timeout`",
                )
            })?;
            let ms = val.parse::<u64>().map_err(|_| {
                Diagnostic::error(
                    "E0049",
                    "cli",
                    Span::NONE,
                    format!("invalid `--eval-timeout` value `{}`", val),
                )
            })?;
            cfg.eval_timeout_ms = Some(ms);
        }
        "--file-access" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0050",
                    "cli",
                    Span::NONE,
                    "missing policy (`project`, `allowlist`, `disabled`) after `--file-access`",
                )
            })?;
            cfg.file_access = Some(
                FileAccessPolicy::parse(&val)
                    .map_err(|msg| Diagnostic::error("E0050", "cli", Span::NONE, msg))?,
            );
        }
        "--allow-read" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0051",
                    "cli",
                    Span::NONE,
                    "missing path after `--allow-read`",
                )
            })?;
            cfg.allowed_read_paths.push(val);
        }
        "--max-file-bytes" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0052",
                    "cli",
                    Span::NONE,
                    "missing bytes after `--max-file-bytes`",
                )
            })?;
            let bytes = val.parse::<usize>().map_err(|_| {
                Diagnostic::error(
                    "E0052",
                    "cli",
                    Span::NONE,
                    format!("invalid `--max-file-bytes` value `{}`", val),
                )
            })?;
            cfg.max_file_bytes = Some(bytes);
        }
        "--formal-report" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0046",
                    "cli",
                    Span::NONE,
                    "missing output path after `--formal-report`",
                )
            })?;
            cfg.formal_report = Some(PathBuf::from(val));
        }
        "--filter" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0047",
                    "cli",
                    Span::NONE,
                    "missing filter pattern after `--filter`",
                )
            })?;
            cfg.unit_filter = Some(val);
        }
        "--trust-store" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0037",
                    "cli",
                    Span::NONE,
                    "missing path after `--trust-store`",
                )
            })?;
            cfg.trust_store = Some(PathBuf::from(val));
        }
        "--list" => cfg.trust_list = true,
        "--remove" => cfg.trust_remove = true,
        "--hash" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0031",
                    "cli",
                    Span::NONE,
                    "missing hash algorithm (`blake3` or `sha256`) after `--hash`",
                )
            })?;
            cfg.hash_alg = HashAlgorithm::parse(&val)
                .map_err(|msg| Diagnostic::error("E0031", "cli", Span::NONE, msg))?;
        }
        "--as" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0032",
                    "cli",
                    Span::NONE,
                    "missing citation key after `--as`",
                )
            })?;
            cfg.cite_as = Some(val);
        }
        "--bib" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0033",
                    "cli",
                    Span::NONE,
                    "missing `.bib` path after `--bib`",
                )
            })?;
            cfg.cite_bib = Some(val);
        }
        "--reason" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0034",
                    "cli",
                    Span::NONE,
                    "missing reason string after `--reason`",
                )
            })?;
            cfg.yank_reason = Some(val);
        }
        "--undo" => cfg.undo = true,
        "--force" => cfg.force = true,
        "-j" | "--journal" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error("E0021", "cli", Span::NONE, "missing journal preset after `--journal`")
                    .with_hint("example: `kollyx init paper --journal ams` or `kollyx init thesis --journal abnt`")
            })?;
            cfg.journal = Some(val);
        }
        "-d" | "--dir" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0022",
                    "cli",
                    Span::NONE,
                    "missing directory path after `--dir`",
                )
            })?;
            cfg.init_dir = Some(PathBuf::from(val));
        }
        "--title" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0023",
                    "cli",
                    Span::NONE,
                    "missing title string after `--title`",
                )
            })?;
            cfg.title = Some(val);
        }
        "--author" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0024",
                    "cli",
                    Span::NONE,
                    "missing author name after `--author`",
                )
            })?;
            cfg.author = Some(val);
        }
        "--serve" => cfg.serve = true,
        "--once" => cfg.once = true,
        "-p" | "--port" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0020",
                    "cli",
                    Span::NONE,
                    "missing port number after `--port`",
                )
                .with_hint("example: `kollyx watch --serve --port 4000`")
            })?;
            cfg.port = val.parse::<u16>().map_err(|_| {
                Diagnostic::error(
                    "E0020",
                    "cli",
                    Span::NONE,
                    format!("invalid port number `{}`", val),
                )
            })?;
        }
        "--check" => cfg.check_fmt = true,
        "--anonymize" => cfg.anonymize = true,
        "--dark" => cfg.dark = true,
        "--solutions" => cfg.solutions = true,
        "--no-cache" => cfg.no_cache = true,
        "--locked" => cfg.locked = true,
        "--reproducible" => {
            cfg.reproducible = true;
            cfg.locked = true;
            if cfg.build_epoch.is_none() {
                let epoch = env::var("SOURCE_DATE_EPOCH")
                    .ok()
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                cfg.build_epoch = Some(epoch);
            }
        }
        "--epoch" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0048",
                    "cli",
                    Span::NONE,
                    "missing Unix timestamp after `--epoch`",
                )
            })?;
            let ts = val.parse::<i64>().map_err(|_| {
                Diagnostic::error(
                    "E0048",
                    "cli",
                    Span::NONE,
                    format!("invalid `--epoch` timestamp `{}`", val),
                )
            })?;
            cfg.build_epoch = Some(ts);
        }
        "--update-hashes" => cfg.update_hashes = true,
        "--online" => cfg.online = true,
        "--offline" => cfg.online = false,
        "--fix" => cfg.fix = true,
        "--strict" | "--deny-warnings" => cfg.strict = true,
        "--test" => cfg.watch_test = true,
        "--watch" => {
            cfg.command = Command::Watch;
            cfg.watch_test = true;
        }
        "--rules" => {
            cfg.command = Command::Lint;
            cfg.list_rules = true;
        }
        "--explain" => {
            let code = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0017",
                    "cli",
                    Span::NONE,
                    "missing lint rule code after `--explain`",
                )
                .with_hint("example: `kollyx lint --explain L202` or `kollyx lint --rules`")
            })?;
            cfg.command = Command::Lint;
            cfg.explain_code = Some(code);
        }
        "-A" | "--allow" => {
            let code = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0018",
                    "cli",
                    Span::NONE,
                    "missing lint rule code after `--allow`",
                )
                .with_hint("example: `kollyx lint --allow L201`")
            })?;
            cfg.allowed_lints.insert(code.trim().to_uppercase());
        }
        "-f" | "--file" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0011",
                    "cli",
                    Span::NONE,
                    "missing file path after `--file`",
                )
                .with_hint("example: `kollyx build --file ./kollyx.klx`")
            })?;
            cfg.file = PathBuf::from(val);
            cfg.explicit_file = true;
        }
        "-o" | "--output" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0016",
                    "cli",
                    Span::NONE,
                    "missing output file path after `--output`",
                )
                .with_hint("example: `kollyx pdf src/01_intro.tex -o dist/intro.pdf`")
            })?;
            cfg.output = Some(PathBuf::from(val));
        }
        "-D" | "--define" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0025",
                    "cli",
                    Span::NONE,
                    "missing `name=value` after `--define`",
                )
                .with_hint("example: `kollyx build -D year=2027 -D edition=\"2nd\"`")
            })?;
            let (name, value) = val.split_once('=').ok_or_else(|| {
                Diagnostic::error(
                    "E0025",
                    "cli",
                    Span::NONE,
                    format!("invalid define `{}`: expected `name=value`", val),
                )
                .with_hint("example: `kollyx build -D year=2027`")
            })?;
            cfg.defines
                .insert(name.trim().to_string(), value.to_string());
        }
        "-t" | "--target" | "--preset" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error("E0012", "cli", Span::NONE, "missing target name after `--target`")
                    .with_hint("example: `kollyx build --target ams` or `kollyx build --target quick_reference`")
            })?;
            cfg.target = Some(val);
        }
        "--only" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0019",
                    "cli",
                    Span::NONE,
                    "missing module/path after `--only`",
                )
                .with_hint("example: `kollyx install stdlib --only logic`")
            })?;
            for part in val.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                cfg.only.push(part.to_string());
            }
        }
        "--format" => {
            let val = args.next().ok_or_else(|| {
                Diagnostic::error(
                    "E0013",
                    "cli",
                    Span::NONE,
                    "missing format after `--format`",
                )
                .with_hint("supported formats: `text`, `json`, `sarif`, `mermaid`, `dot`")
            })?;
            if !matches!(val.as_str(), "mermaid" | "dot" | "json" | "sarif" | "text") {
                return Err(Diagnostic::error(
                    "E0014",
                    "cli",
                    Span::NONE,
                    format!("unsupported format `{}`", val),
                )
                .with_hint("supported formats: `text`, `json`, `sarif`, `mermaid`, `dot`"));
            }
            cfg.output_format = val.clone();
            if matches!(val.as_str(), "mermaid" | "dot" | "json") {
                cfg.graph_format = val;
            }
        }
        "-h" | "--help" => cfg.command = Command::Help,
        other if !other.starts_with('-') => {
            if cfg.command == Command::Init {
                if cfg.init_template.is_none() {
                    cfg.init_template = Some(other.to_string());
                } else if cfg.init_dir.is_none() {
                    cfg.init_dir = Some(PathBuf::from(other));
                }
            } else if cfg.command == Command::Update {
                cfg.update_targets.push(other.to_string());
            } else if matches!(
                cfg.command,
                Command::Install | Command::Info | Command::Search | Command::Registry
            ) {
                if other == "serve" {
                    cfg.serve = true;
                } else if cfg.pkg_spec.is_none() {
                    cfg.pkg_spec = Some(other.to_string());
                }
            } else {
                cfg.file = PathBuf::from(other);
                cfg.explicit_file = true;
            }
        }
        other => {
            let flags = [
                "--journal",
                "--dir",
                "--title",
                "--author",
                "--force",
                "--arxiv",
                "--registry",
                "--mirror",
                "--git",
                "--rev",
                "--external",
                "--no-save",
                "--no-test",
                "--from",
                "--kind",
                "--token",
                "--dry-run",
                "--serve",
                "--port",
                "--once",
                "--check",
                "--anonymize",
                "--solutions",
                "--no-cache",
                "--locked",
                "--reproducible",
                "--epoch",
                "--online",
                "--offline",
                "--fix",
                "--strict",
                "--deny-warnings",
                "--rules",
                "--explain",
                "--allow",
                "--file",
                "--output",
                "--target",
                "--define",
                "--key",
                "--kem-key",
                "--encrypt-for",
                "--private",
                "--require-pqc",
                "--no-tofu",
                "--disable-compute",
                "--no-compute",
                "--safe",
                "--security-profile",
                "--compute-isolation",
                "--compute-allow-env",
                "--compute-timeout",
                "--compute-max-output",
                "--max-recursion",
                "--max-range",
                "--max-steps",
                "--eval-timeout",
                "--file-access",
                "--allow-read",
                "--max-file-bytes",
                "--formal-report",
                "--filter",
                "--trust-store",
                "--list",
                "--remove",
                "--hash",
                "--as",
                "--bib",
                "--reason",
                "--undo",
                "--dark",
                "--format",
                "--help",
            ];
            let mut diag = Diagnostic::error(
                "E0015",
                "cli",
                Span::NONE,
                format!("unrecognized CLI flag `{}`", other),
            );
            if let Some(closest) = suggest_closest(other, flags) {
                diag = diag.with_hint(format!("did you mean `{}`?", closest));
            } else {
                diag = diag.with_hint("run `kollyx --help` to see all supported options");
            }
            return Err(diag);
        }
    }
    Ok(())
}

fn print_help() {
    println!(
        "Kollyx (klx) v{} — Declarative Academic Build System & Theorem Analyzer\n\n\
USAGE:\n  \
  kollyx <COMMAND> [OPTIONS]\n\n\
COMMANDS:\n  \
  init     Scaffold a new Kollyx project from a template (paper, thesis, exam, slides) [--journal ams|abnt]\n  \
  build    Compile .klx pipelines to PDF, LaTeX, and interactive web-paper HTML\n  \
  watch    Watch .klx, .tex, and .md files for changes and hot-reload web-paper via SSE (--serve)\n  \
  doc      Generate Markdown from docstrings and run doctests (-o DIR|FILE, --no-test)\n  \
  bundle   Package a flattened, comment-stripped, static-.bbl .tar.gz for ArXiv/journal upload (--arxiv)\n  \
  publish  Publish a `.klx` package or compiled paper (PDF/HTML/.vlypkg) to Vellyum\n  \
  login    Save a registry token in the system credential store, so `publish` needs no --token\n  \
  logout   Remove the saved registry token\n  \
  install  Install packages from Vellyum (default): `kollyx install <pkg>[@ver]`, or everything in `vellyum.toml` / `dependencies {{ }}`\n  \
  outdated List dependencies in `vellyum.toml` with newer versions, SemVer breaking changes, and yank/security status\n  \
  update   Selectively update `vellyum.lock` within SemVer constraints (`kollyx update [<pkg>...] [--dry-run]`)\n  \
  audit    Audit `vellyum.lock` against registry index and `trusted_keys.toml` without reinstalling (`--strict`, `--format json`)\n  \
  info     Inspect a package (`<pkg>[@ver]`) before installing: README, slices, formal/CAS coverage, dependencies, and signatures\n  \
  search   Search published packages and papers in Vellyum\n  \
  registry Start the self-hosted Vellyum HTTP package & paper registry (`kollyx registry serve --port 4100`)\n  \
  fmt      Canonically format .klx DSL specs, align .tex environments (align/tabular), and sort .bib files\n  \
  pdf      Render a standalone .tex file directly to PDF using Kollyx's 2D math engine\n  \
  prove    Check a .kxp proof file with the native kernel (kollyx prove file.kxp)\n  \
  syntax  Run instant compile-time syntax & schema check on .klx, preludes, and .tex/.md files\n  \
  check    Verify citations vs .bib, unreferenced \\eqref, notation conflicts, and @formal proofs\n  \
  test     Run doctests, @verify (CAS), @formal proofs, and static checks in one CI report\n  \
  unit-test Run standalone unit tests across .klx, .kxp, and .kxs files ([PATH...], --filter, --format json)\n  \
  lint     Run academic, LaTeX typography, mathematical rigor, and .klx DSL linter (--fix, --explain)\n  \
  urls     Check live online connectivity (HTTP/HTTPS) of all providers, mirrors, and URLs in .klx\n  \
  graph    Emit theorem dependency DAG from \\ref inside proof blocks (dot|mermaid|json)\n  \
  diff     Compare Atlas/API symbols, @verify checks, .kxp proofs, and target impact against a git ref\n  \
  lock     Resolve scientific providers (arxiv, doi, isbn, hal, oeis) and write kollyx.lock\n\n\
OPTIONS:\n  \
  -f, --file <PATH>       Path to .klx or .tex file [default: kollyx.klx]\n  \
  -o, --output <PATH>     Output PDF path for `kollyx pdf`\n  \
  -t, --target <NAME>     Build only a specific target or journal preset (ams|arxiv|ieee|abnt)\n  \
  -D, --define <K=V>      Override a top-level `let` constant (type-checked), e.g. `-D year=2027`\n  \
      --fix               Automatically fix typographical and math lint issues (`kollyx lint --fix`)\n  \
      --strict            Treat lint warnings as errors (`--deny-warnings`)\n  \
      --rules             List all available Kollyx lint rules (L101..L305)\n  \
      --explain <CODE>    Show detailed explanation and examples for a lint rule (e.g. L202)\n  \
  -A, --allow <CODE>      Suppress a specific lint rule code\n  \
      --online            Probe live HTTP status of all URLs and providers\n  \
      --offline           Skip live HTTP URL probes\n  \
      --anonymize         Double-blind review mode (masks authors, acknowledgments, git metadata)\n  \
      --solutions         Include solutions in deterministic exam variants\n  \
      --git <URL>         `install`: fetch the package from a Git repository instead of Vellyum\n  \
      --rev <REF>         `install --git`: branch, tag or commit to check out\n  \
      --external <SRC>    `install`: fetch a .vlypkg package from a URL or local path\n  \
      --no-save           `install`: do not record the dependency in vellyum.toml\n  \
      --registry <URL>    Registry for `publish`, `install`, `login`, `logout`, ... [default: KOLLYX_REGISTRY or Vellyum]\n  \
      --token <TOKEN>     Registry token; default: KOLLYX_TOKEN, then the token saved by `kollyx login`\n  \
      --locked            Verify existing kollyx.lock without modifying it\n  \
      --reproducible      Deterministic build: enforce `--locked` and fix `build.*` timestamp (`SOURCE_DATE_EPOCH` or 0)\n  \
      --epoch <UNIX_SEC>  Fix `build.*` timestamp to a specific Unix epoch (seconds)\n  \
      --require-pqc       `install`: reject unsigned `.vlypkg` packages without a valid SLH-DSA signature\n  \
      --no-tofu           `install`: disable Trust-On-First-Use (only accept keys already pinned in trust store)\n  \
      --disable-compute   Block `compute.run` shell execution when checking/building untrusted projects\n  \
      --safe              Supply-chain safe mode (enables `--security-profile untrusted --require-pqc --no-tofu`)\n  \
      --security-profile <P>  Evaluation security profile: `standard`, `restricted`, or `untrusted`\n  \
      --compute-isolation <M> External `compute.run` isolation: `standard`, `strict`, or `disabled`\n  \
      --compute-allow-env <V> Forward an extra host env var to `compute.run` (repeatable)\n  \
      --compute-timeout <MS>  Max wall-clock ms per `compute.run` command [default: 30000]\n  \
      --compute-max-output <B> Max stdout/stderr bytes per `compute.run` command [default: 16777216]\n  \
      --max-recursion <N> Max `fn`/`macro` call recursion depth [default: 64]\n  \
      --max-range <N>     Max elements in a single range expansion [default: 1000000]\n  \
      --max-steps <N>     Max expression evaluation steps [default: 5000000]\n  \
      --eval-timeout <MS> Max evaluation wall-clock time in ms [default: 30000]\n  \
      --file-access <M>   File-read policy: `project`, `allowlist`, or `disabled`\n  \
      --allow-read <PATH> Permitted file/dir prefix when `--file-access allowlist` is set (repeatable)\n  \
      --max-file-bytes <B> Max size in bytes per file read during evaluation [default: 16777216]\n  \
      --formal-report <P> Write formal verification report (.json or .md) linking claims, kernels, and axioms\n  \
      --format <FMT>      Output format for `kollyx graph`: mermaid, dot, json [default: mermaid]",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() -> ExitCode {
    let mut args = match parse_cli_args() {
        Ok(a) => a,
        Err(diag) => {
            eprintln!("{}", diag.render(""));
            return ExitCode::FAILURE;
        }
    };

    if args.command == Command::Help {
        print_help();
        return ExitCode::SUCCESS;
    }

    match run(&mut args) {
        Ok(has_errors) => {
            if has_errors {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err((diag, src)) => {
            eprintln!("{}", diag.render(&src));
            ExitCode::FAILURE
        }
    }
}

/// Resolves the `.klx` file path. If the user didn't pass `--file` and `kollyx.klx` isn't in CWD,
/// walks ancestor directories or suggests nearby `.klx` files.
fn locate_klx_file(args: &CliArgs) -> Result<PathBuf, (Diagnostic, String)> {
    if args.file.exists() {
        return Ok(args.file.clone());
    }

    // If default `kollyx.klx` was requested, search ancestor directories automatically
    if !args.explicit_file
        && let Ok(cwd) = env::current_dir()
    {
        let mut ancestor = cwd.as_path();
        while let Some(parent) = ancestor.parent() {
            let candidate = parent.join("kollyx.klx");
            if candidate.exists() {
                return Ok(candidate);
            }
            ancestor = parent;
        }
    }

    let err = fs::read_to_string(&args.file).unwrap_err();
    let mut diag = Diagnostic::file_error("E0000", &args.file, &err);

    // Look for any `.klx` files in the current directory or `examples/` to suggest
    let nearby_klx = find_nearby_klx_files();
    if !nearby_klx.is_empty() {
        let suggested = &nearby_klx[0];
        let cmd_name = match args.command {
            Command::Build => "build",
            Command::Init => "init",
            Command::Doc => "doc",
            Command::Bundle => "bundle",
            Command::Capsule => "capsule",
            Command::Publish => "publish",
            Command::Install => "install",
            Command::Outdated => "outdated",
            Command::Update => "update",
            Command::Audit => "audit",
            Command::Info => "info",
            Command::Search => "search",
            Command::Yank => "yank",
            Command::Registry => "registry",
            Command::Keygen => "keygen",
            Command::Trust => "trust",
            Command::Cite => "cite",
            Command::Watch => "watch",
            Command::Fmt => "fmt",
            Command::Check => "check",
            Command::Test => "test",
            Command::UnitTest => "unit-test",
            Command::Syntax => "syntax",
            Command::Lint => "lint",
            Command::Urls => "urls",
            Command::Graph => "graph",
            Command::Lock => "lock",
            Command::DataLock => "data lock",
            Command::Diff => "diff",
            Command::Doctor => "doctor",
            Command::Pdf => "pdf",
            Command::Prove => "prove",
            Command::Lsp => "lsp",
            Command::Login => "login",
            Command::Logout => "logout",
            Command::Help => "help",
        };
        let list_formatted: Vec<String> = nearby_klx.iter().map(|s| format!("`{}`", s)).collect();
        diag = diag
            .with_note(format!(
                "found `.klx` file(s) in workspace: {}",
                list_formatted.join(", ")
            ))
            .with_hint(format!(
                "pass `--file {}` (e.g. `kollyx {} --file {}`)",
                suggested, cmd_name, suggested
            ));
    } else {
        diag = diag.with_hint(
            "run this command from your Kollyx project root (where `kollyx.klx` is located) or pass `--file <path/to/kollyx.klx>`",
        );
    }

    Err((diag, String::new()))
}

fn find_nearby_klx_files() -> Vec<String> {
    let mut found = Vec::new();
    for dir in [".", "examples"] {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "klx")
                    && let Some(name) = path.file_name().and_then(|n| n.to_str())
                {
                    let rel = if dir == "." {
                        name.to_string()
                    } else {
                        format!("{}/{}", dir, name)
                    };
                    found.push(rel);
                }
            }
        }
    }
    found.sort();
    found
}

fn run(args: &mut CliArgs) -> Result<bool, (Diagnostic, String)> {
    if args.list_rules {
        print_lint_rules_table();
        return Ok(false);
    }

    if let Some(code) = &args.explain_code {
        if let Some(doc) = explain_lint_rule(code) {
            print!("{}", doc);
            return Ok(false);
        } else {
            return Err((
                Diagnostic::error(
                    "E0019",
                    "cli",
                    Span::NONE,
                    format!("unknown lint rule `{}`", code),
                )
                .with_hint("run `kollyx lint --rules` to list all lint rule codes (L101..L305)"),
                String::new(),
            ));
        }
    }

    if args.command == Command::Init {
        return run_init_command(args);
    }

    if matches!(args.command, Command::Login | Command::Logout) {
        let registry = token_registry(args).map_err(|d| (d, String::new()))?;
        let result = if args.command == Command::Login {
            let input = match args.token.as_deref() {
                Some(t) => login::TokenInput::Flag(t),
                None => login::TokenInput::Stdin,
            };
            login::login(&registry, input)
        } else {
            login::logout(&registry)
        };
        result.map_err(|d| (d, String::new()))?;
        return Ok(false);
    }

    if args.command == Command::Search {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let chain = build_registry_chain(args.registry.as_deref(), &args.mirrors, &cwd);
        let (matches, used_reg) = search_registry_with_mirrors(args.pkg_spec.as_deref(), &chain)
            .map_err(|d| (d, String::new()))?;
        println!(
            "Kollyx Package & Paper Registry (`{}`) — {} result(s):\n",
            used_reg,
            matches.len()
        );
        for e in &matches {
            let yank_tag = if e.yanked {
                format!(
                    " [YANKED: {}]",
                    e.yank_reason.as_deref().unwrap_or("retracted")
                )
            } else {
                String::new()
            };
            println!(
                "  • [{:<7}] {:<20} v{:<8} (Formal: {}% | CAS: {}/{}){} — {}",
                e.kind.to_uppercase(),
                e.name,
                e.version,
                e.formal_coverage_pct,
                e.cas_passed,
                e.cas_total,
                yank_tag,
                e.title
            );
        }
        return Ok(false);
    }

    if args.command == Command::UnitTest {
        let mut roots = args.unit_paths.clone();
        if roots.is_empty() {
            if args.explicit_file {
                roots.push(args.file.clone());
            } else {
                roots.push(env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            }
        }
        let mut eval_ctx = EvalContext::from_profile(args.security_profile);
        eval_ctx.anonymize = args.anonymize;
        eval_ctx.solutions = args.solutions;
        eval_ctx.locked = args.locked;
        eval_ctx.offline = true;
        eval_ctx.defines = args.defines.clone();
        if args.disable_compute {
            eval_ctx.disable_compute = true;
        }
        if let Some(iso) = args.compute_isolation {
            eval_ctx.compute_isolation = iso;
        }
        if !args.compute_allow_env.is_empty() {
            eval_ctx
                .compute_allow_env
                .extend(args.compute_allow_env.clone());
        }
        if let Some(ms) = args.compute_timeout_ms {
            eval_ctx.compute_timeout_ms = ms;
        }
        if let Some(bytes) = args.compute_max_output_bytes {
            eval_ctx.compute_max_output_bytes = bytes;
        }
        if let Some(depth) = args.max_recursion_depth {
            eval_ctx.max_recursion_depth = depth;
        }
        if let Some(limit) = args.max_range_len {
            eval_ctx.max_range_len = limit;
        }
        if let Some(steps) = args.max_eval_steps {
            eval_ctx.max_eval_steps = steps;
        }

        let report =
            unit_tests::run_unit_test_suite(&roots, args.unit_filter.as_deref(), &eval_ctx);
        if args.output_format == "json" {
            print!("{}", report.render_json());
        } else {
            println!("Kollyx Unit Test Runner (.klx / .kxp / .kxs)\n");
            for res in &report.results {
                let badge = if res.passed { "PASS" } else { "FAIL" };
                println!(
                    "  [{badge}] [{}] {} ({} ms) — {}",
                    res.kind.label(),
                    res.path,
                    res.duration_ms,
                    res.detail
                );
            }
            println!(
                "\nunit-test result: {}. {} passed; {} failed; {} total.",
                if report.failed == 0 && report.total() > 0 {
                    "ok"
                } else {
                    "FAILED"
                },
                report.passed,
                report.failed,
                report.total()
            );
        }
        return Ok(report.failed > 0 || report.total() == 0);
    }

    if args.command == Command::Yank {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let Some(spec) = args.pkg_spec.as_deref() else {
            return Err((
                Diagnostic::error(
                    "E0982",
                    "kollyx yank",
                    Span::NONE,
                    "missing `<name>@<version>` after `kollyx yank`",
                )
                .with_hint(
                    "example: `kollyx yank comm-alg@0.2.0 --reason \"Superseded by 0.3.0\"`",
                ),
                String::new(),
            ));
        };
        let reg = KpmRegistry::parse(args.registry.as_deref(), &cwd);
        let mirror_regs: Vec<KpmRegistry> = args
            .mirrors
            .iter()
            .map(|m| KpmRegistry::parse(Some(m), &cwd))
            .collect();
        let signing_key = if let Some(key_path) = &args.signing_key {
            Some(load_pqc_secret_key(key_path).map_err(|d| (d, String::new()))?)
        } else {
            let default_key = default_pqc_key_dir(&cwd).join("slh-dsa-128s.key");
            if default_key.exists() {
                Some(load_pqc_secret_key(&default_key).map_err(|d| (d, String::new()))?)
            } else {
                None
            }
        };
        let rep = yank_package(
            spec,
            &cwd,
            &YankOptions {
                registry: reg,
                mirrors: mirror_regs,
                reason: args
                    .yank_reason
                    .clone()
                    .unwrap_or_else(|| "Retracted by publisher".to_string()),
                signing_key,
                token: args.token.clone(),
                undo: args.undo,
            },
        )
        .map_err(|d| (d, String::new()))?;
        println!(
            "✓ {} {}@{} in `{}`{}",
            if rep.yanked { "Yanked" } else { "Restored" },
            rep.name,
            rep.version,
            rep.registry_display,
            if rep.pqc_signed {
                " [PQC SLH-DSA signed]"
            } else {
                ""
            }
        );
        if rep.yanked {
            println!("  • Reason: {}", rep.reason);
        }
        return Ok(false);
    }

    if args.command == Command::Registry {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let reg_dir = match &args.registry {
            Some(r) => PathBuf::from(r),
            None => match default_local_registry(&cwd) {
                KpmRegistry::LocalDir(d) => d,
                KpmRegistry::RemoteHttp(_) => cwd.join(".kollyx").join("registry"),
            },
        };
        if args.pkg_spec.as_deref() == Some("sync") || args.sync_from.is_some() {
            let from_reg = KpmRegistry::parse(args.sync_from.as_deref(), &cwd);
            let rep = sync_registry(&from_reg, &reg_dir).map_err(|d| (d, String::new()))?;
            println!(
                "✓ Synchronized Vellyum mirror from `{}` -> `{}` ({} new/updated, {} up-to-date)",
                rep.from_registry,
                rep.dest_dir.display(),
                rep.synced_count,
                rep.skipped_count
            );
            for item in &rep.synced_items {
                println!("  • mirrored {}", item);
            }
            return Ok(false);
        }
        serve_kpm_registry(&reg_dir, args.port, args.once).map_err(|d| (d, String::new()))?;
        return Ok(false);
    }

    if args.command == Command::Cite {
        let Some(raw_id) = args.pkg_spec.as_deref() else {
            return Err((
                Diagnostic::error(
                    "E0320",
                    "kollyx cite",
                    Span::NONE,
                    "missing identifier after `kollyx cite`",
                )
                .with_hint("usage: `kollyx cite <doi|arxiv|isbn>` (e.g. `kollyx cite 10.1007/BF02684747` or `kollyx cite arxiv:1111.4914v1`)"),
                String::new(),
            ));
        };
        let mut meta = fetch_citation_metadata(raw_id).map_err(|d| (d, String::new()))?;
        if let Some(custom_key) = &args.cite_as {
            meta.cite_key = custom_key.clone();
        }
        let bib_path = args
            .cite_bib
            .clone()
            .unwrap_or_else(|| "generated/refs.bib".to_string());

        println!(
            "✓ Resolved [{}] {} ({})",
            meta.scheme.as_str(),
            meta.reference,
            meta.year
        );
        println!("  • Title:   {}", meta.title);
        println!("  • Authors: {}", meta.authors.join(", "));
        if let Some(v) = &meta.venue {
            println!("  • Venue:   {}", v);
        }
        println!("  • BLAKE3:  {}", meta.blake3);

        if args.dry_run {
            println!(
                "  • Source:  {} = {}:{} !blake3(\"{}\") !bib(\"{}\");",
                meta.cite_key,
                meta.scheme.as_str(),
                meta.reference,
                meta.blake3,
                bib_path
            );
            println!("\n{}", meta.bibtex);
            return Ok(false);
        }

        let klx_path = locate_klx_file(args)?;
        let (line, inserted) =
            insert_source_into_klx(&klx_path, &meta, &bib_path).map_err(|d| (d, String::new()))?;
        if inserted {
            println!("  • Added to `{}`:\n    {}", klx_path.display(), line);
        } else {
            println!(
                "  • Already present in `{}` (cache refreshed):\n    {}",
                klx_path.display(),
                line
            );
        }
        return Ok(false);
    }

    if args.command == Command::Keygen {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let key_dir = args
            .init_dir
            .clone()
            .unwrap_or_else(|| default_pqc_key_dir(&cwd));
        let (kp, pub_path, sec_path) =
            generate_and_save_pqc_keypair(&key_dir).map_err(|d| (d, String::new()))?;
        let (kem_kp, kem_pub, kem_sec) =
            generate_and_save_ml_kem_keypair(&key_dir).map_err(|d| (d, String::new()))?;
        println!(
            "✓ Generated post-quantum keypairs (NIST FIPS 205 SLH-DSA + FIPS 203 ML-KEM-768):"
        );
        println!("  • SLH-DSA Key ID:     {}", kp.key_id());
        println!("  • SLH-DSA Public key: {} (32 bytes)", pub_path.display());
        println!("  • SLH-DSA Secret key: {} (64 bytes)", sec_path.display());
        println!("  • ML-KEM Key ID:      {}", kem_kp.key_id());
        println!("  • ML-KEM Public key:  {} (1184 bytes)", kem_pub.display());
        println!("  • ML-KEM Secret key:  {} (2400 bytes)", kem_sec.display());
        println!(
            "  • Note:               `kollyx publish` signs with SLH-DSA and `--private`/`--encrypt-for` encrypts with ML-KEM-768."
        );
        return Ok(false);
    }

    if args.command == Command::Trust {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let store_path = args
            .trust_store
            .clone()
            .unwrap_or_else(|| default_trust_store_path(&cwd));
        if args.trust_list || (args.pkg_spec.is_none() && !args.trust_remove) {
            let store = load_trust_store(&store_path);
            println!(
                "Kollyx PQC Trust Store ({} — {} pinned/TOFU key(s)):",
                store_path.display(),
                store.entries.len()
            );
            for e in store.entries.values() {
                println!(
                    "  • {:<22} key={} [{}] ({}...)",
                    e.subject,
                    e.key_id,
                    e.mode,
                    &e.pubkey_hex[..e.pubkey_hex.len().min(16)]
                );
            }
            return Ok(false);
        }
        let subject = args.pkg_spec.as_deref().unwrap();
        if args.trust_remove {
            let removed =
                remove_trusted_key(&store_path, subject).map_err(|d| (d, String::new()))?;
            if removed {
                println!("✓ Removed `{}` from `{}`", subject, store_path.display());
            } else {
                println!("• `{}` was not in `{}`", subject, store_path.display());
            }
            return Ok(false);
        }
        let Some(pk_arg) = args.trust_pubkey.as_deref() else {
            return Err((
                Diagnostic::error(
                    "E0985",
                    "kollyx trust",
                    Span::NONE,
                    "missing SLH-DSA public key hex or `.pub` path",
                )
                .with_hint(
                    "usage: `kollyx trust <package> <pubkey.pub|hex>` or `kollyx trust --list`",
                ),
                String::new(),
            ));
        };
        let entry = pin_trusted_key(&store_path, subject, pk_arg, "pinned")
            .map_err(|d| (d, String::new()))?;
        println!(
            "✓ Pinned SLH-DSA key `{}` for `{}` in `{}`",
            entry.key_id,
            entry.subject,
            store_path.display()
        );
        return Ok(false);
    }

    if matches!(
        args.command,
        Command::Outdated | Command::Update | Command::Audit | Command::Info
    ) {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let klx_path = locate_klx_file(args).ok();
        let project_dir = klx_path
            .as_deref()
            .and_then(|p| p.parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or(cwd);
        let plan = klx_path.as_deref().and_then(|p| {
            let src = fs::read_to_string(p).ok()?;
            let name = p.display().to_string();
            let prog = parse_str(&src, &name).ok()?;
            Evaluator::new(EvalContext::default(), &project_dir, &name)
                .eval_program(&prog)
                .ok()
        });
        let mut all_mirrors = args.mirrors.clone();
        if let Some(pkg) = plan.as_ref().and_then(|p| p.package.as_ref()) {
            all_mirrors.extend(pkg.mirrors.clone());
        }
        let primary = args.registry.as_deref().or_else(|| {
            plan.as_ref()
                .and_then(|p| p.package.as_ref()?.registry.as_deref())
        });
        let chain = build_registry_chain(primary, &all_mirrors, &project_dir);

        if args.command == Command::Info {
            let Some(spec) = args.pkg_spec.as_deref() else {
                return Err((
                    Diagnostic::error(
                        "E0975",
                        "kollyx info",
                        Span::NONE,
                        "missing package name after `kollyx info`",
                    )
                    .with_hint("example: `kollyx info core-math` or `kollyx info core-math@0.2.0`"),
                    String::new(),
                ));
            };
            let kem_dk = if let Some(kp) = &args.kem_key {
                Some(load_ml_kem_secret_key(kp).map_err(|d| (d, String::new()))?)
            } else {
                None
            };
            let rep = inspect_package_info(spec, &chain, &project_dir, kem_dk.as_ref())
                .map_err(|d| (d, String::new()))?;
            let e = &rep.entry;
            if args.output_format == "json" {
                let slices_json = rep
                    .slices
                    .iter()
                    .map(|(k, v)| {
                        let files = v
                            .iter()
                            .map(|f| format!("{f:?}"))
                            .collect::<Vec<_>>()
                            .join(",");
                        format!("{k:?}:[{files}]")
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let deps_json = e
                    .dependencies
                    .iter()
                    .map(|(k, v)| format!("{k:?}:{v:?}"))
                    .collect::<Vec<_>>()
                    .join(",");
                println!(
                    "{{\"name\":{:?},\"version\":{:?},\"kind\":{:?},\"registry\":{:?},\"formal_coverage_pct\":{},\"cas_passed\":{},\"cas_total\":{},\"pqc_signature_valid\":{},\"pqc_key_id\":{},\"encrypted\":{},\"yanked\":{},\"security_status\":{},\"dependencies\":{{{deps_json}}},\"slices\":{{{slices_json}}},\"readme_path\":{},\"readme\":{},\"changelog_path\":{},\"changelog\":{}}}",
                    e.name,
                    e.version,
                    e.kind,
                    rep.registry_used,
                    e.formal_coverage_pct,
                    e.cas_passed,
                    e.cas_total,
                    rep.pqc_signature_valid
                        .map(|b| b.to_string())
                        .unwrap_or_else(|| "null".to_string()),
                    rep.pqc_key_id
                        .as_deref()
                        .map(|k| format!("{k:?}"))
                        .unwrap_or_else(|| "null".to_string()),
                    e.encrypted,
                    e.yanked,
                    e.security_status
                        .as_deref()
                        .map(|s| format!("{s:?}"))
                        .unwrap_or_else(|| "null".to_string()),
                    rep.readme_path
                        .as_deref()
                        .map(|p| format!("{p:?}"))
                        .unwrap_or_else(|| "null".to_string()),
                    rep.readme_content
                        .as_deref()
                        .map(|r| format!("{r:?}"))
                        .unwrap_or_else(|| "null".to_string()),
                    rep.changelog_path
                        .as_deref()
                        .map(|p| format!("{p:?}"))
                        .unwrap_or_else(|| "null".to_string()),
                    rep.changelog_content
                        .as_deref()
                        .map(|c| format!("{c:?}"))
                        .unwrap_or_else(|| "null".to_string()),
                );
                return Ok(false);
            }

            println!("[{}] {}@{}", e.kind, e.name, e.version);
            if !e.title.is_empty() && e.title != e.name {
                println!("  Title:        {}", e.title);
            }
            if !e.description.is_empty() {
                println!("  Description:  {}", e.description);
            }
            if !e.authors.is_empty() {
                println!("  Authors:      {}", e.authors.join(", "));
            }
            if !e.license.is_empty() {
                println!("  License:      {}", e.license);
            }
            if let Some(home) = &e.homepage {
                println!("  Homepage:     {}", home);
            }
            if !e.keywords.is_empty() {
                println!("  Keywords:     {}", e.keywords.join(", "));
            }
            println!("  Registry:     {}", rep.registry_used);
            println!(
                "  Size / Hash:  {} bytes | blake3:{}",
                e.size_bytes, e.blake3
            );
            if let Some(sha) = &e.sha256 {
                println!("  SHA-256:      {}", sha);
            }
            println!(
                "  Verification: Formal Coverage {}% | CAS {}/{}",
                e.formal_coverage_pct, e.cas_passed, e.cas_total
            );
            let sig_str = match (rep.pqc_signature_valid, rep.pqc_key_id.as_deref()) {
                (Some(true), Some(kid)) => format!(
                    "{} valid (key {})",
                    e.pqc_alg.as_deref().unwrap_or("SLH-DSA"),
                    kid
                ),
                (Some(false), Some(kid)) => format!(
                    "{} INVALID (key {})",
                    e.pqc_alg.as_deref().unwrap_or("SLH-DSA"),
                    kid
                ),
                _ => "unsigned".to_string(),
            };
            println!("  Signature:    {sig_str}");
            if e.encrypted {
                println!(
                    "  Encryption:   {} ({} recipient(s))",
                    e.kem_alg.as_deref().unwrap_or("ML-KEM-768"),
                    e.kem_recipients.len()
                );
            }
            if e.yanked {
                println!(
                    "  Yanked:       {} ({})",
                    e.yank_kind.as_deref().unwrap_or("withdrawn"),
                    e.yank_reason.as_deref().unwrap_or("no reason provided")
                );
            }
            if let Some(sec) = &e.security_status {
                println!("  Security:     {sec}");
            }
            if let Some(blocked) = &e.blocked_reason {
                println!("  Blocked:      {blocked}");
            }
            if let Some(link) = &rep.security_link {
                println!("  Security URL: {link}");
            }
            if e.dependencies.is_empty() {
                println!("  Dependencies: (none)");
            } else {
                println!("  Dependencies:");
                for (dep, req) in &e.dependencies {
                    println!("    • {dep}: {req}");
                }
            }
            if rep.slices.is_empty() {
                println!("  Slices:       (none)");
            } else {
                println!("  Slices:");
                for (slice, files) in &rep.slices {
                    println!(
                        "    • {slice} ({} file(s)): {}",
                        files.len(),
                        files.join(", ")
                    );
                }
            }
            if let Some(readme) = &rep.readme_content {
                println!(
                    "\n── README ({}) ─────────────────────────────────────────────\n{}",
                    rep.readme_path.as_deref().unwrap_or("README.md"),
                    readme.trim_end()
                );
            } else if e.encrypted {
                println!(
                    "\n  README:       (encrypted — pass `--kem-key <ml-kem-768.key>` to read)"
                );
            } else {
                println!("\n  README:       (not packaged)");
            }
            if let Some(changelog) = &rep.changelog_content {
                println!(
                    "\n── CHANGELOG ({}) ──────────────────────────────────────────\n{}",
                    rep.changelog_path.as_deref().unwrap_or("CHANGELOG.md"),
                    changelog.trim_end()
                );
            }
            return Ok(false);
        }

        if args.command == Command::Audit {
            let report = audit_lockfile(&chain, &project_dir, args.trust_store.as_deref())
                .map_err(|d| (d, String::new()))?;
            let failed = report.has_errors() || (args.strict && report.has_warnings());
            if args.output_format == "json" {
                let findings_json = report
                    .findings
                    .iter()
                    .map(|f| {
                        let sev = match f.severity {
                            AuditSeverity::Error => "error",
                            AuditSeverity::Warning => "warning",
                        };
                        format!(
                            "{{\"package\":{:?},\"version\":{:?},\"severity\":{:?},\"code\":{:?},\"message\":{:?},\"link\":{}}}",
                            f.package,
                            f.version,
                            sev,
                            f.code,
                            f.message,
                            f.link
                                .as_deref()
                                .map(|l| format!("{l:?}"))
                                .unwrap_or_else(|| "null".to_string())
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                println!(
                    "{{\"registry\":{:?},\"packages_audited\":{},\"passed\":{},\"findings\":[{}]}}",
                    report.registry_used, report.packages_audited, !failed, findings_json
                );
            } else if report.findings.is_empty() {
                println!(
                    "✓ kollyx audit: {} package(s) in `vellyum.lock` passed against `{}`",
                    report.packages_audited, report.registry_used
                );
            } else {
                println!(
                    "kollyx audit: {} package(s) checked against `{}`:",
                    report.packages_audited, report.registry_used
                );
                for f in &report.findings {
                    let sev = match f.severity {
                        AuditSeverity::Error => "ERROR",
                        AuditSeverity::Warning => "WARN ",
                    };
                    println!(
                        "  [{}] [{}] {}@{}: {}",
                        sev, f.code, f.package, f.version, f.message
                    );
                    if let Some(link) = &f.link {
                        println!("         see {link}");
                    }
                }
            }
            return Ok(failed);
        }

        if args.command == Command::Outdated {
            let report = check_outdated_packages(plan.as_ref(), &chain, &project_dir)
                .map_err(|d| (d, String::new()))?;
            if report.packages.is_empty() {
                println!("No registry dependencies found in `vellyum.toml` or `kollyx.klx`.");
                return Ok(false);
            }
            println!(
                "Vellyum dependencies against `{}`:\n\n  {:<22} {:<12} {:<12} {:<12} {:<14} STATUS",
                report.registry_used, "PACKAGE", "CURRENT", "WANTED", "LATEST", "REQ"
            );
            println!("  {}", "─".repeat(88));
            for p in &report.packages {
                let mut notes = Vec::new();
                if p.breaking {
                    notes.push("BREAKING".to_string());
                }
                if p.latest_yanked {
                    let kind = p.latest_yank_kind.as_deref().unwrap_or("withdrawn");
                    notes.push(format!("latest:yanked({kind})"));
                }
                if let Some(sec) = &p.latest_security_status
                    && sec != "clean"
                {
                    notes.push(format!("latest:security={sec}"));
                }
                if p.latest_blocked_reason.is_some() {
                    notes.push("latest:BLOCKED".to_string());
                }
                if p.current_yanked {
                    notes.push("current:YANKED".to_string());
                }
                if let Some(sec) = &p.current_security_status
                    && matches!(sec.as_str(), "suspicious" | "failed")
                {
                    notes.push(format!("current:security={sec}"));
                }
                if let Some(reason) = &p.current_blocked_reason {
                    notes.push(format!("current:VULNERABLE ({reason})"));
                }
                if notes.is_empty() {
                    if p.current == p.latest {
                        notes.push("up-to-date".to_string());
                    } else {
                        notes.push("update available".to_string());
                    }
                }
                println!(
                    "  {:<22} {:<12} {:<12} {:<12} {:<14} {}",
                    p.name,
                    p.current.as_deref().unwrap_or("-"),
                    p.wanted.as_deref().unwrap_or("-"),
                    p.latest.as_deref().unwrap_or("-"),
                    p.requirement,
                    notes.join(", ")
                );
            }
            return Ok(false);
        }

        let kem_dk = if let Some(kp) = &args.kem_key {
            Some(load_ml_kem_secret_key(kp).map_err(|d| (d, String::new()))?)
        } else {
            None
        };
        let install_opts = InstallOptions {
            kem_secret_key: kem_dk,
            require_pqc: args.require_pqc,
            tofu: !args.no_tofu,
            trust_store_path: args.trust_store.clone(),
            locked: args.locked,
            only: args.only.clone(),
        };
        let report = update_packages(
            &args.update_targets,
            plan.as_ref(),
            &chain,
            &project_dir,
            &install_opts,
            args.dry_run,
        )
        .map_err(|d| (d, String::new()))?;
        if report.changes.is_empty() {
            println!("✓ All selected dependencies in `vellyum.lock` are already up to date.");
        } else {
            for c in &report.changes {
                let from = c.from_version.as_deref().unwrap_or("unlocked");
                if report.dry_run {
                    println!(
                        "• [dry-run] Would update `{}`: {} -> {} (from `{}`)",
                        c.name, from, c.to_version, c.registry_used
                    );
                } else {
                    println!(
                        "✓ Updated `{}`: {} -> {} (from `{}`)",
                        c.name, from, c.to_version, c.registry_used
                    );
                }
                print_install_warnings(&c.warnings);
                if let Some(notes) = &c.changelog_notes {
                    println!("  Release notes ({}@{}):", c.name, c.to_version);
                    for line in notes.lines() {
                        println!("    {line}");
                    }
                }
            }
        }
        for skipped in &report.skipped_non_registry {
            println!("  • skipped `{skipped}` (git/external dependency)");
        }
        return Ok(false);
    }

    let manifest_only_install = args.command == Command::Install
        && args.pkg_spec.is_none()
        && args.git.is_none()
        && args.external.is_none()
        && locate_klx_file(args).is_err()
        && env::current_dir()
            .map(|d| d.join(MANIFEST_FILE).exists())
            .unwrap_or(false);

    if args.command == Command::Install
        && (args.pkg_spec.is_some()
            || args.git.is_some()
            || args.external.is_some()
            || manifest_only_install)
    {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let project_dir = locate_klx_file(args)
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(cwd);
        let chain = build_registry_chain(args.registry.as_deref(), &args.mirrors, &project_dir);
        let kem_dk = if let Some(kp) = &args.kem_key {
            Some(load_ml_kem_secret_key(kp).map_err(|d| (d, String::new()))?)
        } else {
            None
        };
        let install_opts = InstallOptions {
            kem_secret_key: kem_dk,
            require_pqc: args.require_pqc,
            tofu: !args.no_tofu,
            trust_store_path: args.trust_store.clone(),
            locked: args.locked,
            only: args.only.clone(),
        };
        let name_hint = args
            .pkg_spec
            .as_deref()
            .map(|s| split_pkg_name_and_req(s).0.to_string());

        let mut reports: Vec<klx_backend::InstallReport>;
        let mut save_entry: Option<(String, DependencySource)> = None;

        if args.git.is_some() && args.external.is_some() {
            return Err((
                Diagnostic::error(
                    "E0030",
                    "cli",
                    Span::NONE,
                    "`--git` and `--external` cannot be used together",
                ),
                String::new(),
            ));
        } else if let Some(url) = &args.git {
            let r =
                install_git_package(name_hint.as_deref(), url, args.rev.as_deref(), &project_dir)
                    .map_err(|d| (d, String::new()))?;
            save_entry = Some((
                r.name.clone(),
                DependencySource::Git {
                    url: url.clone(),
                    rev: args.rev.clone(),
                },
            ));
            let transitive = transitive_manifest(&r.dependencies);
            reports = vec![r];
            if !transitive.dependencies.is_empty() {
                reports.extend(
                    install_manifest_dependencies(&transitive, &chain, &project_dir, &install_opts)
                        .map_err(|d| (d, String::new()))?,
                );
            }
        } else if let Some(src) = &args.external {
            let r = install_external_package(name_hint.as_deref(), src, &project_dir)
                .map_err(|d| (d, String::new()))?;
            save_entry = Some((r.name.clone(), DependencySource::External(src.clone())));
            let transitive = transitive_manifest(&r.dependencies);
            reports = vec![r];
            if !transitive.dependencies.is_empty() {
                reports.extend(
                    install_manifest_dependencies(&transitive, &chain, &project_dir, &install_opts)
                        .map_err(|d| (d, String::new()))?,
                );
            }
        } else if manifest_only_install {
            let manifest = DependencyManifest::load(&project_dir)
                .map_err(|d| (d, String::new()))?
                .unwrap_or_default();
            reports = install_manifest_dependencies(&manifest, &chain, &project_dir, &install_opts)
                .map_err(|d| (d, String::new()))?;
        } else {
            // Default source: the Vellyum registry.
            reports = install_packages_with_options(
                args.pkg_spec.as_deref(),
                None,
                &chain,
                &project_dir,
                &install_opts,
            )
            .map_err(|d| (d, String::new()))?;
            if let Some(spec) = args.pkg_spec.as_deref() {
                let (n, req) = split_pkg_name_and_req(spec);
                let n = n.to_string();
                let req = req.map(str::to_string);
                let resolved = reports
                    .iter()
                    .find(|r| r.name == n)
                    .map(|r| r.version.clone());
                let req = req.or_else(|| resolved.map(|v| format!("^{}", v)));
                if let Some(req) = req {
                    save_entry = Some((n, DependencySource::Registry(req)));
                }
            }
        }

        if !args.no_save
            && !manifest_only_install
            && let Some((name, source)) = save_entry
        {
            match add_dependency_to_manifest(&project_dir, &name, source) {
                Ok(p) => println!("✓ Recorded `{}` in {}", name, p.display()),
                Err(d) => eprintln!("{}", d.render("")),
            }
        }
        for r in reports {
            let pqc_badge = if r.pqc_verified {
                format!(" [PQC SLH-DSA ✓ {}]", r.pqc_key_id.as_deref().unwrap_or(""))
            } else {
                String::new()
            };
            println!(
                "✓ Installed [{}] {}@{} from `{}` ({} files){} -> {}",
                r.kind,
                r.name,
                r.version,
                r.registry_used,
                r.files_extracted,
                pqc_badge,
                r.install_dir.display()
            );
            print_install_warnings(&r.warnings);
        }
        return Ok(false);
    }

    if args.command == Command::Prove {
        return run_prove_command(args);
    }

    if args.command == Command::Lsp {
        let code = lsp::run_lsp_stdio();
        return Ok(code != 0);
    }

    if args.command == Command::Pdf {
        return run_standalone_pdf(args);
    }

    if args.command == Command::Fmt
        && args.explicit_file
        && args
            .file
            .extension()
            .is_some_and(|e| e == "tex" || e == "bib")
    {
        let res =
            format_standalone_file(&args.file, args.check_fmt).map_err(|d| (d, String::new()))?;
        let status = if res.changed {
            if args.check_fmt {
                "would reformat"
            } else {
                "formatted"
            }
        } else {
            "unchanged"
        };
        println!(
            "✓ kollyx fmt: [{}] {} ({} lines, {})",
            res.kind, res.display_path, res.formatted_lines, status
        );
        return Ok(args.check_fmt && res.changed);
    }

    if args.command == Command::Syntax
        && args.explicit_file
        && args
            .file
            .extension()
            .is_some_and(|e| e == "tex" || e == "md")
    {
        return run_standalone_tex_syntax(&args.file);
    }

    if args.command == Command::Doctor {
        return run_doctor_command(args);
    }

    let resolved_file = locate_klx_file(args)?;
    args.file = resolved_file;
    let base_dir = args
        .file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    if args.command == Command::Diff {
        let base_ref = args.diff_base.as_deref().unwrap_or("HEAD");
        let report = diff::compute_project_diff(base_ref, &args.file, base_dir)
            .map_err(|d| (d, String::new()))?;
        print!("{}", diff::format_diff_text(&report));
        return Ok(false);
    }

    if args.command == Command::Watch {
        let watch_cfg = WatchConfig {
            klx_file: args.file.clone(),
            serve: args.serve,
            port: args.port,
            poll_interval_ms: 100,
            anonymize: args.anonymize,
            solutions: args.solutions,
            target_filter: args.target.clone(),
            defines: args.defines.clone(),
            test_mode: args.watch_test,
            max_cycles: if args.once { Some(0) } else { None },
        };
        run_watch_loop(&watch_cfg, base_dir).map_err(|d| (d, String::new()))?;
        return Ok(false);
    }

    let file_str = args.file.to_string_lossy().to_string();
    let mut dsl_source = fs::read_to_string(&args.file).map_err(|e| {
        (
            Diagnostic::file_error("E0000", &args.file, &e),
            String::new(),
        )
    })?;

    let mut program = parse_str(&dsl_source, &file_str).map_err(|d| (d, dsl_source.clone()))?;

    if args.command == Command::DataLock || args.update_hashes {
        let updated = run_data_lock(&program, &dsl_source, &args.file, &file_str, base_dir)?;
        if args.command == Command::DataLock {
            return Ok(false);
        }
        if let Some(new_src) = updated {
            dsl_source = new_src;
            program = parse_str(&dsl_source, &file_str).map_err(|d| (d, dsl_source.clone()))?;
        }
    }

    let mut eval_ctx = EvalContext::from_profile(args.security_profile);
    eval_ctx.anonymize = args.anonymize;
    eval_ctx.solutions = args.solutions;
    eval_ctx.target_filter = args.target.clone();
    eval_ctx.locked = args.locked;
    eval_ctx.offline = false;
    eval_ctx.defines = args.defines.clone();
    eval_ctx.build_epoch = args.build_epoch;
    if args.disable_compute {
        eval_ctx.disable_compute = true;
    }
    if let Some(iso) = args.compute_isolation {
        eval_ctx.compute_isolation = iso;
    }
    if !args.compute_allow_env.is_empty() {
        eval_ctx
            .compute_allow_env
            .extend(args.compute_allow_env.clone());
    }
    if let Some(ms) = args.compute_timeout_ms {
        eval_ctx.compute_timeout_ms = ms;
    }
    if let Some(bytes) = args.compute_max_output_bytes {
        eval_ctx.compute_max_output_bytes = bytes;
    }
    if let Some(depth) = args.max_recursion_depth {
        eval_ctx.max_recursion_depth = depth;
    }
    if let Some(limit) = args.max_range_len {
        eval_ctx.max_range_len = limit;
    }
    if let Some(steps) = args.max_eval_steps {
        eval_ctx.max_eval_steps = steps;
    }
    if let Some(ms) = args.eval_timeout_ms {
        eval_ctx.eval_timeout_ms = ms;
    }
    if let Some(policy) = args.file_access {
        eval_ctx.file_access = policy;
    }
    if !args.allowed_read_paths.is_empty() {
        eval_ctx
            .allowed_read_paths
            .extend(args.allowed_read_paths.clone());
    }
    if let Some(bytes) = args.max_file_bytes {
        eval_ctx.max_file_bytes = bytes;
    }

    let mut plan = Evaluator::new(eval_ctx, base_dir, &file_str)
        .eval_program(&program)
        .map_err(|d| (d, dsl_source.clone()))?;
    if args.dark {
        for t in &mut plan.targets {
            if let klx_eval::TargetIr::Paper(p) = t {
                p.dark_mode = true;
            }
        }
    }

    if args.command == Command::Doc {
        return run_doc_command(args, &plan, base_dir, &file_str);
    }

    if args.command == Command::Install {
        let mut all_mirrors = args.mirrors.clone();
        if let Some(pkg) = &plan.package {
            all_mirrors.extend(pkg.mirrors.clone());
        }
        let primary = args
            .registry
            .as_deref()
            .or_else(|| plan.package.as_ref().and_then(|p| p.registry.as_deref()));
        let chain = build_registry_chain(primary, &all_mirrors, base_dir);
        let kem_dk = if let Some(kp) = &args.kem_key {
            Some(load_ml_kem_secret_key(kp).map_err(|d| (d, dsl_source.clone()))?)
        } else {
            None
        };
        let install_opts = InstallOptions {
            kem_secret_key: kem_dk,
            require_pqc: args.require_pqc,
            tofu: !args.no_tofu,
            trust_store_path: args.trust_store.clone(),
            locked: args.locked,
            only: args.only.clone(),
        };
        let manifest = DependencyManifest::load(base_dir)
            .map_err(|d| (d, dsl_source.clone()))?
            .filter(|m| !m.dependencies.is_empty());
        let mut reports = Vec::new();
        if manifest.is_none() || !plan.dependencies.is_empty() {
            reports = install_packages_with_options(
                args.pkg_spec.as_deref(),
                Some(&plan),
                &chain,
                base_dir,
                &install_opts,
            )
            .map_err(|d| (d, dsl_source.clone()))?;
        }
        if let Some(m) = &manifest {
            reports.extend(
                install_manifest_dependencies(m, &chain, base_dir, &install_opts)
                    .map_err(|d| (d, dsl_source.clone()))?,
            );
        }
        for r in reports {
            println!(
                "✓ Installed [{}] {}@{} from `{}` ({} files) -> {}",
                r.kind,
                r.name,
                r.version,
                r.registry_used,
                r.files_extracted,
                r.install_dir.display()
            );
            print_install_warnings(&r.warnings);
        }
        return Ok(false);
    }

    let write_lock = matches!(args.command, Command::Build | Command::Lock) && !args.locked;
    let resolution = resolve_plan(&plan, &dsl_source, &file_str, base_dir, false)
        .map_err(|d| (d, dsl_source.clone()))?;

    if args.locked {
        let lock_path = base_dir.join("kollyx.lock");
        let existing = fs::read_to_string(&lock_path).map_err(|e| {
            (
                Diagnostic::file_error("E0307", &lock_path, &e)
                    .with_note("`--locked` requires an up-to-date `kollyx.lock` file")
                    .with_hint(
                        "run `kollyx lock` or `kollyx build` first to generate `kollyx.lock`",
                    ),
                dsl_source.clone(),
            )
        })?;
        let expected = resolution.lockfile.to_toml();
        if existing.replace("\r\n", "\n") != expected.replace("\r\n", "\n") {
            let mut diag = Diagnostic::error(
                "E0308",
                "kollyx.lock",
                Span::NONE,
                "`kollyx.lock` is out of sync with the current project/stdlib under `--locked`",
            );
            for diff in describe_lockfile_drift(&existing, &resolution.lockfile) {
                diag = diag.with_note(diff);
            }
            return Err((
                diag.with_hint("run `kollyx lock` to refresh `kollyx.lock`"),
                dsl_source,
            ));
        }
    }

    let (index, analysis_diags) =
        analyze_plan(&plan, base_dir).map_err(|d| (d, dsl_source.clone()))?;

    // Phase 1: Fail-fast on any compile-time LaTeX/Math syntax or static check errors BEFORE probing network URLs
    let mut pre_net_diags = resolution.diagnostics.clone();
    pre_net_diags.extend(analysis_diags);
    filter_allowed_diagnostics(
        &mut pre_net_diags,
        &program,
        &plan,
        &file_str,
        &args.allowed_lints,
        Some(&index.file_sources),
    );

    let mut pre_errors = 0usize;
    for d in &pre_net_diags {
        if d.severity == Severity::Error {
            pre_errors += 1;
        }
    }

    if pre_errors > 0 && !matches!(args.command, Command::Lint | Command::Test) {
        for d in &pre_net_diags {
            eprintln!("{}\n", d.render(&dsl_source));
        }
        eprintln!(
            "✗ Compile-time syntax/static check failed with {} error(s).",
            pre_errors
        );
        return Ok(true);
    }

    if matches!(
        args.command,
        Command::Build | Command::Bundle | Command::Capsule | Command::Check | Command::Publish
    ) {
        println!(
            "✓ [1/3] Compile-time syntax & schema verified (`{}` + {} prelude(s) + {} manuscript file(s))",
            file_str,
            plan.preludes.len(),
            index
                .file_sources
                .keys()
                .filter(|k| !k.starts_with("prelude:") && !k.starts_with("fragment:"))
                .count()
        );
        if index.cas_report.total_checks() > 0 || index.formal_coverage.formalized_items > 0 {
            println!("✓ [2/3] Symbolic CAS (@verify) & Multi-Prover Formalization (@formal):");
            if index.cas_report.total_checks() > 0 {
                println!(
                    "  • Symbolic CAS: {}/{} compile-time verification(s) passed",
                    index.cas_report.passed_checks(),
                    index.cas_report.total_checks()
                );
                for r in &index.cas_report.results {
                    let icon = if r.passed { "✓" } else { "✗" };
                    println!(
                        "    ├─ [{} {:<8}] {}.{} -> {}",
                        icon, r.category, r.suite_name, r.check_name, r.detail
                    );
                }
            }
            if index.formal_coverage.formalized_items > 0 {
                let cov = &index.formal_coverage;
                println!("  • {}", cov.summary_line());
                for (i, fb) in cov.bindings_list.iter().enumerate() {
                    let branch = if i + 1 == cov.bindings_list.len() {
                        "└─"
                    } else {
                        "├─"
                    };
                    let axioms = if fb.axioms.is_empty() {
                        String::new()
                    } else {
                        format!(" [axioms: {}]", fb.axioms.join(", "))
                    };
                    println!(
                        "    {} [{:<12}] {:<18} -> {:<48} ({} {}){axioms}",
                        branch,
                        fb.prover.display_name(),
                        fb.label,
                        fb.decl,
                        fb.status.badge_icon(),
                        fb.status.as_str()
                    );
                }
            }
            if let Some(ref report_path) = args.formal_report {
                write_formal_report_file(report_path, &index, &plan, &dsl_source)?;
            }
        }
    }

    if args.command == Command::Fmt {
        let report = run_project_formatter(&args.file, &program, &plan, base_dir, args.check_fmt)
            .map_err(|d| (d, dsl_source.clone()))?;
        let changed = report.changed_count();
        println!(
            "✓ kollyx fmt {} ({} file(s) scanned, {} {}):",
            if args.check_fmt {
                "(--check)"
            } else {
                "completed"
            },
            report.files.len(),
            changed,
            if args.check_fmt {
                "need formatting"
            } else {
                "reformatted"
            }
        );
        for f in &report.files {
            let badge = if f.changed {
                if args.check_fmt {
                    "✗ WOULD FORMAT"
                } else {
                    "✓ FORMATTED   "
                }
            } else {
                "• UNCHANGED   "
            };
            println!(
                "  {} [{:<3}] {:<36} ({} lines)",
                badge, f.kind, f.display_path, f.formatted_lines
            );
        }
        return Ok(args.check_fmt && changed > 0);
    }

    if args.command == Command::Lint {
        return run_lint_command(
            args,
            &program,
            &plan,
            &index,
            &file_str,
            &dsl_source,
            base_dir,
        );
    }

    if args.command == Command::Test {
        return run_test_command(
            args,
            &program,
            &plan,
            &index,
            &pre_net_diags,
            &file_str,
            &dsl_source,
            base_dir,
        );
    }

    let mut all_diags = pre_net_diags;

    let should_probe_urls = args.online
        && matches!(
            args.command,
            Command::Build | Command::Check | Command::Urls | Command::Lock
        );

    if should_probe_urls {
        let manuscript_urls: Vec<_> = index
            .urls
            .iter()
            .map(|u| {
                (
                    u.value.clone(),
                    u.file.clone(),
                    u.span,
                    index.file_sources.get(&u.file).cloned(),
                )
            })
            .collect();
        let probe_targets = collect_plan_urls(&plan, &file_str, manuscript_urls);
        println!(
            "Probing {} endpoint(s) from `{}` in parallel...\n",
            probe_targets.len(),
            file_str
        );
        let (probe_results, url_diags) = check_urls_online(&probe_targets);

        println!(
            "  {:<10} {:<30} {:<10} {:<9} {:<8} ENDPOINT",
            "STATUS", "ORIGIN", "HTTP", "LATENCY", "TRIES"
        );
        println!("  {}", "─".repeat(98));
        for r in &probe_results {
            let status_badge = if r.online {
                "✓ ONLINE"
            } else {
                "✗ OFFLINE"
            };
            let http_str = if r.http_code == 0 {
                "ERR".to_string()
            } else {
                format!("{}", r.http_code)
            };
            let tries_str = format!("{}/{}", r.attempts, r.target.max_retries);
            println!(
                "  {:<10} {:<30} {:<10} {:>6} ms {:<8} {} -> {}",
                status_badge,
                r.target.role.label(),
                http_str,
                r.elapsed_ms,
                tries_str,
                r.target.display_ref,
                r.effective_url
            );
        }
        println!();
        all_diags.extend(url_diags);
    }

    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    for d in &all_diags {
        match d.severity {
            Severity::Error => error_count += 1,
            Severity::Warning => warning_count += 1,
            Severity::Note => {}
        }
        if args.command != Command::Graph {
            eprintln!("{}\n", d.render(&dsl_source));
        }
    }

    match args.command {
        Command::Lock => {
            if error_count > 0 {
                eprintln!(
                    "✗ Lock aborted due to {} error(s) (all URLs must be online).",
                    error_count
                );
                return Ok(true);
            }
            if write_lock {
                let _ = resolve_plan(&plan, &dsl_source, &file_str, base_dir, true);
            }
            println!(
                "✓ Resolved {} scientific sources and {} formal proof sets -> kollyx.lock",
                resolution.lockfile.sources.len(),
                resolution.lockfile.formal_sets.len()
            );
        }
        Command::Check | Command::Urls => {
            if args.command == Command::Check && !plan.formal_sets.is_empty() {
                let prover_results =
                    verify_formal_provers(&plan, base_dir).map_err(|d| (d, dsl_source.clone()))?;
                let mut any_real_artifacts = false;
                for pr in &prover_results {
                    match &pr.status {
                        ProverRunStatus::NativeVerified => println!(
                            "  • @formal `{}` [Kollyx]: ✓ checked {} binding(s) with the native kernel",
                            pr.formal_name,
                            pr.binding_hashes.len()
                        ),
                        ProverRunStatus::Verified {
                            command,
                            artifact_count,
                            combined_blake3,
                        } => {
                            any_real_artifacts = true;
                            println!(
                                "  • @formal `{}` [{}]: ✓ `{}` verified {} artifact(s) (olean_blake3={})",
                                pr.formal_name,
                                pr.prover.display_name(),
                                command,
                                artifact_count,
                                &combined_blake3[..16]
                            );
                        }
                        ProverRunStatus::ArtifactsCached {
                            artifact_count,
                            combined_blake3,
                        } => {
                            any_real_artifacts = true;
                            println!(
                                "  • @formal `{}` [{}]: ✓ hashed {} pre-built artifact(s) (olean_blake3={})",
                                pr.formal_name,
                                pr.prover.display_name(),
                                artifact_count,
                                &combined_blake3[..16]
                            );
                        }
                        ProverRunStatus::Skipped(reason) => {
                            println!(
                                "  • @formal `{}` [{}]: skipped ({})",
                                pr.formal_name,
                                pr.prover.display_name(),
                                reason
                            );
                        }
                    }
                }
                if any_real_artifacts && write_lock {
                    let _ = resolve_plan(&plan, &dsl_source, &file_str, base_dir, true);
                }
            }
            println!(
                "✓ kollyx {} completed: {} theorems/equations indexed, {} citations verified, {} formal bindings linked ({} errors, {} warnings)",
                if args.command == Command::Urls {
                    "urls"
                } else {
                    "check"
                },
                index.items.len(),
                index.citations.len(),
                plan.formal_sets
                    .values()
                    .map(|f| f.bindings.len())
                    .sum::<usize>(),
                error_count,
                warning_count
            );
        }
        Command::Syntax => {
            println!(
                "✓ Compile-time syntax & schema check passed:\n  \
                  • DSL specification: `{}` ({} statement(s), {} target(s) type-checked)\n  \
                  • LaTeX preludes:    {} block(s) verified\n  \
                  • Manuscript files:  {} file(s) verified ({} math/theorem block(s), {} error(s))",
                file_str,
                program.statements.len(),
                plan.targets.len(),
                plan.preludes.len(),
                index
                    .file_sources
                    .keys()
                    .filter(|k| !k.starts_with("prelude:") && !k.starts_with("fragment:"))
                    .count(),
                index.items.len(),
                error_count
            );
        }
        Command::Graph => match args.graph_format.as_str() {
            "dot" => print!("{}", index.to_dot()),
            "json" => print!("{}", index.to_json()),
            _ => print!("{}", index.to_mermaid()),
        },
        Command::Bundle => {
            if error_count > 0 {
                eprintln!(
                    "✗ ArXiv bundle aborted due to {} error(s): all static and symbolic checks must pass first.",
                    error_count
                );
                return Ok(true);
            }
            let bundle_opts = BundleOptions {
                arxiv_mode: args.arxiv,
                anonymize: args.anonymize,
                target_filter: args.target.clone(),
                output_path: args.output.clone(),
            };
            let reports = bundle_project(&plan, &index, &resolution, base_dir, &bundle_opts)
                .map_err(|d| (d, dsl_source.clone()))?;

            let mut bundle_errors = 0usize;
            for rep in &reports {
                for d in &rep.diagnostics {
                    if d.severity == Severity::Error {
                        bundle_errors += 1;
                    }
                    eprintln!("{}\n", d.render(&dsl_source));
                }
            }
            if bundle_errors > 0 {
                eprintln!(
                    "✗ ArXiv/Journal compliance audit failed with {} error(s).",
                    bundle_errors
                );
                return Ok(true);
            }

            for rep in &reports {
                println!(
                    "✓ [3/3] ArXiv / Journal Submission Bundle packaged for `{}` -> {}",
                    rep.target_name,
                    rep.archive_path.display()
                );
                println!(
                    "  • Flattened Input Files:   {} `.tex`/`.md` file(s) merged into `ms.tex` (`\\pdfoutput=1`)",
                    rep.flattened_files_count
                );
                println!(
                    "  • Sanitized Comments:      {} comment(s) stripped ({} private `% TODO`/`FIXME` removed)",
                    rep.stripped_comments_count, rep.stripped_todos_count
                );
                println!(
                    "  • Static Bibliography:     {} `.bib` entry/entries inlined into `ms.tex` + `ms.bbl`",
                    rep.inlined_bib_entries
                );
                println!(
                    "  • ArXiv Policy Audit:      PASSED (0 forbidden packages, 0 `\\write18` shell escapes, 0 absolute paths)"
                );
                println!(
                    "  • Double-Blind Anonymize:  {}",
                    if rep.anonymized {
                        "ACTIVE (authors masked, acknowledgments stripped, 0 identity leaks)"
                    } else {
                        "OFF (pass `--anonymize` for double-blind journal review)"
                    }
                );
                println!(
                    "  • Archive Contents ({} bytes GZIP / POSIX USTAR):",
                    rep.archive_size_bytes
                );
                for (i, f) in rep.files.iter().enumerate() {
                    let branch = if i + 1 == rep.files.len() {
                        "└─"
                    } else {
                        "├─"
                    };
                    println!(
                        "    {} {:<32} ({:>5} bytes) — {}",
                        branch, f.archive_path, f.size_bytes, f.role
                    );
                }
            }
        }
        Command::Capsule => {
            if error_count > 0 {
                eprintln!(
                    "✗ Capsule aborted due to {} error(s): all static and symbolic checks must pass first.",
                    error_count
                );
                return Ok(true);
            }
            let signing_key = if let Some(key_path) = &args.signing_key {
                Some(load_pqc_secret_key(key_path).map_err(|d| (d, dsl_source.clone()))?)
            } else {
                let default_key = default_pqc_key_dir(base_dir).join("slh-dsa-128s.key");
                if default_key.exists() {
                    Some(load_pqc_secret_key(&default_key).map_err(|d| (d, dsl_source.clone()))?)
                } else {
                    None
                }
            };
            let cap_opts = CapsuleOptions {
                target_filter: args.target.clone(),
                output_path: args.output.clone(),
                signing_key,
            };
            let rep = build_reproducibility_capsule(
                &args.file,
                &plan,
                &index,
                &resolution,
                base_dir,
                &cap_opts,
            )
            .map_err(|d| (d, dsl_source.clone()))?;
            println!(
                "✓ [3/3] Reproducibility Capsule packaged for {}@{} ({} bytes, {} file(s))",
                rep.project_name,
                rep.version,
                rep.archive_size_bytes,
                rep.files.len() + 1
            );
            println!("  • Archive:   {}", rep.archive_path.display());
            if let Some(sp) = &rep.signature_path {
                println!("  • Sidecar:   {}", sp.display());
            }
            println!("  • BLAKE3:    {}", rep.blake3);
            println!("  • SHA-256:   {}", rep.sha256);
            if let (Some(alg), Some(kid)) = (&rep.pqc_alg, &rep.pqc_key_id) {
                println!("  • PQC Sig:   {} (key {})", alg, kid);
            } else {
                println!("  • PQC Sig:   unsigned (run `kollyx keygen` to sign capsules)");
            }
        }
        Command::Publish => {
            if error_count > 0 {
                eprintln!(
                    "✗ Publish aborted due to {} error(s): all static and symbolic checks must pass first.",
                    error_count
                );
                return Ok(true);
            }
            let reg = KpmRegistry::parse(
                args.registry
                    .as_deref()
                    .or_else(|| plan.package.as_ref().and_then(|p| p.registry.as_deref())),
                base_dir,
            );
            let mut mirror_regs = Vec::new();
            for m in &args.mirrors {
                mirror_regs.push(KpmRegistry::parse(Some(m), base_dir));
            }
            if let Some(pkg) = &plan.package {
                for m in &pkg.mirrors {
                    mirror_regs.push(KpmRegistry::parse(Some(m), base_dir));
                }
            }
            let kind_override = args.pkg_kind.as_deref().map(PackageKind::parse);
            let signing_key = if let Some(key_path) = &args.signing_key {
                Some(load_pqc_secret_key(key_path).map_err(|d| (d, dsl_source.clone()))?)
            } else {
                let default_key = default_pqc_key_dir(base_dir).join("slh-dsa-128s.key");
                if default_key.exists() {
                    Some(load_pqc_secret_key(&default_key).map_err(|d| (d, dsl_source.clone()))?)
                } else {
                    None
                }
            };
            let mut encrypt_for = Vec::new();
            for pub_p in &args.encrypt_for {
                encrypt_for
                    .push(load_ml_kem_public_key(pub_p).map_err(|d| (d, dsl_source.clone()))?);
            }
            if args.private_pkg {
                let own_pub = default_pqc_key_dir(base_dir).join("ml-kem-768.pub");
                encrypt_for
                    .push(load_ml_kem_public_key(&own_pub).map_err(|d| (d, dsl_source.clone()))?);
            }
            let opts = PublishOptions {
                kind_override,
                registry: reg,
                mirrors: mirror_regs,
                token: args.token.clone(),
                signing_key,
                encrypt_for,
                hash_alg: args.hash_alg,
                dry_run: args.dry_run,
            };
            let rep = publish_project(&args.file, &plan, &index, &resolution, base_dir, &opts)
                .map_err(|d| (d, dsl_source.clone()))?;
            println!(
                "✓ [3/3] {} [{}] {}@{} ({} bytes, {} file(s))",
                if rep.dry_run {
                    "Packaged (dry-run)"
                } else {
                    "Published"
                },
                rep.entry.kind,
                rep.entry.name,
                rep.entry.version,
                rep.entry.size_bytes,
                rep.files_included.len()
            );
            println!("  • Archive:   {}", rep.archive_path.display());
            println!("  • Registry:  {}", rep.registry_display);
            for (m_disp, m_res) in &rep.mirror_results {
                match m_res {
                    Ok(()) => println!("  • Mirror ✓:  {}", m_disp),
                    Err(e) => println!("  • Mirror ✗:  {} ({})", m_disp, e),
                }
            }
            println!("  • BLAKE3:    {}", rep.entry.blake3);
            if let Some(sha) = &rep.entry.sha256 {
                println!("  • SHA-256:   {}", sha);
            }
            if let Some(alg) = &rep.entry.pqc_alg {
                println!("  • PQC Sig:   {} (signed)", alg);
            }
            if rep.entry.encrypted {
                println!(
                    "  • Encrypted: {} ({} recipient(s))",
                    rep.entry.kem_alg.as_deref().unwrap_or("ML-KEM-768"),
                    rep.entry.kem_recipients.len()
                );
            }
            println!(
                "  • Proofs:    Formalization Coverage {}% | CAS {}/{}",
                rep.entry.formal_coverage_pct, rep.entry.cas_passed, rep.entry.cas_total
            );
        }
        Command::Build => {
            if error_count > 0 {
                eprintln!(
                    "✗ Build aborted due to {} error(s): all URLs and static checks must pass before emitting artifacts.",
                    error_count
                );
                return Ok(true);
            }
            if write_lock {
                let _ = resolve_plan(&plan, &dsl_source, &file_str, base_dir, true);
            }
            let artifacts =
                compile_all_targets(&plan, &index, &resolution, base_dir, args.target.as_deref())
                    .map_err(|d| (d, dsl_source.clone()))?;

            println!(
                "✓ Kollyx build succeeded ({} artifacts emitted, anonymize={}, solutions={}):",
                artifacts.len(),
                args.anonymize,
                args.solutions
            );
            for art in &artifacts {
                println!(
                    "  • [{:<18}] {} -> {}",
                    art.kind,
                    art.target_name,
                    art.path.display()
                );
            }
        }
        Command::Help
        | Command::Pdf
        | Command::Prove
        | Command::Lsp
        | Command::Lint
        | Command::Test
        | Command::Fmt
        | Command::Watch
        | Command::Init
        | Command::Doc
        | Command::Install
        | Command::Outdated
        | Command::Update
        | Command::Audit
        | Command::Info
        | Command::Search
        | Command::Yank
        | Command::Registry
        | Command::Keygen
        | Command::Trust
        | Command::Login
        | Command::Logout
        | Command::DataLock
        | Command::Diff
        | Command::Doctor
        | Command::Cite
        | Command::UnitTest => unreachable!(),
    }

    Ok(error_count > 0)
}

/// `kollyx prove file.kxp`: elaborates every declaration and re-checks it in
/// the native kernel; prints what was checked and the axioms each one uses.
fn run_data_lock(
    program: &klx_syntax::Program,
    dsl_source: &str,
    klx_path: &Path,
    file_str: &str,
    base_dir: &Path,
) -> Result<Option<String>, (Diagnostic, String)> {
    let mut eval = Evaluator::new(EvalContext::default(), base_dir, file_str);
    let mut edits: Vec<(usize, usize, String, String, String)> = Vec::new();
    let canon_base = fs::canonicalize(base_dir).map_err(|e| {
        (
            Diagnostic::error(
                "E0501",
                file_str,
                Span::NONE,
                format!(
                    "cannot resolve base directory `{}`: {}",
                    base_dir.display(),
                    e
                ),
            ),
            dsl_source.to_string(),
        )
    })?;

    for stmt in &program.statements {
        if let klx_syntax::Stmt::Data(db) = stmt {
            for entry in &db.entries {
                let rel_path = eval
                    .eval_expr(&entry.path)
                    .map_err(|d| (d, dsl_source.to_string()))?
                    .as_string();
                let rel = Path::new(&rel_path);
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
                    return Err((
                        Diagnostic::error(
                            "E0501",
                            file_str,
                            entry.span,
                            format!(
                                "data entry `{}.{}` rejected escaping path `{}`",
                                db.name, entry.id, rel_path
                            ),
                        ),
                        dsl_source.to_string(),
                    ));
                }
                let canon_full = fs::canonicalize(canon_base.join(rel)).map_err(|e| {
                    (
                        Diagnostic::error(
                            "E0501",
                            file_str,
                            entry.span,
                            format!(
                                "data entry `{}.{}` could not resolve `{}`: {}",
                                db.name, entry.id, rel_path, e
                            ),
                        ),
                        dsl_source.to_string(),
                    )
                })?;
                if !canon_full.starts_with(&canon_base) {
                    return Err((
                        Diagnostic::error(
                            "E0501",
                            file_str,
                            entry.span,
                            format!(
                                "data entry `{}.{}` path `{}` escapes project directory",
                                db.name, entry.id, rel_path
                            ),
                        ),
                        dsl_source.to_string(),
                    ));
                }
                let bytes = fs::read(&canon_full).map_err(|e| {
                    (
                        Diagnostic::error(
                            "E0501",
                            file_str,
                            entry.span,
                            format!(
                                "data entry `{}.{}` could not read `{}`: {}",
                                db.name, entry.id, rel_path, e
                            ),
                        ),
                        dsl_source.to_string(),
                    )
                })?;
                let actual = klx_eval::blake3::blake3_hex(&bytes);
                let slice = &dsl_source[entry.span.start..entry.span.end];
                if let Some(pos) = slice.find("!blake3(") {
                    let after = &slice[pos + "!blake3(".len()..];
                    if let Some(q1) = after.find('"') {
                        let rest = &after[q1 + 1..];
                        if let Some(q2) = rest.find('"') {
                            let abs_start = entry.span.start + pos + "!blake3(".len() + q1 + 1;
                            let abs_end = abs_start + q2;
                            if dsl_source[abs_start..abs_end] != actual {
                                edits.push((
                                    abs_start,
                                    abs_end,
                                    actual.clone(),
                                    format!("{}.{}", db.name, entry.id),
                                    rel_path,
                                ));
                            }
                        }
                    }
                } else if let Some(semi) = slice.rfind(';') {
                    let abs_pos = entry.span.start + semi;
                    edits.push((
                        abs_pos,
                        abs_pos,
                        format!(" !blake3(\"{actual}\")"),
                        format!("{}.{}", db.name, entry.id),
                        rel_path,
                    ));
                }
            }
        }
    }

    if edits.is_empty() {
        println!("✓ All `data` BLAKE3 hashes in `{file_str}` are up to date.");
        return Ok(None);
    }

    edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut updated = dsl_source.to_string();
    for (start, end, rep, qualified, rel_path) in &edits {
        updated.replace_range(*start..*end, rep);
        println!("✓ updated `{qualified}` (`{rel_path}`)");
    }
    fs::write(klx_path, &updated).map_err(|e| {
        (
            Diagnostic::file_error("E0000", klx_path, &e),
            dsl_source.to_string(),
        )
    })?;
    Ok(Some(updated))
}

struct StructuredDiag {
    code: String,
    level: &'static str,
    file: String,
    line: usize,
    column: usize,
    message: String,
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn offset_to_line_col(src: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(src.len());
    let prefix = &src[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix
        .rsplit('\n')
        .next()
        .map(|l| l.chars().count() + 1)
        .unwrap_or(1);
    (line, col)
}

fn structured_from_diag(d: &Diagnostic, fallback_src: &str) -> StructuredDiag {
    let src = d.source_override.as_deref().unwrap_or(fallback_src);
    let (line, column) = if d.span == Span::NONE {
        (1, 1)
    } else {
        offset_to_line_col(src, d.span.start)
    };
    let level = match d.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    };
    StructuredDiag {
        code: d.code.to_string(),
        level,
        file: d.file.replace('\\', "/"),
        line,
        column,
        message: d.message.clone(),
    }
}

fn render_diagnostics_json(tool: &str, items: &[StructuredDiag], ok: bool) -> String {
    let mut out = format!(
        "{{\"tool\":\"{}\",\"ok\":{},\"diagnostics\":[",
        json_escape(tool),
        ok
    );
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"code\":\"{}\",\"level\":\"{}\",\"file\":\"{}\",\"line\":{},\"column\":{},\"message\":\"{}\"}}",
            json_escape(&it.code),
            it.level,
            json_escape(&it.file),
            it.line,
            it.column,
            json_escape(&it.message)
        ));
    }
    out.push_str("]}\n");
    out
}

fn render_diagnostics_sarif(tool: &str, items: &[StructuredDiag]) -> String {
    let mut out = format!(
        "{{\"$schema\":\"https://json.schemastore.org/sarif-2.1.0.json\",\"version\":\"2.1.0\",\"runs\":[{{\"tool\":{{\"driver\":{{\"name\":\"{}\"}}}},\"results\":[",
        json_escape(tool)
    );
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"ruleId\":\"{}\",\"level\":\"{}\",\"message\":{{\"text\":\"{}\"}},\"locations\":[{{\"physicalLocation\":{{\"artifactLocation\":{{\"uri\":\"{}\"}},\"region\":{{\"startLine\":{},\"startColumn\":{}}}}}}}]}}",
            json_escape(&it.code),
            it.level,
            json_escape(&it.message),
            json_escape(&it.file),
            it.line.max(1),
            it.column.max(1)
        ));
    }
    out.push_str("]}]}\n");
    out
}

fn probe_tool(bin: &str, arg: &str) -> Option<String> {
    let out = std::process::Command::new(bin).arg(arg).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().next().unwrap_or("").trim().to_string();
    if line.is_empty() {
        Some("available".to_string())
    } else {
        Some(line)
    }
}

fn run_doctor_command(args: &CliArgs) -> Result<bool, (Diagnostic, String)> {
    println!("kollyx doctor — environment & project diagnostics");
    let klx_ok = args.file.exists();
    println!(
        "  • Project spec (`{}`): {}",
        args.file.display(),
        if klx_ok { "found" } else { "not found" }
    );
    let cache_dir = klx_proof::proof_cache_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "unavailable".to_string());
    println!("  • Native kernel (`klx-kernel` / `klx-proof`): ready (cache: {cache_dir})");
    for (label, bin, flag) in [
        ("Lean 4 (`lean`)", "lean", "--version"),
        ("Coq/Rocq (`coqc`)", "coqc", "--version"),
        ("Isabelle (`isabelle`)", "isabelle", "version"),
        ("LaTeX (`pdflatex`)", "pdflatex", "--version"),
        ("Python (`python`)", "python", "--version"),
    ] {
        match probe_tool(bin, flag) {
            Some(ver) => println!("  • {label}: {ver}"),
            None => println!("  • {label}: not found on PATH"),
        }
    }
    Ok(false)
}

fn run_prove_command(args: &CliArgs) -> Result<bool, (Diagnostic, String)> {
    let file = args.file.display().to_string();
    let mut options = klx_proof::ProveOptions::default();
    if args.no_cache {
        options.use_cache = false;
    }
    match klx_proof::check_file_with(&args.file, options) {
        Ok(checked) => {
            let visible_warnings: Vec<_> = checked
                .warnings
                .iter()
                .filter(|w| {
                    !args
                        .allowed_lints
                        .contains(&w.warning.code.to_ascii_uppercase())
                })
                .collect();
            let aborted = args.strict && !visible_warnings.is_empty();
            if matches!(args.output_format.as_str(), "json" | "sarif") {
                let items: Vec<StructuredDiag> = visible_warnings
                    .iter()
                    .map(|w| {
                        let (line, column) = offset_to_line_col(&w.text, w.warning.span.start);
                        StructuredDiag {
                            code: w.warning.code.to_string(),
                            level: if args.strict { "error" } else { "warning" },
                            file: w.path.to_string_lossy().replace('\\', "/"),
                            line,
                            column,
                            message: w.warning.message.clone(),
                        }
                    })
                    .collect();
                if args.output_format == "sarif" {
                    print!("{}", render_diagnostics_sarif("kollyx prove", &items));
                } else {
                    print!(
                        "{}",
                        render_diagnostics_json("kollyx prove", &items, !aborted)
                    );
                }
                return Ok(aborted);
            }
            for decl in &checked.declarations {
                let kind = match decl.kind {
                    klx_proof::DeclKind::Inductive => "data",
                    klx_proof::DeclKind::Def => "define",
                    klx_proof::DeclKind::Theorem => "claim",
                    klx_proof::DeclKind::Axiom => "assume",
                    klx_proof::DeclKind::Primitive => "primitive",
                };
                let axioms = if decl.axioms.is_empty() {
                    "no axioms".to_string()
                } else {
                    format!("axioms: {}", decl.axioms.join(", "))
                };
                println!("  ✓ {kind:<9} {:<24} ({axioms})", decl.name);
            }
            for w in &visible_warnings {
                eprintln!("{w}\n");
            }
            if aborted {
                eprintln!(
                    "✗ kollyx prove: {} declaration(s) in `{file}` checked, but aborted due to {} warning(s) under `--strict`",
                    checked.declarations.len(),
                    visible_warnings.len()
                );
                return Ok(true);
            }
            if visible_warnings.is_empty() {
                println!(
                    "✓ kollyx prove: {} declaration(s) in `{file}` checked by the native kernel",
                    checked.declarations.len()
                );
            } else {
                println!(
                    "✓ kollyx prove: {} declaration(s) in `{file}` checked by the native kernel ({} warning(s))",
                    checked.declarations.len(),
                    visible_warnings.len()
                );
            }
            Ok(false)
        }
        Err(error) => {
            eprintln!("{error}");
            eprintln!(
                "
✗ kollyx prove: {} error(s) in `{file}`; {} declaration(s) checked",
                error.count(),
                error.declarations.len()
            );
            Ok(true)
        }
    }
}

/// The registry `kollyx login`/`logout` act on, resolved like `kollyx publish`:
/// `--registry`, then `package.registry` in `kollyx.klx`, then `KOLLYX_REGISTRY`,
/// then the public Vellyum registry. Tokens only apply to HTTP registries.
fn token_registry(args: &CliArgs) -> Result<String, Diagnostic> {
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let from_project = || -> Option<String> {
        let path = locate_klx_file(args).ok()?;
        let canon = fs::canonicalize(&path).ok()?;
        let source = fs::read_to_string(&canon).ok()?;
        let file = path.to_string_lossy().to_string();
        let program = parse_str(&source, &file).ok()?;
        let base = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let ctx = EvalContext {
            offline: true,
            defines: args.defines.clone(),
            ..EvalContext::from_profile(SecurityProfile::Untrusted)
        };
        let plan = Evaluator::new(ctx, base, &file)
            .eval_program(&program)
            .ok()?;
        plan.package.and_then(|p| p.registry)
    };
    let raw = args.registry.clone().or_else(from_project);
    match KpmRegistry::parse(raw.as_deref(), &cwd) {
        KpmRegistry::RemoteHttp(url) => Ok(url),
        KpmRegistry::LocalDir(dir) => Err(Diagnostic::error(
            "E0996",
            "kollyx login",
            Span::NONE,
            format!(
                "`{}` is a local registry directory; tokens are only sent to HTTP registries",
                dir.display()
            ),
        )
        .with_hint(
            "pass the registry URL, e.g. `kollyx login --registry https://registry.example.org`",
        )),
    }
}

fn run_init_command(args: &CliArgs) -> Result<bool, (Diagnostic, String)> {
    let raw_tmpl = args.init_template.as_deref().unwrap_or("paper");
    let template = parse_template_checked(raw_tmpl).map_err(|d| (d, String::new()))?;
    let journal = match &args.journal {
        Some(j) => parse_journal_checked(j).map_err(|d| (d, String::new()))?,
        None => template.default_journal(),
    };
    let target_dir = args
        .init_dir
        .clone()
        .or_else(|| args.output.clone())
        .unwrap_or_else(|| PathBuf::from("."));

    let opts = InitOptions {
        template,
        journal,
        target_dir,
        title: args.title.clone(),
        author: args.author.clone(),
        force: args.force,
    };

    let report = scaffold_project(&opts).map_err(|d| (d, String::new()))?;

    println!(
        "✓ Initialized Kollyx `{}` project (journal preset: `{}`) in `{}`",
        report.template.as_str(),
        report.journal.as_str(),
        report.target_dir.display()
    );
    println!("  • Template: {}", report.template.description());
    println!("  • Generated {} project file(s):", report.files.len());
    for (i, f) in report.files.iter().enumerate() {
        let branch = if i + 1 == report.files.len() {
            "└─"
        } else {
            "├─"
        };
        println!(
            "    {} {:<28} ({:>4} bytes) — {}",
            branch, f.rel_path, f.size_bytes, f.role
        );
    }
    println!("\nNext steps:");
    if report.target_dir != Path::new(".") {
        println!("  cd {}", report.target_dir.display());
    }
    println!("  kollyx build --offline");
    println!("  kollyx watch --serve");

    Ok(false)
}

/// Builds a registry-only manifest from `name@req` dependency labels.
fn transitive_manifest(labels: &[String]) -> DependencyManifest {
    let mut m = DependencyManifest::default();
    for label in labels {
        let (n, req_opt) = split_pkg_name_and_req(label);
        let req = req_opt.unwrap_or("*");
        if !n.is_empty() {
            m.dependencies
                .insert(n.to_string(), DependencySource::Registry(req.to_string()));
        }
    }
    m
}

fn collect_klx_sources_recursive(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                ".kollyx" | "target" | ".git" | "node_modules" | "docs"
            ) {
                continue;
            }
            collect_klx_sources_recursive(root, &path, out);
        } else if path.extension().is_some_and(|ext| ext == "klx")
            && let Ok(bytes) = fs::read(&path)
        {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, bytes));
        }
    }
}

fn run_doc_command(
    args: &CliArgs,
    plan: &klx_eval::BuildPlan,
    base_dir: &Path,
    file_str: &str,
) -> Result<bool, (Diagnostic, String)> {
    let project = plan
        .package
        .as_ref()
        .map(|p| p.name.as_str())
        .unwrap_or_else(|| {
            Path::new(file_str)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("kollyx")
        });

    let mut klx_sources = Vec::new();
    collect_klx_sources_recursive(base_dir, base_dir, &mut klx_sources);
    if klx_sources.is_empty()
        && let Ok(bytes) = fs::read(file_str)
    {
        let rel = Path::new(file_str)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("kollyx.klx")
            .to_string();
        klx_sources.push((rel, bytes));
    }

    if let Some(out) = &args.output
        && out.extension().is_some_and(|ext| ext == "md")
    {
        let md = render_project_docs_markdown(plan, project);
        if let Some(parent) = out.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(out, md.as_bytes())
            .map_err(|e| (Diagnostic::file_error("E0960", out, &e), String::new()))?;
        let documented = plan.item_docs.iter().filter(|d| d.doc.is_some()).count();
        println!(
            "✓ kollyx doc: wrote {} ({}/{} items documented)",
            out.display(),
            documented,
            plan.item_docs.len()
        );
        return Ok(run_and_print_doctests(args, base_dir, &klx_sources));
    }

    let docs = generate_package_docs_markdown(plan, project, &klx_sources);
    let out_dir = args.output.clone().unwrap_or_else(|| base_dir.join("docs"));

    for (doc_rel, bytes) in &docs {
        let rel = doc_rel.strip_prefix("docs/").unwrap_or(doc_rel);
        let target_path = out_dir.join(rel);
        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| (Diagnostic::file_error("E0960", parent, &e), String::new()))?;
        }
        fs::write(&target_path, bytes).map_err(|e| {
            (
                Diagnostic::file_error("E0960", &target_path, &e),
                String::new(),
            )
        })?;
    }

    let documented = plan.item_docs.iter().filter(|d| d.doc.is_some()).count();
    println!(
        "✓ kollyx doc: generated {} file(s) in {} ({} .klx source(s), {}/{} items documented)",
        docs.len(),
        out_dir.display(),
        klx_sources.len(),
        documented,
        plan.item_docs.len()
    );
    Ok(run_and_print_doctests(args, base_dir, &klx_sources))
}

fn run_and_print_doctests(
    args: &CliArgs,
    base_dir: &Path,
    klx_sources: &[(String, Vec<u8>)],
) -> bool {
    if args.no_test {
        return false;
    }
    let report = run_doctests(base_dir, klx_sources);
    if report.total == 0 {
        return false;
    }
    println!("\nrunning {} doctest(s)", report.total);
    for res in &report.results {
        match &res.outcome {
            DoctestOutcome::Passed => println!(
                "test {} (line {}) - doctest #{} ... ok",
                res.case.file, res.case.line, res.case.index
            ),
            DoctestOutcome::Ignored => println!(
                "test {} (line {}) - doctest #{} ... ignored",
                res.case.file, res.case.line, res.case.index
            ),
            DoctestOutcome::Failed(err) => eprintln!(
                "test {} (line {}) - doctest #{} ... FAILED\n  {}",
                res.case.file, res.case.line, res.case.index, err
            ),
        }
    }
    let status = if report.failed == 0 { "ok" } else { "FAILED" };
    println!(
        "doctest result: {}. {} passed; {} failed; {} ignored",
        status, report.passed, report.failed, report.ignored
    );
    report.failed > 0
}

#[allow(clippy::too_many_arguments)]
fn run_test_command(
    args: &CliArgs,
    program: &klx_syntax::Program,
    plan: &klx_eval::BuildPlan,
    index: &klx_analyze::DocumentIndex,
    pre_net_diags: &[Diagnostic],
    file_str: &str,
    dsl_source: &str,
    base_dir: &Path,
) -> Result<bool, (Diagnostic, String)> {
    println!("kollyx test — `{}`", file_str);

    // 1. Static checks (+ optional online URL probes & strict lint)
    let mut static_diags: Vec<Diagnostic> = pre_net_diags.to_vec();
    if args.online {
        let manuscript_urls: Vec<_> = index
            .urls
            .iter()
            .map(|u| {
                (
                    u.value.clone(),
                    u.file.clone(),
                    u.span,
                    index.file_sources.get(&u.file).cloned(),
                )
            })
            .collect();
        let probe_targets = collect_plan_urls(plan, file_str, manuscript_urls);
        let (_, url_diags) = check_urls_online(&probe_targets);
        static_diags.extend(url_diags);
    }
    let lint_report = run_linter(
        program,
        plan,
        index,
        file_str,
        dsl_source,
        &args.allowed_lints,
    );
    let mut lint_warnings = 0usize;
    let mut lint_errors = 0usize;
    for ld in &lint_report.diagnostics {
        let eff_err =
            ld.severity == Severity::Error || (args.strict && ld.severity == Severity::Warning);
        if eff_err {
            lint_errors += 1;
            eprintln!("{}\n", ld.render(dsl_source));
        } else if ld.severity == Severity::Warning {
            lint_warnings += 1;
        }
    }

    let mut static_errors = lint_errors;
    let mut static_warnings = lint_warnings;
    for d in &static_diags {
        match d.severity {
            Severity::Error => {
                static_errors += 1;
                eprintln!("{}\n", d.render(dsl_source));
            }
            Severity::Warning => {
                static_warnings += 1;
                eprintln!("{}\n", d.render(dsl_source));
            }
            Severity::Note => {}
        }
    }
    let static_ok = static_errors == 0;
    println!(
        "  [static]   {} ({} error(s), {} warning(s))",
        if static_ok { "PASS" } else { "FAIL" },
        static_errors,
        static_warnings
    );

    // 2. Doctests
    let mut klx_sources = Vec::new();
    collect_klx_sources_recursive(base_dir, base_dir, &mut klx_sources);
    if klx_sources.is_empty()
        && let Ok(bytes) = fs::read(file_str)
    {
        let rel = Path::new(file_str)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("kollyx.klx")
            .to_string();
        klx_sources.push((rel, bytes));
    }
    let doctest_failed = if args.no_test {
        println!("  [doctests] SKIP (--no-test)");
        false
    } else {
        let rep = run_doctests(base_dir, &klx_sources);
        for res in &rep.results {
            if let DoctestOutcome::Failed(err) = &res.outcome {
                eprintln!(
                    "    FAIL {} (line {}) - doctest #{}: {}",
                    res.case.file, res.case.line, res.case.index, err
                );
            }
        }
        let badge = if rep.failed == 0 { "PASS" } else { "FAIL" };
        println!(
            "  [doctests] {} ({} passed, {} failed, {} ignored)",
            badge, rep.passed, rep.failed, rep.ignored
        );
        rep.failed > 0
    };

    // 3. Symbolic CAS (@verify / @check_eq)
    let cas_total = index.cas_report.total_checks();
    let cas_passed = index.cas_report.passed_checks();
    let cas_ok = cas_passed == cas_total;
    if cas_total == 0 {
        println!("  [cas]      SKIP (no @verify checks)");
    } else {
        for r in &index.cas_report.results {
            if !r.passed {
                eprintln!(
                    "    FAIL [{}] {}.{} -> {}",
                    r.category, r.suite_name, r.check_name, r.detail
                );
            }
        }
        println!(
            "  [cas]      {} ({}/{} checks passed)",
            if cas_ok { "PASS" } else { "FAIL" },
            cas_passed,
            cas_total
        );
    }

    // 4. Formal proofs (@formal: native .kxp kernel / external provers)
    let formal_ok = if plan.formal_sets.is_empty() {
        println!("  [formal]   SKIP (no @formal blocks)");
        true
    } else {
        match verify_formal_provers(plan, base_dir) {
            Ok(results) => {
                let mut verified_sets = 0usize;
                for pr in &results {
                    match &pr.status {
                        ProverRunStatus::NativeVerified => {
                            verified_sets += 1;
                            println!(
                                "    ✓ @formal `{}` [Kollyx]: {} binding(s)",
                                pr.formal_name,
                                pr.binding_hashes.len()
                            );
                        }
                        ProverRunStatus::Verified {
                            command,
                            artifact_count,
                            ..
                        } => {
                            verified_sets += 1;
                            println!(
                                "    ✓ @formal `{}` [{}]: `{}` ({} artifact(s))",
                                pr.formal_name,
                                pr.prover.display_name(),
                                command,
                                artifact_count
                            );
                        }
                        ProverRunStatus::ArtifactsCached { artifact_count, .. } => {
                            verified_sets += 1;
                            println!(
                                "    ✓ @formal `{}` [{}]: {} cached artifact(s)",
                                pr.formal_name,
                                pr.prover.display_name(),
                                artifact_count
                            );
                        }
                        ProverRunStatus::Skipped(reason) => {
                            println!(
                                "    - @formal `{}` [{}]: skipped ({})",
                                pr.formal_name,
                                pr.prover.display_name(),
                                reason
                            );
                        }
                    }
                }
                for fb in &index.formal_coverage.bindings_list {
                    let axioms = if fb.axioms.is_empty() {
                        "no axioms".to_string()
                    } else {
                        format!("axioms: {}", fb.axioms.join(", "))
                    };
                    println!(
                        "      • [{}] {} -> {} ({}; {})",
                        fb.prover.display_name(),
                        fb.label,
                        fb.decl,
                        fb.status.as_str(),
                        axioms
                    );
                }
                if let Some(ref report_path) = args.formal_report {
                    write_formal_report_file(report_path, index, plan, dsl_source)?;
                }
                println!(
                    "  [formal]   PASS ({}/{} set(s) checked)",
                    verified_sets,
                    results.len()
                );
                true
            }
            Err(diag) => {
                eprintln!("{}\n", diag.render(dsl_source));
                println!("  [formal]   FAIL ({})", diag.message);
                false
            }
        }
    };

    let all_ok = static_ok && !doctest_failed && cas_ok && formal_ok;
    if matches!(args.output_format.as_str(), "json" | "sarif") {
        let mut items: Vec<StructuredDiag> = static_diags
            .iter()
            .map(|d| structured_from_diag(d, dsl_source))
            .collect();
        items.extend(
            lint_report
                .diagnostics
                .iter()
                .map(|d| structured_from_diag(d, dsl_source)),
        );
        if args.output_format == "sarif" {
            print!("{}", render_diagnostics_sarif("kollyx test", &items));
        } else {
            print!("{}", render_diagnostics_json("kollyx test", &items, all_ok));
        }
        return Ok(!all_ok);
    }
    println!("\ntest result: {}.", if all_ok { "ok" } else { "FAILED" });
    Ok(!all_ok)
}

fn write_formal_report_file(
    path: &Path,
    index: &klx_analyze::DocumentIndex,
    plan: &klx_eval::BuildPlan,
    dsl_source: &str,
) -> Result<(), (Diagnostic, String)> {
    let is_json = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let content = if is_json {
        index.render_article_report_json(plan)
    } else {
        index.render_article_report_markdown(plan)
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| {
            (
                Diagnostic::file_error("E0971", parent, &e),
                dsl_source.to_string(),
            )
        })?;
    }
    fs::write(path, content.as_bytes()).map_err(|e| {
        (
            Diagnostic::file_error("E0971", path, &e),
            dsl_source.to_string(),
        )
    })?;
    println!("✓ Formal verification report written to {}", path.display());
    Ok(())
}

fn print_lint_rules_table() {
    println!(
        "Kollyx Academic & Mathematical Linter — {} Built-in Rules\n",
        LINT_RULES.len()
    );
    println!(
        "  {:<6} {:<28} {:<20} {:<9} {:<6} SUMMARY",
        "CODE", "NAME", "CATEGORY", "LEVEL", "FIX"
    );
    println!("  {}", "─".repeat(108));
    for r in LINT_RULES {
        let fix_str = if r.auto_fixable { "✓" } else { "—" };
        let lvl = format!("{:?}", r.default_severity);
        println!(
            "  {:<6} {:<28} {:<20} {:<9} {:<6} {}",
            r.code, r.name, r.category, lvl, fix_str, r.summary
        );
    }
    println!("\nRun `kollyx lint --explain <CODE>` for detailed documentation and examples.");
}

fn run_lint_command(
    args: &CliArgs,
    program: &klx_syntax::Program,
    plan: &klx_eval::BuildPlan,
    index: &klx_analyze::DocumentIndex,
    file_str: &str,
    dsl_source: &str,
    base_dir: &Path,
) -> Result<bool, (Diagnostic, String)> {
    let mut report = run_linter(
        program,
        plan,
        index,
        file_str,
        dsl_source,
        &args.allowed_lints,
    );

    if args.fix && !report.fixes.is_empty() {
        let fixed_count = apply_lint_fixes(&report.fixes, base_dir).map_err(|e| {
            (
                Diagnostic::error("E0600", file_str, Span::NONE, e),
                dsl_source.to_string(),
            )
        })?;
        println!(
            "✓ Applied {} automatic lint fix(es) across manuscript files.\n",
            fixed_count
        );

        // Re-analyze and re-lint after applying fixes
        let (new_index, _) =
            analyze_plan(plan, base_dir).map_err(|d| (d, dsl_source.to_string()))?;
        report = run_linter(
            program,
            plan,
            &new_index,
            file_str,
            dsl_source,
            &args.allowed_lints,
        );
    }

    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut notes = 0usize;

    for d in &report.diagnostics {
        match d.severity {
            Severity::Error => errors += 1,
            Severity::Warning => warnings += 1,
            Severity::Note => notes += 1,
        }
    }

    if matches!(args.output_format.as_str(), "json" | "sarif") {
        let items: Vec<StructuredDiag> = report
            .diagnostics
            .iter()
            .map(|d| structured_from_diag(d, dsl_source))
            .collect();
        let failed = errors > 0 || (args.strict && warnings > 0);
        if args.output_format == "sarif" {
            print!("{}", render_diagnostics_sarif("kollyx lint", &items));
        } else {
            print!(
                "{}",
                render_diagnostics_json("kollyx lint", &items, !failed)
            );
        }
        return Ok(failed);
    }

    for d in &report.diagnostics {
        eprintln!("{}\n", d.render(dsl_source));
    }

    if !report.counts_by_code.is_empty() {
        println!("Lint Summary by Rule:");
        for (code, count) in &report.counts_by_code {
            let rule_name = LINT_RULES
                .iter()
                .find(|r| r.code == *code)
                .map(|r| r.name)
                .unwrap_or("rule");
            println!("  • {} ({:<26}): {} occurrence(s)", code, rule_name, count);
        }
        println!();
    }

    let fixable_count = report.fixes.len();
    println!(
        "✓ kollyx lint completed: {} error(s), {} warning(s), {} note(s){}",
        errors,
        warnings,
        notes,
        if fixable_count > 0 && !args.fix {
            format!(" ({} auto-fixable via `kollyx lint --fix`)", fixable_count)
        } else {
            String::new()
        }
    );

    let failed = errors > 0 || (args.strict && warnings > 0);
    Ok(failed)
}

fn run_standalone_pdf(args: &CliArgs) -> Result<bool, (Diagnostic, String)> {
    let file_str = args.file.to_string_lossy().to_string();
    let tex_source = fs::read_to_string(&args.file).map_err(|e| {
        (
            Diagnostic::file_error("E0000", &args.file, &e).with_hint(
                "pass a valid `.tex` file, e.g. `kollyx pdf dist/ams/main_manuscript.tex`",
            ),
            String::new(),
        )
    })?;

    // Compile-time LaTeX/Math syntax check before typesetting
    let syntax_diags = check_latex_syntax(&tex_source, &file_str);
    if !syntax_diags.is_empty() {
        for d in &syntax_diags {
            eprintln!("{}\n", d.render(&tex_source));
        }
        eprintln!(
            "✗ PDF compilation aborted due to {} LaTeX syntax error(s).",
            syntax_diags.len()
        );
        return Ok(true);
    }

    let title = extract_tex_cmd(&tex_source, "\\title").unwrap_or_else(|| {
        args.file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("LaTeX Manuscript")
            .to_string()
    });
    let authors = extract_tex_cmd(&tex_source, "\\author")
        .map(|a| {
            a.split("\\and")
                .map(|s| s.trim().to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec!["Kollyx Author".to_string()]);
    let preset_str = args.target.as_deref().unwrap_or("ams");

    let cfg = TypesetConfig {
        preset: LayoutPreset::from_str(preset_str),
        title,
        authors,
        anonymize: args.anonymize,
        dark_mode: args.dark,
        bib_entries: Vec::new(),
        style: None,
        plots: BTreeMap::new(),
    };

    let pdf_bytes = render_latex_to_pdf(&tex_source, &cfg);
    let out_path = args
        .output
        .clone()
        .unwrap_or_else(|| args.file.with_extension("pdf"));

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&out_path, &pdf_bytes).map_err(|e| {
        (
            Diagnostic::file_error("E0500", &out_path, &e),
            String::new(),
        )
    })?;

    println!(
        "✓ Rendered standalone LaTeX `{}` -> `{}` ({} bytes, preset={})",
        args.file.display(),
        out_path.display(),
        pdf_bytes.len(),
        preset_str
    );
    Ok(false)
}

fn extract_tex_cmd(tex: &str, cmd: &str) -> Option<String> {
    let pos = tex.find(cmd)?;
    let after = tex[pos + cmd.len()..].trim_start();
    let (arg, _) = klx_pdf::macro_expand::read_braced(after)?;
    Some(arg)
}

fn run_standalone_tex_syntax(path: &Path) -> Result<bool, (Diagnostic, String)> {
    let file_str = path.to_string_lossy().to_string();
    let tex_source = fs::read_to_string(path)
        .map_err(|e| (Diagnostic::file_error("E0000", path, &e), String::new()))?;

    let diags = check_latex_syntax(&tex_source, &file_str);
    for d in &diags {
        eprintln!("{}\n", d.render(&tex_source));
    }

    if diags.is_empty() {
        println!(
            "✓ Compile-time LaTeX/Math syntax check passed for `{}` (0 errors).",
            path.display()
        );
        Ok(false)
    } else {
        eprintln!(
            "✗ Found {} compile-time LaTeX/Math syntax error(s) in `{}`.",
            diags.len(),
            path.display()
        );
        Ok(true)
    }
}

/// Prints the yank and security notices of an installed package to stderr. Security notices
/// are highlighted (bold red on a terminal) and carry the package's Verification > Security link.
fn print_install_warnings(warnings: &[klx_backend::InstallWarning]) {
    use std::io::IsTerminal;
    let color = std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    for w in warnings {
        let label = match (w.security, color) {
            (true, true) => "\x1b[1;31mSECURITY\x1b[0m",
            (true, false) => "SECURITY",
            (false, true) => "\x1b[33mwarning\x1b[0m",
            (false, false) => "warning",
        };
        eprintln!("  {}: {}", label, w.message);
        if let Some(link) = &w.link {
            eprintln!("    see {}", link);
        }
    }
}
