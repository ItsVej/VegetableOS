# Release verification vectors

These files are exact signed bytes: exclude them from JSON formatting.
`good.json` is signed by the TEST ONLY key in fixtures/releases/keys.json. The test
private seed is 32 bytes of 0x01, deliberately public. `wrong-key` uses 32 bytes
of 0x02. Neither is a production credential. Valid signature files are lowercase hex
without newlines. `signature-newline` and `signature-uppercase` are refused
for signature encoding. `noncanonical` has a valid TEST signature over a
manifest with a trailing newline and is refused for noncanonical bytes. `bad-signature` flips the first signature byte. Unknown-key
and wrong-format manifests have valid TEST signatures but invalid schemas.
`bom` has a valid TEST signature over a manifest with a leading UTF-8 BOM and
is refused as an invalid release manifest.
`swapped.iso` has the same size as good.iso but a different SHA-256.
Rust and configurator UI tests consume these same files. Every invalid vector
must refuse before any output destination or personalisation write is offered.
