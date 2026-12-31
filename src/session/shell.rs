use super::*;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    process::{Command, Stdio},
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE},
};
const MAX: usize = 1024 * 1024;
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "MiConnect";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    Enabled,
    Absent,
    Other,
}
fn startup_command(exe: &std::path::Path) -> String {
    format!("\"{}\" --background", exe.display())
}
fn read_startup_value(exe: &std::path::Path) -> Result<Startup> {
    let expected = startup_command(exe);
    let key = match RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_SUBKEY) {
        Ok(key) => key,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Startup::Absent),
        Err(error) => return Err(error.into()),
    };
    match key.get_value::<String, _>(RUN_NAME) {
        Ok(value) => Ok(if value.eq_ignore_ascii_case(&expected) {
            Startup::Enabled
        } else {
            Startup::Other
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Startup::Absent),
        Err(error) => Err(error.into()),
    }
}
pub fn startup() -> Result<Startup> {
    read_startup_value(&std::env::current_exe()?)
}
pub fn set_startup(enabled: bool) -> Result<()> {
    let exe = std::env::current_exe()?;
    let expected = startup_command(&exe);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if enabled {
        let (key, _) = hkcu.create_subkey(RUN_SUBKEY)?;
        match key.get_value::<String, _>(RUN_NAME) {
            Ok(current) => ensure!(
                current.eq_ignore_ascii_case(&expected),
                "登录启动项指向其他目标，未修改"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        key.set_value(RUN_NAME, &expected)?;
        ensure!(startup()? == Startup::Enabled, "登录启动项未确认");
    } else {
        let key = match hkcu.open_subkey_with_flags(RUN_SUBKEY, KEY_READ | KEY_WRITE) {
            Ok(key) => key,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        match key.get_value::<String, _>(RUN_NAME) {
            Ok(current) => {
                ensure!(
                    current.eq_ignore_ascii_case(&expected),
                    "登录启动项不是本程序，未修改"
                );
                key.delete_value(RUN_NAME)?;
                ensure!(startup()? == Startup::Absent, "登录启动项删除未确认");
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendTo {
    Installed,
    Absent,
    Other,
}
const SEND_TO_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$dir = [Environment]::GetFolderPath('SendTo')
if ([string]::IsNullOrEmpty($dir)) { throw 'SendTo folder unavailable' }
$path = Join-Path $dir 'MiConnect.lnk'
$exe = $env:XIAOMICONNECT_EXE
$ws = New-Object -ComObject WScript.Shell
if ($env:XIAOMICONNECT_SENDTO -eq 'query') {
  if (!(Test-Path -LiteralPath $path)) { 'absent'; exit 0 }
  $s = $ws.CreateShortcut($path)
  if ($s.TargetPath -ieq $exe -and $s.Arguments -eq '--send') { 'owned' } else { 'other' }
  exit 0
}
if ($env:XIAOMICONNECT_SENDTO -in 'install','migrate') {
  $legacy = Join-Path $dir 'XiaomiConnect.lnk'
  function IsLegacy {
    if (!(Test-Path -LiteralPath $legacy -PathType Leaf)) { return $false }
    if ((Get-Item -LiteralPath $legacy -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { return $false }
    $old = $ws.CreateShortcut($legacy)
    return ($old.Arguments -ceq '--send' -and $old.Description -ceq '使用 XiaomiConnect 发送文件' -and
      [IO.Path]::GetFileName($old.TargetPath) -ieq 'xiaomi-connect.exe' -and
      $old.WorkingDirectory -ieq [IO.Path]::GetDirectoryName($old.TargetPath))
  }
  $migrate = IsLegacy
  if ($env:XIAOMICONNECT_SENDTO -eq 'migrate' -and !$migrate) { 'skipped'; exit 0 }
  if (Test-Path -LiteralPath $path) {
    $s = $ws.CreateShortcut($path)
    if (!($s.TargetPath -ieq $exe -and $s.Arguments -eq '--send')) { throw 'existing shortcut points elsewhere' }
  } else {
    $s = $ws.CreateShortcut($path)
    $s.TargetPath = $exe
    $s.Arguments = '--send'
    $s.WorkingDirectory = (Split-Path -Parent $exe)
    $s.Description = '使用 MiConnect 发送文件'
    $s.Save()
  }
  $v = $ws.CreateShortcut($path)
  if (!($v.TargetPath -ieq $exe -and $v.Arguments -eq '--send')) { throw 'verification failed' }
  if ($migrate -and (IsLegacy)) { Remove-Item -LiteralPath $legacy }
  'installed'; exit 0
}
if ($env:XIAOMICONNECT_SENDTO -eq 'uninstall') {
  if (Test-Path -LiteralPath $path) {
    $s = $ws.CreateShortcut($path)
    if (!($s.TargetPath -ieq $exe -and $s.Arguments -eq '--send')) { throw 'existing shortcut points elsewhere' }
    Remove-Item -LiteralPath $path -Force
  }
  'removed'; exit 0
}
throw 'unknown action'
"#;
fn send_to_script(action: &str) -> Result<String> {
    run_send_to(action, SEND_TO_SCRIPT)
}
fn run_send_to(action: &str, script: &str) -> Result<String> {
    let exe = std::env::current_exe()?;
    let powershell =
        std::path::Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    let output = Command::new(powershell)
        .env(
            "PSModulePath",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\Modules",
        )
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .env("XIAOMICONNECT_EXE", &exe)
        .env("XIAOMICONNECT_SENDTO", action)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
            .trim()
            .chars()
            .take(200)
            .collect::<String>()
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}
pub fn migrate_integrations() -> Result<()> {
    if explorer()? == SendTo::Installed {
        set_explorer(true)?;
    }
    if std::env::var_os("APPDATA").is_some_and(|p| {
        PathBuf::from(p)
            .join(r"Microsoft\Windows\SendTo\XiaomiConnect.lnk")
            .is_file()
    }) {
        send_to_script("migrate")?;
    }
    Ok(())
}
pub fn send_to() -> Result<SendTo> {
    match send_to_script("query")?.as_str() {
        "owned" => Ok(SendTo::Installed),
        "absent" => Ok(SendTo::Absent),
        "other" => Ok(SendTo::Other),
        other => bail!("unexpected SendTo state: {other}"),
    }
}
pub fn set_send_to(enabled: bool) -> Result<()> {
    let (action, expected) = if enabled {
        ("install", "installed")
    } else {
        ("uninstall", "removed")
    };
    let actual = send_to_script(action)?;
    ensure!(actual == expected, "发送到快捷方式未确认");
    Ok(())
}

fn name() -> String {
    let mut hash = DefaultHasher::new();
    #[cfg(test)]
    std::process::id().hash(&mut hash);
    std::env::var_os("USERPROFILE").hash(&mut hash);
    std::env::var_os("SESSIONNAME").hash(&mut hash);
    format!(r"\\.\pipe\xiaomiconnect_send_v1_{:x}", hash.finish())
}
pub fn tray_running() -> Result<bool> {
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(name())
    {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) if e.raw_os_error() == Some(231) => Ok(true),
        Err(e) => Err(e.into()),
    }
}
fn validate(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    ensure!(
        !paths.is_empty()
            && paths
                .iter()
                .all(|p| p.is_absolute() && p.to_str().is_some()),
        "invalid send selection"
    );
    Ok(paths)
}
fn same_executable(client: &tokio::net::windows::named_pipe::NamedPipeClient) -> Result<u32> {
    let mut pid = 0;
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    unsafe {
        ensure!(
            GetNamedPipeServerProcessId(client.as_raw_handle(), &mut pid) != 0,
            "send pipe identity unavailable"
        );
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        ensure!(!process.is_null(), "send pipe process unavailable");
        let process = OwnedHandle::from_raw_handle(process);
        ensure!(
            QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut len)
                != 0,
            "send pipe executable unavailable"
        );
    }
    let actual = String::from_utf16(&path[..len as usize])?;
    let expected = std::env::current_exe()?;
    ensure!(
        expected
            .to_str()
            .is_some_and(|p| p.eq_ignore_ascii_case(&actual)),
        "send pipe belongs to another application"
    );
    Ok(pid)
}
pub fn deliver(paths: Vec<PathBuf>) -> Result<bool> {
    send_frame(&serde_json::to_vec(&validate(paths)?)?)
}

const SHOW: &[u8] = b"show";

pub fn show_panel() -> Result<bool> {
    send_frame(SHOW)
}

fn send_frame(bytes: &[u8]) -> Result<bool> {
    ensure!(bytes.len() <= MAX, "send selection too large");
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let started = Instant::now();
            let mut pipe = loop {
                match ClientOptions::new().open(&name()) {
                    Err(error)
                        if error.raw_os_error() == Some(231)
                            && started.elapsed() < Duration::from_secs(3) =>
                    {
                        sleep(Duration::from_millis(30)).await;
                        continue;
                    }
                    Ok(pipe) => break pipe,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                    Err(error) => return Err(error.into()),
                }
            };
            let pid = same_executable(&pipe)?;
            if bytes == SHOW {
                // Only grant the verified tray process permission to take foreground focus.
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid)
                };
            }
            timeout(Duration::from_secs(3), async {
                pipe.write_u32(bytes.len() as u32).await?;
                pipe.write_all(bytes).await?;
                ensure!(pipe.read_u8().await? == 1, "tray request rejected");
                Ok::<_, anyhow::Error>(true)
            })
            .await
            .context("send pipe timeout")?
        })
}
pub enum TrayRequest {
    Show,
    Files(Vec<PathBuf>),
}

pub fn serve(receive: impl Fn(TrayRequest) -> bool + Send + 'static) -> bool {
    let (ready, started) = std::sync::mpsc::sync_channel(1);
    thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        runtime.block_on(async {
            let Ok(mut pipe) = listener(&name(), true) else {
                let _ = ready.send(false);
                return;
            };
            let _ = ready.send(true);
            loop {
                if pipe.connect().await.is_err() {
                    break;
                }
                let _ = timeout(Duration::from_secs(3), async {
                    let n = pipe.read_u32().await? as usize;
                    ensure!(n > 0 && n <= MAX, "invalid send frame");
                    let mut body = vec![0; n];
                    pipe.read_exact(&mut body).await?;
                    let request = if body == SHOW {
                        TrayRequest::Show
                    } else {
                        TrayRequest::Files(validate(serde_json::from_slice(&body)?)?)
                    };
                    pipe.write_u8(u8::from(receive(request))).await?;
                    Ok::<_, anyhow::Error>(())
                })
                .await;
                if pipe.disconnect().is_err() {
                    break;
                }
            }
        });
    });
    started
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_only_legacy_send_to() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = dir.path().join("XiaomiConnect.lnk");
        let create = |args: &str| -> Result<()> {
            let status = Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
                .env("OLD_LINK", &old)
                .env("OLD_ARGS", args)
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    r#"
                $ErrorActionPreference='Stop'
                $s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:OLD_LINK)
                $s.TargetPath='C:\Old Client\xiaomi-connect.exe'
                $s.WorkingDirectory='C:\Old Client'
                $s.Arguments=$env:OLD_ARGS
                $s.Description='使用 XiaomiConnect 发送文件'
                $s.Save()"#,
                ])
                .status()?;
            ensure!(status.success());
            Ok(())
        };
        let script = SEND_TO_SCRIPT.replace(
            "[Environment]::GetFolderPath('SendTo')",
            &format!("'{}'", dir.path().display().to_string().replace('\'', "''")),
        );
        assert_ne!(script, SEND_TO_SCRIPT, "测试必须使用隔离目录");
        let run = |action| run_send_to(action, &script);
        create("--other")?;
        run("migrate")?;
        assert!(old.exists());
        assert_eq!(run("query")?, "absent");
        create("--send")?;
        run("migrate")?;
        assert_eq!(run("query")?, "owned");
        assert!(!old.exists());
        Ok(())
    }
    #[test]
    fn concurrent_shell_invocations_are_delivered_once() {
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(serve(move |paths| tx.send(paths).is_ok()));
        assert!(tray_running().unwrap());
        assert!(deliver(Vec::new()).is_err());
        assert!(show_panel().unwrap());
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(1)),
            Ok(TrayRequest::Show)
        ));
        let clients: Vec<_> = (0..12)
            .map(|i| {
                std::thread::spawn(move || {
                    deliver(vec![PathBuf::from(format!(r"D:\多选 文件\{i}.txt"))])
                })
            })
            .collect();
        for client in clients {
            assert!(client.join().unwrap().unwrap())
        }
        let entries: std::collections::HashSet<_> = rx
            .try_iter()
            .flat_map(|request| match request {
                TrayRequest::Files(paths) => paths,
                TrayRequest::Show => panic!("unexpected activation"),
            })
            .collect();
        assert_eq!(entries.len(), 12);
    }
    #[test]
    fn startup_command_quotes_executable() {
        assert_eq!(
            startup_command(std::path::Path::new(
                r"C:\Program Files\MiConnect\MiConnect.exe"
            )),
            "\"C:\\Program Files\\MiConnect\\MiConnect.exe\" --background"
        );
    }
    #[test]
    fn validate_rejects_empty_or_relative_selection() {
        assert!(validate(vec![]).is_err());
        assert!(validate(vec![PathBuf::from("relative.txt")]).is_err());
        assert!(validate(vec![PathBuf::from(r"D:\work\Cargo.toml")]).is_ok());
    }
}

