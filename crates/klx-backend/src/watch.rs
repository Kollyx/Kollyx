use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use klx_analyze::{DocumentIndex, analyze_plan};
use klx_eval::{BuildPlan, EvalContext, Evaluator, TargetIr};
use klx_resolve::{ResolutionReport, blake3_bytes, resolve_plan};
use klx_syntax::{Diagnostic, Severity, parse_str};

use crate::{EmittedArtifact, compile_all_targets};

#[derive(Debug, Clone)]
pub struct WatchConfig {
    pub klx_file: PathBuf,
    pub serve: bool,
    pub port: u16,
    pub poll_interval_ms: u64,
    pub anonymize: bool,
    pub solutions: bool,
    pub target_filter: Option<String>,
    /// `-D name=value` overrides for `let` constants.
    pub defines: std::collections::BTreeMap<String, String>,
    /// Run incremental tests (`lint`, `@verify`, `@formal`) on affected files.
    pub test_mode: bool,
    pub max_cycles: Option<usize>,
}

impl Default for WatchConfig {
    fn default() -> Self {
        Self {
            klx_file: PathBuf::from("kollyx.klx"),
            serve: false,
            port: 4000,
            poll_interval_ms: 120,
            anonymize: false,
            solutions: false,
            target_filter: None,
            defines: std::collections::BTreeMap::new(),
            test_mode: false,
            max_cycles: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct IncrementalBuildResult {
    pub generation: u64,
    pub changed_files: Vec<String>,
    pub affected_targets: Vec<String>,
    pub artifacts_emitted: usize,
    pub elapsed_ms: f64,
    pub success: bool,
    pub error_banner: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LiveServerState {
    pub generation: u64,
    pub last_elapsed_ms: f64,
    pub last_changed_files: Vec<String>,
    pub last_affected_targets: Vec<String>,
    pub last_error_html: Option<String>,
    pub primary_html_path: Option<PathBuf>,
    pub slides_html_path: Option<PathBuf>,
    pub primary_pdf_path: Option<PathBuf>,
}

/// Computes the exact set of targets in `BuildPlan` affected by a set of modified workspace files.
/// - If a `.klx` specification or prelude changed, all targets are affected.
/// - If an input `.tex`/`.md` file of a `Paper` target changed, that `Paper` target plus any downstream
///   `Extract`, `Anthology`, or `Slides` target reading `from: <paper>` are affected (skipping `Exam` targets).
/// - If an exam bank `.tex` file changed, only `Exam` targets using that bank are affected.
pub fn compute_affected_targets(plan: &BuildPlan, changed_files: &[String]) -> Vec<String> {
    if changed_files.is_empty() {
        return plan.targets.iter().map(|t| t.name().to_string()).collect();
    }

    let normalized_changes: Vec<String> = changed_files
        .iter()
        .map(|p| normalize_rel_path(p))
        .collect();

    // A build specification or a formal proof can affect all targets.
    if normalized_changes
        .iter()
        .any(|p| p.ends_with(".klx") || p.ends_with(".kxp"))
    {
        return plan.targets.iter().map(|t| t.name().to_string()).collect();
    }

    let mut affected_papers = BTreeSet::new();
    let mut affected_targets = Vec::new();

    // Pass 1: Direct input dependencies (Paper and Exam)
    for target in &plan.targets {
        match target {
            TargetIr::Paper(p) => {
                let is_hit = p.inputs.iter().any(|inp| {
                    let norm_inp = normalize_rel_path(inp);
                    normalized_changes
                        .iter()
                        .any(|c| c.ends_with(&norm_inp) || norm_inp.ends_with(c))
                });
                if is_hit {
                    affected_papers.insert(p.name.clone());
                    affected_targets.push(p.name.clone());
                }
            }
            TargetIr::Exam(ex) => {
                let norm_bank = normalize_rel_path(&ex.bank);
                let is_hit = normalized_changes
                    .iter()
                    .any(|c| c.ends_with(&norm_bank) || norm_bank.ends_with(c));
                if is_hit && !affected_targets.contains(&ex.name) {
                    affected_targets.push(ex.name.clone());
                }
            }
            _ => {}
        }
    }

    // Pass 2: Downstream targets derived from affected `Paper` targets (`Extract`, `Anthology`, `Slides`)
    for target in &plan.targets {
        match target {
            TargetIr::Extract(ext) => {
                if affected_papers.contains(&ext.from_target) {
                    affected_targets.push(ext.name.clone());
                }
            }
            TargetIr::Anthology(anth) => {
                if anth.members.iter().any(|m| affected_papers.contains(m)) {
                    affected_targets.push(anth.name.clone());
                }
            }
            TargetIr::Slides(sl) => {
                if affected_papers.contains(&sl.from_target) {
                    affected_targets.push(sl.name.clone());
                }
            }
            _ => {}
        }
    }

    if affected_targets.is_empty() {
        plan.targets.iter().map(|t| t.name().to_string()).collect()
    } else {
        affected_targets
    }
}

fn normalize_rel_path(p: &str) -> String {
    p.replace('\\', "/").trim_start_matches("./").to_string()
}

/// Collects project sources, including the transitive sources of checked proofs.
pub fn collect_watched_files(klx_file: &Path, base_dir: &Path, plan: &BuildPlan) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();

    let mut push_unique = |p: PathBuf| {
        if p.exists() {
            let key = p.to_string_lossy().replace('\\', "/");
            if seen.insert(key) {
                files.push(p);
            }
        }
    };

    push_unique(klx_file.to_path_buf());
    for proof in plan.native_proofs.values() {
        for source in &proof.sources {
            if let Some(path) = source.local_path() {
                push_unique(path.to_path_buf());
            }
        }
    }

    // Scan `shared/` for imported `.klx` files
    let shared_dir = base_dir.join("shared");
    if let Ok(entries) = fs::read_dir(shared_dir) {
        for e in entries.flatten() {
            if e.path().extension().is_some_and(|ext| ext == "klx") {
                push_unique(e.path());
            }
        }
    }

    for target in &plan.targets {
        match target {
            TargetIr::Paper(p) => {
                for inp in &p.inputs {
                    push_unique(base_dir.join(inp));
                }
            }
            TargetIr::Exam(ex) => {
                if !ex.bank.is_empty() {
                    push_unique(base_dir.join(&ex.bank));
                }
            }
            _ => {}
        }
    }

    files
}

/// Computes a fast BLAKE3 fingerprint map for all watched files.
pub fn snapshot_file_hashes(files: &[PathBuf]) -> BTreeMap<PathBuf, [u8; 32]> {
    let mut map = BTreeMap::new();
    for path in files {
        if let Ok(bytes) = fs::read(path) {
            map.insert(path.clone(), blake3_bytes(&bytes));
        }
    }
    map
}

/// Performs an incremental compile of only the targets affected by `changed_files`, returning
/// the sub-15ms timing and updating the shared `LiveServerState`.
pub fn execute_incremental_cycle(
    cfg: &WatchConfig,
    base_dir: &Path,
    generation: u64,
    changed_files: Vec<String>,
    cached_plan: &mut Option<(BuildPlan, DocumentIndex, ResolutionReport)>,
    server_state: &Arc<Mutex<LiveServerState>>,
) -> IncrementalBuildResult {
    let t0 = Instant::now();
    let file_str = cfg.klx_file.to_string_lossy().to_string();

    let dsl_source = match fs::read_to_string(&cfg.klx_file) {
        Ok(s) => s,
        Err(e) => {
            let diag = Diagnostic::file_error("E0000", &cfg.klx_file, &e);
            return record_failed_cycle(
                generation,
                changed_files,
                t0,
                diag.render(""),
                server_state,
            );
        }
    };

    let klx_changed = cached_plan.is_none()
        || changed_files.is_empty()
        || changed_files
            .iter()
            .any(|f| f.ends_with(".klx") || f.ends_with(".kxp"));

    // Re-evaluate the plan when its build specification or proof sources change.
    let (plan, resolution) = if klx_changed {
        let program = match parse_str(&dsl_source, &file_str) {
            Ok(p) => p,
            Err(d) => {
                return record_failed_cycle(
                    generation,
                    changed_files,
                    t0,
                    d.render(&dsl_source),
                    server_state,
                );
            }
        };
        let eval_ctx = EvalContext {
            anonymize: cfg.anonymize,
            solutions: cfg.solutions,
            target_filter: cfg.target_filter.clone(),
            locked: false,
            offline: true,
            defines: cfg.defines.clone(),
            build_epoch: None,
            disable_compute: false,
            ..EvalContext::default()
        };
        let plan = match Evaluator::new(eval_ctx, base_dir, &file_str).eval_program(&program) {
            Ok(pl) => pl,
            Err(d) => {
                return record_failed_cycle(
                    generation,
                    changed_files,
                    t0,
                    d.render(&dsl_source),
                    server_state,
                );
            }
        };
        let res = match resolve_plan(&plan, &dsl_source, &file_str, base_dir, false) {
            Ok(r) => r,
            Err(d) => {
                return record_failed_cycle(
                    generation,
                    changed_files,
                    t0,
                    d.render(&dsl_source),
                    server_state,
                );
            }
        };
        (plan, res)
    } else {
        let (prev_plan, _, prev_res) = cached_plan.as_ref().unwrap();
        (prev_plan.clone(), prev_res.clone())
    };

    let (index, diags) = match analyze_plan(&plan, base_dir) {
        Ok(pair) => pair,
        Err(d) => {
            return record_failed_cycle(
                generation,
                changed_files,
                t0,
                d.render(&dsl_source),
                server_state,
            );
        }
    };

    let mut errors = Vec::new();
    for d in &diags {
        if d.severity == Severity::Error {
            errors.push(d.render(&dsl_source));
        }
    }
    if !errors.is_empty() {
        return record_failed_cycle(
            generation,
            changed_files,
            t0,
            errors.join("\n\n"),
            server_state,
        );
    }

    let affected_targets = if let Some(explicit_target) = &cfg.target_filter {
        vec![explicit_target.clone()]
    } else {
        compute_affected_targets(&plan, &changed_files)
    };

    // Fast path for incremental web-paper + target rebuilds:
    // Build only the affected targets (and on incremental hot-reload cycles, target the active primary preset first for <15ms latency)
    let mut emitted_artifacts: Vec<EmittedArtifact> = Vec::new();
    for target_name in &affected_targets {
        let effective_filter = if generation > 1 {
            // If this target is a multi-variant Paper and we're hot-reloading, rebuild its primary variant for instant <15ms turnaround
            plan.targets
                .iter()
                .find_map(|t| match t {
                    TargetIr::Paper(p) if &p.name == target_name && !p.variants.is_empty() => {
                        Some(p.variants[0].name.as_str())
                    }
                    _ => None,
                })
                .unwrap_or(target_name.as_str())
        } else {
            target_name.as_str()
        };
        if let Ok(arts) =
            compile_all_targets(&plan, &index, &resolution, base_dir, Some(effective_filter))
        {
            emitted_artifacts.extend(arts);
        }
    }

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    if cfg.test_mode {
        let parsed = parse_str(&dsl_source, &file_str).ok();
        let lint_warns = if let Some(prog) = &parsed {
            let report = klx_analyze::run_linter(
                prog,
                &plan,
                &index,
                &file_str,
                &dsl_source,
                &std::collections::BTreeSet::new(),
            );
            report
                .diagnostics
                .iter()
                .filter(|d| {
                    klx_changed
                        || changed_files.is_empty()
                        || changed_files
                            .iter()
                            .any(|cf| cf.replace('\\', "/").ends_with(&d.file.replace('\\', "/")))
                })
                .count()
        } else {
            0
        };
        let cas_passed = index.cas_report.passed_checks();
        let cas_total = index.cas_report.total_checks();
        let formal_ok = if !plan.formal_sets.is_empty()
            && (klx_changed || changed_files.iter().any(|f| f.ends_with(".kxp")))
        {
            klx_resolve::verify_formal_provers(&plan, base_dir).is_ok()
        } else {
            true
        };
        println!(
            "  [watch-test] lint warning(s): {lint_warns} | @verify CAS: {cas_passed}/{cas_total} | @formal: {}",
            if formal_ok { "PASS" } else { "FAIL" }
        );
    }

    // Discover primary web-paper HTML, slides HTML, and PDF paths for `--serve`
    {
        let mut st = server_state.lock().unwrap();
        st.generation = generation;
        st.last_elapsed_ms = elapsed_ms;
        st.last_changed_files = changed_files.clone();
        st.last_affected_targets = affected_targets.clone();
        st.last_error_html = None;

        for art in &emitted_artifacts {
            if art.kind == "web-paper" && st.primary_html_path.is_none() {
                st.primary_html_path = Some(art.path.clone());
            }
            if art.kind == "slides-web-deck" {
                st.slides_html_path = Some(art.path.clone());
            }
            if art.kind == "pdf" && st.primary_pdf_path.is_none() {
                st.primary_pdf_path = Some(art.path.clone());
            }
        }
        // Fallback default paths if incremental rebuild only touched a subset
        if st.primary_html_path.is_none() {
            let candidate = base_dir.join("dist/ams/main_manuscript.html");
            if candidate.exists() {
                st.primary_html_path = Some(candidate);
            }
        }
        if st.slides_html_path.is_none() {
            let candidate = base_dir.join("dist/slides/seminar_talk.html");
            if candidate.exists() {
                st.slides_html_path = Some(candidate);
            }
        }
        if st.primary_pdf_path.is_none() {
            let candidate = base_dir.join("dist/ams/main_manuscript.pdf");
            if candidate.exists() {
                st.primary_pdf_path = Some(candidate);
            }
        }
    }

    *cached_plan = Some((plan, index, resolution));

    IncrementalBuildResult {
        generation,
        changed_files,
        affected_targets,
        artifacts_emitted: emitted_artifacts.len(),
        elapsed_ms,
        success: true,
        error_banner: None,
    }
}

fn record_failed_cycle(
    generation: u64,
    changed_files: Vec<String>,
    t0: Instant,
    err_text: String,
    server_state: &Arc<Mutex<LiveServerState>>,
) -> IncrementalBuildResult {
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    {
        let mut st = server_state.lock().unwrap();
        st.generation = generation;
        st.last_elapsed_ms = elapsed_ms;
        st.last_changed_files = changed_files.clone();
        st.last_error_html = Some(err_text.clone());
    }
    IncrementalBuildResult {
        generation,
        changed_files,
        affected_targets: Vec::new(),
        artifacts_emitted: 0,
        elapsed_ms,
        success: false,
        error_banner: Some(err_text),
    }
}

/// Injects the real-time SSE + DOM Hot-Swap client script and floating status pill into any
/// Kollyx `web-paper` or `slides` HTML page served by `kollyx watch --serve`.
pub fn inject_hot_reload_client(raw_html: &str, generation: u64, elapsed_ms: f64) -> String {
    let snippet = format!(
        r#"<!-- Kollyx Live Hot-Reload Engine (SSE + Instant DOM Patch) -->
<div id="klx-live-pill" style="position:fixed;bottom:16px;right:16px;z-index:9999;background:#0f172a;color:#f8fafc;padding:8px 14px;border-radius:999px;font-family:system-ui,sans-serif;font-size:12.5px;box-shadow:0 10px 25px rgba(0,0,0,0.22);display:flex;align-items:center;gap:8px;border:1px solid #334155;">
  <span id="klx-live-dot" style="width:8px;height:8px;border-radius:50%;background:#22c55e;display:inline-block;"></span>
  <span id="klx-live-text">⚡ Kollyx Live &bull; gen #{gen_no} ({ms:.1} ms)</span>
</div>
<div id="klx-error-overlay" style="display:none;position:fixed;inset:0;z-index:9998;background:rgba(15,23,42,0.88);color:#fecaca;padding:2.5rem;font-family:monospace;white-space:pre-wrap;overflow:auto;"></div>
<script>
(function() {{
  let currentGen = {gen_no};
  const pillText = document.getElementById('klx-live-text');
  const pillDot = document.getElementById('klx-live-dot');
  const errOverlay = document.getElementById('klx-error-overlay');

  async function applyHotUpdate(meta) {{
    if (meta.generation <= currentGen) return;
    currentGen = meta.generation;
    if (meta.error) {{
      pillDot.style.background = '#ef4444';
      pillText.textContent = '✗ Compile Error (gen #' + meta.generation + ')';
      errOverlay.textContent = meta.error;
      errOverlay.style.display = 'block';
      return;
    }}
    errOverlay.style.display = 'none';
    const res = await fetch(window.location.pathname + '?klx_raw=1', {{ cache: 'no-store' }});
    if (!res.ok) return;
    const html = await res.text();
    const doc = new DOMParser().parseFromString(html, 'text/html');
    const scrollY = window.scrollY;
    if (doc.querySelector('main') && document.querySelector('main')) {{
      document.querySelector('main').innerHTML = doc.querySelector('main').innerHTML;
    }}
    if (doc.querySelector('header') && document.querySelector('header')) {{
      document.querySelector('header').innerHTML = doc.querySelector('header').innerHTML;
    }}
    if (doc.querySelector('.klx-sidebar') && document.querySelector('.klx-sidebar')) {{
      document.querySelector('.klx-sidebar').innerHTML = doc.querySelector('.klx-sidebar').innerHTML;
    }}
    if (doc.querySelector('.deck-viewport') && document.querySelector('.deck-viewport')) {{
      document.querySelector('.deck-viewport').innerHTML = doc.querySelector('.deck-viewport').innerHTML;
    }}
    window.scrollTo(0, scrollY);
    pillDot.style.background = '#22c55e';
    pillText.textContent = '⚡ Hot-Reloaded in ' + meta.elapsed_ms.toFixed(1) + ' ms (gen #' + meta.generation + ')';
  }}

  if (typeof EventSource !== 'undefined') {{
    const es = new EventSource('/__kollyx_events');
    es.onmessage = (ev) => {{
      try {{ applyHotUpdate(JSON.parse(ev.data)); }} catch (_) {{}}
    }};
    es.onerror = () => {{ pillDot.style.background = '#f59e0b'; }};
  }}
  setInterval(async () => {{
    try {{
      const r = await fetch('/__kollyx_status', {{ cache: 'no-store' }});
      if (r.ok) applyHotUpdate(await r.json());
    }} catch (_) {{}}
  }}, 350);
}})();
</script>
</body>"#,
        gen_no = generation,
        ms = elapsed_ms
    );

    if let Some(pos) = raw_html.rfind("</body>") {
        let mut out = String::with_capacity(raw_html.len() + snippet.len());
        out.push_str(&raw_html[..pos]);
        out.push_str(&snippet);
        out.push_str(&raw_html[pos + "</body>".len()..]);
        out
    } else {
        format!("{}\n{}", raw_html, snippet)
    }
}

/// Runs `kollyx watch` (with optional `--serve` HTTP + SSE hot-reload server).
pub fn run_watch_loop(cfg: &WatchConfig, base_dir: &Path) -> Result<(), Diagnostic> {
    let server_state = Arc::new(Mutex::new(LiveServerState::default()));
    let sse_subscribers: Arc<Mutex<Vec<TcpStream>>> = Arc::new(Mutex::new(Vec::new()));

    let mut cached_plan: Option<(BuildPlan, DocumentIndex, ResolutionReport)> = None;
    let initial = execute_incremental_cycle(
        cfg,
        base_dir,
        1,
        Vec::new(),
        &mut cached_plan,
        &server_state,
    );

    print_cycle_report(&initial, true);

    if cfg.serve {
        let addr = format!("127.0.0.1:{}", cfg.port);
        let listener = TcpListener::bind(&addr).map_err(|e| {
            Diagnostic::error(
                "E0900",
                "kollyx watch --serve",
                klx_syntax::Span::NONE,
                format!(
                    "failed to bind HTTP hot-reload server on `http://{}`: {}",
                    addr, e
                ),
            )
            .with_hint("try a different port with `kollyx watch --serve --port 4001`")
        })?;

        println!(
            "  🌐 Hot-Reload Server listening on http://127.0.0.1:{}\n     \
               ├─ Web-Paper (Live Math): http://127.0.0.1:{}/\n     \
               ├─ Interactive Slides:    http://127.0.0.1:{}/slides\n     \
               ├─ Native PDF Preview:    http://127.0.0.1:{}/pdf\n     \
               └─ SSE Event Stream:      http://127.0.0.1:{}/__kollyx_events\n",
            cfg.port, cfg.port, cfg.port, cfg.port, cfg.port
        );

        let state_clone = Arc::clone(&server_state);
        let subs_clone = Arc::clone(&sse_subscribers);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let st = Arc::clone(&state_clone);
                let subs = Arc::clone(&subs_clone);
                thread::spawn(move || {
                    handle_http_connection(stream, &st, &subs);
                });
            }
        });
    }

