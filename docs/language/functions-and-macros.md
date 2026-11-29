# Functions (`fn`), Macros (`macro`), and Modules (`import`)

## Functions (`fn`)

Functions encapsulate reusable logic and return values with `return`:

```klx
fn make_title(topic, part) {
    return topic + " — Part " + part;
}
```

They support local scoped parameters, `if`/`else`, `for`, and recursion (up to depth `64`).

## Macros (`macro`)

Macros expand declarations and targets (`paper`, `exam`, `slides`, `prelude`, `@var`) into the build plan:

```klx
macro make_paper(target_name, part_num, topic) {
    paper target_name {
        title: make_title(topic, part_num);
        journal: "ams";
        outputs: [pdf];
    }
}

make_paper("adic_part1", 1, "Adic Geometry");
```

When the target identifier (`target_name`) matches a string parameter/variable, Kollyx resolves the final target name dynamically.

## Importing Modules and Packages (`import`)

- Local file:
  ```klx
  import "shared/macros.klx" as m;
  ```
- Vellyum package installed in `.kollyx/packages/`:
  ```klx
  import "pkg:comm-alg@0.2.0" as ca;
  ```

Preludes, variables, functions, and macros imported with `as <alias>` are accessed via `<alias>.<name>`.
