use super::*;
use std::{
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions},
    sync::watch,
    time::{sleep, timeout},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    System::Pipes::GetNamedPipeClientProcessId,
};

const ROOTS: [&str; 3] = [
    r"C:\Program Files\XiaomiConnect\Runtime\6.0.2.47",
    r"C:\Program Files\HyperFluent\Runtime\6.0.2.47",
    r"C:\Program Files\MI\XiaomiPCManager\6.0.2.47",
];
fn runtime_root() -> Result<&'static Path> {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let system = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut selected = None;
    for (name, member) in [
        ("XiaomiService", "XiaomiService.exe"),
        ("MAFSvr", r"MiSmartShare\MAFSvr.exe"),
        ("micont_service", r"MiSmartShare\micont_service.exe"),
        ("DistributedService", r"MiSmartShare\DistributedService.exe"),
        ("handoff_service", r"MiSmartShare\handoff\handoff_svc.exe"),
        ("dist_service", r"MiSmartShare\dist_service.exe"),
    ] {
        let key = match system.open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{name}")) {
            Ok(k) => k,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        let path: String = key.get_value("ImagePath")?;
        let suffix = if name == "XiaomiService" {
            " --service"
        } else {
            ""
        };
        let root = ROOTS
            .iter()
            .copied()
            .find(|r| {
                path.trim()
                    .eq_ignore_ascii_case(&format!(r#""{r}\{member}"{suffix}"#))
            })
            .context("服务路径不受支持")?;
        ensure!(
            selected.is_none_or(|prior| prior == root),
            "服务来自不同运行时"
        );
        selected = Some(root);
    }
    let root = selected
        .or_else(|| {
            ROOTS
                .into_iter()
                .find(|r| Path::new(r).join(Devices.target().1).is_file())
        })
        .context("缺少互联运行时")?;
    crate::managed::deploy::check_runtime(Path::new(root))?;
    Ok(Path::new(root))
}
async fn signed_host(exe: &str) -> Result<std::path::PathBuf> {
    let path = runtime_root()?.join(exe);
    let file = path.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        ensure!(file.is_file(), "缺少原厂宿主");
        crate::signature::verify_signed(&file, crate::signature::XIAOMI_PUBLISHER)
            .context("宿主签名校验失败")?;
        Ok(())
    })
    .await??;
    Ok(path)
}
const LIST: &str = "smartshare.deviceCenter.getDeviceList";
const CHANGED: &str = "smartshare.deviceCenter.event.devicesChanged";
const CONNECTION: &str = "smartshare.connection.event.deviceListGetResult";
const LIMIT: usize = 4 * 1024 * 1024;

mod archive;
mod battery;
pub fn will_archive(paths: &[std::path::PathBuf]) -> bool {
    archive::needs_archive(paths)
}
mod controls;
mod more;
mod services;
pub mod shell;
pub use controls::{
    Control, Controls, Link, LinkState, Operation, UtilityDevice, UtilityOperation, mode_name,
};
pub use more::shortcuts;
pub use more::{
    AccountAction, CallAction, CameraSource, CastMode, CastVerification, CastWindow, Choice,
    ChoiceKind, EarphoneAction, MoreRequest, MoreState, NoticeAction, NoticeKind, Section,
    Television, Toggle, ToggleKind,
};
pub use services::ServiceReport;
async fn call(q: Query, owner: Option<u32>, method: &str, params: Value) -> Result<Value> {
    call_timeout(q, owner, method, params, Duration::from_secs(8)).await
}
async fn call_timeout(
    q: Query,
    owner: Option<u32>,
    method: &str,
    params: Value,
    duration: Duration,
) -> Result<Value> {
    guarded_call(q, owner, method, params, duration, || true).await
}
async fn guarded_call(
    q: Query,
    owner: Option<u32>,
    method: &str,
    params: Value,
    duration: Duration,
    allowed: impl FnOnce() -> bool,
) -> Result<Value> {
    timeout(duration, async {
        let (pipe, exe) = q.target();
        let mut p = ClientOptions::new().open(pipe)?;
        let pid = verify(&p, exe)?;
        ensure!(owner.is_none_or(|id| id == pid), "host changed");
        let bytes = match q {
            Cpu => invoke(method, &params.to_string()),
            Devices => invoke(
                "Invoke",
                &json!({"jsonrpc":"2.0","method":method,"params":params,"id":1}).to_string(),
            ),
        };
        ensure!(allowed(), "粘贴目标或记录已变化");
        p.write_all(&bytes).await?;
        let mut header = [0; 29];
        p.read_exact(&mut header).await?;
        let n = u32::from_be_bytes(header[25..].try_into()?) as usize;
        ensure!(n <= LIMIT, "oversized reply");
        let mut frame = header.to_vec();
        frame.resize(30 + n, 0);
        p.read_exact(&mut frame[29..]).await?;
        let v = reply(&frame[..])?;
        let obj = match q {
            Cpu => &v,
            Devices => {
                ensure!(
                    v["id"] == 1 && v.get("error").is_none(),
                    "RPC error {:?}",
                    v["error"]["code"].as_i64()
                );
                &v["result"]
            }
        };
        ensure!(
            obj["code"] == 0 || obj["code"] == "0",
            "business error {:?}",
            obj["code"].as_i64()
        );
        Ok(obj["data"].clone())
    })
    .await
    .context("RPC timeout")?
}
async fn rpc(owner: Option<u32>, method: &str, params: Value) -> Result<Value> {
    call(Devices, owner, method, params).await
}
type PendingSend = watch::Sender<Option<std::sync::Arc<[std::path::PathBuf]>>>;

