use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, Metadata};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;
use tempfile::NamedTempFile;

const TRASH: &str = ".trash";
const IMPORT_MARKER: &str = ".legacy-imported";
static VAULT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    id: String,
    title: String,
    body: String,
    tags: Vec<String>,
    favorite: bool,
    #[serde(default)]
    folder: String,
}

#[derive(Serialize)]
pub struct VaultSnapshot {
    prompts: Vec<Prompt>,
    trash: Vec<Prompt>,
    folders: Vec<String>,
}

type ExtraFrontmatter = BTreeMap<String, serde_yaml::Value>;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Frontmatter {
    id: Option<String>,
    title: Option<String>,
    tags: Vec<String>,
    favorite: bool,
    #[serde(flatten)]
    extra: ExtraFrontmatter,
}

struct Entry {
    prompt: Prompt,
    path: PathBuf,
    extra: ExtraFrontmatter,
}

#[derive(Default)]
struct Contents {
    active: Vec<Entry>,
    trash: Vec<Entry>,
    folders: Vec<String>,
}

impl Contents {
    fn snapshot(self) -> VaultSnapshot {
        VaultSnapshot {
            prompts: self.active.into_iter().map(|entry| entry.prompt).collect(),
            trash: self.trash.into_iter().map(|entry| entry.prompt).collect(),
            folders: self.folders,
        }
    }
}

struct Vault {
    root: PathBuf,
    trash: PathBuf,
}

impl Vault {
    fn new(root: PathBuf) -> Result<Self, String> {
        let trash = root.join(TRASH);
        ensure_directory(&root)?;
        ensure_directory(&trash)?;
        Ok(Self { root, trash })
    }

    fn load(&self) -> Result<Contents, String> {
        let mut contents = Contents::default();
        scan(&self.root, "", &mut contents.active, &mut contents.folders)?;
        scan(&self.trash, "", &mut contents.trash, &mut Vec::new())?;

        let mut seen = HashSet::new();
        for entries in [&mut contents.active, &mut contents.trash] {
            entries.retain(|entry| {
                if seen.insert(entry.prompt.id.clone()) {
                    return true;
                }
                log::warn!("Ignoring duplicate prompt ID in {}", entry.path.display());
                false
            });
            entries.sort_by(|a, b| {
                a.prompt
                    .title
                    .cmp(&b.prompt.title)
                    .then(a.prompt.id.cmp(&b.prompt.id))
            });
        }
        contents.folders.sort();
        Ok(contents)
    }

    fn create_folder(&self, folder: &str) -> Result<(), String> {
        if folder.is_empty() {
            return Err("Enter a folder name".into());
        }
        folder_path(&self.root, folder)?;
        Ok(())
    }

    fn save(&self, mut prompt: Prompt, original: Option<&Prompt>) -> Result<(), String> {
        let contents = self.load()?;
        if contents
            .trash
            .iter()
            .any(|entry| entry.prompt.id == prompt.id)
        {
            return Err("Restore the prompt before editing it".into());
        }
        let source = contents
            .active
            .iter()
            .find(|entry| entry.prompt.id == prompt.id);
        if let Some(original) = original {
            let entry = source.ok_or_else(|| "Prompt not found".to_owned())?;
            let current = &entry.prompt;
            if original.title != current.title
                || original.body != current.body
                || original.tags != current.tags
                || original.folder != current.folder
            {
                return Err(
                    "This prompt changed outside the editor. Reload it before saving.".into(),
                );
            }
            prompt.favorite = current.favorite;
        }
        let directory = folder_path(&self.root, &prompt.folder)?;
        let filename = match source {
            Some(entry) => entry
                .path
                .file_name()
                .expect("scanned path has a filename")
                .to_owned(),
            None => prompt_filename(&prompt.id).into(),
        };
        let destination = directory.join(filename);
        let extra = source.map(|entry| entry.extra.clone()).unwrap_or_default();
        let markdown = encode_prompt(&prompt, extra)?;
        let file = staged_file(&directory, markdown.as_bytes())?;

        match source {
            Some(entry) if entry.path == destination => replace_file(file, &destination),
            Some(entry) => {
                move_file(&entry.path, &destination)?;
                if let Err(error) = replace_file(file, &destination) {
                    if let Err(rollback) = move_file(&destination, &entry.path) {
                        return Err(format!(
                            "{error}. Could not restore the original location: {rollback}"
                        ));
                    }
                    return Err(error);
                }
                Ok(())
            }
            None => place_file(file, &destination),
        }
    }

