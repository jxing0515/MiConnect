use super::{Mode, Task, deploy};
use anyhow::{Context, Result, ensure};
use miconnect::{managed, session::shell};
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, REG_CREATED_NEW_KEY},
};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MiConnect";
fn command(exe: &Path) -> String {
    format!("\"{}\" --uninstall", exe.display())
}

fn register_current() -> Result<()> {
    let exe = std::env::current_exe()?;
    let cmd = command(&exe);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, created) = hkcu.create_subkey(KEY)?;
    if !matches!(created, REG_CREATED_NEW_KEY) {
        let old: String = key.get_value("UninstallString")?;
        if !old.eq_ignore_ascii_case(&cmd) {
            // A second portable copy must not take over another installation.
            return Ok(());
        }
        if key.get_value::<String, _>("DisplayVersion").as_deref().ok()
            == Some(env!("CARGO_PKG_VERSION"))
        {
            return Ok(());
        }
    }
    key.set_value("UninstallString", &cmd)?;
    key.set_value("DisplayName", &"MiConnect")?;
    key.set_value("DisplayIcon", &exe.to_string_lossy().as_ref())?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
    Ok(())
}

pub(super) fn register() {
    if let Err(e) = shell::migrate_integrations() {
        managed::show_error(&format!("无法更新资源管理器菜单：{e:#}"));
    }
    if let Err(e) = register_current() {
        managed::show_error(&format!(
            "无法登记 Windows 卸载入口：{e:#}。仍可从设置卸载。"
        ));
    }
}

// Windows locks the running image. Bind cleanup to this process and verify the
// image again after exit. Never accept a deletion path from the command line.
const FINISH: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$ready = $false
try {
    $parent = Get-Process -Id $env:MC_PID
    $exe = $env:MC_EXE
    if ($parent.Path -ine $exe -or ((Get-Item -LiteralPath $exe).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw '程序路径已变化' }
    $hash = (Get-FileHash -LiteralPath $exe).Hash
    [Console]::WriteLine('ready')
    $ready = $true
    if (!$parent.WaitForExit(60000)) { throw '主程序未退出' }
    if ((Get-FileHash -LiteralPath $exe).Hash -ne $hash) { throw '程序已被替换' }
    [IO.File]::Delete($exe)
    $hkcu = [Microsoft.Win32.Registry]::CurrentUser
    $key = $hkcu.OpenSubKey($env:MC_KEY)
    if ($key -and $key.GetValue('UninstallString') -ieq $env:MC_CMD) {
        $names = 'UninstallString','DisplayName','DisplayIcon','DisplayVersion','NoModify','NoRepair'
        if ($key.GetValue('DisplayName') -cne 'MiConnect' -or $key.SubKeyCount -or @($key.GetValueNames() | Where-Object { $_ -notin $names }).Count) { throw '卸载登记已被修改，未删除该项' }
        $key.Close()
        $hkcu.DeleteSubKey($env:MC_KEY)
    }
    $message = '已卸载 MiConnect。个人文件、账号数据、下载缓存和历史备份已保留。'
} catch {
    if (!$ready) { [Console]::WriteLine($_.Exception.Message); exit 1 }
    $message = "卸载未完成，请检查 $exe 和 Windows 卸载入口。`n$($_.Exception.Message)"
}
(New-Object -ComObject WScript.Shell).Popup($message,0,'MiConnect',0) | Out-Null
"#;

pub(super) fn run(progress: Option<&async_channel::Sender<String>>) -> Result<bool> {
    let exe = std::env::current_exe()?;
    let mode = deploy::inspect().mode;
    let detail = match mode {
        Mode::Owned => "", // The elevated helper confirms the entire operation once.
        Mode::External => "外部运行时和服务不受影响。",
        Mode::Fresh => "未检测到自管运行时。",
        Mode::Conflict => anyhow::bail!("服务或目录存在冲突，请先在部署与维护中检查运行时。"),
    };
    if mode != Mode::Owned
        && let Some(progress) = progress
    {
        let _ = progress.force_send("请在卸载确认窗口核对要移除的程序和系统入口。".into());
    }
    if mode != Mode::Owned && rfd::MessageDialog::new().set_title("卸载 MiConnect")
        .set_description(format!("{detail}\n将删除以下程序及指向它的登录启动项、发送到和右键菜单：\n{}\n\n保留账号、个人文件、缓存及备份。请先退出其他互联客户端。是否继续？",exe.display()))
        .set_buttons(rfd::MessageButtons::YesNo).show() != rfd::MessageDialogResult::Yes {
        return Ok(false);
    }
    ensure!(deploy::inspect().mode == mode, "运行时状态已变化，请重试");
    ensure!(
        !shell::tray_running()?,
        "请先从托盘退出 MiConnect，再重试。"
    );
    if mode == Mode::Owned {
        deploy::run(Task::FullUninstall, None, false, progress)?;
    }
    if let Some(progress) = progress {
        let _ = progress.force_send("正在清理当前程序的系统入口，完成后将自动退出…".into());
    }
    cleanup_result(mode, cleanup(&exe))
}

fn cleanup_result(mode: Mode, result: Result<()>) -> Result<bool> {
    // A cancellation code after confirmation is a cleanup failure, not a declined UAC prompt.
    result.map_err(|error| {
        let status = if mode == Mode::Owned {
            "已移除自管运行时。"
        } else {
            ""
        };
        anyhow::anyhow!("{status}程序清理未完成，请处理以下问题后重试“卸载 MiConnect”。\n{error:#}")
    })?;
    Ok(true)
}

fn cleanup(exe: &Path) -> Result<()> {
    if shell::startup().context("无法检查登录启动项")? == shell::Startup::Enabled {
        shell::set_startup(false).context("无法移除登录启动项")?;
    }
    if shell::send_to().context("无法检查“发送到”菜单")? == shell::SendTo::Installed {
        shell::set_send_to(false).context("无法移除“发送到”菜单")?;
    }
    if shell::explorer().context("无法检查右键菜单")? == shell::SendTo::Installed {
        shell::set_explorer(false).context("无法移除右键菜单")?;
    }
    let mut child = Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
        .current_dir(r"C:\Windows\System32")
        .env(
            "PSModulePath",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\Modules",
        )
        .env("MC_PID", std::process::id().to_string())
        .env("MC_EXE", exe)
        .env("MC_KEY", KEY)
        .env("MC_CMD", command(exe))
        .args(["-NoProfile", "-NonInteractive", "-Command", FINISH])
        .creation_flags(0x08000000)
        .stdout(Stdio::piped())
        .spawn()
        .context("无法启动程序清理进程")?;
    let mut reply = String::new();
    BufReader::new(child.stdout.take().context("无法读取清理状态")?).read_line(&mut reply)?;
    ensure!(reply.trim() == "ready", "无法启动程序清理：{reply}");
    Ok(())
}

#[test]
fn cleanup_failure_is_not_a_cancelled_confirmation() {
    for mode in [Mode::Owned, Mode::Fresh, Mode::External] {
        let failure = std::io::Error::from_raw_os_error(1223);
        let error = cleanup_result(mode, Err(failure.into())).unwrap_err();
        assert!(!deploy::cancelled(&error));
        assert_eq!(
            error.to_string().contains("已移除自管运行时"),
            mode == Mode::Owned
        );
        assert!(error.to_string().contains("重试"));
    }
}

#[test]
fn uninstall_quotes_the_exact_copy() {
    assert_eq!(
        command(Path::new(r"D:\测试 程序\MiConnect.exe")),
        r#""D:\测试 程序\MiConnect.exe" --uninstall"#
    );
}
