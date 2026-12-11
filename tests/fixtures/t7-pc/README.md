# Original T7 PC subset provenance

`manifest.tsv` retains the original shipping export's SHA-256 hashes and
`ui` / `ui_mp` paths. Proprietary bytes are not included.

The public manifest test in `t7_fastfiles.rs` proves every entry is present,
unchanged, in the expanded fastfile manifest. All private verification now uses
that single [expanded corpus](../t7-pc-fastfiles/README.md); the original export
layout and its former environment variables are no longer required.

See [T7 status](../../../docs/t7-pc.md#verified-scope) for current totals.
