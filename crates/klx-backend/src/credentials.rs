//! Registry tokens in the operating system's secure credential store.
//!
//! `kollyx login` saves a token per registry URL; `kollyx publish` and
//! `kollyx yank` read it back, so the token never has to be passed on the
//! command line. Each platform uses its native store, with no third-party
//! dependency:
//!
//! * **Windows** — Credential Manager (`CredWriteW`/`CredReadW`/`CredDeleteW`),
//!   as a generic credential named `kollyx:<registry>`.
//! * **macOS** — the login Keychain (`SecKeychain*Password`), as a generic
//!   password with service `kollyx` and the registry URL as the account.
//! * **Linux and other Unix systems** — the Secret Service (GNOME Keyring,
//!   KWallet, KeePassXC…) through `secret-tool`, with the attributes
//!   `service=kollyx` and `registry=<url>`. The token is passed on standard
//!   input, never as an argument.
//!
//! The token is never written to a Kollyx file.

/// Service name under which every token is stored.
pub const SERVICE: &str = "kollyx";

/// Environment variable that supplies a token without the credential store
/// (for CI). It takes precedence over a stored token.
pub const TOKEN_ENV: &str = "KOLLYX_TOKEN";

/// Why a credential operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialError {
    /// The platform's credential store cannot be used here (for example,
    /// `secret-tool` is not installed or no Secret Service is running).
    Unavailable(String),
    /// The store is available but the operation failed.
    Failed(String),
}

impl std::fmt::Display for CredentialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(m) | Self::Failed(m) => f.write_str(m),
        }
    }
}

/// Where a token used for a request came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenSource {
    Flag,
    Environment,
    CredentialStore,
}

/// Human-readable name of the credential store on this platform.
pub fn store_name() -> &'static str {
    platform::NAME
}

/// The key a registry's token is stored under: the URL without a trailing
/// slash, so `https://r.example/` and `https://r.example` share one token.
pub fn registry_key(registry_url: &str) -> String {
    registry_url.trim().trim_end_matches('/').to_string()
}

/// Checks that a token can be sent in an `Authorization: Bearer` header: not
/// empty, and without whitespace or control characters (a line break would
/// let a token inject extra HTTP headers).
pub fn check_token(token: &str) -> Result<(), String> {
    if token.is_empty() {
        return Err("the token is empty".into());
    }
    if let Some(c) = token.chars().find(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "the token contains {}; registry tokens cannot contain whitespace or control characters",
            match c {
                '\n' | '\r' => "a line break".to_string(),
                ' ' | '\t' => "a space or tab".to_string(),
                other => format!("the character U+{:04X}", other as u32),
            }
        ));
    }
    Ok(())
}

/// Saves (or replaces) the token for `registry_url`.
pub fn save_token(registry_url: &str, token: &str) -> Result<(), CredentialError> {
    save_token_with(registry_url, token, platform::save)
}

fn save_token_with(
    registry_url: &str,
    token: &str,
    write_fn: impl FnOnce(&str, &str) -> Result<(), CredentialError>,
) -> Result<(), CredentialError> {
    let token = token.trim();
    check_token(token).map_err(CredentialError::Failed)?;
    write_fn(&registry_key(registry_url), token)
}

/// The stored token for `registry_url`, if any.
pub fn load_token(registry_url: &str) -> Result<Option<String>, CredentialError> {
    load_token_with(registry_url, platform::load)
}

fn load_token_with(
    registry_url: &str,
    read_fn: impl FnOnce(&str) -> Result<Option<String>, CredentialError>,
) -> Result<Option<String>, CredentialError> {
    read_fn(&registry_key(registry_url))
}

/// Removes the stored token for `registry_url`. Returns whether one existed.
pub fn delete_token(registry_url: &str) -> Result<bool, CredentialError> {
    delete_token_with(registry_url, platform::delete)
}

fn delete_token_with(
    registry_url: &str,
    delete_fn: impl FnOnce(&str) -> Result<bool, CredentialError>,
) -> Result<bool, CredentialError> {
    delete_fn(&registry_key(registry_url))
}

