# Implementation status

> Paths under `artifacts/` describe local development outputs. They are ignored
> by Git and are not included in release archives; regenerate them using the
> documented tools and your own reference inputs.

Updated 2026-12-16.

## T6 PC canonical compiler verification

The [T6 multiplayer harness](t6-game-oracle.md) invokes the statically linked
compiler in the pinned x86 game executable. All 318 accepted test inputs match
native compilation and both native/game recompilation after decompilation.
Three invalid inputs are rejected by both; the game's unsupported `hl` syntax
is recorded as a native extension. The game compiler also reproduces the exact
37,947-byte scoreboard target. All 1,170 shipping PC chunks still roundtrip
through hvk-tool. Other T6 platforms need separate game-linked verification.

## T7 canonical compiler verification

The local [T7 dedicated-server oracle](t7-game-oracle.md) independently verifies
newly authored source against the game's statically linked compiler. All 323
accepted inputs match byte for byte; all 323 canonical chunks also recompile
exactly after decompilation through both compilers. Three invalid inputs are
rejected by both. Public fingerprints cover 14 focused accepted inputs. This
does not establish complete compiler coverage or parity with other builds;
broader game-linked verification remains tracked in #22.

## T8 PC

The [shipping-game compiler oracle](t8-game-oracle.md) verifies all 332 accepted
authored inputs against the statically linked PC compiler. Canonical chunks
recompile exactly after decompilation through both compilers, with a recorded
three-entry display map. Four invalid inputs are rejected by both; three native
syntax extensions are reported separately. A separate require-256 boundary
probe aborts in the isolated oracle and remains an explicit failure.

The explicit `t8-pc` target implements BO4 PC x64 native compilation,
byte-verified decompilation and raw/checked editable assembly. All 4,793
supplied file occurrences (4,447 unique chunks) pass exact codec, assembly,
analysis and source roundtrips with the external T8 identifier dictionary.
Without the dictionary, 4,785 of 4,793 occurrences pass.
Each occurrence is checked, including duplicates and compiled `default.txt`.
PC and PS4 share the observed wire format; explicit selection preserves their
separate platform identities. See [T8 PC](t8-pc.md) for reproduction and limits.

## T8 PS4

The explicit `t8-ps4` profile adds format-14 XHash constants and native source
literal support. All 4,436 supplied file occurrences (4,087 unique chunks) pass
exact codec, raw/editable assembly and analysis checks. With the locally
generated external identifier preimages/aliases, **all 4,087 unique originals
pass exact native decompile-to-compile byte verification**. The self-contained
baseline without external names is 4,079/4,087. See [T8 PS4 status](t8-ps4.md)
for the corpus gate and configuration.

The optional [CPU/OpenCL hash-name tool](t8-hash-search.md) searches readable
names and constructs hash-equivalent native identifier aliases. The main CLI
accepts them through `decompile --hash-names`; the full exact-byte gate remains
mandatory. GPU execution is optional and separate from the portable main CLI.
The PC oracle verifies one build; canonical PS4 execution and broader measured
compiler code coverage remain outstanding.

## Native T6 compiler implemented

The compiler now covers the configured T6 PC Lua dialect: lexical analysis,
number/string literals, syntax trees, scopes/upvalues, functions and closures,
multiple returns/varargs, calls and methods, table construction, assignment,
branches, while/repeat/numeric-for/generic-for loops, break handling, numeric
constant folding, RK operands and the final T6/R1 opcode specialization pass.
Output is stripped format 13 with float32 numbers. Seven profiles select
32/64-bit size fields and little/big endian layouts independently of the host.

The native CLI compiles the supplied scoreboard source into all 37,947 original
bytes. The target SHA-256 remains:

~~~text
1B003BB3A4BA24EBC3CEBFD22B07931F283E7D6DF12B54DC2B72AA4A935438DA
~~~

Fresh output from the pinned C# T6 decompiler also compiles to that exact target
through the Rust compiler. No C/C# engine is linked or invoked at runtime.

## Verification

- All 105 sources accepted by the reference C compiler out of its 117 top-level
  test sources produce identical Rust output under the selected configuration.
  The 12 reference-rejected sources require different features or are invalid;
  they are not counted as native exact successes.
- 39 additional differential cases cover expression/control-flow edge cases,
  method hashes, table flushes and more than 255 constants.
- The 144 resulting private/local golden chunks also matched on Linux.
- Release-mode tests and the scoreboard CLI check passed with both the Windows
  static-CRT build and the statically linked Linux musl build.
- A separate enabled hi/hl integer-literal case matches the C compiler with -L.
- Reference-rejected files in the 37-file error directory are rejected by Rust.
- Scoreboard CLI source compilation, assembly roundtrip and binary roundtrip
  compare actual bytes, with fixture identity checked independently.