    fn set_favorite(&self, id: &str, favorite: bool) -> Result<(), String> {
        let contents = self.load()?;
        let entry = find_entry(&contents.active, id)?;
        if entry.prompt.favorite == favorite {
            return Ok(());
        }
        let mut prompt = entry.prompt.clone();
        prompt.favorite = favorite;
        let markdown = encode_prompt(&prompt, entry.extra.clone())?;
        let directory = entry.path.parent().expect("scanned path has a parent");
        replace_file(staged_file(directory, markdown.as_bytes())?, &entry.path)
    }

    fn move_prompt(&self, id: &str, to_trash: bool) -> Result<(), String> {
        let contents = self.load()?;
        let (entries, destination_root) = if to_trash {
            (&contents.active, &self.trash)
        } else {
            (&contents.trash, &self.root)
        };
        let entry = find_entry(entries, id)?;
        let directory = folder_path(destination_root, &entry.prompt.folder)?;
        let filename = entry.path.file_name().expect("scanned path has a filename");
        move_file(&entry.path, &directory.join(filename))
    }

    fn delete(&self, id: &str) -> Result<(), String> {
        let contents = self.load()?;
        let entry = find_entry(&contents.trash, id)?;
        fs::remove_file(&entry.path).map_err(|error| path_error(&entry.path, error))
    }

    fn import(&self, prompts: Vec<Prompt>) -> Result<(), String> {
        let marker = self.root.join(IMPORT_MARKER);
        if let Some(metadata) = existing_metadata(&marker)? {
            if metadata.is_file() && !is_link(&metadata) {
                return Ok(());
            }
            return Err(format!(
                "Invalid Prompt vault import marker at {}",
                marker.display()
            ));
        }

        let contents = self.load()?;
        let mut present: HashSet<_> = contents
            .active
            .iter()
            .chain(&contents.trash)
            .map(|entry| entry.prompt.id.clone())
            .collect();
        for prompt in prompts {
            if present.insert(prompt.id.clone()) {
                let directory = folder_path(&self.root, &prompt.folder)?;
                let path = directory.join(prompt_filename(&prompt.id));
                let markdown = encode_prompt(&prompt, ExtraFrontmatter::new())?;
                place_file(staged_file(&directory, markdown.as_bytes())?, &path)?;
            }
        }
        place_file(staged_file(&self.root, b"1\n")?, &marker)
    }
}

fn find_entry<'a>(entries: &'a [Entry], id: &str) -> Result<&'a Entry, String> {
    entries
        .iter()
        .find(|entry| entry.prompt.id == id)
        .ok_or_else(|| "Prompt not found".into())
}

fn path_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

fn existing_metadata(path: &Path) -> Result<Option<Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(path_error(path, error)),
    }
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reparse points include junctions, which need not report as symlinks.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn ensure_directory(path: &Path) -> Result<(), String> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            let metadata = fs::symlink_metadata(path).map_err(|error| path_error(path, error))?;
            if metadata.is_dir() && !is_link(&metadata) {
                Ok(())
            } else {
                Err(format!("Expected a directory at {}", path.display()))
            }
        }
        Err(error) => Err(path_error(path, error)),
    }
}

fn valid_folder_component(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('.')
        || name.trim() != name
        || name.ends_with('.')
        || name
            .chars()
            .any(|ch| ch.is_control() || "\\/:*?\"<>|".contains(ch))
    {
        return false;
    }

    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|prefix| {
        matches!(
            stem.strip_prefix(prefix),
            Some("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        )
    })
}

fn folder_path(root: &Path, folder: &str) -> Result<PathBuf, String> {
    let mut path = root.to_path_buf();
    if folder.is_empty() {
        return Ok(path);
    }
    let parts: Vec<_> = folder.split('/').collect();
    if !parts.iter().all(|name| valid_folder_component(name)) {
        return Err(format!("Invalid Prompt vault folder: {folder}"));
    }
    for name in parts {
        path.push(name);
        ensure_directory(&path)?;
    }
    Ok(path)
}

fn scan(
    directory: &Path,
    folder: &str,
    prompts: &mut Vec<Entry>,
    folders: &mut Vec<String>,
) -> Result<(), String> {
    let children = fs::read_dir(directory).map_err(|error| path_error(directory, error))?;
    let mut paths = Vec::new();
    for child in children {
        let child = child.map_err(|error| path_error(directory, error))?;
        paths.push(child.path());
    }
    paths.sort();

    for path in paths {
        let Some(metadata) = existing_metadata(&path)? else {
            continue;
        };
        if is_link(&metadata) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if metadata.is_dir() && valid_folder_component(name) {
            let folder = if folder.is_empty() {
                name.to_owned()
            } else {
                format!("{folder}/{name}")
            };
            folders.push(folder.clone());
            scan(&path, &folder, prompts, folders)?;
        }
        if metadata.is_file()
            && !name.starts_with('.')
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            match read_entry(&path, folder) {
                Ok((prompt, extra)) => prompts.push(Entry {
                    prompt,
                    path,
                    extra,
                }),
                Err(error) => log::warn!("Ignoring unreadable prompt {error}"),
            }
        }
    }
    Ok(())
}

