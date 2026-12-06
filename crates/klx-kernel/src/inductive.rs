//! Inductive families: checking declarations, generating recursors, and
//! ι-reduction (`I.rec … (c args) ⟶ case_c args ihs`).
//!
//! Supported: families with parameters and indices, any number of
//! constructors, and recursive arguments that are direct occurrences
//! `I params indices` or functional ones `Π (b : B), I params indices` whose
//! binder types do not mention `I` (as in `Acc` or `W`): their induction
//! hypothesis is a function too. Rejected (with `InvalidInductive`):
//! non-strictly-positive occurrences, nested and mutual inductives.

use alloc::{collections::BTreeSet, format, rc::Rc, string::String, vec, vec::Vec};

use crate::{
    DeclKind, Declaration, Error, ErrorKind, Kernel, Level, Term, TermId,
    check::Checker,
    nbe::{Env, Neutral, TooDeep, Value, ValueKind, lazy_recursor, neutral},
};

/// A constructor: `ty` is closed and has the shape
/// `Π (params) (fields), I params indices`, mentioning the inductive as
/// `Const { name: I, levels: [Param(0), …] }`.
#[derive(Clone, Debug)]
pub struct ConstructorDecl {
    pub name: String,
    pub ty: TermId,
}

/// An inductive family `I : Π (params) (indices), Sort u`. The first
/// `num_params` binders of `ty` are parameters, shared by every constructor;
/// the remaining ones are indices. The recursor is declared as `{name}.rec`.
#[derive(Clone, Debug)]
pub struct InductiveDecl {
    pub name: String,
    pub universe_params: usize,
    pub num_params: usize,
    pub ty: TermId,
    pub constructors: Vec<ConstructorDecl>,
}

pub(crate) struct InductiveInfo {
    pub(crate) recursor: String,
    pub(crate) large_elimination: bool,
}

pub(crate) struct ConstructorInfo {
    pub(crate) index: usize,
    pub(crate) num_fields: usize,
    /// Fields whose type is one of the inductive families (they get an induction hypothesis).
    pub(crate) recursive: Vec<usize>,
    /// For each recursive field, the recursor name of the target family in the mutual group.
    pub(crate) recursive_recursors: Vec<String>,
    /// For each recursive field, `None` when it is a direct occurrence, or the
    /// term that builds its functional induction hypothesis (see `ih_builder`).
    pub(crate) ih_builders: Vec<Option<TermId>>,
}

/// A recursive field: `Π binders, I_t params indices`.
struct RecursiveField {
    field: usize,
    target_family: usize,
    /// Binder domains, each in the context `params, fields before it, binders before it`.
    binders: Vec<TermId>,
    /// Index arguments, in the context `params, fields before it, binders`.
    indices: Vec<TermId>,
}

pub(crate) struct RecursorInfo {
    pub(crate) num_params: usize,
    pub(crate) num_motives: usize,
    pub(crate) num_minors: usize,
    pub(crate) num_indices: usize,
    pub(crate) constructors: Vec<String>,
}

impl RecursorInfo {
    /// params, motives, minor premises, indices, major premise.
    pub(crate) fn arity(&self) -> usize {
        self.num_params + self.num_motives + self.num_minors + self.num_indices + 1
    }
}

/// What checking a constructor learned about it, in syntax for recursor generation.
struct Shape {
    name: String,
    ty: TermId,
    /// Field types, each in the context `params, earlier fields`.
    fields: Vec<TermId>,
    /// Recursive fields, direct or functional.
    recursive: Vec<RecursiveField>,
    /// Index arguments of the result type (context: params, all fields).
    result_indices: Vec<TermId>,
    /// Fields whose type is a proposition, or that appear as an index of the
    /// result: such fields do not prevent large elimination of a `Prop` family.
    subsingleton_fields: BTreeSet<usize>,
}

/// Parameters shared by the checks of one inductive declaration.
struct Family<'d> {
    name: &'d str,
    universe_params: usize,
    num_params: usize,
    num_indices: usize,
    /// Parameter domains, each in the context of the parameters before it.
    params: Vec<TermId>,
    /// Index domains, each in the context `params, indices before it`.
    indices: Vec<TermId>,
    sort: Level,
}

/// Public description of a checked inductive family, for elaborators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InductiveView {
    pub num_params: usize,
    pub num_indices: usize,
    pub recursor: String,
    pub large_elimination: bool,
    pub constructors: Vec<ConstructorView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstructorView {
    pub name: String,
    pub num_fields: usize,
    /// Fields of the family's own type (each gets an induction hypothesis).
    pub recursive_fields: Vec<usize>,
    /// For each recursive field, `None` when its type is `I params indices`,
    /// or, for a functional field `Π binders, I params indices`, a term that
    /// builds the induction hypothesis. The term lives in the context
    /// `params, fields before it, rec, field`, where `rec` is the recursor
    /// applied to its parameters, motive and minor premises, and reads
    /// `λ binders, rec indices (field binders)`.
    pub ih_builders: Vec<Option<TermId>>,
}

