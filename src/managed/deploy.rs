//! Runtime maintenance only. Normal tray startup stays on native SCM.
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::{
    io::Write,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
};
use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};

const SCRIPT: &str = include_str!("../../scripts/Manage-Runtime.ps1");
const MARKER: &str = ".xiaomiconnect-runtime.json";

const BUNDLED_STORE: [&str; 4] = [
    "PcyybAssistant.exe",
    "pcyyb_sdk_dll.dll",
    "AndrowsInstaller.exe",
    "androws_logo.png",
];

fn store_member(name: &str) -> bool {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or_default();
    BUNDLED_STORE
        .iter()
        .any(|file| leaf.eq_ignore_ascii_case(file))
}

pub(crate) fn check_runtime(root: &Path) -> Result<()> {
    for dir in [root.to_owned(), root.join("MiSmartShare")] {
        for name in BUNDLED_STORE {
            ensure!(
                !dir.join(name).try_exists()?,
                "当前运行时含应用宝组件，已阻止启动。请先修复自管运行时。"
            );
        }
    }
    Ok(())
}

fn safe_member(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(':')
        && name.split(['/', '\\']).all(|s| {
            !s.is_empty()
                && !s.ends_with(['.', ' '])
                && Path::new(s)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
        })
}

/// Expand only the known parts into their fixed subdirectories of a fresh staging area.
pub fn unpack(packed: &Path, folder: &Path) -> Result<()> {
    use sevenz_rust2::{ArchiveReader, Password};
    use std::{fs, os::windows::fs::MetadataExt};
    let stage = packed.parent().context("missing stage")?;
    let id = stage
        .file_name()
        .and_then(|s| s.to_str())
        .context("stage name")?;
    let token = id
        .strip_prefix(".stage-")
        .or_else(|| id.strip_prefix("XiaomiConnect-verify-"))
        .context("unexpected stage")?;
    ensure!(
        packed.is_absolute() && token.len() == 32 && token.bytes().all(|x| x.is_ascii_hexdigit()),
        "invalid stage"
    );
    let file = packed
        .file_name()
        .and_then(|s| s.to_str())
        .context("missing part")?;
    let relative = folder.strip_prefix(stage)?;
    ensure!(
        matches!(
            (file, relative.to_str()),
            ("main.7z", Some("files" | r"files\MiService"))
                | ("shellExt.7z", Some(r"files\MiSmartShare"))
                | ("dependences.7z", Some(""))
                | ("vc2015.7z", Some(r"files\MiService"))
        ),
        "unexpected part or destination"
    );
    for dir in folder.ancestors() {
        ensure!(
            fs::symlink_metadata(dir)?.file_attributes() & 0x400 == 0,
            "linked destination"
        );
    }
    let mut reader = ArchiveReader::open(packed, Password::empty())?;
    let mut remaining = 8u64 << 30;
    reader.for_each_entries(|entry, data| {
        let name = entry.name.trim_end_matches(['/', '\\']);
        if entry.is_anti_item
            || !safe_member(name)
            || entry.windows_attributes & 0x400 != 0
            || entry.size > remaining
        {
            return Err(io::Error::other(format!("invalid archive member {}", entry.name)).into());
        }
        remaining -= entry.size;
        if !entry.is_directory
            && (store_member(name) || (file == "dependences.7z" && name != "MiService2_Setup.exe"))
        {
            // Consume skipped members as well, including members of a solid 7z block.
            if io::copy(data, &mut io::sink())? != entry.size {
                return Err(io::Error::other("truncated optional member").into());
            }
            return Ok(true);
        }
        let path = folder.join(name);
        let parent = if entry.is_directory {
            path.as_path()
        } else {
            path.parent().unwrap()
        };
        let mut dir = folder.to_owned();
        for part in parent.strip_prefix(folder).map_err(io::Error::other)? {
            dir.push(part);
            if let Err(e) = fs::create_dir(&dir)
                && e.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(e.into());
            }
            let meta = fs::symlink_metadata(&dir)?;
            if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
                return Err(io::Error::other("invalid directory").into());
            }
        }
        if !entry.is_directory {
            let mut dest = fs::File::create_new(&path)
                .map_err(|e| io::Error::new(e.kind(), format!("{name}: {e}")))?;
            if io::copy(data, &mut dest)? != entry.size {
                return Err(io::Error::other("truncated member").into());
            }
        }
        Ok(true)
    })?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Fresh,
    Owned,
    External,
    Conflict,
}

