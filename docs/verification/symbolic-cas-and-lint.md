# Symbolic CAS (`@verify`), Linter, and Formatter

## Symbolic Verification (`@verify` / `check_eq`)

Runs compile-time mathematical checks before emitting PDF/HTML:

```klx
@verify algebra_checks {
    identities: [
        "(a + b)^2 == a^2 + 2*a*b + b^2",
    ];
}
```

If any identity or check fails, compilation stops with a counterexample.

### Dimensional analysis of equations

A `units` check with `vars` verifies that an equation is dimensionally homogeneous. Declare the unit
of every symbol — as a unit string or as a `.klx` [quantity](/docs/language/syntax-and-types.md#quantities-and-units)
— and Kollyx infers the dimension of each term:

```klx
let g = 9.81 m/s^2;

@verify physics {
    units newton    { equation: "F = m * a";                vars: { F: "N"; m: "kg"; a: "m/s^2"; }; }
    units kinetic   { equation: "E = \\frac{1}{2} m v^2";   vars: { E: "J"; m: "kg"; v: "km/h"; }; }
    units pendulum  { equation: "T = 2 \\pi \\sqrt{L / g}"; vars: { T: "s"; L: "m"; g: g; }; }
    units decay     { equation: "N = N0 * exp(-t / tau)";   vars: { N: "1"; N0: "1"; t: "s"; tau: "ms"; }; }
}
```

- `equation: "lhs = rhs"` or separate `lhs:` / `rhs:`; LaTeX (`\frac`, `\cdot`, `\sqrt`, `^`) and
  products by juxtaposition (`m v^2`, `2 pi r`) are understood.
- `+` / `-` need terms of the same dimension; `*` / `/` combine dimensions; `^` needs a constant
  dimensionless exponent; `sqrt` / `cbrt` must give whole exponents; the arguments of `exp`, `log`,
  `ln`, `sin`, `cos`, `tan`, … must be dimensionless; `pi` and `e` are dimensionless.
- Units accept SI prefixes and composites (`km/h`, `J/(mol*K)`, `kg*m^2/s^2`) and `siunitx`
  notation (`\si{\kilo\watt\hour}`).

Every failure is `E0423` and names the offending term:

```text
error[E0423]: equation `E = m * v` in `physics.momentum_as_energy` is not dimensionally homogeneous:
              left side is energy (m^2·kg·s^-2), right side is momentum (m·kg·s^-1)
error[E0423]: dimensional error in `physics.mixed_sum` (right side `v + a`):
              cannot add `v` [velocity (m·s^-1)] and `a` [acceleration (m·s^-2)]
error[E0423]: dimensional error in `physics.exp_of_time` (right side `exp(t)`):
              argument `t` of `exp` must be dimensionless, found time (s)
```

Without `vars`, a `units` check compares two units (`lhs: "kg * m^2 / s^2"; rhs: "N * m";`), as before.

## Linter (`kollyx lint`)

Audits DSL style (including template fragments never placed with `\klxuse` — `L106`), LaTeX typography, unpinned sources (`!blake3` / `!sha256` / `!pin`), and proof consistency (`L101..L305`). Template fragments are linted as virtual `fragment:<name>` files; `--fix` never rewrites them (fix the template in the `.klx` instead):

```bash
kollyx lint --rules
kollyx lint --explain L202
kollyx lint --fix
```

## Formatter (`kollyx fmt`)

Formats `.klx` files, aligns `.tex` tables, and sorts `.bib` entries:

```bash
kollyx fmt
kollyx fmt --check
```
