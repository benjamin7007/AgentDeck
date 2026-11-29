//! Bounded, revision-checked local text IO. No agent path is supplied by the UI.
use super::model::{digest, validate_text, LIMIT};
use anyhow::{bail, Context, Result};
use std::fs::{File, Metadata};
use std::io::{Read, Write};
use std::path::{Component, Path};

pub const MISSING: &str = "missing";
#[derive(Clone)]
pub struct TextFile {
    pub text: String,
    pub revision: String,
    pub metadata: Option<Metadata>,
}
impl TextFile {
    fn missing() -> Self {
        Self {
            text: String::new(),
            revision: MISSING.into(),
            metadata: None,
        }
    }
}

fn regular(metadata: &Metadata) -> Result<()> {
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        bail!("PROFILE_UNSAFE_PATH: expected a regular unlinked file");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            bail!("PROFILE_UNSAFE_PATH: hard linked files are not writable targets");
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            bail!("PROFILE_UNSAFE_PATH: reparse point");
        }
    }
    Ok(())
}
fn same(left: &Metadata, right: &Metadata) -> bool {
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
fn decode(file: File) -> Result<TextFile> {
    let metadata = file.metadata()?;
    regular(&metadata)?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        if info.nNumberOfLinks != 1 {
            bail!("PROFILE_UNSAFE_PATH: hard linked files are not writable targets");
        }
    }
    let mut bytes = Vec::new();
    file.take((LIMIT + 1) as u64).read_to_end(&mut bytes)?;
    let text = String::from_utf8(bytes).context("PROFILE_INVALID: expected UTF-8 text")?;
    validate_text(&text)?;
    Ok(TextFile {
        revision: digest(text.as_bytes()),
        text,
        metadata: Some(metadata),
    })
}

#[cfg(unix)]
struct Parent {
    directory: File,
    leaf: std::ffi::OsString,
}
#[cfg(unix)]
fn parent(path: &Path, create: bool) -> Result<Parent> {
    use rustix::fs::{mkdirat, open, openat, Mode, OFlags};
    if !path.is_absolute() {
        bail!("PROFILE_UNSAFE_PATH: expected absolute path");
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut directory = File::from(open("/", flags, Mode::empty())?);
    let components: Vec<_> = path.components().collect();
    let Some(Component::Normal(leaf)) = components.last() else {
        bail!("PROFILE_UNSAFE_PATH: invalid filename");
    };
    for component in &components[..components.len() - 1] {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                if create {
                    match mkdirat(&directory, *name, Mode::RUSR | Mode::WUSR | Mode::XUSR) {
                        Ok(()) => {}
                        Err(error) if error == rustix::io::Errno::EXIST => {}
                        Err(error) => return Err(error.into()),
                    }
                }
                directory = File::from(openat(&directory, *name, flags, Mode::empty())?);
            }
            _ => bail!("PROFILE_UNSAFE_PATH: invalid parent component"),
        }
    }
    Ok(Parent {
        directory,
        leaf: leaf.to_os_string(),
    })
}

#[cfg(unix)]
pub fn read(path: &Path) -> Result<TextFile> {
    use rustix::fs::{openat, Mode, OFlags};
    let directory = match parent(path, false) {
        Ok(p) => p,
        Err(error)
            if error.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::NOENT) =>
        {
            return Ok(TextFile::missing())
        }
        Err(error) => return Err(error),
    };
    let file = match openat(
        &directory.directory,
        &directory.leaf,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    ) {
        Ok(file) => File::from(file),
        Err(error) if error == rustix::io::Errno::NOENT => return Ok(TextFile::missing()),
        Err(error) => return Err(error.into()),
    };
    decode(file)
}

