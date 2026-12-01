# Mirrors, Publishing, Syncing, and Yank Retractions

## Publishing (`kollyx publish`)

By default, publishes to `https://api.vellyum.com/packages/publish` (or a custom/local registry via `--registry` or `KOLLYX_REGISTRY`):

```bash
kollyx publish
kollyx publish --mirror https://mirror.vellyum.com/packages
kollyx publish --hash sha256    # BLAKE3 is default; includes optional SHA-256
kollyx publish --dry-run
```

HTTP registries that require authentication take a bearer token. Save it once with `kollyx login`, which stores it in the system credential store (Windows Credential Manager, macOS Keychain, or the Linux Secret Service); `publish` and `yank` then send it to that registry automatically. In CI, set `KOLLYX_TOKEN` instead. See [`kollyx login`](/docs/cli/commands/login.md).

## Mirror Failover Chain

During `kollyx install` and `kollyx search`, the failover chain is ordered as:

1. Primary (`--registry`, `package.registry`, `KOLLYX_REGISTRY`, or `https://api.vellyum.com/packages`)
2. Mirrors (`--mirror`, `package.mirrors`, `KOLLYX_MIRRORS`)
3. Project-local offline cache (`.kollyx/registry`)

If a mirror is unreachable or serves an artifact with an invalid checksum or signature, the client automatically fails over to the next mirror.

## Mirroring and Self-Hosted Server (`kollyx registry`)

```bash
kollyx registry sync --from https://api.vellyum.com/packages --registry ./my-mirror
kollyx registry serve --port 4100 --registry ./my-mirror
```

## Signed Retractions (`kollyx yank`)

Marks a published version as retracted (`yanked: true`) with a reason in `index.json`, signed with the publisher's `SLH-DSA` key:

```bash
kollyx yank comm-alg@0.2.0 --reason "Superseded by 0.3.0 due to lemma typo"
kollyx yank comm-alg@0.2.0 --undo
```

Yanked versions are skipped during SemVer resolution and displayed with `[YANKED]` in `kollyx search`.
