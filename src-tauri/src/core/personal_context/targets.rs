use super::service::TargetDefinition;
use crate::core::{skill_store::SkillStore, tool_adapters::all_tool_adapters};
use std::path::Path;

/// Known user-level context files only. The frontend never supplies paths.
pub fn discover(store: &SkillStore) -> Vec<TargetDefinition> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let adapters = all_tool_adapters(store);
    let mut targets = Vec::new();
    for key in ["codex", "claude_code", "gemini_cli"] {
        let Some(adapter) = adapters.iter().find(|a| a.key == key) else {
            continue;
        };
        let root = crate::agent_config::native_root(adapter, &home);
        match key {
            "codex" => {
                let override_path = root.join("AGENTS.override.md");
                let name = if std::fs::metadata(&override_path)
                    .is_ok_and(|m| m.is_file() && m.len() > 0)
                {
                    "AGENTS.override.md"
                } else {
                    "AGENTS.md"
                };
                targets.push(TargetDefinition::new(key, root, name));
            }
            "claude_code" => targets.push(TargetDefinition::new(key, root, "CLAUDE.md")),
            _ => {
                let names = crate::agent_config::gemini_context_names(&root);
                for name in names {
                    let path = Path::new(&name);
                    if path.components().count() == 1 && path.extension().is_some_and(|v| v == "md")
                    {
                        targets.push(TargetDefinition::new(key, root.clone(), &name));
                    }
                }
            }
        }
    }
    let gemini = home.join(".gemini");
    // Prefer the shared GEMINI.md but expose existing supported alternatives.
    targets.push(TargetDefinition::new(
        "antigravity",
        gemini.clone(),
        "GEMINI.md",
    ));
    for (root, name) in [
        (gemini.clone(), "AGENTS.md"),
        (gemini.join("config"), "AGENTS.md"),
        (gemini.join("config"), "GEMINI.md"),
    ] {
        if root.join(name).exists() {
            targets.push(TargetDefinition::new("antigravity", root, name));
        }
    }
    targets
}
