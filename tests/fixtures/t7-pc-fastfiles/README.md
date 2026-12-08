# Expanded T7 PC fastfile corpus

`manifest.tsv` pins all 8,149 compiled input occurrences across 18 fastfiles,
including their SHA-256 and logical source paths. There are 3,788 distinct
chunks and logical paths. Duplicate logical paths have identical bytes.
All 2,318 inputs in the earlier T7 corpus are present unchanged; 1,470 are new.
Every input has the stripped T7 PC format-14 header. Proprietary bytes are omitted.

Set `HVK_T7_PC_FASTFILES_ROOT` to the fastfile-organized export root and
`HVK_REQUIRE_T7_PC_FASTFILES=1` to require it. Run:

```text
cargo test --release --locked --test t7_fastfiles -- --show-output
```

The test checks every occurrence's original hash, then verifies each distinct
chunk's independently calculated main hash, binary codec, raw assembly,
editable/checked assembly and semantic analysis. It requires all 3,788 distinct
chunks to decompile and recompile to every original byte. There is no accepted
failure list or approximate-source path. All 43 failures from the initial
expanded-corpus baseline have been resolved; their original input hashes remain
unchanged in the manifest.

This establishes parity for this corpus, not exhaustive compiler coverage.

The public manifest integrity test runs without proprietary inputs and confirms
counts, duplicate consistency, logical path mapping and inclusion of the original
corpus. The private test explicitly skips unless its root is configured, and
fails if required without that root. The earlier corpus and tests remain intact.
