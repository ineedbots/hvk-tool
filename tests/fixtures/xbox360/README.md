# Private Xbox 360 corpus identities

`manifest.tsv` pins all 1,033 compiled `.lua` files supplied from
`XBOX_360_SHIP_2012_09_26`, including their fastfile-relative paths and SHA-256.
No game bytecode or recovered source is shipped here.
Set `HVK_XBOX360_ROOT` to the dump root; set `HVK_REQUIRE_XBOX360=1` to reject
missing fixtures. The suite checks identity, big-endian profile, codec and raw
assembly byte equality, and exact native decompile/recompile equality.