pub struct State {
    pub mode: Mode,
    pub account: Account,
    pub store_blocked: bool,
    pub blocked_services: Vec<&'static str>,
    pub automatic_services: Vec<&'static str>,
    pub registered: usize,
    pub ready: bool,
    pub root: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Account {
    Missing,
    Managed,
    External,
    Conflict,
}

pub(super) fn owns_account() -> Result<bool> {
    let bytes = std::fs::read(Path::new(ROOTS[0]).join(MARKER))?;
    let record: serde_json::Value =
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))?;
    ensure!(
        record["Owner"] == "XiaomiConnect" && record["Version"] == "6.0.2.47",
        "无效的安装记录"
    );
    record["Account"].as_bool().context("账号组件清单无效")
}

fn record_start(
    name: &'static str,
    start: Option<u32>,
    blocked: &mut Vec<&'static str>,
    automatic: &mut Vec<&'static str>,
) {
    match start {
        Some(3) => (),
        Some(2) => automatic.push(name),
        _ => blocked.push(name),
    }
}

fn account_state(
    owned: Option<bool>,
    registration: Option<(String, Option<u32>)>,
    blocked: &mut Vec<&'static str>,
    automatic: &mut Vec<&'static str>,
    is_file: impl FnOnce(&Path) -> bool,
) -> Account {
    let Some((image, start)) = registration else {
        return Account::Missing;
    };
    let path = Path::new(image.trim().trim_matches('"'));
    let ours = image
        .trim()
        .eq_ignore_ascii_case(&expected_image_path(ROOTS[0], &ACCOUNT));
    if owned != Some(ours) {
        return Account::Conflict;
    }
    if ours {
        record_start(ACCOUNT.name, start, blocked, automatic);
    }
    if !matches!(start, Some(2 | 3))
        || !path.is_absolute()
        || !path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("MiService.exe"))
    {
        return Account::Conflict;
    }
    if ours {
        return if is_file(path) {
            Account::Managed
        } else {
            Account::Missing
        };
    }
    if path.starts_with(ROOTS[0]) || !is_file(path) {
        Account::Conflict
    } else {
        Account::External
    }
}

#[test]
fn account_start_rules_only_apply_to_registered_owned_accounts() {
    let ours = expected_image_path(ROOTS[0], &ACCOUNT);
    let external = r#""C:\external\MiService.exe""#;
    for (owned, image, start, exists, expected, blocked, automatic) in [
        (
            true,
            ours.as_str(),
            Some(2),
            true,
            Account::Managed,
            false,
            true,
        ),
        (true, &ours, Some(2), false, Account::Missing, false, true),
        (true, &ours, Some(3), false, Account::Missing, false, false),
        (true, &ours, Some(4), true, Account::Conflict, true, false),
        (true, &ours, None, true, Account::Conflict, true, false),
        (
            false,
            external,
            Some(2),
            true,
            Account::External,
            false,
            false,
        ),
        (
            false,
            external,
            Some(4),
            true,
            Account::Conflict,
            false,
            false,
        ),
        (false, &ours, Some(2), true, Account::Conflict, false, false),
    ] {
        let (mut bad, mut auto) = (vec![], vec![]);
        assert_eq!(
            account_state(
                Some(owned),
                Some((image.into(), start)),
                &mut bad,
                &mut auto,
                |_| exists
            ),
            expected
        );
        assert_eq!(bad.contains(&ACCOUNT.name), blocked);
        assert_eq!(auto.contains(&ACCOUNT.name), automatic);
    }
}

fn driver_store_contains(repository: &Path, inf: &str) -> bool {
    let prefix = format!("{}_amd64_", inf.to_ascii_lowercase());
    std::fs::read_dir(repository)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with(&prefix)
                && entry.path().join(inf).is_file()
        })
}

