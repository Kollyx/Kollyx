# `kollyx doctor`

Diagnoses the local environment and project setup before running builds, proofs, or external provers. Use it to verify which toolchains are available on `PATH`, where the proof cache lives, and whether the project specification exists.

## Usage

```bash
kollyx doctor
kollyx doctor --file ./kollyx.klx
```

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `-f`, `--file <path>` | `kollyx.klx` | Path to the project specification to check for existence. |

`kollyx doctor` runs offline, does not require an existing `kollyx.klx` file, and exits with status `0`.

## Checks performed

1. **Project specification**: checks whether `kollyx.klx` (or `--file`) exists in the working directory.
2. **Native proof kernel & cache**: confirms the built-in `klx-kernel` / `klx-proof` engine is ready and prints the resolved proof cache directory (`$KOLLYX_CACHE_DIR`, or `~/.kollyx/cache` by default).
3. **External provers (`PATH`)**: probes `lean --version`, `coqc --version`, and `isabelle version`, reporting the detected version or `not found on PATH`.
4. **Typesetting & compute tools (`PATH`)**: probes `pdflatex --version` and `python --version` for LaTeX rendering and custom `compute { run: ... }` scripts.

## Example output

```text
kollyx doctor — environment & project diagnostics
  • Project spec (`kollyx.klx`): found
  • Native kernel (`klx-kernel` / `klx-proof`): ready (cache: /home/user/.kollyx/cache)
  • Lean 4 (`lean`): Lean (version 4.12.0, ...)
  • Coq/Rocq (`coqc`): not found on PATH
  • Isabelle (`isabelle`): not found on PATH
  • LaTeX (`pdflatex`): pdfTeX 3.141592653-...
  • Python (`python`): Python 3.12.4
```
