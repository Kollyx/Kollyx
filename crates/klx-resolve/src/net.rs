use crate::canonical_endpoint_url;
use klx_eval::BuildPlan;
use klx_syntax::{Diagnostic, ProviderEndpoint, Span};
use std::process::Command;
use std::thread;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlRole {
    SourcePrimary { id: String },
    SourceMirror { id: String, index: usize },
    FormalRepo { name: String },
    ManuscriptUrl,
}

impl UrlRole {
    pub fn label(&self) -> String {
        match self {
            Self::SourcePrimary { id } => format!("sources:{} (primary)", id),
            Self::SourceMirror { id, index } => format!("sources:{} (mirror #{})", id, index),
            Self::FormalRepo { name } => format!("@formal:{} (repo)", name),
            Self::ManuscriptUrl => "manuscript \\url".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct UrlProbeTarget {
    pub role: UrlRole,
    pub display_ref: String,
    pub url: String,
    pub max_retries: u32,
    pub file: String,
    pub span: Span,
    pub source_override: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UrlProbeResult {
    pub target: UrlProbeTarget,
    pub online: bool,
    pub http_code: u16,
    pub elapsed_ms: u64,
    pub attempts: u32,
    pub effective_url: String,
    pub error_detail: Option<String>,
}

/// Collects all URLs declared in `.klx` (`sources` providers, `||` mirrors, `@formal` repos)
/// plus any external URLs passed from manuscript `.tex`/`.md` files.
pub fn collect_plan_urls(
    plan: &BuildPlan,
    klx_file: &str,
    extra_urls: Vec<(String, String, Span, Option<String>)>,
) -> Vec<UrlProbeTarget> {
    let mut targets = Vec::new();

    for entries in plan.source_blocks.values() {
        for spec in entries {
            let retries = spec.retries.max(1);
            for (idx, endpoint) in spec.chain.iter().enumerate() {
                let role = if idx == 0 {
                    UrlRole::SourcePrimary {
                        id: spec.id.clone(),
                    }
                } else {
                    UrlRole::SourceMirror {
                        id: spec.id.clone(),
                        index: idx,
                    }
                };
                match endpoint {
                    ProviderEndpoint::Provider {
                        scheme,
                        reference,
                        span,
                    } => {
                        targets.push(UrlProbeTarget {
                            role,
                            display_ref: format!("{}:{}", scheme.as_str(), reference),
                            url: canonical_endpoint_url(*scheme, reference),
                            max_retries: retries,
                            file: klx_file.to_string(),
                            span: *span,
                            source_override: None,
                        });
                    }
                    ProviderEndpoint::MirrorUrl { url, span } => {
                        targets.push(UrlProbeTarget {
                            role,
                            display_ref: url.clone(),
                            url: url.clone(),
                            max_retries: retries,
                            file: klx_file.to_string(),
                            span: *span,
                            source_override: None,
                        });
                    }
                }
            }
        }
    }

    for fspec in plan.formal_sets.values() {
        if !fspec.repo.is_empty() {
            targets.push(UrlProbeTarget {
                role: UrlRole::FormalRepo {
                    name: fspec.name.clone(),
                },
                display_ref: fspec.repo.clone(),
                url: fspec.repo.clone(),
                max_retries: 1,
                file: klx_file.to_string(),
                span: fspec.repo_span,
                source_override: None,
            });
        }
    }

    for (url, file, span, src_opt) in extra_urls {
        targets.push(UrlProbeTarget {
            role: UrlRole::ManuscriptUrl,
            display_ref: url.clone(),
            url,
            max_retries: 1,
            file,
            span,
            source_override: src_opt,
        });
    }

    targets
}

/// Probes all targets concurrently using OS threads and `curl`, returning results and diagnostics.
pub fn check_urls_online(targets: &[UrlProbeTarget]) -> (Vec<UrlProbeResult>, Vec<Diagnostic>) {
    let results: Vec<UrlProbeResult> = thread::scope(|s| {
        let handles: Vec<_> = targets
            .iter()
            .map(|t| s.spawn(move || probe_single_url(t.clone())))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut diagnostics = Vec::new();

    for res in &results {
        if !res.online {
            let status_str = format_status(res);
            match &res.target.role {
                UrlRole::SourcePrimary { id } => {
                    diagnostics.push(
                        Diagnostic::error(
                            "E0310",
                            &res.target.file,
                            res.target.span,
                            format!(
                                "source `{}` primary endpoint `{}` (`{}`) is offline ({} after {} attempt(s))",
                                id, res.target.display_ref, res.target.url, status_str, res.attempts
                            ),
                        )
                        .with_label(format!("primary endpoint offline ({})", status_str))
                        .with_hint("fix the provider identifier/URL; build cannot proceed while any URL is offline"),
                    );
                }
                UrlRole::SourceMirror { id, index } => {
                    diagnostics.push(
                        Diagnostic::error(
                            "E0310",
                            &res.target.file,
                            res.target.span,
                            format!(
                                "source `{}` mirror #{} `{}` is offline ({} after {} attempt(s))",
                                id, index, res.target.url, status_str, res.attempts
                            ),
                        )
                        .with_label(format!("mirror URL offline ({})", status_str))
                        .with_hint("replace or remove this offline mirror URL; all declared URLs must be online to build"),
                    );
                }
                UrlRole::FormalRepo { name } => {
                    diagnostics.push(
                        Diagnostic::error(
                            "E0311",
                            &res.target.file,
                            res.target.span,
                            format!(
                                "`@formal {}` repository `{}` is offline ({})",
                                name, res.target.url, status_str
                            ),
                        )
                        .with_label(format!("repository returned {}", status_str))
                        .with_hint("verify the Lean 4 git repository URL; build cannot proceed while any URL is offline"),
                    );
                }
                UrlRole::ManuscriptUrl => {
                    let mut diag = Diagnostic::error(
                        "E0408",
                        &res.target.file,
                        res.target.span,
                        format!("manuscript link `{}` is offline ({})", res.target.url, status_str),
                    )
                    .with_label(format!("link check failed ({})", status_str))
                    .with_hint("update or remove the offline `\\url{...}` / `\\href{...}` in the manuscript");
                    if let Some(src) = &res.target.source_override {
                        diag = diag.with_source(src.clone());
                    }
                    diagnostics.push(diag);
                }
            }
        }
    }

    (results, diagnostics)
}

fn format_status(res: &UrlProbeResult) -> String {
    if res.http_code == 0 {
        res.error_detail
            .clone()
            .unwrap_or_else(|| "DNS / connection failed".to_string())
    } else {
        format!("HTTP {}", res.http_code)
    }
}

fn probe_single_url(target: UrlProbeTarget) -> UrlProbeResult {
    let max_attempts = target.max_retries.max(1);
    let mut attempts = 0;
    let mut last_code = 0u16;
    let mut last_effective = target.url.clone();
    let mut last_err = None;
    let start = Instant::now();

    for attempt in 1..=max_attempts {
        attempts = attempt;
        match run_curl_probe(&target.url, true) {
            Ok((code, eff)) if (200..400).contains(&code) => {
                return UrlProbeResult {
                    target,
                    online: true,
                    http_code: code,
                    elapsed_ms: start.elapsed().as_millis() as u64,
                    attempts,
                    effective_url: eff,
                    error_detail: None,
                };
            }
            Ok((code, _)) if matches!(code, 403 | 405 | 406) => {
                // Retry once with GET Range 0-0 for servers that reject HEAD requests
                if let Ok((get_code, get_eff)) = run_curl_probe(&target.url, false) {
                    last_code = get_code;
                    last_effective = get_eff.clone();
                    if (200..400).contains(&get_code) {
                        return UrlProbeResult {
                            target,
                            online: true,
                            http_code: get_code,
                            elapsed_ms: start.elapsed().as_millis() as u64,
                            attempts,
                            effective_url: get_eff,
                            error_detail: None,
                        };
                    }
                }
            }
            Ok((code, eff)) => {
                last_code = code;
                last_effective = eff;
                // Don't retry definitive 404 Not Found unless user explicitly set !retry
                if code == 404 && max_attempts == 1 {
                    break;
                }
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    UrlProbeResult {
        target,
        online: false,
        http_code: last_code,
        elapsed_ms: start.elapsed().as_millis() as u64,
        attempts,
        effective_url: last_effective,
        error_detail: last_err,
    }
}

fn run_curl_probe(url: &str, head_only: bool) -> Result<(u16, String), String> {
    let null_dev = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut cmd = Command::new("curl");
    cmd.arg("-s")
        .arg("-L")
        .arg("-o")
        .arg(null_dev)
        .arg("-w")
        .arg("%{http_code}|%{url_effective}")
        .arg("--connect-timeout")
        .arg("5")
        .arg("--max-time")
        .arg("10")
        .arg("-A")
        .arg("Mozilla/5.0 (compatible; Kollyx/0.1; +https://github.com/kollyx)");

    if head_only {
        cmd.arg("-I");
    } else {
        cmd.arg("-r").arg("0-0");
    }
    cmd.arg(url);

    let output = cmd
        .output()
        .map_err(|e| format!("failed to invoke curl: {}", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut parts = stdout.trim().splitn(2, '|');
    let code_str = parts.next().unwrap_or("000");
    let effective = parts.next().unwrap_or(url).to_string();
    let code = code_str.parse::<u16>().unwrap_or(0);

    if code == 0 {
        return Err("host unreachable or timeout".to_string());
    }
    Ok((code, effective))
}