impl Kernel {
    /// Shape of a checked inductive family: parameters, indices, recursor and
    /// constructors in declaration order.
    pub fn inductive_view(&self, inductive: &str) -> Option<InductiveView> {
        let info = self.inductives.get(inductive)?;
        let rec = self.recursors.get(&info.recursor)?;
        let constructors = rec
            .constructors
            .iter()
            .map(|name| {
                let ctor = &self.constructors[name];
                ConstructorView {
                    name: name.clone(),
                    num_fields: ctor.num_fields,
                    recursive_fields: ctor.recursive.clone(),
                    ih_builders: ctor.ih_builders.clone(),
                }
            })
            .collect();
        Some(InductiveView {
            num_params: rec.num_params,
            num_indices: rec.num_indices,
            recursor: info.recursor.clone(),
            large_elimination: info.large_elimination,
            constructors,
        })
    }

    /// The recursor (`{name}.rec`) of an inductive family.
    pub fn recursor_of(&self, inductive: &str) -> Option<&str> {
        self.inductives
            .get(inductive)
            .map(|info| info.recursor.as_str())
    }

    /// Whether the family eliminates into every universe (`Some(false)`: its
    /// recursor's motive must be a proposition, as for `Or` or `Exists`).
    pub fn large_elimination(&self, inductive: &str) -> Option<bool> {
        self.inductives
            .get(inductive)
            .map(|info| info.large_elimination)
    }

    /// Checks an inductive family and its constructors, then adds the family,
    /// its constructors and its recursor `{name}.rec` to the environment. On
    /// any error nothing is added.
    pub fn declare_inductive(&mut self, decl: InductiveDecl) -> Result<(), Error> {
        self.declare_mutual_inductive(vec![decl])
    }

    pub fn declare_mutual_inductive(&mut self, decls: Vec<InductiveDecl>) -> Result<(), Error> {
        let mut added = Vec::new();
        let result = self.declare_mutual_inductive_inner(&decls, &mut added);
        if result.is_err() {
            for name in added {
                self.globals.remove(&name);
                self.inductives.remove(&name);
                self.constructors.remove(&name);
                self.recursors.remove(&name);
            }
        }
        result
    }

