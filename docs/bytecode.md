# Stripped binary profiles

## Format 13 (T6)

The T6 profiles below are derived from pinned hksc ldump.c/lundump.c and dedicated C# HksChunk.cs.
PC uses little-endian multi-byte fields. Header:

~~~text
1B 4C 75 61 51 0D 01 04 04 04 04 00 00 00
~~~

Fields: signature, Lua version, format 13, endian flag, integer/size/word/number
widths, integral-number flag, compatibility bits and shared-state flag.
Xbox 360 (Xenon) uses the same layout with byte 6 set to `00`, and all
multi-byte scalar fields in big-endian order, including instruction words,
counts, lengths, hashes, float32 bits and UI64 values. Strings and padding
remain byte sequences. The codec detects and preserves `Chunk.target`;
unknown headers are rejected. PC and Xbox 360 use 32-bit size fields and float32.
PS4 (Orbis), PC64 (Microsoft Store) and PS5 use header `1B 4C 75 61 51 0D 01 04 08 04 04 00 00 00`.
They are little endian with 64-bit size_t fields. Instruction counts, constant string
lengths and lightuserdata values use size_t; integer fields, type-name lengths,
instruction words, float32 values and hashes stay 32-bit. All seven T6 profiles
align instruction data to 4 bytes. Other flags/layouts require separate support.

## Format 14 (T7 and T8)

T7 PC format 14 uses header `1b4c7561510e0104080404000000` with the same
mixed-width serialized fields as T6 PC64, and a different opcode table. See
[T7 PC](t7-pc.md) for evidence, current source/assembly support and remaining work.

[T8 PS4](t8-ps4.md) shares that header and adds `13: TXHASH` to the
serialized type table. Its tag-13 constant payload is an exact little-endian
u64. The reader uses the type entry to select the supported T8 profile; the
header alone cannot distinguish T7 from T8. Explicit generation mismatches
are rejected. With `--hash-names`, exact recovery passes 4,087 unique PS4 chunks and
4,793 PC occurrences. Without the dictionary, 4,079 of 4,087 PS4 chunks and 4,785 of 4,793 PC occurrences pass.

T8 PC (`t8-pc`) shares the verified little-endian, 64-bit T8 PS4 format and
TXHASH type table. The profiles remain distinct identities in the API and
assembly. Bytes alone cannot distinguish them: automatic decoding retains the
T8 PS4 default, while explicit decoding preserves PC selection. See
[T8 PC](t8-pc.md) for corpus provenance and verification.

## Shared layout

After the header: u32 type count, then ordered entries containing u32 ID,
u32 byte length and type-name bytes including trailing NUL. The main prototype
follows. Type entries are preserved rather than regenerated or sorted.

| Prototype field | Encoding |
| --- | --- |
| Upvalues | u32 |
| Parameters | u32 |
| Vararg flags | u8 |
| Max stack size | u32 |
| Instruction count | size_t: u32 PC/Xbox 360/PS3/Wii U, u64 T6 PS4/PC64/PS5 and all T7/T8 profiles |
| Alignment | Exact bytes to align absolute stream position to 4 |
| Code | Count * u32 |
| Constant count | u32 |
| Constants | Tagged payloads |
| Debug/hash marker | u32: 0 for no hash; 1 for following u32 hash |
| Child count | u32 |
| Children | Recursive prototypes |

Other debug layouts and trailing data are rejected. Exact alignment bytes are
preserved. The writer rejects stale alignment lengths after structural edits.

Constant tags: 0 nil; 1 boolean plus raw u8; 2 lightuserdata plus size_t;
3 float32 bits plus u32; 4 string plus size_t length and exact NUL-terminated
bytes (zero length means null); 11 UI64 plus u64, and 13 XHash plus little-endian u64 (T8 only).
Duplicates, signed zero, NaN payloads and arbitrary string bytes survive.

Instruction bits: opcode 25..31; A 0..7; C 8..16; physical B 17..24;
Bx 8..24; sBx = Bx - 65535. BK's extra B flag is preserved through its
explicit opcode variant. Variants are never normalized during serialization.

`bytecode::opcode` defines physical opcode constants and mnemonic names from
one explicit numeric table. Its BK and call classifications are shared by
the assembler, annotations and semantic decoder. The decoder keeps its semantic
operation IDs separate from the physical variants. `Target` supplies canonical
names for CLI choices and assembly directives; `Target::is_big_endian()` supplies
the codec's scalar byte order. These metadata helpers do not change instruction
bits, target identities or wire profiles.

Limits include 64 MiB binary input/output, nesting below 128, and a shared
1,000,000-item budget for type entries, words, constants and child nodes.
Counts are checked against remaining bytes and signed-32-bit bounds.
These are structural checks, not a complete instruction semantic verifier.

PS3 and Wii U use the same big-endian format 13 header and field widths as Xbox 360.
The binary header cannot distinguish these three platform identities. `read`
continues labeling this shared profile Xbox 360; `read_for_target(bytes,
Target::Ps3)` or `read_for_target(bytes, Target::WiiU)` validates the matching
header and retains the caller's platform identity.
CLI binary input uses the explicit `--target`; assembly retains its `.hvk` target.

PC64, PS4 and PS5 also share their header and mixed 32/64-bit field layout. `read`
retains its PS4 label for that shared wire format. Use
`read_for_target(bytes, Target::Pc64)` to validate and retain PC x64 identity.
`read_for_target(bytes, Target::Ps5)` retains PS5 identity.
PC x86 remains `Target::Pc`, with a distinct 32-bit size-field header.

T7 PS4 shares the T7 PC format-14 header and layout. Automatic decoding labels
this shared header T7 PC; use `read_for_target` or `--target t7-ps4` to retain
the PS4 identity. After `read`, call `chunk.matching_targets("ui/example.lua")`
to check the main hash for each compatible profile. A stride-two match can
identify `t7-ps4-hash2`. Standard T7 PC and PS4 remain indistinguishable.
See [T7 PS4 verification](t7-ps4.md).
