pub mod fonts;
pub mod html_math;
pub mod macro_expand;
pub mod math;
pub mod omr;
pub mod packages;
pub mod plot;
pub mod slides;
pub mod style;
pub mod tikzcd;
pub mod typesetter;
pub mod writer;

pub use fonts::{FontId, SymbolClass, SymbolGlyph};
pub use html_math::{
    KLX_MATH_CSS, render_math_to_html, render_mixed_tex_to_html, render_tikzcd_to_svg,
};
pub use macro_expand::extract_and_expand_macros;
pub use math::{MathBox, MathNode, MathStyle, layout_math_formula};
pub use omr::build_omr_answer_sheet_page;
pub use packages::{
    AcronymDef, CustomTheoremSpec, PackageContext, TheoremStyleKind, preprocess_packages,
};
pub use plot::{PlotKind, PlotSeries, PlotSpec, render_plot_to_canvas, render_plot_to_svg};
pub use slides::{SlideDeckSpec, SlideFrame, render_slides_to_pdf};
pub use style::{PdfStyleOverrides, StyleRule, StyleSelector, StyleSheet};
pub use tikzcd::{
    CdArrow, CdArrowStyle, CdDiagram, parse_and_layout_tikzcd, render_tikzcd_to_canvas,
};
pub use typesetter::{
    BibEntrySummary, LabelMetadata, LayoutPreset, TypesetConfig, render_latex_to_pdf,
    render_latex_to_pdf_with_extra_pages,
};
pub use writer::{PdfCanvas, PdfDocument, PdfLinkAnnot, PdfLinkTarget, PdfOutlineEntry};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typesets_all_advanced_latex_features_and_bundled_packages_to_pdf() {
        let tex = r#"
\documentclass[11pt,twocolumn]{amsart}
\usepackage[style=authoryear]{biblatex}
\newcommand{\Spec}{\operatorname{Spec}}
\newcommand{\Z}{\mathbb{Z}}
\DeclareMathOperator{\Spa}{Spa}
\DeclarePairedDelimiter{\norm}{\lVert}{\rVert}
\NewDocumentCommand{\Coh}{O{i} m}{H^{#1}_{\mathrm{et}}(#2)}
\theoremstyle{definition}
\newtheorem{conjecture}{Conjecture}[section]
\declaretheorem[style=remark,name=Observation,sibling=conjecture]{obs}
\definecolor{brand}{HTML}{2563EB}
\colorlet{accent}{brand}
\newacronym{ag}{AG}{Algebraic Geometry}
\DeclareAcronym{qft}{short=QFT, long=Quantum Field Theory}
\newglossaryentry{sheaf}{name={Sheaf}, description={A presheaf satisfying descent on open covers}}
\makeindex
\newboolean{showdetails}
\setboolean{showdetails}{true}
\lhead{Kollyx Engine}
\rhead{Page \thepage}
\cfoot{Page \thepage}

\begin{document}
\maketitle
\begin{abstract}
We study \ac{ag}, \ac{qft}, and \gls{sheaf}. Subsequent use of \ac{ag} and \ac{qft} abbreviates automatically.
\end{abstract}
\tableofcontents

\begin{comment}
This entire comment block must be stripped by conditional compilation!
\end{comment}

\chapter{Foundations}
\section{Adic Spaces and Physics}\label{sec:adic}
As shown on page \pageref{sec:adic} (\nameref{sec:adic}), we have inline math \(E = \SI{1.23e-4}{\joule}\) and angle \(\ang{45}\), chemical reactions \(\ce{H2O + CO2 <=> H2CO3}\), Unicode math \(∀ x ∈ ℝ, \norm*{x} ≥ 0\), and quantum states:
\begin{equation}\label{eq:comp}
\pdv[2]{\psi}{x} + \dv{f}{t} = \braket{\psi}{\phi} + \mel{n}{\hat{H}}{m} + \comm{A}{B} + \Coh{X} + \Coh[2]{Y}
\end{equation}

\ifthenelse{\boolean{showdetails}}{Conditional compilation included this detailed paragraph with \index{Huber pair} and \index{Adic space!affinoid}.}{Skipped fallback}

Text formatting includes \textbf{bold}, \textit{italic}, \underline{underline}, \textsc{Small Caps}, \sout{strikethrough}, \textcolor{accent}{colored text}, and a footnote\footnote{Resolved at the bottom of the page.}\hspace{6pt}\rule{12pt}{2pt}.

\begin{conjecture}[Custom Theorem]\label{conj:main}
Every Huber pair over $\Spec(\Z)$ satisfies \eqref{eq:comp} with norm $\norm*{f} \le 1$.
\end{conjecture}
\begin{obs}[Structural Remark]\label{obs:sub}
Contextual references via cleveref resolve \cref{conj:main} and plural \Cref{conj:main,obs:sub}.
\end{obs}
\begin{proof}
By \cref{conj:main} on page \pageref{conj:main} and \textcite{scholze12} \parencite{scholze12}, flatness holds.
\end{proof}

\begin{tcolorbox}[title=Key Summary Box]
Boxed highlight with custom header bar.
\end{tcolorbox}

\begin{enumerate}[label=(\alph*)]
\item First item with alphabetic label.
\item Second item.
\end{enumerate}

\begin{table}
\caption{Cohomology Dimensions}\label{tab:coh}
\begin{tabular}{lcc}
\hline
Degree & Rank & Torsion \\
\hline
$H^0$ & $1$ & $0$ \\
$H^1$ & $2g$ & $\Z/p\Z$ \\
\hline
\end{tabular}
\end{table}

\begin{figure}
\caption{Commutative Diagram and Spectral Plot}\label{fig:plot}
\begin{tikzpicture}
\draw (0,0) -- (2,1) -- (4,0);
\node at (2,1) {Apex};
\end{tikzpicture}
\end{figure}

\begin{tikzpicture}
\begin{axis}[title=Spectral Convergence, xlabel=Iteration $k$, ylabel=Residual, legend entries={Analytic,Discrete}]
\addplot {sin(x)};
\addplot coordinates { (-4,-0.5) (-2,0.2) (0,0.8) (2,1.1) (4,0.9) };
\end{axis}
\end{tikzpicture}

\begin{tikzcd}
Y \times_X Y \arrow[r, "p_1"] \arrow[d, "p_2"'] \arrow[dr, dashed, "\Delta"] & Y \arrow[d, "f", two heads] \\
Y \arrow[r, "f"', hook] & X
\end{tikzcd}

\begin{lstlisting}[language=Lean4]
theorem etale_descent : IsExact CechComplex := by
  exact adic_flatness
\end{lstlisting}

\printacronyms
\printindex

\begin{thebibliography}{9}
\bibitem{scholze12} Peter Scholze, Perfectoid Spaces, Publ. Math. IHES (2012).
\end{thebibliography}
\end{document}
"#;

        let cfg = TypesetConfig {
            preset: LayoutPreset::Ams,
            title: "Comprehensive LaTeX Engine Test".to_string(),
            authors: vec!["C. Almeida".to_string()],
            anonymize: false,
            dark_mode: false,
            bib_entries: Vec::new(),
            style: None,
            plots: std::collections::BTreeMap::new(),
        };

        let pdf_bytes = render_latex_to_pdf(tex, &cfg);
        assert!(pdf_bytes.starts_with(b"%PDF-1.4"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        let pdf_text = String::from_utf8_lossy(&pdf_bytes);
        assert!(pdf_text.contains("/Subtype /Link"));
        assert!(pdf_text.contains("/Annots"));
        assert!(pdf_text.contains("/Type /Outlines"));
        assert!(pdf_text.contains("/PageMode /UseOutlines"));
        assert!(pdf_bytes.len() > 4000);

        let dark_cfg = TypesetConfig {
            dark_mode: true,
            ..cfg
        };
        let dark_pdf = render_latex_to_pdf(tex, &dark_cfg);
        assert!(dark_pdf.starts_with(b"%PDF-1.4"));
        let dark_text = String::from_utf8_lossy(&dark_pdf);
        assert!(dark_text.contains("0.067 0.082 0.118 rg"));
        assert!(dark_text.contains("0.900 0.930 0.950 rg"));
    }

    #[test]
    fn renders_inline_formatting_and_math_in_section_headings() {
        let tex = r#"
\begin{document}
\tableofcontents
\section{Constants (\texttt{let}) and $x^2$}
Body text.
\end{document}
"#;
        let cfg = TypesetConfig {
            preset: LayoutPreset::Ams,
            title: "Section Heading Test".to_string(),
            authors: vec!["Tester".to_string()],
            anonymize: false,
            dark_mode: false,
            bib_entries: Vec::new(),
            style: None,
            plots: std::collections::BTreeMap::new(),
        };
        let pdf_bytes = render_latex_to_pdf(tex, &cfg);
        let pdf_text = String::from_utf8_lossy(&pdf_bytes);
        // Mono font (/F5) is emitted for \texttt{let} inside the section heading.
        assert!(pdf_text.contains("/F5"), "{pdf_text}");
        assert!(pdf_text.contains("(let)"), "{pdf_text}");
        assert!(!pdf_text.contains("textttlet"), "{pdf_text}");
    }
}