    fn declare_mutual_inductive_inner(
        &mut self,
        decls: &[InductiveDecl],
        added: &mut Vec<String>,
    ) -> Result<(), Error> {
        if decls.is_empty() {
            return Err(Error {
                term: TermId { arena: 0, index: 0 },
                kind: ErrorKind::InvalidInductive {
                    name: String::new(),
                    reason: "mutual inductive block must declare at least one family".into(),
                },
                context: Vec::new(),
            });
        }
        let first = &decls[0];
        let invalid_for = |name: &str, term: TermId, reason: String| Error {
            term,
            kind: ErrorKind::InvalidInductive {
                name: name.into(),
                reason,
            },
            context: Vec::new(),
        };

        let mut names = BTreeSet::new();
        for decl in decls {
            let recursor = format!("{}.rec", decl.name);
            for name in core::iter::once(&decl.name)
                .chain(decl.constructors.iter().map(|c| &c.name))
                .chain(core::iter::once(&recursor))
            {
                if self.globals.contains_key(name) || !names.insert(name.clone()) {
                    return Err(Error {
                        term: decl.ty,
                        kind: ErrorKind::DuplicateConstant(name.clone()),
                        context: Vec::new(),
                    });
                }
            }
        }

        // 1. Check each family's type: a telescope `Π params indices, Sort u`.
        let mut families = Vec::with_capacity(decls.len());
        for decl in decls {
            if decl.universe_params != first.universe_params || decl.num_params != first.num_params
            {
                return Err(invalid_for(
                    &decl.name,
                    decl.ty,
                    "all families in a mutual inductive block must share the same universe and parameter counts".into(),
                ));
            }
            Checker::new(self, decl.universe_params).infer_sort(decl.ty)?;
            let mut domains = Vec::new();
            let mut cursor = decl.ty;
            let sort = loop {
                match self.term(cursor) {
                    Some(Term::Pi { domain, codomain }) => {
                        domains.push(*domain);
                        cursor = *codomain;
                    }
                    Some(Term::Sort(level)) => break level.clone(),
                    _ => {
                        return Err(invalid_for(
                            &decl.name,
                            cursor,
                            "its type must be a telescope `Π (params) (indices), Sort u`".into(),
                        ));
                    }
                }
            };
            if decl.num_params > domains.len() {
                return Err(invalid_for(
                    &decl.name,
                    decl.ty,
                    format!(
                        "{} parameters declared, but its type has only {} binders",
                        decl.num_params,
                        domains.len()
                    ),
                ));
            }
            let indices = domains.split_off(decl.num_params);
            families.push(Family {
                name: &decl.name,
                universe_params: decl.universe_params,
                num_params: decl.num_params,
                num_indices: indices.len(),
                params: domains,
                indices,
                sort,
            });
        }

        // 2. Register all family constants so constructor types can reference any family in the group.
        for decl in decls {
            let axioms = self.axioms_mentioned(decl.ty);
            self.globals.insert(
                decl.name.clone(),
                Declaration {
                    kind: DeclKind::Inductive,
                    universe_params: decl.universe_params,
                    ty: decl.ty,
                    body: None,
                    axioms,
                    height: 0,
                },
            );
            added.push(decl.name.clone());
        }

        // 3. Check all constructors across all families in the mutual group.
        let mut all_shapes: Vec<(usize, Shape)> = Vec::new();
        for (fam_idx, decl) in decls.iter().enumerate() {
            for ctor in &decl.constructors {
                let shape =
                    self.check_constructor(&families, fam_idx, ctor)
                        .map_err(|e| match e {
                            Ok(reason) => invalid_for(
                                &decl.name,
                                ctor.ty,
                                format!("constructor `{}`: {reason}", ctor.name),
                            ),
                            Err(error) => error,
                        })?;
                all_shapes.push((fam_idx, shape));
            }
        }

        // 4. Elimination: a family that may live in `Prop` eliminates only into `Prop`,
        //    unless it is a syntactic subsingleton (single family, <=1 ctor, subsingleton fields).
        let is_single = families.len() == 1;
        let mut large_elims = Vec::with_capacity(families.len());
        for (fam_idx, family) in families.iter().enumerate() {
            let may_be_prop = !family.sort.is_never_zero();
            let fam_shapes: Vec<&Shape> = all_shapes
                .iter()
                .filter(|(fi, _)| *fi == fam_idx)
                .map(|(_, s)| s)
                .collect();
            let large = !may_be_prop
                || fam_shapes.is_empty()
                || (is_single
                    && fam_shapes.len() == 1
                    && (0..fam_shapes[0].fields.len())
                        .all(|field| fam_shapes[0].subsingleton_fields.contains(&field)));
            large_elims.push(large);
        }
        let group_large = large_elims.iter().all(|&l| l);

        // 5. Constructors enter the environment.
        let all_ctor_names: Vec<String> = all_shapes.iter().map(|(_, s)| s.name.clone()).collect();
        for (index, (fam_idx, shape)) in all_shapes.iter().enumerate() {
            let ih_builders = shape
                .recursive
                .iter()
                .map(|rf| (!rf.binders.is_empty()).then(|| self.ih_builder(rf)))
                .collect();
            let recursive_recursors = shape
                .recursive
                .iter()
                .map(|rf| format!("{}.rec", families[rf.target_family].name))
                .collect();
            let axioms = self.axioms_mentioned(shape.ty);
            self.globals.insert(
                shape.name.clone(),
                Declaration {
                    kind: DeclKind::Constructor,
                    universe_params: families[*fam_idx].universe_params,
                    ty: shape.ty,
                    body: None,
                    axioms,
                    height: 0,
                },
            );
            added.push(shape.name.clone());
            self.constructors.insert(
                shape.name.clone(),
                ConstructorInfo {
                    index,
                    num_fields: shape.fields.len(),
                    recursive: shape.recursive.iter().map(|rf| rf.field).collect(),
                    recursive_recursors,
                    ih_builders,
                },
            );
        }

        // 6. Recursors for each family, checked by the kernel itself.
        for (fam_idx, decl) in decls.iter().enumerate() {
            let large = if is_single {
                large_elims[0]
            } else {
                group_large
            };
            let recursor = format!("{}.rec", decl.name);
            let recursor_params = decl.universe_params + usize::from(large);
            let recursor_ty = self.recursor_type(&families, fam_idx, &all_shapes, large);
            Checker::new(self, recursor_params)
                .infer_sort(recursor_ty)
                .map_err(|error| {
                    invalid_for(
                        &decl.name,
                        recursor_ty,
                        format!("internal error: generated recursor is ill-typed: {error}"),
                    )
                })?;
            let axioms = self.axioms_mentioned(recursor_ty);
            self.globals.insert(
                recursor.clone(),
                Declaration {
                    kind: DeclKind::Recursor,
                    universe_params: recursor_params,
                    ty: recursor_ty,
                    body: None,
                    axioms,
                    height: 0,
                },
            );
            added.push(recursor.clone());
            let info = RecursorInfo {
                num_params: families[fam_idx].num_params,
                num_motives: families.len(),
                num_minors: all_shapes.len(),
                num_indices: families[fam_idx].num_indices,
                constructors: all_ctor_names.clone(),
            };
            self.max_recursor_arity = self.max_recursor_arity.max(info.arity());
            self.recursors.insert(recursor.clone(), info);
            self.inductives.insert(
                decl.name.clone(),
                InductiveInfo {
                    recursor,
                    large_elimination: large,
                },
            );
        }
        Ok(())
    }

