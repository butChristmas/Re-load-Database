use std::fs::{File, OpenOptions};
use std::io;
use std::ops::{Deref, DerefMut};
use std::path::Path;

use fs4::FileExt;
#[cfg(unix)]
use std::ffi::CString;
#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;

#[cfg(windows)]
use windows_sys::Win32::Foundation::HANDLE;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetFileInformationByHandle, GetFileType, SetFileInformationByHandle,
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_INFO_BY_HANDLE_CLASS, FILE_TYPE_DISK,
};

pub(crate) struct LockedFile {
    file: File,
    #[cfg(unix)]
    created_identity: Option<UnixCreatedIdentity>,
    #[cfg(windows)]
    created_identity: Option<WindowsCreatedIdentity>,
}

#[cfg(unix)]
struct UnixCreatedIdentity {
    parent: File,
    name: CString,
    device: libc::dev_t,
    inode: libc::ino_t,
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WindowsCreatedIdentity {
    volume_serial: u32,
    file_index: u64,
}

/// Removes only the object represented by this still-open, newly created file.
///
/// Unix checks the name relative to the retained parent directory and then
/// calls `unlinkat`. Those two operations are not atomic against a process
/// with write access to the parent directory; callers must use a trusted
/// parent directory. Windows uses the file handle's delete disposition.
pub(crate) fn cleanup_created_file(
    created: LockedFile,
    error: io::Error,
    description: &str,
) -> io::Error {
    match delete_created_object(&created) {
        Ok(()) => error,
        Err(cleanup_error) => combine_cleanup_error(error, description, cleanup_error),
    }
}

fn combine_cleanup_error(
    error: io::Error,
    description: &str,
    cleanup_error: io::Error,
) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("{error}; failed to safely remove {description}: {cleanup_error}"),
    )
}

impl LockedFile {
    pub(crate) fn create_new(path: impl AsRef<Path>) -> io::Result<Self> {
        #[cfg(unix)]
        let file = create_unix_file(path.as_ref())?;
        #[cfg(windows)]
        let file = create_windows_file(path.as_ref())?;
        #[cfg(not(any(unix, windows)))]
        {
            let _ = path;
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "safe no-overwrite creation and handle-bound cleanup are unavailable",
            ));
        }

        if let Err(error) = validate_regular_target(&file) {
            return Err(cleanup_created_file(
                file,
                error,
                "non-regular newly created database file",
            ));
        }
        if let Err(error) = FileExt::try_lock(&file.file) {
            return Err(cleanup_created_file(
                file,
                io::Error::from(error),
                "newly created database file",
            ));
        }
        Ok(file)
    }

    pub(crate) fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        #[cfg(unix)]
        let file = {
            let mut options = OpenOptions::new();
            options.read(true).write(true);
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
            options.open(path)?
        };
        #[cfg(windows)]
        let file = {
            let mut options = OpenOptions::new();
            options.read(true).write(true);
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
            options.open(path)?
        };
        #[cfg(not(any(unix, windows)))]
        {
            let _ = path;
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "no-follow and regular-file validation is unavailable",
            ));
        }

        let file = Self {
            file,
            #[cfg(unix)]
            created_identity: None,
            #[cfg(windows)]
            created_identity: None,
        };
        validate_regular_target(&file)?;
        FileExt::try_lock(&file.file).map_err(io::Error::from)?;
        Ok(file)
    }
}

#[cfg(unix)]
fn create_unix_file(path: &Path) -> io::Result<LockedFile> {
    let name = path
        .file_name()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file name is required"))?;
    let parent_path = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let mut parent_options = OpenOptions::new();
    parent_options
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC);
    let parent = parent_options.open(parent_path)?;
    let name = CString::new(name.as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "file name contains NUL"))?;
    let descriptor = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }

    let file = unsafe { File::from_raw_fd(descriptor) };
    let metadata = match file.metadata() {
        Ok(metadata) => metadata,
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "created file identity could not be established; file was left in place: {error}"
                ),
            ));
        }
    };
    let identity = UnixCreatedIdentity {
        parent,
        name,
        device: metadata.dev(),
        inode: metadata.ino(),
    };

    Ok(LockedFile {
        file,
        created_identity: Some(identity),
    })
}

