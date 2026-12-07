# Public inline compiler references

`compiler-reference.tsv` pins 39 original inline Lua cases in
`tests/compiler_differential.rs`, in their source order, with source and complete
bytecode SHA-256 hashes. Generated using the independent C hksc reference at
`afa5ace6b2d11891b094ca637ccc772b9ef4ea59`, T6 release configuration, with:

```text
hksc -a -c -m32 --file-prefix-map=input.lua=test.lua -o reference.luac input.lua
```

Reference executable SHA-256:
`4dd059bc747e36b163f7ef9f053727c2145ca90fa75d458fb053b4807d6a08e9`.
The live differential test regenerated all 39 reference outputs before these
hashes were recorded. The pinned test runs without external tools or private
assets. Changing expected hashes requires a new independent reference check;
native compiler output alone must never refresh this manifest.
