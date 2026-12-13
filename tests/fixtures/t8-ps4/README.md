# T8 PS4 corpus metadata

`manifest.tsv` contains SHA-256, fastfile-relative file path and original logical
source path for 4,436 compiled `.lua` occurrences (4,087 unique chunks) supplied
under the directory given by `HVK_T8_PS4_ROOT`. Five fastfile directories contain chunks;
the supplied `core_bootstrap` directory is empty. No proprietary bytes are stored.

`source-recovery-failures.tsv` pins the 8 unique chunks that fail the self-contained
source recovery scan, including their diagnostics. It does not exclude them
from the strict source corpus test. Without an external dictionary, exact source recovery succeeds
for 4,079 unique chunks; all 4,087 pass binary/assembly/analysis verification.

See [the target status](../../../docs/t8-ps4.md) for the two corpus test commands,
source literal syntax, format findings and outstanding work.

With the generated external identifier/preimage dictionary, all 4,087 unique
chunks pass exact source recovery. These eight entries document the baseline
limitation rather than failures in the dictionary-assisted completion test.
