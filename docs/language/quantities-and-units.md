# Quantities and Units

A quantity is a number paired with a physical dimension. Kollyx parses the magnitude and unit,
converts compatible units for comparisons, and rejects operations whose dimensions do not agree.

## Numeric forms and unit syntax

Numbers may be integers, decimals, or scientific notation. Without a unit they are dimensionless:

```klx
let count = 42;
let g = 9.81 m/s^2;
let c = 3e8 m/s;
let R = 8.314 J/(mol*K);
```

Supported units include SI base units (`m`, `g`/`kg`, `s`, `A`, `K`, `mol`, `cd`); derived units
(`N`, `J`, `W`, `Pa`, `Hz`, `C`, `V`, `Ω`/`Ohm`, `F`, `S`, `T`, `Wb`, `H`, `Bq`, `Gy`, `lm`, `lx`);
and accepted units such as `eV`, `L`, `bar`, `t`, `min`, `h`, `d`, `atm`, `au`, `ly`, `Da`, `rad`,
`sr`, and `deg`. SI prefixes are supported (`km`, `ms`, `µm`/`um`, `kΩ`, `GeV`, and others).

Unit expressions support powers (`m^2`, `s^-1`, `m²`), products (`*`, `·`, `.`), division (`/`), and
parentheses (`J/(mol*K)`). In a quantity literal, the unit ends at the first whitespace after its
expression: `10 km/h` is one quantity, while `10 km / 2 h` divides two quantities. Unknown units
produce `E0251` and may include a spelling suggestion.

## Arithmetic and dimensional checking

| Expression | Dimension rule | Example |
|---|---|---|
| `a + b`, `a - b` | Dimensions must match (`E0250`). Result uses the left operand's unit. | `1 km + 500 m` → `1.5 km` |
| `a * b` | Multiply dimensions. | `2 kg * 9.81 m/s^2` → `19.62 N` |
| `a / b` | Divide dimensions. | `100 km / 2 h` → `50 km/h` |
| quantity times/divided by a plain number | Plain number is dimensionless; retain the quantity's dimension when scaling. | `10 km / 4` → `2.5 km` |
| `a ^ n` | Exponent must be dimensionless; for dimensional bases it must be an integer. | `(2 m)^2` → `4 m^2` |
| comparisons | Dimensions must match; values compare in SI. | `1 km > 500 m` → `true` |
| unary `-a` | Keeps the dimension. | `-9.81 m/s^2` |

Integer division returns an integer when exact (`8 / 2` → `4`) and a decimal otherwise (`7 / 2` →
`3.5`). String concatenation can still include a quantity: `"speed = " + speed`.

## Unit conversion and display

| Function | Result |
|---|---|
| `to(q, "km/h")` | Converts to a compatible unit; a dimension mismatch is `E0250`. |
| `value(q)` | Numeric magnitude in the quantity's current unit. |
| `value(q, "km/h")` | Numeric magnitude expressed in a compatible requested unit. |
| `unit(q)` | Unit expression as a string. |
| `si(q)` | TeX `siunitx` representation, for example `\\SI{50}{km/h}`. |

Interpolating a quantity into a regular string displays its magnitude and unit. Interpolating it
into a TeX template uses `siunitx` formatting.

## Typed quantity parameters

`quantity` accepts any numeric value or dimension. `quantity<U>` constrains the dimension to the
dimension represented by unit `U`, while allowing compatible units:

```klx
fn report_speed(v: quantity<m/s>) {
    return "Speed: ${to(v, "km/h")}";
}

report_speed(36 km/h); // accepted: velocity
report_speed(3 kg);    // E0220: mass does not have the dimension of velocity
```

`quantity<1>` requires a dimensionless value. For dimensionally checking equations in source
documents, see [Dimensional Analysis of Equations](../verification/symbolic-cas-and-lint.md#dimensional-analysis-of-equations).
