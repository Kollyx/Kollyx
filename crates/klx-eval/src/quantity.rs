//! Physical quantities (`5 m/s`, `9.81 m/s^2`, `3e8 m/s`) and dimension-checked arithmetic.

use klx_syntax::units::{self, DIMENSIONLESS, Dim};

/// A magnitude in coherent SI units plus the unit it is displayed in.
#[derive(Debug, Clone)]
pub struct Quantity {
    /// Magnitude in coherent SI units (`1 km` → `1000.0`).
    pub si: f64,
    pub dim: Dim,
    /// Display unit as written (`km/h`) or derived (`m/s`, `J`); empty when dimensionless.
    pub unit: String,
    /// SI factor of `unit` (`km/h` → `0.2777…`).
    pub scale: f64,
}

impl PartialEq for Quantity {
    fn eq(&self, other: &Self) -> bool {
        self.dim == other.dim && approx_eq(self.si, other.si)
    }
}

impl Eq for Quantity {}

pub fn approx_eq(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

/// Error of a quantity operation: (code, message, hint).
pub type QtyError = (&'static str, String, Option<String>);

impl Quantity {
    pub fn dimensionless(v: f64) -> Self {
        Self {
            si: v,
            dim: DIMENSIONLESS,
            unit: String::new(),
            scale: 1.0,
        }
    }

    /// `number` in `unit` (`""` for a plain number).
    pub fn parse(number: &str, unit: &str) -> Result<Self, QtyError> {
        let v: f64 = number
            .parse()
            .map_err(|_| ("E0006", format!("invalid number `{}`", number), None))?;
        Self::with_unit(v, unit)
    }

    pub fn with_unit(v: f64, unit: &str) -> Result<Self, QtyError> {
        let u = units::parse_unit(unit).map_err(|e| {
            (
                "E0251",
                e,
                Some("units: m, g (kg), s, A, K, mol, cd, N, J, W, Pa, V, Ω, Hz, eV, L, min, h, … with SI prefixes, `^n`, `*`, `/`".to_string()),
            )
        })?;
        Ok(Self {
            si: v * u.scale,
            dim: u.dim,
            unit: unit.trim().to_string(),
            scale: u.scale,
        })
    }

    /// Magnitude in the display unit.
    pub fn value(&self) -> f64 {
        self.si / self.scale
    }

    pub fn is_dimensionless(&self) -> bool {
        self.dim == DIMENSIONLESS
    }

    /// Re-expresses the quantity in `unit` (same dimension required).
    pub fn to_unit(&self, unit: &str) -> Result<Self, QtyError> {
        let target = Self::with_unit(1.0, unit)?;
        if target.dim != self.dim {
            return Err(mismatch(
                "convert",
                self,
                &target,
                "conversion needs units of the same dimension",
            ));
        }
        Ok(Self {
            si: self.si,
            dim: self.dim,
            unit: target.unit,
            scale: target.scale,
        })
    }

    fn derived(si: f64, dim: Dim) -> Self {
        Self {
            si,
            dim,
            unit: units::canonical_unit(&dim),
            scale: 1.0,
        }
    }

    pub fn add(&self, rhs: &Self, sub: bool) -> Result<Self, QtyError> {
        if self.dim != rhs.dim {
            let op = if sub { "subtract" } else { "add" };
            return Err(mismatch(
                op,
                self,
                rhs,
                "`+`, `-` and comparisons need operands of the same dimension",
            ));
        }
        let si = if sub {
            self.si - rhs.si
        } else {
            self.si + rhs.si
        };
        // Keep the left operand's unit (`1 km + 500 m` → `1.5 km`) unless it is a bare number.
        let keep = if self.unit.is_empty() && !rhs.unit.is_empty() {
            rhs
        } else {
            self
        };
        Ok(Self {
            si,
            dim: self.dim,
            unit: keep.unit.clone(),
            scale: keep.scale,
        })
    }

    pub fn mul(&self, rhs: &Self, div: bool) -> Result<Self, QtyError> {
        if div && rhs.si == 0.0 {
            return Err(("E0250", format!("division by zero (`{}`)", rhs), None));
        }
        let si = if div {
            self.si / rhs.si
        } else {
            self.si * rhs.si
        };
        // Scaling by a plain number keeps the unit: `2 * 3 km` → `6 km`, `10 km / 2` → `5 km`.
        if rhs.is_dimensionless() && rhs.unit.is_empty() {
            return Ok(Self {
                si,
                dim: self.dim,
                unit: self.unit.clone(),
                scale: self.scale,
            });
        }
        if !div && self.is_dimensionless() && self.unit.is_empty() {
            return Ok(Self {
                si,
                dim: rhs.dim,
                unit: rhs.unit.clone(),
                scale: rhs.scale,
            });
        }
        let mut dim = self.dim;
        for i in 0..7 {
            dim[i] += if div { -rhs.dim[i] } else { rhs.dim[i] };
        }
        Ok(Self::derived(si, dim))
    }

    pub fn powi(&self, e: i32) -> Self {
        let mut dim = self.dim;
        for d in &mut dim {
            *d *= e;
        }
        if self.is_dimensionless() {
            return Self::dimensionless(self.si.powi(e));
        }
        Self::derived(self.si.powi(e), dim)
    }

    pub fn compare(&self, rhs: &Self) -> Result<std::cmp::Ordering, QtyError> {
        if self.dim != rhs.dim {
            return Err(mismatch(
                "compare",
                self,
                rhs,
                "`+`, `-` and comparisons need operands of the same dimension",
            ));
        }
        if approx_eq(self.si, rhs.si) {
            return Ok(std::cmp::Ordering::Equal);
        }
        Ok(self
            .si
            .partial_cmp(&rhs.si)
            .unwrap_or(std::cmp::Ordering::Equal))
    }

    /// `\SI{5}{m/s}` — `siunitx` markup (rendered natively by the Kollyx typesetter).
    pub fn to_siunitx(&self) -> String {
        if self.unit.is_empty() {
            format!("\\num{{{}}}", format_number(self.value()))
        } else {
            format!(
                "\\SI{{{}}}{{{}}}",
                format_number(self.value()),
                units::to_siunitx_literal(&self.unit)
            )
        }
    }
}

impl std::fmt::Display for Quantity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.unit.is_empty() {
            write!(f, "{}", format_number(self.value()))
        } else {
            write!(f, "{} {}", format_number(self.value()), self.unit)
        }
    }
}

