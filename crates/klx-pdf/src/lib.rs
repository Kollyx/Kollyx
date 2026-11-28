pub mod fonts;
pub mod html_math;
pub mod macro_expand;
pub mod math;
pub mod omr;
pub mod packages;
pub mod slides;
pub mod tikzcd;
pub mod typesetter;
pub mod writer;

pub use fonts::{FontId, SymbolClass, SymbolGlyph};
pub use html_math::{render_math_to_html, render_mixed_tex_to_html, render_tikzcd_to_svg, KLX_MATH_CSS};
pub use macro_expand::extract_and_expand_macros;
pub use math::{layout_math_formula, MathBox, MathNode, MathStyle};
pub use omr::build_omr_answer_sheet_page;
pub use packages::{preprocess_packages, AcronymDef, PackageContext};
pub use slides::{render_slides_to_pdf, SlideDeckSpec, SlideFrame};
pub use tikzcd::{parse_and_layout_tikzcd, render_tikzcd_to_canvas, CdArrow, CdArrowStyle, CdDiagram};
pub use typesetter::{
    render_latex_to_pdf, render_latex_to_pdf_with_extra_pages, BibEntrySummary, LabelMetadata,
    LayoutPreset, TypesetConfig,
};
pub use writer::{PdfCanvas, PdfDocument, PdfLinkAnnot, PdfLinkTarget, PdfOutlineEntry};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typesets_all_advanced_latex_features_and_bundled_packages_to_pdf() {
        let tex = r#"
\documentclass[11pt,twocolumn]{amsart}
\newcommand{\Spec}{\operatorname{Spec}}
\newcommand{\Z}{\mathbb{Z}}
\DeclareMathOperator{\Spa}{Spa}
\newtheorem{conjecture}{Conjecture}
\definecolor{brand}{HTML}{2563EB}
\colorlet{accent}{brand}
\newacronym{ag}{AG}{Algebraic Geometry}
\DeclareAcronym{qft}{short=QFT, long=Quantum Field Theory}
\lhead{Kollyx Engine}
\rhead{Page \thepage}
\cfoot{Page \thepage}

\begin{document}
\maketitle
\begin{abstract}
We study \ac{ag} and \ac{qft}. Subsequent use of \ac{ag} and \ac{qft} abbreviates automatically.
\end{abstract}
\tableofcontents

\chapter{Foundations}
\section{Adic Spaces and Physics}\label{sec:adic}
As shown on page \pageref{sec:adic} (\nameref{sec:adic}), we have inline math \(E = \SI{1.23e-4}{\joule}\) and angle \(\ang{45}\), chemical reactions \(\ce{H2O + CO2 <=> H2CO3}\), and quantum states:
\begin{equation}\label{eq:comp}
\pdv[2]{\psi}{x} + \dv{f}{t} = \braket{\psi}{\phi} + \mel{n}{\hat{H}}{m} + \comm{A}{B}
\end{equation}

Text formatting includes \textbf{bold}, \textit{italic}, \underline{underline}, \textsc{Small Caps}, \sout{strikethrough}, \textcolor{accent}{colored text}, and a footnote\footnote{Resolved at the bottom of the page.}\hspace{6pt}\rule{12pt}{2pt}.

\begin{conjecture}[Custom Theorem]\label{conj:main}
Every Huber pair over $\Spec(\Z)$ satisfies \eqref{eq:comp}.
\end{conjecture}
\begin{proof}
By \ref{conj:main} on page \pageref{conj:main} and \cite{scholze12}, flatness holds.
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
\begin{axis}[title=Spectral Convergence]
\addplot {sin(x)};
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
            bib_entries: Vec::new(),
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
    }
}