#[cfg(unix)]
pub fn replace(path: &Path, expected: &str, content: &str) -> Result<()> {
    use rustix::fs::{
        openat, renameat, renameat_with, unlinkat, AtFlags, Mode, OFlags, RenameFlags,
    };
    validate_text(content)?;
    let original = read(path)?;
    if original.revision != expected {
        bail!("PROFILE_CONFLICT: file changed; inspect it again");
    }
    let directory = parent(path, true)?;
    if original.metadata.is_some() {
        let access = File::from(openat(
            &directory.directory,
            &directory.leaf,
            OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )?);
        regular(&access.metadata()?)?;
        if !same(original.metadata.as_ref().unwrap(), &access.metadata()?) {
            bail!("PROFILE_CONFLICT: file was replaced");
        }
    }
    let name = format!(".agentdeck-context-{}.tmp", uuid::Uuid::new_v4());
    let mut temporary = File::from(openat(
        &directory.directory,
        name.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    let result = (|| -> Result<()> {
        temporary.write_all(content.as_bytes())?;
        if let Some(meta) = &original.metadata {
            temporary.set_permissions(meta.permissions())?;
        }
        temporary.sync_all()?;
        let fresh_parent = parent(path, false)?;
        if !same(
            &directory.directory.metadata()?,
            &fresh_parent.directory.metadata()?,
        ) {
            bail!("PROFILE_CONFLICT: parent directory changed");
        }
        let current = read(path)?;
        if current.revision != expected
            || match (&original.metadata, &current.metadata) {
                (Some(a), Some(b)) => !same(a, b),
                (None, None) => false,
                _ => true,
            }
        {
            bail!("PROFILE_CONFLICT: file changed during write");
        }
        if original.metadata.is_none() {
            renameat_with(
                &directory.directory,
                name.as_str(),
                &directory.directory,
                &directory.leaf,
                RenameFlags::NOREPLACE,
            )?;
        } else {
            renameat(
                &directory.directory,
                name.as_str(),
                &directory.directory,
                &directory.leaf,
            )?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = unlinkat(&directory.directory, name.as_str(), AtFlags::empty());
    }
    result
}

#[cfg(not(unix))]
fn checked(path: &Path, create: bool) -> Result<Vec<File>> {
    let mut held = Vec::new();
    if !path.is_absolute() {
        bail!("PROFILE_UNSAFE_PATH: expected absolute path");
    }
    let mut current = std::path::PathBuf::new();
    for component in path.parent().context("invalid target")?.components() {
        if matches!(component, Component::ParentDir | Component::CurDir) {
            bail!("PROFILE_UNSAFE_PATH");
        }
        current.push(component);
        #[cfg(windows)]
        if matches!(component, Component::Prefix(_)) {
            continue;
        }
        if create && !current.exists() {
            std::fs::create_dir(&current)?;
        }
        #[cfg(windows)]
        let handle = {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            };
            // Deny delete sharing on every ancestor until the operation ends.
            // Holding these handles prevents a directory/junction swap between checks and rename.
            File::options()
                .access_mode(0)
                .share_mode(3)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&current)?
        };
        #[cfg(windows)]
        let meta = handle.metadata()?;
        #[cfg(not(windows))]
        let meta = std::fs::symlink_metadata(&current)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            bail!("PROFILE_UNSAFE_PATH");
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                bail!("PROFILE_UNSAFE_PATH");
            }
        }
        #[cfg(windows)]
        held.push(handle);
    }
    Ok(held)
}
#[cfg(not(unix))]
pub fn read(path: &Path) -> Result<TextFile> {
    let _parents = match checked(path, false) {
        Ok(parents) => parents,
        Err(error) => {
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                return Ok(TextFile::missing());
            }
            return Err(error);
        }
    };
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            regular(&meta)?;
            #[cfg(windows)]
            let opened = {
                use std::os::windows::fs::OpenOptionsExt;
                use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
                File::options()
                    .read(true)
                    .share_mode(3)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(path)?
            };
            #[cfg(not(windows))]
            let opened = File::open(path)?;
            let result = decode(opened)?;
            if !same(&meta, result.metadata.as_ref().unwrap()) {
                bail!("PROFILE_CONFLICT");
            }
            Ok(result)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(TextFile::missing()),
        Err(error) => Err(error.into()),
    }
}
#[cfg(not(unix))]
pub fn replace(path: &Path, expected: &str, content: &str) -> Result<()> {
    validate_text(content)?;
    let original = read(path)?;
    if original.revision != expected {
        bail!("PROFILE_CONFLICT");
    }
    let _parents = checked(path, true)?;
    if original.metadata.is_some() {
        File::options().write(true).open(path)?;
    }
    let parent = path.parent().context("invalid target")?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(content.as_bytes())?;
    if let Some(meta) = &original.metadata {
        temp.as_file().set_permissions(meta.permissions())?;
    }
    temp.as_file().sync_all()?;
    let _rechecked = checked(path, false)?;
    let current = read(path)?;
    if current.revision != expected
        || match (&original.metadata, &current.metadata) {
            (Some(a), Some(b)) => !same(a, b),
            (None, None) => false,
            _ => true,
        }
    {
        bail!("PROFILE_CONFLICT");
    }
    if original.metadata.is_none() {
        temp.persist_noclobber(path).map_err(|e| e.error)?;
    } else {
        temp.persist(path).map_err(|e| e.error)?;
    }
    Ok(())
}

pub fn ensure_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        let _ = parent(&path.join(".directory-check"), true)?;
    }
    #[cfg(not(unix))]
    {
        checked(&path.join(".directory-check"), true)?;
    }
    Ok(())
}

/// Remove only the checked directory entry; never follow a final link.
pub fn remove(path: &Path, expected: &str) -> Result<()> {
    let current = read(path)?;
    if current.revision != expected {
        bail!("PROFILE_CONFLICT: file changed before removal");
    }
    if current.metadata.is_none() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        let held = parent(path, false)?;
        let fresh = read(path)?;
        if fresh.revision != expected {
            bail!("PROFILE_CONFLICT: file changed before removal");
        }
        rustix::fs::unlinkat(&held.directory, &held.leaf, rustix::fs::AtFlags::empty())?;
    }
    #[cfg(not(unix))]
    {
        let _parents = checked(path, false)?;
        let fresh = read(path)?;
        if fresh.revision != expected {
            bail!("PROFILE_CONFLICT: file changed before removal");
        }
        std::fs::remove_file(path)?;
    }
    Ok(())
}
