# Creating a Custom CSS Theme for Atlas

Atlas injects custom CSS files **after** its built-in stylesheet inside `<style>` in `index.html` and every generated `.html` page. You can either override only the color variables (`:root`, `:root[data-theme="dark"]`) or restyle any layout class.

---

## 1. Enable a Custom Theme in `.klx`

Set `theme: "custom"` and provide one or more CSS paths in `styles` (required when `theme: "custom"` — omitting `styles` triggers `E0320`, and missing files trigger `W0322`):

```klx
atlas my_docs {
    title: "My Custom Atlas";
    theme: "custom";
    styles: [
        "styles/atlas-theme.css",
        "https://cdn.example.com/atlas-extra.css"
    ];
    modes: ["light", "dark"];
    default_mode: "dark";
    outputs: [web-paper];
    input_dir: "docs/";
    out_dir: "docs/atlas/";
}
```

Local `.css` paths are inlined into `<style>`, and remote `https://` / `http://` URLs are emitted as `<link rel="stylesheet" href="..." />` in `<head>`.

---

## 2. Base Theme Color Variables

The base Atlas theme defines 10 CSS custom properties for `light` (`:root`) and `dark` (`:root[data-theme="dark"]`):

| Variable | Light (`:root`) | Dark (`:root[data-theme="dark"]`) | Usage |
| --- | --- | --- | --- |
| `--bg` | `#ffffff` | `#0b0d12` | Page background & sticky top bar background |
| `--surface` | `#f8fafc` | `#11141b` | Cards, buttons, filter input, code block body, nav hover |
| `--surface-2` | `#f1f5f9` | `#161a23` | Code block header bar (`.atlas-codehead`) |
| `--fg` | `#0f172a` | `#e2e8f0` | Primary text, headings, active links, code text |
| `--muted` | `#64748b` | `#94a3b8` | Sidebar links, breadcrumbs, source path, TOC links |
| `--border` | `#e2e8f0` | `#1e2430` | Borders, dividers, table cells, macOS code dots |
| `--accent` | `#6366f1` | `#818cf8` | Links, focus/hover borders, blockquote left bar |
| `--accent-soft` | `rgba(99, 102, 241, 0.12)` | `rgba(129, 140, 248, 0.14)` | Active sidebar item background (`.atlas-nav-link.active`) |
| `--code-pill-bg` | `rgba(99, 102, 241, 0.10)` | `rgba(99, 102, 241, 0.18)` | Inline `<code>` pill background |
| `--code-pill-fg` | `#4338ca` | `#a5b4fc` | Inline `<code>` pill & `DOCS` badge text color |

---

## 3. Complete Base Theme Starter (`atlas-theme.css`)

Copy the base theme below into `styles/atlas-theme.css` and customize any colors, fonts, spacing, or radii:

```css
/* =========================================================
   Atlas Base Theme Template
   ========================================================= */

/* 1. Light mode variables (default) */
:root {
  --bg: #ffffff;
  --surface: #f8fafc;
  --surface-2: #f1f5f9;
  --fg: #0f172a;
  --muted: #64748b;
  --border: #e2e8f0;
  --accent: #6366f1;
  --accent-soft: rgba(99, 102, 241, 0.12);
  --code-pill-bg: rgba(99, 102, 241, 0.10);
  --code-pill-fg: #4338ca;
}

/* 2. Dark mode variables */
:root[data-theme="dark"] {
  --bg: #0b0d12;
  --surface: #11141b;
  --surface-2: #161a23;
  --fg: #e2e8f0;
  --muted: #94a3b8;
  --border: #1e2430;
  --accent: #818cf8;
  --accent-soft: rgba(129, 140, 248, 0.14);
  --code-pill-bg: rgba(99, 102, 241, 0.18);
  --code-pill-fg: #a5b4fc;
}

/* 3. Optional extra mode (add "sepia" to `modes` in .klx) */
:root[data-theme="sepia"] {
  --bg: #f7f2e7;
  --surface: #efe8d8;
  --surface-2: #e7decb;
  --fg: #2c241b;
  --muted: #6e5f4f;
  --border: #d8ccb8;
  --accent: #b45309;
  --accent-soft: rgba(180, 83, 9, 0.12);
  --code-pill-bg: rgba(180, 83, 9, 0.10);
  --code-pill-fg: #92400e;
}

/* 4. Base typography & reset */
* { box-sizing: border-box; }
body {
  margin: 0;
  font-family: Inter, system-ui, -apple-system, sans-serif;
  background: var(--bg);
  color: var(--fg);
  line-height: 1.65;
}

/* 5. Top bar */
.atlas-topbar {
  position: sticky; top: 0; z-index: 30;
  display: flex; justify-content: space-between; align-items: center;
  height: 56px; padding: 0 1.5rem;
  background: var(--bg);
  border-bottom: 1px solid var(--border);
}
.atlas-brand {
  display: flex; align-items: center; gap: 0.75rem;
  font-weight: 700; font-size: 1rem;
  color: var(--fg); text-decoration: none;
}
.atlas-badge {
  font-size: 0.68rem; font-weight: 600; letter-spacing: 0.06em;
  padding: 0.15rem 0.5rem; border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--surface); color: var(--code-pill-fg);
}
.atlas-top-actions { display: flex; align-items: center; gap: 0.5rem; }
.atlas-btn {
  display: inline-flex; align-items: center; gap: 0.35rem;
  padding: 0.35rem 0.7rem; border-radius: 6px;
  font-size: 0.8rem; font-weight: 500;
  border: 1px solid var(--border);
  background: var(--surface); color: var(--fg);
  cursor: pointer; text-decoration: none;
}
.atlas-btn:hover { border-color: var(--accent); }

/* 6. Three-column shell */
.atlas-shell {
  display: grid;
  grid-template-columns: 260px minmax(0, 1fr) 220px;
  max-width: 1440px;
  margin: 0 auto;
  min-height: calc(100vh - 56px);
}

/* 7. Left sidebar & search filter */
.atlas-left {
  position: sticky; top: 56px; height: calc(100vh - 56px); overflow-y: auto;
  padding: 1.25rem 1rem;
  border-right: 1px solid var(--border);
}
.atlas-filter {
  width: 100%; padding: 0.5rem 0.75rem; margin-bottom: 1rem;
  border-radius: 6px; border: 1px solid var(--border);
  background: var(--surface); color: var(--fg);
  font-size: 0.85rem; outline: none;
}
.atlas-filter:focus { border-color: var(--accent); }
.atlas-nav-link {
  display: block; padding: 0.38rem 0.65rem; border-radius: 6px;
  color: var(--muted); text-decoration: none;
  font-size: 0.875rem; margin-bottom: 2px;
}
.atlas-nav-link:hover { color: var(--fg); background: var(--surface); }
.atlas-nav-link.active { color: var(--fg); background: var(--accent-soft); font-weight: 600; }
.atlas-nav-group { margin: 0.35rem 0; }
.atlas-nav-group summary {
  cursor: pointer; padding: 0.38rem 0.65rem; border-radius: 6px;
  font-size: 0.875rem; font-weight: 500;
  color: var(--muted); list-style: none;
}
.atlas-nav-group summary:hover { color: var(--fg); }
.atlas-nav-children {
  padding-left: 0.75rem;
  border-left: 1px solid var(--border);
  margin-left: 0.65rem;
}

/* 8. Center main content */
.atlas-center {
  padding: 2rem 3rem;
  max-width: 880px; width: 100%; margin: 0 auto;
}
.atlas-page-meta { display: flex; justify-content: space-between; align-items: flex-start; gap: 1rem; }
.atlas-breadcrumb { font-size: 0.8rem; color: var(--muted); margin-bottom: 0.25rem; }
.atlas-source-path { font-family: ui-monospace, SFMono-Regular, monospace; font-size: 0.75rem; color: var(--muted); }
.atlas-page-title {
  font-size: 2.15rem; line-height: 1.2;
  margin: 0.5rem 0 1.25rem; padding-bottom: 1rem;
  border-bottom: 1px solid var(--border);
}
.atlas-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 1rem 1.25rem;
  margin-bottom: 1rem;
}

/* 9. Rendered Markdown, tables, code blocks, math & diagrams */
.atlas-doc h2 { margin-top: 2rem; font-size: 1.35rem; }
.atlas-doc h3 { margin-top: 1.4rem; font-size: 1.1rem; }
.atlas-doc a { color: var(--accent); text-decoration: none; }
.atlas-doc a:hover { text-decoration: underline; }
.atlas-doc code {
  background: var(--code-pill-bg); color: var(--code-pill-fg);
  padding: 0.14rem 0.4rem; border-radius: 4px;
  font-size: 0.88em; font-family: ui-monospace, SFMono-Regular, monospace;
}
.atlas-codeblock {
  background: var(--surface); border: 1px solid var(--border);
  border-radius: 8px; overflow: hidden; margin: 1rem 0;
}
.atlas-codehead {
  display: flex; align-items: center; gap: 0.5rem;
  padding: 0.45rem 0.85rem;
  background: var(--surface-2); border-bottom: 1px solid var(--border);
}
.atlas-dots { display: inline-flex; gap: 5px; margin-right: 0.35rem; }
.atlas-dots i { width: 9px; height: 9px; border-radius: 50%; background: var(--border); display: inline-block; }
.atlas-lang { font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); margin-right: auto; }
.atlas-copy-btn {
  background: transparent; border: 1px solid var(--border);
  color: var(--muted); border-radius: 5px;
  padding: 0.15rem 0.5rem; font-size: 0.72rem; cursor: pointer;
}
.atlas-copy-btn:hover { color: var(--fg); border-color: var(--accent); }
.atlas-codeblock pre { margin: 0; padding: 0.9rem 1rem; overflow-x: auto; background: transparent; }
.atlas-codeblock pre code { background: transparent; color: var(--fg); padding: 0; font-size: 0.86rem; }
.atlas-doc blockquote {
  border-left: 3px solid var(--accent);
  margin: 0.85rem 0; padding: 0.25rem 1rem; color: var(--muted);
}
.atlas-doc table { border-collapse: collapse; width: 100%; margin: 1rem 0; }
.atlas-doc th, .atlas-doc td { border: 1px solid var(--border); padding: 0.5rem 0.75rem; text-align: left; }
.atlas-math { overflow-x: auto; padding: 0.4rem 0; }
.mermaid { margin: 1rem 0; text-align: center; }

/* 10. Right sidebar ("On this page") */
.atlas-right {
  position: sticky; top: 56px; height: calc(100vh - 56px); overflow-y: auto;
  padding: 1.75rem 1.25rem;
}
.atlas-onthispage h3 {
  font-size: 0.78rem; text-transform: uppercase;
  letter-spacing: 0.05em; color: var(--muted); margin: 0 0 0.75rem;
}
.atlas-onthispage ul { list-style: none; padding: 0; margin: 0; border-left: 1px solid var(--border); }
.atlas-onthispage li a {
  display: block; padding: 0.25rem 0 0.25rem 0.85rem;
  font-size: 0.82rem; color: var(--muted); text-decoration: none;
}
.atlas-onthispage li a:hover { color: var(--accent); }

/* 11. Responsive breakpoints */
@media (max-width: 1100px) {
  .atlas-shell { grid-template-columns: 240px minmax(0, 1fr); }
  .atlas-right { display: none; }
}
@media (max-width: 780px) {
  .atlas-shell { grid-template-columns: 1fr; }
  .atlas-left { position: static; height: auto; border-right: none; border-bottom: 1px solid var(--border); }
  .atlas-center { padding: 1.25rem; }
}
```