/// The token to send to `registry_url`: the explicit `--token`, then
/// `KOLLYX_TOKEN`, then the token saved by `kollyx login`. Errors from the
/// credential store are treated as "no token", so an unavailable store never
/// blocks a request that does not need authentication.
pub fn resolve_token(explicit: Option<&str>, registry_url: &str) -> Option<(String, TokenSource)> {
    resolve_with(explicit, std::env::var(TOKEN_ENV).ok().as_deref(), || {
        load_token(registry_url).ok().flatten()
    })
}

fn resolve_with(
    explicit: Option<&str>,
    env: Option<&str>,
    stored: impl FnOnce() -> Option<String>,
) -> Option<(String, TokenSource)> {
    let nonempty = |s: &str| {
        let t = s.trim();
        (!t.is_empty()).then(|| t.to_string())
    };
    if let Some(t) = explicit.and_then(nonempty) {
        return Some((t, TokenSource::Flag));
    }
    if let Some(t) = env.and_then(nonempty) {
        return Some((t, TokenSource::Environment));
    }
    stored()
        .as_deref()
        .and_then(nonempty)
        .map(|t| (t, TokenSource::CredentialStore))
}

// --- Windows: Credential Manager ------------------------------------------------------

#[cfg(windows)]
mod platform {
    use super::CredentialError;
    use std::ffi::c_void;
    use std::io;
    use std::ptr;

    pub const NAME: &str = "Windows Credential Manager";

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
    const ERROR_NOT_FOUND: i32 = 1168;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    struct CredentialW {
        flags: u32,
        kind: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FileTime,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
        fn CredReadW(
            target: *const u16,
            kind: u32,
            flags: u32,
            credential: *mut *mut CredentialW,
        ) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn target(key: &str) -> Vec<u16> {
        wide(&format!("{}:{}", super::SERVICE, key))
    }

    pub fn save(key: &str, token: &str) -> Result<(), CredentialError> {
        let mut target = target(key);
        let mut user = wide(super::SERVICE);
        let mut comment = wide("Kollyx registry token (kollyx login)");
        let mut blob = token.as_bytes().to_vec();
        let credential = CredentialW {
            flags: 0,
            kind: CRED_TYPE_GENERIC,
            target_name: target.as_mut_ptr(),
            comment: comment.as_mut_ptr(),
            last_written: FileTime { low: 0, high: 0 },
            credential_blob_size: blob.len() as u32,
            credential_blob: blob.as_mut_ptr(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: ptr::null_mut(),
            target_alias: ptr::null_mut(),
            user_name: user.as_mut_ptr(),
        };
        // SAFETY: every pointer refers to a live, NUL-terminated buffer for the call.
        let ok = unsafe { CredWriteW(&credential, 0) };
        blob.iter_mut().for_each(|b| *b = 0);
        if ok == 0 {
            return Err(CredentialError::Failed(format!(
                "could not save the token in {NAME}: {}",
                io::Error::last_os_error()
            )));
        }
        Ok(())
    }

    pub fn load(key: &str) -> Result<Option<String>, CredentialError> {
        let target = target(key);
        let mut credential: *mut CredentialW = ptr::null_mut();
        // SAFETY: `target` is NUL-terminated; on success the API allocates `credential`.
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
        if ok == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NOT_FOUND) {
                return Ok(None);
            }
            return Err(CredentialError::Failed(format!(
                "could not read {NAME}: {err}"
            )));
        }
        // SAFETY: `credential` was returned by `CredReadW` and is freed below.
        let token = unsafe {
            let c = &*credential;
            let bytes =
                std::slice::from_raw_parts(c.credential_blob, c.credential_blob_size as usize);
            let token = String::from_utf8_lossy(bytes).into_owned();
            CredFree(credential.cast());
            token
        };
        Ok(Some(token))
    }

    pub fn delete(key: &str) -> Result<bool, CredentialError> {
        let target = target(key);
        // SAFETY: `target` is NUL-terminated.
        let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NOT_FOUND) {
                return Ok(false);
            }
            return Err(CredentialError::Failed(format!(
                "could not delete from {NAME}: {err}"
            )));
        }
        Ok(true)
    }
}