    let watched_files = match &cached_plan {
        Some((plan, _, _)) => collect_watched_files(&cfg.klx_file, base_dir, plan),
        None => vec![cfg.klx_file.clone()],
    };
    println!(
        "  👀 Watching {} source file(s) for changes (`Ctrl+C` to stop)...",
        watched_files.len()
    );

    let mut last_hashes = snapshot_file_hashes(&watched_files);
    let mut generation = 1u64;
    let mut cycles_done = 0usize;

    loop {
        if let Some(max_c) = cfg.max_cycles {
            if cycles_done >= max_c {
                break;
            }
        }
        thread::sleep(Duration::from_millis(cfg.poll_interval_ms));
        cycles_done += 1;

        let current_files = match &cached_plan {
            Some((plan, _, _)) => collect_watched_files(&cfg.klx_file, base_dir, plan),
            None => watched_files.clone(),
        };
        let cur_hashes = snapshot_file_hashes(&current_files);

        let mut changed_rel = Vec::new();
        let removed = last_hashes
            .keys()
            .filter(|path| !cur_hashes.contains_key(*path));
        for path in cur_hashes.keys().chain(removed) {
            if last_hashes.get(path) != cur_hashes.get(path) {
                let rel = path
                    .strip_prefix(base_dir)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/");
                changed_rel.push(rel);
            }
        }

        if !changed_rel.is_empty() {
            last_hashes = cur_hashes;
            generation += 1;
            let res = execute_incremental_cycle(
                cfg,
                base_dir,
                generation,
                changed_rel,
                &mut cached_plan,
                &server_state,
            );
            print_cycle_report(&res, false);
            broadcast_sse_event(&sse_subscribers, &server_state);
        }
    }

