use crate::core::skill_store::SkillStore;
use crate::core::tool_adapters::{all_tool_adapters, ToolAdapter};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::State;

const CONFIG_LIMIT: u64 = 2 * 1024 * 1024;
const RULE_LIMIT: u64 = 256 * 1024;
const SCAN_LIMIT: usize = 1024;
static RULE_WRITE: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfigSnapshot {
    root: String,
    mcp: Vec<Asset>,
    plugins: Vec<Asset>,
    extensions: Vec<Asset>,
    configs: Vec<Asset>,
    rules: Vec<RuleInfo>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
pub struct Asset {
    name: String,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
}

#[derive(Serialize)]
pub struct RuleInfo {
    id: String,
    name: String,
    path: String,
}

#[derive(Debug, Serialize)]
pub struct RuleDocument {
    content: String,
    revision: String,
}

struct RuleFile {
    info: RuleInfo,
    root: PathBuf,
    relative: PathBuf,
}

struct AgentPaths {
    key: String,
    root: PathBuf,
    home: PathBuf,
}

impl AgentPaths {
    fn new(key: &str, root: PathBuf, home: PathBuf) -> Self {
        Self {
            key: key.into(),
            root,
            home,
        }
    }

    fn inventory(&self) -> AgentConfigSnapshot {
        let mut snapshot = AgentConfigSnapshot {
            root: show_path(&self.root),
            rules: self.rules().into_iter().map(|rule| rule.info).collect(),
            ..Default::default()
        };

        for (root, relative) in self.sources() {
            let relative = Path::new(relative);
            let path = match checked_file(root, relative) {
                Ok(path) => path,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => {
                    snapshot.warnings.push(format!(
                        "Could not inspect {}",
                        show_path(&root.join(relative))
                    ));
                    continue;
                }
            };
            let source = show_path(&path);
            add_asset(&mut snapshot.configs, &file_name(&path), &source, None);
            match load_config(root, relative) {
                Ok(document) => self.collect_config(relative, &source, &document, &mut snapshot),
                Err(()) => snapshot
                    .warnings
                    .push(format!("Could not read or parse {source}")),
            }
        }
        match self.key.as_str() {
            "gemini_cli" => self.gemini_extensions(&mut snapshot),
            "opencode" => self.opencode_local_plugins(&mut snapshot),
            "github_copilot" => self.copilot_plugins(&mut snapshot),
            _ => {}
        }
        for assets in [
            &mut snapshot.mcp,
            &mut snapshot.plugins,
            &mut snapshot.extensions,
            &mut snapshot.configs,
        ] {
            assets.sort_by(|a, b| a.name.cmp(&b.name).then(a.path.cmp(&b.path)));
        }
        snapshot
    }

    fn sources(&self) -> Vec<(&Path, &str)> {
        let names: &[&str] = match self.key.as_str() {
            "codex" => &["config.toml"],
            "claude_code" => &[
                "settings.json",
                "plugins/installed_plugins.json",
                ".claude.json",
            ],
            "cursor" => &["mcp.json", "extensions/extensions.json"],
            "gemini_cli" => &["settings.json"],
            "opencode" => &[
                "config.json",
                "opencode.json",
                "opencode.jsonc",
                "cli.json",
                "cli.jsonc",
            ],
            "github_copilot" => &["settings.json", "config.json", "mcp-config.json"],
            "droid" => &["settings.json", "mcp.json"],
            "kiro" => &["settings/mcp.json", "settings.json"],
            "windsurf" => &["mcp_config.json"],
            "openclaw" => &["openclaw.json"],
            "goose" => &["config.yaml"],
            "qwen_code" => &["settings.json"],
            _ => &[
                "mcp.json",
                "mcp-config.json",
                "settings.json",
                "config.json",
                "config.toml",
            ],
        };
        let mut sources: Vec<_> = names
            .iter()
            .map(|name| (self.root.as_path(), *name))
            .collect();
        if self.key == "claude_code" && self.root != self.home {
            sources.push((&self.home, ".claude.json"));
        }
        sources
    }

    fn collect_config(
        &self,
        relative: &Path,
        path: &str,
        value: &Value,
        out: &mut AgentConfigSnapshot,
    ) {
        if relative.ends_with("installed_plugins.json") && self.key == "claude_code" {
            if let Some(plugins) = value.get("plugins").and_then(Value::as_object) {
                for name in plugins.keys() {
                    // Keep the settings path and its explicit enabled state when both are present.
                    if !out.plugins.iter().any(|asset| asset.name == *name) {
                        add_asset(&mut out.plugins, name, path, None);
                    }
                }
            }
            return;
        }
        if relative.ends_with("extensions/extensions.json") && self.key == "cursor" {
            if let Some(extensions) = value.as_array() {
                for extension in extensions {
                    if let Some(name) = extension.pointer("/identifier/id").and_then(Value::as_str)
                    {
                        let asset = add_asset(&mut out.extensions, name, path, None);
                        if let Some(asset) = asset {
                            asset.detail = display_version(extension.get("version"));
                        }
                    }
                }
            }
            return;
        }

        for key in ["mcpServers", "mcp_servers"] {
            collect_servers(value.get(key), path, &mut out.mcp, &[]);
        }
        if self.key == "opencode" {
            let mcp = value.get("mcp");
            let direct = mcp.and_then(|mcp| mcp.get("servers")).or(mcp);
            collect_servers(direct, path, &mut out.mcp, &["servers"]);
            for key in ["plugin", "plugins"] {
                if let Some(plugins) = value.get(key).and_then(Value::as_array) {
                    for plugin in plugins {
                        if let Some(spec) = plugin
                            .as_str()
                            .or_else(|| plugin.get("package").and_then(Value::as_str))
                        {
                            let (name, enabled) = match spec.strip_prefix('-') {
                                Some(id) => (id, Some(false)),
                                None => (spec, None),
                            };
                            if package_name(name) {
                                add_asset(&mut out.plugins, name, path, enabled);
                            }
                        }
                    }
                }
            }
        }
        if self.key == "codex" {
            if let Some(plugins) = value.get("plugins").and_then(Value::as_object) {
                for (name, plugin) in plugins {
                    add_asset(&mut out.plugins, name, path, bool_field(plugin, "enabled"));
                    collect_servers(plugin.get("mcp_servers"), path, &mut out.mcp, &[]);
                }
            }
        }
        if let Some(plugins) = value.get("enabledPlugins").and_then(Value::as_object) {
            for (name, status) in plugins {
                if let Some(enabled) = status.as_bool() {
                    add_asset(&mut out.plugins, name, path, Some(enabled));
                }
            }
        }
        if self.key == "openclaw" {
            collect_servers(value.pointer("/mcp/servers"), path, &mut out.mcp, &[]);
            collect_enabled_map(value.pointer("/plugins/entries"), path, &mut out.plugins);
        }
        if self.key == "goose" {
            collect_enabled_map(value.get("extensions"), path, &mut out.extensions);
        }
    }

    fn gemini_extensions(&self, out: &mut AgentConfigSnapshot) {
        for directory in children(&self.root, Path::new("extensions"), 1) {
            let relative = directory.join("gemini-extension.json");
            let Ok(path) = checked_file(&self.root, &relative) else {
                continue;
            };
            let Ok(manifest) = load_config(&self.root, &relative) else {
                out.warnings
                    .push(format!("Could not read or parse {}", show_path(&path)));
                continue;
            };
            let Some(name) = manifest.get("name").and_then(Value::as_str) else {
                continue;
            };
            let source = show_path(&path);
            if let Some(asset) = add_asset(&mut out.extensions, name, &source, None) {
                asset.detail = display_version(manifest.get("version"));
            }
            collect_servers(manifest.get("mcpServers"), &source, &mut out.mcp, &[]);
        }
    }

    fn opencode_local_plugins(&self, out: &mut AgentConfigSnapshot) {
        for relative in children(&self.root, Path::new("plugins"), 1) {
            let entry = self.root.join(&relative);
            let source = match entry.extension().and_then(OsStr::to_str) {
                Some("js" | "ts") => checked_file(&self.root, &relative),
                _ => checked_file(&self.root, &relative.join("package.json")),
            };
            if let Ok(source) = source {
                add_asset(
                    &mut out.plugins,
                    &file_name(&entry),
                    &show_path(&source),
                    None,
                );
            }
        }
    }

    fn copilot_plugins(&self, out: &mut AgentConfigSnapshot) {
        for relative in children(&self.root, Path::new("installed-plugins"), 2) {
            for manifest in [
                "plugin.json",
                ".plugin/plugin.json",
                ".github/plugin/plugin.json",
                ".claude-plugin/plugin.json",
            ] {
                let Ok(path) = checked_file(&self.root, &relative.join(manifest)) else {
                    continue;
                };
                if let Ok(value) = load_config(&self.root, &relative.join(manifest)) {
                    let name = file_name(&relative);
                    let name = value.get("name").and_then(Value::as_str).unwrap_or(&name);
                    if let Some(asset) = add_asset(&mut out.plugins, name, &show_path(&path), None)
                    {
                        asset.detail = display_version(value.get("version"));
                    }
                }
                break;
            }
        }
    }

    fn rules(&self) -> Vec<RuleFile> {
        let (files, directories): (&[&str], &[(&str, u32)]) = match self.key.as_str() {
            "codex" => (&["AGENTS.md", "AGENTS.override.md"], &[("rules", 1)]),
            "claude_code" => (&["CLAUDE.md"], &[("rules", 5)]),
            "cursor" => (&["AGENTS.md", ".cursorrules"], &[("rules", 5)]),
            "gemini_cli" => (&["GEMINI.md"], &[]),
            "opencode" => (&["AGENTS.md"], &[]),
            "github_copilot" => (&["copilot-instructions.md"], &[("instructions", 5)]),
            "windsurf" => (&["memories/global_rules.md"], &[]),
            "droid" => (&["AGENTS.md"], &[("rules", 5)]),
            "kiro" => (&[], &[("steering", 5)]),
            "qwen_code" => (&["QWEN.md"], &[]),
            _ => (&["AGENTS.md"], &[("rules", 5)]),
        };

        let mut candidates: BTreeSet<_> = files.iter().map(PathBuf::from).collect();
        for (directory, depth) in directories {
            candidates.extend(
                children(&self.root, Path::new(directory), *depth)
                    .into_iter()
                    .filter(|path| rule_extension(path, &self.key)),
            );
        }
        self.configured_rules(&mut candidates);
        candidates
            .into_iter()
            .filter_map(|path| self.rule(&path))
            .collect()
    }

    fn configured_rules(&self, candidates: &mut BTreeSet<PathBuf>) {
        if !matches!(self.key.as_str(), "opencode" | "gemini_cli") {
            return;
        }
        for (root, source) in self.sources() {
            if root != self.root {
                continue;
            }
            let Ok(config) = load_config(root, Path::new(source)) else {
                continue;
            };
            let value = if self.key == "opencode" {
                config.get("instructions")
            } else {
                config.pointer("/context/fileName")
            };
            let values = value
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_else(|| value.map(std::slice::from_ref).unwrap_or_default());
            for file in values.iter().take(SCAN_LIMIT).filter_map(Value::as_str) {
                let path = Path::new(file);
                if rule_extension(path, &self.key) {
                    candidates.insert(path.into());
                }
            }
        }
    }

    fn rule(&self, relative: &Path) -> Option<RuleFile> {
        let path = checked_file(&self.root, relative).ok()?;
        if fs::metadata(&path).ok()?.len() > RULE_LIMIT {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update(self.key.as_bytes());
        hash.update([0]);
        hash.update(path.as_os_str().as_encoded_bytes());
        Some(RuleFile {
            info: RuleInfo {
                id: hex::encode(hash.finalize()),
                name: file_name(&path),
                path: show_path(&path),
            },
            root: self.root.clone(),
            relative: relative.into(),
        })
    }

    fn resolve_rule(&self, id: &str) -> Result<RuleFile, String> {
        self.rules()
            .into_iter()
            .find(|rule| rule.info.id == id)
            .ok_or_else(|| "Rule file is no longer available".into())
    }

    fn read_rule(&self, id: &str) -> Result<RuleDocument, String> {
        let rule = self.resolve_rule(id)?;
        read_rule_file(&rule)
    }

    fn save_rule(&self, id: &str, content: &str, expected: &str) -> Result<RuleDocument, String> {
        if content.len() as u64 > RULE_LIMIT || content.contains('\0') {
            return Err("Rule exceeds the size limit or contains non-text content".into());
        }
        let _lock = RULE_WRITE
            .lock()
            .map_err(|_| "Rule file lock is unavailable")?;
        let rule = self.resolve_rule(id).map_err(|_| conflict_error())?;
        let (current, metadata) = read_rule_data(&rule).map_err(|_| conflict_error())?;
        if current.revision != expected {
            return Err(conflict_error());
        }
        if current.content == content {
            return Ok(current);
        }
        save_checked_rule(&rule, &metadata, content, expected)?;
        Ok(rule_document(content.to_owned()))
    }
}

#[cfg(unix)]
struct RuleDirectory {
    parent: File,
    leaf: std::ffi::OsString,
}

#[cfg(unix)]
impl RuleDirectory {
    fn open(root: &Path, relative: &Path) -> io::Result<Self> {
        use rustix::fs::{open, openat, Mode, OFlags};

        let directory = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut parent = open(root, directory, Mode::empty())?;
        let mut parts = relative.components().peekable();
        while let Some(Component::Normal(name)) = parts.next() {
            if parts.peek().is_none() {
                return Ok(Self {
                    parent: parent.into(),
                    leaf: name.to_owned(),
                });
            }
            parent = openat(&parent, name, directory, Mode::empty())?;
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid agent path",
        ))
    }

    fn open_leaf(&self, write: bool) -> io::Result<File> {
        use rustix::fs::{openat, Mode, OFlags};

        let access = if write {
            OFlags::WRONLY
        } else {
            OFlags::RDONLY
        };
        let flags = access | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        openat(&self.parent, &self.leaf, flags, Mode::empty())
            .map(File::from)
            .map_err(io::Error::from)
    }
}

#[cfg(unix)]
fn save_checked_rule(
    rule: &RuleFile,
    metadata: &Metadata,
    content: &str,
    expected: &str,
) -> Result<(), String> {
    use rustix::fs::{openat, renameat, unlinkat, AtFlags, Mode, OFlags};

    let directory =
        RuleDirectory::open(&rule.root, &rule.relative).map_err(|_| conflict_error())?;
    let access = directory
        .open_leaf(true)
        .map_err(|error| error.to_string())?;
    if !same_file(
        metadata,
        &access.metadata().map_err(|error| error.to_string())?,
    ) {
        return Err(conflict_error());
    }
    drop(access);
    let name = format!(".agentdeck-{}.tmp", uuid::Uuid::new_v4());
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut file = File::from(
        openat(
            &directory.parent,
            name.as_str(),
            flags,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|error| error.to_string())?,
    );
    let result = (|| {
        stage_contents(&mut file, metadata, content)?;
        verify_rule_revision(rule, metadata, expected)?;
        let current_directory =
            RuleDirectory::open(&rule.root, &rule.relative).map_err(|_| conflict_error())?;
        let parent = directory.parent.metadata().map_err(|_| conflict_error())?;
        let current_parent = current_directory
            .parent
            .metadata()
            .map_err(|_| conflict_error())?;
        let current_file = current_directory
            .open_leaf(false)
            .and_then(|file| file.metadata())
            .map_err(|_| conflict_error())?;
        if !same_file(&parent, &current_parent) || !same_file(metadata, &current_file) {
            return Err(conflict_error());
        }
        renameat(
            &directory.parent,
            name.as_str(),
            &directory.parent,
            &directory.leaf,
        )
        .map_err(|error| error.to_string())
    })();
    if result.is_err() {
        let _ = unlinkat(&directory.parent, name.as_str(), AtFlags::empty());
    }
    result
}

#[cfg(not(unix))]
fn save_checked_rule(
    rule: &RuleFile,
    metadata: &Metadata,
    content: &str,
    expected: &str,
) -> Result<(), String> {
    let path = checked_file(&rule.root, &rule.relative).map_err(|_| conflict_error())?;
    let access = File::options()
        .write(true)
        .open(&path)
        .map_err(|error| error.to_string())?;
    if !same_file(
        metadata,
        &access.metadata().map_err(|error| error.to_string())?,
    ) {
        return Err(conflict_error());
    }
    drop(access);
    let parent = path.parent().ok_or("Rule file location is invalid")?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    stage_contents(temporary.as_file_mut(), metadata, content)?;
    verify_rule_revision(rule, metadata, expected)?;
    temporary
        .persist(&path)
        .map(|_| ())
        .map_err(|error| error.error.to_string())
}

fn stage_contents(file: &mut File, metadata: &Metadata, content: &str) -> Result<(), String> {
    file.write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    file.set_permissions(metadata.permissions())
        .map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())
}