pub fn dependency_notes() -> Vec<String> {
    let hive = RegKey::predef(HKEY_LOCAL_MACHINE);
    let dotnet = hive
        .open_subkey(r"SOFTWARE\dotnet\Setup\InstalledVersions\x64")
        .and_then(|k| k.get_value::<String, _>("InstallLocation"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files\dotnet"));
    let repository = Path::new(r"C:\Windows\System32\DriverStore\FileRepository");
    optional_notes(&dotnet, |service| match service {
        "XiaomiBusEnumerator" => hive
            .open_subkey(r"SYSTEM\CurrentControlSet\Services\XiaomiBusEnumerator")
            .and_then(|k| k.get_value::<u32, _>("Start"))
            .is_ok_and(|v| v < 4),
        "VirtualAudio" => driver_store_contains(repository, "VirtualAudio.inf"),
        "VirtualHID" => driver_store_contains(repository, "VirtualHID.inf"),
        "VirtualCamera" => driver_store_contains(repository, "virtualcamera.inf"),
        "VirtualDisplayDriver" => driver_store_contains(repository, "VirtualDisplayDriver.inf"),
        _ => false,
    })
}

fn optional_notes(dotnet: &Path, detected: impl Fn(&str) -> bool) -> Vec<String> {
    let mut notes = Vec::new();
    let mut missing = Vec::new();
    for (service, label) in [
        ("XiaomiBusEnumerator", "虚拟总线"),
        ("VirtualAudio", "音频"),
        ("VirtualHID", "键鼠"),
        ("VirtualCamera", "摄像头"),
        ("VirtualDisplayDriver", "扩展显示"),
    ] {
        if !detected(service) {
            missing.push(label);
        }
    }
    if !missing.is_empty() {
        notes.push(format!(
            "未检测到以下虚拟驱动：{}。可通过原厂修复，或修复 MiConnect 自管运行时补齐。",
            missing.join("、")
        ));
    }
    if !std::fs::read_dir(dotnet.join(r"shared\Microsoft.WindowsDesktop.App"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|d| {
            d.file_name()
                .to_string_lossy()
                .strip_prefix("8.0.")
                .is_some_and(|v| v.parse::<u32>().is_ok())
                && d.path().join("PresentationFramework.dll").is_file()
        })
    {
        notes.push("未检测到 .NET 8 桌面运行库 (x64)，原厂剪贴板组件可能无法启动。".into());
    }
    notes
}

fn classify(paths: &[Option<String>], marker: bool, occupied: bool) -> Mode {
    if paths.iter().all(Option::is_none) && !occupied && !marker {
        return Mode::Fresh;
    }
    let matches = |root: &str, partial: bool| {
        paths.iter().zip(SPECS.iter()).all(|(p, s)| match p {
            None => partial,
            Some(v) => v.trim().eq_ignore_ascii_case(&expected_image_path(root, s)),
        })
    };
    if marker && matches(ROOTS[0], true) {
        Mode::Owned
    } else if !marker && ROOTS[1..].iter().any(|root| matches(root, false)) {
        Mode::External
    } else {
        Mode::Conflict
    }
}

fn service_registrations(
    mut read: impl FnMut(&str) -> Option<(String, Option<u32>)>,
) -> (
    [Option<String>; SPECS.len()],
    Vec<&'static str>,
    Vec<&'static str>,
) {
    let mut blocked = Vec::new();
    let mut automatic = Vec::new();
    let paths = SPECS.map(|s| {
        let (path, start) = read(s.name)?;
        record_start(s.name, start, &mut blocked, &mut automatic);
        Some(path)
    });
    (paths, blocked, automatic)
}

#[test]
fn disabled_services_block_launch_without_changing_runtime_ownership() {
    for (root, owned, mode) in [
        (ROOTS[0], true, Mode::Owned),
        (ROOTS[1], false, Mode::External),
    ] {
        for start in [None, Some(4), Some(0), Some(2), Some(3)] {
            let (paths, blocked, automatic) = service_registrations(|name| {
                let spec = SPECS.iter().find(|s| s.name == name).unwrap();
                Some((
                    expected_image_path(root, spec),
                    if name == "MAFSvr" { start } else { Some(3) },
                ))
            });
            assert_eq!(classify(&paths, owned, owned), mode);
            assert_eq!(automatic.contains(&"MAFSvr"), start == Some(2));
            if matches!(start, Some(2 | 3)) {
                assert!(blocked.is_empty());
            } else {
                assert_eq!(blocked, ["MAFSvr"]);
            }
        }
    }
    let (paths, blocked, automatic) = service_registrations(|_| None);
    assert!(automatic.is_empty());
    assert_eq!(classify(&paths, false, false), Mode::Fresh);
    assert!(blocked.is_empty());
}

pub fn inspect() -> State {
    let hive = RegKey::predef(HKEY_LOCAL_MACHINE);
    let read =
        |name: &str| match hive.open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{name}")) {
            Ok(k) => Some((
                k.get_value::<String, _>("ImagePath").unwrap_or_default(),
                k.get_value::<u32, _>("Start").ok(),
            )),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => Some((String::new(), None)),
        };
    let (paths, mut blocked_services, mut automatic_services) = service_registrations(read);
    let local = Path::new(ROOTS[0]);
    let mode = classify(
        &paths,
        local.join(MARKER).is_file(),
        local.try_exists().unwrap_or(true),
    );
    let registered = paths.iter().flatten().count();
    let root = match mode {
        Mode::Owned => Some(ROOTS[0]),
        Mode::External => paths[0].as_deref().and_then(resolve_runtime),
        _ => None,
    };
    let store_blocked = root.is_some_and(|r| check_runtime(Path::new(r)).is_err());
    let owned = if mode == Mode::Owned {
        owns_account().ok()
    } else {
        Some(false)
    };
    let account = account_state(
        owned,
        read(ACCOUNT.name),
        &mut blocked_services,
        &mut automatic_services,
        Path::is_file,
    );
    let ready = !store_blocked
        && blocked_services.is_empty()
        && (mode != Mode::Owned || matches!(account, Account::Managed | Account::External))
        && registered == SPECS.len()
        && root.is_some_and(|r| {
            let dir = Path::new(r);
            dir.join(HOST_FILE).is_file()
                && dir.join("XiaomiHost.exe").is_file()
                && SPECS.iter().all(|s| dir.join(s.relative).is_file())
        });
    State {
        mode,
        account,
        store_blocked,
        blocked_services,
        automatic_services,
        registered,
        ready,
        root,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Task {
    Status,
    Download,
    Verify,
    SelfTest,
    Install,
    Repair,
    Uninstall,
    FullUninstall,
}
impl Task {
    pub fn check(self, state: &State) -> Result<()> {
        ensure!(self.allowed(state.mode), "部署状态已变化，请重新检查");
        if self.changes() && state.mode == Mode::Owned {
            ensure!(
                state.blocked_services.is_empty(),
                "请先检查服务启动配置：{}",
                state.blocked_services.join("、")
            );
            ensure!(
                state.automatic_services.is_empty(),
                "自管服务须为手动启动才能修复或卸载：{}",
                state.automatic_services.join("、")
            );
        }
        if matches!(self, Self::Install | Self::Repair) {
            ensure!(
                state.account != Account::Conflict,
                "MiService 已禁用、路径异常或归属冲突，请先修复原账号服务。"
            );
        }
        Ok(())
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Status => "检查运行时",
            Self::Download => "下载原厂包",
            Self::Verify => "校验安装包",
            Self::SelfTest => "模拟自测",
            Self::Install => "安装运行时",
            Self::Repair => "修复运行时",
            Self::Uninstall => "卸载运行时",
            Self::FullUninstall => "卸载 MiConnect",
        }
    }
    fn changes(self) -> bool {
        matches!(
            self,
            Self::Install | Self::Repair | Self::Uninstall | Self::FullUninstall
        )
    }
    pub fn allowed(self, mode: Mode) -> bool {
        match self {
            Self::Install => mode == Mode::Fresh,
            Self::Repair | Self::Uninstall | Self::FullUninstall => mode == Mode::Owned,
            _ => true,
        }
    }
}

// The command text is fixed. File names are data, never interpolated into PowerShell.
const RUN: &str = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
try {
  $stream=[IO.StreamReader]::new([Console]::OpenStandardInput(),[Text.Encoding]::UTF8)
  $maintenance=[ScriptBlock]::Create($stream.ReadToEnd())
  & $maintenance -Action $env:XC_TASK -Package $env:XC_PACKAGE -Account:($env:XC_ACCOUNT -eq '1') -MaintenancePids ([int[]]($env:XC_PIDS -split ',')) -Extractor $env:XC_EXTRACTOR -Confirm:$false
} catch [OperationCanceledException] {
  if ($env:XC_TASK -eq 'Download') {exit 1223}
  [Console]::Error.WriteLine($_.Exception.Message); exit 1
} catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }
"#;
fn download_status(line: &str) -> Option<String> {
    if line == "XC_VERIFY" {
        return Some("下载完成，正在校验签名和版本…".into());
    }
    let (bytes, total) = line.strip_prefix("XC_BYTES ")?.split_once(' ')?;
    let bytes = bytes.parse::<u64>().ok()?;
    let total = total.parse::<i64>().ok()?;
    let mib = bytes as f64 / 1048576.;
    Some(if total > 0 {
        format!(
            "已下载 {mib:.1} / {:.1} MiB · {:.0}%",
            total as f64 / 1048576.,
            100. * bytes as f64 / total as f64
        )
    } else {
        format!("已下载 {mib:.1} MiB")
    })
}

pub fn download(ticket: &Path, progress: async_channel::Sender<String>) -> Result<String> {
    execute(
        Task::Download,
        None,
        false,
        std::process::id(),
        Some((ticket, progress)),
    )
}

fn execute(
    task: Task,
    package: Option<&Path>,
    account: bool,
    parent: u32,
    download: Option<(&Path, async_channel::Sender<String>)>,
) -> Result<String> {
    let mut cmd = Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    cmd.current_dir(r"C:\Windows\System32")
        .creation_flags(0x08000000)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", RUN])
        .env("XC_TASK", format!("{task:?}"))
        .env("XC_EXTRACTOR", std::env::current_exe()?)
        .env("XC_PACKAGE", package.unwrap_or(Path::new("")))
        .env("XC_ACCOUNT", if account { "1" } else { "0" })
        .env("XC_PIDS", format!("{parent},{}", std::process::id()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.env(
        "PSModulePath",
        r"C:\Windows\System32\WindowsPowerShell\v1.0\Modules",
    );
    cmd.env_remove("XC_DOWNLOAD_TICKET");
    if let Some((ticket, _)) = &download {
        cmd.env("XC_DOWNLOAD_TICKET", ticket);
    }
    let mut child = cmd.spawn().context("无法打开 Windows PowerShell 5.1")?;
    let written = child
        .stdin
        .take()
        .context("缺少维护输入管道")?
        .write_all(SCRIPT.as_bytes());
    let output = if let Some((_, progress)) = download {
        use std::io::BufRead;
        let stdout = child.stdout.take().context("缺少下载输出管道")?;
        let reader = std::thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut text = Vec::new();
            for line in io::BufReader::new(stdout).lines() {
                let line = line?;
                if let Some(status) = download_status(&line) {
                    let _ = progress.force_send(status);
                } else {
                    writeln!(text, "{line}")?;
                }
            }
            Ok(text)
        });
        let mut output = child.wait_with_output()?;
        output.stdout = reader
            .join()
            .map_err(|_| anyhow::anyhow!("下载进度读取异常"))??;
        output
    } else {
        child.wait_with_output()?
    };
    let msg = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if task == Task::Download && output.status.code() == Some(1223) {
        return Err(io::Error::from_raw_os_error(1223).into());
    }
    if !output.status.success() {
        bail!(
            "{}失败\n{}\n{}",
            task.label(),
            String::from_utf8_lossy(&output.stderr).trim(),
            msg
        );
    }
    written?;
    ensure!(!msg.is_empty(), "没有收到维护结果");
    Ok(msg)
}

pub fn cached_package() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join(r"XiaomiConnect\Downloads\XiaomiPCManager-6.0.2.47.exe"))
        .filter(|p| p.is_file())
}

