# T7 PS4 corpus manifest

`manifest.tsv` records SHA-256, relative file path, and logical source path for
7,055 compiled `.lua` files from 12 supplied fastfiles. There are 4,039 unique
byte sequences across 3,597 logical paths; different fastfiles can contain
different versions of a source path. Original game bytes are not committed.

Set `HVK_T7_PS4_ROOT` to the directory containing the fastfile folders and
`HVK_REQUIRE_T7_PS4=1`, then run:

```text
cargo test --release --locked --test t7_ps4 -- --show-output
```

Every occurrence is hash-checked before identical byte sequences are deduplicated.
Each unique chunk must pass codec, raw and checked/editable assembly, analysis,
and exact decompile/recompile checks. The main-function hash is checked against
the logical path independently of the compiler hash helper.

`hash2.txt` pins the 470 distinct chunks with stride-two function hashes. The
remaining 6,585 occurrences (3,569 distinct chunks) use stride-one hashing. The
runner verifies each subset with its explicit target profile. The header and
opcode generation are shared; hashing is an independent platform/build rule.
