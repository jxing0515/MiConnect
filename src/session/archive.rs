use super::*;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};
use tempfile::TempDir;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FileDispositionInfo, GetFileInformationByHandle,
    SetFileInformationByHandle,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub(super) struct Prepared {
    directory: TempDir,
    pub path: PathBuf,
}
impl Prepared {
    pub(super) fn persist(self) -> PathBuf {
        let path = self.path;
        let _ = self.directory.keep();
        path
    }
}
#[derive(Default)]
pub(super) struct Preparation(AtomicU8);
impl Preparation {
    const OPEN: u8 = 0;
    const CANCELLED: u8 = 1;
    const CLOSED: u8 = 2;
    pub fn is_open(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::OPEN
    }
    pub fn cancel(&self) -> bool {
        self.0
            .compare_exchange(
                Self::OPEN,
                Self::CANCELLED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::CANCELLED
    }
    pub fn close(&self) -> bool {
        self.0
            .compare_exchange(
                Self::OPEN,
                Self::CLOSED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
}
#[derive(Default)]
pub(super) struct Cancel(pub Arc<Preparation>);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
fn check_cancel(cancel: &Preparation) -> Result<()> {
    ensure!(!cancel.cancelled(), "已取消打包");
    Ok(())
}
fn checked_metadata(path: &Path) -> Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "不能打包链接或重解析点"
    );
    Ok(metadata)
}
fn name(path: &Path) -> Result<String> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("请选择具体文件或文件夹")?;
    ensure!(
        !name.is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\\']),
        "文件名无效"
    );
    Ok(name.into())
}
pub(super) fn needs_archive(paths: &[PathBuf]) -> bool {
    paths.first().is_some_and(|first| {
        paths
            .iter()
            .any(|p| p.is_dir() || p.parent() != first.parent())
    })
}
pub(super) async fn prepare(
    paths: Arc<[PathBuf]>,
    flag: Arc<Preparation>,
    progress: impl FnMut(usize, u64) + Send + 'static,
) -> Result<Option<Prepared>> {
    tokio::task::spawn_blocking(move || {
        let first = paths.first().context("请选择文件或文件夹")?;
        for path in paths.iter() {
            check_cancel(&flag)?;
            ensure!(
                path.is_absolute() && path.to_str().is_some(),
                "文件路径无效"
            );
            let metadata = path
                .metadata()
                .with_context(|| format!("无法读取“{}”，请检查文件是否仍存在", path.display()))?;
            if metadata.is_dir() || path.parent() != first.parent() {
                return create(&paths, &flag, progress).map(Some);
            }
            ensure!(metadata.is_file(), "“{}”不是普通文件", path.display());
        }
        Ok(None)
    })
    .await?
}
fn create(
    paths: &[PathBuf],
    cancel: &Preparation,
    mut progress: impl FnMut(usize, u64),
) -> Result<Prepared> {
    progress(0, 0);
    ensure!(!paths.is_empty(), "请选择文件或文件夹");
    let mut names = HashSet::new();
    let mut entries = Vec::new();
    for path in paths {
        check_cancel(cancel)?;
        ensure!(path.is_absolute(), "请选择绝对路径");
        let name = name(path)?;
        ensure!(
            names.insert(name.to_lowercase()),
            "选取项目包含同名文件或文件夹“{name}”，请分开发送"
        );
        checked_metadata(path).with_context(|| format!("无法打包“{name}”"))?;
        entries.push((path.clone(), name));
    }
    let directory = tempfile::Builder::new()
        .prefix("XiaomiConnect-Send-")
        .tempdir()?;
    let absolute = directory.path().canonicalize()?;
    for (source, _) in &entries {
        check_cancel(cancel)?;
        ensure!(
            !absolute.starts_with(source.canonicalize()?),
            "所选目录包含打包临时目录"
        );
    }
    let unique = directory
        .path()
        .file_name()
        .and_then(|v| v.to_str())
        .context("临时目录")?;
    let path = directory.path().join(format!("{unique}.zip"));
    let mut zip = ZipWriter::new(File::create(&path)?);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .large_file(true);
    let mut buffer = vec![0u8; 1024 * 1024];
    let (mut files, mut bytes) = (0, 0);
    while let Some((source, entry)) = entries.pop() {
        check_cancel(cancel)?;
        let metadata = checked_metadata(&source).with_context(|| format!("无法打包“{entry}”"))?;
        if metadata.is_dir() {
            zip.add_directory(format!("{entry}/"), options)?;
            for child in fs::read_dir(&source)? {
                check_cancel(cancel)?;
                let path = child?.path();
                let child_name = name(&path)?;
                entries.push((path, format!("{entry}/{child_name}")));
            }
        } else {
            ensure!(metadata.is_file(), "所选项目不是普通文件");
            let mut file = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&source)
                .with_context(|| format!("无法读取“{entry}”，请检查权限或等待文件写入完成"))?;
            ensure!(
                file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
                "文件已变为链接"
            );
            zip.start_file(entry, options)?;
            loop {
                check_cancel(cancel)?;
                let count = file.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                zip.write_all(&buffer[..count])?;
                bytes += count as u64;
                progress(files, bytes);
            }
            files += 1;
            progress(files, bytes);
        }
    }
    zip.finish()?.sync_all()?;
    check_cancel(cancel)?;
    Ok(Prepared { directory, path })
}
fn identity(file: &File) -> std::io::Result<(u32, u32, u32)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