#[derive(Debug)]
pub struct PackageUnavailable(&'static str);

impl std::fmt::Display for PackageUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

fn check_package(path: &Path) -> Result<()> {
    let mut components = path.components();
    ensure!(
        matches!(components.next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
            && path.is_absolute()
            && path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("exe")),
        "请选择本地磁盘上的原厂 EXE 文件"
    );
    let meta = path.metadata().context("无法读取原厂包，请重新选择")?;
    ensure!(
        meta.is_file() && (1..=2_147_483_648).contains(&meta.len()),
        "原厂包为空、过大或不是文件"
    );
    Ok(())
}

pub fn cancelled(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::raw_os_error)
        == Some(1223)
}

fn stage_event(stage: &str) -> RawHandle {
    let name = wide(&format!(
        r"Local\MiConnect-Deploy-{}-{stage}",
        std::process::id()
    ));
    RawHandle(unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) })
}

fn report(progress: Option<&async_channel::Sender<String>>, message: &str) {
    if let Some(progress) = progress {
        let _ = progress.force_send(message.into());
    }
}

// Notifications are optional. Only the process exit and inspection determine success.
fn follow_stages(
    process: HANDLE,
    mut stages: &[(RawHandle, &str)],
    progress: &async_channel::Sender<String>,
) {
    let mut handles = vec![process];
    handles.extend(stages.iter().map(|(event, _)| event.0));
    while handles.len() > 1 {
        let index = unsafe {
            windows_sys::Win32::System::Threading::WaitForMultipleObjects(
                handles.len() as u32,
                handles.as_ptr(),
                0,
                u32::MAX,
            )
        } as usize;
        if index == 0 || index >= handles.len() {
            break;
        }
        let _ = progress.force_send(stages[index - 1].1.into());
        stages = &stages[index..];
        handles.drain(1..=index);
    }
}