fn verify_rule_revision(
    rule: &RuleFile,
    original: &Metadata,
    expected: &str,
) -> Result<(), String> {
    // Recheck after staging to catch changes made by other editors.
    let (latest, metadata) = read_rule_data(rule).map_err(|_| conflict_error())?;
    if latest.revision != expected
        || !same_file(original, &metadata)
        || original.permissions() != metadata.permissions()
    {
        return Err(conflict_error());
    }
    Ok(())
}

fn conflict_error() -> String {
    "RULE_CONFLICT: Rule file changed or is no longer available".into()
}

fn rule_document(content: String) -> RuleDocument {
    RuleDocument {
        revision: hex::encode(Sha256::digest(content.as_bytes())),
        content,
    }
}

fn read_rule_file(rule: &RuleFile) -> Result<RuleDocument, String> {
    read_rule_data(rule).map(|(document, _)| document)
}

fn read_rule_data(rule: &RuleFile) -> Result<(RuleDocument, Metadata), String> {
    let (file, opened) =
        open_checked(&rule.root, &rule.relative).map_err(|error| error.to_string())?;
    let text = bounded_text(file, RULE_LIMIT).map_err(|error| error.to_string())?;
    Ok((rule_document(text), opened))
}

fn same_file(left: &Metadata, right: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        left.dev() == right.dev() && left.ino() == right.ino()
    }
    #[cfg(not(unix))]
    {
        left.created().ok() == right.created().ok()
            && left.modified().ok() == right.modified().ok()
            && left.len() == right.len()
    }
}

