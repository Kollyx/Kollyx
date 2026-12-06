//! Snapshots of a proof session: the elaborator's signatures and the kernel's
//! environment, written as bytes and read back without checking again (see
//! `klx_kernel::snapshot` for what loading one trusts).

use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};

use klx_kernel::{
    Kernel,
    snapshot::{Reader, SnapshotError, Writer},
};

use crate::{
    Checked, Session,
    engine::{CtorMeta, Elab, Lv, RecMeta, Sig, Tm},
    syntax::{DeclKind, Icit},
};

const MAGIC: &[u8; 4] = b"KLXP";
/// Bumped whenever the layout below changes.
const FORMAT: usize = 2;

fn level(out: &mut Writer, l: &Lv) -> Result<(), SnapshotError> {
    match l {
        Lv::Zero => out.u8(0),
        Lv::Succ(inner) => {
            out.u8(1);
            level(out, inner)?;
        }
        Lv::Max(a, b) => {
            out.u8(2);
            level(out, a)?;
            level(out, b)?;
        }
        Lv::IMax(a, b) => {
            out.u8(3);
            level(out, a)?;
            level(out, b)?;
        }
        Lv::Param(i) => {
            out.u8(4);
            out.usize(*i);
        }
        // Checked declarations have no metavariables left.
        Lv::Meta(_) => return Err(SnapshotError),
    }
    Ok(())
}

fn read_level(input: &mut Reader<'_>) -> Result<Lv, SnapshotError> {
    Ok(match input.u8()? {
        0 => Lv::Zero,
        1 => Lv::Succ(Rc::new(read_level(input)?)),
        2 => Lv::Max(Rc::new(read_level(input)?), Rc::new(read_level(input)?)),
        3 => Lv::IMax(Rc::new(read_level(input)?), Rc::new(read_level(input)?)),
        4 => Lv::Param(input.usize()?),
        _ => return Err(SnapshotError),
    })
}

fn icit(out: &mut Writer, icit: Icit) {
    out.u8(match icit {
        Icit::Explicit => 0,
        Icit::Implicit => 1,
        Icit::Instance => 2,
    });
}

fn read_icit(input: &mut Reader<'_>) -> Result<Icit, SnapshotError> {
    Ok(match input.u8()? {
        0 => Icit::Explicit,
        1 => Icit::Implicit,
        2 => Icit::Instance,
        _ => return Err(SnapshotError),
    })
}

fn term(out: &mut Writer, t: &Tm) -> Result<(), SnapshotError> {
    match t {
        Tm::Var(i) => {
            out.u8(0);
            out.usize(*i);
        }
        Tm::Sort(l) => {
            out.u8(1);
            level(out, l)?;
        }
        Tm::Pi(name, i, a, b) | Tm::Lam(name, i, a, b) => {
            out.u8(if matches!(t, Tm::Pi(..)) { 2 } else { 3 });
            out.str(name);
            icit(out, *i);
            term(out, a)?;
            term(out, b)?;
        }
        Tm::App(f, a) => {
            out.u8(4);
            term(out, f)?;
            term(out, a)?;
        }
        Tm::Const(name, levels) => {
            out.u8(5);
            out.str(name);
            out.usize(levels.len());
            for l in levels {
                level(out, l)?;
            }
        }
        Tm::Lit(n) => {
            out.u8(6);
            out.u128(*n);
        }
        Tm::Meta(_) => return Err(SnapshotError),
    }
    Ok(())
}

fn read_term(input: &mut Reader<'_>) -> Result<Tm, SnapshotError> {
    Ok(match input.u8()? {
        0 => Tm::Var(input.usize()?),
        1 => Tm::Sort(read_level(input)?),
        tag @ (2 | 3) => {
            let name = input.string()?;
            let i = read_icit(input)?;
            let a = Rc::new(read_term(input)?);
            let b = Rc::new(read_term(input)?);
            if tag == 2 {
                Tm::Pi(name, i, a, b)
            } else {
                Tm::Lam(name, i, a, b)
            }
        }
        4 => Tm::App(Rc::new(read_term(input)?), Rc::new(read_term(input)?)),
        5 => {
            let name = input.string()?;
            let mut levels = Vec::new();
            for _ in 0..input.usize()? {
                levels.push(read_level(input)?);
            }
            Tm::Const(name, levels)
        }
        6 => Tm::Lit(input.u128()?),
        _ => return Err(SnapshotError),
    })
}

