# .hvka v1

Deterministic UTF-8 with LF, one directive/instruction per line. Comments begin
with #. The format preserves all bytes of supported stripped profiles within
the text resource limits documented below.

## Editing workflow

```powershell
hvk-tool disassemble compiled.lua --editable -o script.hvka
# Edit instructions/constants in script.hvka.
hvk-tool assemble script.hvka --check -o edited.lua
```

`--editable` emits symbolic operands and `.padding auto` throughout the function
tree. `--check` validates known references, register spans, jump targets and
closure captures before writing output. Diagnostics identify the function and
instruction position. These checks do not prove full VM execution safety or
validate the semantics of undocumented intrinsic instructions.

Symbolic operands are zero-based indices: `R0` is a register, `K0` a constant,
`U0` an upvalue, and `P0` a child prototype in the current function. Examples:

```text
LOADK R0 K0
ADD R1 K1 R0
GETUPVAL R2 U0 0
CLOSURE R3 P0
```

Symbols are accepted only where the opcode supports that operand kind, and their
references are always bounds checked, even without `--check`. For RK operands,
`K` automatically sets the constant bit in C or selects the B-constant opcode
variant. `R` in B selects the register variant. RK indices are limited to 255;
load larger constant indices into a register with LOADK first. Literal counts,
flags and payload fields remain numeric. Numeric operands retain their original
physical-field interpretation and never change the selected opcode variant.

`.padding auto` calculates absolute four-byte code alignment when serializing,
including changes caused by parent constants, type names and preceding siblings.
It fills padding with underscore bytes, matching the configured compiler.
Explicit `.padding HEX` or `.padding -` preserves exact original padding and
continues to reject incorrect lengths. Default disassembly retains explicit
padding; editable output intentionally normalizes nonstandard padding bytes.

## Lossless representation

Disassembly includes comments with stable function paths (`main`, `main.0`,
`main.0.1`), zero-based instruction positions, raw hexadecimal words, decoded
register/constant references and escaped string previews. Calls annotate fixed
or open argument/result counts. DATA words remain explicit, with capture hints;
unknown opcodes remain `.word`. Comments do not change the assembly grammar or
serialized output. Missing references are annotated rather than silently fixed.
String previews are capped at 120 bytes; their full hex data remains authoritative.

```powershell
hvk-tool disassemble scoreboard_target.luac -o scoreboard.hvka
hvk-tool assemble scoreboard.hvka -o scoreboard_rebuilt.luac
```

The input extension is unrestricted: game-dump compiled files ending in `.lua`
work too. Output replacement requires `--force`. The disassembler cannot recover
original source names or paths from serialized hashes.

All 369 compiled scripts in the supplied zombie-mode dump passed byte-identical
disassembly/assembly roundtrips. Repeat the external corpus check with:

```powershell
$env:HVK_DUMP_ROOT = 'C:/path/to/zone_raw'
cargo test --release --locked --test disassembler -- --nocapture
```

~~~text
.hvk 1 t6-pc
.type 4 535452494e4700
.prototype 0 0 2 2
.padding 5f5f
.code
entry: LOADK 0 0
RETURN 0 2 0
.constants
number 0x3f800000
.hash 0x12345678
.children
.end
~~~

.type preserves ordered ID/name entries, including name NULs. The example's
two padding bytes reflect its absolute code position with that type entry.
Without type entries this prototype requires one padding byte.

.prototype takes upvalues, parameters, vararg byte and max stack.
.padding takes hex bytes, - for empty, or auto. .code contains opcode mnemonics.
ABC operands are physical A/B/C: B is 0..255, C is 0..511, with BK in the
explicit mnemonic. ABx operands are A/Bx. AsBx operands are A and signed
decimal offset or @label, relative to the following instruction. Labels are
unique within a prototype. .word U32 preserves opaque/payload encodings.

