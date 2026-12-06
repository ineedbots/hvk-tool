# Experimental .hvka v1

Deterministic UTF-8 with LF, one directive/instruction per line. Comments begin
with #. The format is lossless for the supported stripped profile but remains
experimental.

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
.padding takes hex bytes or - for empty. .code contains opcode mnemonics.
ABC operands are physical A/B/C: B is 0..255, C is 0..511, with BK in the
explicit mnemonic. ABx operands are A/Bx. AsBx operands are A and signed
decimal offset or @label, relative to the following instruction. Labels are
unique within a prototype. .word U32 preserves opaque/payload encodings.

Constants remain ordered: nil; boolean BYTE; light U32; number U32_BITS;
string HEX_BYTES; null-string; ui64 U64. Hex string bytes include the
terminating NUL. Numbers accept unsigned decimal or 0x hex; float comments
are informational only. Strings currently use hex rather than quoted escapes.

.hash takes none or U32 and is never recomputed by assembly. .children
introduces nested .prototype sections; .end closes the current function.
Counts are inferred. No sidecar or original bytecode is needed.

Validation covers grammar, labels, bit ranges and serialized layout.
Opcode-specific register/constant/prototype checks, payload recognition and
automatic alignment for edited layouts remain follow-up work. Structural
edits must currently supply the correct explicit .padding.

Input is bounded to 64 MiB and 1,000,000 lines; lines accept at most eight
tokens before comments. Binary model budgets are applied before output.