// --- macOS: Keychain ------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod platform {
    use super::CredentialError;
    use std::ffi::c_void;
    use std::ptr;

    pub const NAME: &str = "macOS Keychain";

    type OsStatus = i32;
    const ERR_SEC_ITEM_NOT_FOUND: OsStatus = -25300;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecKeychainAddGenericPassword(
            keychain: *mut c_void,
            service_len: u32,
            service: *const u8,
            account_len: u32,
            account: *const u8,
            password_len: u32,
            password: *const c_void,
            item: *mut *mut c_void,
        ) -> OsStatus;
        fn SecKeychainFindGenericPassword(
            keychain_or_array: *const c_void,
            service_len: u32,
            service: *const u8,
            account_len: u32,
            account: *const u8,
            password_len: *mut u32,
            password: *mut *mut c_void,
            item: *mut *mut c_void,
        ) -> OsStatus;
        fn SecKeychainItemModifyAttributesAndData(
            item: *mut c_void,
            attributes: *const c_void,
            length: u32,
            data: *const c_void,
        ) -> OsStatus;
        fn SecKeychainItemFreeContent(attributes: *mut c_void, data: *mut c_void) -> OsStatus;
        fn SecKeychainItemDelete(item: *mut c_void) -> OsStatus;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }

    fn failed(action: &str, status: OsStatus) -> CredentialError {
        CredentialError::Failed(format!("could not {action} the {NAME} (OSStatus {status})"))
    }

    /// Finds the item; returns it (to be released) and optionally its data.
    fn find(
        key: &str,
        want_data: bool,
    ) -> Result<Option<(*mut c_void, Option<String>)>, CredentialError> {
        let service = super::SERVICE.as_bytes();
        let account = key.as_bytes();
        let mut len: u32 = 0;
        let mut data: *mut c_void = ptr::null_mut();
        let mut item: *mut c_void = ptr::null_mut();
        // SAFETY: lengths match the buffers; out-pointers are valid.
        let status = unsafe {
            SecKeychainFindGenericPassword(
                ptr::null(),
                service.len() as u32,
                service.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                if want_data { &mut len } else { ptr::null_mut() },
                if want_data {
                    &mut data
                } else {
                    ptr::null_mut()
                },
                &mut item,
            )
        };
        if status == ERR_SEC_ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != 0 {
            return Err(failed("read", status));
        }
        let token = if want_data && !data.is_null() {
            // SAFETY: the Keychain returned `len` bytes at `data`, freed right after.
            let bytes = unsafe { std::slice::from_raw_parts(data as *const u8, len as usize) };
            let token = String::from_utf8_lossy(bytes).into_owned();
            unsafe { SecKeychainItemFreeContent(ptr::null_mut(), data) };
            Some(token)
        } else {
            None
        };
        Ok(Some((item, token)))
    }

    pub fn save(key: &str, token: &str) -> Result<(), CredentialError> {
        let secret = token.as_bytes();
        if let Some((item, _)) = find(key, false)? {
            // SAFETY: `item` is a valid Keychain item, released after use.
            let status = unsafe {
                let s = SecKeychainItemModifyAttributesAndData(
                    item,
                    ptr::null(),
                    secret.len() as u32,
                    secret.as_ptr().cast(),
                );
                CFRelease(item);
                s
            };
            return if status == 0 {
                Ok(())
            } else {
                Err(failed("update", status))
            };
        }
        let service = super::SERVICE.as_bytes();
        let account = key.as_bytes();
        // SAFETY: lengths match the buffers; no item reference is requested.
        let status = unsafe {
            SecKeychainAddGenericPassword(
                ptr::null_mut(),
                service.len() as u32,
                service.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                secret.len() as u32,
                secret.as_ptr().cast(),
                ptr::null_mut(),
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(failed("write to", status))
        }
    }

    pub fn load(key: &str) -> Result<Option<String>, CredentialError> {
        Ok(find(key, true)?.and_then(|(item, token)| {
            // SAFETY: `item` came from `SecKeychainFindGenericPassword`.
            unsafe { CFRelease(item) };
            token
        }))
    }

    pub fn delete(key: &str) -> Result<bool, CredentialError> {
        let Some((item, _)) = find(key, false)? else {
            return Ok(false);
        };
        // SAFETY: `item` is a valid Keychain item, released after use.
        let status = unsafe {
            let s = SecKeychainItemDelete(item);
            CFRelease(item);
            s
        };
        if status == 0 {
            Ok(true)
        } else {
            Err(failed("delete from", status))
        }
    }
}

