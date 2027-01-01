use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastMode {
    Mirror,
    Extend,
    Window,
    Stop,
}
impl CastMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mirror => "复制屏幕",
            Self::Extend => "扩展屏幕",
            Self::Window => "窗口投屏",
            Self::Stop => "结束投屏",
        }
    }
    fn number(self) -> Option<u8> {
        match self {
            Self::Mirror => Some(0),
            Self::Extend => Some(1),
            Self::Window => Some(2),
            Self::Stop => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Television {
    id: String,
    aliases: Vec<String>,
    pub name: String,
    pub connected: bool,
    pub mode: Option<CastMode>,
}
impl Television {
    fn parse(v: &Value) -> Option<Self> {
        if string(&v["deviceType"]).as_deref() != Some("4") {
            return None;
        }
        let id = id(v)?;
        let connected = flag(&v["connectedDevice"]) == Some(true)
            || string(&v["connectStatus"])
                .and_then(|s| s.parse::<u32>().ok())
                .is_some_and(|n| n != 0);
        let mode = if connected {
            match field(v, &["currentMode", "current_mode"])
                .as_deref()
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("0" | "mirror") => Some(CastMode::Mirror),
                Some("1" | "extend") => Some(CastMode::Extend),
                Some("2" | "window-only" | "windowonly") => Some(CastMode::Window),
                _ => None,
            }
        } else {
            None
        };
        Some(Self {
            id,
            aliases: aliases(v),
            name: label(v, &["name", "deviceName", "modelName"], "电视"),
            connected,
            mode,
        })
    }
    pub fn options(&self) -> Vec<CastMode> {
        let mut modes = vec![CastMode::Mirror, CastMode::Extend, CastMode::Window];
        if self.connected {
            modes.retain(|mode| Some(*mode) != self.mode);
            modes.push(CastMode::Stop);
        }
        modes
    }
    fn matches(&self, id: &str) -> bool {
        self.aliases.iter().any(|a| a.eq_ignore_ascii_case(id))
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CastWindow {
    handle: u64,
    process: u32,
    pub title: String,
}
impl CastWindow {
    fn parse(v: &Value) -> Option<Self> {
        let handle = string(&v["hwnd"])?.parse().ok()?;
        let title = string(&v["windowTitle"])?;
        if [
            "XiaomiPcManagerBaseWindow",
            "PcClipboardMainWindow",
            "DragWindow",
            "XiaomiPcControlCenterWindow",
        ]
        .contains(&title.as_str())
        {
            return None;
        }
        let process = window_process(handle)?;
        Some(Self {
            handle,
            process,
            title: title
                .chars()
                .filter(|c| !c.is_control())
                .take(100)
                .collect(),
        })
    }
    fn valid(&self) -> bool {
        window_process(self.handle) == Some(self.process)
    }
}
#[cfg(not(test))]
fn window_process(handle: u64) -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindowVisible};
    let hwnd = usize::try_from(handle).ok()? as *mut std::ffi::c_void;
    if hwnd.is_null() {
        return None;
    }
    let mut process = 0;
    let valid =
        unsafe { IsWindowVisible(hwnd) != 0 && GetWindowThreadProcessId(hwnd, &mut process) != 0 };
    (valid && process != 0 && process != std::process::id()).then_some(process)
}
#[cfg(test)]
fn window_process(handle: u64) -> Option<u32> {
    (handle != 0).then_some(9)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CastVerification {
    id: String,
    revision: u64,
    deadline: Instant,
}
impl CastVerification {
    pub fn seconds(&self) -> u64 {
        self.deadline
            .saturating_duration_since(Instant::now())
            .as_secs()
    }
}
#[derive(Clone)]
struct Pending {
    device: Television,
    mode: CastMode,
    started: Instant,
    revision: u64,
}
#[derive(Clone, Default)]
pub struct TelevisionState {
    pub devices: Vec<Television>,
    pub cached: bool,
    pub windows: Vec<CastWindow>,
    pub picker: Option<Television>,
    pub verification: Option<CastVerification>,
    pub note: String,
    pending: Option<Pending>,
    uncertain: bool,
    revision: u64,
    refresh_due: bool,
    refreshed: Option<Instant>,
}
impl TelevisionState {
    pub fn idle(&self) -> bool {
        !self.uncertain
            && self.pending.is_none()
            && self.verification.is_none()
            && !self.devices.iter().any(|d| d.connected)
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn can_cast(&self, device: &Television) -> bool {
        !self.cached
            && self.pending.is_none()
            && self.devices.contains(device)
            && !self
                .devices
                .iter()
                .any(|d| d.id != device.id && d.connected)
    }
    pub(super) fn sync(&mut self, devices: &[Value], cached: bool) {
        self.devices = devices.iter().filter_map(Television::parse).collect();
        self.cached = cached;
        if cached {
            return;
        }
        if let Some(pending) = &self.pending {
            match self.devices.iter().find(|d| d.id == pending.device.id) {
                Some(d)
                    if (pending.mode == CastMode::Stop && !d.connected)
                        || (pending.mode != CastMode::Stop
                            && d.connected
                            && d.mode == Some(pending.mode)) =>
                {
                    self.note = if pending.mode == CastMode::Stop {
                        "电视投屏已结束"
                    } else {
                        "电视投屏已连接"
                    }
                    .into();
                    self.pending = None;
                    self.verification = None;
                    self.uncertain = false;
                }
                None => {
                    self.pending = None;
                    self.verification = None;
                    self.uncertain = true;
                    self.note = "电视已离线，投屏状态未确认".into();
                }
                _ => {}
            }
        }
    }
    pub(super) fn event(&mut self, action: &str, v: &Value) -> bool {
        if action == "hideSelectWindow" {
            let source = id(v);
            if self
                .picker
                .as_ref()
                .is_some_and(|d| source.as_ref().is_none_or(|s| d.matches(s)))
            {
                self.picker = None;
                self.windows.clear();
                return true;
            }
            return false;
        }
        if !matches!(
            action,
            "deviceConnected"
                | "deviceDisconnected"
                | "switchModeResult"
                | "firstPictureEvent"
                | "failed"
                | "verify"
                | "verifyResult"
        ) {
            return false;
        }
        self.refresh_due = true;
        let Some(pending) = &self.pending else {
            return true;
        };
        let source = id(v).or_else(|| id(&v["device"]));
        if source
            .as_ref()
            .is_some_and(|id| !pending.device.matches(id))
        {
            return false;
        }
        match action {
            "verify" => {
                if self.verification.is_none() {
                    self.verification = Some(CastVerification {
                        id: pending.device.id.clone(),
                        revision: pending.revision,
                        deadline: Instant::now() + Duration::from_secs(60),
                    });
                }
                self.note = "请输入电视显示的四位验证码".into();
            }
            "verifyResult" => match string(&v["result"]).as_deref() {
                Some("1") => self.note = "验证码错误，请重新输入".into(),
                Some("0") => {
                    self.verification = None;
                    if let Some(p) = &mut self.pending {
                        p.started = Instant::now();
                    }
                    self.note = "验证通过，等待连接".into();
                }
                _ => {
                    self.verification = None;
                    self.pending = None;
                    self.uncertain = true;
                    self.note = "电视验证失败或超时".into();
                }
            },
            "failed" | "deviceDisconnected" => {
                self.verification = None;
                self.pending = None;
                self.uncertain = action == "failed";
                self.note = if action == "failed" {
                    "电视投屏失败，请检查设备与驱动"
                } else {
                    "电视已断开"
                }
                .into();
            }
            _ => {}
        }
        true
    }
}

async fn check(owner: Option<u32>, tx: &watch::Sender<Cache>, selected: &Television) -> Result<()> {
    refresh_catalog(owner, tx).await?;
    let c = tx.borrow();
    let state = &c.more.television;
    ensure!(
        state.can_cast(selected),
        "当前无法投屏，请确认电视在线且没有其他投屏"
    );
    Ok(())
}
pub(super) async fn windows(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: Television,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    check(owner, tx, &selected).await?;
    close_windows(owner, tx).await;
    rpc(
        owner,
        "smartshare.miracast.windowVisibilityChange",
        json!({"visible":true,"idhash":selected.id}),
    )
    .await?;
    tx.send_modify(|c| {
        c.more.television.picker = Some(selected.clone());
        c.more.television.windows.clear();
    });
    let result = rpc(owner, "smartshare.miracast.getWindowList", json!({})).await;
    match result {
        Ok(result) if result["windows"].is_array() => {
            let windows = result["windows"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(CastWindow::parse)
                .take(50)
                .collect();
            tx.send_if_modified(|c| {
                if c.more.television.picker.as_ref() != Some(&selected) {
                    return false;
                }
                c.more.television.windows = windows;
                true
            });
            Ok(())
        }
        _ => {
            close_windows(owner, tx).await;
            bail!("窗口列表不可用")
        }
    }
}
pub(super) async fn close_windows(owner: Option<u32>, tx: &watch::Sender<Cache>) {
    let mut picker = None;
    tx.send_if_modified(|c| {
        picker = c.more.television.picker.take();
        c.more.television.windows.clear();
        picker.is_some()
    });
    if let (Some(owner), Some(picker)) = (owner, picker) {
        let _ = rpc(
            Some(owner),
            "smartshare.miracast.windowVisibilityChange",
            json!({"visible":false,"idhash":picker.id}),
        )
        .await;
    }
}
pub(super) async fn cast(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: Television,
    mode: CastMode,
    window: Option<CastWindow>,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    ensure!(selected.options().contains(&mode), "投屏模式已变化");
    check(owner, tx, &selected).await?;
    let window_handle = if mode == CastMode::Window {
        let window = window.context("请先选择窗口")?;
        let c = tx.borrow();
        ensure!(
            c.more.television.picker.as_ref() == Some(&selected)
                && c.more.television.windows.contains(&window)
                && window.valid(),
            "窗口已变化或关闭"
        );
        window.handle
    } else {
        0
    };
    close_windows(owner, tx).await;
    let mut started = false;
    tx.send_if_modified(|c| {
        let state = &mut c.more.television;
        if !state.can_cast(&selected) {
            return false;
        }
        state.revision += 1;
        state.pending = Some(Pending {
            device: selected.clone(),
            mode,
            started: Instant::now(),
            revision: state.revision,
        });
        state.note = "等待电视响应".into();
        started = true;
        true
    });
    ensure!(started, "电视状态已变化");
    let (method, args) = if mode == CastMode::Stop {
        ("smartshare.miracast.stop", json!({}))
    } else if selected.connected {
        (
            "smartshare.miracast.switchMode",
            json!({"mode":mode.number().unwrap(),"selectWindow":window_handle}),
        )
    } else {
        (
            "smartshare.miracast.start",
            json!({"idhash":selected.id,"mode":mode.number().unwrap(),"selectWindow":window_handle}),
        )
    };
    let result = rpc(owner, method, args).await;
    if result.is_err() {
        tx.send_modify(|c| {
            c.more.television.note = "投屏请求未确认，请刷新电视状态".into();
            c.more.television.uncertain = true;
        });
    }
    result?;
    Ok(())
}
pub(super) async fn verify_code(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    verification: CastVerification,
    code: String,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    ensure!(
        code.len() == 4
            && code.bytes().all(|b| b.is_ascii_digit())
            && verification.seconds() > 0
            && tx.borrow().more.television.verification.as_ref() == Some(&verification),
        "验证请求已过期"
    );
    rpc(
        owner,
        "smartshare.miracast.inputVerifyCode",
        json!({"verifyCode":code}),
    )
    .await?;
    Ok(())
}
pub(super) async fn cancel_verify(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    verification: CastVerification,
    timeout: bool,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    ensure!(
        tx.borrow().more.television.verification.as_ref() == Some(&verification),
        "验证请求已变化"
    );
    let method = if timeout {
        "smartshare.miracast.verifyCodeTimeout"
    } else {
        "smartshare.miracast.cancel"
    };
    rpc(owner, method, json!({})).await?;
    tx.send_if_modified(|c| {
        let state = &mut c.more.television;
        if state.verification.as_ref() != Some(&verification) {
            return false;
        }
        state.verification = None;
        state.pending = None;
        state.note = "电视验证已取消".into();
        true
    });
    Ok(())
}
pub(super) async fn tick(owner: Option<u32>, tx: &watch::Sender<Cache>) {
    let timeout = tx
        .borrow()
        .more
        .television
        .verification
        .clone()
        .filter(|v| v.seconds() == 0);
    if let Some(verify) = timeout {
        if cancel_verify(owner, tx, verify, true).await.is_err() {
            tx.send_modify(|c| {
                c.more.television.verification = None;
                c.more.television.pending = None;
                c.more.television.uncertain = true;
                c.more.television.note = "电视验证超时，状态未确认".into();
            });
        }
    }
    let mut refresh_now = false;
    tx.send_if_modified(|c| {
        let state = &mut c.more.television;
        if state.verification.is_none()
            && state
                .pending
                .as_ref()
                .is_some_and(|p| p.started.elapsed() > Duration::from_secs(30))
        {
            state.pending = None;
            state.uncertain = true;
            state.note = "电视响应超时，请刷新确认".into();
            state.refresh_due = true;
        }
        if (state.refresh_due || state.pending.is_some())
            && state
                .refreshed
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(2))
        {
            state.refresh_due = false;
            state.refreshed = Some(Instant::now());
            refresh_now = true;
            return true;
        }
        false
    });
    if refresh_now {
        let _ = refresh_catalog(owner, tx).await;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn television_modes_and_verification_are_bound_to_target() {
        let mut state = TelevisionState::default();
        state.sync(
            &[json!({"deviceType":4,"deviceId":"TV","idhash":"hash","connectStatus":0})],
            false,
        );
        let device = state.devices[0].clone();
        assert!(state.can_cast(&device));
        state.pending = Some(Pending {
            device,
            mode: CastMode::Mirror,
            started: Instant::now(),
            revision: 2,
        });
        assert!(!state.event("verify", &json!({"idhash":"other"})));
        assert!(state.event("verify", &json!({"idhash":"hash"})));
        assert!(state.verification.is_some());
        state.event("verifyResult", &json!({"idhash":"hash","result":0}));
        state.sync(
            &[json!({"deviceType":4,"deviceId":"TV","connectStatus":1,"currentMode":0})],
            false,
        );
        assert!(!state.busy());
        assert_eq!(state.devices[0].mode, Some(CastMode::Mirror));
        assert!(!state.idle());
    }
}
