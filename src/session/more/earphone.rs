use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Connection {
    Disconnected,
    Waiting,
    Connecting,
    Connected,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarphoneAction {
    Connect,
    Retry,
    Disconnect,
    Unpair,
    Noise(u8),
    Auto(bool),
}
impl EarphoneAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Connect => "连接",
            Self::Retry => "重试",
            Self::Disconnect => "断开",
            Self::Unpair => "取消配对",
            Self::Noise(0) => "关闭降噪",
            Self::Noise(1) => "降噪",
            Self::Noise(_) => "通透",
            Self::Auto(true) => "开启自动连接",
            Self::Auto(false) => "关闭自动连接",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earphone {
    id: i32,
    pub name: String,
    connection: Connection,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub mode: Option<u8>,
    pub auto: Option<bool>,
    same_account: bool,
    revision: u64,
    pending: Option<Instant>,
}
impl Earphone {
    fn new(id: i32) -> Self {
        Self {
            id,
            name: "小米耳机".into(),
            connection: Connection::Disconnected,
            left: None,
            right: None,
            case: None,
            mode: None,
            auto: None,
            same_account: false,
            revision: 0,
            pending: None,
        }
    }
    pub fn status(&self) -> &'static str {
        if self.pending.is_some() {
            return "等待设备响应";
        }
        match self.connection {
            Connection::Disconnected => "未连接",
            Connection::Waiting => "请打开耳机盒",
            Connection::Connecting => "正在连接",
            Connection::Connected => "已连接",
            Connection::Failed => "连接未确认",
        }
    }
    pub fn battery(&self) -> String {
        let label = |n: Option<u8>| n.map_or("—".into(), |n| format!("{n}%"));
        format!(
            "左 {} · 右 {} · 盒 {}",
            label(self.left),
            label(self.right),
            label(self.case)
        )
    }
    pub fn actions(&self) -> Vec<EarphoneAction> {
        if self.pending.is_some() {
            return vec![];
        }
        match self.connection {
            Connection::Disconnected => vec![EarphoneAction::Connect, EarphoneAction::Unpair],
            Connection::Failed => vec![EarphoneAction::Retry, EarphoneAction::Unpair],
            Connection::Connected => {
                let mut options = vec![EarphoneAction::Disconnect];
                if let Some(mode) = self.mode {
                    for other in 0..=2 {
                        if other != mode {
                            options.push(EarphoneAction::Noise(other));
                        }
                    }
                }
                if let Some(auto) = self.auto {
                    options.push(EarphoneAction::Auto(!auto));
                }
                options
            }
            _ => vec![],
        }
    }
    fn snapshot(&mut self, v: &Value) {
        if let Some(name) = field(v, &["name", "deviceName", "podName", "modelName"]) {
            self.name = name.chars().take(100).collect();
        }
        for (key, slot) in [
            ("leftBattery", &mut self.left),
            ("rightBattery", &mut self.right),
            ("boxBattery", &mut self.case),
        ] {
            if v.get(key).is_some() {
                *slot = string(&v[key])
                    .and_then(|s| s.parse::<u8>().ok())
                    .filter(|&n| n <= 100);
            }
        }
        if let Some(mode) = field(v, &["mod", "mode"])
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|&n| n <= 2)
        {
            self.mode = Some(mode);
        }
        if v.get("connectStatus").is_some() || v.get("connectedDevice").is_some() {
            let next = match string(&v["connectStatus"]).as_deref() {
                Some("1") => Connection::Waiting,
                Some("2" | "3") => Connection::Connected,
                _ if flag(&v["connectedDevice"]) == Some(true) => Connection::Connected,
                _ => Connection::Disconnected,
            };
            if next != self.connection {
                self.change(next);
            }
        }
    }
    fn change(&mut self, state: Connection) {
        self.connection = state;
        self.pending = None;
        self.revision += 1;
        if state != Connection::Connected {
            self.auto = None;
        }
    }
}
#[derive(Clone, Default)]
pub struct EarphoneState {
    pub devices: Vec<Earphone>,
    pub bluetooth: Vec<String>,
}
fn headset(class: u32, connected: bool) -> bool {
    // Bluetooth Audio/Video class: wearable headset, hands-free or headphones.
    connected && matches!(class & 0x1ffc, 0x404 | 0x408 | 0x418)
}