#[derive(Default, Clone)]
struct Cache {
    tools: Tools,
    pending_send: Option<PendingSend>,
    transfer_inflight: bool,
    transfer_uncertain: bool,
    controls: Controls,
    more: MoreState,
    levels: battery::Levels,
    services: ServiceReport,
    catalog: Option<Snapshot>,
    connections: Option<Snapshot>,
    revision: u64,
    catalog_revision: u64,
    failed_catalog_revision: Option<u64>,
    completed_refresh: Option<Instant>,
}
#[derive(Clone)]
struct Snapshot {
    devices: Vec<Value>,
    cached: Option<bool>,
    updated: Instant,
}
#[derive(Default)]
struct StartupRetries(usize);
impl StartupRetries {
    fn due(&mut self, c: &Cache, elapsed: u64) -> bool {
        const TIMES: [u64; 3] = [2, 5, 10];
        if !c.services.ready()
            || !c
                .catalog
                .as_ref()
                .is_some_and(|s| s.cached == Some(true) && s.devices.is_empty())
        {
            self.0 = TIMES.len();
        }
        if TIMES.get(self.0).is_some_and(|t| elapsed >= *t) {
            self.0 += 1;
            return true;
        }
        false
    }
}
impl Cache {
    fn locally_idle(&self) -> bool {
        !self.tools.transfers_busy()
            && !self.transfer_inflight
            && !self.transfer_uncertain
            && self.controls.idle_for_restore()
            && self.more.idle()
            && self.pending_send.as_ref().is_none_or(|pending| {
                pending.borrow().as_ref().is_none_or(|files| {
                    self.tools
                        .unsent
                        .as_ref()
                        .is_some_and(|old| std::sync::Arc::ptr_eq(old, files))
                })
            })
    }

    fn update(&mut self, method: &str, data: &Value, base: u64) -> Result<bool> {
        let slot = match method {
            LIST if self.catalog_revision != base => return Ok(false),
            LIST | CHANGED => &mut self.catalog,
            CONNECTION => &mut self.connections,
            _ => return Ok(false),
        };
        let devices = data["devices"].as_array().context("missing devices")?;
        ensure!(devices.iter().all(Value::is_object), "invalid device entry");
        let cached = data["devicesAreCached"].as_bool();
        if method == LIST {
            ensure!(cached.is_some(), "missing cache flag");
        }
        let fields = [
            "deviceId",
            "id",
            "idhash",
            "idHash",
            "devId",
            "localId",
            "name",
            "deviceName",
            "podName",
            "modelName",
            "deviceType",
            "batteryLevel",
            "connectStatus",
            "connectedDevice",
            "currentMode",
            "current_mode",
            "source",
            "leftBattery",
            "rightBattery",
            "boxBattery",
            "mode",
            "mod",
            "features",
            "displayedFeatures",
        ];
        let devices = devices
            .iter()
            .map(|d| {
                Value::Object(
                    fields
                        .iter()
                        .filter_map(|&k| {
                            d.get(k)
                                .filter(|v| {
                                    v.is_number()
                                        || v.is_string()
                                        || (k == "connectedDevice" && v.is_boolean())
                                        || matches!(k, "features" | "displayedFeatures")
                                })
                                .map(|v| (k.to_owned(), v.clone()))
                        })
                        .collect(),
                )
            })
            .collect();
        *slot = Some(Snapshot {
            devices,
            cached,
            updated: Instant::now(),
        });
        self.prune_levels();
        self.controls.sync_utilities(
            self.catalog.as_ref().map_or(&[], |s| s.devices.as_slice()),
            self.connections
                .as_ref()
                .map_or(&[], |s| s.devices.as_slice()),
        );
        self.more.sync(
            self.catalog.as_ref().map_or(&[], |s| s.devices.as_slice()),
            self.connections
                .as_ref()
                .map_or(&[], |s| s.devices.as_slice()),
            self.catalog.as_ref().and_then(|s| s.cached) != Some(false),
        );
        self.revision += 1;
        if method != CONNECTION {
            self.catalog_revision += 1;
        }
        Ok(true)
    }
    fn report(&self) {
        for (label, item) in [
            ("catalog", &self.catalog),
            ("connections", &self.connections),
        ] {
            if let Some(s) = item {
                println!(
                    "rev={} {label}={} cached={} age_ms={}",
                    self.revision,
                    s.devices.len(),
                    s.cached
                        .map_or("unknown", |v| if v { "true" } else { "false" }),
                    s.updated.elapsed().as_millis()
                );
            }
        }
    }
}