fn prompt_filename(id: &str) -> String {
    format!("{}.md", hex::encode(Sha256::digest(id.as_bytes())))
}

fn split_frontmatter(markdown: &str) -> Result<(Frontmatter, &str), serde_yaml::Error> {
    let header = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let Some((first_line, rest)) = header.split_once('\n') else {
        return Ok((Frontmatter::default(), markdown));
    };
    if first_line.trim_end_matches('\r') != "---" {
        return Ok((Frontmatter::default(), markdown));
    }
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            let metadata =
                serde_yaml::from_str::<Option<Frontmatter>>(&rest[..offset])?.unwrap_or_default();
            return Ok((metadata, &rest[offset + line.len()..]));
        }
        offset += line.len();
    }
    Ok((Frontmatter::default(), markdown))
}

fn read_entry(path: &Path, folder: &str) -> Result<(Prompt, ExtraFrontmatter), String> {
    let markdown = fs::read_to_string(path).map_err(|error| path_error(path, error))?;
    let (metadata, body) = split_frontmatter(&markdown).map_err(|error| path_error(path, error))?;
    let id = metadata.id.unwrap_or_else(|| {
        let filename = path
            .file_name()
            .expect("scanned path has a filename")
            .to_string_lossy();
        let relative = format!("{folder}/{filename}");
        format!("file:{}", hex::encode(Sha256::digest(relative.as_bytes())))
    });
    let title = metadata.title.unwrap_or_else(|| {
        body.lines()
            .find_map(|line| {
                line.strip_prefix("# ")
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
            })
            .unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or_default()
            })
            .to_owned()
    });
    let prompt = Prompt {
        id,
        title,
        body: body.into(),
        tags: metadata.tags,
        favorite: metadata.favorite,
        folder: folder.into(),
    };
    Ok((prompt, metadata.extra))
}

fn encode_prompt(prompt: &Prompt, extra: ExtraFrontmatter) -> Result<String, String> {
    let metadata = Frontmatter {
        id: Some(prompt.id.clone()),
        title: Some(prompt.title.clone()),
        tags: prompt.tags.clone(),
        favorite: prompt.favorite,
        extra,
    };
    let yaml = serde_yaml::to_string(&metadata).map_err(|error| error.to_string())?;
    Ok(format!("---\n{yaml}---\n{}", prompt.body))
}

fn staged_file(directory: &Path, data: &[u8]) -> Result<NamedTempFile, String> {
    let mut file =
        NamedTempFile::new_in(directory).map_err(|error| path_error(directory, error))?;
    file.write_all(data)
        .map_err(|error| path_error(file.path(), error))?;
    file.as_file()
        .sync_all()
        .map_err(|error| path_error(file.path(), error))?;
    Ok(file)
}

fn place_file(file: NamedTempFile, path: &Path) -> Result<(), String> {
    file.persist_noclobber(path)
        .map(|_| ())
        .map_err(|error| path_error(path, error))
}

fn replace_file(file: NamedTempFile, path: &Path) -> Result<(), String> {
    file.persist(path)
        .map(|_| ())
        .map_err(|error| path_error(path, error))
}

fn move_file(source: &Path, destination: &Path) -> Result<(), String> {
    fs::hard_link(source, destination).map_err(|error| path_error(destination, error))?;
    if let Err(error) = fs::remove_file(source) {
        if let Err(rollback) = fs::remove_file(destination) {
            return Err(format!(
                "{}. Could not remove the duplicate link: {rollback}",
                path_error(source, error)
            ));
        }
        return Err(path_error(source, error));
    }
    Ok(())
}

fn with_vault<T>(
    app: &AppHandle,
    operation: impl FnOnce(&Vault) -> Result<T, String>,
) -> Result<T, String> {
    let _lock = VAULT_LOCK.lock().map_err(|error| error.to_string())?;
    let data = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&data).map_err(|error| path_error(&data, error))?;
    operation(&Vault::new(data.join("prompts"))?)
}

