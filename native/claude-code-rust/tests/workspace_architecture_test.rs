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
    "agent-memory",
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
fn workspace_contains_the_thirteen_core_crates() {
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
        ("agent-context", "agent-memory"),
        ("agent-runtime", "agent-memory"),
    ];
    for (from, to) in forbidden {
        let package = packages.get(from).expect("source package should exist");
        assert!(
            !package.dependencies.contains(to),
            "forbidden dependency: {from} -> {to}"
        );
    }
}

#[test]
fn core_dependencies_only_point_to_declared_lower_layers() {
    let packages = workspace_packages();
    let allowed: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::from([
        ("agent-protocol", BTreeSet::new()),
        ("agent-config", BTreeSet::new()),
        (
            "agent-gateway",
            BTreeSet::from(["agent-config", "agent-protocol"]),
        ),
        ("agent-context", BTreeSet::from(["agent-protocol"])),
        (
            "agent-policy",
            BTreeSet::from(["agent-protocol", "agent-tool-kernel"]),
        ),
        ("agent-tool-kernel", BTreeSet::from(["agent-protocol"])),
        ("agent-memory", BTreeSet::from(["agent-protocol"])),
        (
            "agent-tools",
            BTreeSet::from(["agent-memory", "agent-protocol", "agent-tool-kernel"]),
        ),
        (
            "agent-mcp",
            BTreeSet::from(["agent-config", "agent-protocol", "agent-tool-kernel"]),
        ),
        (
            "agent-runtime",
            BTreeSet::from([
                "agent-context",
                "agent-policy",
                "agent-protocol",
                "agent-tool-kernel",
            ]),
        ),
        (
            "agent-subagent",
            BTreeSet::from(["agent-protocol", "agent-tool-kernel"]),
        ),
        (
            "agent-session",
            BTreeSet::from(["agent-memory", "agent-protocol"]),
        ),
        (
            "agent-extensions",
            BTreeSet::from(["agent-protocol", "agent-tool-kernel"]),
        ),
    ]);

    for (name, allowed_agent_dependencies) in allowed {
        let package = packages.get(name).expect("core package should exist");
        for dependency in package
            .dependencies
            .iter()
            .filter(|dependency| dependency.starts_with("agent-"))
        {
            assert!(
                allowed_agent_dependencies.contains(dependency.as_str()),
                "undeclared architecture edge: {name} -> {dependency}"
            );
        }
    }
}

#[test]
fn core_crates_keep_adapter_dependencies_at_the_edges() {
    let packages = workspace_packages();
    for name in CORE_PACKAGES {
        let dependencies = &packages[*name].dependencies;
        assert!(
            !dependencies.contains("anyhow"),
            "{name} must not use anyhow"
        );
        if !matches!(*name, "agent-gateway" | "agent-mcp") {
            assert!(
                !dependencies.contains("reqwest"),
                "reqwest is restricted to gateway and MCP adapters: {name}"
            );
        }
        for ui_dependency in ["axum", "jni", "eframe", "egui", "web-sys"] {
            assert!(
                !dependencies.contains(ui_dependency),
                "entry dependency {ui_dependency} leaked into {name}"
            );
        }
    }
}

#[test]
fn core_rust_sources_stay_below_the_blocking_size_limit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates");
    let mut pending = vec![root];
    while let Some(path) = pending.pop() {
        for entry in fs::read_dir(path).expect("read crate directory") {
            let entry = entry.expect("directory entry");
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().and_then(|value| value.to_str()) == Some("rs") {
                let lines = fs::read_to_string(&path)
                    .expect("read Rust source")
                    .lines()
                    .count();
                assert!(
                    lines <= 800,
                    "{} has {lines} lines; split files above 800 lines",
                    path.display()
                );
            }
        }
    }
}