fn has_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn checked_path(root: &Path, relative: &Path, directory: bool) -> io::Result<PathBuf> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Agent configuration path is not a regular local path",
        )
    };
    let root_metadata = fs::symlink_metadata(root)?;
    if has_link(&root_metadata) || !root_metadata.is_dir() || relative.as_os_str().is_empty() {
        return Err(invalid());
    }
    let root = dunce::canonicalize(root)?;
    let mut path = root.clone();
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        let Component::Normal(name) = component else {
            return Err(invalid());
        };
        path.push(name);
        let metadata = fs::symlink_metadata(&path)?;
        if has_link(&metadata)
            || if directory || components.peek().is_some() {
                !metadata.is_dir()
            } else {
                !metadata.is_file()
            }
        {
            return Err(invalid());
        }
    }
    let resolved = dunce::canonicalize(&path)?;
    if !resolved.starts_with(&root) {
        return Err(invalid());
    }
    Ok(resolved)
}

fn checked_file(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    checked_path(root, relative, false)
}

fn children(root: &Path, relative: &Path, max_depth: u32) -> Vec<PathBuf> {
    let mut pending = vec![(relative.to_owned(), 1)];
    let mut paths = Vec::new();
    let mut remaining = SCAN_LIMIT;
    while let Some((parent, depth)) = pending.pop() {
        if remaining == 0 {
            break;
        }
        let Ok(directory) = checked_path(root, &parent, true) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.take(remaining) {
            remaining -= 1;
            let Ok(entry) = entry else { continue };
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if has_link(&metadata) {
                continue;
            }
            let path = parent.join(entry.file_name());
            if metadata.is_dir() && depth < max_depth {
                pending.push((path.clone(), depth + 1));
            }
            paths.push(path);
        }
    }
    paths
}