fn update(
    app: &AppHandle,
    operation: impl FnOnce(&Vault) -> Result<(), String>,
) -> Result<VaultSnapshot, String> {
    with_vault(app, |vault| {
        operation(vault)?;
        Ok(vault.load()?.snapshot())
    })
}

#[tauri::command]
pub fn prompt_vault_list(app: AppHandle) -> Result<VaultSnapshot, String> {
    with_vault(&app, |vault| Ok(vault.load()?.snapshot()))
}

#[tauri::command]
pub fn prompt_vault_import(app: AppHandle, prompts: Vec<Prompt>) -> Result<VaultSnapshot, String> {
    update(&app, |vault| vault.import(prompts))
}

#[tauri::command]
pub fn prompt_vault_save(
    app: AppHandle,
    prompt: Prompt,
    original: Option<Prompt>,
) -> Result<VaultSnapshot, String> {
    update(&app, |vault| vault.save(prompt, original.as_ref()))
}

#[tauri::command]
pub fn prompt_vault_set_favorite(
    app: AppHandle,
    id: String,
    favorite: bool,
) -> Result<VaultSnapshot, String> {
    update(&app, |vault| vault.set_favorite(&id, favorite))
}

#[tauri::command]
pub fn prompt_vault_create_folder(app: AppHandle, folder: String) -> Result<VaultSnapshot, String> {
    update(&app, |vault| vault.create_folder(&folder))
}

#[tauri::command]
pub fn prompt_vault_trash(app: AppHandle, id: String) -> Result<VaultSnapshot, String> {
    update(&app, |vault| vault.move_prompt(&id, true))
}

#[tauri::command]
pub fn prompt_vault_restore(app: AppHandle, id: String) -> Result<VaultSnapshot, String> {
    update(&app, |vault| vault.move_prompt(&id, false))
}

#[tauri::command]
pub fn prompt_vault_delete(app: AppHandle, id: String) -> Result<VaultSnapshot, String> {
    update(&app, |vault| vault.delete(&id))
}

