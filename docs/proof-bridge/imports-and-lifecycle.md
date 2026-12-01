# Imports, Caching, and Lifecycle

When `klx-eval` evaluates an `import` statement whose resolved file path ends with `.kxp`, it switches from the `.klx` parser pipeline to the proof-bridge pipeline (`Evaluator::import_kxp_module`).

## Step-by-Step Resolution Lifecycle

1. **Path resolution & cycle detection**:
   - `Evaluator::resolve_import` resolves the import path relative to the importing file's directory (`self.cur_dir`).
   - The path is canonicalized (`fs::canonicalize`).
   - `self.import_stack` is checked to ensure there are no circular imports (`E0202`).
2. **Import-once cache check (`self.module_cache`)**:
   - If the canonical `.kxp` path is already in `self.module_cache`, the `.kxp` file is **not** re-parsed or re-checked; the cached `CachedModule { mod_ns, origin_file }` is reused immediately, and `bind_cached_module` binds the requested symbols into the importer's scope.
   - Otherwise, `Evaluator::import_kxp_module` runs.
3. **Kernel verification (`klx_proof::check_file_with_session`)**:
   - `klx-proof` loads the `.kxp` module and all of its transitive `.kxp` / `std:` dependencies in dependency-first order.
   - Every declaration is elaborated and independently re-checked by `klx-kernel`.
   - If verification fails, `klx-eval` aborts with diagnostic **`E0201`** (`proof module failed kernel verification`), including the exact `.kxp` file, line/column, and kernel/elaborator message.
4. **BuildPlan registration (`self.plan.native_proofs`)**:
   - On success, the `CheckedFile` is recorded in `self.plan.native_proofs` keyed by canonical path, so build reports, `--prove`, and downstream verification tools know the `.kxp` module was kernel-checked.
5. **Internal namespace population (`__mod_<id>`)**:
   - The `Session` is wrapped in `Rc<Session>` and shared across all callable bindings from that module.
   - A unique internal namespace (`__mod_0`, `__mod_1`, ...) is allocated.
   - Every declaration in `checked.declarations` is inspected in order:
     - Private declarations imported transitively inside `.kxp` (`session.is_private(&decl.name)`) are skipped.
     - Every public declaration gets a `Value::Tex` variable and a `FragmentIr` entry under `<mod_ns>.<decl.name>`.
     - Every computable definition (`session.is_definitional(&decl.name)`) also gets a `KxpBridgeFn { session, decl_name }` entry in `self.kxp_fns` under `<mod_ns>.<decl.name>`.

## Binding Modes in `.klx`

Once the `.kxp` module is cached under `mod_ns`, `Evaluator::bind_cached_module` exposes its symbols according to the `import` form used:

### 1. Selective Import (`import { a, b as c } from "./proofs.kxp";`)
- Looks up each requested name `<mod_ns>.<item.name>`.
- Verifies visibility (`check_visibility`, reporting `E0270` if private) and existence (`E0271` if missing).
- Copies `vars`, `plan.fragments` (updating `FragmentIr.name`), and `kxp_fns` (via `copy_symbol`) into the caller's scope under `item.alias` (or `item.name`).

### 2. Aliased Namespace Import (`import "./proofs.kxp" as proofs;`)
- Remaps every `<mod_ns>.<sym>` in `vars`, `plan.fragments`, and `kxp_fns` to `proofs.<sym>`.
- You can then reference `proofs.add_zero`, `\klxuse{proofs.add_zero}`, or call `proofs.add(2, 3)`.

### 3. Unqualified Import (`import "./proofs.kxp";`)
- Remaps every `<mod_ns>.<sym>` directly into the current namespace (`<sym>`), making all exported theorems and definitions immediately available without a prefix.
