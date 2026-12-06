use klx_syntax::{ProviderEndpoint, Span};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SecurityProfile {
    /// Normal project evaluation (`compute.run` allowed with scrubbed env, 30s timeout, 16 MiB output cap).
    #[default]
    Standard,
    /// Hardened evaluation for semi-trusted projects (`compute.run` runs in an isolated scratch dir, 5s timeout, 1 MiB output cap).
    Restricted,
    /// Untrusted project evaluation (`compute.run` disabled, tighter recursion/range/step limits).
    Untrusted,
}

impl SecurityProfile {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" | "default" => Ok(Self::Standard),
            "restricted" | "sandbox" | "sandboxed" => Ok(Self::Restricted),
            "untrusted" | "safe" => Ok(Self::Untrusted),
            other => Err(format!(
                "unknown security profile `{}` (expected `standard`, `restricted`, or `untrusted`)",
                other
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Restricted => "restricted",
            Self::Untrusted => "untrusted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComputeIsolation {
    /// Scrubbed environment (`env_clear` + minimal OS vars), runs in `base_dir`.
    #[default]
    Standard,
    /// Runs in a fresh isolated temporary directory with only declared `inputs` staged,
    /// does not inherit `HOME`, and enforces strict output/timeout limits.
    Strict,
    /// Completely blocks `compute.run` (`E0507`).
    Disabled,
}

impl ComputeIsolation {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" | "default" => Ok(Self::Standard),
            "strict" | "sandbox" | "sandboxed" => Ok(Self::Strict),
            "disabled" | "none" | "off" => Ok(Self::Disabled),
            other => Err(format!(
                "unknown compute isolation `{}` (expected `standard`, `strict`, or `disabled`)",
                other
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileAccessPolicy {
    /// Allow reading files contained inside the project `base_dir` (default).
    #[default]
    ProjectOnly,
    /// Only allow reading files matching `allowed_read_paths` prefixes.
    Allowlist,
    /// Block reading project data/input/import files (`E0256`).
    Disabled,
}

impl FileAccessPolicy {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "project" | "project-only" | "standard" => Ok(Self::ProjectOnly),
            "allowlist" | "restricted" => Ok(Self::Allowlist),
            "disabled" | "none" | "off" => Ok(Self::Disabled),
            other => Err(format!(
                "unknown file access policy `{}` (expected `project`, `allowlist`, or `disabled`)",
                other
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalContext {
    pub anonymize: bool,
    pub solutions: bool,
    pub target_filter: Option<String>,
    pub locked: bool,
    pub offline: bool,
    /// `kollyx -D name=value`: overrides for top-level `let` constants (type-checked).
    pub defines: BTreeMap<String, String>,
    /// Fixed build time (Unix seconds) behind `build.*`; `None` reads `SOURCE_DATE_EPOCH`
    /// or the current clock.
    pub build_epoch: Option<i64>,
    /// When true, `compute.run` shell commands are rejected (used by LSP / safe analysis).
    pub disable_compute: bool,
    /// Active security profile governing defaults for limits and external command isolation.
    pub security_profile: SecurityProfile,
    /// Isolation mode for `compute.run` external commands.
    pub compute_isolation: ComputeIsolation,
    /// Extra host environment variable names explicitly forwarded to `compute.run`.
    pub compute_allow_env: Vec<String>,
    /// Maximum wall-clock duration (ms) for a single `compute.run` command (`0` = no timeout).
    pub compute_timeout_ms: u64,
    /// Maximum combined stdout/stderr bytes captured from a `compute.run` command.
    pub compute_max_output_bytes: usize,
    /// Maximum `fn`/`macro` call recursion depth.
    pub max_recursion_depth: usize,
    /// Maximum elements allowed in a single `Expr::Range` expansion.
    pub max_range_len: i128,
    /// Maximum expression evaluation steps before aborting (`E0254`).
    pub max_eval_steps: usize,
    /// Maximum wall-clock duration (ms) for `.klx` evaluation/compilation (`0` = unlimited, `E0255`).
    pub eval_timeout_ms: u64,
    /// File-read policy during evaluation (`ProjectOnly`, `Allowlist`, or `Disabled`).
    pub file_access: FileAccessPolicy,
    /// Relative or absolute path prefixes permitted when `file_access == FileAccessPolicy::Allowlist`.
    pub allowed_read_paths: Vec<String>,
    /// Maximum size in bytes of any single file read during evaluation (`0` = unlimited, `E0257`).
    pub max_file_bytes: usize,
}

impl Default for EvalContext {
    fn default() -> Self {
        Self::from_profile(SecurityProfile::Standard)
    }
}

impl EvalContext {
    pub fn from_profile(profile: SecurityProfile) -> Self {
        match profile {
            SecurityProfile::Standard => Self {
                anonymize: false,
                solutions: false,
                target_filter: None,
                locked: false,
                offline: false,
                defines: BTreeMap::new(),
                build_epoch: None,
                disable_compute: false,
                security_profile: profile,
                compute_isolation: ComputeIsolation::Standard,
                compute_allow_env: Vec::new(),
                compute_timeout_ms: 30_000,
                compute_max_output_bytes: 16 * 1024 * 1024,
                max_recursion_depth: 64,
                max_range_len: 1_000_000,
                max_eval_steps: 5_000_000,
                eval_timeout_ms: 30_000,
                file_access: FileAccessPolicy::ProjectOnly,
                allowed_read_paths: Vec::new(),
                max_file_bytes: 16 * 1024 * 1024,
            },
            SecurityProfile::Restricted => Self {
                anonymize: false,
                solutions: false,
                target_filter: None,
                locked: false,
                offline: false,
                defines: BTreeMap::new(),
                build_epoch: None,
                disable_compute: false,
                security_profile: profile,
                compute_isolation: ComputeIsolation::Strict,
                compute_allow_env: Vec::new(),
                compute_timeout_ms: 5_000,
                compute_max_output_bytes: 1024 * 1024,
                max_recursion_depth: 32,
                max_range_len: 100_000,
                max_eval_steps: 500_000,
                eval_timeout_ms: 10_000,
                file_access: FileAccessPolicy::ProjectOnly,
                allowed_read_paths: Vec::new(),
                max_file_bytes: 2 * 1024 * 1024,
            },
            SecurityProfile::Untrusted => Self {
                anonymize: false,
                solutions: false,
                target_filter: None,
                locked: false,
                offline: false,
                defines: BTreeMap::new(),
                build_epoch: None,
                disable_compute: true,
                security_profile: profile,
                compute_isolation: ComputeIsolation::Disabled,
                compute_allow_env: Vec::new(),
                compute_timeout_ms: 0,
                compute_max_output_bytes: 1024 * 1024,
                max_recursion_depth: 32,
                max_range_len: 100_000,
                max_eval_steps: 500_000,
                eval_timeout_ms: 5_000,
                file_access: FileAccessPolicy::ProjectOnly,
                allowed_read_paths: Vec::new(),
                max_file_bytes: 2 * 1024 * 1024,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    Package,
}

impl PackageKind {
    pub fn parse(_s: &str) -> Self {
        Self::Package
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Package => "package",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageMetaIr {
    pub name: String,
    pub version: String,
    pub kind: PackageKind,
    pub description: String,
    pub authors: Vec<String>,
    pub license: String,
    pub homepage: Option<String>,
    pub keywords: Vec<String>,
    pub registry: Option<String>,
    pub mirrors: Vec<String>,
    pub entry: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencySpec {
    pub name: String,
    pub version_req: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BuildPlan {
    pub package: Option<PackageMetaIr>,
    pub dependencies: Vec<DependencySpec>,
    pub preludes: BTreeMap<String, PreludeIr>,
    pub formal_sets: BTreeMap<String, FormalSpec>,
    /// Checked native proof entry points and the exact sources used by the kernel.
    pub native_proofs: BTreeMap<std::path::PathBuf, klx_proof::CheckedFile>,
    pub verify_suites: Vec<VerifySuiteIr>,
    pub source_blocks: BTreeMap<String, Vec<SourceSpec>>,
    pub data_entries: BTreeMap<String, DataEntryIr>,
    pub compute_artifacts: BTreeMap<String, ComputeArtifactIr>,
    pub targets: Vec<TargetIr>,
    /// Named TeX fragments (`@name = some_template(...);` or `@name = ```tex ...```;`),
    /// spliced into inputs wherever `\klxuse{name}` appears.
    pub fragments: BTreeMap<String, FragmentIr>,
    /// Native vector plots (`@p = plot(...)`), rendered as `PdfCanvas` vectors in PDF and SVG in HTML/Slides.
    pub plots: BTreeMap<String, PlotIr>,
    /// Every declared top-level item with its docstring (`///`, `/** */`), if any.
    pub item_docs: Vec<ItemDoc>,
    /// File-level docstring from `//!` lines in the main `.klx` file.
    pub module_doc: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotKindIr {
    Line,
    Scatter,
    Bar,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlotSeriesIr {
    pub label: String,
    pub points: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlotIr {
    pub id: String,
    pub kind: PlotKindIr,
    pub title: String,
    pub x_label: String,
    pub y_label: String,
    pub series: Vec<PlotSeriesIr>,
    pub grid: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentIr {
    pub name: String,
    pub tex: String,
    pub file: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataEntryIr {
    pub id: String,
    pub path: String,
    pub expected_blake3: Option<String>,
    pub actual_blake3: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputeArtifactIr {
    pub name: String,
    pub kind: String,
    pub cache_key: String,
    pub cache_hit: bool,
    pub inputs: Vec<String>,
    pub tex: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemDoc {
    /// `var`, `prelude`, `formal`, `verify`, `sources`, `source`, `paper`, `extract`, `anthology`, `slides`, `exam`.
    pub kind: String,
    pub name: String,
    pub doc: Option<String>,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreludeIr {
    pub name: String,
    pub raw_tex: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProverKind {
    Kollyx,
    Lean4,
    CoqRocq,
    IsabelleHol,
}

impl ProverKind {
    pub fn parse(s: &str) -> Self {
        let lower = s.trim().to_ascii_lowercase();
        if lower == "kollyx" {
            Self::Kollyx
        } else if lower.contains("coq") || lower.contains("rocq") {
            Self::CoqRocq
        } else if lower.contains("isabelle") || lower.contains("hol") {
            Self::IsabelleHol
        } else {
            Self::Lean4
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Kollyx => "Kollyx",
            Self::Lean4 => "Lean 4",
            Self::CoqRocq => "Coq/Rocq",
            Self::IsabelleHol => "Isabelle/HOL",
        }
    }

    pub fn short_id(self) -> &'static str {
        match self {
            Self::Kollyx => "kollyx",
            Self::Lean4 => "lean4",
            Self::CoqRocq => "coq",
            Self::IsabelleHol => "isabelle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormalStatus {
    Verified,
    Incomplete,     // contains sorry / Admitted / oops
    AxiomDependent, // relies on custom axioms
}

impl FormalStatus {
    pub fn parse(s: &str) -> Self {
        let lower = s.trim().to_ascii_lowercase();
        if lower.contains("sorry")
            || lower.contains("admitted")
            || lower.contains("oops")
            || lower.contains("incomplete")
            || lower.contains("unproven")
        {
            Self::Incomplete
        } else if lower.contains("axiom") || lower.contains("classical") {
            Self::AxiomDependent
        } else {
            Self::Verified
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Incomplete => "contains sorry/Admitted",
            Self::AxiomDependent => "axiom-dependent",
        }
    }

    pub fn badge_icon(self) -> &'static str {
        match self {
            Self::Verified => "✓",
            Self::Incomplete => "⚠",
            Self::AxiomDependent => "◈",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormalBinding {
    pub label: String,
    pub decl: String,
    pub prover: ProverKind,
    pub status: FormalStatus,
    pub axioms: Vec<String>,
    pub source_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormalSpec {
    pub name: String,
    pub prover: ProverKind,
    pub toolchain: String,
    pub repo: String,
    pub repo_span: Span,
    pub rev: String,
    pub bindings: BTreeMap<String, String>,
    pub rich_bindings: BTreeMap<String, FormalBinding>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifySuiteIr {
    pub name: String,
    pub checks: Vec<VerifyCheckIr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyCheckKind {
    Identity {
        lhs: String,
        rhs: String,
        vars: Vec<String>,
        domain_min: i64,
        domain_max: i64,
    },
    Series {
        formula: String,
        var: String,
        oeis: Option<String>,
        expected: Vec<i64>,
        terms: usize,
        offset: i64,
    },
    Matrix {
        expr: String,
        dims: BTreeMap<String, (usize, usize)>,
        expect: Option<(usize, usize)>,
    },
    /// Without `vars`: `lhs` and `rhs` are units that must share a dimension.
    /// With `vars` (symbol → unit): `lhs` and `rhs` are equations sides whose dimensions are
    /// inferred term by term (`F = m * a`).
    Units {
        lhs: String,
        rhs: String,
        vars: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyCheckIr {
    pub name: String,
    pub kind: VerifyCheckKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSpec {
    pub id: String,
    pub chain: Vec<ProviderEndpoint>,
    pub retries: u32,
    pub expected_blake3: Option<String>,
    pub expected_sha256: Option<String>,
    pub emit_bib: Option<Option<String>>,
    pub pinned: bool,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalPreset {
    Ams,
    Arxiv,
    Ieee,
    Abnt,
    Llncs,
    Institutional,
}

impl JournalPreset {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ams" => Some(Self::Ams),
            "arxiv" => Some(Self::Arxiv),
            "ieee" => Some(Self::Ieee),
            "abnt" => Some(Self::Abnt),
            "llncs" => Some(Self::Llncs),
            "institutional" => Some(Self::Institutional),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ams => "ams",
            Self::Arxiv => "arxiv",
            Self::Ieee => "ieee",
            Self::Abnt => "abnt",
            Self::Llncs => "llncs",
            Self::Institutional => "institutional",
        }
    }

    pub fn latex_documentclass(self) -> &'static str {
        match self {
            Self::Ams => "\\documentclass[11pt,reqno]{amsart}",
            Self::Arxiv => "\\documentclass[11pt,a4paper]{article}",
            Self::Ieee => "\\documentclass[conference]{IEEEtran}",
            Self::Abnt => "\\documentclass[12pt,a4paper,english,brazil]{abntex2}",
            Self::Llncs => "\\documentclass[runningheads]{llncs}",
            Self::Institutional => "\\documentclass[12pt,a4paper]{report}",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Pdf,
    WebPaper,
    TexFile,
}

impl OutputFormat {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pdf" => Some(Self::Pdf),
            "web-paper" => Some(Self::WebPaper),
            "tex-file" => Some(Self::TexFile),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::WebPaper => "web-paper",
            Self::TexFile => "tex-file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetIr {
    Paper(PaperTarget),
    Extract(ExtractTarget),
    Anthology(AnthologyTarget),
    Exam(ExamTarget),
    Slides(SlidesTarget),
    Atlas(AtlasTarget),
}

impl TargetIr {
    pub fn name(&self) -> &str {
        match self {
            Self::Paper(t) => &t.name,
            Self::Extract(t) => &t.name,
            Self::Anthology(t) => &t.name,
            Self::Exam(t) => &t.name,
            Self::Slides(t) => &t.name,
            Self::Atlas(t) => &t.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperTarget {
    pub name: String,
    pub title: String,
    pub authors: Vec<String>,
    pub anonymize: bool,
    pub acknowledgments: bool,
    pub strip_git_metadata: bool,
    pub inputs: Vec<String>,
    pub preludes: Vec<String>,
    pub bibliography: Option<String>,
    pub formal: Option<String>,
    pub journal: JournalPreset,
    pub dark_mode: bool,
    pub outputs: Vec<OutputFormat>,
    pub variants: Vec<PaperVariant>,
    pub glossary: Option<GlossaryConfig>,
    pub web: WebConfig,
    pub style_source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperVariant {
    pub name: String,
    pub journal: JournalPreset,
    pub out_dir: String,
    pub title: Option<String>,
    pub authors: Option<Vec<String>>,
    pub inputs: Option<Vec<String>>,
    pub preludes: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlossaryConfig {
    pub extract_symbols: bool,
    pub detect_conflicts: bool,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebConfig {
    pub hover_popovers: Vec<String>,
    pub math_renderer: String,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            hover_popovers: vec![
                "ref".to_string(),
                "eqref".to_string(),
                "cite".to_string(),
                "formal".to_string(),
            ],
            math_renderer: "katex-ssr".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractTarget {
    pub name: String,
    pub from_target: String,
    pub include_envs: Vec<String>,
    pub strip_envs: Vec<String>,
    pub outputs: Vec<OutputFormat>,
    pub out_file: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnthologyTarget {
    pub name: String,
    pub title: String,
    pub members: Vec<String>,
    pub auto_toc: bool,
    pub merge_bibliography: bool,
    pub unify_glossary: bool,
    pub journal: JournalPreset,
    pub outputs: Vec<OutputFormat>,
    pub out_file: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtlasTarget {
    pub name: String,
    pub title: String,
    pub theme: String,
    pub styles: Vec<String>,
    pub modes: Vec<String>,
    pub default_mode: String,
    pub auto_toc: bool,
    pub merge_bibliography: bool,
    pub unify_glossary: bool,
    pub journal: JournalPreset,
    pub outputs: Vec<OutputFormat>,
    pub input_dir: String,
    pub out_dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExamTarget {
    pub name: String,
    pub seed: u64,
    pub bank: String,
    pub pick: usize,
    pub shuffle_questions: bool,
    pub shuffle_choices: bool,
    pub include_solutions: bool,
    pub omr_sheet: bool,
    pub answer_key: Option<String>,
    pub journal: JournalPreset,
    pub out_file: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlidesTarget {
    pub name: String,
    pub from_target: String,
    pub title: Option<String>,
    pub theme: String,
    pub aspect_ratio: String,
    pub include_envs: Vec<String>,
    pub outputs: Vec<OutputFormat>,
    pub out_file: String,
    pub style_source: Option<String>,
}
