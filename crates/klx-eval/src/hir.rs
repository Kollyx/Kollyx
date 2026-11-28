use std::collections::BTreeMap;
use klx_syntax::{ProviderEndpoint, Span};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EvalContext {
    pub anonymize: bool,
    pub solutions: bool,
    pub target_filter: Option<String>,
    pub locked: bool,
    pub offline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildPlan {
    pub preludes: BTreeMap<String, PreludeIr>,
    pub formal_sets: BTreeMap<String, FormalSpec>,
    pub source_blocks: BTreeMap<String, Vec<SourceSpec>>,
    pub targets: Vec<TargetIr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreludeIr {
    pub name: String,
    pub raw_tex: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormalSpec {
    pub name: String,
    pub toolchain: String,
    pub repo: String,
    pub repo_span: Span,
    pub rev: String,
    pub bindings: BTreeMap<String, String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSpec {
    pub id: String,
    pub chain: Vec<ProviderEndpoint>,
    pub retries: u32,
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
}

impl OutputFormat {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pdf" => Some(Self::Pdf),
            "web-paper" => Some(Self::WebPaper),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::WebPaper => "web-paper",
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
}

impl TargetIr {
    pub fn name(&self) -> &str {
        match self {
            Self::Paper(t) => &t.name,
            Self::Extract(t) => &t.name,
            Self::Anthology(t) => &t.name,
            Self::Exam(t) => &t.name,
            Self::Slides(t) => &t.name,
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
    pub outputs: Vec<OutputFormat>,
    pub variants: Vec<PaperVariant>,
    pub glossary: Option<GlossaryConfig>,
    pub web: WebConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperVariant {
    pub name: String,
    pub journal: JournalPreset,
    pub out_dir: String,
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
}