fn delete_zip(path: &Path, original: &File) -> Result<()> {
    let file = OpenOptions::new()
        .access_mode(DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    ensure!(identity(&file)? == identity(original)?, "临时文件已被替换");
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

pub(super) fn remove(path: &Path) -> Result<()> {
    let parent = path.parent().context("archive parent")?;
    let directory = parent
        .file_name()
        .and_then(|v| v.to_str())
        .context("archive directory")?;
    ensure!(
        directory.starts_with("XiaomiConnect-Send-")
            && path.file_name().and_then(|v| v.to_str())
                == Some(format!("{directory}.zip").as_str()),
        "不是本程序的临时打包文件"
    );
    checked_metadata(parent)?;
    let original = OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    ensure!(
        original.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "临时文件不能是链接"
    );
    let busy = |e: &anyhow::Error| {
        e.downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.raw_os_error() == Some(32))
    };
    if let Err(error) = delete_zip(path, &original) {
        if !busy(&error) {
            return Err(error);
        }
        let path = path.to_owned();
        tokio::runtime::Handle::try_current()?.spawn(async move {
            for delay in [100, 300, 1000, 3000, 5000] {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                let parent = path.parent().unwrap();
                if checked_metadata(parent).is_err() {
                    return;
                }
                match delete_zip(&path, &original) {
                    Err(e) if busy(&e) => continue,
                    Err(_) => return,
                    Ok(()) => {
                        drop(original);
                        let _ = fs::remove_dir(parent);
                        return;
                    }
                }
            }
        });
        return Ok(());
    }
    drop(original);
    fs::remove_dir(parent)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cleanup_retries_a_locked_zip_without_deleting_a_replacement() -> Result<()> {
        for replace in [false, true] {
            let dir = tempfile::Builder::new()
                .prefix("XiaomiConnect-Send-")
                .tempdir()?;
            let path = dir.path().join(format!(
                "{}.zip",
                dir.path().file_name().unwrap().to_string_lossy()
            ));
            fs::write(&path, b"zip")?;
            let lock = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&path)?;
            remove(&path)?;
            assert!(path.exists());
            drop(lock);
            if replace {
                fs::rename(&path, dir.path().join("moved.zip"))?;
                fs::write(&path, b"replacement")?;
            }
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            if replace {
                assert_eq!(fs::read(&path)?, b"replacement");
            } else {
                assert!(!dir.path().exists());
            }
        }
        Ok(())
    }
    #[test]
    fn archive_supports_folders_and_mixed_locations() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path().join("folder");
        fs::create_dir(&folder)?;
        fs::create_dir(folder.join("empty"))?;
        fs::write(folder.join("nested.txt"), b"abc")?;
        let other = temp.path().join("other.txt");
        fs::write(&other, b"def")?;
        let paths = vec![folder, other];
        let mut totals = (0, 0);
        let prepared = create(&paths, &Preparation::default(), |files, bytes| {
            totals = (files, bytes)
        })?;
        assert_eq!(totals, (2, 6));
        let stop = Preparation::default();
        let cancelled = create(&paths, &stop, |_, bytes| {
            if bytes > 0 {
                stop.cancel();
            }
        });
        assert!(cancelled.err().unwrap().to_string().contains("已取消"));
        let mut archive = zip::ZipArchive::new(File::open(&prepared.path)?)?;
        assert!(archive.by_name("folder/empty/")?.is_dir());
        let mut data = String::new();
        archive
            .by_name("folder/nested.txt")?
            .read_to_string(&mut data)?;
        assert_eq!(data, "abc");
        drop(archive);
        let path = prepared.persist();
        remove(&path)?;
        assert!(!path.exists());
        Ok(())
    }
}
