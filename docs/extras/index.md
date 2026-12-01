# Extras (Cross-Cutting Style & Composition)

- [Main Index](../index.md)
- [Composable Publication Profiles (`profile` / `use`)](profiles.md)
- [Stylesheets for PDF and Slides (`.kxs` / `style`)](styles.md)

## Why `extras/`?

Unlike [Compilation Targets](../targets/index.md) (`paper`, `exam`, `slides`, `extract`, `anthology`) — which define **what** artifact is produced — the features in `extras/` are **cross-cutting, optional layers** that customize and compose **how** those targets behave and look:

- **`profile` / `use`** encapsulates reusable configuration (preludes, anonymization rules, journal presets, output formats, and stylesheets) that can be mixed into *any* target and distributed across projects or Vellyum packages.
- **`.kxs` / `style`** provides a CSS-inspired visual layer shared across both PDF typesetting (`klx-pdf`) and web/slide decks (`HTML`), orthogonal to the document's structure or target type.

Keeping them in `extras/` separates **core target definitions** from **optional, composable presentation and workflow extensions**.