#[cfg(windows)]
fn create_windows_file(path: &Path) -> io::Result<LockedFile> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create_new(true)
        .access_mode(FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    let file = options.open(path)?;
    let identity = match windows_identity(&file) {
        Ok(identity) => identity,
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "created file identity could not be established; file was left in place: {error}"
                ),
            ));
        }
    };
    Ok(LockedFile {
        file,
        created_identity: Some(identity),
    })
}

#[cfg(unix)]
fn delete_created_object(file: &LockedFile) -> io::Result<()> {
    let identity = file.created_identity.as_ref().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "created-file identity is unavailable; path-only cleanup is forbidden",
        )
    })?;
    let mut current = std::mem::MaybeUninit::<libc::stat>::uninit();
    let result = unsafe {
        libc::fstatat(
            identity.parent.as_raw_fd(),
            identity.name.as_ptr(),
            current.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    let current = unsafe { current.assume_init() };
    if current.st_dev != identity.device || current.st_ino != identity.inode {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "created-file path no longer identifies the created file; replacement left untouched",
        ));
    }

    let result = unsafe { libc::unlinkat(identity.parent.as_raw_fd(), identity.name.as_ptr(), 0) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn delete_created_object(file: &LockedFile) -> io::Result<()> {
    let identity = file.created_identity.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "created-file identity is unavailable; path-only cleanup is forbidden",
        )
    })?;
    if windows_identity(&file.file)? != identity {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "open created-file handle identity changed; file was not marked for deletion",
        ));
    }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    let result = unsafe {
        SetFileInformationByHandle(
            file.file.as_raw_handle() as HANDLE,
            FileDispositionInfo as FILE_INFO_BY_HANDLE_CLASS,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn delete_created_object(_file: &LockedFile) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "handle-bound created-file cleanup is unavailable; path-only cleanup is forbidden",
    ))
}

#[cfg(windows)]
fn windows_identity(file: &File) -> io::Result<WindowsCreatedIdentity> {
    let handle = file.as_raw_handle() as HANDLE;
    let mut information = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    let result = unsafe { GetFileInformationByHandle(handle, information.as_mut_ptr()) };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    let information = unsafe { information.assume_init() };
    Ok(WindowsCreatedIdentity {
        volume_serial: information.dwVolumeSerialNumber,
        file_index: (u64::from(information.nFileIndexHigh) << 32)
            | u64::from(information.nFileIndexLow),
    })
}

