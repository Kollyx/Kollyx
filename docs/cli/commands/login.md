# `kollyx login` and `kollyx logout`

`kollyx login` saves a registry token in the operating system's secure credential store, so [`publish`](/docs/cli/commands/publish.md) and [`yank`](/docs/cli/commands/yank.md) can authenticate without `--token`. `kollyx logout` removes it. Tokens are stored per registry URL and are never written to a Kollyx file.

## Usage

```bash
kollyx login  [--registry <url>] [--token <token>]
kollyx logout [--registry <url>]
```

## Credential stores

| System | Store | Entry |
| --- | --- | --- |
| Windows | Credential Manager | Generic credential `kollyx:<registry URL>`. Visible under *Control Panel → Credential Manager → Windows Credentials*. |
| macOS | Keychain (login keychain) | Generic password with service `kollyx` and the registry URL as the account. Visible in *Keychain Access*. |
| Linux and other Unix systems | Secret Service: GNOME Keyring, KWallet, KeePassXC, … | Item with the attributes `service=kollyx` and `registry=<registry URL>`, through `secret-tool`. |

Kollyx calls the native APIs on Windows and macOS. On Linux it runs `secret-tool` and passes the token on standard input, never as an argument. `secret-tool` comes from `libsecret-tools` (Debian, Ubuntu) or `libsecret` (Fedora, Arch), and needs a running Secret Service, which desktop sessions provide. On a server without one, use `KOLLYX_TOKEN` instead.

## Options

| Option | Effect |
| --- | --- |
| `--registry <url>` | The registry the token belongs to. Default: the `registry` of the project's `package` block, then `KOLLYX_REGISTRY`, then `https://api.vellyum.com/packages`, the same order `publish` uses. A local directory is rejected (`E0996`): only HTTP registries take tokens. |
| `--token <token>` | Take the token from the command line. Avoid it on shared machines: it ends up in the shell history. |

Without `--token`, `login` reads the token from standard input:

- on a terminal, it prompts and hides what you type;
- when standard input is a pipe or a file, it reads all of it.

```bash
kollyx login
# Token for https://api.vellyum.com/packages (input is hidden):

op read "op://Dev/Vellyum/token" | kollyx login      # from a password manager
kollyx login --registry https://registry.example.org < token.txt
```

Leading and trailing whitespace is removed. An empty token, or one that contains spaces, line breaks, or other control characters, is rejected (`E0998`): such a token could inject extra HTTP headers. Logging in again replaces the stored token.

## Which token a request uses

`publish` and `yank` pick the token for each registry they contact, the primary one and every mirror, in this order:

1. `--token <token>`;
2. the `KOLLYX_TOKEN` environment variable (for CI);
3. the token `kollyx login` saved for that registry URL.

The registry URL is compared without a trailing slash: `https://r.example/` and `https://r.example` share a token. If the credential store cannot be read, the request is sent without a token and the registry decides.

Kollyx never puts the token on the command line of another program. Plain `http://` registries receive it over Kollyx's own HTTP client; for `https://` registries, Kollyx runs `curl` and hands it the `Authorization` header through a configuration read from standard input (`curl --config -`), so other users cannot see the token in the process list. A token from `--token` or `KOLLYX_TOKEN` with whitespace or control characters is rejected before any request (`E0977`).

## Output

```text
✓ Saved the token for `https://api.vellyum.com/packages` in Windows Credential Manager
  • `kollyx publish` and `kollyx yank` now send it to this registry without `--token`.
  • Remove it with `kollyx logout`.
```

```text
✓ Removed the token for `https://api.vellyum.com/packages` from Windows Credential Manager
```

`logout` for a registry with no stored token prints `• No token was stored for …` and succeeds.

## Errors

| Code | Cause |
| --- | --- |
| `E0996` | The registry is a local directory. |
| `E0997` | The credential store failed or is unavailable (for example, `secret-tool` is not installed). The hint suggests `KOLLYX_TOKEN`. |
| `E0998` | No token was given, it could not be read, or it contains whitespace or control characters. |

## Examples

```bash
kollyx login                                        # public Vellyum registry
kollyx login --registry https://registry.example.org
kollyx publish                                      # no --token needed
kollyx logout --registry https://registry.example.org
```

In CI, skip `login` and set the token as a secret environment variable:

```bash
KOLLYX_TOKEN="$VELLYUM_TOKEN" kollyx publish
```

## See also

[`publish`](/docs/cli/commands/publish.md) · [`yank`](/docs/cli/commands/yank.md) · [Global options](/docs/cli/commands/global-options.md) · [Vellyum Security](/docs/security/vellyum-security.md)
