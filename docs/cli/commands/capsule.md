# `kollyx capsule`

Packages a **reproducibility capsule**: the specification, the manuscripts, both lockfiles, the compiled PDF, and a manifest, in one archive, signed with a post-quantum signature when a key is available. Anyone with Kollyx can rebuild the paper from it and check that nothing was changed.

## Usage

```bash
kollyx capsule [-o <archive.tar.gz>] [--key <slh-dsa.key>] [--target <name>] [--dark] [--file <kollyx.klx>]
```

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `-o`, `--output <path>` | `dist/capsules/<project>-<version>-capsule.tar.gz` | Archive path. |
| `--key <path>` | `~/.kollyx/keys/slh-dsa-128s.key` when it exists | SLH-DSA secret key used to sign the capsule. Without a key, the capsule is unsigned. |
| `-t`, `--target <name>` | all | Restrict the capsule to one target. |
| `--dark` | off | Build the included PDF with the dark theme. |

## What it does

1. Runs every check offline, as [`build`](/docs/cli/commands/build.md) does. Any error aborts.
2. Collects `kollyx.klx`, the manuscripts, `kollyx.lock`, `vellyum.lock` (when the project has one), the compiled `paper.pdf`, and writes `CAPSULE_MANIFEST.json` with the BLAKE3 hash of every file.
3. Writes the archive and prints its BLAKE3 and SHA-256 digests.
4. With a key, writes a sidecar `<archive>.sig.json` with the `SLH-DSA-128s` signature and the key ID.

## Output

```text
✓ [3/3] Reproducibility Capsule packaged for main_manuscript@0.1.0 (57212 bytes, 8 file(s))
  • Archive:   dist/capsules/main_manuscript-0.1.0-capsule.tar.gz
  • Sidecar:   dist/capsules/main_manuscript-0.1.0-capsule.tar.gz.sig.json
  • BLAKE3:    15b40d37890094749a03e6545e2935adc305d290c93a52cda6ff658592dec628
  • SHA-256:   eb00ced7be97ad1511d09d89784a90cb672911b793d2153008d0879b5ab964fd
  • PQC Sig:   SLH-DSA-128s (key 094d7d131b4455dd)
```

Without a key, the last line reads `unsigned (run `kollyx keygen` to sign capsules)` and no sidecar is written.

## Examples

```bash
kollyx keygen
kollyx capsule
kollyx capsule --output dist/submission-capsule.tar.gz --key ~/keys/lab.key
```

## See also

[`keygen`](/docs/cli/commands/keygen.md) · [`bundle`](/docs/cli/commands/bundle.md) · [Reproducibility capsule](/docs/vellyum/security-pqc.md#reproducibility-capsule-kollyx-capsule)
