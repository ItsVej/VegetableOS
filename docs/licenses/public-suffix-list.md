# Public Suffix List

Vendored unchanged from the Tcl 9 cookiejar copy shipped with uv CPython 3.15.0, obtained locally without network access. Canonical upstream: https://publicsuffix.org/list/public_suffix_list.dat . Data is MPL-2.0 (file-level copyleft, compatible with Apache-2.0 combination); retain the notice in the data and distribute this file unchanged. No Rust dependency exception is needed in deny.toml. This snapshot may be stale; update it from canonical upstream during a connected maintenance task and rerun wildcard/exception tests.

SHA-256: `6d5a41890175e65826f2a3532369925067d840e324631eb8b8008dc5f9ffebad`.

Snapshot recorded 2026-11-04; upstream publication date/version are absent from this local Tcl copy. The SHA-256 above is the exact content version. MPL-2.0 applies to this data file only; it is embedded in veg-node and must accompany redistributions. See THIRD_PARTY_NOTICES.md.

IDN policy is deliberately strict: hosts are validated as ASCII and punycode is not decoded. Unicode PSL rules therefore cannot authorise additional host combinations. Use ASCII registrable domains for fleet setup; IDN support requires Unicode conversion before PSL lookup and matching tests.
