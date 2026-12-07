# Private PC64 corpus identities

The manifest pins all 1,169 compiled `.lua` files from `PC64_MSSTORE`, with
fastfile-relative paths and SHA-256 hashes. No game assets are shipped.
Set `HVK_PC64_ROOT` to the dump root and `HVK_REQUIRE_PC64=1` to require fixtures.
Tests check explicit PC64 identity, binary and raw/editable assembly round trips,
and exact native decompile/recompile against every original byte.