- Formatting and clippy checks pass on Windows; Windows and Linux tests pass.

Development-only [DLL coverage and stress testing](compiler-coverage.md) now
records basic-block/instruction coverage with IDA symbol mapping. The initial
309 generated sources all match the patched DLL, native Rust compiler and C
compiler byte for byte. All 309 now pass decompiler round trips, including the
65 failures discovered in the initial stress run. Recovered sources also match
the target bytes through fresh patched-DLL and C compilation. All 144 older
goldens now recover exactly as well. All 1,170 original
game chunks still round-trip exactly.
The stress inputs add 99 compiler instruction addresses beyond the golden/game
baseline in each DLL profile. These measurements cover tested configurations,
not a proof of complete compiler or decompiler coverage.

This is tested corpus coverage, not a proof that every possible source exactly
matches every original compiler version. The supplied 1,170-chunk PC corpus
has been independently reproduced through the pinned C compiler.

## Other commands

Native binary read/write and .hvka assembly/disassembly work.
Disassembly now includes function identities, instruction positions/raw words,
escaped strings and operand annotations. All 369 compiled chunks in the supplied
game dump pass byte-identical disassembly/assembly roundtrips; see assembly.md.
The native decompiler's normalized instruction, control-flow and register
def/use analysis is implemented. Across 369 chunks (4,836 functions, 471,034
instruction words), the native analysis matches the pinned C# oracle.
The native decompiler now emits Lua only after verifying an exact
native recompilation. It covers calls/methods, locals, varargs, expressions and
table constructors, nested closures/upvalues, recursive local functions, methods,
captured-local scopes and function-name hash constraints. Forward conditionals
and numeric/generic for loops, while/repeat loops, mixed Boolean conditions,
short-circuit values and comparison-result materialization are implemented.
Scoreboard now decompiles and recompiles into its exact 37,947 original bytes,
verified with both native and C compilers. Current native
game-source coverage is 1,170/1,170 in the supplied full PC dump, pinned by target
SHA-256 in `tests/fixtures/decompiler-corpus/full-pc-manifest.tsv`, distinct from
the earlier 369-chunk analysis parity. All 1,170 recovered sources also
recompile exactly with the pinned C compiler; the full private regression suite
passes on Windows and Linux. Additional source patterns outside this corpus can
still be rejected by recovery or its exact-bytecode gate.
See decompiler.md for the M4 port status and bytecode-roundtrip acceptance test.
The C# oracle is development-only.
Assembly supports symbolic R/K/U/P operands, automatic alignment via
`.padding auto`, and optional reference/register/jump/capture validation with
`assemble --check`. `disassemble --editable` emits the editable form. Raw output
continues to preserve explicit padding and physical operands. Quoted string
syntax and broader VM semantic validation remain follow-up improvements.

## Constraints and follow-up

The T6 PC x86/x64, Xbox 360, PS3, Wii U, PS4 and PS5 stripped profiles are supported; see
[PS5](ps5.md), [PC64](pc64.md), [Xbox 360](xbox360.md), [PS3](ps3.md), [Wii U](wiiu.md) and [PS4](ps4.md).
[T7 PC format 14](t7-pc.md) additionally supports native compilation and verified
source recovery across the supplied shipping corpus. Current totals and
verification instructions are maintained in that profile document.
[T7 PS4](t7-ps4.md) is also supported with an explicit platform profile.
Structures, other games, other console profiles
and non-stripped debug/profiling output are not implemented. Logical chunk identities currently require ASCII and an explicit
--chunk-path; the tool does not infer unique paths from hashes. Exactness
depends on using the correct original logical path.

Source/binary size is bounded to 64 MiB, token/model budgets to 1,000,000,
syntax/expression-tree depth to 128, local variables to 200, registers below
250 and source upvalues to 60 for T6 or 255 for T7/T8. Some resource limits intentionally reject exceptionally
deep sources sooner than the reference. Scope errors do not yet have full
source-span diagnostics. [Stack subprocess tests and coverage-guided fuzzing](fuzzing.md)
exercise depth boundaries and malformed inputs; recurring campaigns and a larger
real-game corpus remain valuable release-hardening work.

## Provenance

- hksc: afa5ace6b2d11891b094ca637ccc772b9ef4ea59, T6 release configuration,
  multi-platform targeting. The broken C decompiler is not used.
- CoDLuaDecompiler: 734d9d857a01b9bcf0999adac637958450e43f67; the dedicated
  Hks source files are exported from Git, bypassing local legacy modifications.
- tests/fixtures/scoreboard/manifest.json records target and source identities.
- Ignored .references/t6-oracle/results.json records the reference executable
  hash and original oracle roundtrip results.
- Native implementation is Rust; source attribution and license texts are in
  THIRD_PARTY_NOTICES and docs. Game fixtures remain private/ignored.
