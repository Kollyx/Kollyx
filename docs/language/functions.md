# Functions (`fn`)

A function computes and returns one value. It can contain local declarations, `if`/`else`, `for`,
and a `return` statement. Use a function for calculations and formatting; use a [macro](macros.md)
when the reusable body must declare targets.

```klx
fn make_title(topic: string, part: int) {
    return topic + " — Part " + part;
}

let title = make_title("Adic Geometry", 1);
```

Functions can be recursive, with a maximum call depth of 64. Parameters without annotations accept
any value. Parameter order and named-call rules are described below.

## Parameter types

The same parameter type syntax is accepted by functions, macros, and templates:

| Type | Accepted value |
|---|---|
| `string` (`str`) | String value. |
| `int` | Signed integer. |
| `bool` | `true` or `false`. |
| `tex` | TeX block or string whose braces and environments balance. |
| `label` | Label key `prefix:key`, for example `"thm:etale-descent"`. |
| `cite` | Citation key declared in a `sources` block, for example `scholze12` or `"scholze12"`. |
| `list<T>` (`list` means `list<any>`) | List in which every element satisfies `T`, such as `list<cite>` or `list<tex>`. Nested `list<T>` is supported. |
| `quantity` | Any numeric value or physical dimension. |
| `quantity<U>` | Quantity with the dimension of unit `U`; compatible units are accepted, e.g. `quantity<m/s>` accepts `36 km/h`. `quantity<1>` means dimensionless. |
| `map` | Map value. |
| `any` | Any supported value; equivalent to an unannotated parameter. |

Unknown types are rejected (`E0230`). A type annotation checks the evaluated argument at the call
site; an incompatible value reports `E0220`.

### Optional and default parameters

Append `?` to make an argument optional. When omitted, it receives the empty value for its type:
empty string, zero, `false`, empty list/map, empty TeX, or a dimensionless zero quantity. A default
expression is evaluated when the caller omits that argument:

```klx
fn label_for(topic: string, edition: string = "draft", prefix: string?) {
    return "${edition}: ${topic} ${prefix}";
}
```

Both `name: T?` and `name: T = expression` are optional. Use a default when a meaningful fallback
exists; use `?` when an empty value is the intended behavior.

### Calling functions

Arguments can be positional or named. Positional arguments must come before named arguments; each
argument can be supplied only once:

```klx
make_title("Adic Geometry", 1);
make_title(part: 2, topic: "Étale Cohomology");
make_title("Algebra", part: 3);
```

Unknown names, duplicates, positional arguments after named arguments, missing required arguments,
and type mismatches produce diagnostics (`E0220`–`E0224`). Calls to locally declared functions are
checked statically, including calls inside branches and loops that do not run in the current build.
