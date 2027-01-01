use super::*;
mod utilities;
pub use utilities::{UtilityDevice, UtilityOperation};
#[cfg(not(test))]
use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Desktop,
    Close,
    Mirror,
    Extend,
    StopCast,
    Mouse,
    StopMouse,
}
use Operation::*;
impl Operation {
    pub fn label(self) -> &'static str {
        match self {
            Desktop => "打开妙享桌面",
            Close => "关闭妙享桌面",
            Mirror => "镜像屏幕",
            Extend => "扩展屏幕",
            StopCast => "结束投屏",
            Mouse => "共享键鼠",
            StopMouse => "停止键鼠共享",
        }
    }
    fn request(self, id: &str) -> (&'static str, Value) {
        let mut p = json!({"deviceId":id});
        let method = match self {
            Desktop => {
                p["source"] = json!(1);
                "smartshare.desktop.open"
            }
            Close => "smartshare.desktop.close",
            Mirror | Extend => {
                p["projectStatus"] = json!(if self == Mirror { 0 } else { 1 });
                "smartshare.padshare.coop.dropToPad"
            }
            StopCast => "smartshare.padshare.coop.castExit",
            Mouse => {
                p["canPreemptOther"] = json!(false);
                "smartshare.padshare.share.start"
            }
            StopMouse => "smartshare.padshare.share.exit",
        };
        (method, p)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Idle,
    Busy,
    Online,
    Warning,
}

#[derive(Clone, Default)]
pub struct Link {
    id: String,
    aliases: Vec<String>,
    pub name: String,
    phone: bool,
    mouse: bool,
    cast: bool,
    active: Option<Operation>,
    pending: Option<(Operation, Instant)>,
    requested: Option<(Operation, Instant)>,
    uncertain: bool,
    pub note: String,
    revision: u64,
}
impl Link {
    pub fn confirmed_operation(&self) -> Option<Operation> {
        self.active
            .filter(|_| self.pending.is_none() && !self.uncertain)
    }
    pub fn options(&self) -> Vec<Operation> {
        if let Some((op, _)) = self.pending {
            return match op {
                Desktop => vec![Close],
                Mouse => vec![StopMouse],
                Mirror | Extend => vec![StopCast],
                _ => vec![],
            };
        }
        match self.active {
            Some(Desktop) => vec![Close],
            Some(Mouse) => vec![StopMouse],
            Some(Mirror | Extend) => vec![StopCast],
            _ => {
                let mut ops = vec![];
                if self.phone {
                    ops.push(Desktop)
                }
                if self.cast {
                    ops.extend([Mirror, Extend])
                }
                if self.mouse {
                    ops.push(Mouse)
                }
                ops
            }
        }
    }
    pub fn requested(&self) -> Option<Operation> {
        self.requested
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(30))
            .map(|v| v.0)
    }
    pub fn matches(&self, id: &str) -> bool {
        self.aliases.iter().any(|a| a.eq_ignore_ascii_case(id))
    }
    pub fn state(&self) -> LinkState {
        if self.uncertain
            || self.note.starts_with("连接失败")
            || matches!(self.note.as_str(), "状态查询失败" | "平板请求已过期")
        {
            LinkState::Warning
        } else if self.pending.is_some() || self.requested().is_some() || self.note == "正在连接…"
        {
            LinkState::Busy
        } else if self.active.is_some() {
            LinkState::Online
        } else {
            LinkState::Idle
        }
    }
    fn set(&mut self, active: Option<Operation>) {
        self.requested = None;
        self.active = active;
        self.pending = None;
        self.uncertain = false;
        self.revision += 1;
        self.note = match active {
            Some(Desktop) => "妙享桌面已连接",
            Some(Mouse) => "正在共享键鼠",
            Some(Mirror) => "正在镜像",
            Some(Extend) => "正在扩展",
            _ => "未连接",
        }
        .into()
    }
}
#[derive(Clone, Default)]
pub struct Controls {
    pub links: Vec<Link>,
    lost_active_link: bool,
    pub utilities: Vec<UtilityDevice>,
    utility_lost: bool,
    pub mode: Option<u8>,
    pub choices: Vec<u8>,
    pub note: String,
    pub hardware_note: String,
    pub center_installed: bool,
}
#[derive(Clone)]
pub enum Control {
    OpenCenter,
    Read,
    Run(Link, Operation),
    Ignore(Link),
    Utility(UtilityDevice, UtilityOperation),
    Mode(u8),
    Extended,
}
fn string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn supports(d: &Value, key: &str) -> bool {
    let number = match key {
        "ringDevice" => Some(1),
        "hotspot" => Some(2),
        "mirror" => Some(3),
        _ => None,
    };
    let hit = |v: &Value| {
        v == key
            || number.is_some_and(|n| {
                v.as_i64() == Some(n) || v.as_str().is_some_and(|s| s.parse::<i64>() == Ok(n))
            })
    };
    for k in ["displayedFeatures", "features"] {
        let f = &d[k];
        if let Some(v) = f.get(key) {
            return v == true;
        }
        if f.as_array().is_some_and(|a| a.iter().any(hit)) || hit(f) {
            return true;
        }
    }
    false
}
fn parse(d: &Value) -> Option<Link> {
    let aliases: Vec<_> = ["deviceId", "id", "idhash", "idHash", "devId"]
        .iter()
        .filter_map(|k| string(&d[k]))
        .collect();
    let id = aliases.first()?.clone();
    let kind = string(&d["deviceType"])?;
    let phone = kind == "1" && supports(d, "mirror");
    let mouse = kind == "2" && supports(d, "padShare");
    let cast = kind == "2" && supports(d, "padMirror");
    if !(phone || mouse || cast) {
        return None;
    }
    let name = string(&d["name"])
        .or_else(|| string(&d["modelName"]))
        .unwrap_or_else(|| if phone { "手机" } else { "平板" }.into());
    Some(Link {
        id,
        aliases,
        phone,
        cast,
        mouse,
        name,
        note: "等待状态".into(),
        ..Default::default()
    })
}

