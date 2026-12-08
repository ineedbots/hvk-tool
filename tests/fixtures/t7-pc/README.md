# T7 PC compiled inputs

`manifest.tsv` records SHA-256 and export-relative paths for the 2,318 original
shipping T7 PC chunks under `ui` and `ui_mp`. Inputs have `.luac` extensions
and stripped format-14 headers. Proprietary input bytes are not included.

Set `HVK_T7_PC_ROOT` to the parent of `ui` and `ui_mp`; set
`HVK_REQUIRE_T7_PC=1` to require the corpus. Tests verify each original hash,
binary read/write, semantic analysis and lossless raw/editable/checked assembly. Source recovery and
compiler parity are not asserted. See [T7 PC status](../../../docs/t7-pc.md).
