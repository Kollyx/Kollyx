# Quickstart Guide

## 1. Create a New Project

```bash
kollyx init paper --journal ams --dir my-paper
cd my-paper
```

Available `kollyx init` templates: `paper`, `thesis`, and `exam`.

## 2. Check Syntax, CAS, and Formal Proofs

```bash
kollyx check --offline
```

## 3. Build PDF and Web-Paper

```bash
kollyx build
```

To generate a **dark-theme** PDF (`#11151e`):

```bash
kollyx build --dark
```

You can also compile a standalone `.tex` file directly to PDF:

```bash
kollyx pdf manuscript.tex --dark -o manuscript_dark.pdf
```
