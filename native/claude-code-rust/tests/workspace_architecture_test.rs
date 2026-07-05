use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const CORE_PACKAGES: &[&str] = &[
    "agent-protocol",
    "agent-config",
    "agent-gateway",
    "agent-context",
    "agent-policy",
    "agent-tool-kernel",
    "agent-tools",
    "agent-mcp",
    "agent-runtime",
    "agent-subagent",
    "agent-session",
    "agent-extensions",
];

#[derive(Debug)]
struct WorkspacePackage {
    manifest_path: PathBuf,
    dependencies: BTreeSet<String>,
}

fn workspace_packages() -> BTreeMap<String, WorkspacePackage> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root_manifest = fs::read_to_string(root.join("Cargo.toml")).expect("root manifest");
    let root_value: toml::Value = toml::from_str(&root_manifest).expect("valid root manifest");
    let members = root_value
        .get("workspace")
        .and_then(|workspace| workspace.get("members"))
        .and_then(toml::Value::as_array)
        .expect("Cargo.toml must define workspace.members");

    members
        .iter()
        .map(|member| {
            let relative = member.as_str().expect("member path must be a string");
            let manifest_path = root.join(relative).join("Cargo.toml");
            let manifest = fs::read_to_string(&manifest_path).unwrap_or_else(|error| {
                panic!("failed to read {}: {error}", manifest_path.display())
            });
            let value: toml::Value = toml::from_str(&manifest).expect("valid member manifest");
            let name = value["package"]["name"]
                .as_str()
                .expect("package.name")
                .to_string();
            let dependencies = value
                .get("dependencies")
                .and_then(toml::Value::as_table)
                .map(|table| table.keys().cloned().collect())
                .unwrap_or_default();
            (
                name,
                WorkspacePackage {
                    manifest_path,
                    dependencies,
                },
            )
        })
        .collect()
}

#[test]
fn workspace_contains_the_twelve_core_crates() {
    let packages = workspace_packages();
    for expected in CORE_PACKAGES {
        assert!(
            packages.contains_key(*expected),
            "missing core package {expected}"
        );
    }
}

#[test]
fn core_crates_live_under_crates_and_respect_forbidden_edges() {
    let packages = workspace_packages();
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"));

    for name in CORE_PACKAGES {
        let package = packages.get(*name).expect("core package should exist");
        assert!(
            package
                .manifest_path
                .starts_with(workspace_root.join("crates")),
            "{name} must live under crates/"
        );
    }

    let forbidden = [
        ("agent-runtime", "agent-session"),
        ("agent-runtime", "agent-subagent"),
        ("agent-tool-kernel", "agent-subagent"),
        ("agent-context", "agent-gateway"),
    ];
    for (from, to) in forbidden {
        let package = packages.get(from).expect("source package should exist");
        assert!(
            !package.dependencies.contains(to),
            "forbidden dependency: {from} -> {to}"
        );
    }
}
