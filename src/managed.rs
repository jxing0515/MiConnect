use anyhow::{Context, Result, bail, ensure};
pub mod deploy;
use std::{
    ffi::OsString,
    hash::{BuildHasher, Hasher},
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, GetLastError, HANDLE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Services::{
            CloseServiceHandle, ControlService, EnumDependentServicesW, OpenSCManagerW,
            OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, QueryServiceStatusEx,
            SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_ACTIVE, SERVICE_CONTROL_STOP,
            SERVICE_DISABLED, SERVICE_ENUMERATE_DEPENDENTS, SERVICE_QUERY_CONFIG,
            SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS,
            SERVICE_STATUS_PROCESS, SERVICE_STOP, SERVICE_STOPPED, StartServiceW,
        },
        Threading::{
            CreateEventW, CreateMutexW, GetCurrentProcessId, GetExitCodeProcess, GetProcessId,
            GetProcessTimes, OpenEventW, OpenProcess, ReleaseMutex, SetEvent, WaitForSingleObject,
        },
    },
    UI::{
        Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::MessageBoxW,
    },
};

const HOST_FILE: &str = r"MiSmartShare\MiSmartShareHost.exe";
const ROOTS: [&str; 3] = [
    r"C:\Program Files\XiaomiConnect\Runtime\6.0.2.47",
    r"C:\Program Files\HyperFluent\Runtime\6.0.2.47",
    r"C:\Program Files\MI\XiaomiPCManager\6.0.2.47",
];
const WAIT_OBJECT: u32 = 0;
const WAIT_ABANDONED: u32 = 0x80;
const EVENT_SYNC_MODIFY: u32 = 0x0010_0002;
const PROCESS_QUERY_LIMITED: u32 = 0x1000;
const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;
const ERROR_MORE_DATA_CODE: u32 = 234;
const ERROR_SERVICE_ALREADY_RUNNING_CODE: u32 = 1056;
const ERROR_SERVICE_NOT_ACTIVE_CODE: u32 = 1062;
const MUTEX_LOCAL: &str = r"Local\XiaomiConnectP17ManagedLaunch";
const MUTEX_GLOBAL: &str = r"Global\XiaomiConnectServiceManagement";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    pub relative: &'static str,
    pub suffix: &'static str,
}

