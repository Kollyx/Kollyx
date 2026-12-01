//! Snapshots: a kernel's environment written as bytes and read back.
//!
//! A snapshot lets a host reuse an environment it has already checked (such
//! as a standard library) without checking it again. Reading one does **not**
//! re-check its declarations: whoever loads a snapshot trusts that it was
//! written by a kernel that checked them. Hosts should therefore only load
//! snapshots they wrote themselves, keyed by everything that determines their
//! contents, and offer a way to check from source instead.

use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};
use core::fmt;

use crate::{
    DeclKind, Declaration, Kernel, Level, NatOp, Term, TermId,
    inductive::{ConstructorInfo, InductiveInfo, RecursorInfo},
};

const MAGIC: &[u8; 4] = b"KLXK";
/// Bumped whenever the layout below changes.
const FORMAT: usize = 1;

/// A snapshot that cannot be read: truncated, corrupted, or of another format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotError;

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid or incompatible kernel snapshot")
    }
}

impl core::error::Error for SnapshotError {}

/// Appends values in a compact binary form (variable-length integers).
#[derive(Default)]
pub struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    pub fn u128(&mut self, mut value: u128) {
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                self.u8(byte);
                return;
            }
            self.u8(byte | 0x80);
        }
    }

    pub fn usize(&mut self, value: usize) {
        self.u128(value as u128);
    }

    pub fn str(&mut self, value: &str) {
        self.usize(value.len());
        self.bytes.extend_from_slice(value.as_bytes());
    }

    pub fn bytes(&mut self, value: &[u8]) {
        self.usize(value.len());
        self.bytes.extend_from_slice(value);
    }

    pub fn level(&mut self, level: &Level) {
        match level {
            Level::Zero => self.u8(0),
            Level::Param(index) => {
                self.u8(1);
                self.usize(*index);
            }
            Level::Succ(inner) => {
                self.u8(2);
                self.level(inner);
            }
            Level::Max(left, right) => {
                self.u8(3);
                self.level(left);
                self.level(right);
            }
            Level::IMax(left, right) => {
                self.u8(4);
                self.level(left);
                self.level(right);
            }
        }
    }

    pub fn nat_op(&mut self, op: NatOp) {
        self.u8(match op {
            NatOp::Add => 0,
            NatOp::Sub => 1,
            NatOp::Mul => 2,
            NatOp::Pow => 3,
            NatOp::Leb => 4,
            NatOp::Eqb => 5,
            NatOp::Beq => 6,
            NatOp::Div => 7,
            NatOp::Mod => 8,
        });
    }
}