fn open_checked(root: &Path, relative: &Path) -> io::Result<(File, Metadata)> {
    let path = checked_file(root, relative)?;
    let before = fs::symlink_metadata(&path)?;
    #[cfg(unix)]
    let file = RuleDirectory::open(root, relative)?.open_leaf(false)?;
    #[cfg(not(unix))]
    let file = File::open(&path)?;
    let opened = file.metadata()?;
    let after = checked_file(root, relative)?;
    if path != after || !same_file(&before, &opened) || !opened.is_file() || has_link(&before) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Agent file changed during access",
        ));
    }
    Ok((file, opened))
}

fn bounded_text(file: File, limit: u64) -> io::Result<String> {
    let mut text = String::new();
    file.take(limit + 1).read_to_string(&mut text)?;
    if text.len() as u64 > limit || text.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File is too large or is not text",
        ));
    }
    Ok(text)
}

fn load_config(root: &Path, relative: &Path) -> Result<Value, ()> {
    let (file, _) = open_checked(root, relative).map_err(|_| ())?;
    let text = bounded_text(file, CONFIG_LIMIT).map_err(|_| ())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    match relative.extension().and_then(OsStr::to_str) {
        Some("toml") => {
            serde_json::to_value(text.parse::<toml::Table>().map_err(|_| ())?).map_err(|_| ())
        }
        Some("yaml" | "yml") => serde_yaml::from_str(text).map_err(|_| ()),
        Some("jsonc") => serde_json::from_slice(&normalize_jsonc(text)?).map_err(|_| ()),
        _ if relative == Path::new("openclaw.json") => {
            let data = normalize_jsonc(text)?;
            json_five::from_str(std::str::from_utf8(&data).map_err(|_| ())?).map_err(|_| ())
        }
        _ if relative == Path::new("settings.json") => {
            serde_json::from_slice(&normalize_jsonc(text)?).map_err(|_| ())
        }
        _ => serde_json::from_str(text).map_err(|_| ()),
    }
}

