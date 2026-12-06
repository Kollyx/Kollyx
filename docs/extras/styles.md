# Stylesheets for PDF and Slides (`.kxs` / `style`)

Kollyx supports a CSS-inspired stylesheet format (`.kxs` files or inline `style` strings) to customize the visual appearance of both **PDF** outputs (`klx-pdf`) and **web/slide decks** (`HTML`) from a single source of truth.

## Using a Stylesheet in `.klx`

Attach a `.kxs` file (resolved relative to the `.klx` file) or an inline stylesheet string to `paper`, `slides`, or a composable `profile`:

```klx
profile clean_slides {
    style: "themes/clean.kxs";
}

paper main use clean_slides {
    title: "Algebraic Methods";
    outputs: [pdf, html];
}

slides talk {
    from: main;
    theme: "dark";
    style: "themes/clean.kxs";
    outputs: [pdf, html];
}
```

## Syntax and Semantic Selectors

Stylesheets use standard CSS rule syntax (`selector { property: value; }`) with `/* ... */` and `// ...` comments, comma-separated selector lists, and the `:dark` pseudo-class:

```kxs
/* themes/clean.kxs */
page {
    background: #ffffff;
    color: #1a1f29;
    margin: 24mm;
    font-size: 11pt;
    accent-color: #2563eb;
}

slide {
    background: #f8fafc;
    color: #0f172a;
    accent-color: #2563eb;
}

theorem, definition {
    background: #f4f7fb;
    border-left: 3pt solid #2563eb;
    padding: 6pt 10pt;
}

:dark page, :dark slide {
    background: #11151e;
    color: #e5e9f0;
}
```

### Supported Selectors

| Selector               | PDF (`klx-pdf`) Target                              | HTML / Slides CSS Target                       |
| ---------------------- | ----------------------------------------------------- | ---------------------------------------------- |
| `page`               | Page background, ink color, margin, font size, accent | `body, .klx-page`                            |
| `slide`              | Slide background, ink color, accent                   | `.klx-slide, section.slide`                  |
| `section`            | —                                                    | `h1, h2, .klx-section`                       |
| `theorem`            | Theorem box background & left border                  | `.klx-theorem, .theorem`                     |
| `definition`         | Definition box background & left border               | `.klx-definition, .definition`               |
| `proof`              | —                                                    | `.klx-proof, .proof`                         |
| `equation`           | —                                                    | `.klx-equation, .equation`                   |
| `figure`             | —                                                    | `figure, .klx-figure`                        |
| `code`               | —                                                    | `pre, code`                                  |
| `header`, `footer` | —                                                    | `header`, `footer`                         |
| `:dark <selector>`   | Applied when `dark_mode: true` or `theme: "dark"` | `[data-theme="dark"] <selector>, <selector>` |

## Values and Units

- **Colors**: `#rgb` (e.g. `#fff`) and `#rrggbb` (e.g. `#11151e`).
- **Lengths**: `pt`, `mm`, `cm`, `px` (automatically converted to PDF points for `klx-pdf`: `1mm ≈ 2.835pt`, `1px = 0.75pt`).
- **HTML/Slides passthrough**: Properties like `padding`, `border-radius`, `font-family`, and `line-height` are emitted directly into the generated CSS for HTML and web slide decks.