---

## 4. All HTML Selectors & Classes Reference

| Selector | Element / Role |
| --- | --- |
| `html[data-theme="<mode>"]` | Active color mode (`light`, `dark`, or custom mode) |
| `html[data-atlas-theme="<theme>"]` | Configured `theme` value from the `atlas` block |
| `.atlas-topbar` | Sticky 56px top navigation header |
| `.atlas-brand` | Brand title link on the left of the top bar |
| `.atlas-badge` | `DOCS` pill badge next to the brand title |
| `.atlas-top-actions` | Container for mode switcher buttons and `← Home` |
| `.atlas-btn` | Mode buttons and `Copy page` / `← Home` buttons |
| `.atlas-shell` | 3-column grid wrapper (`260px` / `minmax(0, 1fr)` / `220px`) |
| `.atlas-left` | Sticky left sidebar container |
| `.atlas-filter` | `Filter docs...` live search `<input>` |
| `#atlas-sidebar-nav` | `<nav>` wrapping all sidebar links |
| `.atlas-nav-link`, `.atlas-nav-link.active` | Sidebar page links and active-page highlight |
| `.atlas-nav-sub` | Links nested inside a folder group |
| `.atlas-nav-group`, `summary`, `.atlas-nav-children` | Collapsible `<details>` folder groups |
| `.atlas-center` | Center article column (`max-width: 880px`) |
| `.atlas-page-meta`, `.atlas-breadcrumb`, `.atlas-source-path` | Top metadata row (`Docs › ...`, source path, `Copy page`) |
| `.atlas-page-title` | Main `<h1>` heading at the top of the page |
| `.atlas-card` | Card container for API items and input doc sections |
| `.atlas-doc` | Wrapper around rendered Markdown HTML |
| `.atlas-codeblock`, `.atlas-codehead`, `.atlas-dots`, `.atlas-lang`, `.atlas-copy-btn` | Styled code block with macOS dots, language label, and copy button |
| `.atlas-math`, `.mermaid` | MathJax display blocks and Mermaid diagram containers |
| `.atlas-right`, `.atlas-onthispage` | Sticky right sidebar and `"On this page"` heading links |