// JSONC differs from JSON only by comments and trailing commas. Keep comment
// locations as whitespace and preserve comment-like text inside JSON strings.
fn normalize_jsonc(input: &str) -> Result<Vec<u8>, ()> {
    let source = input.as_bytes();
    let mut output = source.to_vec();
    let mut index = 0;
    let mut quote = None;
    let mut depth = 0usize;
    while index < source.len() {
        match source[index] {
            b'\\' if quote.is_some() => index += 1,
            byte if quote == Some(byte) => quote = None,
            byte @ (b'"' | b'\'') if quote.is_none() => quote = Some(byte),
            b'{' | b'[' if quote.is_none() => {
                depth += 1;
                if depth > 128 {
                    return Err(());
                }
            }
            b'}' | b']' if quote.is_none() => depth = depth.saturating_sub(1),
            b'/' if quote.is_none() && source.get(index + 1) == Some(&b'/') => {
                while index < source.len() && !matches!(source[index], b'\r' | b'\n') {
                    output[index] = b' ';
                    index += 1;
                }
                continue;
            }
            b'/' if quote.is_none() && source.get(index + 1) == Some(&b'*') => {
                output[index..index + 2].fill(b' ');
                index += 2;
                loop {
                    match source.get(index..index + 2) {
                        Some(b"*/") => {
                            output[index..index + 2].fill(b' ');
                            index += 2;
                            break;
                        }
                        Some(_) => {
                            if !matches!(source[index], b'\r' | b'\n') {
                                output[index] = b' ';
                            }
                            index += 1;
                        }
                        None => return Err(()),
                    }
                }
                continue;
            }
            _ => {}
        }
        index += 1;
    }
    let mut previous = None;
    quote = None;
    index = 0;
    while index < output.len() {
        match output[index] {
            b'\\' if quote.is_some() => index += 1,
            byte if quote == Some(byte) => {
                quote = None;
                previous = Some(index);
            }
            byte @ (b'"' | b'\'') if quote.is_none() => quote = Some(byte),
            byte if quote.is_none() && !byte.is_ascii_whitespace() => {
                if matches!(byte, b'}' | b']') {
                    if let Some(comma) = previous.filter(|&last| output[last] == b',') {
                        output[comma] = b' ';
                    }
                }
                previous = Some(index);
            }
            _ => {}
        }
        index += 1;
    }
    Ok(output)
}