fn strings(out: &mut Writer, items: &[String]) {
    out.usize(items.len());
    for item in items {
        out.str(item);
    }
}

fn read_strings(input: &mut Reader<'_>) -> Result<Vec<String>, SnapshotError> {
    let mut items = Vec::new();
    for _ in 0..input.usize()? {
        items.push(input.string()?);
    }
    Ok(items)
}

fn decl_kind(out: &mut Writer, kind: DeclKind) {
    out.u8(match kind {
        DeclKind::Def => 0,
        DeclKind::Theorem => 1,
        DeclKind::Axiom => 2,
        DeclKind::Inductive => 3,
        DeclKind::Primitive => 4,
    });
}

fn read_decl_kind(input: &mut Reader<'_>) -> Result<DeclKind, SnapshotError> {
    Ok(match input.u8()? {
        0 => DeclKind::Def,
        1 => DeclKind::Theorem,
        2 => DeclKind::Axiom,
        3 => DeclKind::Inductive,
        4 => DeclKind::Primitive,
        _ => return Err(SnapshotError),
    })
}

impl Elab {
    fn write_snapshot(&self, out: &mut Writer) -> Result<(), SnapshotError> {
        let mut kernel = Writer::new();
        self.kernel.write_snapshot(&mut kernel);
        out.bytes(&kernel.into_bytes());
        out.usize(self.sigs.len());
        for (name, sig) in &self.sigs {
            out.str(name);
            out.usize(sig.universe_params);
            out.usize(sig.height);
            term(out, &sig.ty)?;
            match &sig.body {
                Some(body) => {
                    out.bool(true);
                    term(out, body)?;
                }
                None => out.bool(false),
            }
            match &sig.recursor {
                Some(rec) => {
                    out.bool(true);
                    out.usize(rec.num_params);
                    out.usize(rec.num_motives);
                    out.usize(rec.owner_motive);
                    out.usize(rec.num_indices);
                    out.usize(rec.num_minors);
                    strings(out, &rec.constructors);
                }
                None => out.bool(false),
            }
            match &sig.constructor {
                Some(ctor) => {
                    out.bool(true);
                    out.usize(ctor.index);
                    out.usize(ctor.num_fields);
                    out.usize(ctor.recursive.len());
                    for field in &ctor.recursive {
                        out.usize(*field);
                    }
                    out.usize(ctor.ih_builders.len());
                    for builder in &ctor.ih_builders {
                        match builder {
                            Some(t) => {
                                out.bool(true);
                                term(out, t)?;
                            }
                            None => out.bool(false),
                        }
                    }
                }
                None => out.bool(false),
            }
        }
        let classes: Vec<String> = self.classes.iter().cloned().collect();
        strings(out, &classes);
        strings(out, &self.instances);
        strings(out, &self.simp_lemmas);
        out.usize(self.nat_ops.len());
        for (name, op) in &self.nat_ops {
            out.str(name);
            out.nat_op(*op);
        }
        out.usize(self.private_decls.len());
        for (sym, origin) in &self.private_decls {
            out.str(sym);
            out.str(origin);
        }
        Ok(())
    }