impl Controls {
    pub(super) fn idle_for_restore(&self) -> bool {
        !self.lost_active_link
            && self.utilities_idle()
            && self
                .links
                .iter()
                .all(|link| link.active.is_none() && link.pending.is_none() && !link.uncertain)
    }

    pub fn pad_requests(&self) -> usize {
        self.links
            .iter()
            .filter(|l| l.requested().is_some())
            .count()
    }
    pub(super) fn pad_hint(&mut self, method: &str, p: &Value, devices: &[Value]) {
        if p["subscribed"] == true || p["subscribed"] == 1 {
            return;
        }
        let method = if method == "smartshare.padshare.event.*" {
            p["method"].as_str().unwrap_or("")
        } else {
            method
        };
        if !matches!(
            method,
            "smartshare.padshare.event.share.startShareMode"
                | "smartshare.padshare.event.coop.startDrop"
        ) {
            return;
        }
        let Some(id) = ["deviceId", "devId", "idhash", "idHash"]
            .iter()
            .find_map(|k| string(&p[k]))
        else {
            return;
        };
        if !self.links.iter().any(|l| l.matches(&id))
            && let Some(link) = unique(devices.iter().filter_map(parse).filter(|l| l.matches(&id)))
                .filter(|l| !l.phone)
        {
            self.links.push(link);
        }
    }
    pub(super) fn event(&mut self, method: &str, p: &Value) -> bool {
        if p["subscribed"] == true || p["subscribed"] == 1 {
            return false;
        }
        let Some(id) = ["deviceId", "devId", "idhash", "idHash"]
            .iter()
            .find_map(|k| string(&p[k]))
        else {
            return false;
        };
        let Some(link) = unique(self.links.iter_mut().filter(|l| l.matches(&id))) else {
            return false;
        };
        let m = if method == "smartshare.padshare.event.*" {
            p["method"].as_str().unwrap_or("")
        } else {
            method
        };
        match m {
            "smartshare.padshare.event.share.startShareMode"
            | "smartshare.padshare.event.coop.startDrop" => {
                let op = if m.ends_with("startShareMode") {
                    Mouse
                } else {
                    match string(&p["projectStatus"]).as_deref() {
                        Some("0") => Mirror,
                        Some("1") => Extend,
                        _ => return false,
                    }
                };
                if link.pending.is_some()
                    || link.active.is_some()
                    || link.uncertain
                    || !link.options().contains(&op)
                    || link.requested() == Some(op)
                {
                    return false;
                }
                link.requested = Some((op, Instant::now()));
                link.revision += 1;
                link.note = format!("平板请求{}，请确认", op.label());
            }
            "smartshare.desktop.event.deviceScreenShareOpened" if link.phone => {
                match string(&p["state"]).as_deref() {
                    Some("0") => {
                        let failed = matches!(link.pending, Some((Desktop, _)));
                        link.set(None);
                        if failed {
                            link.note = "连接失败，请检查手机授权".into()
                        }
                    }
                    Some("1") => link.set(Some(Desktop)),
                    Some("2") => {
                        if link.pending.is_none() {
                            link.pending = Some((Desktop, Instant::now()))
                        }
                        link.note = "正在连接…".into();
                        link.revision += 1
                    }
                    _ => return false,
                }
            }
            "smartshare.padshare.event.share.shareModeOn" if link.mouse => link.set(Some(Mouse)),
            "smartshare.padshare.event.share.shareModeExit"
                if link.mouse && matches!(link.active, None | Some(Mouse)) =>
            {
                link.set(None)
            }
            "smartshare.padshare.event.coop.cloneModeOn" if link.cast => link.set(Some(Mirror)),
            "smartshare.padshare.event.coop.extendModeOn" if link.cast => link.set(Some(Extend)),
            "smartshare.padshare.event.coop.castExit"
                if link.cast && link.active != Some(Mouse) =>
            {
                link.set(None)
            }
            "smartshare.padshare.event.coop.dropModeChanged" if link.cast => {
                match string(&p["projectStatus"]).as_deref() {
                    Some("0") => link.set(Some(Mirror)),
                    Some("1") => link.set(Some(Extend)),
                    Some("2") => link.set(None),
                    _ => return false,
                }
            }
            "smartshare.padshare.event.share.exceptionToast"
            | "smartshare.padshare.event.coop.exceptionToast" => {
                let code = string(&p["exception"]).unwrap_or_default();
                if code == "11" || (code == "2" && m.contains(".share.")) {
                    link.set(None)
                }
                link.pending = None;
                link.uncertain = true;
                link.revision += 1;
                link.note = "协同连接异常".into();
            }
            _ => return false,
        }
        true
    }
    pub(super) fn expire(&mut self) -> bool {
        let mut changed = self.expire_utilities();
        for l in &mut self.links {
            if l.requested.is_some() && l.requested().is_none() {
                l.requested = None;
                l.note = "平板请求已过期".into();
                l.revision += 1;
                changed = true;
            }
            if l.pending
                .is_some_and(|(_, t)| t.elapsed() >= Duration::from_secs(30))
            {
                l.pending = None;
                l.uncertain = true;
                l.note = "等待超时，请核对设备状态".into();
                l.revision += 1;
                changed = true;
            }
        }
        changed
    }
}