const ACCOUNT: Spec = Spec {
    name: "MiService",
    relative: r"MiService\MiService.exe",
    suffix: "",
};
pub const SPECS: [Spec; 6] = [
    Spec {
        name: "XiaomiService",
        relative: "XiaomiService.exe",
        suffix: " --service",
    },
    Spec {
        name: "MAFSvr",
        relative: r"MiSmartShare\MAFSvr.exe",
        suffix: "",
    },
    Spec {
        name: "micont_service",
        relative: r"MiSmartShare\micont_service.exe",
        suffix: "",
    },
    Spec {
        name: "DistributedService",
        relative: r"MiSmartShare\DistributedService.exe",
        suffix: "",
    },
    Spec {
        name: "handoff_service",
        relative: r"MiSmartShare\handoff\handoff_svc.exe",
        suffix: "",
    },
    Spec {
        name: "dist_service",
        relative: r"MiSmartShare\dist_service.exe",
        suffix: "",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Running,
    Stopped,
    Other(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snapshot {
    state: State,
    pid: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Owned {
    name: &'static str,
    pid: u32,
    created: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartOutcome {
    Started,
    AlreadyRunning,
    Failed(u32),
}

trait Scm {
    fn snapshot(&mut self, name: &str) -> Result<Snapshot>;
    fn validate(&mut self, name: &str) -> Result<()>;
    fn start(&mut self, name: &str) -> Result<StartOutcome>;
    fn wait_running(&mut self, name: &str) -> Result<Snapshot>;
    fn wait_stopped(&mut self, name: &str) -> Result<()>;
    fn process_created(&mut self, pid: u32) -> Result<u64>;
    fn frontend_active(&mut self) -> bool;
    fn host_identities(&mut self) -> Result<Vec<(u32, u64)>>;
    fn validate_restore(&mut self, entry: &Owned) -> Result<()>;
    fn stop(&mut self, name: &str) -> Result<()>;
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn spec_by_name(name: &str) -> Result<&'static Spec> {
    SPECS
        .iter()
        .chain([&ACCOUNT])
        .find(|spec| spec.name.eq_ignore_ascii_case(name))
        .context("Unexpected service")
}

fn expected_image_path(root: &str, spec: &Spec) -> String {
    format!("\"{}\\{}\"{}", root, spec.relative, spec.suffix)
}

fn service_file(root: &str, spec: &Spec) -> String {
    format!("{}\\{}", root, spec.relative)
}

fn resolve_runtime(image_path: &str) -> Option<&'static str> {
    let value = image_path.trim();
    ROOTS
        .iter()
        .copied()
        .find(|root| expected_image_path(root, &SPECS[0]).eq_ignore_ascii_case(value))
}

#[cfg(test)]
fn image_path_matches(root: &str, name: &str, image_path: &str) -> Result<bool> {
    let spec = spec_by_name(name)?;
    Ok(image_path
        .trim()
        .eq_ignore_ascii_case(&expected_image_path(root, spec)))
}

fn is_frontend_name(exe: &str) -> bool {
    let lower = exe.trim().to_ascii_lowercase();
    let base = lower.strip_suffix(".exe").unwrap_or(&lower);
    matches!(
        base,
        "mismartsharehost"
            | "hyperfluent.desktop"
            | "xiaomipcmanager"
            | "miconnect"
            | "miconnect-probe"
            | "xiaomiconnect"
            | "xiaomi-connect"
            | "xiaomiprobe"
            | "xiaomi-probe"
    )
}

fn pcwstr_to_string(pointer: *const u16) -> String {
    if pointer.is_null() {
        return String::new();
    }
    unsafe {
        let mut length = 0;
        while *pointer.add(length) != 0 {
            length += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(pointer, length))
    }
}

fn verify_signed_file(path: &Path) -> Result<()> {
    crate::signature::verify_signed(path, crate::signature::XIAOMI_PUBLISHER)
}

fn snapshot_processes() -> Result<Vec<(u32, u32, String)>> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot.is_null() || snapshot == (-1isize as HANDLE) {
        bail!("CreateToolhelp32Snapshot: {}", io::Error::last_os_error());
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut list = Vec::new();
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
    if ok == 0 {
        let error = io::Error::last_os_error();
        unsafe { CloseHandle(snapshot) };
        if error.raw_os_error() != Some(18) {
            return Err(error.into());
        }
        return Ok(list);
    }
    while ok != 0 {
        let end = entry
            .szExeFile
            .iter()
            .position(|&value| value == 0)
            .unwrap_or(entry.szExeFile.len());
        list.push((
            entry.th32ProcessID,
            entry.th32ParentProcessID,
            String::from_utf16_lossy(&entry.szExeFile[..end]),
        ));
        ok = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    unsafe { CloseHandle(snapshot) };
    Ok(list)
}

fn frontend_active(excluded: &[u32]) -> Result<bool> {
    Ok(snapshot_processes()?
        .into_iter()
        .any(|(pid, _, name)| !excluded.contains(&pid) && is_frontend_name(&name)))
}

fn host_identities(parent: Option<&Owned>) -> Result<Vec<(u32, u64)>> {
    let mut hosts = Vec::new();
    for (pid, ppid, name) in snapshot_processes()? {
        let lower = name.trim().to_ascii_lowercase();
        let base = lower.strip_suffix(".exe").unwrap_or(&lower);
        if base == "xiaomihost" {
            let created = process_created(pid)?;
            if parent.is_none_or(|service| startup_child(service, ppid, created)) {
                hosts.push((pid, created));
            }
        }
    }
    Ok(hosts)
}

fn startup_child(service: &Owned, ppid: u32, created: u64) -> bool {
    service.name == "XiaomiService"
        && service.pid != 0
        && service.created != 0
        && service.pid == ppid
        && created >= service.created
}

fn new_host_active(scm: &mut dyn Scm, baseline: &[(u32, u64)]) -> bool {
    match scm.host_identities() {
        Ok(current) => current.iter().any(|identity| !baseline.contains(identity)),
        Err(_) => true,
    }
}

fn process_created(pid: u32) -> Result<u64> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED, 0, pid) };
    if process.is_null() {
        bail!("open PID {pid}: {}", io::Error::last_os_error());
    }
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) };
    let error = unsafe { GetLastError() };
    unsafe { CloseHandle(process) };
    if ok == 0 {
        bail!(
            "process times PID {pid}: {}",
            io::Error::from_raw_os_error(error as i32)
        );
    }
    Ok(((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64)
}

fn state_from_raw(raw: u32) -> State {
    match raw {
        SERVICE_RUNNING => State::Running,
        SERVICE_STOPPED => State::Stopped,
        other => State::Other(other),
    }
}

struct ServiceConfig {
    image_path: String,
    start_type: u32,
    dependencies: Vec<String>,
}

struct ScHandle(windows_sys::Win32::System::Services::SC_HANDLE);

impl Drop for ScHandle {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

struct NativeScm {
    manager: windows_sys::Win32::System::Services::SC_HANDLE,
    owner: HANDLE,
    owner_pid: u32,
    runtime: Option<String>,
}

impl Drop for NativeScm {
    fn drop(&mut self) {
        if !self.manager.is_null() {
            unsafe { CloseServiceHandle(self.manager) };
        }
    }
}

impl NativeScm {
    fn new(owner: HANDLE, owner_pid: u32) -> Result<Self> {
        let manager =
            unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
        if manager.is_null() {
            bail!("OpenSCManager: {}", io::Error::last_os_error());
        }
        Ok(Self {
            manager,
            owner,
            owner_pid,
            runtime: None,
        })
    }

    fn open(&self, name: &str, access: u32) -> Result<ScHandle> {
        let name = wide(name);
        let handle = unsafe { OpenServiceW(self.manager, name.as_ptr(), access) };
        if handle.is_null() {
            bail!("OpenService {name:?}: {}", io::Error::last_os_error());
        }
        Ok(ScHandle(handle))
    }

    fn query_config(&self, name: &str) -> Result<ServiceConfig> {
        let service = self.open(name, SERVICE_QUERY_CONFIG)?;
        let mut needed = 0u32;
        let ok = unsafe { QueryServiceConfigW(service.0, std::ptr::null_mut(), 0, &mut needed) };
        if ok == 0 {
            let error = unsafe { GetLastError() };
            if error != 122 {
                bail!(
                    "QueryServiceConfig {name}: {}",
                    io::Error::from_raw_os_error(error as i32)
                );
            }
        }
        ensure!(needed > 0, "QueryServiceConfig {name}: empty configuration");
        let words = (needed as usize + 7) / 8;
        let mut buffer = vec![0u64; words];
        let capacity = (buffer.len() * 8) as u32;
        let ok = unsafe {
            QueryServiceConfigW(
                service.0,
                buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>(),
                capacity,
                &mut needed,
            )
        };
        if ok == 0 {
            bail!("QueryServiceConfig {name}: {}", io::Error::last_os_error());
        }
        let config = unsafe { &*(buffer.as_ptr() as *const QUERY_SERVICE_CONFIGW) };
        let image_path = pcwstr_to_string(config.lpBinaryPathName);
        let start_type = config.dwStartType;
        let mut dependencies = Vec::new();
        let mut pointer = config.lpDependencies;
        if !pointer.is_null() {
            loop {
                let value = pcwstr_to_string(pointer);
                if value.is_empty() {
                    break;
                }
                let advance = value.encode_utf16().count() + 1;
                pointer = unsafe { pointer.add(advance) };
                dependencies.push(value);
            }
        }
        Ok(ServiceConfig {
            image_path,
            start_type,
            dependencies,
        })
    }

    fn owner_alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.owner, 0) != WAIT_OBJECT }
    }

    fn snapshot_state(&self, name: &str) -> Result<Snapshot> {
        let service = self.open(name, SERVICE_QUERY_STATUS)?;
        let mut status = SERVICE_STATUS_PROCESS::default();
        let mut needed = 0u32;
        let ok = unsafe {
            QueryServiceStatusEx(
                service.0,
                SC_STATUS_PROCESS_INFO,
                (&raw mut status).cast(),
                std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            )
        };
        if ok == 0 {
            bail!("QueryServiceStatus {name}: {}", io::Error::last_os_error());
        }
        Ok(Snapshot {
            state: state_from_raw(status.dwCurrentState),
            pid: status.dwProcessId,
        })
    }

    fn validate_service(&self, name: &str) -> Result<()> {
        let root = self
            .runtime
            .as_deref()
            .context("Runtime root not resolved")?;
        let spec = spec_by_name(name)?;
        let config = self.query_config(name)?;
        ensure!(
            config
                .image_path
                .trim()
                .eq_ignore_ascii_case(&expected_image_path(root, spec)),
            "Unexpected registration for {name}"
        );
        let file = service_file(root, spec);
        if spec.name == ACCOUNT.name {
            ensure!(root == ROOTS[0], "外部账号服务不由本程序管理");
            verify_signed_file(Path::new(&file)).or_else(|_| {
                crate::signature::verify_signed(Path::new(&file), "Xiaomi Communications Co., Ltd.")
            })?;
        } else {
            verify_signed_file(Path::new(&file))?;
        }
        ensure!(config.start_type != SERVICE_DISABLED, "Disabled: {name}");
        for dependency in &config.dependencies {
            if dependency.is_empty() || dependency.starts_with('+') {
                continue;
            }
            let state = self.snapshot_state(dependency)?.state;
            ensure!(
                state == State::Running,
                "Dependency {dependency} is not running for {name}"
            );
        }
        Ok(())
    }

    fn start_service(&self, name: &str) -> Result<StartOutcome> {
        let service = self.open(name, SERVICE_START)?;
        if unsafe { StartServiceW(service.0, 0, std::ptr::null()) } != 0 {
            return Ok(StartOutcome::Started);
        }
        let error = unsafe { GetLastError() };
        Ok(if error == ERROR_SERVICE_ALREADY_RUNNING_CODE {
            StartOutcome::AlreadyRunning
        } else {
            StartOutcome::Failed(error)
        })
    }

    fn wait_state(&self, name: &str, target: u32, timeout: Duration) -> Result<Snapshot> {
        let started = Instant::now();
        loop {
            let snapshot = self.snapshot_state(name)?;
            if snapshot.state == state_from_raw(target) {
                return Ok(snapshot);
            }
            if started.elapsed() >= timeout {
                bail!("{name} did not reach service state {target}");
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn stop_service(&self, name: &str) -> Result<()> {
        let service = self.open(name, SERVICE_STOP)?;
        let mut status = SERVICE_STATUS::default();
        if unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) } == 0 {
            let error = unsafe { GetLastError() };
            if error != ERROR_SERVICE_NOT_ACTIVE_CODE {
                bail!(
                    "ControlService stop {name}: {}",
                    io::Error::from_raw_os_error(error as i32)
                );
            }
        }
        Ok(())
    }

    fn check_dependents(&self, name: &str) -> Result<()> {
        let service = self.open(name, SERVICE_ENUMERATE_DEPENDENTS)?;
        let mut needed = 0u32;
        let mut returned = 0u32;
        let ok = unsafe {
            EnumDependentServicesW(
                service.0,
                SERVICE_ACTIVE,
                std::ptr::null_mut(),
                0,
                &mut needed,
                &mut returned,
            )
        };
        if ok == 0 {
            let error = unsafe { GetLastError() };
            if error == ERROR_MORE_DATA_CODE {
                bail!("Another service depends on {name}");
            }
            bail!(
                "EnumDependentServices {name}: {}",
                io::Error::from_raw_os_error(error as i32)
            );
        }
        ensure!(returned == 0, "Another service depends on {name}");
        Ok(())
    }
}

impl Scm for NativeScm {
    fn snapshot(&mut self, name: &str) -> Result<Snapshot> {
        self.snapshot_state(name)
    }

    fn validate(&mut self, name: &str) -> Result<()> {
        self.validate_service(name)
    }

    fn start(&mut self, name: &str) -> Result<StartOutcome> {
        self.start_service(name)
    }

    fn wait_running(&mut self, name: &str) -> Result<Snapshot> {
        self.wait_state(name, SERVICE_RUNNING, Duration::from_secs(20))
    }

    fn wait_stopped(&mut self, name: &str) -> Result<()> {
        self.wait_state(name, SERVICE_STOPPED, Duration::from_secs(20))?;
        Ok(())
    }

    fn process_created(&mut self, pid: u32) -> Result<u64> {
        process_created(pid)
    }

    fn frontend_active(&mut self) -> bool {
        let mut excluded = vec![unsafe { GetCurrentProcessId() }];
        if self.owner_alive() {
            excluded.push(self.owner_pid);
        }
        frontend_active(&excluded).unwrap_or(true)
    }

    fn host_identities(&mut self) -> Result<Vec<(u32, u64)>> {
        host_identities(None)
    }

    fn validate_restore(&mut self, entry: &Owned) -> Result<()> {
        self.check_dependents(entry.name)
    }

    fn stop(&mut self, name: &str) -> Result<()> {
        self.stop_service(name)
    }
}

fn prepare(scm: &mut dyn Scm, account: bool) -> Result<Vec<(&'static str, State)>> {
    let mut initial = Vec::with_capacity(SPECS.len());
    for spec in account.then_some(ACCOUNT).into_iter().chain(SPECS) {
        let snapshot = scm.snapshot(spec.name)?;
        scm.validate(spec.name)?;
        match snapshot.state {
            State::Running | State::Stopped => initial.push((spec.name, snapshot.state)),
            other => bail!("Unstable state: {} ({other:?})", spec.name),
        }
    }
    Ok(initial)
}

fn start_services(
    scm: &mut dyn Scm,
    initial: &[(&'static str, State)],
    owned: &mut Vec<Owned>,
    cancelled: &mut dyn FnMut() -> bool,
) -> Result<Vec<Owned>> {
    for &(name, before) in initial {
        let spec = spec_by_name(name)?;
        if cancelled() {
            bail!("Launcher closed before startup completed");
        }
        if scm.frontend_active() {
            bail!("Another frontend or host is active");
        }
        let current = scm.snapshot(spec.name)?;
        if current.state == State::Running {
            continue;
        }
        if before != State::Stopped || current.state != State::Stopped {
            bail!("State changed: {}", spec.name);
        }
        scm.validate(spec.name)?;
        match scm.start(spec.name)? {
            StartOutcome::AlreadyRunning => {
                let _ = scm.wait_running(spec.name)?;
                continue;
            }
            StartOutcome::Failed(code) => bail!("Start {} failed ({code})", spec.name),
            StartOutcome::Started => {
                owned.push(Owned {
                    name: spec.name,
                    pid: 0,
                    created: 0,
                });
                let running = scm.wait_running(spec.name)?;
                ensure!(running.pid != 0, "No service PID: {}", spec.name);
                let index = owned.len() - 1;
                owned[index].pid = running.pid;
                owned[index].created = scm.process_created(running.pid)?;
            }
        }
    }
    let mut targets = Vec::with_capacity(initial.len());
    for &(name, _) in initial {
        let spec = spec_by_name(name)?;
        let snapshot = scm.snapshot(spec.name)?;
        ensure!(
            snapshot.state == State::Running,
            "Not running: {}",
            spec.name
        );
        ensure!(snapshot.pid != 0, "No service PID: {}", spec.name);
        let created = scm.process_created(snapshot.pid)?;
        targets.push(Owned {
            name: spec.name,
            pid: snapshot.pid,
            created,
        });
    }
    Ok(targets)
}

fn restore_one(scm: &mut dyn Scm, entry: &Owned, baseline: &[(u32, u64)]) -> Result<()> {
    if scm.frontend_active() {
        bail!("A frontend or host is active");
    }
    if new_host_active(scm, baseline) {
        bail!("A new XiaomiHost is active");
    }
    let current = scm.snapshot(entry.name)?;
    if current.state == State::Stopped {
        return Ok(());
    }
    ensure!(current.state == State::Running, "Service state changed");
    ensure!(
        entry.pid != 0 && current.pid == entry.pid,
        "Service instance changed"
    );
    ensure!(
        scm.process_created(current.pid)? == entry.created,
        "Service instance changed"
    );
    scm.validate(entry.name)?;
    scm.validate_restore(entry)?;
    scm.stop(entry.name)?;
    scm.wait_stopped(entry.name)?;
    Ok(())
}

fn restore_services(scm: &mut dyn Scm, owned: &[Owned], baseline: &[(u32, u64)]) -> usize {
    let mut failed = 0;
    // The other workers can request dist_service during their own shutdown.
    // Keep its original instance until the workers have finished.
    let reverse = owned.iter().rev();
    for entry in reverse
        .clone()
        .filter(|s| s.name != "dist_service")
        .chain(reverse.filter(|s| s.name == "dist_service"))
    {
        if restore_one(scm, entry, baseline).is_err() {
            failed += 1;
        }
    }
    failed
}

// A worker can request dist_service again while its peers are shutting down.
// Only consider a restart observed immediately after our successful shutdown.
fn settle_dist(scm: &mut dyn Scm, since: u64, delay: Duration) -> Result<()> {
    const DIST: &str = "dist_service";
    std::thread::sleep(delay);
    let current = scm.snapshot(DIST)?;
    if current.state == State::Stopped {
        return Ok(());
    }
    ensure!(
        current.state == State::Running && current.pid != 0,
        "dist transition"
    );
    let created = scm.process_created(current.pid)?;
    ensure!(created >= since, "Pre-existing dist instance");
    for spec in SPECS {
        if spec.name != DIST {
            ensure!(
                scm.snapshot(spec.name)?.state == State::Stopped,
                "Other service active"
            );
        }
    }
    let instance = Owned {
        name: DIST,
        pid: current.pid,
        created,
    };
    restore_one(scm, &instance, &[])?;
    std::thread::sleep(delay);
    ensure!(
        scm.snapshot(DIST)?.state == State::Stopped,
        "dist restarted again"
    );
    Ok(())
}

// Only a cold start of our own runtime can own a business host. Keep a handle
// throughout validation and shutdown so PID reuse cannot redirect the operation.
fn release_business_host(scm: &mut NativeScm, identity: (u32, u64)) -> Result<()> {
    use windows_sys::Win32::System::Threading::{
        PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
    };
    let (pid, created) = identity;
    let handle = RawHandle(unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED | SYNCHRONIZE_ACCESS | PROCESS_TERMINATE,
            0,
            pid,
        )
    });
    if handle.0.is_null() {
        return Ok(());
    }
    if unsafe { WaitForSingleObject(handle.0, 3000) } == WAIT_OBJECT {
        return Ok(());
    }
    let mut path = [0u16; 512];
    let mut size = path.len() as u32;
    ensure!(
        unsafe { QueryFullProcessImageNameW(handle.0, 0, path.as_mut_ptr(), &mut size) } != 0,
        "Unknown host path"
    );
    let expected = Path::new(ROOTS[0]).join("XiaomiHost.exe");
    ensure!(
        String::from_utf16(&path[..size as usize])?
            .eq_ignore_ascii_case(&expected.to_string_lossy()),
        "Foreign host"
    );
    verify_signed_file(&expected)?;
    ensure!(
        process_created(pid)? == created
            && scm.snapshot("XiaomiService")?.state == State::Stopped
            && scm.host_identities()? == [identity]
            && !scm.frontend_active(),
        "Host ownership changed"
    );
    ensure!(
        unsafe { TerminateProcess(handle.0, 0) } != 0
            && unsafe { WaitForSingleObject(handle.0, 3000) } == WAIT_OBJECT,
        "Host still active"
    );
    Ok(())
}

fn wait_for_idle(scm: &mut dyn Scm, baseline: &[(u32, u64)], timeout: Duration) -> bool {
    let started = Instant::now();
    loop {
        if !scm.frontend_active() && !new_host_active(scm, baseline) {
            return true;
        }
        if started.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

struct RawHandle(HANDLE);

impl Drop for RawHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct MutexHandle {
    handle: HANDLE,
    owned: bool,
}

impl MutexHandle {
    fn acquire(name: &str, initial_owner: bool) -> Result<Option<Self>> {
        let name = wide(name);
        let handle = unsafe {
            CreateMutexW(
                std::ptr::null(),
                if initial_owner { 1 } else { 0 },
                name.as_ptr(),
            )
        };
        if handle.is_null() {
            bail!("CreateMutex: {}", io::Error::last_os_error());
        }
        if initial_owner {
            let existed = unsafe { GetLastError() } == 183;
            if !existed {
                return Ok(Some(Self {
                    handle,
                    owned: true,
                }));
            }
        }
        let wait = unsafe { WaitForSingleObject(handle, 0) };
        if wait == WAIT_OBJECT || wait == WAIT_ABANDONED {
            return Ok(Some(Self {
                handle,
                owned: true,
            }));
        }
        unsafe { CloseHandle(handle) };
        Ok(None)
    }
}

impl Drop for MutexHandle {
    fn drop(&mut self) {
        if self.owned {
            unsafe { ReleaseMutex(self.handle) };
        }
        if !self.handle.is_null() {
            unsafe { CloseHandle(self.handle) };
        }
    }
}

struct EventSet {
    ready: HANDLE,
    started: HANDLE,
    #[allow(dead_code)]
    safe: HANDLE,
    release: HANDLE,
}

impl EventSet {
    fn create(token: &str) -> Result<Self> {
        Self::make(token, true)
    }

    fn open(token: &str) -> Result<Self> {
        Self::make(token, false)
    }

    fn make(token: &str, create: bool) -> Result<Self> {
        let mut handles: [HANDLE; 4] = [std::ptr::null_mut(); 4];
        for (index, suffix) in ["ready", "started", "safe", "release"].iter().enumerate() {
            let name = wide(&format!(r"Local\XiaomiConnect-{token}-{suffix}"));
            let handle = unsafe {
                if create {
                    CreateEventW(std::ptr::null(), 1, 0, name.as_ptr())
                } else {
                    OpenEventW(EVENT_SYNC_MODIFY, 0, name.as_ptr())
                }
            };
            if handle.is_null() {
                let error = io::Error::last_os_error();
                for prior in handles {
                    if !prior.is_null() {
                        unsafe { CloseHandle(prior) };
                    }
                }
                bail!(
                    "{} event: {error}",
                    if create { "CreateEvent" } else { "OpenEvent" }
                );
            }
            handles[index] = handle;
        }
        Ok(Self {
            ready: handles[0],
            started: handles[1],
            safe: handles[2],
            release: handles[3],
        })
    }
}

impl Drop for EventSet {
    fn drop(&mut self) {
        for handle in [self.ready, self.started, self.safe, self.release] {
            if !handle.is_null() {
                unsafe { CloseHandle(handle) };
            }
        }
    }
}

fn new_token() -> String {
    let state = std::collections::hash_map::RandomState::new();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut first = state.build_hasher();
    first.write_u128(now);
    first.write_u32(std::process::id());
    let mut second = state.build_hasher();
    second.write_u128(now.rotate_left(41));
    second.write_u64((&state as *const _ as usize) as u64);
    format!("{:016x}{:016x}", first.finish(), second.finish())
}

fn helper_params(token: &str, owner_pid: u32, owner_start: u64) -> String {
    format!("--managed-helper {token} {owner_pid} {owner_start}")
}

struct HelperArgs {
    token: String,
    owner_pid: u32,
    owner_start: u64,
}

fn parse_helper_args(args: &[String]) -> Result<HelperArgs> {
    ensure!(args.len() == 5, "Invalid helper arguments");
    ensure!(args[1] == "--managed-helper", "Invalid helper mode");
    let token = &args[2];
    ensure!(
        token.len() == 32 && token.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "Invalid helper token"
    );
    let owner_pid: u32 = args[3].parse().context("Invalid owner PID")?;
    let owner_start: u64 = args[4].parse().context("Invalid owner start")?;
    ensure!(owner_pid > 0 && owner_start > 0, "Invalid owner identity");
    Ok(HelperArgs {
        token: token.clone(),
        owner_pid,
        owner_start,
    })
}

pub fn is_helper_invocation(args: &[String]) -> bool {
    args.get(1).is_some_and(|value| value == "--managed-helper")
}

pub fn is_bare_invocation(raw: &[OsString]) -> bool {
    raw.len() == 1
        || (raw.len() == 2 && raw[1].to_str() == Some("--background"))
        || (raw.len() == 3 && raw[1] == "--managed-check-pages" && !raw[2].is_empty())
}

const HANDOFF: &str = "MICONNECT_WAIT_PARENT";

pub fn relaunch(flag: Option<&str>) -> Result<()> {
    let pid = std::process::id();
    std::process::Command::new(std::env::current_exe()?)
        .args(flag)
        .env(HANDOFF, format!("{pid}:{}", process_created(pid)?))
        .spawn()?;
    Ok(())
}

fn handoff_parent(value: &str, parent: u32) -> Option<u64> {
    let (pid, start) = value.split_once(':')?;
    if parent == 0 || pid.parse::<u32>().ok()? != parent {
        return None;
    }
    start.parse().ok()
}

pub fn wait_for_relaunch() -> Result<()> {
    let Ok(value) = std::env::var(HANDOFF) else {
        return Ok(());
    };
    let own = std::process::id();
    let Some((_, parent, _)) = snapshot_processes()?
        .into_iter()
        .find(|(pid, _, _)| *pid == own)
    else {
        return Ok(());
    };
    if let Some(start) = handoff_parent(&value, parent)
        && let Ok(owner) = open_owner(parent, start)
    {
        ensure!(
            unsafe { WaitForSingleObject(owner.0, 10000) } == WAIT_OBJECT,
            "上一窗口尚未退出，请稍后重试。"
        );
    }
    Ok(())
}

#[test]
fn handoff_only_waits_for_the_direct_parent() {
    assert_eq!(handoff_parent("42:123", 42), Some(123));
    assert_eq!(handoff_parent("42:123", 7), None);
    assert_eq!(handoff_parent("42:bad", 42), None);
    assert_eq!(handoff_parent("0:0", 0), None);
}

fn open_owner(pid: u32, expected_start: u64) -> Result<RawHandle> {
    let handle = unsafe { OpenProcess(SYNCHRONIZE_ACCESS | PROCESS_QUERY_LIMITED, 0, pid) };
    if handle.is_null() {
        bail!("Launcher unavailable: {}", io::Error::last_os_error());
    }
    match process_created(pid) {
        Ok(actual) if actual == expected_start => Ok(RawHandle(handle)),
        Ok(_) => {
            unsafe { CloseHandle(handle) };
            bail!("Launcher identity changed");
        }
        Err(error) => {
            unsafe { CloseHandle(handle) };
            Err(error)
        }
    }
}

fn event_signaled(handle: HANDLE) -> bool {
    unsafe { WaitForSingleObject(handle, 0) == WAIT_OBJECT }
}

fn helper_run(args: &[String]) -> Result<i32> {
    let parsed = parse_helper_args(args)?;
    let owner = open_owner(parsed.owner_pid, parsed.owner_start)?;
    let events = EventSet::open(&parsed.token)?;
    let mutex = MutexHandle::acquire(MUTEX_GLOBAL, false)?
        .context("A service manager is already active")?;
    let mut scm = NativeScm::new(owner.0, parsed.owner_pid)?;
    if scm.frontend_active() {
        bail!("A service manager or frontend is already active");
    }
    let xiaomi = scm.query_config("XiaomiService")?;
    let root = resolve_runtime(&xiaomi.image_path)
        .context("Unsupported XiaomiService path")?
        .to_owned();
    deploy::check_runtime(Path::new(&root))?;
    verify_signed_file(Path::new(&format!("{root}\\{HOST_FILE}")))?;
    let account = root == ROOTS[0] && deploy::owns_account()?;
    scm.runtime = Some(root);
    let initial = prepare(&mut scm, account)?;
    let mut baseline = scm.host_identities()?;
    let cold_managed = baseline.is_empty()
        && scm.runtime.as_deref() == Some(ROOTS[0])
        && initial.iter().all(|(_, state)| *state == State::Stopped);
    let mut owned: Vec<Owned> = Vec::new();
    let owner_handle = owner.0;
    let release_handle = events.release;
    let mut cancelled = || event_signaled(owner_handle) || event_signaled(release_handle);
    let start_result = start_services(&mut scm, &initial, &mut owned, &mut cancelled);
    // Only admit children observed during startup. Later replacements still block cleanup.
    if let Some(service) = owned.iter().find(|s| s.name == "XiaomiService")
        && let Ok(children) = host_identities(Some(service))
        && process_created(service.pid).ok() == Some(service.created)
    {
        baseline.extend(children);
    }
    let mut exit_code = 1;
    let mut all_targets = Vec::new();
    let startup_error = start_result.as_ref().err().map(|e| format!("{e:#}"));
    if let Ok(targets) = start_result {
        all_targets = targets;
        if unsafe { SetEvent(events.ready) } != 0 {
            while !event_signaled(owner.handle()) && !event_signaled(events.release) {
                std::thread::sleep(Duration::from_millis(250));
            }
            if event_signaled(events.started) {
                exit_code = 0;
            }
        }
    }
    let mut targets = if exit_code == 0 {
        all_targets
    } else {
        owned.clone()
    };
    if !targets.is_empty() {
        if !wait_for_idle(&mut scm, &baseline, Duration::from_secs(15)) {
            exit_code = 2;
        } else {
            // Stop the supervisor before its workers to avoid automatic relaunch.
            let shutdown_start = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|t| 116_444_736_000_000_000 + (t.as_nanos() / 100) as u64)
                .unwrap_or(u64::MAX);
            if cold_managed
                && let [identity] = baseline.as_slice()
                && let Some(service) = owned.iter().find(|s| s.name == "XiaomiService")
                && service.pid != 0
                && service.created != 0
            {
                targets.retain(|s| s.name != "XiaomiService");
                if restore_one(&mut scm, service, &baseline).is_err()
                    || release_business_host(&mut scm, *identity).is_err()
                {
                    exit_code = 2;
                }
            }
            if restore_services(&mut scm, &targets, &baseline) > 0 {
                exit_code = 2;
            }
            if exit_code == 0
                && cold_managed
                && owned.len() == initial.len()
                && settle_dist(&mut scm, shutdown_start, Duration::from_secs(3)).is_err()
            {
                exit_code = 2;
            }
        }
    }
    drop(scm);
    drop(mutex);
    drop(events);
    drop(owner);
    if let Some(reason) = startup_error {
        let rollback = if exit_code == 2 {
            "部分服务未能恢复，请检查服务状态。"
        } else {
            ""
        };
        bail!("{reason}\n{rollback}");
    }
    Ok(exit_code)
}

impl RawHandle {
    fn handle(&self) -> HANDLE {
        self.0
    }
}

pub fn helper_main(args: &[String]) -> i32 {
    match helper_run(args) {
        Ok(code) => code,
        Err(error) => {
            show_error(&format!("小米互联服务启动失败\n{error:#}"));
            3
        }
    }
}

fn shell_execute_elevated(exe: &Path, parameters: &str) -> Result<OwnedHandle> {
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide(parameters);
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = 0;
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(1223) {
            return Err(error).context("已取消管理员授权");
        }
        bail!("无法启动服务管理进程：{error}");
    }
    if info.hProcess.is_null() {
        bail!("UAC helper process handle unavailable");
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}

pub struct ManagedGuard {
    events: EventSet,
    _mutex: MutexHandle,
    helper: Option<OwnedHandle>,
}

impl ManagedGuard {
    fn new(events: EventSet, mutex: MutexHandle) -> Self {
        Self {
            events,
            _mutex: mutex,
            helper: None,
        }
    }
}

impl Drop for ManagedGuard {
    fn drop(&mut self) {
        if !self.events.release.is_null() {
            unsafe { SetEvent(self.events.release) };
        }
        if let Some(helper) = self.helper.take() {
            let handle = helper.as_raw_handle() as HANDLE;
            let mut code = 0;
            if unsafe { WaitForSingleObject(handle, 180_000) } != WAIT_OBJECT
                || unsafe { GetExitCodeProcess(handle, &mut code) } == 0
            {
                show_error("无法确认服务清理结果，请检查 Windows 服务状态。");
            } else if code == 2 {
                show_error(
                    "部分小米服务已保留。其他客户端可能正在使用服务，或服务实例已发生变化。",
                );
            }
        }
    }
}

pub fn launch_bare() -> Result<ManagedGuard> {
    let mutex = MutexHandle::acquire(MUTEX_LOCAL, true)?.context("MiConnect 正在启动或已在运行")?;
    let own_pid = std::process::id();
    if frontend_active(&[own_pid]).unwrap_or(true) {
        bail!("请先退出已有的互联前端与宿主");
    }
    let token = new_token();
    let events = EventSet::create(&token)?;
    let mut guard = ManagedGuard::new(events, mutex);
    let owner_start = process_created(own_pid)?;
    let exe = std::env::current_exe()?;
    let parameters = helper_params(&token, own_pid, owner_start);
    let helper = shell_execute_elevated(&exe, &parameters)?;
    let helper_raw = helper.as_raw_handle() as HANDLE;
    let helper_pid = unsafe { GetProcessId(helper_raw) };
    ensure!(helper_pid != 0, "UAC helper PID unavailable");
    guard.helper = Some(helper);
    let started = Instant::now();
    loop {
        if event_signaled(guard.events.ready) {
            break;
        }
        if unsafe { WaitForSingleObject(helper_raw, 0) } == WAIT_OBJECT {
            let mut code = 0u32;
            unsafe { GetExitCodeProcess(helper_raw, &mut code) };
            if code == 3 {
                // The helper already displayed the detailed error.
                bail!(ReportedError);
            }
            bail!("服务管理进程提前退出，退出码 {code}。");
        }
        if started.elapsed() > Duration::from_secs(240) {
            bail!("等待小米互联服务启动超时。");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if frontend_active(&[own_pid, helper_pid]).unwrap_or(true) {
        bail!("启动期间检测到其他互联客户端，请退出后重试。");
    }
    let event_name = format!(r"Local\XiaomiConnect-{token}-safe");
    let opened_event = format!(r"Local\XiaomiConnect-{token}-started");
    unsafe {
        std::env::set_var("XIAOMICONNECT_RESTORE_EVENT", event_name);
        std::env::set_var("XIAOMICONNECT_HOST_OPENED_EVENT", opened_event);
    }
    Ok(guard)
}

#[derive(Debug)]
pub struct ReportedError;
impl std::fmt::Display for ReportedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("服务启动失败")
    }
}
impl std::error::Error for ReportedError {}

pub fn show_error(message: &str) {
    let text = wide(message);
    let title = wide("MiConnect");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            0x0000_0010 | 0x0001_0000,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Clone)]
    struct MockService {
        state: State,
        pid: u32,
    }

    struct MockScm {
        services: HashMap<&'static str, MockService>,
        log: Vec<String>,
        busy: bool,
        hosts: Vec<(u32, u64)>,
        failure: Option<&'static str>,
        concurrent: Option<&'static str>,
    }

    impl MockScm {
        fn new() -> Self {
            let mut services = HashMap::new();
            for (index, spec) in SPECS.iter().enumerate() {
                services.insert(
                    spec.name,
                    MockService {
                        state: State::Stopped,
                        pid: 10 + index as u32,
                    },
                );
            }
            Self {
                services,
                log: Vec::new(),
                busy: false,
                hosts: Vec::new(),
                failure: None,
                concurrent: None,
            }
        }

        fn initial(&self) -> Vec<(&'static str, State)> {
            SPECS
                .iter()
                .map(|spec| (spec.name, self.services[spec.name].state))
                .collect()
        }

        fn set_running(&mut self, names: &[&'static str]) {
            for name in names {
                if let Some(service) = self.services.get_mut(name) {
                    service.state = State::Running;
                }
            }
        }
    }

    impl Scm for MockScm {
        fn snapshot(&mut self, name: &str) -> Result<Snapshot> {
            let service = self
                .services
                .get(name)
                .with_context(|| format!("missing mock service {name}"))?;
            Ok(Snapshot {
                state: service.state,
                pid: service.pid,
            })
        }

        fn validate(&mut self, _name: &str) -> Result<()> {
            Ok(())
        }

        fn start(&mut self, name: &str) -> Result<StartOutcome> {
            if self.failure == Some(name) {
                return Ok(StartOutcome::Failed(8));
            }
            let index = SPECS
                .iter()
                .position(|spec| spec.name == name)
                .unwrap_or(SPECS.len()) as u32;
            let pid = 200 + self.log.len() as u32 + index;
            let service = self.services.get_mut(name).unwrap();
            service.state = State::Running;
            service.pid = pid;
            self.log.push(format!("start:{name}"));
            if self.concurrent == Some(name) {
                return Ok(StartOutcome::AlreadyRunning);
            }
            Ok(StartOutcome::Started)
        }

        fn wait_running(&mut self, name: &str) -> Result<Snapshot> {
            self.snapshot(name)
        }

        fn wait_stopped(&mut self, name: &str) -> Result<()> {
            ensure!(
                self.snapshot(name)?.state == State::Stopped,
                "mock service {name} not stopped"
            );
            Ok(())
        }

        fn process_created(&mut self, pid: u32) -> Result<u64> {
            Ok(1000 + pid as u64)
        }

        fn frontend_active(&mut self) -> bool {
            self.busy
        }

        fn host_identities(&mut self) -> Result<Vec<(u32, u64)>> {
            Ok(self.hosts.clone())
        }

        fn validate_restore(&mut self, _entry: &Owned) -> Result<()> {
            Ok(())
        }

        fn stop(&mut self, name: &str) -> Result<()> {
            let service = self.services.get_mut(name).unwrap();
            service.state = State::Stopped;
            self.log.push(format!("stop:{name}"));
            Ok(())
        }
    }

    #[test]
    fn settle_only_recent_isolated_dist_restart() -> Result<()> {
        let mut scm = MockScm::new();
        scm.set_running(&["dist_service"]);
        assert!(settle_dist(&mut scm, 2000, Duration::ZERO).is_err());
        scm.busy = true;
        assert!(settle_dist(&mut scm, 1000, Duration::ZERO).is_err());
        scm.busy = false;
        scm.hosts.push((34, 2000));
        assert!(settle_dist(&mut scm, 1000, Duration::ZERO).is_err());
        scm.hosts.clear();
        scm.set_running(&["MAFSvr"]);
        assert!(settle_dist(&mut scm, 1000, Duration::ZERO).is_err());
        assert!(scm.log.is_empty());
        scm.services.get_mut("MAFSvr").unwrap().state = State::Stopped;
        settle_dist(&mut scm, 1000, Duration::ZERO)?;
        settle_dist(&mut scm, 1000, Duration::ZERO)?;
        assert_eq!(scm.log, ["stop:dist_service"]);
        Ok(())
    }

    #[test]
    fn runtime_root_and_registration_are_strict() {
        for root in ROOTS {
            let image = expected_image_path(root, &SPECS[0]);
            assert_eq!(resolve_runtime(&image), Some(root));
            assert_eq!(resolve_runtime(&format!("  {image}  ")), Some(root));
            assert!(image_path_matches(root, "XiaomiService", &image).unwrap());
        }
        assert_eq!(
            resolve_runtime(&format!("\"{}\\XiaomiService.exe\" --other", ROOTS[0])),
            None
        );
        assert_eq!(
            resolve_runtime(&format!("{}\\XiaomiService.exe --service", ROOTS[0])),
            None
        );
        assert_eq!(resolve_runtime(r"C:\Temp\XiaomiService.exe"), None);
        assert!(
            image_path_matches(
                ROOTS[1],
                "MAFSvr",
                &format!("\"{}\\MiSmartShare\\MAFSvr.exe\"", ROOTS[1])
            )
            .unwrap()
        );
        assert!(!image_path_matches(ROOTS[1], "MAFSvr", r"C:\Temp\MAFSvr.exe").unwrap());
        assert!(
            !image_path_matches(
                ROOTS[1],
                "MAFSvr",
                &format!(r"{}\MiSmartShare\MAFSvr.exe", ROOTS[1])
            )
            .unwrap()
        );
        assert!(spec_by_name("unknown").is_err());
    }

    #[test]
    fn frontend_names_and_helper_arguments() {
        for name in [
            "MiSmartShareHost.exe",
            "MiSmartShareHost",
            "HyperFluent.Desktop.exe",
            "MiConnect.exe",
            "miconnect-probe.exe",
            "xiaomi-connect.exe",
            "XiaomiProbe.EXE",
            "XiaomiPCManager.exe",
        ] {
            assert!(is_frontend_name(name), "{name}");
        }
        for name in [
            "explorer.exe",
            "XiaomiHost.exe",
            "xiaomi-connect-helper.exe",
        ] {
            assert!(!is_frontend_name(name), "{name}");
        }
        let token = "0123456789abcdef0123456789abcdef";
        let params = helper_params(token, 4242, 987654321);
        let args = vec![
            "xiaomi-connect.exe".to_owned(),
            "--managed-helper".to_owned(),
            token.to_owned(),
            "4242".to_owned(),
            "987654321".to_owned(),
        ];
        assert_eq!(args[1..].join(" "), params);
        assert!(is_helper_invocation(&args));
        let parsed = parse_helper_args(&args).unwrap();
        assert_eq!(parsed.token, token);
        assert_eq!(parsed.owner_pid, 4242);
        assert_eq!(parsed.owner_start, 987654321);
        for bad in [
            vec!["exe".into(), "--managed-helper".into()],
            vec![
                "exe".into(),
                "--managed-helper".into(),
                "short".into(),
                "1".into(),
                "2".into(),
            ],
            vec![
                "exe".into(),
                "--managed-helper".into(),
                token.into(),
                "0".into(),
                "2".into(),
            ],
            vec![
                "exe".into(),
                "--managed-helper".into(),
                token.into(),
                "1".into(),
                "x".into(),
            ],
        ] {
            assert!(parse_helper_args(&bad).is_err());
        }
        assert!(is_bare_invocation(&["app.exe".into()]));
        assert!(is_bare_invocation(&[
            "app.exe".into(),
            "--background".into()
        ]));
        assert!(!is_bare_invocation(&["app.exe".into(), "--own".into()]));
        for (flag, expected) in [
            ("--managed-check-pages", true),
            ("--check-pages", false),
            ("--send", false),
        ] {
            assert_eq!(
                is_bare_invocation(&["app.exe".into(), flag.into(), "log".into()]),
                expected
            );
        }
    }

    #[test]
    fn managed_account_starts_before_runtime_and_stops_on_exit() -> Result<()> {
        let mut scm = MockScm::new();
        scm.services.insert(
            "MiService",
            MockService {
                state: State::Stopped,
                pid: 0,
            },
        );
        let initial = prepare(&mut scm, true)?;
        let targets = start_services(&mut scm, &initial, &mut Vec::new(), &mut || false)?;
        assert_eq!(scm.log[0], "start:MiService");
        assert_eq!(restore_services(&mut scm, &targets, &[]), 0);
        assert_eq!(scm.services["MiService"].state, State::Stopped);
        Ok(())
    }

    #[test]
    fn cold_start_stops_dist_after_its_consumers() -> Result<()> {
        let mut scm = MockScm::new();
        let initial = scm.initial();
        let mut owned = Vec::new();
        let targets = start_services(&mut scm, &initial, &mut owned, &mut || false)?;
        assert_eq!(owned.len(), 6);
        assert_eq!(targets.len(), 6);
        assert_eq!(restore_services(&mut scm, &targets, &[]), 0);
        assert_eq!(
            scm.log.join(","),
            "start:XiaomiService,start:MAFSvr,start:micont_service,start:DistributedService,start:handoff_service,start:dist_service,stop:handoff_service,stop:DistributedService,stop:micont_service,stop:MAFSvr,stop:XiaomiService,stop:dist_service"
        );
        Ok(())
    }

    #[test]
    fn preexisting_and_concurrent_starts_are_not_owned_on_startup() -> Result<()> {
        let mut scm = MockScm::new();
        scm.set_running(&["XiaomiService", "MAFSvr"]);
        scm.concurrent = Some("micont_service");
        let initial = scm.initial();
        let mut owned = Vec::new();
        let targets = start_services(&mut scm, &initial, &mut owned, &mut || false)?;
        assert_eq!(owned.len(), 3);
        assert_eq!(targets.len(), 6);
        scm.busy = true;
        assert_eq!(restore_services(&mut scm, &targets, &[]), 6);
        for name in ["XiaomiService", "MAFSvr", "micont_service"] {
            assert_eq!(scm.services[name].state, State::Running, "{name}");
        }
        Ok(())
    }

    #[test]
    fn preexisting_services_are_stopped_on_normal_exit_with_baseline_host() -> Result<()> {
        let mut scm = MockScm::new();
        scm.set_running(&[
            "XiaomiService",
            "MAFSvr",
            "micont_service",
            "DistributedService",
            "handoff_service",
            "dist_service",
        ]);
        scm.hosts = vec![(17, 100)];
        let initial = scm.initial();
        let mut owned = Vec::new();
        let targets = start_services(&mut scm, &initial, &mut owned, &mut || false)?;
        assert!(owned.is_empty());
        assert_eq!(targets.len(), 6);
        assert!(!new_host_active(&mut scm, &[(17, 100)]));
        assert_eq!(restore_services(&mut scm, &targets, &[(17, 100)]), 0);
        for name in [
            "XiaomiService",
            "MAFSvr",
            "micont_service",
            "DistributedService",
            "handoff_service",
            "dist_service",
        ] {
            assert_eq!(scm.services[name].state, State::Stopped, "{name}");
        }
        Ok(())
    }

    #[test]
    fn partial_start_failure_rolls_back_only_owned() -> Result<()> {
        let mut scm = MockScm::new();
        scm.set_running(&["XiaomiService"]);
        scm.failure = Some("micont_service");
        let initial = scm.initial();
        let mut owned = Vec::new();
        assert!(start_services(&mut scm, &initial, &mut owned, &mut || false).is_err());
        assert_eq!(owned.len(), 1);
        assert_eq!(owned[0].name, "MAFSvr");
        assert_eq!(restore_services(&mut scm, &owned, &[]), 0);
        assert_eq!(scm.services["XiaomiService"].state, State::Running);
        assert_eq!(scm.services["MAFSvr"].state, State::Stopped);
        assert_eq!(scm.services["micont_service"].state, State::Stopped);
        Ok(())
    }

    #[test]
    fn cancellation_before_start_does_nothing() {
        let mut scm = MockScm::new();
        let initial = scm.initial();
        let mut owned = Vec::new();
        assert!(start_services(&mut scm, &initial, &mut owned, &mut || true).is_err());
        assert!(owned.is_empty());
        assert!(scm.log.is_empty());
    }

    #[test]
    fn repeated_start_does_not_duplicate_ownership() -> Result<()> {
        let mut scm = MockScm::new();
        let initial = scm.initial();
        let mut owned = Vec::new();
        let targets = start_services(&mut scm, &initial, &mut owned, &mut || false)?;
        let before = scm.log.len();
        let again = start_services(&mut scm, &initial, &mut owned, &mut || false)?;
        assert_eq!(owned.len(), 6);
        assert_eq!(targets.len(), 6);
        assert_eq!(again.len(), 6);
        assert_eq!(scm.log.len(), before);
        Ok(())
    }

    #[test]
    fn active_frontend_or_new_host_blocks_restore() -> Result<()> {
        let mut scm = MockScm::new();
        let initial = scm.initial();
        let mut owned = Vec::new();
        let targets = start_services(&mut scm, &initial, &mut owned, &mut || false)?;
        let before = scm.log.len();
        scm.busy = true;
        assert_eq!(restore_services(&mut scm, &targets, &[]), 6);
        assert_eq!(scm.log.len(), before);
        assert_eq!(scm.services["XiaomiService"].state, State::Running);

        scm.busy = false;
        scm.hosts = vec![(17, 100)];
        assert!(!new_host_active(&mut scm, &[(17, 100)]));
        assert_eq!(restore_services(&mut scm, &targets, &[(17, 99)]), 6);
        assert_eq!(scm.log.len(), before);
        assert_eq!(restore_services(&mut scm, &targets, &[(17, 100)]), 0);
        Ok(())
    }

    #[test]
    #[ignore = "read-only live check: requires installed Xiaomi runtime 6.0.2.47"]
    fn live_native_signature_verifies_actual_six_services_and_host() -> Result<()> {
        let root = ROOTS
            .iter()
            .copied()
            .find(|root| {
                SPECS
                    .iter()
                    .all(|spec| std::path::Path::new(&service_file(root, spec)).is_file())
                    && std::path::Path::new(&format!("{root}\\{HOST_FILE}")).is_file()
            })
            .context("installed Xiaomi runtime 6.0.2.47 files not found")?;
        for spec in SPECS {
            verify_signed_file(std::path::Path::new(&service_file(root, &spec)))
                .with_context(|| format!("service signature failed: {}", spec.name))?;
        }
        verify_signed_file(std::path::Path::new(&format!("{root}\\{HOST_FILE}")))
            .context("host signature failed")?;
        Ok(())
    }

    #[test]
    fn only_startup_children_of_the_same_service_are_admitted() {
        let service = Owned {
            name: "XiaomiService",
            pid: 9984,
            created: 100,
        };
        assert!(startup_child(&service, 9984, 101));
        assert!(!startup_child(&service, 9984, 99));
        assert!(!startup_child(&service, 9985, 101));
        assert!(!startup_child(
            &Owned {
                name: "MAFSvr",
                ..service
            },
            9984,
            101
        ));
    }

    #[test]
    fn changed_service_identity_is_retained() -> Result<()> {
        let mut scm = MockScm::new();
        let initial = scm.initial();
        let mut owned = Vec::new();
        let targets = start_services(&mut scm, &initial, &mut owned, &mut || false)?;
        scm.services.get_mut("dist_service").unwrap().pid = 999;
        let before = scm.log.len();
        assert_eq!(restore_services(&mut scm, &targets, &[]), 1);
        assert_eq!(scm.services["dist_service"].state, State::Running);
        assert_eq!(scm.log.len(), before + 5);
        Ok(())
    }
}
