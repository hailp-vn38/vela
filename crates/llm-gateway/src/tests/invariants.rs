//! Invariant guards that need no database.

/// The workspace crates each manifest may depend on (G3). `llm-gateway` builds on `llm-types`,
/// `secrets` and `browser`; the two crates it builds on depend on no workspace crate.
const ALLOWED: [(&str, &str, &[&str]); 3] = [
    (
        "llm-gateway",
        include_str!("../../Cargo.toml"),
        &["llm-types", "secrets", "browser"],
    ),
    (
        "llm-types",
        include_str!("../../../llm-types/Cargo.toml"),
        &[],
    ),
    ("secrets", include_str!("../../../secrets/Cargo.toml"), &[]),
];

const WORKSPACE_MANIFEST: &str = include_str!("../../../../Cargo.toml");

/// The workspace members, by the directory name under `crates/`.
fn workspace_crates() -> Vec<String> {
    let members = WORKSPACE_MANIFEST
        .lines()
        .find(|line| line.trim_start().starts_with("members"))
        .expect("workspace members");
    members
        .split('"')
        .filter_map(|item| item.strip_prefix("crates/"))
        .map(str::to_owned)
        .collect()
}

/// The names in every `[*dependencies*]` table of a manifest, dev and target tables included.
fn dependency_names(manifest: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_dependencies = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_dependencies = line.contains("dependencies");
            continue;
        }
        if !in_dependencies || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let name = line
            .split(['=', '.'])
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches('"');
        names.push(name.to_owned());
    }
    names
}

/// G3: each crate depends on no workspace crate beyond the ones it is allowed, so none reaches
/// back into `vela-server` or the agent runtime.
#[test]
fn g3_manifests_depend_only_on_allowed_workspace_crates() {
    let members = workspace_crates();
    assert!(members.iter().any(|member| member == "vela-server"));
    for (name, manifest, allowed) in ALLOWED {
        for dependency in dependency_names(manifest) {
            let normalized = dependency.replace('_', "-");
            assert!(
                !members.contains(&normalized) || allowed.contains(&normalized.as_str()),
                "{name} must not depend on the workspace crate {dependency} (G3)"
            );
        }
    }
}

#[test]
fn g3_dependency_names_read_every_dependency_table() {
    let manifest = "[package]\nname = \"x\"\n[dependencies]\nserde.workspace = true\nvela-server = { path = \"../vela-server\" }\n[dev-dependencies]\norchestrator = { path = \"../orchestrator\" }\n";

    assert_eq!(
        dependency_names(manifest),
        vec!["serde", "vela-server", "orchestrator"]
    );
}
