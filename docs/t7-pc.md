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

## Expanded fastfile corpus

The larger fastfile-organized export contains 8,149 compiled occurrences across
18 fastfiles: 3,788 distinct chunks, including all 2,318 earlier inputs unchanged
and 1,470 additional chunks. Each logical path has one distinct byte sequence.
All headers match format 14 above. On this expanded corpus, all 3,788 pass codec,
raw assembly, editable/checked assembly and analysis checks. Source recovery and
native recompilation match every original byte for all 3,788 chunks. All 43
failures from the initial expanded baseline have been resolved.

The separate [fastfile corpus manifest and instructions](../tests/fixtures/t7-pc-fastfiles/README.md)
preserve all occurrences and require exact recovery without a failure allowlist.
Set `HVK_T7_PC_FASTFILES_ROOT` and `HVK_REQUIRE_T7_PC_FASTFILES=1` and run
`cargo test --release --locked --test t7_fastfiles -- --show-output`.
The original 2,318-input manifest remains unchanged and its source tests now
also require 100% exact matches. The counts in the earlier milestone validation
below describe those historical runs.

## Current support

`Target::T7Pc` and CLI `--target t7-pc` support binary read/write and lossless
raw and editable/checked disassembly/assembly, native source compilation,
byte-verified source recovery and semantic control-flow/register-use analysis. Assembly begins with `.hvk 1 t7-pc`, retains exact
constant bits and padding, and uses target-specific physical names and operand
layouts. T6 remains the default.

```text
hvk-tool --target t7-pc disassemble input.luac -o script.hvka
hvk-tool --target t7-pc assemble script.hvka -o restored.luac
hvk-tool --target t7-pc disassemble input.luac --editable -o editable.hvka
hvk-tool --target t7-pc assemble editable.hvka --check -o checked.luac
hvk-tool --target t7-pc compile script.lua --chunk-path ui/example.lua -o compiled.luac
hvk-tool --target t7-pc decompile compiled.luac --chunk-path ui/example.lua -o recovered.lua
```

T7 source compilation includes `<<`, `>>`, `&` and `|`, target-specific function
hashes and physical opcode emission. Recovery recompiles and compares the
complete original bytes before returning Lua. All 3,788 distinct supplied
shipping chunks pass this check, including all 2,318 from the original corpus.
This establishes supplied-corpus parity, not exhaustive canonical compiler
equivalence. Unknown inputs can still fail explicitly before emitting source.
Raw assembly preserves physical bits even for unsupported or malformed code;
editable output and `--check` require supported operand references, register
spans, payload ownership and valid execution edges. Unknown instructions remain
`.word` in raw output and round-trip unchanged.

`Instruction::decode_for_target` retains the original word and physical opcode
while distinguishing the four new bitwise operations from T6 CONCAT/loop
opcodes at those numbers. Existing `decode` remains a T6 decoder. The semantic
view adds B's RK constant bit for `_BK` variants and leaves serialized words
untouched. `decompiler::analyze` now accepts T7 PC and reports original raw
positions, register reads/writes, control flow and use counts.

T7 field/table reads own exactly two inline DATA cache words. Closure capture
payloads contain one DATA word per child upvalue, with parent register/upvalue
references checked. SETLIST C=0 owns one extended-index DATA word. Unowned or
missing payloads, jumps and conditional edges into DATA, and disabled/unknown
opcodes fail checked validation. Raw assembly remains available for inspecting
such inputs. These checks do not establish complete VM execution safety or
correct source reconstruction.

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

The shipping handler at `0x7ff618a34146` extracts bitwise B and C as RK fields,
with B's ninth bit overlapping the opcode variant. Field-read completion at
`0x7ff618a33199` advances past two cache words. SETLIST at `0x7ff618a3602d`
reads the next word's 17-bit Bx when C is zero; closure capture decoding at
`0x7ff618a36355` reads one word per child upvalue, with A=1 selecting a parent
register and A=2 a parent upvalue. Checked validation accepts these canonical
serialized DATA forms; it does not model arbitrary mutated runtime cache data.

The numeric fast paths use signed 32-bit `CVTTSS2SI` conversions, 32-bit
`SHL`/arithmetic `SAR` or AND/OR, then conversion back to float32. The shift
count is consequently masked to five bits by the x64 instruction. Shipping
anchors are `0x7ff618a341b6`–`0x7ff618a341d1` (left) and
`0x7ff618a342ab`–`0x7ff618a342c6` (right); beta helper assembly at
`0x1e7b6e0`, `0x1e7b6b0`, `0x1e7b690`, `0x1e7b670` confirms the same
32-bit operations. The native T7 compiler now folds these operators with the
same signed 32-bit conversion, masked shifts and float32 result. Out-of-range/NaN conversions use
SSE integer-indefinite (`i32::MIN`), rather than Rust cast saturation. There is
no Lua runtime/interpreter in this tool.