pub fn mode_name(mode: u8) -> &'static str {
    match mode {
        0 => "安静",
        1 => "均衡",
        2 => "极速",
        3 => "狂暴",
        10 => "智能",
        11 => "长续航",
        _ => "无法识别档位",
    }
}
#[cfg(not(test))]
fn model() -> Result<String> {
    let bios =
        RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS")?;
    for k in ["BaseBoardProduct", "SystemSKU", "SystemProductName"] {
        if let Ok(s) = bios.get_value::<String, _>(k) {
            for code in s.split(|c: char| !c.is_ascii_alphanumeric()) {
                if code.len() == 6
                    && code.starts_with("TM")
                    && code[2..].bytes().all(|b| b.is_ascii_digit())
                {
                    return Ok(code.into());
                }
            }
        }
    }
    bail!("model not identified")
}
fn flag(v: &Value) -> Result<bool> {
    match v.as_bool() {
        Some(b) => Ok(b),
        None => match string(v).as_deref() {
            Some("1") => Ok(true),
            Some("0") => Ok(false),
            _ => bail!("bad flag"),
        },
    }
}
fn options(model: &str, modern: bool, ac: bool, rated: bool) -> Vec<u8> {
    let full = ac && rated;
    let low = if full { 0 } else { 11 };
    match model {
        "TM2429" | "TM2430" => vec![if ac { 0 } else { 11 }, 10, 2],
        _ if modern
            || matches!(
                model,
                "TM2409" | "TM2411" | "TM2424" | "TM2425" | "TM2426" | "TM2427" | "TM2428"
            ) =>
        {
            vec![low, 10, if full { 3 } else { 2 }]
        }
        "TM2420" | "TM2421" => vec![low, 1, 2],
        "TM2422" | "TM2423" => vec![low, 10, 2],
        _ if full && model != "TM2417" => vec![0, 1, 2, 3],
        _ => vec![0, 1, 2],
    }
}
fn safe_modes(model: &str, modern: bool, ac: bool, rated: Option<bool>) -> Vec<u8> {
    if let Some(ok) = rated {
        return options(model, modern, ac, ok);
    }
    let full = options(model, modern, ac, true);
    options(model, modern, ac, false)
        .into_iter()
        .filter(|n| full.contains(n))
        .collect()
}
async fn current_mode() -> Result<u8> {
    let v = call(Cpu, None, "get_workLoad_mode", json!({})).await?;
    Ok(string(&v["mode"]).context("mode")?.parse()?)
}
async fn choices(extended: bool) -> Result<(Vec<u8>, bool)> {
    let model = model()?;
    let read = |m: &'static str| call(Cpu, None, m, json!({}));
    let ac = !flag(&read("get_ac_power_status").await?["ac_power_status"])?;
    let modern = flag(&read("is_support_longbatterylife_and_intelligent").await?["result"])?;
    let rated = if !ac || matches!(model.as_str(), "TM2429" | "TM2430" | "TM2417") {
        Some(false)
    } else if extended {
        match timeout(
            Duration::from_millis(1500),
            read("get_workLoad_mode_decepticon_enable"),
        )
        .await
        {
            Ok(Ok(v)) => flag(&v["enable"]).ok(),
            _ => None,
        }
    } else {
        None
    };
    let mut modes = safe_modes(&model, modern, ac, rated);
    if model == "TM2137" && !ac {
        modes.retain(|n| !matches!(n, 2 | 3));
    }
    Ok((modes, rated.is_none()))
}