    Ok(())
}

fn print_cycle_report(res: &IncrementalBuildResult, is_initial: bool) {
    if res.success {
        if is_initial {
            println!(
                "✓ [Initial Build #{}] Compiled {} target(s) ({} artifact(s)) in {:.2} ms",
                res.generation,
                res.affected_targets.len(),
                res.artifacts_emitted,
                res.elapsed_ms
            );
        } else {
            println!(
                "⚡ [Hot-Reload #{}] Changed: [{}] -> Rebuilt {} affected target(s) ({}) in {:.2} ms",
                res.generation,
                res.changed_files.join(", "),
                res.affected_targets.len(),
                res.affected_targets.join(", "),
                res.elapsed_ms
            );
        }
    } else if let Some(err) = &res.error_banner {
        eprintln!(
            "✗ [Hot-Reload #{} Failed in {:.2} ms]:\n{}",
            res.generation, res.elapsed_ms, err
        );
    }
}

pub fn format_status_json(st: &LiveServerState) -> String {
    let err_field = match &st.last_error_html {
        Some(e) => format!(
            "\"{}\"",
            e.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "")
        ),
        None => "null".to_string(),
    };
    let targets = st
        .last_affected_targets
        .iter()
        .map(|t| format!("\"{}\"", t))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{{\"generation\": {}, \"elapsed_ms\": {:.3}, \"affected_targets\": [{}], \"error\": {}}}",
        st.generation, st.last_elapsed_ms, targets, err_field
    )
}