fn rule_extension(path: &Path, agent: &str) -> bool {
    match path.extension().and_then(OsStr::to_str) {
        Some("md" | "mdc") => true,
        Some("rules") => agent == "codex",
        _ => false,
    }
}

fn collect_servers(value: Option<&Value>, path: &str, out: &mut Vec<Asset>, exclude: &[&str]) {
    let Some(servers) = value.and_then(Value::as_object) else {
        return;
    };
    for (name, server) in servers {
        if !exclude.contains(&name.as_str()) && server.is_object() {
            let enabled = bool_field(server, "enabled")
                .or_else(|| bool_field(server, "disabled").map(|disabled| !disabled));
            add_asset(out, name, path, enabled);
        } else if server == &Value::Bool(false) {
            add_asset(out, name, path, Some(false));
        }
    }
}

fn collect_enabled_map(value: Option<&Value>, path: &str, out: &mut Vec<Asset>) {
    if let Some(map) = value.and_then(Value::as_object) {
        for (name, entry) in map {
            if entry.is_object() {
                add_asset(out, name, path, bool_field(entry, "enabled"));
            }
        }
    }
}

fn bool_field(value: &Value, field: &str) -> Option<bool> {
    value.get(field).and_then(Value::as_bool)
}

fn add_asset<'a>(
    out: &'a mut Vec<Asset>,
    name: &str,
    path: &str,
    enabled: Option<bool>,
) -> Option<&'a mut Asset> {
    if name.is_empty()
        || name.len() > 160
        || name.chars().any(char::is_control)
        || out.len() >= SCAN_LIMIT
        || out
            .iter()
            .any(|asset| asset.name == name && asset.path == path)
    {
        return None;
    }
    out.push(Asset {
        name: name.into(),
        path: path.into(),
        detail: None,
        enabled,
    });
    out.last_mut()
}

