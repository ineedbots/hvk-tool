# T7 PC fastfile corpus

`manifest.tsv` pins SHA-256, fastfile-relative compiled path and logical source
path for every supplied occurrence. Duplicate logical paths have identical
bytes. The public manifest integrity test verifies duplicate consistency and
inclusion of the unchanged original T7 subset. Proprietary bytes are omitted.

See the [T7 status table](../../../docs/t7-pc.md#verified-scope) for corpus totals.

Set `HVK_T7_PC_FASTFILES_ROOT` to the fastfile-organized export root and
`HVK_REQUIRE_T7_PC_FASTFILES=1` to require it, then run:

```text
cargo test --release --locked --test t7_fastfiles -- --show-output
```

The shared platform verification helper checks every original file hash, then
requires exact codec, raw/editable/checked assembly, analysis and source
roundtrips for each distinct chunk. Logical identities exclude the enclosing
fastfile name and replace `.luac` with `.lua`. No failure allowlist is accepted.
A missing optional root reports SKIP on stderr; a required missing root fails.
These checks establish supplied-corpus parity, not exhaustive compiler coverage.
