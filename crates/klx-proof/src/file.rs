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
    Checked, ElabError, Session,
    syntax::{Decl, Import, parse_file},
};

mod stdlib;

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
        let (imports, declarations, parse_errors) = match parse_file(&text) {
            Ok(parsed) => parsed,
            Err(error) => return Err(FileError::single(display_path, text, error)),
        };
        Ok(Self {
            source: ProofSource {
                path,
                text,
                embedded,
            },
            display_path,
            declarations,
            parse_errors,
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

/// Checks a local proof file and its imports in a fresh proof environment, on
/// a thread with a large stack.
pub fn check_file(path: &Path) -> Result<CheckedFile, FileError> {
    let owned = path.to_path_buf();
    let worker = std::thread::Builder::new()
        .name("kollyx-prove".into())
        .stack_size(PROOF_THREAD_STACK)
        .spawn(move || check_file_on_this_thread(&owned, PROOF_STACK_BUDGET));
    match worker {
        Ok(handle) => match handle.join() {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        },
        // No thread available: check here, with the default budget.
        Err(_) => check_file_on_this_thread(path, klx_kernel::DEFAULT_STACK_BUDGET),
    }
}

fn check_file_on_this_thread(path: &Path, stack_budget: usize) -> Result<CheckedFile, FileError> {
    let root = path.canonicalize().map_err(|error| {
        FileError::single(
            path.to_path_buf(),
            String::new(),
            ElabError::new(Default::default(), error.to_string()),
        )
    })?;
    let root = ModuleId::Local(root);
    let mut active = BTreeSet::from([root.clone()]);
    let mut checked = BTreeSet::new();
    let mut stack = vec![(root.clone(), Module::load(&root, path.to_path_buf())?)];
    let mut result = CheckedFile {
        declarations: Vec::new(),
        sources: Vec::new(),
    };
    let mut session = Session::new();
    session.set_stack_budget(stack_budget);
    let mut errors = Vec::new();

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
            if !checked.contains(&id) {
                active.insert(id.clone());
                let module = Module::load(&id, display)?;
                stack.push((id, module));
            }
        } else {
            let (id, mut module) = stack.pop().unwrap();
            let (declarations, elab_errors) =
                session.check_declarations_recovering(&module.declarations);
            let mut module_errors = core::mem::take(&mut module.parse_errors);
            module_errors.extend(elab_errors);
            module_errors.sort_by_key(|e| e.span.start);
            errors.extend(module_errors.into_iter().map(|e| module.located(e)));
            active.remove(&id);
            checked.insert(id);
            result.declarations.extend(declarations);
            result.sources.push(module.source);
        }
    }
    if errors.is_empty() {
        Ok(result)
    } else {
        Err(FileError {
            errors,
            declarations: result.declarations,
        })
    }
}