#[cfg(not(test))]
const VERB: &str = r"Software\Classes\AllFilesystemObjects\shell\MiConnect.Send";
#[cfg(test)]
const VERB: &str = r"Software\MiConnect.Test.Explorer";
#[test]
fn explorer_upgrades_old_menu_and_respects_foreign_icons() -> Result<()> {
    assert_eq!(explorer()?, SendTo::Absent);
    set_explorer(true)?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu.open_subkey_with_flags(VERB, KEY_READ | KEY_WRITE)?;
    let first = key.get_value::<String, _>("Icon").ok();
    if first.is_some() {
        key.delete_value("Icon")?;
    }
    assert_eq!(explorer()?, SendTo::Installed);
    set_explorer(true)?;
    let upgraded = key.get_value::<String, _>("Icon").ok();
    key.set_value("Icon", &"other.exe,0")?;
    assert_eq!(explorer()?, SendTo::Other);
    assert!(set_explorer(false).is_err());
    key.delete_value("Icon")?;
    set_explorer(false)?;
    assert_eq!(explorer()?, SendTo::Absent);
    let expected = format!(r#""{}",0"#, std::env::current_exe()?.display());
    assert_eq!(first, Some(expected.clone()));
    assert_eq!(upgraded, Some(expected));
    Ok(())
}
const TITLE: &str = "通过 MiConnect 发送";
fn explorer_command(exe: &Path) -> String {
    format!(r#""{}" --send "%1""#, exe.display())
}
fn explorer_icon(exe: &Path) -> String {
    format!(r#""{}",0"#, exe.display())
}
fn matches_verb(key: &RegKey, exe: &Path) -> Result<bool> {
    let command = key.open_subkey("command")?;
    let root = key.query_info()?;
    let child = command.query_info()?;
    Ok(root.sub_keys == 1
        && (root.values == 2
            || (root.values == 3
                && key
                    .get_value::<String, _>("Icon")?
                    .eq_ignore_ascii_case(&explorer_icon(exe))))
        && child.sub_keys == 0
        && child.values == 1
        && key.get_value::<String, _>("")? == TITLE
        && matches!(
            key.get_value::<String, _>("MultiSelectModel")?.as_str(),
            "Single" | "Document"
        )
        && command
            .get_value::<String, _>("")?
            .eq_ignore_ascii_case(&explorer_command(exe)))
}
pub fn explorer() -> Result<SendTo> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match hkcu.open_subkey(VERB) {
        Ok(key) if matches_verb(&key, &std::env::current_exe()?).unwrap_or(false) => {
            Ok(SendTo::Installed)
        }
        Ok(_) => Ok(SendTo::Other),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SendTo::Absent),
        Err(e) => Err(e.into()),
    }
}
pub fn set_explorer(enabled: bool) -> Result<()> {
    use winreg::enums::REG_CREATED_NEW_KEY;
    let exe = std::env::current_exe()?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let before = explorer()?;
    ensure!(before != SendTo::Other, "同名菜单不属于当前程序，未修改");
    if enabled == (before == SendTo::Installed) {
        if enabled {
            let key = hkcu.open_subkey_with_flags(VERB, KEY_READ | KEY_WRITE)?;
            ensure!(matches_verb(&key, &exe)?, "菜单已变化，请刷新");
            if key.query_info()?.values == 2 {
                key.set_value("Icon", &explorer_icon(&exe))?;
            }
        }
        return Ok(());
    }
    if enabled {
        let (key, created) = hkcu.create_subkey(VERB)?;
        ensure!(matches!(created, REG_CREATED_NEW_KEY), "菜单已变化，请刷新");
        let result = (|| -> Result<()> {
            key.set_value("", &TITLE)?;
            key.set_value("MultiSelectModel", &"Document")?;
            key.set_value("Icon", &explorer_icon(&exe))?;
            let (command, created) = key.create_subkey("command")?;
            ensure!(matches!(created, REG_CREATED_NEW_KEY), "命令已变化");
            if let Err(err) = command.set_value("", &explorer_command(&exe)) {
                let _ = key.delete_subkey("command");
                return Err(err.into());
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = hkcu.delete_subkey(VERB);
        }
        result?;
    } else {
        let key = hkcu.open_subkey_with_flags(VERB, KEY_READ | KEY_WRITE)?;
        ensure!(matches_verb(&key, &exe)?, "菜单已变化，请刷新");
        key.delete_subkey("command")?;
        hkcu.delete_subkey(VERB)?;
    }
    ensure!(
        explorer()?
            == if enabled {
                SendTo::Installed
            } else {
                SendTo::Absent
            },
        "右键菜单状态未确认"
    );
    Ok(())
}
#[test]
fn explorer_quotes_executable_and_single_path() {
    assert_eq!(
        explorer_command(Path::new(r"D:\有 空格\app.exe")),
        r#""D:\有 空格\app.exe" --send "%1""#
    );
}
