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

#[derive(Debug)]
pub struct FileError {
    path: PathBuf,
    text: String,
    error: ElabError,
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.text.is_empty() {
            write!(f, "{}: error: {}", self.path.display(), self.error)
        } else {
            f.write_str(&self.error.render(&self.text, &self.path.to_string_lossy()))
        }
    }
}

impl core::error::Error for FileError {}

struct Module {
    source: ProofSource,
    display_path: PathBuf,
    imports: alloc::vec::IntoIter<Import>,
    declarations: Vec<Decl>,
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
                let text = fs::read_to_string(path).map_err(|error| FileError {
                    path: display_path.clone(),
                    text: String::new(),
                    error: ElabError::new(Default::default(), error.to_string()),
                })?;
                (path.clone(), text, false)
            }
            ModuleId::Standard(name) => {
                let (_, text) = stdlib::source(name).expect("resolved standard module");
                (display_path.clone(), text.into(), true)
            }
        };
        let (imports, declarations) = match parse_file(&text) {
            Ok(parsed) => parsed,
            Err(error) => {
                return Err(FileError {
                    path: display_path,
                    text,
                    error,
                });
            }
        };
        Ok(Self {
            source: ProofSource {
                path,
                text,
                embedded,
            },
            display_path,
            declarations,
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
        FileError {
            path: self.display_path.clone(),
            text: self.source.text.clone(),
            error,
        }
    }
}

/// Checks a local proof file and its imports in a fresh proof environment.
pub fn check_file(path: &Path) -> Result<CheckedFile, FileError> {
    let root = path.canonicalize().map_err(|error| FileError {
        path: path.to_path_buf(),
        text: String::new(),
        error: ElabError::new(Default::default(), error.to_string()),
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
            let (id, module) = stack.pop().unwrap();
            let declarations = session
                .check_declarations(&module.declarations)
                .map_err(|error| module.error(error))?;
            active.remove(&id);
            checked.insert(id);
            result.declarations.extend(declarations);
            result.sources.push(module.source);
        }
    }
    Ok(result)
}