fn broadcast_sse_event(
    subscribers: &Arc<Mutex<Vec<TcpStream>>>,
    server_state: &Arc<Mutex<LiveServerState>>,
) {
    let payload = {
        let st = server_state.lock().unwrap();
        format!("data: {}\n\n", format_status_json(&st))
    };
    let mut subs = subscribers.lock().unwrap();
    subs.retain_mut(|stream| {
        stream.write_all(payload.as_bytes()).is_ok() && stream.flush().is_ok()
    });
}

fn handle_http_connection(
    mut stream: TcpStream,
    server_state: &Arc<Mutex<LiveServerState>>,
    subscribers: &Arc<Mutex<Vec<TcpStream>>>,
) {
    let mut buf = [0u8; 4096];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("GET / HTTP/1.1");
    let raw_target = first_line.split_whitespace().nth(1).unwrap_or("/");
    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (raw_target, ""),
    };
    let is_raw_fetch = query.contains("klx_raw=1");

    if path == "/__kollyx_events" {
        let headers = "HTTP/1.1 200 OK\r\n\
                       Content-Type: text/event-stream\r\n\
                       Cache-Control: no-cache\r\n\
                       Connection: keep-alive\r\n\
                       Access-Control-Allow-Origin: *\r\n\r\n";
        if stream.write_all(headers.as_bytes()).is_ok() {
            let init_msg = {
                let st = server_state.lock().unwrap();
                format!("data: {}\n\n", format_status_json(&st))
            };
            let _ = stream.write_all(init_msg.as_bytes());
            let _ = stream.flush();
            if let Ok(cloned) = stream.try_clone() {
                subscribers.lock().unwrap().push(cloned);
            }
        }
        return;
    }

    if path == "/__kollyx_status" || path == "/status" {
        let json = {
            let st = server_state.lock().unwrap();
            format_status_json(&st)
        };
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\n\r\n{}",
            json.len(),
            json
        );
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    let (target_file, content_type, is_html) = {
        let st = server_state.lock().unwrap();
        if path == "/slides" || path == "/slides.html" {
            (
                st.slides_html_path.clone(),
                "text/html; charset=utf-8",
                true,
            )
        } else if path == "/pdf" || path.ends_with(".pdf") {
            (st.primary_pdf_path.clone(), "application/pdf", false)
        } else {
            (
                st.primary_html_path.clone(),
                "text/html; charset=utf-8",
                true,
            )
        }
    };

    if let Some(file_path) = target_file {
        if let Ok(bytes) = fs::read(&file_path) {
            let body_bytes = if is_html && !is_raw_fetch {
                let (gen_no, ms) = {
                    let st = server_state.lock().unwrap();
                    (st.generation, st.last_elapsed_ms)
                };
                let html_str = String::from_utf8_lossy(&bytes);
                inject_hot_reload_client(&html_str, gen_no, ms).into_bytes()
            } else {
                bytes
            };
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nCache-Control: no-store\r\nContent-Length: {}\r\n\r\n",
                content_type,
                body_bytes.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body_bytes);
            return;
        }
    }

    let not_found = b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: 23\r\n\r\nKollyx Target Not Found";
    let _ = stream.write_all(not_found);
}

