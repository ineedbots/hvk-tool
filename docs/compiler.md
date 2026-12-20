# Native compilation

~~~text
hvk-tool compile scoreboard.lua --chunk-path ui_mp/t6/hud/scoreboard.lua -o scoreboard.luac
~~~

The logical path determines function hashes. It is independent of the disk path
and must match the original game's source identity for identical output.
Separators become forward slashes; case is preserved. The internal @ prefix is
added once. Current logical identities are ASCII. Existing output requires
--force; an input file cannot be its own output.

T6 PC is the default: stripped format 13, little endian, 32-bit integer/
address fields, float32 numbers. `--target t6-xbox360` selects the big-endian
Xbox 360 profile with the same field widths and float32 code generation.
`--target t6-ps3` and `--target t6-wiiu` select the shared big-endian 32-bit
wire format for PS3 and Wii U.
`--target t6-pc64` selects PC x64; `--target t6-ps4` selects PS4;
`--target t6-ps5` selects PS5. All three are
little endian with 64-bit size/address fields.
There is no host-size-dependent default.
T6 PC, T7 PC and T8 PC modulo folding round intermediate results to float32 before
subtraction, matching the [T6 multiplayer](t6-game-oracle.md) and
[T7 dedicated-server](t7-game-oracle.md) compilers and the
[T8 PC oracle](t8-game-oracle.md). Other T6 profiles and T8 PS4 retain their
previous behavior pending game-linked verification.
Optional --integer-literals enables the reference's hi/hl hexadecimal suffixes;
hi values must fit the selected target address width and hl values must have four low zero
bits. Ordinary numbers use binary64 parsing followed by float32 narrowing,
matching the reference's strtod assignment. Hex integer significands are rounded
to binary64 explicitly before narrowing, including large significands.
The pinned 32-bit T6 game compiler accepts enabled `hi` literals but lacks
`HKS_UI64API` and rejects `hl`; hvk-tool retains its existing `hl` extension.
The pinned T8 PC compiler has the same `hl` limitation. Its canonical hash-value
syntax is `@"name"`; hvk-tool also accepts bare `@name` values and numeric `xh`
literals as extensions. Hashed field/function identifiers use `table.@name`.

## Pipeline and reference mapping

| Rust module | Responsibility | C reference |
| --- | --- | --- |
| lexer.rs | Byte strings, tokens, comments, BOM and shebang handling | llex.c, hksclib.c |
| literal.rs | Numeric conversion and integer suffixes | lobject.c, llex.c |
| parser.rs | Ordered AST, grouping, precedence and method syntax | lparser.c |
| scope.rs | Shared lexical validation and optional binding/capture analysis | lparser.c |
| engine.rs | Expression descriptors, registers, jumps, closures and statements | lcode.c, lparser.c |
| optimize.rs | Specialize table/call opcodes and R1 variants | lcode.c |
| codegen.rs | Compile options and canonical type table | ldump.c |
| ../bytecode/codec.rs | Shared serialization and counting layout traversal | ldump.c |
| hash.rs | Signed-byte function hashing at stride two (T6, `t7-ps4-hash2`) or one (other T7/T8), plus T8 XHash | lstring.c, lfunc.c |

Compilation calls `scope::validate`, which checks the same lexical limits and
errors as `scope::analyze` without recording identifier copies, bindings,
name uses or captures. Full analysis remains available to library callers.

Compiler padding is initialized by the codec's counting writer. It follows the
same scalar, constant, type-table and nested-prototype paths as serialization,
without constructing a serialized byte buffer. This also checks codec size,
item and metadata limits before returning a compiler-created chunk. Ordinary
`bytecode::write` still preserves stored padding and rejects stale lengths.

The engine retains relocatable expressions until their destination is known.
Pending jumps are patched when the next instruction is emitted. Closure
captures propagate through intermediate functions and serialize as DATA words.
Constants retain first-use order; numeric zero equality follows the C compiler.
The final optimization pass retains control-flow leaders before selecting
previous-result R1 variants. Source grouping is preserved because parentheses
affect open calls and multiple returns.

Function names use the reference's 511-byte truncation and method colon
distinction. Anonymous names remain absent. Assembly, by contrast, preserves
serialized hashes rather than recomputing them.

## Validation

The [T6 LUI corpus comparison](t6-lui-corpus.md) reproduces all 369 available
fastfile/path pairs from the supplied game dump byte for byte. Its reusable
comparison runner reports missing targets separately from mismatches.

The scoreboard source -> Rust compiler -> binary test compares all original
bytes. Its hash is fixed in the fixture manifest. Reference differential tests
also compare parsed fields and then complete bytes, reporting the first nested
prototype/instruction/constant/hash mismatch.

Set HVK_HKSC to the pinned reference executable to run C comparisons. Generated
golden sources/binaries are ignored artifacts, not runtime dependencies.
Set HVK_GOLDEN_DIR to their directory to verify the same output on another host.

T7/T8 bitwise operators require a `t7-*` or `t8-*` target. T8 hash literals
require `t8-*`. See [T8 syntax](t8-ps4.md) for `@` literals and `require`.
Structures, debug/profiling bytecode and non-ASCII logical identities are unsupported.
See [status](status.md) for resource limits and measured coverage.

## Syntax and CLI limits

`hstructure` and `hmake` are reserved HavokScript keywords even though structure
extensions are unsupported. Use bracketed string keys for fields with these names.
Expression-tree depth, including left-associative binary chains, is capped at
128 nodes; this can reject flat chains accepted by the original compiler.

CLI success exits with 0, processing errors with 1, and invalid command arguments
with 2. Existing output requires `--force`; input/output path aliases are refused.
New outputs use atomic hard-link publication when available. On filesystems
without hard links, exclusive creation prevents overwriting but readers can see
the copy in progress. Failed copies are removed.

The float32 modulo-folding rule is also applied to T7 PS4 and PS4 Hash2 as a shared-generation assumption. Those console profiles have corpus roundtrip evidence, but no independent game compiler oracle.
