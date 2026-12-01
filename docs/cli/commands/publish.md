# `kollyx publish`

Packages the project as a signed `.vlypkg` container and publishes it to a Vellyum registry (and its mirrors). A project is published as a **package** (reusable `.klx` modules) or a **paper** (a compiled manuscript with its PDF and web paper).

## Usage

```bash
kollyx publish [--registry <url|dir>] [--mirror <url|dir>]... [--kind package|paper]
               [--key <slh-dsa.key>] [--private] [--encrypt-for <ml-kem.pub>]...
               [--hash blake3|sha256] [--token <token>] [--dry-run] [--file <kollyx.klx>]
```

## Options

| Option                   | Default                                                                                   | Effect                                                                                          |
| ------------------------ | ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `--registry <url\|dir>` | `package.registry`, then `KOLLYX_REGISTRY`, then `https://api.vellyum.com/packages` | Where to publish: an `http(s)://` URL or a local directory.                                   |
| `--mirror <url\|dir>`   |                                                                                           | Also publish to this registry. Repeatable; added to the `mirrors` of the `package` block.   |
| `--kind <kind>`        | from the `package` block; `paper` without one                                         | `package` or `paper`.                                                                       |
| `--key <path>`         | `~/.kollyx/keys/slh-dsa-128s.key` when it exists                                        | Sign the package with this SLH-DSA key. Without a key the package is unsigned.                  |
| `--private`            | off                                                                                       | Encrypt the payload for your own ML-KEM key (`~/.kollyx/keys/ml-kem-768.pub`).                |
| `--encrypt-for <path>` |                                                                                           | Encrypt the payload for this ML-KEM-768 public key. Repeatable: each recipient gets a key slot. |
| `--hash <alg>`         | `blake3`                                                                                | Container digest: `blake3`, or `sha256` to also record a SHA-256 digest.                    |
| `--token <token>`      | `KOLLYX_TOKEN`, then the token saved by [`kollyx login`](/docs/cli/commands/login.md) for each registry    | Sent as `Authorization: Bearer <token>` to HTTP registries. Not needed after `kollyx login`.  |
| `--dry-run`            | off                                                                                       | Build and sign the package and write it to `dist/kpm/`, without publishing.                   |

## What it does

1. Runs every check offline, as [`build`](/docs/cli/commands/build.md) does. Any error aborts: a package is never published with failing checks.
2. Collects the payload: the `.klx` sources, the manuscripts, the compiled outputs for papers, and Markdown documentation generated from the docstrings (as [`doc`](/docs/cli/commands/doc.md) writes it).
3. Writes the [`.vlypkg` container](/docs/vellyum/security-pqc.md): a manifest readable without decompression, the TAR+GZIP payload (or its ML-KEM-encrypted envelope), and a trailer with the digests and the SLH-DSA signature.
4. Saves it as `dist/kpm/<name>-<version>.vlypkg`.
5. Unless `--dry-run`, uploads it: to a local directory directly, or with `POST /publish` to an HTTP registry. Then to each mirror; a failed mirror is reported but does not fail the publish.

The registry index records the formal coverage and CAS results, which [`search`](/docs/cli/commands/search.md) shows. A local registry accepts a new upload of an existing version and replaces it.

## Output

```text
✓ [3/3] Published [paper] main_manuscript@0.1.0 (65656 bytes, 11 file(s))
  • Archive:   dist/kpm/main_manuscript-0.1.0.vlypkg
  • Registry:  https://api.vellyum.com/packages
  • Mirror ✓:  https://mirror.example.org
  • BLAKE3:    d588d7211c2b8fdde6e58a8c173c8d59af392a552aa65cd00878976a6114f426
  • SHA-256:   ffc2dac316f830d7307b324a2ea4429e481d235760c75deb4b174fd9db2ac370
  • PQC Sig:   SLH-DSA-SHA2-128s (signed)
  • Proofs:    Formalization Coverage 100% | CAS 2/2
```

With `--dry-run`, the first line reads `Packaged (dry-run)`. Encrypted packages add `• Encrypted: ML-KEM-768 (n recipient(s))`.

## Examples

```bash
kollyx keygen                                   # once
kollyx login                                    # once: saves the registry token
kollyx publish --dry-run
kollyx publish
kollyx publish --registry ./registry --mirror https://mirror.example.org
kollyx publish --private                        # only you can install it
kollyx publish --encrypt-for alice.pub --encrypt-for bob.pub
```

## See also

[`login`](/docs/cli/commands/login.md) · [`install`](/docs/cli/commands/install.md) · [`yank`](/docs/cli/commands/yank.md) · [`registry`](/docs/cli/commands/registry.md) · [Packages and papers](/docs/vellyum/packages-and-papers.md) · [Mirrors and publishing](/docs/vellyum/mirrors-and-yank.md)