#[cfg(test)]
mod tests {
    use super::*;
    use klx_eval::{EvalContext, Evaluator};
    use klx_syntax::parse_str;

    #[test]
    fn computes_incremental_affected_targets_and_injects_sse_hot_reload_client() {
        let klx = r#"
            paper main_paper {
                title: "Adic Descent";
                inputs: ["src/01_intro.tex", "src/02_descent.md"];
                outputs: [pdf, web-paper];
            }
            extract handout {
                from: main_paper;
                outputs: [web-paper];
            }
            slides talk {
                from: main_paper;
                outputs: [web-paper];
            }
            exam midterm {
                seed: 101;
                bank: "exams/algebraic_geometry_bank.tex";
            }
        "#;

        let prog = parse_str(klx, "watch_test.klx").unwrap();
        let plan = Evaluator::new(EvalContext::default(), ".", "watch_test.klx")
            .eval_program(&prog)
            .unwrap();

        // 1. Editing `src/01_intro.tex` should ONLY rebuild `main_paper`, `handout`, and `talk` (NOT `midterm_101`!)
        let affected_by_intro = compute_affected_targets(&plan, &["src/01_intro.tex".to_string()]);
        assert_eq!(
            affected_by_intro,
            vec![
                "main_paper".to_string(),
                "handout".to_string(),
                "talk".to_string()
            ]
        );

        // 2. Editing `exams/algebraic_geometry_bank.tex` should ONLY rebuild `midterm_101`!
        let affected_by_exam =
            compute_affected_targets(&plan, &["exams/algebraic_geometry_bank.tex".to_string()]);
        assert_eq!(affected_by_exam, vec!["midterm_101".to_string()]);

        // 3. Hot-reload client injection test
        let html = "<html><body><main>Hello</main></body></html>";
        let injected = inject_hot_reload_client(html, 7, 3.4);
        assert!(injected.contains("EventSource('/__kollyx_events')"));
        assert!(injected.contains("gen #7 (3.4 ms)"));
    }
}