fn mismatch(op: &str, a: &Quantity, b: &Quantity, hint: &str) -> QtyError {
    (
        "E0250",
        format!(
            "dimension mismatch: cannot {} `{}` [{}] and `{}` [{}]",
            op,
            a,
            units::describe_dim(&a.dim),
            b,
            units::describe_dim(&b.dim)
        ),
        Some(hint.to_string()),
    )
}

/// Shortest readable form: integers without decimals, 12 significant digits otherwise.
pub fn format_number(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    let a = v.abs();
    if (1e-4..1e15).contains(&a) {
        if v.fract() == 0.0 {
            return format!("{}", v as i64);
        }
        let digits = (11 - a.log10().floor() as i32).clamp(0, 15) as usize;
        let s = format!("{:.*}", digits, v);
        return s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    let s = format!("{:.11e}", v);
    match s.split_once('e') {
        Some((m, e)) => format!("{}e{}", m.trim_end_matches('0').trim_end_matches('.'), e),
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_keeps_or_derives_units() {
        let km = Quantity::parse("1", "km").unwrap();
        let m = Quantity::parse("500", "m").unwrap();
        assert_eq!(km.add(&m, false).unwrap().to_string(), "1.5 km");
        let d = Quantity::parse("100", "km").unwrap();
        let t = Quantity::parse("2", "h").unwrap();
        let v = d.mul(&t, true).unwrap();
        assert_eq!(v.to_string(), "13.8888888889 m/s");
        assert_eq!(v.to_unit("km/h").unwrap().to_string(), "50 km/h");
        let f = Quantity::parse("2", "kg")
            .unwrap()
            .mul(&Quantity::parse("9.81", "m/s^2").unwrap(), false)
            .unwrap();
        assert_eq!(f.to_string(), "19.62 N");
        assert_eq!(Quantity::dimensionless(0.1 + 0.2).to_string(), "0.3");
        assert_eq!(
            Quantity::parse("3e8", "m/s").unwrap().to_string(),
            "300000000 m/s"
        );
        assert_eq!(
            Quantity::parse("1.602e-19", "J").unwrap().to_string(),
            "1.602e-19 J"
        );
        assert_eq!(km.add(&t, false).unwrap_err().0, "E0250");
        assert_eq!(
            Quantity::parse("5", "m/s").unwrap().to_siunitx(),
            "\\SI{5}{m/s}"
        );
    }
}