/// Reads what a [`Writer`] wrote, failing on malformed input instead of panicking.
pub struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub fn is_finished(&self) -> bool {
        self.position == self.bytes.len()
    }

    pub fn u8(&mut self) -> Result<u8, SnapshotError> {
        let byte = *self.bytes.get(self.position).ok_or(SnapshotError)?;
        self.position += 1;
        Ok(byte)
    }

    pub fn bool(&mut self) -> Result<bool, SnapshotError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(SnapshotError),
        }
    }

    pub fn u128(&mut self) -> Result<u128, SnapshotError> {
        let mut value: u128 = 0;
        let mut shift = 0;
        loop {
            let byte = self.u8()?;
            if shift >= 128 {
                return Err(SnapshotError);
            }
            value |= u128::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    pub fn usize(&mut self) -> Result<usize, SnapshotError> {
        usize::try_from(self.u128()?).map_err(|_| SnapshotError)
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], SnapshotError> {
        let len = self.usize()?;
        let end = self.position.checked_add(len).ok_or(SnapshotError)?;
        let slice = self.bytes.get(self.position..end).ok_or(SnapshotError)?;
        self.position = end;
        Ok(slice)
    }

    pub fn string(&mut self) -> Result<String, SnapshotError> {
        let bytes = self.bytes()?;
        core::str::from_utf8(bytes)
            .map(String::from)
            .map_err(|_| SnapshotError)
    }

    pub fn level(&mut self) -> Result<Level, SnapshotError> {
        Ok(match self.u8()? {
            0 => Level::Zero,
            1 => Level::Param(self.usize()?),
            2 => Level::Succ(Box::new(self.level()?)),
            3 => Level::Max(Box::new(self.level()?), Box::new(self.level()?)),
            4 => Level::IMax(Box::new(self.level()?), Box::new(self.level()?)),
            _ => return Err(SnapshotError),
        })
    }

    pub fn nat_op(&mut self) -> Result<NatOp, SnapshotError> {
        Ok(match self.u8()? {
            0 => NatOp::Add,
            1 => NatOp::Sub,
            2 => NatOp::Mul,
            3 => NatOp::Pow,
            4 => NatOp::Leb,
            5 => NatOp::Eqb,
            6 => NatOp::Beq,
            7 => NatOp::Div,
            8 => NatOp::Mod,
            _ => return Err(SnapshotError),
        })
    }
}

fn kind_tag(kind: DeclKind) -> u8 {
    match kind {
        DeclKind::Axiom => 0,
        DeclKind::Definition => 1,
        DeclKind::Theorem => 2,
        DeclKind::Inductive => 3,
        DeclKind::Constructor => 4,
        DeclKind::Recursor => 5,
        DeclKind::Quotient => 6,
    }
}

fn kind_from_tag(tag: u8) -> Result<DeclKind, SnapshotError> {
    Ok(match tag {
        0 => DeclKind::Axiom,
        1 => DeclKind::Definition,
        2 => DeclKind::Theorem,
        3 => DeclKind::Inductive,
        4 => DeclKind::Constructor,
        5 => DeclKind::Recursor,
        6 => DeclKind::Quotient,
        _ => return Err(SnapshotError),
    })
}

impl Kernel {
    /// Writes the environment: every allocated term and every declaration,
    /// with what the kernel derived from them (recursors, accelerated
    /// operations). Settings such as the stack budget are not included.
    pub fn write_snapshot(&self, out: &mut Writer) {
        for byte in MAGIC {
            out.u8(*byte);
        }
        out.usize(FORMAT);
        out.usize(self.terms.len());
        for term in &self.terms {
            match term {
                Term::Var(index) => {
                    out.u8(0);
                    out.usize(*index);
                }
                Term::Sort(level) => {
                    out.u8(1);
                    out.level(level);
                }
                Term::Pi { domain, codomain } => {
                    out.u8(2);
                    out.usize(domain.index);
                    out.usize(codomain.index);
                }
                Term::Lam { domain, body } => {
                    out.u8(3);
                    out.usize(domain.index);
                    out.usize(body.index);
                }
                Term::App { function, argument } => {
                    out.u8(4);
                    out.usize(function.index);
                    out.usize(argument.index);
                }
                Term::Let { ty, value, body } => {
                    out.u8(5);
                    out.usize(ty.index);
                    out.usize(value.index);
                    out.usize(body.index);
                }
                Term::Const { name, levels } => {
                    out.u8(6);
                    out.str(name);
                    out.usize(levels.len());
                    for level in levels {
                        out.level(level);
                    }
                }
                Term::NatLit(n) => {
                    out.u8(7);
                    out.u128(*n);
                }
            }
        }
        out.usize(self.globals.len());
        for (name, decl) in &self.globals {
            out.str(name);
            out.u8(kind_tag(decl.kind));
            out.usize(decl.universe_params);
            out.usize(decl.ty.index);
            match decl.body {
                Some(body) => {
                    out.bool(true);
                    out.usize(body.index);
                }
                None => out.bool(false),
            }
            out.usize(decl.axioms.len());
            for axiom in &decl.axioms {
                out.str(axiom);
            }
            out.usize(decl.height);
        }
        out.usize(self.inductives.len());
        for (name, info) in &self.inductives {
            out.str(name);
            out.str(&info.recursor);
            out.bool(info.large_elimination);
        }
        out.usize(self.constructors.len());
        for (name, info) in &self.constructors {
            out.str(name);
            out.usize(info.index);
            out.usize(info.num_fields);
            out.usize(info.recursive.len());
            for field in &info.recursive {
                out.usize(*field);
            }
            out.usize(info.recursive_recursors.len());
            for rec_name in &info.recursive_recursors {
                out.str(rec_name);
            }
            out.usize(info.ih_builders.len());
            for builder in &info.ih_builders {
                match builder {
                    Some(term) => {
                        out.bool(true);
                        out.usize(term.index);
                    }
                    None => out.bool(false),
                }
            }
        }
        out.usize(self.recursors.len());
        for (name, info) in &self.recursors {
            out.str(name);
            out.usize(info.num_params);
            out.usize(info.num_motives);
            out.usize(info.num_minors);
            out.usize(info.num_indices);
            out.usize(info.constructors.len());
            for ctor in &info.constructors {
                out.str(ctor);
            }
        }
        out.usize(self.max_recursor_arity);
        out.bool(self.quotient);
        out.usize(self.nat_ops.len());
        for (name, op) in &self.nat_ops {
            out.str(name);
            out.nat_op(*op);
        }
    }

    /// A kernel whose environment is the one a snapshot recorded. Its
    /// declarations are **not** re-checked (see the module documentation);
    /// malformed input is rejected rather than trusted.
    pub fn read_snapshot(input: &mut Reader<'_>) -> Result<Kernel, SnapshotError> {
        for byte in MAGIC {
            if input.u8()? != *byte {
                return Err(SnapshotError);
            }
        }
        if input.usize()? != FORMAT {
            return Err(SnapshotError);
        }
        let mut kernel = Kernel::new();
        let count = input.usize()?;
        let mut ids: Vec<TermId> = Vec::with_capacity(count.min(1 << 24));
        // Children are always allocated before their parents.
        let child = |ids: &Vec<TermId>, index: usize| ids.get(index).copied().ok_or(SnapshotError);
        for _ in 0..count {
            let term = match input.u8()? {
                0 => Term::Var(input.usize()?),
                1 => Term::Sort(input.level()?),
                2 => Term::Pi {
                    domain: child(&ids, input.usize()?)?,
                    codomain: child(&ids, input.usize()?)?,
                },
                3 => Term::Lam {
                    domain: child(&ids, input.usize()?)?,
                    body: child(&ids, input.usize()?)?,
                },
                4 => Term::App {
                    function: child(&ids, input.usize()?)?,
                    argument: child(&ids, input.usize()?)?,
                },
                5 => Term::Let {
                    ty: child(&ids, input.usize()?)?,
                    value: child(&ids, input.usize()?)?,
                    body: child(&ids, input.usize()?)?,
                },
                6 => {
                    let name = input.string()?;
                    let len = input.usize()?;
                    let mut levels = Vec::new();
                    for _ in 0..len {
                        levels.push(input.level()?);
                    }
                    Term::Const { name, levels }
                }
                7 => Term::NatLit(input.u128()?),
                _ => return Err(SnapshotError),
            };
            ids.push(kernel.alloc(term));
        }
        let term = |ids: &Vec<TermId>, input: &mut Reader<'_>| child(ids, input.usize()?);

        for _ in 0..input.usize()? {
            let name = input.string()?;
            let kind = kind_from_tag(input.u8()?)?;
            let universe_params = input.usize()?;
            let ty = term(&ids, input)?;
            let body = if input.bool()? {
                Some(term(&ids, input)?)
            } else {
                None
            };
            let mut axioms = BTreeSet::new();
            for _ in 0..input.usize()? {
                axioms.insert(input.string()?);
            }
            let height = input.usize()?;
            kernel.globals.insert(
                name,
                Declaration {
                    kind,
                    universe_params,
                    ty,
                    body,
                    axioms,
                    height,
                },
            );
        }
        for _ in 0..input.usize()? {
            let name = input.string()?;
            let recursor = input.string()?;
            let large_elimination = input.bool()?;
            kernel.inductives.insert(
                name,
                InductiveInfo {
                    recursor,
                    large_elimination,
                },
            );
        }
        for _ in 0..input.usize()? {
            let name = input.string()?;
            let index = input.usize()?;
            let num_fields = input.usize()?;
            let mut recursive = Vec::new();
            for _ in 0..input.usize()? {
                recursive.push(input.usize()?);
            }
            let mut recursive_recursors = Vec::new();
            for _ in 0..input.usize()? {
                recursive_recursors.push(input.string()?);
            }
            let mut ih_builders = Vec::new();
            for _ in 0..input.usize()? {
                ih_builders.push(if input.bool()? {
                    Some(term(&ids, input)?)
                } else {
                    None
                });
            }
            kernel.constructors.insert(
                name,
                ConstructorInfo {
                    index,
                    num_fields,
                    recursive,
                    recursive_recursors,
                    ih_builders,
                },
            );
        }
        for _ in 0..input.usize()? {
            let name = input.string()?;
            let num_params = input.usize()?;
            let num_motives = input.usize()?;
            let num_minors = input.usize()?;
            let num_indices = input.usize()?;
            let mut constructors = Vec::new();
            for _ in 0..input.usize()? {
                constructors.push(input.string()?);
            }
            kernel.recursors.insert(
                name,
                RecursorInfo {
                    num_params,
                    num_motives,
                    num_minors,
                    num_indices,
                    constructors,
                },
            );
        }
        kernel.max_recursor_arity = input.usize()?;
        kernel.quotient = input.bool()?;
        let mut nat_ops = BTreeMap::new();
        for _ in 0..input.usize()? {
            let name = input.string()?;
            nat_ops.insert(name, input.nat_op()?);
        }
        kernel.nat_ops = nat_ops;
        Ok(kernel)
    }
}