Constants remain ordered: nil; boolean BYTE; light U64; number U32_BITS;
string HEX_BYTES; null-string; ui64 U64; and, for T8, xhash U64. Hex string bytes include the
terminating NUL. Numbers accept unsigned decimal or 0x hex; float comments
are informational only. Strings currently use hex rather than quoted escapes.

.hash takes none or U32 and is never recomputed by assembly. .children
introduces nested .prototype sections; .end closes the current function.
Counts are inferred. No sidecar or original bytecode is needed.

Validation covers grammar, labels, bit ranges and serialized layout.
Optional `--check` adds opcode-specific register, constant, upvalue and child
prototype bounds, fixed register spans, string field/global names, jump bounds,
jumps into DATA, and closure capture DATA references. Raw assembly without this
flag retains opaque encodings. Changing instructions does not regenerate
function hashes or infer required DATA payloads; keep those consistent yourself.

Input is bounded to 64 MiB and 1,000,000 lines; lines accept at most eight
tokens before comments. Binary model budgets are applied before output.

## Platform profiles

The first directive is `.hvk 1 <target>`, matching any supported `--target` value.
Disassembly preserves the input profile. Assembly uses that profile for scalar
byte order; numeric instruction operands and hexadecimal constant bit patterns
have identical meanings across these platforms. Pass `--target t6-xbox360` to the
CLI for Xbox 360 operations, `--target t6-ps3` for PS3, `--target t6-wiiu` for
Wii U, `--target t6-ps4` for PS4, `--target t6-pc64` for PC x64, or `--target t6-ps5` for PS5.
Binary headers must match the selected wire format; PS3, Wii U and Xbox 360
share that format, as do PC64, PS4 and PS5. Assembly declarations must match the selected target
identity before output is published.

## Format stability and limits

`.hvk 1` is the versioned assembly grammar. Compatible additions retain version 1;
incompatible grammar changes require a new version. Annotation comments are
informational and may change. Both rendering and parsing enforce 64 MiB and
1,000,000 physical lines, including comments. A valid binary chunk whose text
would exceed these budgets is rejected by disassembly before publication.

`light` accepts unsigned 64-bit values for PC64, PS4 and PS5. The 32-bit profiles
reject values above `0xffffffff`. The CLI requires `--target` to match the
`.hvk` declaration, including for `assemble`; it defaults to `t6-pc`.

## T7 PC assembly

Use `--target t7-pc` and `.hvk 1 t7-pc` for format-14 PC chunks.
Physical opcode names and layouts use the T7 table, including the eight
bitwise variants and shifted CONCAT through DATA. Raw unknown words preserve
all bits. Numeric operands, constants, labels and explicit padding work as
for T6 raw assembly. T7 `--editable` and `--check` validate target-specific RK operands, register
spans, closure references, DATA ownership and execution edges. Disabled or
unknown opcodes remain available through raw assembly and fail checked mode.
See [T7 PC investigation and verification](t7-pc.md).

T7 PS4 uses `--target t7-ps4` and `.hvk 1 t7-ps4`, with the same T7
instruction and operand rules. The explicit profile is retained through assembly.

For T7 PS4 chunks with stride-two function hashing, use `--target t7-ps4-hash2`
and `.hvk 1 t7-ps4-hash2`; see [PS4 hash profiles](t7-ps4.md).

T8 PS4 uses `--target t8-ps4` and `.hvk 1 t8-ps4`. Its `xhash` constants
preserve every bit of the serialized 64-bit payload. Use decimal or `0x` hexadecimal for `xhash`.
With `--hash-names`, exact recovery passes 4,087 unique PS4 chunks and
4,793 PC occurrences. Without the dictionary, 4,079 of 4,087 PS4 chunks and 4,785 of 4,793 PC occurrences pass.

T8 PC assembly uses `.hvk 1 t8-pc` and the same `xhash` constant representation
as T8 PS4. Always pass `--target t8-pc` when assembling T8 PC files. The CLI defaults to `t6-pc` and rejects target mismatches.
