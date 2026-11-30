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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProofSource {
    /// Canonical path, also used to identify repeated imports.
    pub path: PathBuf,
    pub text: String,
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

impl Module {
    fn load(path: PathBuf, display_path: PathBuf) -> Result<Self, FileError> {
        let text = fs::read_to_string(&path).map_err(|error| FileError {
            path: display_path.clone(),
            text: String::new(),
            error: ElabError::new(Default::default(), error.to_string()),
        })?;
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
            source: ProofSource { path, text },
            display_path,
            declarations,
            imports: imports.into_iter(),
        })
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
    let mut active = BTreeSet::from([root.clone()]);
    let mut checked = BTreeSet::new();
    let mut stack = vec![Module::load(root, path.to_path_buf())?];
    let mut result = CheckedFile {
        declarations: Vec::new(),
        sources: Vec::new(),
    };
    let mut session = Session::new();

    while let Some(module) = stack.last_mut() {
        if let Some(import) = module.imports.next() {
            let error = |message: String| module.error(ElabError::new(import.span, message));
            let relative = Path::new(&import.path);
            if relative.extension().is_none_or(|ext| ext != "kxp")
                || relative
                    .components()
                    .any(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
            {
                return Err(error(format!(
                    "expected a relative `.kxp` import path, found `{}`",
                    import.path
                )));
            }
            let physical = module.source.path.with_file_name(relative);
            let display = module.display_path.with_file_name(relative);
            let canonical = physical
                .canonicalize()
                .map_err(|cause| error(format!("cannot import `{}`: {cause}", import.path)))?;
            if active.contains(&canonical) {
                let mut cycle: Vec<_> = stack
                    .iter()
                    .map(|module| module.display_path.display().to_string())
                    .collect();
                cycle.push(display.display().to_string());
                let module = stack.last().unwrap();
                return Err(module.error(ElabError::new(
                    import.span,
                    format!("import cycle: {}", cycle.join(" -> ")),
                )));
            }
            if !checked.contains(&canonical) {
                active.insert(canonical.clone());
                stack.push(Module::load(canonical, display)?);
            }
        } else {
            let module = stack.pop().unwrap();
            let declarations = session
                .check_declarations(&module.declarations)
                .map_err(|error| module.error(error))?;
            active.remove(&module.source.path);
            checked.insert(module.source.path.clone());
            result.declarations.extend(declarations);
            result.sources.push(module.source);
        }
    }
    Ok(result)
}
