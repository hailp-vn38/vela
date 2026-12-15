//! Invariant guards that need no database.

/// G3: the crate depends only on `llm-types`, `secrets`, `browser` and external crates. The two
/// crates it builds on must not reach back into `vela-server` either.
#[test]
fn g3_manifests_do_not_depend_on_vela_server() {
    let manifests = [
        ("llm-gateway", include_str!("../../Cargo.toml")),
        ("llm-types", include_str!("../../../llm-types/Cargo.toml")),
        ("secrets", include_str!("../../../secrets/Cargo.toml")),
    ];
    for (name, manifest) in manifests {
        assert!(
            !manifest.contains("vela-server") && !manifest.contains("vela_server"),
            "{name} must not depend on vela-server (G3)"
        );
    }
}
