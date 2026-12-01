# `kollyx keygen`

Generates the two post-quantum keypairs Kollyx uses: an **SLH-DSA-128s** signing key (NIST FIPS 205) and an **ML-KEM-768** encryption key (NIST FIPS 203).

## Usage

```bash
kollyx keygen [--dir <dir>]
```

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `-d`, `--dir <dir>` | `~/.kollyx/keys/` | Where to write the keys. The directory is created if needed. |

Running `keygen` again **replaces** the keys in that directory. Keep a copy of the secret keys: packages signed with a lost key can no longer be yanked by you, and packages encrypted for a lost key cannot be decrypted.

## Files

| File | Size | Used by |
| --- | --- | --- |
| `slh-dsa-128s.key` | 64 bytes | [`publish`](/docs/cli/commands/publish.md), [`yank`](/docs/cli/commands/yank.md), and [`capsule`](/docs/cli/commands/capsule.md) sign with it. Keep it secret. |
| `slh-dsa-128s.pub` | 32 bytes | Share it so others can [`trust`](/docs/cli/commands/trust.md) your packages. |
| `ml-kem-768.key` | 2400 bytes | [`install --kem-key`](/docs/cli/commands/install.md) decrypts packages encrypted for you. Keep it secret. |
| `ml-kem-768.pub` | 1184 bytes | Others pass it to [`publish --encrypt-for`](/docs/cli/commands/publish.md). `publish --private` uses your own. |

Keys are stored as hexadecimal text. A key ID, the first 8 bytes of the BLAKE3 hash of the public key, identifies each key in outputs and in the trust store.

The commands that sign look for `~/.kollyx/keys/slh-dsa-128s.key` automatically; keys in another directory must be passed with `--key`.

## Output

```text
✓ Generated post-quantum keypairs (NIST FIPS 205 SLH-DSA + FIPS 203 ML-KEM-768):
  • SLH-DSA Key ID:     094d7d131b4455dd
  • SLH-DSA Public key: ~/.kollyx/keys/slh-dsa-128s.pub (32 bytes)
  • SLH-DSA Secret key: ~/.kollyx/keys/slh-dsa-128s.key (64 bytes)
  • ML-KEM Key ID:      5cd7d63a26508995
  • ML-KEM Public key:  ~/.kollyx/keys/ml-kem-768.pub (1184 bytes)
  • ML-KEM Secret key:  ~/.kollyx/keys/ml-kem-768.key (2400 bytes)
  • Note:               `kollyx publish` signs with SLH-DSA and `--private`/`--encrypt-for` encrypts with ML-KEM-768.
```

## Examples

```bash
kollyx keygen
kollyx keygen --dir ~/lab-keys
```

## See also

[Post-Quantum Cryptography](/docs/security/post-quantum-cryptography.md) · [`trust`](/docs/cli/commands/trust.md) · [`publish`](/docs/cli/commands/publish.md)
