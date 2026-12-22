# Native decompiler

Bytecode analysis, a source AST, a Lua writer, straight-line source recovery and
closure/upvalue reconstruction, conditionals and loop recovery are implemented.
By default, the CLI `decompile` command emits source only
after the native compiler reproduces every original byte. Unsupported constructs
or mismatches fail before writing output. No C# engine is invoked at runtime.

Use `--no-verify` to skip the final native recompilation and byte comparison:

```sh
hvk-tool decompile compiled.lua --chunk-path ui/example.lua --no-verify -o recovered.lua
```

This returns recovered source without a byte-parity guarantee. It does not relax
input serialization, logical-path hashes, instruction validation, resource limits
or source recovery rules; unsupported constructs still fail. The Rust equivalent
is `decompile_with_options` with `DecompileOptions { verify: false,
..Default::default() }`. Existing Rust entry points remain verified by default.
The C equivalent is the decompile-only `HVK_NO_VERIFY` flag, which can be combined
with `HVK_NO_HASH_MAP` and optional dictionaries.

[T7 PC](t7-pc.md) now supports target-aware semantic decoding and bounded
control-flow/register-use analysis, including bitwise RK/BK variants and inline
DATA payload validation. Native T7 recovery requires exact recompilation of every
supplied shipping input. See [T7 verification](t7-pc.md#verified-scope) for the
current corpus totals and reproduction instructions.

Recovery lives under `src/decompiler/recover/`: the parent module owns shared
state and entry points, with focused modules for blocks/conditionals, loops,
Boolean values, pending expressions/locals, tables, calls/closures and snapshots.
The instruction dispatcher applies shared scope/table preparation, delegates
operation recovery, then handles parallel assignment when appropriate.
Snapshots still clone recoverable state because speculation can rewrite existing
expressions and constraints; rollback preserves work already consumed. This
module split does not claim a reduction in snapshot allocation costs.

```powershell
hvk-tool decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
```

Choose the input profile from the [target matrix](../README.md). Shared
headers require explicit selection, including [T6 PS5](ps5.md), [T7 PS4](t7-ps4.md),
[T8 PC](t8-pc.md) and [T8 PS4](t8-ps4.md). With `--hash-names`, exact recovery passes 4,087 unique PS4 chunks and
4,793 PC occurrences. Without the dictionary, 4,079 of 4,087 PS4 chunks and 4,785 of 4,793 PC occurrences pass.

## Readable T8 hashes

On T8 PC and PS4, the decompiler uses a [small built-in list](../src/decompiler/t8-names.txt)
to display known TXHASH constants. For example, `Engine[0x440e824fe270e174xh]()`
becomes `Engine[@"GetModel"]()`. The `@` keeps the key hashed; quoting follows
the game-linked PC compiler's hash-value syntax. Hashed function and colon
identifiers keep their required `@name` spelling.
With mappings enabled, a zero TXHASH appears as `@""`. An ordinary empty
string stays `""`. Use `--no-hash-map` to display zero as `0x0000000000000000xh`. Plain string keys
and the disassembler's numeric constants are unchanged. The list includes
hash-equivalent Dvar spellings such as `Dvar[@"lobbyasyncmatchmaking"]:get()`.
A matching key does not establish that the Dvar exists on every platform
or in every build.

Use `--no-hash-map` to keep ordinary TXHASH constants numeric, including those
with built-in names. It conflicts with `--hash-map`. Both options require a T8 target; on T6 or T7 they return `hash maps require a T8 target`. Compilation accepts both
numeric and named hashes without any dictionary.

```powershell
hvk-tool --target t8-pc decompile compiled.lua --chunk-path ui/example.lua --no-hash-map -o raw.lua
hvk-tool --target t8-pc compile raw.lua --chunk-path ui/example.lua -o rebuilt.lua
```

Function identity recovery remains independent. Chunks that need
`--hash-names` can still use it together with `--no-hash-map`.

### Repository dictionary

The [T8 hash map](../data/t8-hash-map.csv) contains 18,238 hash-verified names
for PC and PS4, including Engine members, Dvars, localization keys and UI
assets. From the repository root, run the following command.

```powershell
hvk-tool --target t8-pc decompile compiled.lua --chunk-path ui/example.lua --hash-map data/t8-hash-map.csv -o recovered.lua
```

The full CSV is optional. You can copy it alongside the executable and pass
its path from any working directory. It contains names and hashes only.
Candidates came from registration names, community name lists, Lua identifiers
and phrases generated from localization text and nearby Lua expressions.
Some names and capitalization are inferred. A matching hash alone cannot
prove that a candidate was the original name.
The compiler verifies their hashes independently of their origin.

For additions, use one row per hash, sorted by 16-digit lowercase hexadecimal
key. Run `cargo test --test hash_maps` to validate the dictionary.

### Custom mappings

Extend the built-in list with `--hash-map`. This example shows the file format.

```text
440e824fe270e174,GetModel
0x1ff54369d6573b91,g_gametype
```

```powershell
hvk-tool --target t8-ps4 decompile compiled.lua --chunk-path ui/example.lua --hash-map display.csv --hash-names names.txt -o recovered.lua
```

Use headerless UTF-8 text with one hexadecimal key (1–16 digits, optional
`0x`) and one literal name per line. Only the first comma separates fields.
Whitespace, quotes, backslashes and subsequent commas belong to the name.
Blank lines are ignored. Use up to 1,000,000 lines and 64 MiB. Names must
contain 1–1,023 bytes without NUL. A malformed entry or a mismatch with
the compiler's XHash fails before output is written.

Identical entries are harmless. Conflicting spellings for one key, including
case variants of a built-in name, leave the raw `0x…xh` literal in place
regardless of file order. Unknown values also stay raw. Mapped hash values use escaped quoted hashes such as `t[@"GetModel"]` or
`t[@"menu-item"]`. Function and method name positions retain their required
identifier hash syntax.
A hash match proves byte equivalence. Original spelling and case may differ.

Both flags are optional. `--hash-names` supplies identifier candidates for
function debug-name recovery. `--hash-map` affects ordinary constants in
the writer after that recovery, so it cannot override a recovered function
identity. The complete source must still recompile byte-for-byte.

### Hashed require paths

T8 stores quoted module imports as ordinary strings such as
`require("x64:7c71b3cf9012e5dd")`. With a matching optional CSV entry, the
decompiler emits `require "lua/shared/luareadonlytables"` instead. The compiler's
quoted-require syntax replaces dots with slashes and hashes the path again;
parenthesized calls preserve literal strings. The writer uses the quoted form
only for one-argument calls whose final function or method token is `require`,
and only when that rewrite reproduces the exact stored string. Ordinary strings,
other calls, unknown paths and conflicting mappings retain their original bytes.
`--no-hash-map` keeps imports encoded, and compilation needs no dictionary.

The repository map includes 4,483 module paths recovered from T8 and T7
filenames and import references. These resolve all 18,245 encoded-string
occurrences in the cached PC/PS4 readable exports, covering all 4,483 distinct
values. The last five paths came from the T7 playtest
[`ui/main.lua`](https://github.com/KingslayerKyle/T7LuaRepo/blob/5f45af23887a1d850fba748c45a16ab746da3600/Dumps/PS4_Playtest_2017-02-23/ui/main.lua)
and [`ui/base.lua`](https://github.com/KingslayerKyle/T7LuaRepo/blob/5f45af23887a1d850fba748c45a16ab746da3600/Dumps/PS4_Playtest_2017-02-23/ui/base.lua)
imports, including development/profile branches and older Zod/DOA HUD imports. These
counts describe encoded strings found in exports, not runtime branch coverage.
All 9,229 cached T8 chunk occurrences passed exact mapped decompilation and
recompilation after this change.

To compare a new readable export against filenames, use
`python tools/resolve-t8-requires.py EXPORT_ROOT --output REPORT_DIR`.
Each export root contains fastfile directories followed by logical Lua paths.
Repeat positional roots for additional platforms; `--candidates paths.txt`
adds newline-separated logical paths. The report directory must be new.
The tool emits verified `mappings.csv`, unresolved hashes and counts, without
changing inputs. It scans encoded strings rather than parsing call sites;
the decompiler independently checks usage and complete byte parity.

Library callers can parse a map once with `decompiler::XHashNames::parse`
and reuse it with `decompiler::decompile_with_mappings`. Pass
`XHashNames::default()` for an empty display dictionary.

## Unsupported inputs and limits

NaN constants, null strings and unaligned UI64 values have no supported exact
literal. Recompile recovered `hi` and `hl` values with `--integer-literals`.
Unresolved function names, unsupported control flow and exhausted work budgets
fail before publication. T8 dictionaries accept up to 1,000,000 nonempty ASCII
identifiers of at most 1,023 bytes each in a file of at most 64 MiB.

The original logical chunk path remains required and must reproduce the main
function hash. A hash alone cannot uniquely recover the original path.

## Source reconstruction coverage

Pending register values are folded into expressions or promoted to local
declarations. Implemented cases include literals, globals, field/index reads and
stores, arithmetic/unary/concat expressions, calls/methods, tail calls, varargs,
fixed multiple-result local groups and table constructors with record/list
items. List batches, open trailing call items and constant pools beyond 255 are
covered by exact native roundtrip tests. The current recovery heuristics are
partial; successful output always passes the complete bytecode comparison.

Functions share stable local identities for captures of parameters, enclosing
locals and upvalues. Recovery handles nested/anonymous functions, recursive local
functions, global/field function declarations, methods, captured-variable writes
and captured-local scopes with register reuse. Function-name constraints are
solved together after reconstruction. Generated names are valid aliases chosen
to reproduce hashes; they are not claimed original local names. Fixed global
targets and method `self` names remain fixed. Name hashing respects the compiler's
511-byte truncation, and conflicting constraints or exhausted search fail explicitly.

- **Control flow** supports nested branches, comparisons and shared exits.
  Branches retain outer variable identities and separate local declarations.
- **Loops** include numeric and generic `for`, `while`, `repeat`, nested breaks,
  captured locals and threaded exits. Jump traversal and nesting are bounded.
- **Boolean recovery** preserves evaluation order, short-circuit operands and
  locals reused across branches. Failed speculation restores state and retains
  the work charge.
- **Writer guarantees** cover precedence, associativity, single-result
  parentheses, float32 literals and decimal escapes for non-ASCII bytes.

Tests cover 33 core source-recovery cases plus nested/recursive closure, scope,
method and long-name cases under both chunk-path parities; all 256 byte values; 5,000
deterministic float32 patterns plus boundary values, expression grouping and
structured AST emission. Source recovery and writer work/output/depth are
bounded. The CLI test confirms failed exact verification cannot replace an
existing output even with `--force`.

T6 PC game-source coverage is **1,170 of 1,170 chunks** in the supplied full PC
dump. Their original bytes are pinned by SHA-256 in
`tests/fixtures/decompiler-corpus/full-pc-manifest.tsv`; game bytes stay outside Git.
The earlier 369-chunk zombie-mode corpus remains pinned separately in
`tests/fixtures/decompiler-corpus/manifest.tsv`. All 1,170 recovered sources also
reproduce their original targets when compiled
with the C reference compiler, independently of native recompilation.
All 1,170 supplied original chunks pass native source recovery. This is corpus
coverage, not a claim that every possible T6 PC program can be recovered.
Unsupported constructs and exact-verification failures still return errors.
The private 37,947-byte scoreboard target also passes native decompile/compile
and independent C compilation, with SHA-256
`1B003BB3A4BA24EBC3CEBFD22B07931F283E7D6DF12B54DC2B72AA4A935438DA`.
This source coverage is separate from the complete analysis parity below.

Measure coverage without invoking any external compiler or decompiler:

```powershell
cargo run --release --locked --example decompiler_corpus -- `
  C:/path/to/zone_raw `
  artifacts/native-decompiler-corpus.tsv
```

Require the 369 pinned game-source roundtrips in the regression test:

```powershell
$env:HVK_DECOMPILER_GAME_ROOT = 'C:/path/to/zone_raw'
cargo test --release --locked --test decompiler_closures -- --nocapture
```

Require the full PC dump instead (or set both variables to check both corpora):

```powershell
$env:HVK_DECOMPILER_FULL_PC_ROOT = 'C:/path/to/t6-pc-dump'
cargo test --release --locked --test decompiler_closures -- --nocapture
```

The expanded corpus exposed conditional jumps mistaken for else escapes,
constant-false statement branches, threaded `else break` exits, disjunctions in
repeat conditions, existing-local short-circuit assignments and pending locals
read by later Boolean operands. Generated regression cases cover these patterns.
The corpus runner independently recompiles recovered source and compares serialized
output directly with the original file bytes.

## Instruction and register analysis

`decompiler::analyze` creates a separate normalized view of a checked chunk.
It retains raw words/opcodes while folding RK-B, R1 and call/table variants
for analysis. The serialized bytecode model is never normalized or modified.

The analysis includes:

- Register reads/writes, open call/vararg result bases and closure captures.
- Execution successors/predecessors that skip DATA payloads.
- Basic blocks and reachability, including preserved unreachable code.
- Definition use counts over the control-flow graph, with TESTSET edge-specific
  writes, open-result register kills, recursive self captures and loops.

This ports `HksOp.cs` and `DefUse.cs` from the pinned MIT-licensed C# reference
`734d9d857a01b9bcf0999adac637958450e43f67`. Basic blocks and analysis work limits
are additional native infrastructure. Work across a chunk is capped at
32,000,000 analysis steps/register entries; bytecode limits are checked first.
Use counts include unreachable definitions, matching the reference. The open
result base is the reference's instruction-order tracker, not a general-purpose
data-flow solution for arbitrary handcrafted bytecode. Undocumented intrinsic
semantics have not been established by this game corpus.

## Verification

See the [verification log](verification-log.md) for dated results and the
[test environment](testing.md) for private fixtures and C golden files.

The oracle is exported from Git rather than the potentially modified working
tree. Development tools write only ignored reference sources and snapshots;
they do not modify the game dump or ship in the native executable.

```powershell
./tools/export-decompiler-analysis.ps1 `
  -DumpRoot C:/path/to/zone_raw
$env:HVK_DUMP_ROOT = 'C:/path/to/zone_raw'
$env:HVK_DECOMPILER_ORACLE = (Resolve-Path artifacts/decompiler-oracle).Path
cargo test --release --locked --test decompiler_analysis -- --nocapture
```

With only `HVK_DUMP_ROOT`, the test analyzes every compiled `.lua` file without
comparing a C# trace. Without external inputs, independent generated tests still
run. `HVK_REQUIRE_SCOREBOARD=1` requires the scoreboard analysis fixture.