All 2,318 main-function hashes match djb2 with seed 5381 over every byte of
`@<export-relative .lua path>(main chunk)`, using the exported lowercase paths.
T6's stride-two rule does not reproduce these hashes. The corpus test pins this
independently observed ASCII rule. The native compiler and recovery now select
the stride by target. Anonymous, named, dotted and method function hashes participate in complete shipping
byte comparisons. Recovery solves local aliases using all T7 name bytes while
retaining the shared work bound; it does not claim to recover original names.
Non-ASCII logical paths remain unsupported.

## Reproduce the checks

`tests/fixtures/t7-pc/manifest.tsv` pins SHA-256 and relative paths for all
2,318 originals. Game files stay outside Git. The corpus test requires every
pinned input and checks its hash before comparing full bytes for binary
I/O, raw assembly and editable/checked assembly, and runs semantic analysis.
The source suite separately recompiles successful recovery and compares the
whole original binary; all other results must match the pinned backlog.
It does not generate replacement expectations.

```powershell
$env:HVK_T7_PC_ROOT = 'E:/Shows/temp/temp/HydraX.3.8.2.0/exported_files/Black Ops III'
$env:HVK_REQUIRE_T7_PC = '1'
cargo test --release --locked --test t7_pc --test t7_analysis --test t7_source -- --show-output
```

Without a root the corpus test reports SKIP; setting `HVK_REQUIRE_T7_PC`
makes a missing root fail. The public/integration tests cover an independently
hand-authored mixed-width binary, every truncated prefix, oversized counts, target mismatch,
all 128 physical opcode values, shifted jump/closure/data layouts, unknown
words, all RK/BK combinations for each bitwise operation, register def/use,
closure captures, cache/extended-index ownership, malformed control-flow edges,
and CLI source/assembly roundtrips and output preservation on invalid source.
Public source tests additionally pin grammar binding powers, physical bitwise
words for register/constant operands, signed/fractional/out-of-range folding,
masked shifts, nested captures, name aliases and T6 rejection of T7 syntax.

All 2,318 originals pass semantic analysis and exact binary, raw assembly and
editable/checked assembly round-trips. This proves
assembly preservation of the supplied files. Source parity is separately
asserted for all 3,788 distinct supplied source reconstructions.
Local investigation and verification outputs are ignored under `artifacts/t7/`.

The earlier 2,308-match source milestone passed the full release suite on Windows x64 and static
Linux x64, with all seven T6 private corpora (6,892 inputs), 144 C goldens,
309 stress cases, scoreboard and the T7 collection required. Each run passed
33 test-suite summaries. T7 checks require all 2,318 assembly matches and
2,308 complete source matches plus the 10 pinned explicit errors
(`recovery-windows-full.log`, `recovery-linux-full.log`). The required T7 source
suite also passed in Windows debug mode (`recovery-windows-debug.log`).

ARM64 public analysis, source, metadata and assembly checks passed under
Cortex-A53 emulation; its private T7 corpora explicitly skipped
(`recovery-arm64.log`). Formatting, workspace all-targets Clippy and rustdoc
with warnings denied passed (`recovery-clippy.log`, `recovery-rustdoc.log`).
Three AddressSanitizer campaigns with public seeds completed 75,094 binary,
55,279 assembly and 18,279 source executions without failures
(`recovery-fuzz-bytecode.log`, `recovery-fuzz-assembly.log`,
`recovery-fuzz-source.log`). The source harness now exercises T6 PC and T7 PC;
seeds include bitwise syntax/folding, nested closures, 88 captures, spilled
method keys, constructor arguments and conditional local/evaluation-order
cases. These campaigns are input-handling checks, not exhaustive compiler
coverage. Public CI does not reproduce private corpus verification.

## Source compiler evidence

The beta PS4 compiler supplies named functions and a readable priority table:

- `Parser::resolveBinOperator` at `0xad4260` and lexer `getToken` at
  `0xacf2e0` identify `<<`, `>>`, `&`, `|` and their token IDs.
- `Parser::parseSubexpression` at `0xad4510` uses unary priority 8 and
  byte-pair binding powers from `Parser::c_opPriority` at `0x22fed60`.
- `CodeGenerator::constantFold` at `0xadd110`, specifically assembly at
  `0xadd2bd`–`0xadd328`, confirms CVTTSS2SI followed by SHL/SAR/AND/OR and
  conversion of a signed 32-bit result to float32.
- `CodeGenerator::emithArithmethics` at `0xadc930` confirms RK operand order
  and temporary freeing; `buildFunctionName` at `0xad9400` confirms name
  component separators and the 511-byte terminator limit.

| Operator | Left/right binding power | Associativity |
| --- | --- | --- |
| `or` | 1 / 1 | left |
| `and` | 2 / 2 | left |
| comparisons | 3 / 3 | left |
| `&`, `|` | 4 / 4 | left, same priority |
| `..` | 5 / 4 | right |
| `<<`, `>>` | 5 / 5 | left |
| `+`, `-` | 6 / 6 | left |
| `*`, `/`, `%` | 7 / 7 | left |
| unary | 8 | prefix |
| `^` | 10 / 9 | right |