pub fn run(
    task: Task,
    package: Option<&Path>,
    account: bool,
    progress: Option<&async_channel::Sender<String>>,
) -> Result<String> {
    let pid = std::process::id();
    let mut resolved = None;
    if matches!(task, Task::Verify | Task::Install | Task::Repair) {
        report(progress, "正在检查安装包、签名和发布者…");
        let file = package
            .map(Path::to_path_buf)
            .or_else(cached_package)
            .context(PackageUnavailable(
                "未找到安装包。请先下载原厂包，或选择本地 6.0.2.47 EXE。",
            ))?;
        check_package(&file)
            .and_then(|_| verify_signed_file(&file).context("原厂包签名或发布者校验失败"))
            .context(PackageUnavailable(if package.is_some() {
                "本地包不可用，请重新选择 6.0.2.47 原厂 EXE，或点击“下载原厂包”。"
            } else {
                "缓存不可用，请点击“下载原厂包”重新获取，或选择本地包。"
            }))?;
        resolved = Some(file);
    }
    let package = resolved.as_deref();
    if !task.changes() {
        if task == Task::Verify {
            report(progress, "正在隔离解包、检查组件签名并生成文件清单…");
        }
        return execute(task, package, account, pid, None);
    }
    task.check(&inspect())?;
    let data = match package {
        Some(p) => URL_SAFE_NO_PAD.encode(p.to_str().context("路径编码无效")?),
        None => "-".to_string(),
    };
    let args = format!(
        "--runtime-apply {task:?} {pid} {} {} {data}",
        process_created(pid)?,
        u8::from(account)
    );
    let stages: &[(&str, &str)] = if matches!(task, Task::Uninstall | Task::FullUninstall) {
        &[
            ("Check", "正在检查并停止自管服务和宿主…"),
            ("Remove", "正在注销自管服务…"),
            ("Cleanup", "正在按清单清理未修改的运行时文件…"),
        ]
    } else {
        &[
            ("Check", "正在检查现有服务和运行时目录…"),
            ("Extract", "正在校验并解包原厂组件…"),
            ("Signatures", "正在检查组件签名并生成文件清单…"),
            ("Deploy", "正在部署运行时、核对服务注册并补齐虚拟驱动…"),
        ]
    };
    let events: Vec<_> = stages
        .iter()
        .filter(|_| progress.is_some())
        .map(|(name, message)| (stage_event(name), *message))
        .filter(|(event, _)| !event.0.is_null())
        .collect();
    report(progress, "请确认 Windows 管理员授权…");
    let proc = shell_execute_elevated(&std::env::current_exe()?, &args)?;
    let handle = proc.as_raw_handle() as HANDLE;
    report(progress, "请在管理员窗口核对操作。确认后请等待维护完成。");
    if let Some(progress) = progress {
        follow_stages(handle, &events, progress);
    }
    let mut code = 0;
    ensure!(
        unsafe { WaitForSingleObject(handle, u32::MAX) } == WAIT_OBJECT
            && unsafe { GetExitCodeProcess(handle, &mut code) } != 0,
        "无法确认维护结果，请重新检查"
    );
    if code == 1223 {
        return Err(io::Error::from_raw_os_error(1223)).context("已取消维护");
    }
    ensure!(code == 0, "维护未完成。请按管理员窗口中的提示处理后重试。");
    report(progress, "正在复查服务和运行时文件…");
    let state = inspect();
    ensure!(
        if matches!(task, Task::Uninstall | Task::FullUninstall) {
            state.registered == 0 && state.mode == Mode::Fresh
        } else {
            state.mode == Mode::Owned && state.ready
        },
        "服务或文件复查未通过，请检查运行时"
    );
    Ok(if matches!(task, Task::Uninstall | Task::FullUninstall) {
        "已移除自管运行时。用户文件、下载缓存和历史备份已保留。"
    } else {
        "部署完成，服务和文件已复查。点击“启动 MiConnect”即可使用。"
    }
    .into())
}

