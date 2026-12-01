# `kollyx search`

Lists the packages and papers of a Vellyum registry, optionally filtered by a query, with their formal coverage, CAS results, and retraction status.

## Usage

```bash
kollyx search [<query>] [--registry <url|dir>] [--mirror <url|dir>]...
```

## Options

| Option | Effect |
| --- | --- |
| `<query>` | Case-insensitive text matched against the name, title, description, kind (`paper`, `package`), authors, and keywords. Without it, every entry is listed. |
| `--registry <url\|dir>` | Registry to search. Default: `KOLLYX_REGISTRY`, then `https://api.vellyum.com/packages`. |
| `--mirror <url\|dir>` | Registry to fall back to when the previous ones cannot be reached. Repeatable. |

The registries are tried in the order of the [install chain](/docs/cli/commands/install.md#registry-chain); the first one that answers is used, and its name is printed.

## Output

```text
Kollyx Package & Paper Registry (`https://api.vellyum.com/packages`) — 2 result(s):

  • [PAPER  ] main_manuscript      v0.1.0    (Formal: 100% | CAS: 2/2) — Demo Paper
  • [PACKAGE] core-math            v0.2.1    (Formal: 85% | CAS: 12/12) [YANKED: Superseded by 0.3.0] — Core algebra macros
```

| Column | Meaning |
| --- | --- |
| `[PAPER]` / `[PACKAGE]` | The kind of entry. |
| `Formal` | Share of theorems with an `@formal` binding when it was published. |
| `CAS` | `@verify` checks passed over checks run. |
| `[YANKED: …]` | The version was retracted with [`yank`](/docs/cli/commands/yank.md); the reason follows. |

## Examples

```bash
kollyx search
kollyx search topology
kollyx search --registry ./registry
```

## See also

[`install`](/docs/cli/commands/install.md) · [`publish`](/docs/cli/commands/publish.md) · [`registry`](/docs/cli/commands/registry.md)