async fn read_mode(tx: &watch::Sender<Cache>, set: Option<u8>, extended: bool) {
    let result: Result<()> = async {
        let before = current_mode().await?;
        tx.send_modify(|c| {
            c.controls.mode = Some(before);
            c.controls.hardware_note = "检查供电与档位…".into();
            c.controls.choices.clear();
        });
        let (mut available, mut incomplete) = choices(extended).await?;
        let need_extra = extended || set.is_some_and(|n| !available.contains(&n));
        if !extended && need_extra && incomplete {
            (available, incomplete) = choices(true).await?;
        }
        let mut now = before;
        if let Some(n) = set {
            ensure!(available.contains(&n), "unavailable");
            if n != before {
                let reply = call(Cpu, None, "set_workLoad_mode", json!({"mode":n})).await?;
                ensure!(flag(&reply["result"])?, "rejected");
                sleep(Duration::from_millis(350)).await;
                now = current_mode().await?;
            }
        }
        tx.send_modify(|c| {
            let v = &mut c.controls;
            v.mode = Some(now);
            v.choices = available;
            v.hardware_note = if set.is_some_and(|s| s != now) {
                "切换未确认，请刷新"
            } else if incomplete && need_extra {
                "扩展能力无响应，仅列出基础档位"
            } else if incomplete {
                "仅列出基础档位"
            } else {
                "已读取"
            }
            .into();
        });
        Ok(())
    }
    .await;
    if result.is_err() {
        tx.send_modify(|c| {
            c.controls.choices.clear();
            c.controls.hardware_note = "未能核实档位，请刷新".into();
            if set.is_some() {
                c.controls.mode = None
            }
        })
    }
}
async fn catalog(owner: Option<u32>) -> Result<Vec<Link>> {
    let data = rpc(owner, LIST, json!({})).await?;
    Ok(data["devices"]
        .as_array()
        .context("devices")?
        .iter()
        .filter_map(parse)
        .collect())
}
async fn opened(owner: Option<u32>, id: &str) -> Result<bool> {
    rpc(
        owner,
        "smartshare.desktop.isDeviceScreenShare",
        json!({"deviceId":id}),
    )
    .await?["opened"]
        .as_bool()
        .context("opened")
}
async fn read_links(owner: Option<u32>, tx: &watch::Sender<Cache>) {
    let mut result = catalog(owner).await;
    if result.is_err() && tx.borrow().controls.links.is_empty() {
        sleep(Duration::from_millis(350)).await;
        result = catalog(owner).await;
    }
    let Ok(mut links) = result else {
        tx.send_modify(|c| c.controls.note = "无法获取设备能力".into());
        return;
    };
    tx.send_modify(|c| {
        c.controls.lost_active_link |= c.controls.links.iter().any(|previous| {
            (previous.active.is_some() || previous.pending.is_some() || previous.uncertain)
                && !links.iter().any(|link| previous.matches(&link.id))
        });
        for l in &mut links {
            if let Some(prev) = unique(c.controls.links.iter().filter(|prev| prev.matches(&l.id))) {
                l.requested = prev.requested.filter(|(op, _)| l.options().contains(op));
                l.active = prev.active;
                l.pending = prev.pending;
                l.uncertain = prev.uncertain;
                l.revision = prev.revision;
                l.note = prev.note.clone()
            } else if !l.phone {
                l.note = "等待平板事件".into()
            }
        }
        c.controls.links = links.clone();
        c.controls.note = if links.is_empty() {
            "未发现支持协同的设备"
        } else if owner.is_some() {
            "已订阅状态事件"
        } else {
            "独立模式可操作设备"
        }
        .into()
    });
    for l in links.iter().filter(|l| l.phone && l.pending.is_none()) {
        let result = opened(owner, &l.id).await;
        tx.send_if_modified(|c| {
            let Some(row) = c
                .controls
                .links
                .iter_mut()
                .find(|r| r.id == l.id && r.revision == l.revision)
            else {
                return false;
            };
            match result {
                Ok(b) => row.set(b.then_some(Desktop)),
                Err(_) => row.note = "状态查询失败".into(),
            }
            true
        });
    }
}
fn unique<T>(mut matches: impl Iterator<Item = T>) -> Option<T> {
    let item = matches.next()?;
    matches.next().is_none().then_some(item)
}

