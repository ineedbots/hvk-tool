# T7 PC: format and opcode investigation

T7 shipping PC uses stripped format 14, little endian, x64 size/address fields:

```text
1b 4c 75 61 51 0e 01 04 08 04 04 00 00 00
```

The 2,318 supplied `ui/**/*.luac` and `ui_mp/**/*.luac` files all have this
header. Their prototype, type-table, constant, hash and alignment layout is
accepted by the existing mixed-width codec: instruction counts, constant-string
lengths and lightuserdata are u64; register metadata, constant/child counts,
type-name lengths and hashes are u32. Instructions and numbers remain 32 bits.
The format byte distinguishes T7 PC from T6 PC64/PS4/PS5. `read` detects T7 PC;
`read_for_target` rejects a T6 header when T7 PC is selected, and vice versa.

## Current support

`Target::T7Pc` and CLI `--target t7-pc` support binary read/write and lossless
raw disassembly/assembly. Assembly begins with `.hvk 1 t7-pc`, retains exact
constant bits and padding, and uses target-specific physical names and operand
layouts. T6 remains the default.

```text
hvk-tool --target t7-pc disassemble input.luac -o script.hvka
hvk-tool --target t7-pc assemble script.hvka -o restored.luac
```

T7 source compilation, source decompilation, semantic analysis, `--editable`
and `--check` explicitly return unsupported errors. The compiler must not emit
T6 opcode numbers behind a T7 header. Raw numeric operands preserve physical
bits; they do not establish valid register references or executable semantics.
T7 annotations currently report physical operands without applying T6 semantic
rules. Unknown instructions remain `.word` and round-trip unchanged.

## Opcode evidence

The local `CoDLuaDecompiler` table
`CoDLuaDecompiler.Decompiler/LuaFile/Structures/LuaOpCodeTable/Havok/HavokLuaOpCodeTableT7.cs`
provides initial names. Read-only IDA inspection of the supplied databases
confirms the following dispatch numbering; no database or binary was patched.

| Physical range | T7 meaning |
| --- | --- |
| 0–59 | Existing T6 opcode names |
| 60/61 (`0x3c/0x3d`) | SHIFT_LEFT / SHIFT_LEFT_BK |
| 62/63 (`0x3e/0x3f`) | SHIFT_RIGHT / SHIFT_RIGHT_BK |
| 64/65 (`0x40/0x41`) | BITWISE_AND / BITWISE_AND_BK |
| 66/67 (`0x42/0x43`) | BITWISE_OR / BITWISE_OR_BK |
| 68–84 | T6 CONCAT through DATA, shifted by eight |
| 85–95 | Structure slot/type operations from the reference table |
| 96 (`0x60`) | GETFIELD_MM |
| 97/98 | CHECKTYPE_D / GETSLOT_D; unsupported handler in the inspected shipping VM |
| 99 (`0x63`) | GETGLOBAL_MEM; shares the shipping GETGLOBAL handler |

The names of disabled structure operations do not imply execution support.
`MAX` is a sentinel, not an instruction. Proposed DELETE (`0x65`), DELETE_BK
(`0x66`) and UNK (`0x67`) lie outside the inspected dispatch range and retain
raw-word representation. They were not observed in the supplied collection.

IDA anchors (addresses are specific to the loaded databases):

* Shipping `BlackOps3_dump2023.exe`, image base `0x7ff615ab0000`:
  execute functions at `0x7ff618a2d000`, `0x7ff618a2feb0`,
  `0x7ff618a32eb0`; dispatch sites `0x7ff618a2d0fa`, `0x7ff618a30005`,
  `0x7ff618a32fac`. Each switch has 100 entries. In the first variant, cases
  6 and 99 both target `0x7ff618a2e59f`, while case 96 targets
  `0x7ff618a2d300`. Bitwise pairs 60/61, 62/63, 64/65 and 66/67 have shared
  handlers at `0x7ff618a2dd53`, `0x7ff618a2de33`, `0x7ff618a2df19`,
  `0x7ff618a2dfff`.
* Beta PS4 `cod_Debug.elf`: execute at `0x22ca6c0`, switch at `0x22caab3`,
  table at `0x22d8f64`, 100 entries. Cases 6/99 also share a handler
  (`0x22d1b52`). Symbols name the arithmetic helpers `OpcodeLShift`,
  `OpcodeRShift`, `OpcodeBitAnd`, `OpcodeBitOr`. Beta evidence informs the
  PC investigation; it does not add a supported T7 PS4 target.
