//! Exported fixture manifest consumed directly by the browser package's tests.
use sha2::{Digest, Sha256};
#[test]
fn browser_manifest_matches_rust_writer() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/browser-parity.json")).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for vector in vectors.as_array().unwrap() {
        let text = std::fs::read_to_string(root.join(vector["input"].as_str().unwrap())).unwrap();
        veg_common::install_config::fleet::MediaConfig::parse(&text).unwrap();
        let bytes = veg_common::media::fat::image(&text).unwrap();
        let expected =
            std::fs::read_to_string(root.join(vector["sha256"].as_str().unwrap())).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&*bytes)), expected.trim());
    }
}

#[test]
fn shared_schema_vectors() {
    use veg_common::install_config::fleet::MediaConfig;
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/schema-vectors.json")).unwrap();
    for vector in vectors.as_array().unwrap() {
        assert_eq!(
            MediaConfig::parse(vector["input"].as_str().unwrap()).is_ok(),
            vector["accept"].as_bool().unwrap(),
            "{}",
            vector["name"]
        );
    }
    MediaConfig::parse(include_str!("fixtures/form-generated.toml")).unwrap();
}
