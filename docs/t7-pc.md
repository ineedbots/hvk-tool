# T7 PC support

`--target t7-pc` supports stripped shipping T7 PC HavokScript: x64, little
endian, float32 numbers and format 14. Binary I/O, raw and editable/checked
assembly, native compilation, semantic analysis and exact source recovery are
implemented. T6 remains the default. For the PS4 platform profile and its
separate verification corpus, see [T7 PS4](t7-ps4.md).

```text
1b 4c 75 61 51 0e 01 04 08 04 04 00 00 00
```

Instruction counts, constant-string lengths and lightuserdata are u64;
register metadata, constant/child counts, type lengths and hashes are u32.
Instructions and numbers are 32 bits, with absolute four-byte code alignment.
The format byte distinguishes T7 from T6's format 13; explicit target mismatches
are rejected.

## Verified scope

| Supplied shipping corpus | Expected result |
| --- | --- |
| Fastfile occurrences | 8,149 original SHA-256 hashes verified |
| Distinct chunks / logical paths | 3,788 exact codec, raw/editable/checked assembly, analysis and decompile/compile results |
| Fastfiles | 18 |
| Original subset | All 2,318 earlier originals included unchanged |

Recovered source is returned only after native compilation reproduces every
original byte. There is no failure allowlist, approximate-source output,
original-byte cache or C/C#/DLL fallback. This establishes parity for the
supplied corpus, not universal compiler equivalence. The local
[dedicated-server oracle](t7-game-oracle.md) independently compiles newly
authored source through one pinned T7 PC game build. Public tests include
fingerprints captured from that compiler; broader coverage remains in #22.

## CLI

```text
hvk-tool --target t7-pc compile script.lua --chunk-path ui/example.lua -o compiled.luac
hvk-tool --target t7-pc decompile compiled.luac --chunk-path ui/example.lua -o recovered.lua
hvk-tool --target t7-pc disassemble input.luac -o script.hvka
hvk-tool --target t7-pc assemble script.hvka -o restored.luac
hvk-tool --target t7-pc disassemble input.luac --editable -o editable.hvka
hvk-tool --target t7-pc assemble editable.hvka --check -o checked.luac
```

Logical source paths must be ASCII, without the leading `@`, and must exclude
the enclosing fastfile directory. The tool does not infer paths from hashes.

## Reproduce verification

Game bytes remain outside Git. The shared platform runner checks each original
hash before deduplicating identical bytes with identical logical identities.
It then requires exact serialization, raw/editable/checked assembly, semantic
analysis and an explicit source recompile comparison for every distinct chunk.
The test independently checks the observed main-function hash rule.

```powershell
$env:HVK_T7_PC_FASTFILES_ROOT = 'C:/path/to/t7-fastfiles'
$env:HVK_REQUIRE_T7_PC_FASTFILES = '1'
cargo test --release --locked --test t7_fastfiles -- --show-output
```

A missing optional root marks the test ignored; setting the require flag makes
it fail. `tests/fixtures/t7-pc-fastfiles/manifest.tsv` is the active corpus.
The original `tests/fixtures/t7-pc/manifest.tsv` is retained only for the public
subset/provenance assertion; no second export layout or redundant private
corpus run is needed.

Run the public checks with `cargo test --locked`. The T7-specific suites cover
independent physical words, format/truncation errors, precedence, folding,
closure limits, function hashes and CLI behavior. Shared T6/T7 recovery cases
live in `tests/decompiler_shared_recovery.rs` and use the same explicit
compile/decompile/recompile helper as platform corpus checks. Opcode encoding
and decoding have inverse-mapping tests; compiler IR and physical opcode IDs
are separate namespaces.

Private verification also reruns the existing T6 corpora, C goldens, stress
cases and scoreboard using the roots documented for those profiles. Private
corpus evidence is local and cannot be reproduced by public CI without the
original assets. PR fuzz jobs replay public seeds (`-runs=0`); exploratory,
time-bounded sanitizer campaigns are separate checks. Local ignored logs are
development evidence, not distributable test fixtures.

## Implementation boundaries

`Target::generation()` selects instruction, syntax and hash rules; platform
width and byte order remain independent. Named physical T7 constants live in
`bytecode::opcode::t7`. The compiler's private bitwise IR is lowered after
specialization, and never serialized directly. Semantic `Op` discriminants are
also not physical opcode values.

`Instruction::decode` remains a compatibility API explicitly restricted to T6.
A raw word cannot identify its generation: the same bits can mean T6 CONCAT or
T7 SHIFT_LEFT. Use `Instruction::decode_for_target` for target-aware decoding.

T7 field/table loads own two inline DATA cache words; closures own one DATA
capture per upvalue; SETLIST C=0 owns an extended-index DATA word. Checked
validation rejects missing/unowned payloads, invalid references, execution
edges into DATA and unsupported instructions. Raw assembly preserves unknown
physical words as `.word` without claiming execution semantics.

Structures/intrinsics, debug/profiling data, runtime-patched cache forms and
other T7 platforms remain unsupported. Existing input, work and depth limits
apply. T7 source accepts the codec's supported bound of 255 upvalues, while T6
retains 60; shipping inputs use up to 88. The canonical upper limit has not been
measured. Future numeric/literal boundaries and optimizer cases can be tested
as independent evidence becomes available.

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
Pinned original-byte matches provide a distinct shipping corpus gate.
Reciprocal tests on native-generated inputs alone do not establish parity.
