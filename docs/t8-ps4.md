# T8 PS4 implementation status

T8 PS4 is an **in-progress target**, selected with `--target t8-ps4`. Native
compilation, disassembly, assembly and byte-verified decompilation are available.
With the locally generated external preimage/alias dictionary, all **4,087
unique supplied chunks** pass exact decompile-to-compile verification. The
self-contained baseline without that dictionary is 4,079/4,087. The dictionary
is supplied explicitly; no game-specific lookup table is embedded in the tool.

## Verified format

The supplied chunks use header `1b4c7561510e0104080404000000`: format 14,
little endian, eight-byte size/address fields, four-byte instructions and
float32 numbers. Their serialized type table adds `13: TXHASH` after `TSTRUCT`.
Constant tag 13 carries an exact little-endian 64-bit payload, represented by
`Constant::XHash`. Its bits remain distinct from UI64 and numeric constants.

The header is shared with T7. Library decoding selects T8 PS4 when the format-14
type table includes `13: TXHASH\0`; the explicit reader rejects selection of T7
for that type table, or T8 for the T7 type table. This identifies the supported
T8 profile, not every possible future platform using the same type table.
T7 header-only ambiguity between PC and its PS4 profiles remains unchanged.

All supplied unique chunks parse using the existing T7 instruction-family
mapping and DATA ownership rules. Main-function hashes independently match
stride-one wrapping djb2 over `@<logical path>(main chunk)`. T8 has a distinct
`Generation::T8` identity; verified shared instruction-family behavior is reused.
This corpus evidence does not establish semantics for unobserved instructions
or parity with every source accepted by the game's compiler.

## Source and assembly

```text
hvk-tool --target t8-ps4 compile source.lua --chunk-path ui/example.lua -o compiled.lua
hvk-tool --target t8-ps4 decompile compiled.lua --chunk-path ui/example.lua -o recovered.lua
hvk-tool --target t8-ps4 disassemble compiled.lua --editable -o example.hvka
hvk-tool --target t8-ps4 assemble example.hvka --check -o restored.lua
```

Use the original logical path without its fastfile directory, with no leading
`@`. The input chunks have `.lua` extensions despite containing bytecode.

The tool-specific source literal `0x0123456789abcdefxh` preserves an exact
64-bit XHash value without a string dictionary or runtime call. It is accepted
only for T8 and does not require `--integer-literals`. Overflow and malformed
digits fail. This spelling is an hvk-tool extension; compatibility with the
original compiler's literal grammar has not been established. Ordinary quoted
strings remain strings; the compiler does not guess which strings to hash.

```lua
local key = 0x0123456789abcdefxh
return function(t) return t[key], t[0xfedcba9876543210xh] end
```

Assembly uses `.hvk 1 t8-ps4` and `xhash 0x0123456789abcdef` constants. Raw
assembly preserves bytes; editable checked assembly recalculates padding and
validates operands and payload ownership. Writing an XHash to an older target
fails. Decompilation retains the existing complete native recompilation check:
it emits source only if every output byte matches the original.

## Corpus verification and remaining work

The SHA-256 manifest in `tests/fixtures/t8-ps4/manifest.tsv` pins 4,436 original
file occurrences and 4,087 unique byte sequences in five nonempty fastfile
directories. The supplied `core_bootstrap` directory contains no `.lua` files.
Private game bytes are not committed. An independent format scanner confirmed
all headers, type tables, constant layouts, prototype boundaries and main hashes.

All 4,087 unique chunks pass exact codec, raw assembly, checked editable assembly
and analysis checks. The latest full source scan using the generated external
preimage/alias dictionary reports **4,087 exact matches and zero failures**.
Every original remains subject to byte-for-byte recompilation.

| Source recovery configuration | Exact unique chunks | Failures |
| --- | ---: | ---: |
| Self-contained baseline without external names | 4,079 | 8 |
| Generated external preimage/alias dictionary | 4,087 | 0 |

