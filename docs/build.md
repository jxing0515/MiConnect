# 构建与验证

[返回首页](../README.md) · [部署与维护](runtime.md) · [第三方说明](third-party.md)

## 开发环境

使用 Windows 10 或 11 x64，安装 Visual Studio Build Tools 的“使用 C++ 的桌面开发”工作负载、Windows SDK 和支持 Rust 2024 edition 的稳定版 Rust。使用 x86_64-pc-windows-msvc 工具链。Windows 资源编译器 rc.exe 来自 SDK。

在项目根目录的 PowerShell 中执行以下命令。首次构建需要下载 Cargo 依赖。

```powershell
cargo fmt --all --check
cargo test --release --locked
.\scripts\Build-Release.ps1
```

依赖已缓存时可以使用 ` .\scripts\Build-Release.ps1 -Offline`。发布脚本会重映射本机源码路径、检查 Windows 产品名称，并生成 `dist/MiConnect.exe` 和 `dist/MiConnect.exe.sha256`。脚本只在构建时使用，用户双击 EXE 即可启动。

只编译主程序可运行 `cargo build --release --locked --bin MiConnect`。输出位于 `target/release`，此方式不执行发布脚本的路径重映射和校验步骤。

## 验证发布包

```powershell
Get-FileHash .\dist\MiConnect.exe -Algorithm SHA256
Get-Content .\dist\MiConnect.exe.sha256
Start-Process .\dist\MiConnect.exe -ArgumentList '--runtime-self-test' -Wait -PassThru -RedirectStandardOutput .\dist\self-test.log
Get-Content .\dist\self-test.log -Encoding UTF8
```

比较前两条命令的摘要。维护自检应返回退出码 0，模拟注册、冲突、回滚、修复和卸载。将参数换成 `--runtime-status` 可只读检查本机服务和安装清单。模拟自检不能代替在独立系统中验证真实安装和卸载。

默认测试跳过需要原厂运行时的签名检查和需要连接 Buds7S 的耳机测试。发布前还应手动检查托盘、设置窗口、拖放互传和正常退出后的服务状态。

## 项目结构

- `src/bin/MiConnect.rs` 是桌面程序入口，`src/probe.rs` 是单独的诊断工具入口。
- `src/session` 处理互联会话，`src/managed` 负责服务生命周期。
- `scripts/Manage-Runtime.ps1` 随程序嵌入，负责运行时维护。
- [图标源文件](../assets/icon.svg) 由 [build.rs](../build.rs) 渲染为多尺寸 Windows 图标和托盘图片。产品信息见 [windows.rc](../assets/windows.rc)。
- `target`、`dist` 和 `.local` 为本地输出目录，均不纳入 Git。
