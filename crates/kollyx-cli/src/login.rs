//! `kollyx login` and `kollyx logout`: registry tokens in the operating
//! system's credential store (see `klx_backend::credentials`).

use std::io::{self, BufRead, IsTerminal, Read, Write};

use klx_backend::credentials::{self, CredentialError};
use klx_syntax::{Diagnostic, Span};

/// Where the token for `kollyx login` comes from.
pub enum TokenInput<'a> {
    /// `--token <value>`.
    Flag(&'a str),
    /// Standard input: a hidden prompt on a terminal, or the piped text.
    Stdin,
}

fn store_error(action: &str, err: CredentialError) -> Diagnostic {
    let diag = Diagnostic::error(
        "E0997",
        action,
        Span::NONE,
        format!("{} ({})", err, credentials::store_name()),
    );
    match err {
        CredentialError::Unavailable(_) => diag.with_hint(format!(
            "set the `{}` environment variable instead, or pass `--token` to `kollyx publish`",
            credentials::TOKEN_ENV
        )),
        CredentialError::Failed(_) => diag,
    }
}

/// Saves the token for `registry` and prints where it went.
pub fn login(registry: &str, input: TokenInput) -> Result<(), Diagnostic> {
    let token = match input {
        TokenInput::Flag(t) => t.trim().to_string(),
        TokenInput::Stdin => read_token(registry).map_err(|e| {
            Diagnostic::error(
                "E0998",
                "kollyx login",
                Span::NONE,
                format!("could not read the token: {e}"),
            )
        })?,
    };
    if token.is_empty() {
        return Err(Diagnostic::error("E0998", "kollyx login", Span::NONE, "no token was given")
            .with_hint("type or paste the token at the prompt, pipe it (`echo $TOKEN | kollyx login`), or pass `--token`"));
    }
    credentials::check_token(&token)
        .map_err(|why| Diagnostic::error("E0998", "kollyx login", Span::NONE, why))?;
    credentials::save_token(registry, &token).map_err(|e| store_error("kollyx login", e))?;
    println!(
        "✓ Saved the token for `{}` in {}",
        credentials::registry_key(registry),
        credentials::store_name()
    );
    println!(
        "  • `kollyx publish` and `kollyx yank` now send it to this registry without `--token`."
    );
    println!("  • Remove it with `kollyx logout`.");
    Ok(())
}

/// Removes the token for `registry`.
pub fn logout(registry: &str) -> Result<(), Diagnostic> {
    let key = credentials::registry_key(registry);
    let removed =
        credentials::delete_token(registry).map_err(|e| store_error("kollyx logout", e))?;
    if removed {
        println!(
            "✓ Removed the token for `{key}` from {}",
            credentials::store_name()
        );
    } else {
        println!(
            "• No token was stored for `{key}` in {}",
            credentials::store_name()
        );
    }
    Ok(())
}

/// Reads the token from standard input: with a hidden prompt on a terminal,
/// or the whole piped input otherwise.
fn read_token(registry: &str) -> io::Result<String> {
    let stdin = io::stdin();
    if !stdin.is_terminal() {
        let mut text = String::new();
        stdin.lock().read_to_string(&mut text)?;
        return Ok(text.trim().to_string());
    }
    eprint!(
        "Token for {} (input is hidden): ",
        credentials::registry_key(registry)
    );
    io::stderr().flush()?;
    let guard = echo::disable();
    let mut line = String::new();
    let result = stdin.lock().read_line(&mut line);
    drop(guard);
    eprintln!();
    result?;
    Ok(line.trim().to_string())
}

/// Turns terminal echo off while the token is typed, and back on when dropped.
mod echo {
    pub struct Guard {
        #[cfg(windows)]
        restore: Option<(isize, u32)>,
        #[cfg(unix)]
        active: bool,
    }

    #[cfg(windows)]
    mod console {
        pub const STD_INPUT_HANDLE: u32 = -10i32 as u32;
        pub const ENABLE_ECHO_INPUT: u32 = 0x0004;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            pub fn GetStdHandle(handle: u32) -> isize;
            pub fn GetConsoleMode(handle: isize, mode: *mut u32) -> i32;
            pub fn SetConsoleMode(handle: isize, mode: u32) -> i32;
        }
    }

    #[cfg(windows)]
    pub fn disable() -> Guard {
        use console::*;
        // SAFETY: plain Win32 console calls on the process's own input handle.
        unsafe {
            let handle = GetStdHandle(STD_INPUT_HANDLE);
            let mut mode = 0u32;
            if handle != 0 && handle != -1 && GetConsoleMode(handle, &mut mode) != 0 {
                SetConsoleMode(handle, mode & !ENABLE_ECHO_INPUT);
                return Guard {
                    restore: Some((handle, mode)),
                };
            }
        }
        Guard { restore: None }
    }

    #[cfg(windows)]
    impl Drop for Guard {
        fn drop(&mut self) {
            if let Some((handle, mode)) = self.restore {
                // SAFETY: restores the mode read in `disable`.
                unsafe { console::SetConsoleMode(handle, mode) };
            }
        }
    }

    #[cfg(unix)]
    fn stty(arg: &str) -> bool {
        std::process::Command::new("stty")
            .arg(arg)
            .stdin(std::process::Stdio::inherit())
            .status()
            .is_ok_and(|s| s.success())
    }

    #[cfg(unix)]
    pub fn disable() -> Guard {
        Guard {
            active: stty("-echo"),
        }
    }

    #[cfg(unix)]
    impl Drop for Guard {
        fn drop(&mut self) {
            if self.active {
                stty("echo");
            }
        }
    }

    #[cfg(not(any(windows, unix)))]
    pub fn disable() -> Guard {
        Guard {}
    }
}