pub fn apply(args: &[String]) -> Result<()> {
    ensure!(
        args.len() == 7 && args[1] == "--runtime-apply",
        "维护参数无效"
    );
    let task = match args[2].as_str() {
        "Install" => Task::Install,
        "Repair" => Task::Repair,
        "Uninstall" => Task::Uninstall,
        "FullUninstall" => Task::FullUninstall,
        _ => bail!("未知维护操作"),
    };
    let pid = args[3].parse()?;
    let _owner = open_owner(pid, args[4].parse()?)?;
    let state = inspect();
    task.check(&state)?;
    let account = matches!(task, Task::Install | Task::Repair)
        && matches!(state.account, Account::Missing | Account::Managed);
    let path = if args[6] == "-" {
        None
    } else {
        let path = PathBuf::from(String::from_utf8(URL_SAFE_NO_PAD.decode(&args[6])?)?);
        check_package(&path)?;
        Some(path)
    };
    ensure!(
        path.is_some() == matches!(task, Task::Install | Task::Repair),
        "维护操作与安装包参数不匹配"
    );
    let full_detail;
    let detail = match task {
        Task::FullUninstall => {
            full_detail = format!(
                "将停止并注销共享的自管服务，结束残留的自管宿主，清理清单中未修改的文件。其他副本将无法使用该运行时。\n同时移除当前用户的程序入口及以下程序：\n{}\n保留个人文件、账号、缓存、备份、已安装的共享虚拟驱动和外部服务。",
                std::env::current_exe()?.display()
            );
            &full_detail
        }
        Task::Uninstall => {
            "将注销本程序管理的服务并删除清单中未修改的文件。保留外部服务、用户数据、历史备份和已安装的共享虚拟驱动。"
        }
        Task::Repair if account => {
            "将修复互联运行时及自管账号服务，同步补齐小米虚拟驱动，并在 NVIDIA 独显环境应用显卡兼容修正；保留旧目录。.NET 仅检测，不自动安装。"
        }
        Task::Repair => {
            "将修复互联运行时，同步补齐小米虚拟驱动，并在 NVIDIA 独显环境应用显卡兼容修正；保留旧目录和已有独立账号服务。.NET 仅检测，不自动安装。"
        }
        _ if account => {
            "将安装六项互联服务、同步安装小米虚拟驱动，并在 NVIDIA 独显环境应用显卡兼容修正，自动补齐缺少的小米账号服务。.NET 仅检测，不自动安装。"
        }
        _ => {
            "将安装六项互联服务、同步安装小米虚拟驱动，并在 NVIDIA 独显环境应用显卡兼容修正，复用已有小米账号服务。.NET 仅检测，不自动安装。"
        }
    };
    let source = if matches!(task, Task::Uninstall | Task::FullUninstall) {
        String::new()
    } else {
        format!(
            "\n安装包：{}",
            path.as_ref()
                .map_or_else(|| "本机下载缓存".into(), |p| p.display().to_string())
        )
    };
    let confirmed = rfd::MessageDialog::new()
        .set_title(task.label())
        .set_description(format!("{detail}\n目录：{}{source}\n是否继续？", ROOTS[0]))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if confirmed != rfd::MessageDialogResult::Yes {
        return Err(io::Error::from_raw_os_error(1223)).context("已取消维护");
    }
    ensure!(!event_signaled(_owner.0), "维护窗口已退出");
    if task == Task::FullUninstall {
        execute(Task::Uninstall, None, false, pid, None)?;
        return Ok(());
    }
    execute(task, path.as_deref(), account, pid, None)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn download_progress_preserves_messages_and_handles_unknown_size() {
        assert_eq!(
            download_status("XC_BYTES 1048576 4194304").unwrap(),
            "已下载 1.0 / 4.0 MiB · 25%"
        );
        assert_eq!(
            download_status("XC_BYTES 1048576 -1").unwrap(),
            "已下载 1.0 MiB"
        );
        assert!(download_status("已缓存").is_none());
        assert!(download_status("XC_VERIFY").unwrap().contains("校验"));
    }
    #[test]
    fn download_wrapper_distinguishes_cancel_from_verification_failure() -> Result<()> {
        for (stub, expected) in [
            ("throw [OperationCanceledException]::new('cancel')", 1223),
            ("throw 'bad signature'", 1),
        ] {
            let mut child =
                Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
                    .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", RUN])
                    .env("XC_TASK", "Download")
                    .env("XC_PIDS", "1,2")
                    .stdin(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()?;
            child.stdin.take().unwrap().write_all(stub.as_bytes())?;
            let output = child.wait_with_output()?;
            assert_eq!(output.status.code(), Some(expected), "{:?}", output);
        }
        Ok(())
    }

    #[test]
    fn cancellation_does_not_hide_failures() {
        assert!(cancelled(
            &anyhow::Error::from(io::Error::from_raw_os_error(1223)).context("UAC")
        ));
        assert!(!cancelled(&io::Error::from_raw_os_error(5).into()));
    }
    #[test]
    fn driver_store_detection_requires_the_matching_inf_package() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("virtualhid.inf_amd64_0123");
        std::fs::create_dir(&package).unwrap();
        std::fs::write(package.join("VirtualHID.inf"), []).unwrap();
        assert!(driver_store_contains(dir.path(), "VirtualHID.inf"));
        assert!(!driver_store_contains(dir.path(), "VirtualAudio.inf"));
        std::fs::remove_file(package.join("VirtualHID.inf")).unwrap();
        assert!(!driver_store_contains(dir.path(), "VirtualHID.inf"));
    }

    #[test]
    fn optional_dependencies_report_only_missing_features() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join(r"shared\Microsoft.WindowsDesktop.App");
        for version in ["9.0.0", "8.0.29"] {
            let path = app.join(version);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("PresentationFramework.dll"), []).unwrap();
            let notes = optional_notes(dir.path(), |s| s != "VirtualHID");
            assert!(notes[0].contains("键鼠") && !notes[0].contains("音频"));
            assert_eq!(notes.iter().any(|s| s.contains(".NET")), version == "9.0.0");
        }
        assert!(optional_notes(dir.path(), |_| true).is_empty());
    }
    #[test]
    fn store_files_are_excluded_and_block_legacy_launch() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let share = root.join("MiSmartShare");
        std::fs::create_dir(&share).unwrap();
        assert!(!store_member("MiSmartShareHost.exe"));
        assert!(!store_member("PcyybAssistant.exe.bak"));
        for file in BUNDLED_STORE {
            assert!(store_member(&format!(
                "MiSmartShare/{}",
                file.to_lowercase()
            )));
            assert!(store_member(&format!(r"MiSmartShare\{file}")));
            std::fs::write(share.join(file), []).unwrap();
            assert!(check_runtime(root).is_err());
            std::fs::remove_file(share.join(file)).unwrap();
            check_runtime(root).unwrap();
        }
    }
    #[test]
    fn archives_only_allow_relative_members() {
        assert!(safe_member(r"MiSmartShare\handoff\handoff_svc.exe"));
        for bad in [
            "../x",
            "x/../y",
            "/etc",
            r"C:\tmp",
            "x:stream",
            "x./y",
            r"\\server\share",
        ] {
            assert!(!safe_member(bad));
        }
    }
    #[test]
    fn rejects_nonlocal_and_empty_packages() {
        for file in [r"\\server\install\app.exe", r"app.exe", r"C:\install.zip"] {
            assert!(check_package(Path::new(file)).is_err());
        }
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("empty.exe");
        std::fs::write(&path, []).unwrap();
        assert!(check_package(&path).is_err());
    }
    #[test]
    fn deployment_never_adopts_foreign_or_unmarked_services() {
        let mut paths = SPECS.map(|_| None);
        assert_eq!(classify(&paths, false, false), Mode::Fresh);
        assert_eq!(classify(&paths, false, true), Mode::Conflict);
        paths = SPECS.map(|s| Some(expected_image_path(ROOTS[1], &s)));
        assert_eq!(classify(&paths, false, false), Mode::External);
        paths[2] = None;
        assert_eq!(classify(&paths, false, false), Mode::Conflict);
        assert_eq!(classify(&paths, true, true), Mode::Conflict);
        paths = SPECS.map(|s| Some(expected_image_path(ROOTS[0], &s)));
        assert_eq!(classify(&paths, false, true), Mode::Conflict);
        paths[1] = None;
        assert_eq!(classify(&paths, true, true), Mode::Owned);
        for t in [
            Task::Install,
            Task::Repair,
            Task::Uninstall,
            Task::FullUninstall,
        ] {
            assert!(!t.allowed(Mode::External) && !t.allowed(Mode::Conflict));
        }
    }
    #[test]
    fn embedded_runtime_transaction() {
        let stages = ["Deploy", "Remove", "Cleanup"].map(|name| (stage_event(name), name));
        assert!(
            run(Task::SelfTest, None, false, None)
                .unwrap()
                .contains("transaction tests passed")
        );
        assert!(stages.iter().all(|(event, _)| event_signaled(event.0)));
        let (progress, updates) = async_channel::bounded(1);
        let running = stage_event("MockRunning");
        follow_stages(running.0, &stages, &progress);
        assert_eq!(updates.try_recv().unwrap(), "Cleanup");
        let (exited, _) = &stages[0];
        follow_stages(exited.0, &stages[1..], &progress);
        assert!(updates.is_empty());
    }
}
