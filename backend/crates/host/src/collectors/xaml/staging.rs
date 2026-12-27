use std::{
    fs::{self, File, OpenOptions},
    io,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use windows::Win32::{
    Foundation::GENERIC_WRITE,
    Storage::FileSystem::{READ_CONTROL, WRITE_DAC},
};
use windows::core::GUID;
use xaml_bridge::PackageAccess;

const PREFIX: &str = "win_inspector_xaml_stream-";

struct CopyPath(PathBuf);

impl Drop for CopyPath {
    fn drop(&mut self) {
        // The target may still have the image mapped. Retry on a later connection.
        let _ = fs::remove_file(&self.0);
    }
}

pub(super) struct Module {
    // Drop the read handle before CopyPath tries to remove the file.
    _guard: File,
    path: CopyPath,
}

impl Module {
    pub(super) fn prepare(source: &Path, access: Option<&PackageAccess>) -> io::Result<Self> {
        let dir = std::env::temp_dir().join("win-inspector-xaml");
        fs::create_dir_all(&dir)?;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if fs::symlink_metadata(&dir)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        cleanup(&dir);
        Self::stage(source, &dir, access)
    }

    pub(super) fn stage(
        source: &Path,
        dir: &Path,
        access: Option<&PackageAccess>,
    ) -> io::Result<Self> {
        let mut input = File::open(source)?;
        let id = GUID::new().map_err(io::Error::other)?.to_u128();
        let path = dir.join(format!("{PREFIX}{id:032x}.dll"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).share_mode(0);
        if access.is_some() {
            options.access_mode(GENERIC_WRITE.0 | READ_CONTROL.0 | WRITE_DAC.0);
        }
        let output = options.open(&path)?;
        let path = CopyPath(path);
        let mut output = output;
        io::copy(&mut input, &mut output)?;
        if let Some(access) = access {
            access.share_copy(&output).map_err(io::Error::other)?;
        }
        drop(output);
        const FILE_SHARE_READ: u32 = 1;
        let guard = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path.0)?;
        Ok(Self {
            _guard: guard,
            path,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path.0
    }
}

fn cleanup(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_prefix(PREFIX)?.strip_suffix(".dll"))
        else {
            continue;
        };
        if id.len() == 32
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && entry.file_type().is_ok_and(|ty| ty.is_file())
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuild_and_cleanup_preserve_active_copies() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "inspector-test-{:032x}",
            GUID::new().unwrap().to_u128()
        ));
        fs::create_dir(&dir)?;
        let source = dir.join("win_inspector_xaml_stream.dll");
        fs::write(&source, b"first")?;
        let first = Module::stage(&source, &dir, None)?;
        fs::remove_file(&source)?;
        fs::write(&source, b"second")?;
        let second = Module::stage(&source, &dir, None)?;
        assert_ne!(first.path(), second.path());
        let old = first.path().to_owned();
        let loaded = OpenOptions::new().read(true).share_mode(1).open(&old)?;
        drop(first);
        cleanup(&dir);
        assert_eq!(fs::read(&old)?, b"first");
        drop(loaded);
        cleanup(&dir);
        assert!(!old.exists());
        assert_eq!(fs::read(second.path())?, b"second");
        drop(second);
        fs::remove_file(source)?;
        fs::remove_dir(dir)
    }
}
