# `kollyx trust`

Manages the trust store: the SLH-DSA public key expected for each package. [`install`](/docs/cli/commands/install.md) checks every signed package against it.

## Usage

```bash
kollyx trust                                   # list
kollyx trust --list
kollyx trust <package> <key.pub | hex>         # pin a key
kollyx trust <package> --remove                # forget a package
```

## Options

| Option | Effect |
| --- | --- |
| `--list` | Print every entry. This is also what `kollyx trust` does without arguments. |
| `<package> <key>` | Pin the key (a `.pub` file or its hex contents) for the package. |
| `--remove` | With `<package>`: remove its entry. |
| `--trust-store <path>` | Use this store instead of the default, with any of the forms above. |

## The trust store

The store is a TOML file at `~/.kollyx/trusted_keys.toml`, or at `KOLLYX_TRUST_STORE`, or at `--trust-store`. Each entry records the package, the key ID, the public key, and how it was added:

| Mode | Added by | Meaning |
| --- | --- | --- |
| `pinned` | `kollyx trust <package> <key>` | You chose this key explicitly. |
| `tofu` | the first `kollyx install` of a signed package | *Trust on first use*: the key that signed the first download. |

Once a package has an entry, `install` rejects any download of it signed by another key, and any unsigned download. See [Verification](/docs/cli/commands/install.md#verification).

## Pinning a key

The key is a path to an `slh-dsa-128s.pub` file or its hexadecimal contents, as published by the package author (generated with [`keygen`](/docs/cli/commands/keygen.md)). Pinning before the first install protects that install too; trust on first use only protects later ones.

```text
✓ Pinned SLH-DSA key `0faf26f43c1352ad` for `demo-pkg` in `~/.kollyx/trusted_keys.toml`
```

Pinning a package that already has an entry replaces it, which is how you accept a key rotation.

## Listing

```text
Kollyx PQC Trust Store (~/.kollyx/trusted_keys.toml — 2 pinned/TOFU key(s)):
  • demo-pkg               key=0faf26f43c1352ad [pinned] (dcb45589416dbfc8...)
  • main_manuscript        key=094d7d131b4455dd [tofu] (d15c08be38516014...)
```

## Removing

```text
✓ Removed `demo-pkg` from `~/.kollyx/trusted_keys.toml`
```

Removing a package that is not in the store prints `• `name` was not in …` and succeeds.

## Examples

```bash
kollyx trust core-math ./keys/core-math-author.pub
kollyx trust core-math 7f3a…e91c
kollyx trust --list
kollyx trust core-math --remove
kollyx trust --trust-store ./ci-trust.toml --list
```

## See also

[Trust store, TOFU, and `--require-pqc`](/docs/vellyum/security-pqc.md#trust-store-tofu-and---require-pqc) · [`install`](/docs/cli/commands/install.md) · [`keygen`](/docs/cli/commands/keygen.md)
