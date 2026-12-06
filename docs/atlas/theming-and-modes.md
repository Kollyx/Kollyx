# Theming, Custom CSS & Color Modes

Atlas separates **layout theme** (`theme` + `styles`) from **color modes** (`modes` + `default_mode`).

---

## `theme` and Conditional `styles`

### Built-in Theme (`theme: "default"`)

When `theme` is `"default"` (the default if omitted), Atlas embeds a clean, responsive two-column grid stylesheet with CSS custom properties:

- `--bg`, `--fg`, `--card`, `--border`, `--accent`
- Sticky/sidebar `.atlas-toc` navigation (`260px` column) and `.atlas-card` item containers.
- `styles` is **optional**; if provided, those CSS files are appended after the base rules.

### Custom Theme (`theme: "custom"`)

Setting `theme: "custom"` signals that you are supplying your own stylesheet(s):

```klx
atlas custom_docs {
    title: "Custom Styled Atlas";
    theme: "custom";
    styles: ["styles/base.css", "styles/brand.css"];
    outputs: [web-paper];
    out_dir: "docs/atlas/";
}
```

- **Mandatory `styles`:** If `theme == "custom"` and `styles` is omitted or empty (`[]`), evaluation fails immediately with **`E0320`**.
- **Containment & Loading:** Local entries in `styles` are resolved relative to the project root (`resolve_contained_path`). Disallowed/escaping paths fail with **`E0322`**; if a valid local path cannot be found on disk, Atlas emits a **`W0322` warning** and skips that stylesheet without aborting the build. Remote `https://` and `http://` CSS URLs are emitted as `<link rel="stylesheet" href="..." />` tags in `<head>` after the base `<style>`.
- **Order of Injection:** Files in `styles` are concatenated in the exact order listed (with `/* <path> */` comments) inside `<style>` after `:root` defaults, allowing targeted overrides or full restyling.
- The `<html>` root also receives `data-atlas-theme="<theme>"` for CSS attribute selectors.

### Vellyum Theme Packages (`theme: "pkg:[@scope/]<name>@<version>"`)

You can also publish `.css` or `.kxs` theme files as a Vellyum package (`kollyx publish`, signed with `SLH-DSA` and verified by BLAKE3) and consume them directly in `atlas`:

```klx
atlas pkg_styled_docs {
    title: "Themed Docs";
    theme: "pkg:@scope/nome-tema@1.0.0";
    outputs: [web-paper];
    out_dir: "docs/atlas/";
}
```

- Install the theme package first with `kollyx install @scope/nome-tema@1.0.0` (extracted into `.kollyx/packages/@scope/nome-tema/1.0.0/`).
- Unlike `theme: "custom"`, `theme: "pkg:..."` does not require `styles: [...]` (though extra `styles` can still be layered on top, including `"pkg:other-theme/extra.css"`).
- Atlas loads `atlas-theme.css`, `theme.css`, `style.css`, `.css` files in `styles/` / `themes/`, or `.kxs` stylesheets (automatically converted to `:root` / `:root[data-theme="dark"]` CSS variables). Missing packages emit `W0322`.

---

## Color Modes (`modes` & `default_mode`)

Atlas supports multi-mode switching in `index.html`:

```klx
atlas my_docs {
    modes: ["light", "dark"];
    default_mode: "light";
}
```

- **Initial state:** `<html lang="en" data-theme="light" data-atlas-theme="default">`
- **Built-in dark variables:** `:root[data-theme="dark"]` automatically switches `--bg`, `--fg`, `--card`, `--border`, and `--accent` to a dark palette.
- **Custom modes:** You can declare additional mode names (e.g. `modes: ["light", "dark", "sepia"]`) and style `:root[data-theme="sepia"] { ... }` in a stylesheet.
- **Interactive switcher:** Every entry in `modes` renders a header button that updates `data-theme` on `document.documentElement`.
- **Validation:** `default_mode` must appear in `modes` (when `modes` is non-empty); otherwise evaluation fails with **`E0321`**.