The source failure manifest records the eight baseline failures, not exclusions
from the completion test. All eight now pass when supplied with generated names.
The optional search tool recovered readable identifier preimages and constructed
six native identifier aliases for the last unresolved hashes. Original spelling
is not claimed for aliases. Each one preserves the stored XHash, the complete
function-name hash and every serialized byte after native recompilation.

Recovery fixes retain already evaluated operands before short-circuit branches,
resolve local table names before hashed field casing, and keep materialized
comparisons inside other condition operands. These also resolve the previously
exposed TESTSET and condition-graph failures; no approximate fallback is used.

Validation of the shared recovery changes passes the Windows workspace tests,
Clippy, formatting and documentation checks; all 6,892 original T6 corpus files
across seven profiles pass exact codec, assembly and source checks. The 309
canonical-compiler stress inputs also pass. Linux x64 musl passes the shared
source regressions, the stress suite, and all 4,087 T8 binary/assembly checks
with 4,436 SHA-256 occurrence checks. Full T7 private corpus inputs are currently
unavailable locally; public T7 recovery regressions pass.

```powershell
$env:HVK_T8_PS4_ROOT = 'E:/Shows/temp/temp/t8-ps4-lua'
$env:HVK_REQUIRE_T8_PS4 = '1'
# Complete binary/assembly corpus gate:
cargo test --release --locked --test t8_ps4 shipping_binary_roundtrips -- --show-output
# Strict full source gate, with the generated identifier dictionary:
$env:HVK_T8_HASH_NAMES = 'artifacts/t8/recovered-exact/hash-names.txt'
cargo test --release --locked --test t8_ps4 shipping_roundtrips -- --show-output
```

Without the private root, both corpus tests explicitly report SKIP. Setting the
require flag without the root is an error. Public tests cover independent
tag-13 fixture bytes, truncation, cross-generation rejection, literal validation,
constant/table/closure source recovery, all four CLI operations, manifest
identities and shared T6/T7/T8 source regressions.

The strict full source gate accepts optional `HVK_T8_HASH_NAMES` and checks all
4,436 original occurrence hashes and all 4,087 unique source roundtrips. Without
external names, it still exposes the documented baseline failures. No independent
canonical T8 compiler verification has been performed.

### Shipping PS4 compiler evidence

Read-only analysis of the supplied shipping `ebootbo4` established native
`@identifier` and `@"quoted text"` literals in the lexer at `0x1141870`.
The hash routine at `0xA52500` uses case-insensitive FNV-1a with a 63-bit mask,
a 1,023-byte limit and zero for empty input. Function-name construction at
`0x1127090` retains case-sensitive `.@name` and `:@name` components within
the 511-byte name limit. Recovery verifies candidate names against both the
stored XHash and function-name hash; bounded searches use this chunk's strings
and logical filename. Missing identifier preimages still cause an error.

Direct quoted calls such as `require 'ui.example'` receive the native path
rewrite: dots become slashes, then the string becomes `x64:<hex hash>`.
Parenthesized arguments and long strings retain their ordinary string values.
Public regression tests cover these rules. The raw `xh` spelling remains a
tool extension for hashes whose original text is unavailable. These are static
compiler findings, not independent execution of a canonical compiler.

An optional [CPU/OpenCL hash-name research tool](t8-hash-search.md) inventories
all hash constants and searches candidate identifiers. Verified candidates can
be supplied with `decompile --hash-names names.txt`; the function-name hash and
complete byte-for-byte recompilation checks remain mandatory. The generated
dictionary closes the full private corpus source-recovery gap.

### Earlier PS4 debug compiler evidence

Read-only IDA inspection of `cod_Debugbo4.elf.i64` identified an earlier
compiler that does **not** match the supplied chunks. Its bytecode writer at
`0xE73980` emits 13 type entries ending at `TSTRUCT`, with no `TXHASH` entry.
Its numeric-kind selector at `0xE75C00` recognizes the older `hi`/`hl`
extensions; numeric conversion is at `0xE76F10`. Function-name construction
at `0xE80550` concatenates string components with dot/colon separators and
uses a 511-byte terminator limit. These findings describe that debug build,
not proof of the shipping hashed-key naming or source-literal rules. The IDB
and executable were not patched or modified.
