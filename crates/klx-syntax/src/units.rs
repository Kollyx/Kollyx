//! SI units and dimensional analysis shared by the `.klx` evaluator (quantity literals such as
//! `5 m/s`) and the `@verify units` checker.
//!
//! A dimension is the exponent vector over the seven SI base units `[m, kg, s, A, K, mol, cd]`.
//! A unit is a dimension plus a scale factor to the coherent SI unit (`km` → `1000`).

use crate::diag::suggest_closest;

pub type Dim = [i32; 7];

pub const DIMENSIONLESS: Dim = [0; 7];
const BASE_NAMES: [&str; 7] = ["m", "kg", "s", "A", "K", "mol", "cd"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unit {
    pub dim: Dim,
    /// Multiply a magnitude in this unit by `scale` to get the coherent SI magnitude.
    pub scale: f64,
}

/// (symbol, dimension, scale, accepts SI prefixes)
const UNITS: &[(&str, Dim, f64, bool)] = &[
    // Base units (the kilogram is `k` + `g`).
    ("m", [1, 0, 0, 0, 0, 0, 0], 1.0, true),
    ("g", [0, 1, 0, 0, 0, 0, 0], 1e-3, true),
    ("s", [0, 0, 1, 0, 0, 0, 0], 1.0, true),
    ("A", [0, 0, 0, 1, 0, 0, 0], 1.0, true),
    ("K", [0, 0, 0, 0, 1, 0, 0], 1.0, true),
    ("mol", [0, 0, 0, 0, 0, 1, 0], 1.0, true),
    ("cd", [0, 0, 0, 0, 0, 0, 1], 1.0, true),
    // Coherent derived units.
    ("Hz", [0, 0, -1, 0, 0, 0, 0], 1.0, true),
    ("N", [1, 1, -2, 0, 0, 0, 0], 1.0, true),
    ("Pa", [-1, 1, -2, 0, 0, 0, 0], 1.0, true),
    ("J", [2, 1, -2, 0, 0, 0, 0], 1.0, true),
    ("W", [2, 1, -3, 0, 0, 0, 0], 1.0, true),
    ("C", [0, 0, 1, 1, 0, 0, 0], 1.0, true),
    ("V", [2, 1, -3, -1, 0, 0, 0], 1.0, true),
    ("F", [-2, -1, 4, 2, 0, 0, 0], 1.0, true),
    ("Ohm", [2, 1, -3, -2, 0, 0, 0], 1.0, true),
    ("ohm", [2, 1, -3, -2, 0, 0, 0], 1.0, true),
    ("Ω", [2, 1, -3, -2, 0, 0, 0], 1.0, true),
    ("S", [-2, -1, 3, 2, 0, 0, 0], 1.0, true),
    ("Wb", [2, 1, -2, -1, 0, 0, 0], 1.0, true),
    ("T", [0, 1, -2, -1, 0, 0, 0], 1.0, true),
    ("H", [2, 1, -2, -2, 0, 0, 0], 1.0, true),
    ("Bq", [0, 0, -1, 0, 0, 0, 0], 1.0, true),
    ("Gy", [2, 0, -2, 0, 0, 0, 0], 1.0, true),
    ("lm", [0, 0, 0, 0, 0, 0, 1], 1.0, true),
    ("lx", [-2, 0, 0, 0, 0, 0, 1], 1.0, true),
    // Accepted non-SI units.
    ("eV", [2, 1, -2, 0, 0, 0, 0], 1.602_176_634e-19, true),
    ("L", [3, 0, 0, 0, 0, 0, 0], 1e-3, true),
    ("l", [3, 0, 0, 0, 0, 0, 0], 1e-3, true),
    ("bar", [-1, 1, -2, 0, 0, 0, 0], 1e5, true),
    ("t", [0, 1, 0, 0, 0, 0, 0], 1e3, false),
    ("min", [0, 0, 1, 0, 0, 0, 0], 60.0, false),
    ("h", [0, 0, 1, 0, 0, 0, 0], 3600.0, false),
    ("d", [0, 0, 1, 0, 0, 0, 0], 86_400.0, false),
    ("atm", [-1, 1, -2, 0, 0, 0, 0], 101_325.0, false),
    ("au", [1, 0, 0, 0, 0, 0, 0], 149_597_870_700.0, false),
    ("ly", [1, 0, 0, 0, 0, 0, 0], 9_460_730_472_580_800.0, false),
    ("Da", [0, 1, 0, 0, 0, 0, 0], 1.660_539_066_6e-27, true),
    // Dimensionless.
    ("rad", DIMENSIONLESS, 1.0, true),
    ("sr", DIMENSIONLESS, 1.0, false),
    ("deg", DIMENSIONLESS, std::f64::consts::PI / 180.0, false),
    ("°", DIMENSIONLESS, std::f64::consts::PI / 180.0, false),
];

const PREFIXES: &[(&str, f64)] = &[
    ("Q", 1e30),
    ("R", 1e27),
    ("Y", 1e24),
    ("Z", 1e21),
    ("E", 1e18),
    ("P", 1e15),
    ("T", 1e12),
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("h", 1e2),
    ("da", 1e1),
    ("d", 1e-1),
    ("c", 1e-2),
    ("m", 1e-3),
    ("µ", 1e-6),
    ("μ", 1e-6),
    ("u", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
    ("f", 1e-15),
    ("a", 1e-18),
    ("z", 1e-21),
    ("y", 1e-24),
];

/// Named coherent units used to display results of quantity arithmetic (`N·m` → `J`).
const NAMED_DERIVED: &[(&str, Dim)] = &[
    ("N", [1, 1, -2, 0, 0, 0, 0]),
    ("J", [2, 1, -2, 0, 0, 0, 0]),
    ("W", [2, 1, -3, 0, 0, 0, 0]),
    ("Pa", [-1, 1, -2, 0, 0, 0, 0]),
    ("C", [0, 0, 1, 1, 0, 0, 0]),
    ("V", [2, 1, -3, -1, 0, 0, 0]),
    ("Ω", [2, 1, -3, -2, 0, 0, 0]),
    ("F", [-2, -1, 4, 2, 0, 0, 0]),
    ("T", [0, 1, -2, -1, 0, 0, 0]),
    ("Wb", [2, 1, -2, -1, 0, 0, 0]),
];

/// Human names of common dimensions, shown in diagnostics.
const DIM_NAMES: &[(&str, Dim)] = &[
    ("dimensionless", DIMENSIONLESS),
    ("length", [1, 0, 0, 0, 0, 0, 0]),
    ("mass", [0, 1, 0, 0, 0, 0, 0]),
    ("time", [0, 0, 1, 0, 0, 0, 0]),
    ("electric current", [0, 0, 0, 1, 0, 0, 0]),
    ("temperature", [0, 0, 0, 0, 1, 0, 0]),
    ("amount of substance", [0, 0, 0, 0, 0, 1, 0]),
    ("luminous intensity", [0, 0, 0, 0, 0, 0, 1]),
    ("area", [2, 0, 0, 0, 0, 0, 0]),
    ("volume", [3, 0, 0, 0, 0, 0, 0]),
    ("frequency", [0, 0, -1, 0, 0, 0, 0]),
    ("velocity", [1, 0, -1, 0, 0, 0, 0]),
    ("acceleration", [1, 0, -2, 0, 0, 0, 0]),
    ("momentum", [1, 1, -1, 0, 0, 0, 0]),
    ("force", [1, 1, -2, 0, 0, 0, 0]),
    ("energy", [2, 1, -2, 0, 0, 0, 0]),
    ("power", [2, 1, -3, 0, 0, 0, 0]),
    ("pressure", [-1, 1, -2, 0, 0, 0, 0]),
    ("density", [-3, 1, 0, 0, 0, 0, 0]),
    ("electric charge", [0, 0, 1, 1, 0, 0, 0]),
    ("voltage", [2, 1, -3, -1, 0, 0, 0]),
    ("resistance", [2, 1, -3, -2, 0, 0, 0]),
    ("capacitance", [-2, -1, 4, 2, 0, 0, 0]),
    ("magnetic flux density", [0, 1, -2, -1, 0, 0, 0]),
];

fn lookup_atom(atom: &str) -> Option<Unit> {
    if let Some((_, dim, scale, _)) = UNITS.iter().find(|(n, ..)| *n == atom) {
        return Some(Unit {
            dim: *dim,
            scale: *scale,
        });
    }
    for (p, factor) in PREFIXES {
        if let Some(base) = atom.strip_prefix(p) {
            if let Some((_, dim, scale, prefixable)) = UNITS.iter().find(|(n, ..)| *n == base) {
                if *prefixable {
                    return Some(Unit {
                        dim: *dim,
                        scale: scale * factor,
                    });
                }
            }
        }
    }
    None
}

/// Spelled-out unit names mapped to their symbols, for "did you mean" hints.
const UNIT_WORDS: &[(&str, &str)] = &[
    ("meter", "m"),
    ("metre", "m"),
    ("kilometer", "km"),
    ("kilometre", "km"),
    ("centimeter", "cm"),
    ("millimeter", "mm"),
    ("gram", "g"),
    ("kilogram", "kg"),
    ("second", "s"),
    ("sec", "s"),
    ("minute", "min"),
    ("hour", "h"),
    ("hr", "h"),
    ("day", "d"),
    ("ampere", "A"),
    ("amp", "A"),
    ("kelvin", "K"),
    ("mole", "mol"),
    ("candela", "cd"),
    ("hertz", "Hz"),
    ("newton", "N"),
    ("pascal", "Pa"),
    ("joule", "J"),
    ("watt", "W"),
    ("coulomb", "C"),
    ("volt", "V"),
    ("farad", "F"),
    ("tesla", "T"),
    ("weber", "Wb"),
    ("henry", "H"),
    ("liter", "L"),
    ("litre", "L"),
    ("electronvolt", "eV"),
    ("radian", "rad"),
    ("degree", "deg"),
];

fn unknown_atom(atom: &str) -> String {
    let lower = atom.to_ascii_lowercase();
    let singular = lower.strip_suffix('s').unwrap_or(&lower);
    if let Some((_, sym)) = UNIT_WORDS
        .iter()
        .find(|(w, _)| *w == lower || *w == singular)
    {
        return format!("unknown unit `{}` (did you mean `{}`?)", atom, sym);
    }
    let names: Vec<&str> = UNITS
        .iter()
        .map(|(n, ..)| *n)
        .chain(["kg", "km", "cm", "mm", "ms", "kJ", "kW"])
        .collect();
    match suggest_closest(atom, names.iter().copied()) {
        Some(c) => format!("unknown unit `{}` (did you mean `{}`?)", atom, c),
        None => format!("unknown unit `{}`", atom),
    }
}

fn mul(a: Unit, b: Unit, sign: i32) -> Unit {
    let mut dim = a.dim;
    for i in 0..7 {
        dim[i] += sign * b.dim[i];
    }
    let scale = if sign > 0 {
        a.scale * b.scale
    } else {
        a.scale / b.scale
    };
    Unit { dim, scale }
}

fn pow(u: Unit, e: i32) -> Unit {
    let mut dim = u.dim;
    for d in &mut dim {
        *d *= e;
    }
    Unit {
        dim,
        scale: u.scale.powi(e),
    }
}

struct UnitParser<'a> {
    chars: Vec<char>,
    pos: usize,
    src: &'a str,
}

impl UnitParser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    /// expr := term ((`*` | `·` | `.` | ws | `/`) term)*  — `/` divides by the next term only.
    fn expr(&mut self) -> Result<Unit, String> {
        self.skip_ws();
        let mut acc = self.term()?;
        loop {
            let before = self.pos;
            self.skip_ws();
            let sign = match self.peek() {
                Some('*' | '·' | '.' | '⋅') => {
                    self.pos += 1;
                    1
                }
                Some('/') => {
                    self.pos += 1;
                    -1
                }
                Some(')') | None => {
                    self.pos = before;
                    break;
                }
                Some(_) if self.pos > before => 1, // juxtaposition `kg m`
                Some(c) => return Err(format!("unexpected `{}` in unit `{}`", c, self.src)),
            };
            self.skip_ws();
            let rhs = self.term()?;
            acc = mul(acc, rhs, sign);
        }
        Ok(acc)
    }

    fn term(&mut self) -> Result<Unit, String> {
        let base = match self.peek() {
            Some('(') => {
                self.pos += 1;
                let inner = self.expr()?;
                self.skip_ws();
                if self.peek() != Some(')') {
                    return Err(format!("unclosed `(` in unit `{}`", self.src));
                }
                self.pos += 1;
                inner
            }
            Some('1') => {
                self.pos += 1;
                Unit {
                    dim: DIMENSIONLESS,
                    scale: 1.0,
                }
            }
            Some(c) if is_unit_char(c) => {
                let start = self.pos;
                while self.peek().is_some_and(is_unit_char) {
                    self.pos += 1;
                }
                let atom: String = self.chars[start..self.pos].iter().collect();
                lookup_atom(&atom).ok_or_else(|| unknown_atom(&atom))?
            }
            Some(c) => return Err(format!("unexpected `{}` in unit `{}`", c, self.src)),
            None => return Err(format!("incomplete unit `{}`", self.src)),
        };
        Ok(match self.peek() {
            Some('^') => {
                self.pos += 1;
                let neg = if self.peek() == Some('-') {
                    self.pos += 1;
                    true
                } else {
                    false
                };
                let start = self.pos;
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.pos += 1;
                }
                let digits: String = self.chars[start..self.pos].iter().collect();
                let e: i32 = digits
                    .parse()
                    .map_err(|_| format!("invalid exponent in unit `{}`", self.src))?;
                pow(base, if neg { -e } else { e })
            }
            Some('²') => {
                self.pos += 1;
                pow(base, 2)
            }
            Some('³') => {
                self.pos += 1;
                pow(base, 3)
            }
            _ => base,
        })
    }
}

