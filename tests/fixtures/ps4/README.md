# Private PS4 corpus identities

`manifest.tsv` pins all 324 compiled `.lua` files supplied from
`E:/Shows/temp/temp/dump`, with fastfile-relative paths and SHA-256 hashes.
No game bytecode or recovered source is shipped here.
Set `HVK_PS4_ROOT` to the dump root and `HVK_REQUIRE_PS4=1` to require fixtures.
Tests check target identity, binary codec, raw/editable assembly and exact native
source recovery/recompilation against original bytes.
