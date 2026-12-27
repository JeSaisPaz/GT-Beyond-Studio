# Operations — the Op spine specification

Back to [[00 - Index]]. Design §4: "Every change to a project is a named operation with typed
arguments (`Op`), applied by `studio-core`. The window, the command line and the MCP server call the
same function." This note is the M0 contract; it grows as milestones add ops.

## Principles
1. **One apply path.** `studio_core::apply(project, op) -> Result<OpResult, Diagnostic>` is the only
   function that mutates a project. CLI, window, MCP all call it.
2. **Typed arguments.** Ops are serde-tagged JSON: `{"op":"set_car_data","car":"838","field":"price","value":12000}`.
   Unknown fields or wrong types are usage errors (exit 2), never silently ignored.
3. **Undo.** Every file-mutating op appends a reverse patch to `.studio/undo.jsonl` (one JSON line
   per op: seq, op, reverse action). `undo` pops the last entry and applies the reverse. `build/`
   outputs are regenerable and not journaled (Main's call).
4. **Atomic writes.** Mutations write a temp file in the same directory and rename; a crash never
   leaves a half-written `car.toml`.
5. **Trust boundary.** Project files are stranger-controlled input. A malformed file yields a
   diagnostic and leaves the file byte-identical; nothing is "repaired" silently.
6. **Output contract.** JSON on stdout always; exit 0 ok, 1 operation/check failure, 2 usage or
   internal — as `gtmod`. Diagnostics reuse `gtmod::json::Diagnostic` shapes.

## M0 ops
| Op | Args | Effect | Undo |
|---|---|---|---|
| `add_car` | `id` (u16 ≥ 838 for new cars; or an existing game car id for replacement), `name`, `brand` | creates `cars/<id>/car.toml` with `[car]` identity and `[data]` price/power/weight = 0, `defaulted = ["price","power","weight"]` (design §6.4 marking) | delete the created file |
| `set_car_data` | `car`, `field` ∈ {price, power, weight}, `value` (number) | sets `[data].<field>`, removes the field from `defaulted` | restore previous value and `defaulted` membership |
| `undo` | — | applies the last journal reverse patch | n/a (redo later, Main's call when needed) |

## M0 commands (apps/gtstudio)
| Command | Behaviour |
|---|---|
| `gtstudio new <dir> --id <id> [--name] [--author]` | `gtmod new` + Studio layout (T3) |
| `gtstudio check [--project DIR]` | delegates to `gtmod check` |
| `gtstudio build [--project DIR]` | delegates to `gtmod build` |
| `gtstudio test [--project DIR]` | stub: exit 2, "game-control wiring is M1" |
| `gtstudio publish [--project DIR]` | stub: exit 2, "publish is M4" |
| `gtstudio op '<json>' [--project DIR]` | applies one `Op` |
| `gtstudio undo [--project DIR]` | alias for `op '{"op":"undo"}'` |

`--project` defaults to the current directory. `--json` is accepted and ignored (output is always
JSON), matching `gtmod`.

## car.toml (M0 schema, canonical form written by `add_car`)
```toml
[car]
id = 838
name = "My Car"
brand = "My Brand"

[data]
price = 0
power = 0
weight = 0
defaulted = ["price", "power", "weight"]
```
Editing preserves the author's formatting and comments (toml_edit round-trip). Fields beyond this
schema (driving data, fit, colours — design §4.1) are added by M2 with their own ops; unknown
fields are preserved, never stripped.

## Journal format (.studio/undo.jsonl)
One JSON object per line: `{"seq":1,"op":"set_car_data","reverse":{"kind":"set_toml_value","file":"cars/838/car.toml","section":"data","key":"price","old":0,"old_defaulted":true}}`.
`undo` applies `reverse` and removes the line. The journal is Studio-internal state; people and git
can read it, a build never needs it (design §4.1: `studio.toml` holds nothing a build needs).
