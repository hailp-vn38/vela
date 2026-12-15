//! Invariant guards that need no database.

/// G3: the crate depends only on `llm-types`, `secrets`, `browser` and external crates.
#[test]
fn g3_manifest_does_not_depend_on_vela_server() {
    let manifest = include_str!("../../Cargo.toml");
    assert!(
        !manifest.contains("vela-server") && !manifest.contains("vela_server"),
        "llm-gateway must not depend on vela-server (G3)"
    );
}
