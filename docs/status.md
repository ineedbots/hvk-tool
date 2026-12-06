# Implementation status

Started 2026-12-06. The project is in M0–M2, not a complete implementation.

## Working

- Cargo library/CLI, toolchain pin and dependency lockfile.
- Stripped T6 PC binary I/O preserving metadata, padding, raw constants,
  exact instruction variants, hashes and ordered child prototypes.
- T6 hashing with signed-byte arithmetic and logical source identity.
- Experimental disassembly/assembly with labels and raw operand fields.
- Output protection and explicit unsupported-command errors.
- Private scoreboard integrity/library/CLI exact roundtrips.
- Independent hand-authored binary/assembly, constant edge cases, nested
  alignment, label/operand validation and malformed input tests.
- Isolated pinned C# oracle and fresh-source/C-compiler roundtrip.

## Remaining

- M1: further malformed-input coverage and opcode-specific validation.
- M2: semantic operand validation, payload identification, symbolic
  register/constant/prototype notation, quoted bytes and automatic alignment.
- M3: complete native compiler; initial empty/literal-return compilation works.
- M4: native dedicated T6 decompiler port. Decompile currently fails explicitly.
- M5: corpus expansion, fuzzing, standalone release packaging.

Full Rust source roundtrip is not implemented. Exactness demonstrated includes
binary/assembly roundtrips and the limited compilation case described below.

M3 has started with a byte-oriented lexer module: Lua/T6 keywords, identifiers,
operators, numeral spellings, quoted strings and long strings/comments, including
newline normalization and decimal byte escapes. Numeric conversion, BOM/source
encoding handling, parser and code generation remain unfinished. This module
is not yet connected to the compile command. Two lexer tests pass; clippy passes.

Literal conversion now handles decimal binary64-to-binary32 rounding, basic
hexadecimal numbers, and explicitly enabled hi/hl integer suffixes. PC
lightuserdata width is checked independently of host size. Hex float syntax
and hexadecimal numbers longer than 13 significant digits remain unsupported.
Decimal constants 0.7, .5, 1e-2 and 0x151 were compared against a freshly
C-compiled chunk. Set HVK_LITERAL_REFERENCE to that chunk's path to run the
optional differential test. It expects exactly those four return constants.

The native parser now builds ordered syntax trees for Lua expressions, local
declarations, assignments, calls, functions/methods, tables, returns, branches,
loops and scoped blocks. Grouped expressions are retained for future
multiple-return semantics. The supplied scoreboard source parses successfully.
Precedence/associativity, selected malformed syntax and statement forms are
tested. Scope legality (including break/vararg context), complete prefix-expression
restrictions, source encoding support and code generation remain pending.
Parsing success is not evidence of native bytecode compilation.

Initial scope analysis now assigns stable local binding IDs, resolves global
versus local uses, and records closure captures through intermediate functions.
Local initializer visibility, recursive local functions, block shadowing,
repeat-condition visibility and function-local break/vararg contexts are tested.
The supplied scoreboard validates and produces 28 function-analysis records.
Analysis remains separate from the compile command. Register assignment,
hidden loop control locals, precise source spans and complete VM limit checks
must be incorporated during code generation; the initial 200-active-local
check counts explicit bindings only.

First native compiler slice: empty chunks and returns of numeric/string
literals, including grouped literals, now work through the compile CLI.
Register high-water tracking, constant interning and relative jump patching
are implemented. A return of 0.7, .5, 1e-2 and 0x151 matches the reference C
chunk byte for byte, including source hash and container. The optional
HVK_LITERAL_REFERENCE test checks this complete binary, using logical path
artifacts/literals/input.lua. Scoreboard native compilation is still unsupported.
Existing development release binaries predate this change; use cargo run/build.

Follow-up: the library now exposes bytecode::compare::first_difference, reporting
the first mismatched serialized field, nested function path, instruction word,
constant or hash. Ten Windows tests pass with the private fixture required;
clippy passes with warnings denied. This comparator supports upcoming
differential tests during the native compiler port.

## Provenance

- hksc commit afa5ace6b2d11891b094ca637ccc772b9ef4ea59, configured T6,
  multi-platform and release. Its C decompiler is not used.
- CoDLuaDecompiler commit 734d9d857a01b9bcf0999adac637958450e43f67.
  Dedicated Hks files exported directly from Git bypass local legacy edits.
- The scoreboard manifest records immutable fixture identities.
- The ignored .references/t6-oracle/results.json records oracle output and C
  executable hash. Checking the source revision alone does not establish the
  existing executable's build provenance; an isolated reference C rebuild and
  full compiler/toolchain manifest remain follow-up work.

Initial Windows checks: nine Rust tests passed, including both private tests;
clippy passed with warnings denied. Supplied source and fresh C# decompilation
both compiled exactly through the reference C compiler.

Linux Docker checks also passed all nine tests in release mode, including both
private scoreboard tests. The container used rust:1.100-slim, image digest
sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578.
This validates Linux behavior in that image, not compatibility with every
Linux distribution. Windows static CRT linkage is configured.

Development release binaries are available locally in artifacts/windows and
artifacts/linux. Both produced the target SHA-256 after assembly:
1B003BB3A4BA24EBC3CEBFD22B07931F283E7D6DF12B54DC2B72AA4A935438DA.
Their scoreboard assembly text also matched across platforms:
84A662CA872342B65F0C7F6ED6FE3D6689D3D1F03C78471D9C6D1DB246DD3DAD.
Windows dependency inspection showed system DLLs only, with no VC runtime DLL
dependency. These are development artifacts, not a complete v1 release.
