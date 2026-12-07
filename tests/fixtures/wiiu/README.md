# Private Wii U corpus identities

The manifest pins all 1,129 compiled `.lua` files supplied from `WIIU_SHIP`,
with fastfile-relative paths and SHA-256 hashes. No game assets are shipped.
Set `HVK_WIIU_ROOT` to the dump root and `HVK_REQUIRE_WIIU=1` to require fixtures.
Tests check identity, explicit Wii U decoding, binary and raw/editable assembly
round trips, and exact native decompile/recompile against original bytes.