The compiler keeps the existing allocator and specialization representation
internal and lowers shared and bitwise operations to physical T7 opcodes before
serialization. T6 lexer/parser behavior, hashes and physical output stay under
the existing platform regressions. T7 shift tokenization is target-specific.
No game executable, DLL or C/C# reference runs in the tool.

The beta/compiler and shipping/VM inspection informs implementation; the beta
PS4 build is not an executable canonical PC compiler oracle. New public cases
assert independently transcribed instruction words and numeric outcomes. The
3,788 full original-byte matches provide a distinct shipping corpus gate.
Reciprocal tests on native-generated inputs alone do not establish parity.

## Recovery improvements

Public reduced cases now reproduce the following shared T6/T7 recovery fixes:

- Short-circuit value bounds use the instruction owning trailing DATA cache or
  capture words, including that producer's writes and use counts.
- Reused tested values retain local identities; single-use intermediate tests
  can still share their result register. Materialized comparisons tested later
  remain local values instead of losing their LOADBOOL/TEST instructions.
- A tested local overwritten by both conditional arms retains its identity
  when it is read after their join.
- Condition scanning distinguishes constructor stores in call arguments from
  statements. Pending prefix computations prevent combining atoms when that
  would move an earlier computation across a short-circuit edge.
- A spilled method-name LOADK preceding SELF is a scratch value, rather than
  evidence that the preceding call's SELF pair needs local declarations.

The shipping collection contains closures with up to 88 upvalues. T7 source
compilation now accepts the existing codec's supported bound of 255; T6 retains
its source limit of 60. Public cases exercise 88 captures, accumulation from
multiple lexical levels and the tool's 255/256 boundary. This boundary is a
supported tool limit, not a claim that the canonical T7 compiler limit was
measured. Read-only beta `FunctionGenerationState::resolveUpvalue` at
`0xadddf0` also lacks the inherited T6 60-upvalue check.

T7 name recovery now enumerates three suffix bytes and solves the remaining
five/six base-33 digits with bounded pruning and modular inversion. Candidate
names must still satisfy every original hash constraint. The shared work limit
remains unchanged. A public regression solves 100 locals with two constraints
each within one million work units; T6 keeps its existing search algorithm.

These changes raise the complete source corpus result from 2,286 to 2,308
matches. All 22 newly supported inputs remain pinned by their original hashes.
The subsequent complete-corpus recovery work below resolves the ten failures
left at that milestone and all 33 newly exposed fastfile cases.

## Complete supplied-corpus source recovery

All 43 failures from the expanded baseline are resolved. The recovery changes
preserve Boolean-valued versus operand-preserving jump edges; nested defaults
and call arguments; single-use and reassigned local identities; discarded
initializer values; equality/arithmetic evaluation order; table-swap locals;
implicit scope ends; compound loop breaks with else bodies; and constant
interning order across short-circuit expressions and field assignments.

Public reduced source cases cover these shapes for both T6 PC and T7 PC.
Original expected bytes and manifest hashes are unchanged. Both private corpus
tests now require exact source recovery for every input; the two failure
allowlists were deleted. Recovery still performs the full native compile and
byte comparison before returning any source. No fallback or bytecode cache was
added, and the existing work, depth and input-size limits remain in effect.

The complete release suites passed on Windows x64 and static Linux x64, each
with 34 successful test-suite summaries and zero failures. All seven T6 private
corpora (6,892 chunks), 144 C goldens, 309 stress cases and scoreboard were
required. Both T7 roots were required: all 8,149 occurrence hashes and 3,788
exact structural/source roundtrips, plus the original 2,318-input subset.
Logs are `all-exact-windows-full.log` and `all-exact-linux-full.log` under the
ignored `artifacts/t7/` directory.

ARM64 public checks passed under Cortex-A53 emulation, including a final rerun
of source recovery and manifest checks (`all-exact-arm64.log`,
`all-exact-final-arm64-source.log`); private corpora explicitly skip there.
Workspace all-targets Clippy and rustdoc with warnings denied, formatting and
diff checks passed (`all-exact-clippy.log`, `all-exact-rustdoc.log`).
AddressSanitizer campaigns with public seeds completed 62,258 bytecode, 41,030
assembly and 12,894 source executions without failures
(`all-exact-final-fuzz-*.log`). A final source campaign after the repeat/break
guard fix completed another 6,170 executions without failures
(`all-exact-guard-fuzz-source.log`). These checks supplement the corpus proof;
they do not establish exhaustive canonical compiler coverage.

## Remaining implementation

1. Validate canonical T7 compiler behavior beyond the supplied shipping corpus,
   including arithmetic folding boundaries, literals, long names, capture limits
   and optimizer choices. The T6-oriented DLL does not establish T7 compiler parity.
2. Extend only from evidence for unsupported structures/intrinsics, debug data,
   runtime-patched cache forms or additional platforms. Raw preservation already
   handles unnamed instructions; semantic support must remain explicit.