fn unique_device<'a>(data: &'a Value, id: &str) -> Option<&'a Value> {
    let key = json!({"deviceId": id});
    let rows = data["devices"].as_array()?;
    let row = unique(rows.iter().filter(|row| desktop::same(row, &key)))?;
    unique(rows.iter().filter(|other| desktop::same(row, other)))
}

impl Controls {
    pub fn can_confirm(&self, command: &Control) -> bool {
        match command {
            Control::Run(link, op) => self.link_index(link, *op).is_some(),
            Control::Utility(device, op) => self.utility_index(device, *op).is_some(),
            _ => false,
        }
    }

    fn link_index(&self, selected: &Link, op: Operation) -> Option<usize> {
        let (index, current) = unique(
            self.links
                .iter()
                .enumerate()
                .filter(|(_, l)| selected.aliases.iter().any(|id| l.matches(id))),
        )?;
        (current.id == selected.id
            && current.name == selected.name
            && current.revision == selected.revision
            && current.requested == selected.requested
            && (selected.requested.is_none() || current.requested() == Some(op))
            && current.options().contains(&op))
        .then_some(index)
    }
}
async fn run(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: Link,
    op: Operation,
) -> Result<()> {
    ensure!(owner.is_some(), "requires owned host");
    let fresh = rpc(owner, LIST, json!({})).await?;
    let device = unique_device(&fresh, &selected.id)
        .and_then(parse)
        .context("missing or ambiguous")?;
    ensure!(
        device.id == selected.id
            && device.name == selected.name
            && device.phone == selected.phone
            && device.mouse == selected.mouse
            && device.cast == selected.cast,
        "changed"
    );
    if op == Desktop {
        ensure!(!opened(owner, &selected.id).await?, "already open")
    }
    let mut rev = None;
    tx.send_if_modified(|c| {
        let Some(index) = c.controls.link_index(&selected, op) else {
            return false;
        };
        let l = &mut c.controls.links[index];
        l.requested = None;
        l.pending = Some((op, Instant::now()));
        l.revision += 1;
        rev = Some(l.revision);
        l.note = "等待设备确认…".into();
        true
    });
    let rev = rev.context("stale")?;
    let (method, args) = op.request(&selected.id);
    let accepted = rpc(owner, method, args).await.is_ok();
    tx.send_if_modified(|c| {
        let Some(l) = c
            .controls
            .links
            .iter_mut()
            .find(|l| l.id == selected.id && l.revision == rev)
        else {
            return false;
        };
        if !accepted {
            l.note = "请求未确认，请检查设备".into();
            l.pending = None;
            l.uncertain = true;
            l.revision += 1
        }
        !accepted
    });
    Ok(())
}
// G Command Center owns a separate CEF interface. Its mode numbers are not
// XiaomiHost workload IDs. Only start the installed UI on an explicit click.
const CENTER: &str =
    r"C:\Program Files\MI\Xiaomi G Command Center\1.0.2.236\XiaomiGCommandCenter.exe";
