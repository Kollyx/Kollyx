# Macros (`macro`)

A macro expands into build-plan declarations. It is useful when several targets share a structure
but differ in names, metadata, or options. Use an [`fn`](functions.md) when you only need a value;
use a [`template`](templates.md) when you need reusable TeX.

```klx
macro make_paper(name: string, part: int, topic: string, journal: string = "ams") {
    paper name {
        title: "Part ${part}: ${topic}";
        journal: journal;
        outputs: [pdf];
    }
}

make_paper("adic_part1", 1, "Adic Geometry");
```

The target name can be a macro parameter: when an identifier in a declaration position matches a
string parameter or variable, Kollyx resolves it to that value. Parameters support the same types,
defaults, optional markers, and named arguments as functions; see [Parameter Types](functions.md#parameter-types).

Macro bodies can use `if` and `for` to generate declarations conditionally or repeatedly. Each
macro call has a local scope. Recursion is limited to a call depth of 64.

## Validation

Before evaluation, Kollyx statically checks locally declared macro calls for argument count, names,
and literal argument types. This catches errors even in branches or loops that do not execute in the
current build. Template declarations called from a macro are checked under the same rules.