fn invalid_target(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(unix)]
fn validate_regular_target(file: &LockedFile) -> io::Result<()> {
    let metadata = file.file.metadata()?;
    if !metadata.file_type().is_file() {
        return Err(invalid_target("database target is not a regular file"));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_regular_target(file: &LockedFile) -> io::Result<()> {
    let handle = file.file.as_raw_handle() as HANDLE;
    let file_type = unsafe { GetFileType(handle) };
    if file_type != FILE_TYPE_DISK {
        return Err(invalid_target("database target is not a regular disk file"));
    }

    let mut information = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    let result = unsafe { GetFileInformationByHandle(handle, information.as_mut_ptr()) };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    let information = unsafe { information.assume_init() };
    if information.dwFileAttributes
        & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE)
        != 0
    {
        return Err(invalid_target(
            "database target is a directory, device, or reparse point",
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn validate_regular_target(_file: &LockedFile) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "no-follow and regular-file validation is unavailable",
    ))
}

impl Deref for LockedFile {
    type Target = File;

    fn deref(&self) -> &Self::Target {
        &self.file
    }
}

impl DerefMut for LockedFile {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.file
    }
}

#[cfg(test)]
mod tests {
    use super::{cleanup_created_file, combine_cleanup_error, LockedFile};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

    fn test_path(label: &str) -> PathBuf {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "re-load-database-file-manager-{label}-{}-{id}.db",
            std::process::id()
        ))
    }

    fn assert_rejected_open(path: &Path) {
        LockedFile::open(path)
            .err()
            .expect("target must be rejected");
    }

    #[test]
    fn create_new_open_regular_file_and_preserve_no_overwrite() {
        let path = test_path("regular");
        let _ = std::fs::remove_file(&path);

        let created = LockedFile::create_new(&path).expect("regular file should be created");
        drop(created);
        let opened = LockedFile::open(&path).expect("regular file should be opened");
        drop(opened);

        let error = match LockedFile::create_new(&path) {
            Ok(_) => panic!("existing file must not be replaced"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        std::fs::remove_file(path).expect("test file cleanup");
    }

    #[test]
    fn cleanup_removes_the_created_file_and_preserves_original_error() {
        let path = test_path("cleanup-success");
        let created = LockedFile::create_new(&path).expect("create test file");
        let original = io_error(std::io::ErrorKind::InvalidData, "validation failed");
        let result = cleanup_created_file(created, original, "test file");

        assert_eq!(result.kind(), std::io::ErrorKind::InvalidData);
        assert!(result.to_string().contains("validation failed"));
        assert!(!path.exists());
    }

    #[test]
    fn path_replacement_is_never_removed_by_cleanup() {
        let path = test_path("replacement");
        let displaced = test_path("displaced");
        let created = LockedFile::create_new(&path).expect("create test file");
        std::fs::rename(&path, &displaced).expect("displace original file");
        std::fs::write(&path, b"replacement sentinel").expect("write replacement");

        let result = cleanup_created_file(
            created,
            io_error(std::io::ErrorKind::InvalidData, "validation failed"),
            "test file",
        );
        assert_eq!(
            std::fs::read(&path).expect("replacement remains"),
            b"replacement sentinel"
        );
        #[cfg(unix)]
        {
            assert!(result.to_string().contains("no longer identifies"));
            assert!(result.to_string().contains("validation failed"));
        }
        #[cfg(windows)]
        {
            assert_eq!(result.kind(), std::io::ErrorKind::InvalidData);
            assert!(result.to_string().contains("validation failed"));
        }
        std::fs::remove_file(path).expect("replacement cleanup");
        #[cfg(unix)]
        std::fs::remove_file(displaced).expect("displaced test file cleanup");
        #[cfg(windows)]
        assert!(
            !displaced.exists(),
            "handle-bound cleanup deleted old object"
        );
    }

    #[test]
    fn cleanup_error_keeps_original_error_kind_and_both_messages() {
        let result = combine_cleanup_error(
            io_error(std::io::ErrorKind::PermissionDenied, "original failure"),
            "staging file",
            io_error(std::io::ErrorKind::NotFound, "identity mismatch"),
        );
        assert_eq!(result.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(result.to_string().contains("original failure"));
        assert!(result.to_string().contains("staging file"));
        assert!(result.to_string().contains("identity mismatch"));
    }

    #[test]
    fn existing_directory_is_rejected() {
        let path = test_path("directory");
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("test directory");

        assert_rejected_open(&path);
        std::fs::remove_dir(path).expect("test directory cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn final_symlink_is_rejected_with_o_nofollow() {
        use std::os::unix::fs::symlink;

        let target = test_path("symlink-target");
        let link = test_path("symlink");
        std::fs::write(&target, b"not a database").expect("symlink target");
        symlink(&target, &link).expect("test symlink");

        assert_rejected_open(&link);
        std::fs::remove_file(link).expect("symlink cleanup");
        std::fs::remove_file(target).expect("target cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn cleanup_leaves_symlink_replacement_untouched() {
        use std::os::unix::fs::symlink;

        let path = test_path("symlink-replacement");
        let target = test_path("symlink-replacement-target");
        std::fs::write(&target, b"sentinel target").expect("write target");
        let created = LockedFile::create_new(&path).expect("create file");
        std::fs::remove_file(&path).expect("remove created name");
        symlink(&target, &path).expect("replace with symlink");

        let result = cleanup_created_file(
            created,
            io_error(std::io::ErrorKind::InvalidData, "validation failed"),
            "test file",
        );
        assert!(result.to_string().contains("no longer identifies"));
        assert!(std::fs::symlink_metadata(&path)
            .expect("replacement symlink remains")
            .file_type()
            .is_symlink());
        assert_eq!(
            std::fs::read(&target).expect("target remains"),
            b"sentinel target"
        );
        std::fs::remove_file(path).expect("symlink cleanup");
        std::fs::remove_file(target).expect("target cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn fifo_is_rejected_without_blocking_and_cleanup_preserves_fifo_replacement() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::FileTypeExt;

        let path = test_path("fifo");
        let _ = std::fs::remove_file(&path);
        let name = CString::new(path.as_os_str().as_bytes()).expect("NUL-free test path");
        let result = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
        assert_eq!(
            result,
            0,
            "mkfifo should succeed: {}",
            std::io::Error::last_os_error()
        );

        assert_rejected_open(&path);
        std::fs::remove_file(&path).expect("remove initial fifo");
        let created = LockedFile::create_new(&path).expect("create file");
        std::fs::remove_file(&path).expect("remove created name");
        let result = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
        assert_eq!(
            result,
            0,
            "mkfifo replacement should succeed: {}",
            std::io::Error::last_os_error()
        );

        let error = cleanup_created_file(
            created,
            io_error(std::io::ErrorKind::InvalidData, "validation failed"),
            "test file",
        );
        assert!(error.to_string().contains("no longer identifies"));
        assert!(std::fs::metadata(&path)
            .expect("FIFO replacement remains")
            .file_type()
            .is_fifo());
        std::fs::remove_file(path).expect("FIFO cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn newly_created_database_mode_is_0600() {
        use std::os::unix::fs::PermissionsExt;

        let path = test_path("mode");
        let _ = std::fs::remove_file(&path);
        let created = LockedFile::create_new(&path).expect("regular file should be created");
        drop(created);

        let mode = std::fs::metadata(&path)
            .expect("created metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        std::fs::remove_file(path).expect("test file cleanup");
    }

    #[cfg(windows)]
    #[test]
    fn final_file_symlink_is_rejected_and_cleanup_keeps_replacement() {
        use std::os::windows::fs::symlink_file;

        let target = test_path("symlink-target");
        let link = test_path("symlink");
        std::fs::write(&target, b"not a database").expect("symlink target");

        if let Err(error) = symlink_file(&target, &link) {
            std::fs::remove_file(&target).ok();
            if error.kind() == std::io::ErrorKind::PermissionDenied
                || error.raw_os_error() == Some(1314)
            {
                eprintln!(
                    "SKIP: Windows symlink cleanup assertions require the symlink privilege: {error}"
                );
                return;
            }
            panic!("failed to create Windows symlink test fixture: {error}");
        }
        assert_rejected_open(&link);
        std::fs::remove_file(&link).expect("remove initial symlink");

        let created = LockedFile::create_new(&link).expect("create file");
        std::fs::remove_file(&link).expect("remove created name");
        symlink_file(&target, &link).expect("replace with symlink");
        let error = cleanup_created_file(
            created,
            io_error(std::io::ErrorKind::InvalidData, "validation failed"),
            "test file",
        );
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(std::fs::symlink_metadata(&link)
            .expect("replacement symlink remains")
            .file_type()
            .is_symlink());
        assert_eq!(
            std::fs::read(&target).expect("target remains"),
            b"not a database"
        );
        std::fs::remove_file(link).expect("symlink cleanup");
        std::fs::remove_file(target).expect("target cleanup");
    }

    fn io_error(kind: std::io::ErrorKind, message: &str) -> std::io::Error {
        std::io::Error::new(kind, message)
    }
}