fn open_center() -> Result<()> {
    let exe = std::path::Path::new(CENTER);
    ensure!(exe.is_file(), "center missing");
    let io = std::process::Stdio::null;
    std::process::Command::new(exe)
        .current_dir(exe.parent().context("installation directory")?)
        .stdin(io())
        .stdout(io())
        .stderr(io())
        .spawn()?;
    Ok(())
}
pub(super) fn dispatch(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    action: Control,
    hw: &mut tokio::task::JoinSet<()>,
    link: &mut tokio::task::JoinSet<()>,
) {
    if matches!(action, Control::OpenCenter) {
        let ok = open_center().is_ok();
        tx.send_modify(|c| {
            c.controls.hardware_note = if ok {
                "已请求打开官方控制中心"
            } else {
                "无法启动官方控制中心"
            }
            .into()
        });
        return;
    }
    if let Control::Ignore(ref selected) = action {
        tx.send_modify(|c| {
            if let Some(op) = selected.requested()
                && let Some(index) = c.controls.link_index(selected, op)
            {
                let link = &mut c.controls.links[index];
                link.requested = None;
                link.revision += 1;
                link.note = "已忽略平板请求".into();
            }
        });
        return;
    }
    while hw.try_join_next().is_some() {}
    while link.try_join_next().is_some() {}
    if matches!(action, Control::Mode(_) | Control::Extended) && hw.is_empty() {
        let sender = tx.clone();
        let set = if let Control::Mode(n) = action {
            Some(n)
        } else {
            None
        };
        let extra = matches!(action, Control::Extended);
        tx.send_modify(|c| {
            c.controls.center_installed = std::path::Path::new(CENTER).is_file();
            c.controls.hardware_note = "读取中…".into();
            c.controls.choices.clear();
            c.controls.mode = None;
        });
        hw.spawn(async move {
            read_mode(&sender, set, extra).await;
        });
    }
    if matches!(
        action,
        Control::Read | Control::Run(..) | Control::Utility(..)
    ) {
        if !link.is_empty() {
            tx.send_modify(|c| c.controls.note = "设备查询未结束，请稍后重试".into());
            return;
        }
        let sender = tx.clone();
        link.spawn(async move {
            let result = match action {
                Control::Run(l, op) => run(owner, &sender, l, op).await,
                Control::Utility(device, op) => {
                    utilities::run_utility(owner, &sender, device, op).await
                }
                _ => {
                    sender.send_modify(|c| c.controls.note = "正在查询…".into());
                    read_links(owner, &sender).await;
                    Ok(())
                }
            };
            if result.is_err() {
                sender.send_modify(|c| c.controls.note = "设备或状态已变化，请刷新后重试".into());
            }
        });
    }
}
pub(super) async fn inspect() -> Result<()> {
    let start = Instant::now();
    let state: Result<_> = async { Ok((current_mode().await?, choices(false).await?)) }.await;
    println!("basic query {:?}", start.elapsed());
    match state {
        Ok((n, (opts, incomplete))) => {
            println!("hardware mode={n} choices={opts:?} partial={incomplete}")
        }
        Err(e) => println!("hardware: {e:#}"),
    }
    let links = catalog(None).await?;
    println!("capable={}", links.len());
    for l in links {
        if l.phone {
            println!("phone mirror=true opened={:?}", opened(None, &l.id).await?)
        } else {
            println!("pad cast={} mouse={}", l.cast, l.mouse)
        }
    }
    Ok(())
}

pub(super) async fn diagnose() {
    for (m, key) in [
        ("get_cpu_basic_info", "core_count"),
        ("get_workLoad_mode", "mode"),
        ("get_ac_power_status", "ac_power_status"),
        ("is_support_longbatterylife_and_intelligent", "result"),
        ("get_workLoad_mode_decepticon_enable", "enable"),
    ] {
        let start = Instant::now();
        let outcome = call(Cpu, None, m, json!({})).await;
        match outcome {
            Ok(v) => println!(
                "{m} {:?} value={:?}",
                start.elapsed(),
                string(&v[key]).or_else(|| v[key].as_bool().map(|b| b.to_string()))
            ),
            Err(e) => println!("{m} {:?} {e:#}", start.elapsed()),
        }
    }
}