fn is_unit_char(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, 'µ' | 'μ' | 'Ω' | '°')
}

/// Converts `siunitx` notation (`\si{\kilo\meter\per\hour}`, `\SI{9.8}{\meter\per\second\squared}`)
/// into the plain notation accepted by [`parse_unit`]; plain input is returned unchanged.
pub fn normalize_siunitx(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    let braced = |s: &str, from: usize| -> Option<(String, usize)> {
        let open = s[from..].find('{')? + from;
        let mut depth = 0;
        for (i, ch) in s[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((s[open + 1..open + i].to_string(), open + i + 1));
                    }
                }
                _ => {}
            }
        }
        None
    };
    if let Some(pos) = s.find("\\SI{").or_else(|| s.find("\\qty{")) {
        if let Some((_, after_num)) = braced(&s, pos) {
            if let Some((unit, _)) = braced(&s, after_num) {
                s = unit;
            }
        }
    } else if let Some(pos) = s.find("\\si{").or_else(|| s.find("\\unit{")) {
        if let Some((unit, _)) = braced(&s, pos) {
            s = unit;
        }
    }
    if !s.contains('\\') {
        return s;
    }
    const MACROS: &[(&str, &str)] = &[
        ("\\kilogram", "kg"),
        ("\\gram", "g"),
        ("\\metre", "m"),
        ("\\meter", "m"),
        ("\\second", "s"),
        ("\\ampere", "A"),
        ("\\kelvin", "K"),
        ("\\mole", "mol"),
        ("\\candela", "cd"),
        ("\\hertz", "Hz"),
        ("\\newton", "N"),
        ("\\pascal", "Pa"),
        ("\\joule", "J"),
        ("\\watt", "W"),
        ("\\coulomb", "C"),
        ("\\volt", "V"),
        ("\\farad", "F"),
        ("\\ohm", "Ohm"),
        ("\\siemens", "S"),
        ("\\weber", "Wb"),
        ("\\tesla", "T"),
        ("\\henry", "H"),
        ("\\electronvolt", "eV"),
        ("\\litre", "L"),
        ("\\liter", "L"),
        ("\\minute", "min"),
        ("\\hour", "h"),
        ("\\day", "d"),
        ("\\radian", "rad"),
        ("\\degree", "deg"),
    ];
    const PREFIX_MACROS: &[(&str, &str)] = &[
        ("\\giga", "G"),
        ("\\mega", "M"),
        ("\\kilo", "k"),
        ("\\centi", "c"),
        ("\\milli", "m"),
        ("\\micro", "µ"),
        ("\\nano", "n"),
        ("\\pico", "p"),
    ];
    // Tokenize macro by macro so prefixes glue to the next unit and `\per` / `\squared` apply to it.
    let mut out = String::new();
    let mut per_next = false;
    let mut prefix = String::new();
    let mut rest = s.as_str();
    while let Some(pos) = rest.find('\\') {
        let after = &rest[pos + 1..];
        let len = after
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(after.len());
        let name = format!("\\{}", &after[..len]);
        rest = &after[len..];
        match name.as_str() {
            "\\per" => per_next = true,
            "\\squared" => out.push_str("^2"),
            "\\cubed" => out.push_str("^3"),
            "\\square" | "\\cubic" => {}
            other => {
                if let Some((_, p)) = PREFIX_MACROS.iter().find(|(m, _)| *m == other) {
                    prefix.push_str(p);
                } else if let Some((_, u)) = MACROS.iter().find(|(m, _)| *m == other) {
                    if !out.is_empty() {
                        out.push_str(if per_next { "/" } else { "*" });
                    } else if per_next {
                        out.push_str("1/");
                    }
                    per_next = false;
                    out.push_str(&prefix);
                    prefix.clear();
                    out.push_str(u);
                } else {
                    out.push_str(other); // left as-is so `parse_unit` reports it
                }
            }
        }
    }
    out
}

