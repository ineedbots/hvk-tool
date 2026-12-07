# Private PS3 corpus identities

The manifest pins all 1,033 compiled `.lua` files supplied from `PS3_SHIP`,
with fastfile-relative paths and SHA-256 hashes. No game assets are shipped.
Set `HVK_PS3_ROOT` to the dump root and `HVK_REQUIRE_PS3=1` to require fixtures.
Tests check identity, explicit PS3 decoding, binary and raw/editable assembly
round trips, and exact native decompile/recompile against original bytes.
