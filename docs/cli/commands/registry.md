# `kollyx registry`

Runs a self-hosted Vellyum registry over HTTP, or mirrors another registry into a local directory. A registry is a directory with an `index.json` and the published `.vlypkg` files; any directory can be used directly as a registry with `--registry <dir>`, and `registry serve` makes it reachable over the network.

## Usage

```bash
kollyx registry serve [--registry <dir>] [--port <n>] [--once]
kollyx registry sync [--from <url|dir>] [--registry <dir>]
```

## `registry serve`

| Option | Default | Effect |
| --- | --- | --- |
| `--registry <dir>` | `.kollyx/registry/` in the current directory | Directory to serve. It is created if needed. |
| `-p`, `--port <n>` | `4100` | Port. The server listens on `127.0.0.1` only. |
| `--once` | off | Bind the port, print the banner, and exit without serving. Useful to check that the port is free. |

```text
📦 Vellyum listening on http://127.0.0.1:4100
   ├─ Web Portal:   http://127.0.0.1:4100/
   ├─ Index API:    http://127.0.0.1:4100/api/index.json
   ├─ Publish API:  POST http://127.0.0.1:4100/publish
   └─ Storage Dir:  .kollyx/registry
```

Each connection is handled on its own thread. Stop the server with `Ctrl+C`.

### Endpoints

| Method and path | Response |
| --- | --- |
| `GET /` | An HTML portal listing every package and paper. |
| `GET /api/index.json` | The registry index: every version with its metadata, digests, signatures, formal coverage, CAS results, and yank status. |
| `GET /api/packages/<name>/<name>-<version>.vlypkg` | The package file. |
| `GET /papers/<name>/<version>/[file]` | The published web paper (`paper.html` by default) or PDF of a paper. |
| `POST /publish` (or `/api/publish`) | Receives a package from [`publish`](/docs/cli/commands/publish.md). |
| `POST /api/yank` | Receives a signed retraction from [`yank`](/docs/cli/commands/yank.md). |

Other paths return `404`. The server has no TLS: to expose it beyond the local machine, put it behind a reverse proxy that terminates HTTPS.

## `registry sync`

Copies every package of another registry into a local directory, verifying each container. Run it again to fetch only what is new.

| Option | Default | Effect |
| --- | --- | --- |
| `--from <url\|dir>` | `KOLLYX_REGISTRY`, then `https://api.vellyum.com/packages` | Registry to copy. |
| `--registry <dir>` | `.kollyx/registry/` in the current directory | Destination. |

```text
✓ Synchronized Vellyum mirror from `http://127.0.0.1:4199` -> `mirror` (1 new/updated, 0 up-to-date)
  • mirrored main_manuscript@0.1.0
```

`--from` alone also selects `sync`: `kollyx registry --from <url>`.

## Examples

```bash
# A team registry on a server
kollyx registry serve --registry /srv/vellyum --port 4100

# Publish to it and install from it
kollyx publish --registry http://127.0.0.1:4100
kollyx install core-math --registry http://127.0.0.1:4100

# An offline mirror of the public registry
kollyx registry sync --registry ./vellyum-mirror
kollyx install core-math --mirror ./vellyum-mirror
```

## See also

[Mirrors, publishing, syncing, and yank](/docs/vellyum/mirrors-and-yank.md) · [`publish`](/docs/cli/commands/publish.md) · [`install`](/docs/cli/commands/install.md)
