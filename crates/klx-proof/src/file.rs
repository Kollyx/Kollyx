use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::fmt;
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
};

use crate::{
    Checked, ElabError, ProofWarning, Session,
    syntax::{Decl, Import, NotationRule, parse_file_with_notations, parse_imports},
};

pub(crate) mod stdlib;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProofSource {
    /// Canonical file path or virtual `std:` path.
    pub path: PathBuf,
    pub text: String,
    embedded: bool,
}

impl ProofSource {
    pub fn local_path(&self) -> Option<&Path> {
        (!self.embedded).then_some(self.path.as_path())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedFile {
    /// Declarations and sources in dependency-first order.
    pub declarations: Vec<Checked>,
    pub sources: Vec<ProofSource>,
    /// Proof-time warnings (`PW001`–`PW003`) from local modules.
    pub warnings: Vec<LocatedWarning>,
    /// Pre-checked kernel+elaborator snapshot bytes for `.vlypkg` export.
    pub snapshot: Option<Vec<u8>>,
}

/// One proof warning, with the file it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocatedWarning {
    pub path: PathBuf,
    pub text: String,
    pub warning: ProofWarning,
}

impl fmt::Display for LocatedWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.text.is_empty() {
            write!(
                f,
                "{}: warning[{}]: {}",
                self.path.display(),
                self.warning.code,
                self.warning.message
            )
        } else {
            f.write_str(
                &self
                    .warning
                    .render(&self.text, &self.path.to_string_lossy()),
            )
        }
    }
}

/// One error, with the file it belongs to.
#[derive(Debug)]
pub struct Located {
    path: PathBuf,
    text: String,
    error: ElabError,
}

impl fmt::Display for Located {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.text.is_empty() {
            write!(f, "{}: error: {}", self.path.display(), self.error)
        } else {
            f.write_str(&self.error.render(&self.text, &self.path.to_string_lossy()))
        }
    }
}

/// Every error found while checking a file and its imports, in source order
/// per file. Displayed one after another, separated by blank lines.
#[derive(Debug)]
pub struct FileError {
    errors: Vec<Located>,
    /// Declarations that passed, even though others failed.
    pub declarations: Vec<Checked>,
}

impl FileError {
    fn single(path: PathBuf, text: String, error: ElabError) -> Self {
        Self {
            errors: vec![Located { path, text, error }],
            declarations: Vec::new(),
        }
    }

    /// Number of errors.
    pub fn count(&self) -> usize {
        self.errors.len()
    }

    /// The errors, each with its file.
    pub fn errors(&self) -> &[Located] {
        &self.errors
    }
}

impl Located {
    pub fn error(&self) -> &ElabError {
        &self.error
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, error) in self.errors.iter().enumerate() {
            if i > 0 {
                f.write_str("\n\n")?;
            }
            write!(f, "{error}")?;
        }
        Ok(())
    }
}

impl core::error::Error for FileError {}

