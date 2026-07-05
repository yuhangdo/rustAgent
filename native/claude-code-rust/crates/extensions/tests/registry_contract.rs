use agent_extensions::{ExtensionRegistry, PluginManifest, SkillDefinition};

#[test]
fn plugin_names_are_unique_and_skills_are_discoverable() {
    let mut registry = ExtensionRegistry::default();
    let plugin = PluginManifest {
        name: "review".into(),
        version: "1".into(),
        skills: vec![SkillDefinition {
            name: "review-code".into(),
            description: "review".into(),
            instructions: "inspect".into(),
        }],
    };
    registry.register_plugin(plugin.clone()).unwrap();

    assert_eq!(registry.skills()[0].name, "review-code");
    assert!(registry.register_plugin(plugin).is_err());
}