    /// Checks one constructor. `Err(Ok(reason))` is a structural problem;
    /// `Err(Err(error))` is a typing error from the checker.
    fn check_constructor(
        &mut self,
        families: &[Family<'_>],
        owner_idx: usize,
        ctor: &ConstructorDecl,
    ) -> Result<Shape, Result<String, Error>> {
        let family = &families[owner_idx];
        let mut checker = Checker::new(self, family.universe_params);
        checker.infer_sort(ctor.ty).map_err(Err)?;
        let mut cursor = ctor.ty;

        for (index, family_domain) in family.params.iter().enumerate() {
            let Some(Term::Pi { domain, codomain }) = checker.kernel().term(cursor).cloned() else {
                return Err(Ok(format!(
                    "expected {} parameters before its fields",
                    family.num_params
                )));
            };
            let value = checker.eval(domain).map_err(Err)?;
            let expected = checker.eval(*family_domain).map_err(Err)?;
            if !checker.convert(domain, &value, &expected).map_err(Err)? {
                return Err(Ok(format!(
                    "parameter {index} differs from the inductive's parameter"
                )));
            }
            checker.push_local(domain, value);
            cursor = codomain;
        }

        let mut fields = Vec::new();
        let mut recursive = Vec::new();
        let mut subsingleton_fields = BTreeSet::new();
        let may_be_prop = !family.sort.is_never_zero();
        let is_prop = family.sort.equivalent(&Level::Zero);
        while let Some(Term::Pi { domain, codomain }) = checker.kernel().term(cursor).cloned() {
            let field = fields.len();
            let level = checker.infer_sort(domain).map_err(Err)?;
            if !is_prop && !level.leq(&family.sort) {
                return Err(Ok(format!(
                    "field {field} has a type in Sort({level}), larger than the inductive's Sort({})",
                    family.sort
                )));
            }
            if may_be_prop && level.equivalent(&Level::Zero) {
                subsingleton_fields.insert(field);
            }
            let depth = family.num_params + field;
            if mentions_any(checker.kernel(), domain, families) {
                // Peel `Π binders` off the field's type; the binders must not mention any family.
                let mut binders = Vec::new();
                let mut target = domain;
                let mut positive = true;
                while let Some(Term::Pi {
                    domain: binder,
                    codomain,
                }) = checker.kernel().term(target).cloned()
                {
                    if mentions_any(checker.kernel(), binder, families) {
                        positive = false;
                        break;
                    }
                    binders.push(binder);
                    target = codomain;
                }
                let direct = positive
                    .then(|| {
                        families.iter().enumerate().find_map(|(t_idx, fam)| {
                            family_application_any(
                                checker.kernel(),
                                fam,
                                families,
                                target,
                                depth + binders.len(),
                            )
                            .map(|indices| (t_idx, indices))
                        })
                    })
                    .flatten();
                if let Some((target_family, indices)) = direct {
                    recursive.push(RecursiveField {
                        field,
                        target_family,
                        binders,
                        indices,
                    });
                } else if positive
                    && is_nested_positive(checker.kernel(), families, target, depth + binders.len())
                {
                    // Strictly positive nested inductive occurrence (e.g. `List(Rose(A))`).
                } else {
                    return Err(Ok(format!(
                        "field {field}: `{}` may only occur strictly positively (as `I params indices`, \
                         possibly under non-recursive binders, or inside a strictly positive inductive; strict positivity)",
                        family.name
                    )));
                }
            }
            let value = checker.eval(domain).map_err(Err)?;
            checker.push_local(domain, value);
            fields.push(domain);
            cursor = codomain;
        }

        let depth = family.num_params + fields.len();
        let Some(result_indices) =
            family_application_any(checker.kernel(), family, families, cursor, depth)
        else {
            return Err(Ok(format!(
                "must return `{} params indices` with its own parameters, in order",
                family.name
            )));
        };
        for index in &result_indices {
            if let Some(Term::Var(var)) = checker.kernel().term(*index)
                && *var < fields.len()
            {
                subsingleton_fields.insert(fields.len() - 1 - var);
            }
        }
        Ok(Shape {
            name: ctor.name.clone(),
            ty: ctor.ty,
            fields,
            recursive,
            result_indices,
            subsingleton_fields,
        })
    }

    /// `Π params (motive_0 … motive_{k-1}) (minor_c …)* indices (major : I_i params indices), motive_i indices major`
    fn recursor_type(
        &mut self,
        families: &[Family<'_>],
        owner_idx: usize,
        all_shapes: &[(usize, Shape)],
        large: bool,
    ) -> TermId {
        let family = &families[owner_idx];
        let p = family.num_params;
        let k = family.num_indices;
        let num_motives = families.len();
        let m = all_shapes.len();
        let motive_sort = self.alloc(Term::Sort(if large {
            Level::Param(family.universe_params)
        } else {
            Level::Zero
        }));

        // Motive types, at depth p + mi: Π indices_mi (x : F_mi params indices_mi), Sort v.
        let mut motive_tys = Vec::with_capacity(num_motives);
        for (mi, fam) in families.iter().enumerate() {
            let fk = fam.num_indices;
            let major_in_motive = {
                let depth = p + mi + fk;
                let params = (0..p).map(|i| depth - 1 - i).collect::<Vec<_>>();
                let indices = (0..fk)
                    .map(|j| depth - 1 - (p + mi + j))
                    .collect::<Vec<_>>();
                self.family_app(fam, &params, &indices)
            };
            let mut motive_domains: Vec<TermId> = fam
                .indices
                .iter()
                .enumerate()
                .map(|(j, idx)| self.lift(*idx, mi, j))
                .collect();
            motive_domains.push(major_in_motive);
            motive_tys.push(self.pis(&motive_domains, motive_sort));
        }

        // Minor premises across all constructors of all families in the mutual group.
        let mut minors = Vec::with_capacity(m);
        for (ci, (ctor_fam_idx, shape)) in all_shapes.iter().enumerate() {
            let ctor_fam = &families[*ctor_fam_idx];
            let base = p + num_motives + ci;
            let n = shape.fields.len();
            let mut domains = Vec::new();
            for (j, field) in shape.fields.iter().enumerate() {
                domains.push(self.lift(*field, num_motives + ci, j));
            }
            for (r, rf) in shape.recursive.iter().enumerate() {
                // `Π binders, motive_{target_family} indices (field binders)`.
                let field = rf.field;
                let j = rf.binders.len();
                let mut binders = Vec::new();
                for (i, binder) in rf.binders.iter().enumerate() {
                    let binder = self.lift(*binder, num_motives + ci, field + i);
                    binders.push(self.lift(binder, (n - field) + r, i));
                }
                let depth = base + n + r + j;
                let motive = self.alloc(Term::Var(depth - 1 - (p + rf.target_family)));
                let mut ih = motive;
                for index in &rf.indices {
                    let index = self.lift(*index, num_motives + ci, field + j);
                    let index = self.lift(index, (n - field) + r, j);
                    ih = self.alloc(Term::App {
                        function: ih,
                        argument: index,
                    });
                }
                let mut field_value = self.alloc(Term::Var(depth - 1 - (base + field)));
                for i in 0..j {
                    let binder = self.alloc(Term::Var(j - 1 - i));
                    field_value = self.alloc(Term::App {
                        function: field_value,
                        argument: binder,
                    });
                }
                ih = self.alloc(Term::App {
                    function: ih,
                    argument: field_value,
                });
                domains.push(self.pis(&binders, ih));
            }
            let depth = base + n + shape.recursive.len();
            let mut result = self.alloc(Term::Var(depth - 1 - (p + *ctor_fam_idx)));
            for index in &shape.result_indices {
                let index = self.lift(*index, num_motives + ci, n);
                let index = self.lift(index, shape.recursive.len(), 0);
                result = self.alloc(Term::App {
                    function: result,
                    argument: index,
                });
            }
            let mut ctor = self.alloc(Term::Const {
                name: shape.name.clone(),
                levels: (0..ctor_fam.universe_params).map(Level::Param).collect(),
            });
            for i in 0..p {
                let var = self.alloc(Term::Var(depth - 1 - i));
                ctor = self.alloc(Term::App {
                    function: ctor,
                    argument: var,
                });
            }
            for j in 0..n {
                let var = self.alloc(Term::Var(depth - 1 - (base + j)));
                ctor = self.alloc(Term::App {
                    function: ctor,
                    argument: var,
                });
            }
            result = self.alloc(Term::App {
                function: result,
                argument: ctor,
            });
            minors.push(self.pis(&domains, result));
        }

        // Indices and major premise for `owner_idx`, after params, motives and minors.
        let mut tail = Vec::new();
        for (j, index) in family.indices.iter().enumerate() {
            tail.push(self.lift(*index, num_motives + m, j));
        }
        let depth = p + num_motives + m + k;
        let params = (0..p).map(|i| depth - 1 - i).collect::<Vec<_>>();
        let indices = (0..k).map(|j| k - 1 - j).collect::<Vec<_>>();
        tail.push(self.family_app(family, &params, &indices));

        let depth = depth + 1;
        let mut result = self.alloc(Term::Var(depth - 1 - (p + owner_idx)));
        for j in 0..k {
            let var = self.alloc(Term::Var(k - j));
            result = self.alloc(Term::App {
                function: result,
                argument: var,
            });
        }
        let major = self.alloc(Term::Var(0));
        result = self.alloc(Term::App {
            function: result,
            argument: major,
        });

        let mut domains = family.params.clone();
        domains.extend(motive_tys);
        domains.extend(minors);
        domains.extend(tail);
        self.pis(&domains, result)
    }

    /// The induction hypothesis of a functional recursive field, as a term in
    /// the context `params, fields before it, rec, field`:
    /// `λ binders, rec indices (field binders)`.
    fn ih_builder(&mut self, rf: &RecursiveField) -> TermId {
        let j = rf.binders.len();
        let binders: Vec<TermId> = rf
            .binders
            .iter()
            .enumerate()
            .map(|(i, binder)| self.lift(*binder, 2, i))
            .collect();
        let mut body = self.alloc(Term::Var(j + 1));
        for index in &rf.indices {
            let index = self.lift(*index, 2, j);
            body = self.alloc(Term::App {
                function: body,
                argument: index,
            });
        }
        let mut field_value = self.alloc(Term::Var(j));
        for i in 0..j {
            let binder = self.alloc(Term::Var(j - 1 - i));
            field_value = self.alloc(Term::App {
                function: field_value,
                argument: binder,
            });
        }
        body = self.alloc(Term::App {
            function: body,
            argument: field_value,
        });
        binders.iter().rev().fold(body, |body, domain| {
            self.alloc(Term::Lam {
                domain: *domain,
                body,
            })
        })
    }

    /// `I.{params} (Var params…) (Var indices…)` from de Bruijn indices.
    fn family_app(&mut self, family: &Family<'_>, params: &[usize], indices: &[usize]) -> TermId {
        let mut term = self.alloc(Term::Const {
            name: family.name.into(),
            levels: (0..family.universe_params).map(Level::Param).collect(),
        });
        for index in params.iter().chain(indices) {
            let var = self.alloc(Term::Var(*index));
            term = self.alloc(Term::App {
                function: term,
                argument: var,
            });
        }
        term
    }

    /// `Π domains…, body`, where each domain is in the context of the earlier ones.
    fn pis(&mut self, domains: &[TermId], body: TermId) -> TermId {
        domains.iter().rev().fold(body, |codomain, domain| {
            self.alloc(Term::Pi {
                domain: *domain,
                codomain,
            })
        })
    }

    /// Shifts de Bruijn indices `≥ cutoff` by `amount` (inserting binders).
    /// Shares every subterm with no variable at or above the cutoff.
    fn lift(&mut self, term: TermId, amount: usize, cutoff: usize) -> TermId {
        if amount == 0 || self.loose[term.index] <= cutoff {
            return term;
        }
        let shifted = match self.checked_term(term).clone() {
            Term::Var(index) => Term::Var(index + amount),
            Term::Sort(_) | Term::Const { .. } | Term::NatLit(_) => return term,
            Term::Pi { domain, codomain } => Term::Pi {
                domain: self.lift(domain, amount, cutoff),
                codomain: self.lift(codomain, amount, cutoff + 1),
            },
            Term::Lam { domain, body } => Term::Lam {
                domain: self.lift(domain, amount, cutoff),
                body: self.lift(body, amount, cutoff + 1),
            },
            Term::App { function, argument } => Term::App {
                function: self.lift(function, amount, cutoff),
                argument: self.lift(argument, amount, cutoff),
            },
            Term::Let { ty, value, body } => Term::Let {
                ty: self.lift(ty, amount, cutoff),
                value: self.lift(value, amount, cutoff),
                body: self.lift(body, amount, cutoff + 1),
            },
        };
        self.alloc(shifted)
    }

    /// ι-reduction: `I.rec params motive minors indices (c params fields)`
    /// reduces to `minor_c fields ihs`, where each induction hypothesis is the
    /// recursor applied to a recursive field — deferred until used.
    pub(crate) fn iota(&self, spine: &Rc<Neutral>) -> Result<Option<Value>, TooDeep> {
        if self.recursors.is_empty() {
            return Ok(None);
        }
        // Cheap test first: the head must be a recursor within reach.
        let mut args = Vec::new();
        let mut cursor = spine.as_ref();
        let (name, levels) = loop {
            match cursor {
                Neutral::App(head, argument) => {
                    if args.len() >= self.max_recursor_arity {
                        return Ok(None);
                    }
                    args.push(argument.clone());
                    cursor = head;
                }
                Neutral::Const { name, levels } => break (name, levels),
                Neutral::Var(_) => return Ok(None),
            }
        };
        let Some(rec) = self.recursors.get(name) else {
            return Ok(None);
        };
        if args.len() != rec.arity() {
            return Ok(None);
        }
        args.reverse();
        let p = rec.num_params;

        // The major premise may be a folded definition that unfolds to a constructor.
        let major = self.whnf(&args[rec.arity() - 1])?;
        let major = match major.as_ref() {
            ValueKind::Neutral(major) => major.clone(),
            // Literals only have type `Nat`, whose recursor this then is.
            ValueKind::Lit(n) => self.nat_constructor(*n),
            _ => return Ok(None),
        };
        let Some((ctor, ctor_levels, ctor_args)) = spine_of(&major) else {
            return Ok(None);
        };
        let Some(info) = self.constructors.get(ctor) else {
            return Ok(None);
        };
        if rec.constructors.get(info.index) != Some(ctor) || ctor_args.len() != p + info.num_fields
        {
            return Ok(None);
        }
        let fields = &ctor_args[p..];

        let mut result = args[p + rec.num_motives + info.index].clone();
        for field in fields {
            result = self.apply_value(&result, field.clone())?;
        }
        if info.recursive.is_empty() {
            return Ok(Some(result));
        }

        // Index arguments of each recursive field: walk the constructor's type
        // with the recursor's parameters and the constructor's fields.
        let ctor_ty = self.globals[ctor].ty;
        let universes = (!ctor_levels.is_empty()).then(|| ctor_levels.clone());
        let mut ty = self.eval(ctor_ty, &Env::default(), &universes)?;
        let mut field_indices = Vec::new();
        for (position, argument) in args[..p].iter().chain(fields).enumerate() {
            let forced = self.force(&ty)?;
            let ValueKind::Pi(domain, codomain) = forced.as_ref() else {
                return Ok(None);
            };
            if let Some(field) = position.checked_sub(p)
                && let Some(r) = info.recursive.iter().position(|f| *f == field)
                && info.ih_builders[r].is_none()
            {
                let domain = self.force(domain)?;
                let ValueKind::Neutral(domain) = domain.as_ref() else {
                    return Ok(None);
                };
                let Some((_, _, family_args)) = spine_of(domain) else {
                    return Ok(None);
                };
                field_indices.push(family_args[p..].to_vec());
            }
            ty = codomain.apply(self, argument.clone())?;
        }

        let fixed = &args[..p + rec.num_motives + rec.num_minors]; // params, motives, minors
        let mut direct = field_indices.into_iter();
        for ((field, target_rec), builder) in info
            .recursive
            .iter()
            .zip(&info.recursive_recursors)
            .zip(&info.ih_builders)
        {
            let ih = match builder {
                None => {
                    let Some(indices) = direct.next() else {
                        return Ok(None);
                    };
                    let mut ih_args = fixed.to_vec();
                    ih_args.extend(indices);
                    ih_args.push(fields[*field].clone());
                    lazy_recursor(target_rec, levels, ih_args)
                }
                Some(term) => {
                    // `λ binders, rec indices (field binders)`, with `rec` the
                    // target recursor applied to the fixed arguments (a partial, stuck call).
                    let mut head = Rc::new(Neutral::Const {
                        name: target_rec.clone(),
                        levels: levels.clone(),
                    });
                    for arg in fixed {
                        head = Rc::new(Neutral::App(head, arg.clone()));
                    }
                    let mut env = Env::default();
                    for value in args[..p].iter().chain(&fields[..*field]) {
                        env = env.push(value.clone());
                    }
                    env = env.push(neutral(head)).push(fields[*field].clone());
                    self.eval(*term, &env, &universes)?
                }
            };
            result = self.apply_value(&result, ih)?;
        }
        Ok(Some(result))
    }
}

/// A stuck application `name.{levels} args…`.
type Spine<'a> = (&'a String, &'a Rc<[Level]>, Vec<Value>);

/// `head args…` of a stuck application whose head is a constant.
pub(crate) fn spine_of(neutral: &Neutral) -> Option<Spine<'_>> {
    let mut args = Vec::new();
    let mut cursor = neutral;
    loop {
        match cursor {
            Neutral::App(head, argument) => {
                args.push(argument.clone());
                cursor = head;
            }
            Neutral::Const { name, levels } => {
                args.reverse();
                return Some((name, levels, args));
            }
            Neutral::Var(_) => return None,
        }
    }
}

/// Whether `term` mentions the constant `name` (iterative; shared subterms once).
fn mentions_any(kernel: &Kernel, term: TermId, families: &[Family<'_>]) -> bool {
    let mut seen = BTreeSet::new();
    let mut pending = vec![term];
    while let Some(id) = pending.pop() {
        if !seen.insert(id.index) {
            continue;
        }
        match kernel.checked_term(id) {
            Term::Var(_) | Term::Sort(_) | Term::NatLit(_) => {}
            Term::Const { name: other, .. } => {
                if families.iter().any(|f| f.name == other) {
                    return true;
                }
            }
            Term::Pi { domain, codomain } => pending.extend([*domain, *codomain]),
            Term::Lam { domain, body } => pending.extend([*domain, *body]),
            Term::App { function, argument } => pending.extend([*function, *argument]),
            Term::Let { ty, value, body } => pending.extend([*ty, *value, *body]),
        }
    }
    false
}

fn family_application_any(
    kernel: &Kernel,
    family: &Family<'_>,
    families: &[Family<'_>],
    term: TermId,
    depth: usize,
) -> Option<Vec<TermId>> {
    let mut args = Vec::new();
    let mut cursor = term;
    let (name, levels) = loop {
        match kernel.term(cursor)? {
            Term::App { function, argument } => {
                args.push(*argument);
                cursor = *function;
            }
            Term::Const { name, levels } => break (name, levels),
            _ => return None,
        }
    };
    args.reverse();
    let expected_levels = (0..family.universe_params).map(Level::Param);
    if name != family.name
        || levels.len() != family.universe_params
        || !levels.iter().cloned().eq(expected_levels)
        || args.len() != family.num_params + family.num_indices
    {
        return None;
    }
    for (i, arg) in args[..family.num_params].iter().enumerate() {
        if kernel.term(*arg) != Some(&Term::Var(depth - 1 - i)) {
            return None;
        }
    }
    let indices = args.split_off(family.num_params);
    if indices
        .iter()
        .any(|index| mentions_any(kernel, *index, families))
    {
        return None;
    }
    Some(indices)
}

/// Checks that `term` is a strictly positive nested inductive application `G args...`,
/// where every argument mentioning `families` is a strictly positive parameter of `G`
/// and is itself strictly positive in `families`.
fn is_nested_positive(
    kernel: &Kernel,
    families: &[Family<'_>],
    term: TermId,
    depth: usize,
) -> bool {
    let mut args = Vec::new();
    let mut cursor = term;
    let g_name = loop {
        match kernel.term(cursor) {
            Some(Term::App { function, argument }) => {
                args.push(*argument);
                cursor = *function;
            }
            Some(Term::Const { name, .. }) => break name.as_str(),
            _ => return false,
        }
    };
    args.reverse();
    let Some(g_info) = kernel.inductives.get(g_name) else {
        return false;
    };
    let Some(g_rec) = kernel.recursors.get(&g_info.recursor) else {
        return false;
    };
    if args.len() < g_rec.num_params {
        return false;
    }
    for (idx, arg) in args.iter().enumerate() {
        if !mentions_any(kernel, *arg, families) {
            continue;
        }
        if idx >= g_rec.num_params || !param_is_strictly_positive(kernel, g_name, g_rec, idx) {
            return false;
        }
        let is_direct = families
            .iter()
            .any(|fam| family_application_any(kernel, fam, families, *arg, depth).is_some());
        if !is_direct && !is_nested_positive(kernel, families, *arg, depth) {
            return false;
        }
    }
    true
}

/// Checks that parameter `param_idx` of inductive `g_name` occurs only strictly
/// positively in `g_name`'s constructors (never in the domain of a `Π` field).
fn param_is_strictly_positive(
    kernel: &Kernel,
    g_name: &str,
    g_rec: &RecursorInfo,
    param_idx: usize,
) -> bool {
    let prefix = format!("{g_name}.");
    for ctor_name in &g_rec.constructors {
        if !ctor_name.starts_with(&prefix) {
            continue;
        }
        let Some(decl) = kernel.globals.get(ctor_name) else {
            return false;
        };
        let mut cursor = decl.ty;
        for _ in 0..g_rec.num_params {
            let Some(Term::Pi { codomain, .. }) = kernel.term(cursor) else {
                return false;
            };
            cursor = *codomain;
        }
        let mut depth = g_rec.num_params;
        while let Some(Term::Pi { domain, codomain }) = kernel.term(cursor) {
            let param_var = depth - 1 - param_idx;
            if !var_is_strictly_positive(kernel, *domain, param_var) {
                return false;
            }
            depth += 1;
            cursor = *codomain;
        }
    }
    true
}

fn var_is_strictly_positive(kernel: &Kernel, term: TermId, target_var: usize) -> bool {
    let mut cursor = term;
    let mut d = 0usize;
    while let Some(Term::Pi { domain, codomain }) = kernel.term(cursor) {
        if term_mentions_var(kernel, *domain, target_var + d) {
            return false;
        }
        d += 1;
        cursor = *codomain;
    }
    true
}

fn term_mentions_var(kernel: &Kernel, term: TermId, target: usize) -> bool {
    let mut stack = vec![(term, 0usize)];
    while let Some((id, offset)) = stack.pop() {
        match kernel.checked_term(id) {
            Term::Var(v) => {
                if *v == target + offset {
                    return true;
                }
            }
            Term::Sort(_) | Term::NatLit(_) | Term::Const { .. } => {}
            Term::Pi { domain, codomain } => {
                stack.push((*domain, offset));
                stack.push((*codomain, offset + 1));
            }
            Term::Lam { domain, body } => {
                stack.push((*domain, offset));
                stack.push((*body, offset + 1));
            }
            Term::App { function, argument } => {
                stack.push((*function, offset));
                stack.push((*argument, offset));
            }
            Term::Let { ty, value, body } => {
                stack.push((*ty, offset));
                stack.push((*value, offset));
                stack.push((*body, offset + 1));
            }
        }
    }
    false
}