    fn read_snapshot(input: &mut Reader<'_>) -> Result<Elab, SnapshotError> {
        let mut elab = Elab::new();
        let kernel_bytes = input.bytes()?;
        let mut kernel_input = Reader::new(kernel_bytes);
        elab.kernel = Kernel::read_snapshot(&mut kernel_input)?;
        if !kernel_input.is_finished() {
            return Err(SnapshotError);
        }
        for _ in 0..input.usize()? {
            let name = input.string()?;
            let universe_params = input.usize()?;
            let height = input.usize()?;
            let ty = Rc::new(read_term(input)?);
            let body = if input.bool()? {
                Some(Rc::new(read_term(input)?))
            } else {
                None
            };
            let recursor = if input.bool()? {
                Some(RecMeta {
                    num_params: input.usize()?,
                    num_motives: input.usize()?,
                    owner_motive: input.usize()?,
                    num_indices: input.usize()?,
                    num_minors: input.usize()?,
                    constructors: read_strings(input)?,
                })
            } else {
                None
            };
            let constructor = if input.bool()? {
                let index = input.usize()?;
                let num_fields = input.usize()?;
                let mut recursive = Vec::new();
                for _ in 0..input.usize()? {
                    recursive.push(input.usize()?);
                }
                let mut ih_builders = Vec::new();
                for _ in 0..input.usize()? {
                    ih_builders.push(if input.bool()? {
                        Some(Rc::new(read_term(input)?))
                    } else {
                        None
                    });
                }
                Some(CtorMeta {
                    index,
                    num_fields,
                    recursive,
                    ih_builders,
                })
            } else {
                None
            };
            elab.sigs.insert(
                name,
                Sig {
                    universe_params,
                    ty,
                    body,
                    recursor,
                    constructor,
                    height,
                },
            );
        }
        elab.classes = read_strings(input)?.into_iter().collect();
        elab.instances = read_strings(input)?;
        elab.simp_lemmas = read_strings(input)?;
        let mut nat_ops = BTreeMap::new();
        for _ in 0..input.usize()? {
            let name = input.string()?;
            nat_ops.insert(name, input.nat_op()?);
        }
        elab.nat_ops = nat_ops;
        let mut private_decls = BTreeMap::new();
        for _ in 0..input.usize()? {
            let sym = input.string()?;
            let origin = input.string()?;
            private_decls.insert(sym, origin);
        }
        elab.private_decls = private_decls;
        Ok(elab)
    }
}

impl Session {
    /// The session's environment and the declarations checked to build it, as
    /// bytes that [`Session::read_snapshot`] restores. Fails only if a checked
    /// declaration still contains a metavariable, which does not happen for
    /// declarations that passed.
    pub fn write_snapshot(&self, checked: &[Checked]) -> Result<Vec<u8>, SnapshotError> {
        let mut out = Writer::new();
        for byte in MAGIC {
            out.u8(*byte);
        }
        out.usize(FORMAT);
        self.elab.write_snapshot(&mut out)?;
        out.usize(checked.len());
        for c in checked {
            out.str(&c.name);
            decl_kind(&mut out, c.kind);
            strings(&mut out, &c.declared);
            strings(&mut out, &c.axioms);
        }
        Ok(out.into_bytes())
    }

    /// A session restored from [`Session::write_snapshot`], and the
    /// declarations it recorded. The declarations are **not** checked again:
    /// load only snapshots this program wrote.
    pub fn read_snapshot(bytes: &[u8]) -> Result<(Session, Vec<Checked>), SnapshotError> {
        let mut input = Reader::new(bytes);
        for byte in MAGIC {
            if input.u8()? != *byte {
                return Err(SnapshotError);
            }
        }
        if input.usize()? != FORMAT {
            return Err(SnapshotError);
        }
        let elab = Elab::read_snapshot(&mut input)?;
        let mut checked = Vec::new();
        for _ in 0..input.usize()? {
            checked.push(Checked {
                name: input.string()?,
                kind: read_decl_kind(&mut input)?,
                declared: read_strings(&mut input)?,
                axioms: read_strings(&mut input)?,
            });
        }
        if !input.is_finished() {
            return Err(SnapshotError);
        }
        Ok((
            Session {
                elab,
                decl_spans: alloc::collections::BTreeMap::new(),
            },
            checked,
        ))
    }
}
