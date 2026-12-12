# BO4 PC corpus identities

`manifest.tsv` records SHA-256, fastfile-relative physical path and logical source
path for 4,793 original file occurrences / 4,447 unique chunks in six fastfiles.
The private root is `E:/Shows/temp/temp/cod_compiled_luas/t8/pc`.

Inputs include compiled `.lua` files and `core_bootstrap/default.txt`. Recovered
filenames were verified against both asset path and main debug hashes; the
original file bytes were preserved. No proprietary bytecode or recovered source
is included here.

See [T8 PC verification instructions](../../../docs/t8-pc.md). The strict corpus
gate checks every occurrence rather than deduplicating source roundtrips.