// --- Linux and other Unix systems: Secret Service via `secret-tool` ---------------------

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use super::CredentialError;
    use std::io::{ErrorKind, Write};
    use std::process::{Command, Stdio};

    pub const NAME: &str = "Secret Service (secret-tool)";

    fn secret_tool(
        args: &[&str],
        stdin: Option<&str>,
    ) -> Result<std::process::Output, CredentialError> {
        let mut child = Command::new("secret-tool")
            .args(args)
            .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == ErrorKind::NotFound {
                    CredentialError::Unavailable(
                        "`secret-tool` was not found; install it (`libsecret-tools` on Debian/Ubuntu, \
                         `libsecret` on Fedora and Arch) and make sure a Secret Service such as \
                         GNOME Keyring or KWallet is running, or set KOLLYX_TOKEN instead"
                            .into(),
                    )
                } else {
                    CredentialError::Failed(format!("could not run `secret-tool`: {e}"))
                }
            })?;
        if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
            pipe.write_all(input.as_bytes())
                .map_err(|e| CredentialError::Failed(format!("could not send the token: {e}")))?;
        }
        child
            .wait_with_output()
            .map_err(|e| CredentialError::Failed(format!("`secret-tool` failed: {e}")))
    }

    fn stderr_of(out: &std::process::Output) -> String {
        String::from_utf8_lossy(&out.stderr).trim().to_string()
    }

    pub fn save(key: &str, token: &str) -> Result<(), CredentialError> {
        let label = format!("Kollyx registry token ({key})");
        let out = secret_tool(
            &[
                "store",
                "--label",
                &label,
                "service",
                super::SERVICE,
                "registry",
                key,
            ],
            Some(token),
        )?;
        if out.status.success() {
            Ok(())
        } else {
            Err(CredentialError::Unavailable(format!(
                "the Secret Service refused to store the token: {}",
                stderr_of(&out)
            )))
        }
    }

    pub fn load(key: &str) -> Result<Option<String>, CredentialError> {
        let out = secret_tool(
            &["lookup", "service", super::SERVICE, "registry", key],
            None,
        )?;
        let token = String::from_utf8_lossy(&out.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_string();
        if out.status.success() && !token.is_empty() {
            return Ok(Some(token));
        }
        let err = stderr_of(&out);
        if err.is_empty() {
            Ok(None)
        } else {
            Err(CredentialError::Unavailable(format!(
                "could not read the Secret Service: {err}"
            )))
        }
    }

    pub fn delete(key: &str) -> Result<bool, CredentialError> {
        let existed = load(key)?.is_some();
        if !existed {
            return Ok(false);
        }
        let out = secret_tool(&["clear", "service", super::SERVICE, "registry", key], None)?;
        if out.status.success() {
            Ok(true)
        } else {
            Err(CredentialError::Failed(format!(
                "could not delete the token: {}",
                stderr_of(&out)
            )))
        }
    }
}

// --- Anything else --------------------------------------------------------------------

#[cfg(not(any(windows, unix)))]
mod platform {
    use super::CredentialError;

    pub const NAME: &str = "no credential store";

