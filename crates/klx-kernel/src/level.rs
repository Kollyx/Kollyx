use alloc::{boxed::Box, collections::BTreeMap};
use core::fmt;

/// A universe level. Parameters are numbered from zero in declaration order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    Zero,
    Param(usize),
    Succ(Box<Level>),
    Max(Box<Level>, Box<Level>),
    /// Zero when the right side is zero, and the maximum otherwise.
    IMax(Box<Level>, Box<Level>),
}

impl Level {
    pub fn succ(self) -> Self {
        Self::Succ(Box::new(self))
    }

    pub fn max(self, other: Self) -> Self {
        match (self, other) {
            (Self::Zero, level) | (level, Self::Zero) => level,
            (left, right) if left == right => left,
            (left, right) => Self::Max(Box::new(left), Box::new(right)),
        }
    }

    pub fn imax(self, other: Self) -> Self {
        match other.positivity(&Assumptions::new()) {
            Positivity::Zero => Self::Zero,
            Positivity::Positive => self.max(other),
            Positivity::Unknown(_) if self == Self::Zero || self == other => other,
            Positivity::Unknown(_) => Self::IMax(Box::new(self), Box::new(other)),
        }
    }

    /// `self ≤ other` for every assignment of natural numbers to the parameters.
    pub fn leq(&self, other: &Self) -> bool {
        other.clone().max(self.clone()).equivalent(other)
    }

    /// Whether the level is positive for every assignment (so a `Sort` at this
    /// level can never be `Prop`).
    pub fn is_never_zero(&self) -> bool {
        matches!(self.positivity(&Assumptions::new()), Positivity::Positive)
    }

    /// Equality for every assignment of natural numbers to the parameters.
    pub fn equivalent(&self, other: &Self) -> bool {
        self == other || self.equivalent_under(other, &mut Assumptions::new())
    }

    pub(crate) fn unbound_param(&self, count: usize) -> Option<usize> {
        match self {
            Self::Param(index) if *index >= count => Some(*index),
            Self::Zero | Self::Param(_) => None,
            Self::Succ(inner) => inner.unbound_param(count),
            Self::Max(left, right) | Self::IMax(left, right) => left
                .unbound_param(count)
                .or_else(|| right.unbound_param(count)),
        }
    }

    pub(crate) fn instantiate(&self, levels: Option<&[Self]>) -> Self {
        let Some(levels) = levels else {
            return self.clone();
        };

        match self {
            Self::Zero => Self::Zero,
            Self::Param(index) => levels[*index].clone(),
            Self::Succ(inner) => inner.instantiate(Some(levels)).succ(),
            Self::Max(left, right) => left
                .instantiate(Some(levels))
                .max(right.instantiate(Some(levels))),
            Self::IMax(left, right) => left
                .instantiate(Some(levels))
                .imax(right.instantiate(Some(levels))),
        }
    }

    fn equivalent_under(&self, other: &Self, assumptions: &mut Assumptions) -> bool {
        // A branch is needed only when an `imax` depends on whether a
        // parameter is zero. Otherwise both sides reduce to ordinary maxima.
        let undecided = match (self.normal_max(assumptions), other.normal_max(assumptions)) {
            (Ok(left), Ok(right)) => return left == right,
            (Err(param), _) | (_, Err(param)) => param,
        };

        assumptions.insert(undecided, false);
        let zero_case = self.equivalent_under(other, assumptions);
        assumptions.insert(undecided, true);
        let equal = zero_case && self.equivalent_under(other, assumptions);
        assumptions.remove(&undecided);
        equal
    }

    fn positivity(&self, assumptions: &Assumptions) -> Positivity {
        match self {
            Self::Zero => Positivity::Zero,
            Self::Succ(_) => Positivity::Positive,
            Self::Param(index) => match assumptions.get(index) {
                Some(false) => Positivity::Zero,
                Some(true) => Positivity::Positive,
                None => Positivity::Unknown(*index),
            },
            Self::IMax(_, right) => right.positivity(assumptions),
            Self::Max(left, right) => {
                match (left.positivity(assumptions), right.positivity(assumptions)) {
                    (Positivity::Positive, _) | (_, Positivity::Positive) => Positivity::Positive,
                    (Positivity::Zero, other) | (other, Positivity::Zero) => other,
                    (unknown, _) => unknown,
                }
            }
        }
    }

    fn normal_max(&self, assumptions: &Assumptions) -> Result<NormalMax, usize> {
        let mut normal = NormalMax::default();
        self.collect_max(0, assumptions, &mut normal)?;
        // Each remaining parameter can independently take any natural value.
        // Its offset already bounds every constant at or below that offset.
        if normal
            .offsets
            .values()
            .any(|offset| *offset >= normal.constant)
        {
            normal.constant = 0;
        }
        Ok(normal)
    }

    fn collect_max(
        &self,
        offset: usize,
        assumptions: &Assumptions,
        normal: &mut NormalMax,
    ) -> Result<(), usize> {
        match self {
            Self::Zero => normal.constant = normal.constant.max(offset),
            Self::Param(index) => match assumptions.get(index) {
                Some(false) => normal.constant = normal.constant.max(offset),
                positive => {
                    // In the positive branch, write `param = 1 + fresh_param`.
                    let offset = offset + usize::from(positive.is_some());
                    let entry = normal.offsets.entry(*index).or_default();
                    *entry = (*entry).max(offset);
                }
            },
            Self::Succ(inner) => inner.collect_max(offset + 1, assumptions, normal)?,
            Self::Max(left, right) => {
                left.collect_max(offset, assumptions, normal)?;
                right.collect_max(offset, assumptions, normal)?;
            }
            Self::IMax(left, right) => match right.positivity(assumptions) {
                Positivity::Zero => normal.constant = normal.constant.max(offset),
                Positivity::Positive => {
                    left.collect_max(offset, assumptions, normal)?;
                    right.collect_max(offset, assumptions, normal)?;
                }
                Positivity::Unknown(index) => return Err(index),
            },
        }
        Ok(())
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zero => f.write_str("0"),
            Self::Param(index) => write!(f, "u{index}"),
            Self::Succ(inner) => write!(f, "succ({inner})"),
            Self::Max(left, right) => write!(f, "max({left}, {right})"),
            Self::IMax(left, right) => write!(f, "imax({left}, {right})"),
        }
    }
}

type Assumptions = BTreeMap<usize, bool>;

enum Positivity {
    Zero,
    Positive,
    Unknown(usize),
}

/// A maximum of a constant and at most one offset per variable.
#[derive(Default, PartialEq, Eq)]
struct NormalMax {
    constant: usize,
    offsets: BTreeMap<usize, usize>,
}