struct Module {
    source: ProofSource,
    display_path: PathBuf,
    imports: alloc::vec::IntoIter<Import>,
    declarations: Vec<Decl>,
    /// Syntax errors in declarations; parsing resumed after each one.
    parse_errors: Vec<ElabError>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ModuleId {
    Local(PathBuf),
    Standard(&'static str),
}

impl Module {
    fn load(id: &ModuleId, display_path: PathBuf) -> Result<Self, FileError> {
        let (path, text, embedded) = match id {
            ModuleId::Local(path) => {
                let text = fs::read_to_string(path).map_err(|error| {
                    FileError::single(
                        display_path.clone(),
                        String::new(),
                        ElabError::new(Default::default(), error.to_string()),
                    )
                })?;
                (path.clone(), text, false)
            }
            ModuleId::Standard(name) => {
                let (_, text) = stdlib::source(name).expect("resolved standard module");
                (display_path.clone(), text.into(), true)
            }
        };
        let imports = match parse_imports(&text) {
            Ok(imports) => imports,
            Err(error) => return Err(FileError::single(display_path, text, error)),
        };
        Ok(Self {
            source: ProofSource {
                path,
                text,
                embedded,
            },
            display_path,
            declarations: Vec::new(),
            parse_errors: Vec::new(),
            imports: imports.into_iter(),
        })
    }

    fn import(&self, import: &Import) -> Result<(ModuleId, PathBuf), FileError> {
        let error = |message| self.error(ElabError::new(import.span, message));
        let standard = import.path.strip_prefix("std:").or_else(|| {
            self.source.embedded.then(|| {
                let path = import.path.strip_prefix("./").unwrap_or(&import.path);
                path.strip_suffix(".kxp").unwrap_or(path)
            })
        });
        if let Some(name) = standard {
            let (name, _) = stdlib::source(name)
                .ok_or_else(|| error(format!("unknown standard module `{name}`")))?;
            return Ok((
                ModuleId::Standard(name),
                PathBuf::from(format!("std:{name}")),
            ));
        }

        let relative = Path::new(&import.path);
        if relative.extension().is_none_or(|ext| ext != "kxp")
            || relative
                .components()
                .any(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
        {
            return Err(error(format!(
                "expected a relative `.kxp` import path or `std:` module, found `{}`",
                import.path
            )));
        }
        let physical = self.source.path.with_file_name(relative);
        let display = self.display_path.with_file_name(relative);
        let canonical = physical
            .canonicalize()
            .map_err(|cause| error(format!("cannot import `{}`: {cause}", import.path)))?;
        Ok((ModuleId::Local(canonical), display))
    }

    fn error(&self, error: ElabError) -> FileError {
        FileError::single(self.display_path.clone(), self.source.text.clone(), error)
    }

    fn located(&self, error: ElabError) -> Located {
        Located {
            path: self.display_path.clone(),
            text: self.source.text.clone(),
            error,
        }
    }
}

/// Stack of the thread that checks a proof file: proofs produced by `ring` and
/// `simp` nest one level per rewrite, deeper than a default thread allows.
const PROOF_THREAD_STACK: usize = 1 << 30;
/// The kernel's budget on that thread, with room left for the elaborator.
const PROOF_STACK_BUDGET: usize = 3 << 28;

/// How `check_file_with` checks a file.
#[derive(Clone, Debug)]
pub struct ProveOptions {
    /// Reuse the standard library modules a previous run checked, from a
    /// snapshot in the cache directory (see [`proof_cache_dir`]). Without it,
    /// every module is elaborated and checked by the kernel from source.
    pub use_cache: bool,
    /// Serialize a pre-checked snapshot into [`CheckedFile::snapshot`] for
    /// `.vlypkg` packaging.
    pub emit_snapshot: bool,
}

impl Default for ProveOptions {
    /// The cache is on unless `KOLLYX_PROOF_CACHE` is `0`, `off`, or `false`.
    fn default() -> Self {
        let disabled = std::env::var("KOLLYX_PROOF_CACHE").is_ok_and(|v| {
            matches!(
                v.to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            )
        });
        Self {
            use_cache: !disabled,
            emit_snapshot: false,
        }
    }
}

/// Checks a local proof file and its imports in a fresh proof environment, on
/// a thread with a large stack, with the default [`ProveOptions`].
pub fn check_file(path: &Path) -> Result<CheckedFile, FileError> {
    check_file_with(path, ProveOptions::default())
}

/// [`check_file`] with explicit options.
pub fn check_file_with(path: &Path, options: ProveOptions) -> Result<CheckedFile, FileError> {
    let owned = path.to_path_buf();
    let thread_options = options.clone();
    let worker = std::thread::Builder::new()
        .name("kollyx-prove".into())
        .stack_size(PROOF_THREAD_STACK)
        .spawn(move || {
            check_file_on_this_thread(&owned, PROOF_STACK_BUDGET, &thread_options)
                .map(|(checked, _)| checked)
        });
    match worker {
        Ok(handle) => match handle.join() {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        },
        // No thread available: check here, with the default budget.
        Err(_) => check_file_on_this_thread(path, klx_kernel::DEFAULT_STACK_BUDGET, &options)
            .map(|(checked, _)| checked),
    }
}

/// Checks a local proof file and returns both the checked summary and the
/// elaborated [`Session`] so callers can inspect types or evaluate pure definitions.
pub fn check_file_with_session(
    path: &Path,
    options: ProveOptions,
) -> Result<(CheckedFile, Session), FileError> {
    check_file_on_this_thread(path, klx_kernel::DEFAULT_STACK_BUDGET, &options)
}

/// Every module the file needs, in the order they are checked: each after
/// the modules it imports.
fn modules_in_check_order(path: &Path) -> Result<Vec<(ModuleId, Module)>, FileError> {
    let root = path.canonicalize().map_err(|error| {
        FileError::single(
            path.to_path_buf(),
            String::new(),
            ElabError::new(Default::default(), error.to_string()),
        )
    })?;
    let root = ModuleId::Local(root);
    let mut active = BTreeSet::from([root.clone()]);
    let mut seen = BTreeSet::new();
    let mut stack = vec![(root.clone(), Module::load(&root, path.to_path_buf())?)];
    let mut order = Vec::new();
    let mut inherited_notations: Vec<NotationRule> = Vec::new();
    while let Some((_, module)) = stack.last_mut() {
        if let Some(import) = module.imports.next() {
            let (id, display) = module.import(&import)?;
            if active.contains(&id) {
                let mut cycle: Vec<_> = stack
                    .iter()
                    .map(|(_, module)| module.display_path.display().to_string())
                    .collect();
                cycle.push(display.display().to_string());
                let (_, module) = stack.last().unwrap();
                return Err(module.error(ElabError::new(
                    import.span,
                    format!("import cycle: {}", cycle.join(" -> ")),
                )));
            }
            if !seen.contains(&id) {
                active.insert(id.clone());
                let module = Module::load(&id, display)?;
                stack.push((id, module));
            }
        } else {
            let (id, mut module) = stack.pop().unwrap();
            let (_, declarations, new_notations, parse_errors) =
                parse_file_with_notations(&module.source.text, &inherited_notations)
                    .map_err(|error| module.error(error))?;
            module.declarations = declarations;
            module.parse_errors = parse_errors;
            inherited_notations.extend(new_notations);
            active.remove(&id);
            seen.insert(id.clone());
            order.push((id, module));
        }
    }
    Ok(order)
}

fn check_file_on_this_thread(
    path: &Path,
    stack_budget: usize,
    options: &ProveOptions,
) -> Result<(CheckedFile, Session), FileError> {
    let order = modules_in_check_order(path)?;
    // Standard modules checked before any local one: their result depends
    // only on their sources, so a snapshot of it can be reused across projects.
    let std_prefix_len = order
        .iter()
        .take_while(|(id, _)| matches!(id, ModuleId::Standard(_)))
        .count();
    let deps_prefix_len = order.len().saturating_sub(1);

    let std_cache = (options.use_cache && std_prefix_len > 0)
        .then(|| cache::SnapshotCache::for_modules("std", &order[..std_prefix_len]))
        .flatten();
    let deps_cache = (options.use_cache && deps_prefix_len > std_prefix_len)
        .then(|| cache::SnapshotCache::for_modules("deps", &order[..deps_prefix_len]))
        .flatten();

    let mut result = CheckedFile {
        declarations: Vec::new(),
        sources: Vec::new(),
        warnings: Vec::new(),
        snapshot: None,
    };
    let mut session = Session::new();
    let mut restored_len = 0usize;
    if let Some((cached, declarations)) = deps_cache.as_ref().and_then(cache::SnapshotCache::load) {
        session = cached;
        result.declarations = declarations;
        restored_len = deps_prefix_len;
    } else if let Some((cached, declarations)) =
        std_cache.as_ref().and_then(cache::SnapshotCache::load)
    {
        session = cached;
        result.declarations = declarations;
        restored_len = std_prefix_len;
    } else if options.use_cache
        && std_prefix_len > 0
        && let Some((cached, declarations)) =
            cache::load_embedded_std_snapshot(&order[..std_prefix_len])
    {
        session = cached;
        result.declarations = declarations;
        restored_len = std_prefix_len;
    }
    session.set_stack_budget(stack_budget);
    let mut errors = Vec::new();

    let total_modules = order.len();
    for (position, (mod_id, mut module)) in order.into_iter().enumerate() {
        if position < restored_len {
            result.sources.push(module.source);
            continue;
        }
        let (declarations, elab_errors) =
            session.check_declarations_recovering(&module.declarations);
        let mod_warnings = session.take_warnings();
        if !matches!(mod_id, ModuleId::Standard(_)) {
            for w in mod_warnings {
                result.warnings.push(LocatedWarning {
                    path: module.display_path.clone(),
                    text: module.source.text.clone(),
                    warning: w,
                });
            }
        }
        if position + 1 < total_modules && module.declarations.iter().any(|d| d.is_pub) {
            let origin = module.display_path.display().to_string();
            let public_roots: BTreeSet<&str> = module
                .declarations
                .iter()
                .filter(|d| d.is_pub)
                .map(|d| d.name.as_str())
                .collect();
            for checked in &declarations {
                if !public_roots.contains(checked.name.as_str()) {
                    for sym in &checked.declared {
                        session
                            .elab
                            .private_decls
                            .insert(sym.clone(), origin.clone());
                    }
                }
            }
        }
        let mut module_errors = core::mem::take(&mut module.parse_errors);
        module_errors.extend(elab_errors);
        module_errors.sort_by_key(|e| e.span.start);
        errors.extend(module_errors.into_iter().map(|e| module.located(e)));
        result.declarations.extend(declarations);
        result.sources.push(module.source);
        if position + 1 == std_prefix_len
            && errors.is_empty()
            && let Some(cache) = &std_cache
        {
            cache.store(&session, &result.declarations);
        }
        if position + 1 == deps_prefix_len
            && errors.is_empty()
            && let Some(cache) = &deps_cache
        {
            cache.store(&session, &result.declarations);
        }
    }
    if errors.is_empty() {
        if options.emit_snapshot {
            result.snapshot = session.write_snapshot(&result.declarations).ok();
        }
        Ok((result, session))
    } else {
        Err(FileError {
            errors,
            declarations: result.declarations,
        })
    }
}

fn sanitize_env_dir(raw: &std::ffi::OsStr) -> Option<PathBuf> {
    let s = raw.to_string_lossy();
    if s.trim().is_empty() || s.contains('\0') {
        return None;
    }
    let p = Path::new(raw);
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    let mut existing = p;
    let mut tail = Vec::new();
    while !existing.exists() {
        let name = existing.file_name()?;
        tail.push(name.to_os_string());
        existing = existing.parent()?;
    }
    let mut resolved = fs::canonicalize(existing).ok()?;
    let canon_base = resolved.clone();
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    if !resolved.starts_with(&canon_base) {
        return None;
    }
    Some(resolved)
}

/// Directory of the proof cache: `KOLLYX_CACHE_DIR`, or `.kollyx/cache` in the
/// user's home directory, with a `proofs` subdirectory.
pub fn proof_cache_dir() -> Option<PathBuf> {
    let base = match std::env::var_os("KOLLYX_CACHE_DIR").and_then(|d| sanitize_env_dir(&d)) {
        Some(dir) => dir,
        None => {
            let home = std::env::var_os("HOME")
                .and_then(|h| sanitize_env_dir(&h))
                .or_else(|| std::env::var_os("USERPROFILE").and_then(|h| sanitize_env_dir(&h)))?;
            home.join(".kollyx").join("cache")
        }
    };
    Some(base.join("proofs"))
}

/// Snapshots of checked standard library and local dependency modules.
///
/// A snapshot is keyed by the module sources, in check order, and by the size
/// and modification time of the running executable, so a different
/// elaborator or kernel never reuses another one's results. A trailing
/// checksum detects damaged files, which are then ignored and rebuilt.
mod cache {
    use super::*;

    /// Bumped whenever what a snapshot holds changes meaning.
    const VERSION: &str = "kollyx-proof-cache-2";

    pub(super) struct SnapshotCache {
        file: PathBuf,
    }

    /// FNV-1a, 64 bits: a fingerprint for keys and a corruption check, not a
    /// defence against someone who can write to the cache directory.
    fn fnv(seed: u64, parts: &[&[u8]]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ seed;
        for part in parts {
            for byte in part.iter().chain(&[0xff]) {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        hash
    }

    fn executable_fingerprint() -> Option<Vec<u8>> {
        let exe = std::env::current_exe().ok()?;
        let metadata = fs::metadata(exe).ok()?;
        let modified = metadata
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        let mut bytes = metadata.len().to_le_bytes().to_vec();
        bytes.extend_from_slice(&modified.to_le_bytes());
        Some(bytes)
    }

    const EMBEDDED_STD_ALL_SNAPSHOT: &[u8] = include_bytes!("../stdlib/all.snapshot");

    fn std_modules_digest(modules: &[(ModuleId, Module)]) -> [u8; 16] {
        // Normalize CRLF -> LF so the embedded snapshot matches across Windows and Unix checkouts.
        let normalized: Vec<String> = modules
            .iter()
            .map(|(_, module)| module.source.text.replace("\r\n", "\n"))
            .collect();
        let mut parts: Vec<&[u8]> = vec![VERSION.as_bytes(), b"std"];
        for ((id, _), norm_src) in modules.iter().zip(&normalized) {
            match id {
                ModuleId::Standard(name) => {
                    parts.push(b"std");
                    parts.push(name.as_bytes());
                }
                ModuleId::Local(_) => {
                    parts.push(b"local");
                }
            }
            parts.push(norm_src.as_bytes());
        }
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&fnv(1, &parts).to_le_bytes());
        out[8..].copy_from_slice(&fnv(2, &parts).to_le_bytes());
        out
    }

    pub(super) fn load_embedded_std_snapshot(
        modules: &[(ModuleId, Module)],
    ) -> Option<(Session, Vec<Checked>)> {
        let raw = EMBEDDED_STD_ALL_SNAPSHOT;
        if raw.len() <= 24 {
            return None;
        }
        let (digest, rest) = raw.split_at(16);
        if digest != std_modules_digest(modules) {
            return None;
        }
        let (body, checksum) = rest.split_at(rest.len() - 8);
        if fnv(3, &[body]).to_le_bytes() != checksum {
            return None;
        }
        Session::read_snapshot(body).ok()
    }

    pub(super) fn encode_embedded_std_snapshot(
        modules: &[(ModuleId, Module)],
        session: &Session,
        declarations: &[Checked],
    ) -> Result<Vec<u8>, String> {
        let body = session
            .write_snapshot(declarations)
            .map_err(|e| format!("{e:?}"))?;
        let mut out = std_modules_digest(modules).to_vec();
        out.extend_from_slice(&body);
        out.extend_from_slice(&fnv(3, &[&body]).to_le_bytes());
        Ok(out)
    }

    impl SnapshotCache {
        pub(super) fn for_modules(kind: &str, modules: &[(ModuleId, Module)]) -> Option<Self> {
            let executable = executable_fingerprint()?;
            let mut parts: Vec<&[u8]> = vec![VERSION.as_bytes(), kind.as_bytes(), &executable];
            for (id, module) in modules {
                match id {
                    ModuleId::Standard(name) => {
                        parts.push(b"std");
                        parts.push(name.as_bytes());
                    }
                    ModuleId::Local(_) => {
                        parts.push(b"local");
                    }
                }
                parts.push(module.source.text.as_bytes());
            }
            let key = format!("{:016x}{:016x}", fnv(1, &parts), fnv(2, &parts));
            Some(Self {
                file: proof_cache_dir()?.join(format!("{kind}-{key}.snapshot")),
            })
        }

        pub(super) fn load(&self) -> Option<(Session, Vec<Checked>)> {
            let bytes = fs::read(&self.file).ok()?;
            let (body, checksum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
            if fnv(3, &[body]).to_le_bytes() != checksum {
                let _ = fs::remove_file(&self.file);
                return None;
            }
            match Session::read_snapshot(body) {
                Ok(restored) => Some(restored),
                Err(_) => {
                    let _ = fs::remove_file(&self.file);
                    None
                }
            }
        }

        /// Best effort: a cache that cannot be written only costs time.
        pub(super) fn store(&self, session: &Session, declarations: &[Checked]) {
            let Ok(mut bytes) = session.write_snapshot(declarations) else {
                return;
            };
            let checksum = fnv(3, &[&bytes]);
            bytes.extend_from_slice(&checksum.to_le_bytes());
            let Some(dir) = self.file.parent() else {
                return;
            };
            if !dir.is_absolute() || dir.components().any(|c| matches!(c, Component::ParentDir)) {
                return;
            }
            if fs::create_dir_all(dir).is_err() {
                return;
            }
            // Written aside and renamed, so readers never see a partial file.
            let temporary = dir.join(format!(
                ".{}.{}.tmp",
                self.file
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("snapshot"),
                std::process::id()
            ));
            if fs::write(&temporary, &bytes).is_ok() && fs::rename(&temporary, &self.file).is_err()
            {
                let _ = fs::remove_file(&temporary);
            }
        }
    }
}

/// Elaborates the `std:*` prefix of `path` and returns an encoded embedded snapshot
/// suitable for `crates/klx-proof/stdlib/all.snapshot`.
pub fn build_embedded_std_snapshot(path: &Path) -> Result<Vec<u8>, FileError> {
    let order = modules_in_check_order(path)?;
    let std_prefix_len = order
        .iter()
        .take_while(|(id, _)| matches!(id, ModuleId::Standard(_)))
        .count();
    let mut session = Session::new();
    session.set_stack_budget(PROOF_STACK_BUDGET);
    let mut declarations_all = Vec::new();
    for (_, module) in &order[..std_prefix_len] {
        let (decls, errs) = session.check_declarations_recovering(&module.declarations);
        if !errs.is_empty() {
            let located = errs.into_iter().map(|e| module.located(e)).collect();
            return Err(FileError {
                errors: located,
                declarations: declarations_all,
            });
        }
        declarations_all.extend(decls);
    }
    Ok(
        cache::encode_embedded_std_snapshot(&order[..std_prefix_len], &session, &declarations_all)
            .expect("snapshot encoding"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_snapshot_cache_reuses_std_and_local_dependency_snapshots() {
        let tmp = std::env::temp_dir().join(format!("klx_proof_cache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cache_dir = tmp.join("cache");
        fs::create_dir_all(&cache_dir).unwrap();

        let helper = tmp.join("helper.kxp");
        fs::write(
            &helper,
            "import \"std:nat\";\nimport \"std:eq\";\ndefine secret_zero: Nat => Nat.zero;\npub define pub_zero: Nat => secret_zero;\n",
        )
        .unwrap();
        let main = tmp.join("main.kxp");
        fs::write(
            &main,
            "import \"./helper.kxp\";\nclaim ok: pub_zero = Nat.zero => Eq.refl(Nat.zero);\n",
        )
        .unwrap();

        let opts = ProveOptions {
            use_cache: true,
            ..Default::default()
        };
        let order = modules_in_check_order(&main).unwrap();
        let deps_cache = cache::SnapshotCache::for_modules("deps", &order[..order.len() - 1]);
        assert!(deps_cache.is_some());

        let checked = check_file_with(
            &main,
            ProveOptions {
                use_cache: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(checked.declarations.iter().any(|d| d.name == "ok"));

        // Re-running with edited root must preserve `private_decls` encapsulation from cached helper.
        fs::write(
            &main,
            "import \"./helper.kxp\";\nclaim bad: secret_zero = Nat.zero => Eq.refl(Nat.zero);\n",
        )
        .unwrap();
        let err = check_file_with(&main, opts).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("private"), "{msg}");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn embedded_std_all_snapshot_matches_current_stdlib_sources() {
        let tour = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join("stdlib.kxp");
        let order = modules_in_check_order(&tour).unwrap();
        let std_prefix_len = order
            .iter()
            .take_while(|(id, _)| matches!(id, ModuleId::Standard(_)))
            .count();
        assert!(std_prefix_len > 0);
        let restored = cache::load_embedded_std_snapshot(&order[..std_prefix_len]);
        assert!(
            restored.is_some(),
            "stdlib/all.snapshot is stale or missing: run `cargo run -p klx-proof --features std --example gen_stdlib_snapshot --release`"
        );
    }
}