// Test transports stay entirely in memory, including every write request.
#[cfg(test)]
fn model() -> Result<String> {
    Ok("TM2137".into())
}
#[cfg(test)]
thread_local! {
 static SENT:std::cell::RefCell<Vec<(String,Value)>>=const{std::cell::RefCell::new(Vec::new())};
 static MODE:std::cell::Cell<u8>=const{std::cell::Cell::new(1)};
}
#[cfg(test)]
async fn call(_: Query, _: Option<u32>, m: &str, p: Value) -> Result<Value> {
    SENT.with_borrow_mut(|v| v.push((m.into(), p.clone())));
    Ok(match m {
        "get_workLoad_mode" => json!({"mode":MODE.get()}),
        "get_ac_power_status" => json!({"ac_power_status":0}),
        "is_support_longbatterylife_and_intelligent" => json!({"result":false}),
        "get_workLoad_mode_decepticon_enable" => bail!("unsupported"),
        "set_workLoad_mode" => {
            MODE.set(p["mode"].as_u64().unwrap() as u8);
            json!({"result":true})
        }
        _ => bail!("unexpected call"),
    })
}
#[cfg(test)]
async fn rpc(_: Option<u32>, m: &str, p: Value) -> Result<Value> {
    SENT.with_borrow_mut(|v| v.push((m.into(), p)));
    Ok(match m {
        LIST => {
            json!({"devices":[{"deviceId":"A","idHash":"H","deviceType":"1","features":[1,2,3]},{"deviceId":"B","deviceType":2,"displayedFeatures":{"padShare":true,"padMirror":true}}]})
        }
        "smartshare.desktop.isDeviceScreenShare" => json!({"opened":false}),
        _ => Value::Null,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> watch::Sender<Cache> {
        SENT.with_borrow_mut(Vec::clear);
        MODE.set(1);
        watch::channel(Cache::default()).0
    }
    fn calls(method: &str) -> Vec<Value> {
        SENT.with_borrow(|v| {
            v.iter()
                .filter(|(m, _)| m == method)
                .map(|(_, p)| p.clone())
                .collect()
        })
    }
    #[tokio::test]
    async fn ambiguous_link_never_submits_a_control() {
        let data = json!({"devices":[{"deviceId":"A","features":[3]},{"idHash":"a"}]});
        assert!(unique_device(&data, "A").is_none());
        let shared = json!({"devices":[{"deviceId":"A","idHash":"B"},{"deviceId":"b"}]});
        assert!(unique_device(&shared, "A").is_none());
        let tx = session();
        read_links(Some(7), &tx).await;
        let selected = tx.borrow().controls.links[0].clone();
        let command = Control::Run(selected.clone(), Desktop);
        assert!(tx.borrow().controls.can_confirm(&command));
        tx.send_modify(|c| {
            let mut other = selected.clone();
            other.name = "另一台手机".into();
            c.controls.links.push(other);
            assert!(!c.controls.event(
                "smartshare.desktop.event.deviceScreenShareOpened",
                &json!({"idHash":"H","state":1})
            ));
        });
        assert!(!tx.borrow().controls.can_confirm(&command));
        assert!(run(Some(7), &tx, selected, Desktop).await.is_err());
        assert!(calls("smartshare.desktop.open").is_empty());
    }
    #[tokio::test]
    async fn phone_requires_callback_and_matches_alias() -> Result<()> {
        let tx = session();
        read_links(Some(7), &tx).await;
        let l = tx.borrow().controls.links[0].clone();
        assert!(run(None, &tx, l.clone(), Desktop).await.is_err());
        run(Some(7), &tx, l.clone(), Desktop).await?;
        assert!(tx.borrow().controls.links[0].active.is_none());
        assert!(!tx.borrow().controls.idle_for_restore());
        assert!(run(Some(7), &tx, l.clone(), Desktop).await.is_err());
        assert_eq!(
            calls("smartshare.desktop.open"),
            vec![json!({"deviceId":"A","source":1})]
        );
        let method = "smartshare.desktop.event.deviceScreenShareOpened";
        tx.send_modify(|c| {
            assert!(
                !c.controls
                    .event(method, &json!({"deviceId":"foreign","state":1}))
            );
            assert!(c.controls.event(method, &json!({"idhash":"h","state":2})));
            assert!(c.controls.links[0].pending.is_some());
            assert!(
                c.controls
                    .event(method, &json!({"deviceId":"A","state":"1"}))
            );
            assert_eq!(c.controls.links[0].options(), vec![Close]);
        });
        let current = tx.borrow().controls.links[0].clone();
        run(Some(7), &tx, current, Close).await?;
        assert_eq!(
            calls("smartshare.desktop.close"),
            vec![json!({"deviceId":"A"})]
        );
        tx.send_modify(|c| {
            c.controls.event(method, &json!({"devId":"A","state":0}));
        });
        assert_eq!(tx.borrow().controls.links[0].options(), vec![Desktop]);
        assert!(tx.borrow().controls.idle_for_restore());
        Ok(())
    }
    #[tokio::test]
    async fn tablet_mode_exclusion_and_no_preemption() -> Result<()> {
        let tx = session();
        read_links(Some(1), &tx).await;
        let get = || tx.borrow().controls.links[1].clone();
        let event =
            |m: &str| tx.send_modify(|c| assert!(c.controls.event(m, &json!({"devId":"B"}))));
        run(Some(1), &tx, get(), Mouse).await?;
        assert_eq!(
            calls("smartshare.padshare.share.start")[0]["canPreemptOther"],
            false
        );
        event("smartshare.padshare.event.share.shareModeOn");
        assert!(run(Some(1), &tx, get(), Mirror).await.is_err());
        run(Some(1), &tx, get(), StopMouse).await?;
        event("smartshare.padshare.event.share.shareModeExit");
        for (op, mode, name) in [(Mirror, 0, "cloneModeOn"), (Extend, 1, "extendModeOn")] {
            run(Some(1), &tx, get(), op).await?;
            assert_eq!(
                calls("smartshare.padshare.coop.dropToPad").last().unwrap()["projectStatus"],
                mode
            );
            event(&format!("smartshare.padshare.event.coop.{name}"));
            assert_eq!(get().options(), vec![StopCast]);
            run(Some(1), &tx, get(), StopCast).await?;
            event("smartshare.padshare.event.coop.castExit");
        }
        Ok(())
    }
    #[tokio::test]
    async fn mode_recheck_and_readback() {
        let tx = session();
        read_mode(&tx, None, false).await;
        assert_eq!(tx.borrow().controls.choices, vec![0, 1, 2]);
        assert!(calls("get_workLoad_mode_decepticon_enable").is_empty());
        read_mode(&tx, Some(3), false).await;
        assert!(calls("set_workLoad_mode").is_empty());
        read_mode(&tx, Some(2), false).await;
        assert_eq!(calls("set_workLoad_mode"), vec![json!({"mode":2})]);
        assert_eq!(tx.borrow().controls.mode, Some(2));
    }
    #[test]
    fn restricted_options() {
        assert_eq!(safe_modes("TM2429", true, false, None), vec![11, 10, 2]);
        assert_eq!(
            safe_modes("TM2137", false, true, Some(true)),
            vec![0, 1, 2, 3]
        );
        assert_eq!(safe_modes("TM2137", false, true, None), vec![0, 1, 2]);
        assert_eq!(safe_modes("TM2427", true, true, None), vec![10]);
        assert!(parse(&json!({"id":"x","deviceType":1,"displayedFeatures":{"mirror":false},"features":[3]})).is_none());
    }
    #[test]
    fn timeout_and_exception() {
        let mut c = Controls::default();
        let mut l = parse(&json!({"id":"p","deviceType":2,"features":["padShare"]})).unwrap();
        l.pending = Some((Mouse, Instant::now() - Duration::from_secs(31)));
        c.links.push(l);
        assert!(c.expire());
        assert!(c.links[0].pending.is_none());
        assert!(c.event(
            "smartshare.padshare.event.share.exceptionToast",
            &json!({"deviceId":"p","exception":4})
        ));
        assert_eq!(c.links[0].note, "协同连接异常");
        assert_eq!(c.links[0].state(), LinkState::Warning);
    }
    #[test]
    fn link_state_distinguishes_pending_active_warning_and_idle() {
        let mut link =
            parse(&json!({"id":"p","deviceType":2,"features":["padShare","padMirror"]})).unwrap();
        assert_eq!(link.state(), LinkState::Idle);
        link.pending = Some((Mirror, Instant::now()));
        assert_eq!(link.state(), LinkState::Busy);
        link.set(Some(Mirror));
        assert_eq!(link.state(), LinkState::Online);
        link.uncertain = true;
        assert_eq!(link.state(), LinkState::Warning);
        link.uncertain = false;
        link.set(None);
        link.note = "连接失败，请检查手机授权".into();
        assert_eq!(link.state(), LinkState::Warning);
    }
    #[tokio::test]
    async fn incoming_tablet_requires_current_confirmation() {
        let tx = session();
        read_links(Some(1), &tx).await;
        let method = "smartshare.padshare.event.coop.startDrop";
        let data = json!({"deviceId":"B","projectStatus":1});
        tx.send_modify(|c| {
            assert!(c.controls.event(method, &data));
            assert!(!c.controls.event(method, &data));
            assert_eq!(c.controls.pad_requests(), 1);
        });
        let selected = tx.borrow().controls.links[1].clone();
        assert_eq!(selected.requested(), Some(Extend));
        assert!(run(Some(1), &tx, selected.clone(), Mirror).await.is_err());
        tx.send_modify(|c| {
            c.controls.links[1].requested =
                Some((Extend, Instant::now() - Duration::from_secs(31)));
            assert!(c.controls.expire());
        });
        assert!(run(Some(1), &tx, selected, Extend).await.is_err());
        assert!(calls("smartshare.padshare.coop.dropToPad").is_empty());
    }
    #[test]
    fn tablet_request_before_opening_controls() {
        let mut c = Controls::default();
        let data = json!({"devId":"B","method":"smartshare.padshare.event.share.startShareMode"});
        let method = "smartshare.padshare.event.*";
        c.pad_hint(
            method,
            &data,
            &[json!({"id":"B","deviceType":2,"features":["padShare"]})],
        );
        assert!(c.event(method, &data));
        assert_eq!(c.links[0].requested(), Some(Mouse));
        assert!(c.event("smartshare.padshare.event.share.shareModeOn", &data));
        assert_eq!(c.pad_requests(), 0);
    }
}

pub(super) async fn compare_modes() {
    for (m, k) in [
        ("get_workLoad_mode", "mode"),
        ("get_performance_mode", "mode"),
        ("get_performance_support_level", "support_level"),
    ] {
        let start = Instant::now();
        match call(Cpu, None, m, json!({})).await {
            Ok(v) => println!("{m} {:?} value={:?}", start.elapsed(), string(&v[k])),
            Err(e) => println!("{m} {:?} {e:#}", start.elapsed()),
        }
    }
}
