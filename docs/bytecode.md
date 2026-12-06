# T6 PC stripped binary profile

Derived from pinned hksc ldump.c/lundump.c and dedicated C# HksChunk.cs.
All multi-byte fields are little endian. Header:

~~~text
1B 4C 75 61 51 0D 01 04 04 04 04 00 00 00
~~~

Fields: signature, Lua version, format 13, endian flag, integer/size/word/number
widths, integral-number flag, compatibility bits and shared-state flag.
Only this stripped PC profile is accepted. Other flags/layouts need their own
support and tests.

After the header: u32 type count, then ordered entries containing u32 ID,
u32 byte length and type-name bytes including trailing NUL. The main prototype
follows. Type entries are preserved rather than regenerated or sorted.

| Prototype field | Encoding |
| --- | --- |
| Upvalues | u32 |
| Parameters | u32 |
| Vararg flags | u8 |
| Max stack size | u32 |
| Instruction count | u32 |
| Alignment | Exact bytes to align absolute stream position to 4 |
| Code | Count * u32 |
| Constant count | u32 |
| Constants | Tagged payloads |
| Debug/hash marker | u32: 0 for no hash; 1 for following u32 hash |
| Child count | u32 |
| Children | Recursive prototypes |

Other debug layouts and trailing data are rejected. Exact alignment bytes are
preserved. The writer rejects stale alignment lengths after structural edits.

Constant tags: 0 nil; 1 boolean plus raw u8; 2 lightuserdata plus u32;
3 float32 bits plus u32; 4 string plus u32 length and exact NUL-terminated
bytes (zero length means null); 11 UI64 plus u64.
Duplicates, signed zero, NaN payloads and arbitrary string bytes survive.

Instruction bits: opcode 25..31; A 0..7; C 8..16; physical B 17..24;
Bx 8..24; sBx = Bx - 65535. BK's extra B flag is preserved through its
explicit opcode variant. Variants are never normalized during serialization.

Limits include 64 MiB binary input/output, nesting below 128, and a shared
1,000,000-item budget for type entries, words, constants and child nodes.
Counts are checked against remaining bytes and signed-32-bit bounds.
These are structural checks, not a complete instruction semantic verifier.