fn connected_headsets() -> Vec<String> {
    use windows_sys::Win32::Devices::Bluetooth::*;
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnConnected: 1,
        ..Default::default()
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut names = Vec::new();
    // Inquiry stays disabled. Only enumerate existing Windows connections.
    unsafe {
        let handle = BluetoothFindFirstDevice(&search, &mut info);
        if handle.is_null() {
            return names;
        }
        loop {
            if headset(info.ulClassofDevice, info.fConnected != 0) {
                let end = info
                    .szName
                    .iter()
                    .position(|&u| u == 0)
                    .unwrap_or(info.szName.len());
                let name = String::from_utf16_lossy(&info.szName[..end]);
                if !name.trim().is_empty() {
                    names.push(name.trim().to_owned());
                }
            }
            if BluetoothFindNextDevice(handle, &mut info) == 0 {
                break;
            }
        }
        BluetoothFindDeviceClose(handle);
    }
    names.sort();
    names.dedup();
    names
}

pub(crate) async fn monitor(tx: watch::Sender<Cache>) {
    loop {
        if let Ok(names) = tokio::task::spawn_blocking(connected_headsets).await {
            tx.send_if_modified(|c| {
                let old = &mut c.more.earphones.bluetooth;
                if *old == names {
                    return false;
                }
                *old = names;
                true
            });
        }
        sleep(Duration::from_secs(5)).await;
    }
}