/// Parses a unit expression: `m/s`, `km/h`, `kg*m^2/s^2`, `kg·m²·s⁻²`-style `kg m^2 s^-2`,
/// `J/(mol*K)`, `1/s`, `µm`, or `siunitx` macros (`\kilo\meter\per\hour`).
pub fn parse_unit(raw: &str) -> Result<Unit, String> {
    let s = normalize_siunitx(raw);
    let s = s.trim();
    if s.is_empty() || s == "1" {
        return Ok(Unit {
            dim: DIMENSIONLESS,
            scale: 1.0,
        });
    }
    let mut p = UnitParser {
        chars: s.chars().collect(),
        pos: 0,
        src: s,
    };
    let u = p.expr()?;
    p.skip_ws();
    if p.pos < p.chars.len() {
        return Err(format!("unexpected `{}` in unit `{}`", p.chars[p.pos], s));
    }
    Ok(u)
}

/// `kg·m^2·s^-2` (or `dimensionless`) — exponent-vector form used in diagnostics.
pub fn format_dim(dim: &Dim) -> String {
    let parts: Vec<String> = dim
        .iter()
        .enumerate()
        .filter(|(_, e)| **e != 0)
        .map(|(i, e)| {
            if *e == 1 {
                BASE_NAMES[i].to_string()
            } else {
                format!("{}^{}", BASE_NAMES[i], e)
            }
        })
        .collect();
    if parts.is_empty() {
        "dimensionless".to_string()
    } else {
        parts.join("·")
    }
}