#[tauri::command]
pub fn prompt_vault_open_folder(app: AppHandle) -> Result<(), String> {
    with_vault(&app, |vault| {
        app.opener()
            .open_path(vault.root.to_string_lossy(), None::<&str>)
            .map_err(|error| error.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt() -> Prompt {
        Prompt {
            id: "legacy/id:1".into(),
            title: "Draft: 中文\n---".into(),
            body: "## Request\n\n{{topic}}\n---\n".into(),
            tags: vec!["a: b".into()],
            favorite: true,
            folder: "Writing/Work".into(),
        }
    }

    #[test]
    fn rejects_drafts_when_markdown_body_was_changed_externally() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().to_path_buf()).unwrap();
        let original = prompt();
        vault.save(original.clone(), None).unwrap();
        let path = vault.load().unwrap().active.remove(0).path;
        let contents = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{contents}\nExternal edit")).unwrap();
        let mut draft = original.clone();
        draft.body = "Draft edit".into();
        assert!(vault.save(draft, Some(&original)).is_err());
        assert!(fs::read_to_string(path).unwrap().ends_with("External edit"));
    }

    #[test]
    fn saves_editable_markdown_in_the_folder_and_preserves_exact_body() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("prompts")).unwrap();
        let original = prompt();
        vault.save(original.clone(), None).unwrap();
        let entry = vault.load().unwrap().active.pop().unwrap();

        assert_eq!(entry.prompt, original);
        assert_eq!(
            entry.path.parent().unwrap(),
            vault.root.join("Writing/Work")
        );
        assert_eq!(entry.path.extension().unwrap(), "md");
        assert!(fs::read_to_string(&entry.path)
            .unwrap()
            .ends_with(&original.body));
    }

    #[test]
    fn moves_prompt_through_trash_and_only_deletes_trashed_items() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("prompts")).unwrap();
        let mut original = prompt();
        vault.save(original.clone(), None).unwrap();
        assert!(vault.delete(&original.id).is_err());
        assert_eq!(vault.load().unwrap().active.len(), 1);

        original.folder = "Archive".into();
        vault.save(original.clone(), None).unwrap();
        assert_eq!(vault.load().unwrap().active.len(), 1);
        vault.move_prompt(&original.id, true).unwrap();
        let snapshot = vault.load().unwrap().snapshot();
        assert!(snapshot.prompts.is_empty());
        assert_eq!(snapshot.trash, vec![original.clone()]);
        assert_eq!(snapshot.folders, vec!["Archive", "Writing", "Writing/Work"]);

        fs::remove_dir(vault.root.join("Archive")).unwrap();
        vault.move_prompt(&original.id, false).unwrap();
        let snapshot = vault.load().unwrap().snapshot();
        assert_eq!(snapshot.prompts, vec![original.clone()]);
        assert!(snapshot.trash.is_empty());

        vault.move_prompt(&original.id, true).unwrap();
        vault.delete(&original.id).unwrap();
        assert!(vault.load().unwrap().snapshot().trash.is_empty());
    }

    #[test]
    fn import_resumes_without_overwriting_existing_prompts_and_records_completion() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("prompts")).unwrap();
        let mut original = prompt();
        vault.save(original.clone(), None).unwrap();

        let legacy = original.clone();
        original.title = "edited title".into();
        vault.save(original.clone(), None).unwrap();
        let mut second = legacy.clone();
        second.id = "second".into();
        vault.import(vec![legacy.clone(), second]).unwrap();
        assert_eq!(vault.load().unwrap().active.len(), 2);
        assert!(vault.load().unwrap().snapshot().prompts.contains(&original));

        vault.move_prompt(&original.id, true).unwrap();
        vault.delete(&original.id).unwrap();
        vault.import(vec![legacy]).unwrap();
        assert_eq!(vault.load().unwrap().active.len(), 1);
    }

    #[test]
    fn favorite_update_keeps_body_and_custom_frontmatter() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("prompts")).unwrap();
        let path = vault.root.join("manual.md");
        fs::write(&path, "---\nowner: team\nfavorite: false\n---\n# Body\r\n").unwrap();
        let original = vault.load().unwrap().snapshot().prompts.pop().unwrap();

        vault.set_favorite(&original.id, true).unwrap();

        let updated = vault.load().unwrap().snapshot().prompts.pop().unwrap();
        assert!(updated.favorite);
        assert_eq!(updated.id, original.id);
        assert_eq!(updated.body, "# Body\r\n");
        assert!(fs::read_to_string(path).unwrap().contains("owner: team\n"));
    }

    #[test]
    fn existing_edit_does_not_resurrect_deleted_prompt_or_lose_a_favorite_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("prompts")).unwrap();
        let original = prompt();
        vault.save(original.clone(), None).unwrap();
        vault.set_favorite(&original.id, false).unwrap();
        let mut draft = original.clone();
        draft.title = "Edited after toggling favorite".into();
        vault.save(draft, Some(&original)).unwrap();
        assert!(!vault.load().unwrap().snapshot().prompts[0].favorite);

        vault.move_prompt(&original.id, true).unwrap();
        vault.delete(&original.id).unwrap();
        assert!(vault.save(original.clone(), Some(&original)).is_err());
        assert!(vault.load().unwrap().active.is_empty());
    }

    #[test]
    fn lists_manual_markdown_and_skips_invalid_frontmatter() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("prompts")).unwrap();
        fs::write(vault.root.join("manual.md"), "# Handwritten\r\n\r\nbody").unwrap();
        fs::write(
            vault.root.join("invalid.md"),
            "---\ninvalid: [\n---\n# Body",
        )
        .unwrap();
        let snapshot = vault.load().unwrap().snapshot();

        assert_eq!(snapshot.prompts.len(), 1);
        assert_eq!(snapshot.prompts[0].title, "Handwritten");
        assert_eq!(snapshot.prompts[0].body, "# Handwritten\r\n\r\nbody");
    }

    #[test]
    fn rejects_path_traversal_and_reserved_folder_names() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("prompts")).unwrap();
        for folder in [
            "../outside",
            "Inside/../../outside",
            ".trash",
            "C:\\outside",
            "/outside",
            "CON.txt",
        ] {
            assert!(vault.create_folder(folder).is_err(), "{folder}");
        }
        assert!(!dir.path().join("outside").exists());
    }

    #[cfg(unix)]
    #[test]
    fn does_not_scan_or_write_through_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("prompts")).unwrap();
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("external.md"), "# External").unwrap();
        std::os::unix::fs::symlink(&outside, vault.root.join("Writing")).unwrap();
        std::os::unix::fs::symlink(outside.join("external.md"), vault.root.join("external.md"))
            .unwrap();

        assert!(vault.load().unwrap().active.is_empty());
        assert!(vault.save(prompt(), None).is_err());
        assert!(!outside.join("Work").exists());
    }
}