impl EarphoneState {
    pub fn bluetooth_only(&self) -> impl Iterator<Item = &String> {
        self.bluetooth.iter().filter(|name| {
            !self
                .devices
                .iter()
                .any(|d| d.connection == Connection::Connected && d.name.eq_ignore_ascii_case(name))
        })
    }
    pub fn idle(&self) -> bool {
        self.devices.iter().all(|d| {
            d.pending.is_none()
                && !matches!(d.connection, Connection::Connecting | Connection::Waiting)
        })
    }
    fn get(&mut self, id: i32) -> &mut Earphone {
        if let Some(index) = self.devices.iter().position(|d| d.id == id) {
            return &mut self.devices[index];
        }
        self.devices.push(Earphone::new(id));
        self.devices.last_mut().unwrap()
    }
    fn device_id(v: &Value) -> Option<i32> {
        if string(&v["deviceType"]).as_deref() != Some("5")
            && !v["source"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("earphone"))
        {
            return None;
        }
        field(v, &["localId", "deviceId", "id"])?
            .parse::<i32>()
            .ok()
            .filter(|n| *n > 0)
    }
    pub(super) fn sync(&mut self, devices: &[Value], connections: &[Value]) {
        for item in devices.iter().chain(connections) {
            if let Some(id) = Self::device_id(item) {
                self.get(id).snapshot(item);
            }
        }
    }
    pub(super) fn event(&mut self, action: &str, v: &Value) -> bool {
        if action == "deviceAdded" {
            let device = v.get("device").unwrap_or(v);
            let Some(id) = Self::device_id(device) else {
                return false;
            };
            self.get(id).snapshot(device);
            return true;
        }
        let field_name = if action.starts_with("popup.") || action.starts_with("info.") {
            "id"
        } else {
            "localId"
        };
        let Some(id) = string(&v[field_name])
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|n| *n > 0)
        else {
            return false;
        };
        if action == "deviceRemove" {
            self.devices.retain(|d| d.id != id);
            return true;
        }
        if action == "popup.received" {
            self.get(id);
        }
        let Some(device) = self.devices.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        match action {
            "popup.received" | "popup.connectState" => {
                if action == "popup.received" {
                    device.name = label(v, &["name"], "小米耳机");
                    device.same_account = flag(&v["sameAccountDevice"]).unwrap_or(false);
                }
                device.change(
                    match string(&v["connectState"])
                        .map(|s| s.to_ascii_lowercase())
                        .as_deref()
                    {
                        Some("connected") => Connection::Connected,
                        Some("connecting" | "cloudconnecting") => Connection::Connecting,
                        Some("requestconnect") => Connection::Waiting,
                        Some("failed") => Connection::Failed,
                        _ => Connection::Disconnected,
                    },
                );
            }
            "connectState" => device.change(match string(&v["state"]).as_deref() {
                Some("1") => Connection::Waiting,
                Some("2") => Connection::Connecting,
                Some("3") => Connection::Connected,
                Some("4") => Connection::Failed,
                Some("0" | "5") => Connection::Disconnected,
                _ => return false,
            }),
            "earphoneName" | "popup.earphoneName" => {
                device.name = label(v, &["name"], "小米耳机");
                device.revision += 1;
            }
            "sameAccountDevice" | "popup.sameAccountDevice" => {
                device.same_account = flag(&v["isSameAccount"])
                    .or_else(|| flag(&v["sameAccountDevice"]))
                    .unwrap_or(false);
            }
            "info.mode" => {
                device.mode = string(&v["mode"])
                    .and_then(|s| s.parse::<u8>().ok())
                    .filter(|&n| n <= 2);
                device.revision += 1;
                device.pending = None;
            }
            "info.wearError" => {
                device.pending = None;
                device.revision += 1;
            }
            _ => return false,
        }
        true
    }
    pub(super) fn expire(&mut self) -> bool {
        let mut changed = false;
        for device in &mut self.devices {
            if device
                .pending
                .is_some_and(|at| at.elapsed() >= Duration::from_secs(30))
            {
                device.pending = None;
                if matches!(
                    device.connection,
                    Connection::Connecting | Connection::Waiting
                ) {
                    device.connection = Connection::Failed;
                }
                device.revision += 1;
                changed = true;
            }
        }
        changed
    }
}
pub(super) async fn read_auto(owner: Option<u32>, tx: &watch::Sender<Cache>) {
    if owner.is_none() {
        return;
    }
    let devices = tx.borrow().more.earphones.devices.clone();
    for device in devices
        .into_iter()
        .filter(|d| d.connection == Connection::Connected)
        .take(12)
    {
        let args = json!({"localId":device.id});
        let support = rpc(
            owner,
            "smartshare.earphone.devices.isSupportAutoFlowPod",
            args.clone(),
        )
        .await;
        if support.is_ok_and(|v| flag(&v["support"]) == Some(true)) {
            let value = rpc(owner, "smartshare.earphone.devices.isEnableAutoFlow", args)
                .await
                .ok()
                .and_then(|v| flag(&v["enable"]));
            tx.send_if_modified(|c| {
                if let Some(row) = c
                    .more
                    .earphones
                    .devices
                    .iter_mut()
                    .find(|d| d.id == device.id && d.revision == device.revision)
                {
                    row.auto = value;
                    return true;
                }
                false
            });
        }
    }
}
pub(super) async fn action(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: Earphone,
    action: EarphoneAction,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    if matches!(action, EarphoneAction::Auto(_)) {
        let account = rpc(owner, "smartshare.devicepin.getPinnedDevices", json!({})).await?;
        ensure!(
            field(&account, &["currentAccountId"]).is_some(),
            "需要小米账号登录"
        );
    }
    let mut revision = None;
    tx.send_if_modified(|c| {
        let Some(device) = c.more.earphones.devices.iter_mut().find(|d| {
            d.id == selected.id && d.revision == selected.revision && d.actions().contains(&action)
        }) else {
            return false;
        };
        device.pending = Some(Instant::now());
        device.revision += 1;
        revision = Some(device.revision);
        if matches!(action, EarphoneAction::Connect | EarphoneAction::Retry) {
            device.connection = Connection::Connecting;
        }
        true
    });
    let revision = revision.context("耳机状态已变化")?;
    let (method, args) = match action {
        EarphoneAction::Connect => (
            "smartshare.earphone.devices.connect",
            json!({"localId":selected.id}),
        ),
        EarphoneAction::Retry => (
            "smartshare.earphone.devices.retry",
            json!({"localId":selected.id}),
        ),
        EarphoneAction::Disconnect => (
            "smartshare.earphone.devices.disconnect",
            json!({"localId":selected.id}),
        ),
        EarphoneAction::Unpair => (
            "smartshare.earphone.devices.unpair",
            json!({"localId":selected.id}),
        ),
        EarphoneAction::Noise(mode) => (
            match mode {
                0 => "smartshare.earphone.info.setCloseMode",
                1 => "smartshare.earphone.info.setReduceNoiseMode",
                _ => "smartshare.earphone.info.setTransMode",
            },
            json!({"id":selected.id}),
        ),
        EarphoneAction::Auto(enable) => (
            "smartshare.earphone.devices.enableAutoFlow",
            json!({"localId":selected.id,"enable":enable}),
        ),
    };
    let result = rpc(owner, method, args).await;
    let auto = if matches!(action, EarphoneAction::Auto(_)) && result.is_ok() {
        rpc(
            owner,
            "smartshare.earphone.devices.isEnableAutoFlow",
            json!({"localId":selected.id}),
        )
        .await
        .ok()
        .and_then(|v| flag(&v["enable"]))
    } else {
        None
    };
    tx.send_if_modified(|c| {
        let state = &mut c.more.earphones;
        let Some(index) = state
            .devices
            .iter()
            .position(|d| d.id == selected.id && d.revision == revision)
        else {
            return false;
        };
        if result.is_ok() && action == EarphoneAction::Unpair {
            state.devices.remove(index);
            return true;
        }
        let device = &mut state.devices[index];
        if result.is_err() {
            device.pending = None;
            if device.connection == Connection::Connecting {
                device.connection = Connection::Failed;
            }
        } else {
            match action {
                EarphoneAction::Disconnect => device.change(Connection::Disconnected),
                EarphoneAction::Noise(mode) => {
                    device.mode = Some(mode);
                    device.pending = None;
                }
                EarphoneAction::Auto(_) => {
                    device.auto = auto;
                    device.pending = None;
                }
                _ => {}
            }
        }
        true
    });
    result?;
    if let EarphoneAction::Auto(expected) = action {
        ensure!(auto == Some(expected), "自动连接设置未确认");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bluetooth_headset_filter_and_native_precedence() {
        assert!(headset(0x240404, true));
        assert!(!headset(0x240404, false));
        assert!(!headset(0x240414, true));
        let mut state = EarphoneState::default();
        state.bluetooth.push("Buds7S".into());
        assert_eq!(state.bluetooth_only().count(), 1);
        assert!(state.devices.is_empty());
        state.sync(
            &[json!({"deviceType":5,"localId":7,"podName":"Buds7S","connectStatus":3})],
            &[],
        );
        assert_eq!(state.bluetooth_only().count(), 0);
        assert_eq!(state.devices.len(), 1);
    }

    #[test]
    #[ignore = "requires a connected Buds7S"]
    fn live_buds7s() {
        assert!(
            connected_headsets()
                .iter()
                .any(|name| name.contains("Buds7S"))
        );
    }

    #[test]
    fn earphone_snapshot_and_state_events() {
        let mut state = EarphoneState::default();
        state.sync(&[json!({"deviceType":5,"localId":8,"leftBattery":80,"rightBattery":60,"boxBattery":0,"mode":1,"connectStatus":2})],&[]);
        assert_eq!(state.devices[0].battery(), "左 80% · 右 60% · 盒 0%");
        assert!(
            state.devices[0]
                .actions()
                .contains(&EarphoneAction::Noise(2))
        );
        assert!(state.event("info.mode", &json!({"id":8,"mode":2})));
        assert_eq!(state.devices[0].mode, Some(2));
        assert!(state.event("connectState", &json!({"localId":8,"state":0})));
        assert!(
            state.devices[0]
                .actions()
                .contains(&EarphoneAction::Connect)
        );
    }
}