/// Readable coherent SI unit for a dimension: a named unit (`J`, `N`, …) or `kg·m/s^2`.
pub fn canonical_unit(dim: &Dim) -> String {
    if *dim == DIMENSIONLESS {
        return String::new();
    }
    if let Some((n, _)) = NAMED_DERIVED.iter().find(|(_, d)| d == dim) {
        return n.to_string();
    }
    let fmt = |e: i32, i: usize| {
        if e == 1 {
            BASE_NAMES[i].to_string()
        } else {
            format!("{}^{}", BASE_NAMES[i], e)
        }
    };
    let num: Vec<String> = dim
        .iter()
        .enumerate()
        .filter(|(_, e)| **e > 0)
        .map(|(i, e)| fmt(*e, i))
        .collect();
    let den: Vec<String> = dim
        .iter()
        .enumerate()
        .filter(|(_, e)| **e < 0)
        .map(|(i, e)| fmt(-*e, i))
        .collect();
    match (num.is_empty(), den.is_empty()) {
        (_, true) => num.join("·"),
        (true, false) => format!("1/{}", den.join("·")),
        (false, false) if den.len() == 1 => format!("{}/{}", num.join("·"), den[0]),
        (false, false) => format!("{}/({})", num.join("·"), den.join("·")),
    }
}

