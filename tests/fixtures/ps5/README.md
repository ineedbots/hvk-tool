# Private PS5 corpus identities

The manifest pins all 1,034 compiled `.lua` files from the supplied PS5 dump,
with fastfile-relative paths and SHA-256 hashes. No game assets are shipped.
Set `HVK_PS5_ROOT` to the dump root and `HVK_REQUIRE_PS5=1` to require fixtures.
Tests check explicit PS5 identity, binary and raw/editable assembly round trips,
and exact native decompile/recompile against every original byte.