fn listener(name: &str, first: bool) -> Result<NamedPipeServer> {
    let mut sd = std::ptr::null_mut();
    // Protected ACL: owner rights only. Descriptor is copied during CreateNamedPipe.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;GA;;;OW)"),
            1,
            &mut sd,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let result = ServerOptions::new()
            .reject_remote_clients(true)
            .first_pipe_instance(first)
            .max_instances(4)
            .create_with_security_attributes_raw(name, (&raw mut sa).cast());
        LocalFree(sd);
        Ok(result?)
    }
}
use windows_sys::w;

async fn receive(p: &mut NamedPipeServer, tx: &watch::Sender<Cache>, start: Instant) -> Result<()> {
    const CALL: &[u8] = b"\x80\x01\x00\x01\x00\x00\x00\x0bOnJsonEvent";
    loop {
        let mut h = [0; 19];
        if p.read(&mut h[..1]).await? == 0 {
            return Ok(());
        }
        p.read_exact(&mut h[1..]).await?;
        ensure!(h == CALL, "bad callback header");
        let seq = p.read_u32().await?;
        let mut field = [0; 3];
        p.read_exact(&mut field).await?;
        ensure!(field == [11, 0, 1], "bad callback field");
        let n = p.read_u32().await? as usize;
        ensure!(n <= LIMIT, "large event");
        let mut body = vec![0; n];
        p.read_exact(&mut body).await?;
        ensure!(p.read_u8().await? == 0, "bad event stop");
        let msg: Value = serde_json::from_slice(&body)?;
        h[3] = 2;
        p.write_all(&[&h[..], &seq.to_be_bytes(), &[0]].concat())
            .await?;
        let method = msg["method"].as_str().context("method")?;
        if matches!(method, battery::RESULT | battery::UPDATE) {
            tx.send_if_modified(|c| c.level_event(method, &msg["params"]));
        }
        if method.starts_with("smartshare.desktop.event.")
            || method.starts_with("smartshare.padshare.event.")
        {
            tx.send_if_modified(|c| {
                c.controls.pad_hint(
                    method,
                    &msg["params"],
                    c.catalog.as_ref().map_or(&[], |v| v.devices.as_slice()),
                );
                c.controls.event(method, &msg["params"])
            });
        }
        if method.starts_with("smartshare.deviceRing.event.")
            || method == "smartshare.netcollab.event.status"
        {
            tx.send_if_modified(|c| c.controls.utility_event(method, &msg["params"]));
        }
        if method.starts_with("smartshare.midrop.event.")
            || method.starts_with("smartshare.relayBox.event.clipboardSync")
        {
            tx.send_if_modified(|c| c.tools.event(method, &msg["params"]));
        }
        tx.send_if_modified(|c| c.more.event(method, &msg["params"]));
        if matches!(method, CONNECTION | CHANGED) {
            println!("ACK {method} t={}ms", start.elapsed().as_millis());
            tx.send_if_modified(|c| match c.update(method, &msg["params"], 0) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("{e}");
                    false
                }
            });
        }
    }
}
async fn serve(
    mut p: NamedPipeServer,
    pid: u32,
    tx: watch::Sender<Cache>,
    start: Instant,
) -> Result<()> {
    loop {
        p.connect().await?;
        let mut peer = 0;
        if unsafe { GetNamedPipeClientProcessId(p.as_raw_handle(), &mut peer) } != 0
            && peer == pid
            && let Err(e) = receive(&mut p, &tx, start).await
        {
            eprintln!("callback disconnected: {e}");
        }
        p.disconnect()?;
    }
}

async fn inspect() -> Result<()> {
    inspect_idle(None).await?;
    Ok(())
}

async fn inspect_idle(owner: Option<u32>) -> Result<bool> {
    let tasks = rpc(owner, "smartshare.midrop.task.status.get", json!({})).await?;
    let active = tasks["statuses"]
        .as_array()
        .context("statuses")?
        .iter()
        .filter(|s| !transfer_finished(s))
        .count();
    println!("potentially active transfers={active}");
    let mut idle = active == 0;
    let data = rpc(owner, LIST, json!({})).await?;
    for device in data["devices"].as_array().context("devices")? {
        if device["deviceType"] == 1 || device["deviceType"] == "1" {
            let id = ["deviceId", "id", "idhash", "idHash", "devId"]
                .iter()
                .find_map(|k| device.get(k))
                .context("no id")?;
            let d = rpc(
                owner,
                "smartshare.desktop.isDeviceScreenShare",
                json!({"deviceId":id}),
            )
            .await?;
            println!("phone desktop opened={:?}", d["opened"].as_bool());
            idle &= d["opened"].as_bool() == Some(false);
        }
    }
    Ok(idle)
}