* `HavokScript_Release.dll`, image base `0x180000000`: execute at
  `0x18007d000`, dispatch at `0x18007d2a5`, 92 entries. Case 91 is the
  separate GETGLOBAL_MEM handler (`0x18007f7bd`). This reference lacks the
  eight inserted T7 bitwise variants and cannot establish T7 compiler parity.

`DATA` words occur inside other instructions' inline data/capture sequences;
a physical-word histogram is not an executed-opcode coverage measurement.
The shipping VM's DATA entry routes to its unsupported handler when executed
directly, even though DATA words appear extensively in serialized chunks.

## Reproduce the checks

`tests/fixtures/t7-pc/manifest.tsv` pins SHA-256 and relative paths for all
2,318 originals. Game files stay outside Git. The corpus test requires every
pinned input and checks its hash before comparing full bytes for both binary
I/O and disassemble/assemble. It does not generate replacement expectations.

```powershell
$env:HVK_T7_PC_ROOT = 'E:/Shows/temp/temp/HydraX.3.8.2.0/exported_files/Black Ops III'
$env:HVK_REQUIRE_T7_PC = '1'
cargo test --release --locked --test t7_pc -- --show-output
```

Without a root the corpus test reports SKIP; setting `HVK_REQUIRE_T7_PC`
makes a missing root fail. Public tests cover an independently hand-authored
mixed-width binary, every truncated prefix, oversized counts, target mismatch,
all 128 physical opcode values, shifted jump/closure/data layouts, unknown
words, and CLI output preservation when unsupported operations are requested.

All 2,318 originals pass exact binary and raw assembly round-trips. This proves
preservation of the supplied files, not compiler parity or decompiler accuracy.
Local investigation and verification outputs are ignored under `artifacts/t7/`.

Validation on Windows x64 and static Linux x64 passed the full release suite
with all seven T6 private corpora, C goldens, stress cases and scoreboard
required, plus the required T7 collection (`windows-full.log`,
`linux-full.log`). ARM64 public T7/metadata checks passed under Cortex-A53
emulation; its private T7 corpus was explicitly skipped (`arm64.log`).
Formatting, workspace Clippy with warnings denied, and rustdoc with warnings
denied passed. Two AddressSanitizer campaigns using public seeds, including
the new synthetic T7 seed, completed 125,874 binary and 68,890 assembly
executions without failures (`fuzz-bytecode.log`, `fuzz-assembly.log`). These
campaigns exercise input handling and preservation, not T7 source semantics.

## Remaining implementation

1. Add a target-aware semantic instruction decoder. Keep physical opcode,
   normalized operation and original instruction bits distinct. Trace operand
   extraction and RK/BK flags in the shipping handlers, including R1 variants,
   closure captures, calls and inline DATA/cache sequences. Do not interpret
   shifted T7 bytes through the T6 decoder.
2. Extract the T7 lexer/parser's bitwise spellings, precedence and associativity
   from the beta symbols and shipping compiler. Verify signedness, conversion
   from float32, shift-count handling and constant folding from instructions;
   decompiler pseudocode alone can conceal casts. Add public boundary fixtures
   for register/constant combinations, negative/fractional operands, invalid
   shifts, folding and precedence. T6 grammar/output must remain unchanged.
3. Extend code generation and opcode specialization for T7. Check register
   allocation, constant order, R1 selection, inline caches, function hashes,
   literals and closure binding layouts against independent T7 output. Establish
   the original source identity and casing: the exported lowercase path does
   not currently reproduce main-function hashes using the T6 rule.
   The existing T6-oriented DLL is not a T7 oracle.
4. Extend operand validation, control-flow/use analysis, source recovery and
   source writing to the four bitwise operations. Enable editable assembly and
   checked assembly only once target-aware validation is in place. Preserve
   the requirement that recovered source recompiles to the complete original
   bytes before it is emitted.
5. Run native decompile/compile against every pinned T7 original with original
   logical `.lua` paths. Record unsupported shapes and exact mismatches. Add
   independent compiler cases for source behavior not exercised by this corpus;
   reciprocal compiler/decompiler agreement alone does not establish a
   canonical compiler. Continue all seven T6 platform regressions.