/// `velocity (m·s^-1)` — dimension with its common name, for diagnostics.
pub fn describe_dim(dim: &Dim) -> String {
    match DIM_NAMES.iter().find(|(_, d)| d == dim) {
        Some((name, d)) if *d == DIMENSIONLESS => name.to_string(),
        Some((name, _)) => format!("{} ({})", name, format_dim(dim)),
        None => format_dim(dim),
    }
}

/// Unit text in `siunitx` literal form for `\SI{value}{unit}` (`kg·m^2/s^2` → `kg.m^{2}/s^{2}`).
pub fn to_siunitx_literal(unit: &str) -> String {
    let mut out = String::new();
    let mut chars = unit.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '·' | '*' | '⋅' => out.push('.'),
            'Ω' => out.push_str("\\ohm"),
            'µ' | 'μ' => out.push_str("\\micro "),
            '°' => out.push_str("\\degree"),
            '²' => out.push_str("^{2}"),
            '³' => out.push_str("^{3}"),
            '^' => {
                let mut exp = String::new();
                while let Some(&n) = chars.peek() {
                    if n == '-' && exp.is_empty() || n.is_ascii_digit() {
                        exp.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                out.push_str(&format!("^{{{}}}", exp));
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0)
    }

    #[test]
    fn parses_prefixed_composite_and_siunitx_units() {
        let v = parse_unit("km/h").unwrap();
        assert_eq!(v.dim, [1, 0, -1, 0, 0, 0, 0]);
        assert!(close(v.scale, 1000.0 / 3600.0));
        assert_eq!(
            parse_unit("kg*m^2/s^2").unwrap().dim,
            parse_unit("J").unwrap().dim
        );
        assert_eq!(
            parse_unit("kg m^2 s^-2").unwrap().dim,
            parse_unit("N*m").unwrap().dim
        );
        assert_eq!(
            parse_unit("J/(mol*K)").unwrap().dim,
            [2, 1, -2, 0, -1, -1, 0]
        );
        assert_eq!(parse_unit("m/s²").unwrap().dim, [1, 0, -2, 0, 0, 0, 0]);
        assert!(close(parse_unit("µm").unwrap().scale, 1e-6));
        assert!(close(parse_unit("kg").unwrap().scale, 1.0));
        assert!(close(parse_unit("ms").unwrap().scale, 1e-3));
        assert!(close(parse_unit("min").unwrap().scale, 60.0));
        assert_eq!(
            parse_unit("\\si{\\kilo\\meter\\per\\hour}").unwrap(),
            parse_unit("km/h").unwrap()
        );
        assert_eq!(
            parse_unit("\\SI{9.8}{\\meter\\per\\second\\squared}")
                .unwrap()
                .dim,
            [1, 0, -2, 0, 0, 0, 0]
        );
        assert_eq!(parse_unit("1/s").unwrap().dim, [0, 0, -1, 0, 0, 0, 0]);
        assert!(
            parse_unit("meters")
                .unwrap_err()
                .contains("unknown unit `meters`")
        );
        assert!(parse_unit("m/").is_err());
    }

    #[test]
    fn formats_dimensions() {
        assert_eq!(canonical_unit(&[1, 1, -2, 0, 0, 0, 0]), "N");
        assert_eq!(canonical_unit(&[1, 0, -1, 0, 0, 0, 0]), "m/s");
        assert_eq!(
            canonical_unit(&[2, 1, -2, 0, -1, -1, 0]),
            "m^2·kg/(s^2·K·mol)"
        );
        assert_eq!(describe_dim(&[1, 0, -1, 0, 0, 0, 0]), "velocity (m·s^-1)");
        assert_eq!(to_siunitx_literal("kg·m^2/s^-2"), "kg.m^{2}/s^{-2}");
    }
}
