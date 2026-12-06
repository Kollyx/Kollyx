# Slides, Extracts, Anthologies, and Preludes

## LaTeX Preludes (`prelude`)

Defines reusable LaTeX macros and packages (which can also be imported from Vellyum packages):

````klx
prelude my_macros ```tex
\newcommand{\Adic}{\operatorname{Spa}}
\newcommand{\Oplus}{\mathcal{O}^{+}}
```
````

## Slides (`slides`)

Generates 16:9 PDF slide decks, Web-Deck HTML, and Beamer LaTeX:

```klx
slides defense {
    title: "Thesis Defense";
    authors: ["C. Almeida"];
    theme: "metropolis";
    aspect_ratio: "16:9";
    outputs: [pdf, web-paper];
}
```

## Extracts (`extract`)

Extracts only specific environments (e.g., `theorem`, `lemma`) from another target:

```klx
extract theorem_sheet {
    from: main;
    include_envs: ["theorem", "definition"];
    out_file: "dist/theorems.tex";
}
```

## Anthologies (`anthology`)

Compiles multiple papers/chapters into a single unified volume (PDF, Web-Paper, and LaTeX).