fn package_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"@/._-*".contains(&byte))
        && (if name.starts_with('@') {
            name.matches('/').count() == 1
        } else {
            !name.contains('/')
        })
}

fn display_version(value: Option<&Value>) -> Option<String> {
    let version = value?.as_str()?;
    (version.len() <= 40 && semver::Version::parse(version).is_ok()).then(|| version.to_owned())
}

fn show_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn gemini_context_names(root: &Path) -> Vec<String> {
    let names = load_config(root, Path::new("settings.json"))
        .ok()
        .and_then(|config| config.pointer("/context/fileName").cloned());
    match names {
        Some(Value::String(name)) => vec![name],
        Some(Value::Array(names)) => names
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .take(16)
            .collect(),
        _ => vec!["GEMINI.md".into()],
    }
}

pub(crate) fn native_root(adapter: &ToolAdapter, home: &Path) -> PathBuf {
    let override_name = match adapter.key.as_str() {
        "codex" => Some("CODEX_HOME"),
        "claude_code" => Some("CLAUDE_CONFIG_DIR"),
        "opencode" => Some("OPENCODE_CONFIG_DIR"),
        "github_copilot" => Some("COPILOT_HOME"),
        _ => None,
    };
    if let Some(path) = override_name
        .and_then(std::env::var_os)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return path;
    }
    if adapter.is_custom {
        let path = adapter.skills_dir();
        if path.is_absolute() {
            return if path.file_name() == Some(OsStr::new("skills")) {
                path.parent().unwrap_or(&path).into()
            } else {
                path
            };
        }
    }
    let fallback = home.join(&adapter.relative_detect_dir);
    if let Some(relative) = adapter.relative_detect_dir.strip_prefix(".config/") {
        if let Some(config) = dirs::config_dir().map(|config| config.join(relative)) {
            if adapter.key == "opencode" && std::env::var_os("XDG_CONFIG_HOME").is_some()
                || (!fallback.is_dir() && config.is_dir())
            {
                return config;
            }
        }
    }
    fallback
}

fn agent_paths(store: &SkillStore, key: &str) -> Result<AgentPaths, String> {
    let adapter = all_tool_adapters(store)
        .into_iter()
        .find(|adapter| adapter.key == key)
        .ok_or_else(|| "Unknown agent".to_owned())?;
    let home =
        dirs::home_dir().ok_or_else(|| "Could not determine the home directory".to_owned())?;
    Ok(AgentPaths::new(
        &adapter.key,
        native_root(&adapter, &home),
        home,
    ))
}