    fn unavailable() -> CredentialError {
        CredentialError::Unavailable(
            "this platform has no supported credential store; set KOLLYX_TOKEN instead".into(),
        )
    }
    pub fn save(_: &str, _: &str) -> Result<(), CredentialError> {
        Err(unavailable())
    }
    pub fn load(_: &str) -> Result<Option<String>, CredentialError> {
        Ok(None)
    }
    pub fn delete(_: &str) -> Result<bool, CredentialError> {
        Err(unavailable())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_token_beats_environment_and_store() {
        let stored = || Some("stored".to_string());
        assert_eq!(
            resolve_with(Some("flag"), Some("env"), stored),
            Some(("flag".into(), TokenSource::Flag))
        );
        assert_eq!(
            resolve_with(None, Some("env"), stored),
            Some(("env".into(), TokenSource::Environment))
        );
        assert_eq!(
            resolve_with(None, None, stored),
            Some(("stored".into(), TokenSource::CredentialStore))
        );
        // Blank values fall through to the next source.
        assert_eq!(
            resolve_with(Some("  "), Some(""), stored),
            Some(("stored".into(), TokenSource::CredentialStore))
        );
        assert_eq!(resolve_with(None, None, || None), None);
    }

    #[test]
    fn tokens_that_could_inject_headers_are_rejected() {
        assert!(check_token("abc.DEF-123_~+/=").is_ok());
        assert!(check_token("").is_err());
        assert!(
            check_token("abc\r\nX-Evil: 1")
                .unwrap_err()
                .contains("line break")
        );
        assert!(check_token("two words").unwrap_err().contains("space"));
        assert!(check_token("nul\0").unwrap_err().contains("U+0000"));
    }

    #[test]
    fn registry_keys_ignore_trailing_slashes() {
        assert_eq!(registry_key("https://r.example/"), "https://r.example");
        assert_eq!(
            registry_key(" https://r.example/api// "),
            "https://r.example/api"
        );
    }

    #[test]
    fn round_trips_a_token_through_an_in_memory_store() {
        let mut store = std::collections::HashMap::<String, String>::new();
        let registry = "https://kollyx-test.invalid/";

        assert_eq!(
            load_token_with(registry, |k| Ok(store.get(k).cloned())).unwrap(),
            None
        );
        save_token_with(registry, "first-token", |k, v| {
            store.insert(k.to_string(), v.to_string());
            Ok(())
        })
        .unwrap();
        assert_eq!(
            load_token_with(registry, |k| Ok(store.get(k).cloned()))
                .unwrap()
                .as_deref(),
            Some("first-token")
        );
        save_token_with(registry, "second-token", |k, v| {
            store.insert(k.to_string(), v.to_string());
            Ok(())
        })
        .unwrap();
        assert_eq!(
            load_token_with(registry.trim_end_matches('/'), |k| Ok(store
                .get(k)
                .cloned()))
            .unwrap()
            .as_deref(),
            Some("second-token")
        );
        assert!(delete_token_with(registry, |k| Ok(store.remove(k).is_some())).unwrap());
        assert!(!delete_token_with(registry, |k| Ok(store.remove(k).is_some())).unwrap());
        assert_eq!(
            load_token_with(registry, |k| Ok(store.get(k).cloned())).unwrap(),
            None
        );
        assert!(save_token_with(registry, "   ", |_, _| Ok(())).is_err());
    }

    /// Writes, reads, replaces and deletes a token in the real OS store. Ignored
    /// by default because sandboxed/headless environments may deny access to the
    /// Windows Credential Manager, macOS Keychain, or Linux Secret Service.
    #[test]
    #[ignore = "requires interactive OS credential store access; run with --ignored"]
    fn round_trips_a_token_through_the_system_store() {
        let registry = format!("https://kollyx-test-{}.invalid/", std::process::id());
        let _ = delete_token(&registry);
        assert_eq!(load_token(&registry).unwrap(), None);
        save_token(&registry, "first-token").unwrap();
        assert_eq!(
            load_token(&registry).unwrap().as_deref(),
            Some("first-token")
        );
        save_token(&registry, "second-token").unwrap();
        assert_eq!(
            load_token(registry.trim_end_matches('/'))
                .unwrap()
                .as_deref(),
            Some("second-token")
        );
        assert!(delete_token(&registry).unwrap());
        assert!(!delete_token(&registry).unwrap());
        assert_eq!(load_token(&registry).unwrap(), None);
        assert!(save_token(&registry, "   ").is_err());
    }
}