fn transfer_state(value: &Value) -> Option<u8> {
    let state = match value {
        Value::String(s) if matches!(s.as_bytes(), [b'0'..=b'9'] | [b'1', b'0'..=b'2']) => {
            s.parse().ok()?
        }
        _ => u8::try_from(value.as_u64()?).ok()?,
    };
    (state <= 12).then_some(state)
}

fn transfer_finished(task: &Value) -> bool {
    matches!(transfer_state(&task["state"]), Some(6..=12))
}

#[derive(Debug, PartialEq)]
enum End {
    Finished,
    Lost(Duration),
}

async fn watch_host(
    host: &mut Child,
    budget: Duration,
    start: Instant,
    ui: Option<&Bridge>,
    services: ServiceReport,
    idle: &mut bool,
) -> Result<End> {
    let pid = host.id();
    loop {
        ensure!(host.try_wait()?.is_none(), "host exited before ready");
        ensure!(start.elapsed() < Duration::from_secs(15), "host not ready");
        let (name, exe) = Devices.target();
        if let Ok(pipe) = ClientOptions::new().open(name) {
            ensure!(verify(&pipe, exe)? == pid, "another host owns pipe");
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    services::host_opened();
    println!("owned PID={pid} ready={:?}", start.elapsed());
    let client = format!("XiaomiConnect-{}", std::process::id());
    let endpoint = format!(
        "xiaomiconnect_{pid}_{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    );
    let cache = Cache {
        services,
        ..Default::default()
    };
    let (tx, mut rx) = watch::channel(match ui {
        Some(ui) => ui.host_cache(cache),
        None => cache,
    });
    let mut listeners = tokio::task::JoinSet::new();
    for i in 0..4 {
        let pipe = listener(&format!(r"\\.\pipe\{endpoint}"), i == 0)?;
        listeners.spawn(serve(pipe, pid, tx.clone(), start));
    }
    let owner = Some(pid);
    let mut subscriptions = vec![
        "smartshare.deviceCenter.event.*",
        CONNECTION,
        battery::RESULT,
        battery::UPDATE,
        "smartshare.desktop.event.*",
        "smartshare.padshare.event.*",
        "smartshare.deviceRing.event.*",
        "smartshare.netcollab.event.*",
    ];
    if ui.is_some() {
        subscriptions.extend(["smartshare.midrop.event.*", "smartshare.relayBox.event.*"]);
        subscriptions.extend(more::SUBSCRIPTIONS.iter().copied());
    }
    let reg = json!({"clientId":client,"protocol":"thrift","endpoint":endpoint,"subscriptions":subscriptions});
    rpc(owner, "smartshare.callback.register", reg)
        .await
        .context("register")?;
    println!("registered t={:?}", start.elapsed());
    let result: Result<End> = async {
        let base = rx.borrow().catalog_revision;
        let data = rpc(owner, LIST, json!({})).await.context("snapshot")?;
        println!("snapshot t={:?}", start.elapsed());
        let mut status = Ok(());
        tx.send_if_modified(|c| match c.update(LIST, &data, base) {
            Ok(b) => b,
            Err(e) => {
                status = Err(e);
                false
            }
        });
        status?;
        let listening = Instant::now();

        let deadline = sleep(budget);
        tokio::pin!(deadline);
        let mut batteries=tokio::task::JoinSet::new();
        let mut refreshes = tokio::task::JoinSet::new();
        let mut refresh_request = None;
        let mut hardware_jobs=tokio::task::JoinSet::new();
        let mut link_jobs=tokio::task::JoinSet::new();
        let mut jobs=tokio::task::JoinSet::new();
        let queue=tools::worker(owner,tx.clone(),&mut jobs);
        let mut more_jobs=tokio::task::JoinSet::new();
        if ui.is_some() {more_jobs.spawn(more::monitor_headsets(tx.clone()));}
        let more_queue=more::worker(owner.filter(|_|ui.is_some()),tx.clone(),&mut more_jobs);
        let mut retries=StartupRetries::default();
        let mut heartbeat = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = &mut deadline => break,
                _ = tokio::signal::ctrl_c() => break,
                stopped = listeners.join_next() => {
                    stopped.context("no listeners")??.context("listener failed")?;
                    bail!("callback listener stopped");
                },
                r = rx.changed() => {
                    r?;
                    let state=rx.borrow_and_update();
                    if let Some(ui)=ui {ui.publish(&state,true,false)} else {state.report();}
                },
                cmd=next_action(ui)=> {
                    if let Some(Action::Control(request))=cmd{
                        controls::dispatch(owner,&tx,request,&mut hardware_jobs,&mut link_jobs);
                        continue
                    }
                    if let Some(Action::Tool(request))=cmd{ensure!(queue.send(request).is_ok(),"tool worker stopped");continue}
                    if let Some(Action::More(request))=cmd{ensure!(more_queue.send(request).is_ok(),"more worker stopped");continue}
                    let Some(Action::Refresh(request)) = cmd else {break};
                    // A startup retry already in flight can satisfy the same request.
                    refresh_request = Some(request);
                    if refreshes.is_empty() {
                        let base=rx.borrow().catalog_revision;
                        let sender=tx.clone();
                        refreshes.spawn(async move {
                            services::check(&sender).await;
                            refresh(Some(pid),&sender,base).await
                        });
                    }
                },
                Some(outcome)=batteries.join_next()=>{if ui.is_none(){println!("battery request accepted={}",outcome.unwrap_or(false));}},
                Some(_)=hardware_jobs.join_next()=>{},
                Some(_)=link_jobs.join_next()=>{},
                Some(result)=refreshes.join_next()=>{
                    if let Some(request) = refresh_request.take() {
                        tx.send_modify(|c| c.completed_refresh = Some(request));
                    }
                    if let Some(ui)=ui {
                        ui.publish(&rx.borrow_and_update(),true,result.is_err());
                    }
                },
                _ = heartbeat.tick() => {
                    if batteries.is_empty(){
                        let mut ids=Vec::new();
                        tx.send_if_modified(|c|{ids=c.level_requests();false});
                        for id in ids{batteries.spawn(battery::request(pid,id));}
                    }
                    tx.send_if_modified(|c|c.controls.expire());
                    if refreshes.is_empty() && retries.due(&rx.borrow(),listening.elapsed().as_secs()) {
                        let sender=tx.clone();
                        let base=rx.borrow().catalog_revision;
                        refreshes.spawn(async move{refresh(Some(pid),&sender,base).await});
                    }
                    tx.send_if_modified(|c|c.levels.expire());
                    if host.try_wait()?.is_some() {
                        return Ok(End::Lost(budget.saturating_sub(listening.elapsed())));
                    }
                },
            }
        }
        jobs.shutdown().await;
        tools::cleanup_staged(&tx).await;
        more_jobs.shutdown().await;
        refreshes.shutdown().await;
        hardware_jobs.shutdown().await;
        link_jobs.shutdown().await;
        if tx.borrow().tools.clip_open{tools::handle(owner,&tx,Request::Close).await;}
        if services::managed() {
            let local_idle = tx.borrow().locally_idle();
            *idle = local_idle && inspect_idle(owner).await.unwrap_or(false);
            println!("service restore idle={idle}");
        }
        if ui.is_some(){more::shutdown(pid,&tx).await;}
        if ui.is_none(){battery::report(&rx.borrow());}
        println!("battery callbacks matched={}",View::from_cache(&rx.borrow(),true,false).devices.iter().filter(|d|d.battery.is_some()).count());
        println!("final snapshot");
        rx.borrow().report();
        Ok(End::Finished)
    }
    .await;
    if host.try_wait()?.is_none() {
        rpc(
            owner,
            "smartshare.callback.unregister",
            json!({"clientId":client}),
        )
        .await
        .context("unregister")?;
        println!("unregistered");
    }
    result
}

async fn session(budget: Duration) -> Result<End> {
    run_host(budget, None).await
}
async fn run_host(budget: Duration, ui: Option<&Bridge>) -> Result<End> {
    services::cleanup_signal(false);
    let launch = Instant::now();
    let services = services::preflight().await;
    println!("service preflight t={:?}", launch.elapsed());
    if let Some(ui) = ui {
        ui.publish(
            &Cache {
                services: services.clone(),
                ..Default::default()
            },
            false,
            false,
        );
    }
    let pipe = Devices.target().0;
    match ClientOptions::new().open(pipe) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        _ => bail!("share pipe occupied or inaccessible; leaving existing host untouched"),
    }
    let exe = signed_host(Devices.target().1).await?;
    let start = Instant::now();
    let mut host = Command::new(&exe)
        .current_dir(exe.parent().unwrap())
        .arg("--owner-pid")
        .arg(std::process::id().to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x08000000)
        .spawn()?;
    let mut idle = false;
    let result = watch_host(&mut host, budget, start, ui, services.clone(), &mut idle).await;
    if ui.is_some() {
        more::shutdown_account();
    }
    if !matches!(result, Ok(End::Finished))
        && let Some(ui) = ui
    {
        ui.publish(
            &Cache {
                services,
                ..Default::default()
            },
            false,
            result.is_err(),
        );
    }
    if host.try_wait()?.is_none() {
        let shutdown = rpc(Some(host.id()), "smartshare.system.shutdown", json!({})).await;
        if let Err(e) = shutdown {
            eprintln!("shutdown: {e:#}");
        }
        let stop = Instant::now();
        for _ in 0..450 {
            if host.try_wait()?.is_some() {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
        ensure!(
            host.try_wait()?.is_some(),
            "owned host did not exit; owner PID will expire"
        );
        println!("owned host exited after {:?}", stop.elapsed());
    }
    if matches!(result, Ok(End::Finished)) && idle {
        services::cleanup_signal(true);
    }
    result
}

async fn supervise<F, Fut>(mut budget: Duration, delay: Duration, mut run: F) -> Result<()>
where
    F: FnMut(Duration) -> Fut,
    Fut: std::future::Future<Output = Result<End>>,
{
    for attempt in 0..=1 {
        match run(budget).await? {
            End::Finished => return Ok(()),
            End::Lost(remaining) => {
                ensure!(
                    attempt == 0 && remaining > delay,
                    "owned host exited; no retries left"
                );
                eprintln!("owned host exited; discarding cache and starting a new session");
                tokio::select! {
                    _=tokio::signal::ctrl_c()=>return Ok(()),
                    _=sleep(delay)=>{}
                }
                budget = remaining - delay;
            }
        }
    }
    unreachable!()
}

pub fn entry() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    match args.as_slice() {
        [flag] if flag == "--service-status" => {
            let report = services::snapshot();
            for (name, state) in &report.0 {
                println!("{name}: {state:?}");
            }
            println!("all_running={}", report.ready());
            Ok(())
        }
        [flag] if flag == "--compare-modes" => {
            rt.block_on(controls::compare_modes());
            Ok(())
        }
        [flag] if flag == "--hardware" => {
            rt.block_on(controls::diagnose());
            Ok(())
        }
        [flag] if flag == "--controls" => rt.block_on(controls::inspect()),
        [flag, name, path] if flag == "--send-test" => rt.block_on(tools::send_test(name, path)),
        [flag] if flag == "--tools" => rt.block_on(tools::inspect()),
        [flag] if flag == "--targets" => rt.block_on(tools::list_targets()),
        [flag] if flag == "--inspect" => rt.block_on(inspect()),
        [flag, duration] if flag == "--standalone" => {
            let seconds = duration.parse()?;
            ensure!((1..=3600).contains(&seconds), "duration: 1..3600 seconds");
            rt.block_on(supervise(
                Duration::from_secs(seconds),
                Duration::from_secs(1),
                session,
            ))
        }
        _ => bail!("use --inspect, --tools or --standalone SECONDS"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_restore_requires_terminal_transfer_state() {
        for state in 0..=5 {
            assert!(!transfer_finished(&json!({"state":state})));
        }
        for state in 6..=12 {
            assert!(transfer_finished(&json!({"state":state})));
            assert!(transfer_finished(&json!({"state":state.to_string()})));
        }
        assert!(!transfer_finished(&json!({"state":"+12"})));
        assert!(!transfer_finished(&json!({"state":99})));
        assert!(!transfer_finished(&json!({})));
    }
    #[test]
    fn stale_snapshot() {
        let mut c = Cache::default();
        c.update(CHANGED, &json!({"devices":[{"id":2,"extra":"ignored"}]}), 0)
            .unwrap();
        assert!(
            !c.update(LIST, &json!({"devices":[],"devicesAreCached":true}), 0)
                .unwrap()
        );
        assert_eq!(c.catalog.unwrap().devices, vec![json!({"id":2})]);
    }
    #[test]
    fn separate_lists() {
        let mut c = Cache::default();
        c.update(CONNECTION, &json!({"devices":[]}), 0).unwrap();
        c.update(
            LIST,
            &json!({"devices":[{"id":1}],"devicesAreCached":true}),
            0,
        )
        .unwrap();
        assert_eq!(c.connections.unwrap().devices.len(), 0);
        assert_eq!(c.catalog.unwrap().cached, Some(true));
    }
    #[test]
    fn invalid_event_keeps_state() {
        let mut c = Cache::default();
        assert!(c.update(CONNECTION, &json!({}), 0).is_err());
        assert!(!c.update("other", &json!({}), 0).unwrap());
        assert_eq!(c.revision, 0);
    }
}

#[cfg(test)]
mod callback_tests {
    use super::*;
    async fn event(
        client: &mut tokio::net::windows::named_pipe::NamedPipeClient,
        seq: u32,
        method: &str,
        devices: Value,
    ) -> Result<()> {
        let params = if devices.is_array() {
            json!({"devices":devices})
        } else {
            devices
        };
        let body = json!({"method":method,"params":params}).to_string();
        let call = b"\x80\x01\x00\x01\x00\x00\x00\x0bOnJsonEvent";
        client.write_all(call).await?;
        client.write_u32(seq).await?;
        client.write_all(&[11, 0, 1]).await?;
        client.write_u32(body.len() as u32).await?;
        client.write_all(body.as_bytes()).await?;
        client.write_u8(0).await?;
        let mut ack = [0; 24];
        client.read_exact(&mut ack).await?;
        assert_eq!(&ack[..19], b"\x80\x01\x00\x02\x00\x00\x00\x0bOnJsonEvent");
        assert_eq!(&ack[19..23], &seq.to_be_bytes());
        assert_eq!(ack[23], 0);
        Ok(())
    }

    #[tokio::test]
    async fn control_to_callback_to_view() -> Result<()> {
        timeout(Duration::from_secs(4), async {
            let pid = std::process::id();
            let path = format!(r"\\.\pipe\xiaomi_test_{pid}_controls");
            let (tx, mut rx) = watch::channel(Cache::default());
            let worker = tokio::spawn(serve(
                listener(&path, true)?,
                pid,
                tx.clone(),
                Instant::now(),
            ));
            let mut pipe = ClientOptions::new().open(&path)?;
            let mut hw = tokio::task::JoinSet::new();
            let mut jobs = tokio::task::JoinSet::new();
            controls::dispatch(Some(pid), &tx, Control::Read, &mut hw, &mut jobs);
            while let Some(r) = jobs.join_next().await {
                r?
            }
            while let Some(r) = hw.join_next().await {
                r?
            }
            let view = || View::from_cache(&tx.borrow(), true, false);
            let device = view().controls.links[0].clone();
            controls::dispatch(
                Some(pid),
                &tx,
                Control::Run(device, Operation::Desktop),
                &mut hw,
                &mut jobs,
            );
            while let Some(r) = jobs.join_next().await {
                r?
            }
            rx.borrow_and_update();
            for (state, seq) in [(2, 80), (1, 81), (0, 82)] {
                event(
                    &mut pipe,
                    seq,
                    "smartshare.desktop.event.deviceScreenShareOpened",
                    json!({"deviceId":"A","state":state}),
                )
                .await?;
                rx.changed().await?;
                let link = view().controls.links[0].clone();
                if state == 1 {
                    assert_eq!(link.options(), vec![Operation::Close]);
                }
                if state == 0 {
                    assert_eq!(link.options(), vec![Operation::Desktop]);
                }
            }
            event(
                &mut pipe,
                83,
                "smartshare.padshare.event.share.shareModeOn",
                json!({"deviceId":"B"}),
            )
            .await?;
            rx.changed().await?;
            assert_eq!(
                view().controls.links[1].options(),
                vec![Operation::StopMouse]
            );
            event(&mut pipe,84,CHANGED,json!({"devices":[{"deviceId":"A","idHash":"H","deviceType":1,"features":[1,2,3]}]})).await?;
            rx.changed().await?;
            event(&mut pipe,85,CONNECTION,json!({"devices":[{"idHash":"h"}]})).await?;
            rx.changed().await?;
            assert_eq!(view().controls.utilities[0].options(),vec![UtilityOperation::Ring,UtilityOperation::Hotspot]);
            event(&mut pipe,86,"smartshare.deviceRing.event.updateDeviceRingStatus",json!({"idHash":"h","status":3})).await?;
            rx.changed().await?;
            assert_eq!(view().controls.utilities[0].options(),vec![UtilityOperation::StopRing,UtilityOperation::Hotspot]);
            event(&mut pipe,87,"smartshare.netcollab.event.status",json!({"devId":"A","status":5})).await?;
            rx.changed().await?;
            assert_eq!(view().controls.utilities[0].options(),vec![UtilityOperation::StopRing,UtilityOperation::StopHotspot]);
            worker.abort();
            Ok::<_, anyhow::Error>(())
        })
        .await?
    }
    #[tokio::test]
    async fn extended_more_events_reach_cache() -> Result<()> {
        timeout(Duration::from_secs(4), async {
            let pid = std::process::id();
            let path = format!(r"\\.\pipe\xiaomi_test_{pid}_extended");
            let (tx, mut rx) = watch::channel(Cache::default());
            let worker = tokio::spawn(serve(listener(&path, true)?, pid, tx.clone(), Instant::now()));
            let mut pipe = ClientOptions::new().open(&path)?;
            rx.borrow_and_update();
            event(
                &mut pipe,
                101,
                "smartshare.hwRadio.event.stateChange",
                json!({"type":"1","state":false}),
            )
            .await?;
            rx.changed().await?;
            assert_eq!(tx.borrow().more.settings.radio.wifi, Some(false));
            event(
                &mut pipe,
                102,
                "smartshare.relayBox.event.showClipBoardMsg",
                json!({"message":"hello"}),
            )
            .await?;
            rx.changed().await?;
            assert_eq!(tx.borrow().more.continuity.requests.len(), 1);
            event(
                &mut pipe,
                103,
                "smartshare.cameraCooperation.event.addDistributedCamera",
                json!({"eventData":{"payload":{"cameras":[{"cameraId":"A_front","deviceName":"手机"}]}}}),
            )
            .await?;
            rx.changed().await?;
            assert_eq!(tx.borrow().more.camera.sources.len(), 1);
            event(
                &mut pipe,
                104,
                "smartshare.midrop.event.taskArrived",
                json!({"task":{"taskId":3,"deviceId":"9","fileCount":1,"channel":1,"nounce":2,"files":[{"fileName":"x"}]}}),
            )
            .await?;
            rx.changed().await?;
            assert_eq!(tx.borrow().tools.incoming.len(), 1);
            worker.abort();
            Ok::<_, anyhow::Error>(())
        })
        .await?
    }
    #[tokio::test]
    async fn callbacks_across_reconnect() -> Result<()> {
        timeout(Duration::from_secs(4), async {
            let pid = std::process::id();
            let path = format!(r"\\.\pipe\xiaomi_test_{pid}_callback");
            let p = listener(&path, true)?;
            let (tx, mut rx) = watch::channel(Cache::default());
            let task = tokio::spawn(serve(p, pid, tx, Instant::now()));
            let mut client = ClientOptions::new().open(&path)?;
            event(&mut client, 47, CHANGED, json!([{"id":"mock"}])).await?;
            rx.changed().await?;
            event(&mut client, 48, CONNECTION, json!([{"id":"mock"}])).await?;
            rx.changed().await?;
            assert_eq!(rx.borrow().connections.as_ref().unwrap().devices.len(), 1);
            drop(client);
            let mut second = loop {
                match ClientOptions::new().open(&path) {
                    Ok(p) => break p,
                    Err(e) if e.raw_os_error() == Some(231) => {
                        sleep(Duration::from_millis(5)).await
                    }
                    Err(e) => return Err(e.into()),
                }
            };
            event(&mut second, 91, CONNECTION, json!([])).await?;
            rx.changed().await?;
            let state = rx.borrow();
            assert_eq!(state.revision, 3);
            assert_eq!(state.catalog.as_ref().unwrap().devices.len(), 1);
            assert_eq!(state.connections.as_ref().unwrap().devices.len(), 0);
            assert_eq!(state.connections.as_ref().unwrap().cached, None);
            task.abort();
            Ok::<_, anyhow::Error>(())
        })
        .await?
    }

    #[test]
    fn bounded_retries_only_for_empty_cache() -> Result<()> {
        let mut c = Cache::default();
        c.update(LIST, &json!({"devices":[],"devicesAreCached":true}), 0)?;
        c.services = services::ServiceReport(vec![
            ("XiaomiService", services::State::Running),
            ("MAFSvr", services::State::Running),
            ("micont_service", services::State::Running),
            ("DistributedService", services::State::Running),
            ("handoff_service", services::State::Running),
            ("dist_service", services::State::Running),
        ]);
        let mut r = StartupRetries::default();
        assert_eq!(
            (0..100).filter(|t| r.due(&c, *t)).collect::<Vec<_>>(),
            [2, 5, 10]
        );
        c.services.0[2].1 = services::State::Stopped;
        assert!(!StartupRetries::default().due(&c, 2));
        c.services.0[2].1 = services::State::AccessDenied;
        assert!(!StartupRetries::default().due(&c, 2));
        c.services.0[2].1 = services::State::Running;
        c.update(CHANGED, &json!({"devices":[{"id":1}]}), 0)?;
        assert!(!StartupRetries::default().due(&c, 2));
        Ok(())
    }
    #[test]
    fn connection_update_does_not_block_catalog_refresh() -> Result<()> {
        let mut c = Cache::default();
        c.update(LIST, &json!({"devices":[],"devicesAreCached":true}), 0)?;
        let base = c.catalog_revision;
        c.update(CONNECTION, &json!({"devices":[]}), 0)?;
        assert!(c.update(
            LIST,
            &json!({"devices":[{"id":1}],"devicesAreCached":false}),
            base
        )?);
        assert!(c.update(CHANGED, &json!({"devices":[null]}), 0).is_err());
        assert_eq!(c.catalog.unwrap().devices.len(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[tokio::test]
    async fn restart_once_and_preserve_budget() -> Result<()> {
        let mut attempts = Vec::new();
        supervise(
            Duration::from_secs(20),
            Duration::from_millis(1),
            |budget| {
                attempts.push(budget);
                std::future::ready(Ok(if attempts.len() == 1 {
                    End::Lost(Duration::from_secs(10))
                } else {
                    End::Finished
                }))
            },
        )
        .await?;
        assert_eq!(
            attempts,
            [Duration::from_secs(20), Duration::from_millis(9999)]
        );
        Ok(())
    }
    #[tokio::test]
    async fn no_restart_loop_or_takeover() {
        let mut attempts = 0;
        let failure = supervise(Duration::from_secs(10), Duration::ZERO, |remaining| {
            attempts += 1;
            std::future::ready(Ok(End::Lost(remaining)))
        })
        .await;
        assert!(failure.is_err());
        assert_eq!(attempts, 2);
        attempts = 0;
        let occupied = supervise(Duration::from_secs(10), Duration::ZERO, |_| {
            attempts += 1;
            std::future::ready(Err(anyhow::anyhow!("occupied")))
        })
        .await;
        assert!(occupied.is_err());
        assert_eq!(attempts, 1);
    }
}

mod paste;
mod region;
mod tools;
pub use paste::PasteTarget;
pub use tools::{Clip, Incoming, ReceiveScope, Request, Target, Tools, TransferTask};
mod desktop;
pub use desktop::{Action, Device, View, backend};
use desktop::{Bridge, next_action, refresh};