#[tauri::command]
pub async fn get_agent_config(
    agent_key: String,
    store: State<'_, Arc<SkillStore>>,
) -> Result<AgentConfigSnapshot, String> {
    let agent = agent_paths(&store, &agent_key)?;
    tauri::async_runtime::spawn_blocking(move || agent.inventory())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn read_agent_rule(
    agent_key: String,
    rule_id: String,
    store: State<'_, Arc<SkillStore>>,
) -> Result<RuleDocument, String> {
    let agent = agent_paths(&store, &agent_key)?;
    tauri::async_runtime::spawn_blocking(move || agent.read_rule(&rule_id))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn save_agent_rule(
    agent_key: String,
    rule_id: String,
    content: String,
    expected_revision: String,
    store: State<'_, Arc<SkillStore>>,
) -> Result<RuleDocument, String> {
    let agent = agent_paths(&store, &agent_key)?;
    tauri::async_runtime::spawn_blocking(move || {
        agent.save_rule(&rule_id, &content, &expected_revision)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_inventory_projects_names_without_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(".codex");
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("config.toml"),
            r#"
[mcp_servers."my-server"]
command = "secret-command"
bearer_token_env_var = "SECRET_TOKEN"
[mcp_servers."my-server".env]
PRIVATE_KEY = "private-key-value"
[plugins."tool@example"]
enabled = false
"#,
        )
        .unwrap();

        let inventory = AgentPaths::new("codex", root, dir.path().into()).inventory();
        assert_eq!(inventory.mcp[0].name, "my-server");
        assert_eq!(inventory.plugins[0].name, "tool@example");
        assert_eq!(inventory.plugins[0].enabled, Some(false));
        let json = serde_json::to_string(&inventory).unwrap();
        for secret in [
            "secret-command",
            "SECRET_TOKEN",
            "PRIVATE_KEY",
            "private-key-value",
        ] {
            assert!(!json.contains(secret));
        }
    }

    #[test]
    fn opencode_accepts_jsonc_and_projects_plugin_and_server_names() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("opencode.jsonc"),
            r#"
{
  // This comment and the trailing commas are legal JSONC.
  "mcp": {"remote":{"type":"remote","url":"https://name:password@example.test/a//b",},},
  "plugins": [{"package":"@example/plugin","options":{"token":"other-secret"}},],
}
"#,
        )
        .unwrap();
        let inventory =
            AgentPaths::new("opencode", dir.path().into(), dir.path().into()).inventory();
        assert_eq!(inventory.mcp[0].name, "remote");
        assert_eq!(inventory.plugins[0].name, "@example/plugin");
        let json = serde_json::to_string(&inventory).unwrap();
        assert!(!json.contains("password"));
        assert!(!json.contains("other-secret"));
    }

    #[test]
    fn openclaw_reads_json5_and_copilot_reads_settings_jsonc() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("openclaw.json"), r#"
        {
          // Site credentials must remain private.
          mcp: {servers: {Docs: {url: 'https://example.test', headers: {Authorization: 'private-header'}, enabled: false}}},
          plugins: {entries: {'local-plugin': {enabled: true}}},
        }"#).unwrap();
        fs::write(
            dir.path().join("settings.json"),
            r#"
        {
          // Common settings may contain comments in Copilot CLI.
          "theme": "dark",
        }"#,
        )
        .unwrap();
        let openclaw =
            AgentPaths::new("openclaw", dir.path().into(), dir.path().into()).inventory();
        assert_eq!(openclaw.mcp[0].name, "Docs");
        assert_eq!(openclaw.mcp[0].enabled, Some(false));
        assert_eq!(openclaw.plugins[0].name, "local-plugin");
        assert!(!serde_json::to_string(&openclaw)
            .unwrap()
            .contains("private-header"));

        let copilot =
            AgentPaths::new("github_copilot", dir.path().into(), dir.path().into()).inventory();
        assert_eq!(copilot.configs[0].name, "settings.json");
        assert!(copilot.warnings.is_empty());
    }

    #[test]
    fn stale_rule_save_preserves_external_edit_and_only_allows_discovered_ids() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("AGENTS.md");
        fs::write(&path, "first").unwrap();
        let agent = AgentPaths::new("codex", dir.path().into(), dir.path().into());
        let id = agent.rules()[0].info.id.clone();
        let rule = agent.read_rule(&id).unwrap();

        fs::write(&path, "external edit").unwrap();
        let conflict = agent.save_rule(&id, "edited", &rule.revision).unwrap_err();
        assert!(conflict.starts_with("RULE_CONFLICT"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "external edit");
        assert!(agent.read_rule(path.to_str().unwrap()).is_err());

        let current = agent.read_rule(&id).unwrap();
        let updated = agent.save_rule(&id, "accepted", &current.revision).unwrap();
        assert_eq!(updated.content, "accepted");
        assert_ne!(updated.revision, current.revision);
    }

    #[cfg(unix)]
    #[test]
    fn skips_rule_symlinks_and_retains_existing_mode() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret");
        fs::write(&secret, "outside").unwrap();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("rules")).unwrap();
        symlink(&secret, dir.path().join("rules/linked.rules")).unwrap();

        let agent = AgentPaths::new("codex", dir.path().into(), dir.path().into());
        assert!(agent.rules().is_empty());
        let path = dir.path().join("AGENTS.md");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        let id = agent.rules()[0].info.id.clone();
        let rule = agent.read_rule(&id).unwrap();
        agent.save_rule(&id, "new", &rule.revision).unwrap();
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(fs::read_to_string(secret).unwrap(), "outside");
    }
}
