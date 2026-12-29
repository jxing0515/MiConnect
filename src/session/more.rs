use super::*;

mod account;
mod camera;
mod continuity;
mod earphone;
pub(super) use earphone::monitor as monitor_headsets;
mod settings;
pub mod shortcuts;
mod television;

pub use account::{Account, AccountAction};
pub use camera::CameraSource;
pub use continuity::{Call, CallAction, NoticeAction, NoticeKind, RequestNotice};
pub use earphone::{Earphone, EarphoneAction};
pub use settings::{Choice, ChoiceKind, Toggle, ToggleKind};
pub use television::{CastMode, CastVerification, CastWindow, Television};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Camera,
    Television,
    Continuity,
    Earphones,
    Settings,
    Account,
}
impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Camera => "摄像头",
            Self::Television => "电视投屏",
            Self::Continuity => "接力与通知",
            Self::Earphones => "耳机",
            Self::Settings => "互联设置",
            Self::Account => "账号",
        }
    }
}

#[derive(Clone)]
pub enum MoreRequest {
    Read(Section),
    ReadSystem,
    ReadShortcuts,
    Toggle(Toggle, bool),
    Choice(Choice, u8),
    SelectCamera(CameraSource, bool),
    Cast(Television, CastMode, Option<CastWindow>),
    CastWindows(Television),
    CloseCastWindows,
    VerifyCast(CastVerification, String),
    CancelVerification(CastVerification),
    Notice(RequestNotice, NoticeAction),
    Call(Call, CallAction),
    CancelDrag(u64),
    DismissNotice(u64),
    Earphone(Earphone, EarphoneAction),
    Account(AccountAction),
    ReadRadio,
    RepairRadio,
    Explorer(bool),
    Shortcut(u8, String, String),
    Override(u8, String, String),
    SendTo(bool),
    Startup(bool),
    DisplaySettings,
    ResetShortcuts(bool),
    PowerSave(bool),
    PinDevice(String, bool),
}

#[derive(Clone, Default)]
pub struct MoreState {
    pub camera: camera::CameraState,
    pub television: television::TelevisionState,
    pub settings: settings::SettingsState,
    pub continuity: continuity::ContinuityState,
    pub earphones: earphone::EarphoneState,
    pub account: Account,
    pub pinned: Vec<Value>,
    pub note: String,
}

impl MoreState {
    pub(super) fn apply_pins(&mut self, data: &Value) -> bool {
        let Some(accounts) = data["accounts"].as_array() else {
            return false;
        };
        let current = string(&data["currentAccountId"]);
        let devices: Vec<Value> = current
            .as_deref()
            .and_then(|current| {
                accounts
                    .iter()
                    .find(|account| string(&account["accountId"]).as_deref() == Some(current))
            })
            .and_then(|account| account["devices"].as_array())
            .into_iter()
            .flatten()
            .filter(|device| device.is_object())
            .take(50)
            .cloned()
            .collect();
        if self.pinned == devices {
            false
        } else {
            self.pinned = devices;
            true
        }
    }
    pub(super) fn idle(&self) -> bool {
        self.camera.idle()
            && self.television.idle()
            && self.continuity.idle()
            && self.earphones.idle()
    }
    pub(super) fn sync(&mut self, devices: &[Value], connections: &[Value], cached: bool) {
        self.television.sync(devices, cached);
        self.earphones.sync(devices, connections);
    }
    pub(super) fn event(&mut self, method: &str, params: &Value) -> bool {
        if params["subscribed"] == true || params["subscribed"] == 1 {
            return false;
        }
        if method == "smartshare.relayBox.event.clipboardSync.switchChanged" {
            let Some(enabled) = flag(&params["enabled"]) else {
                return false;
            };
            return self.settings.clipboard_switch(enabled);
        }
        if method == "smartshare.power.event.powerSaveModeChanged" {
            let Some(enabled) = flag(&params["powerSaveMode"]) else {
                return false;
            };
            return self.settings.power_flag(enabled);
        }
        if method == "smartshare.devicepin.event.pinnedDevicesChanged" {
            return self.apply_pins(params);
        }
        if method == "smartshare.netcollab.event.autoConnectCarChanged" {
            let enabled = ["autoConnected", "autoConnectCar", "enabled"]
                .iter()
                .find_map(|key| flag(&params[*key]));
            return enabled.is_some_and(|enabled| self.settings.auto_car(enabled));
        }
        if let Some(action) = method.strip_prefix("smartshare.cameraCooperation.event.") {
            return self.camera.event(action, params);
        }
        if let Some(action) = method.strip_prefix("smartshare.miracast.event.") {
            return self.television.event(action, params);
        }
        if let Some(action) = method.strip_prefix("smartshare.earphone.event.") {
            return self.earphones.event(action, params);
        }
        if method.starts_with("smartshare.hwRadio.event.")
            || method == "smartshare.midrop.event.hwRadioStateChanged"
        {
            return self.settings.radio_event(method, params);
        }
        self.continuity.event(method, params)
    }
    pub fn notice_count(&self) -> usize {
        self.continuity.requests.len()
            + self.continuity.calls.len()
            + self.continuity.notices.len()
            + usize::from(self.television.verification.is_some())
            + usize::from(self.camera.prompt)
    }
}

pub(super) const SUBSCRIPTIONS: &[&str] = &[
    "smartshare.cameraCooperation.event.*",
    "smartshare.miracast.event.*",
    "smartshare.earphone.event.*",
    "smartshare.handoff.event.*",
    "smartshare.audioShare.event.*",
    "smartshare.nfcShare.event.*",
    "smartshare.distributedFile.event.*",
    "smartshare.telephoneCooperation.event.*",
    "smartshare.lowPowerNotification.event.*",
    "smartshare.power.event.powerSaveModeChanged",
    "smartshare.devicepin.event.pinnedDevicesChanged",
    "smartshare.hwRadio.event.*",
];

fn string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn field(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| string(&v[*key]))
}
fn label(v: &Value, keys: &[&str], fallback: &str) -> String {
    field(v, keys)
        .unwrap_or_else(|| fallback.into())
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect()
}
fn flag(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|n| n != 0),
        Value::String(s) => match s.to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}
fn id(v: &Value) -> Option<String> {
    field(v, &["deviceId", "devId", "idhash", "idHash", "id"])
}
fn aliases(v: &Value) -> Vec<String> {
    ["deviceId", "id", "idhash", "idHash", "devId"]
        .iter()
        .filter_map(|k| string(&v[*k]))
        .collect()
}

fn require_owner(owner: Option<u32>) -> Result<u32> {
    owner.context("需要独立监听模式")
}

fn note(tx: &watch::Sender<Cache>, value: impl Into<String>) {
    tx.send_modify(|c| c.more.note = value.into());
}
fn report_failure(tx: &watch::Sender<Cache>, error: &anyhow::Error) {
    note(
        tx,
        format!(
            "操作未确认 · {}",
            error.to_string().chars().take(130).collect::<String>()
        ),
    );
}

async fn refresh_catalog(owner: Option<u32>, tx: &watch::Sender<Cache>) -> Result<()> {
    let base = tx.borrow().catalog_revision;
    refresh(owner, tx, base).await
}

pub(super) async fn initialize(owner: u32, tx: &watch::Sender<Cache>) {
    if let Ok(data) = rpc(
        Some(owner),
        "smartshare.featureSettings.getFeature",
        json!({"feature":"telephoneCooperation"}),
    )
    .await
    {
        if flag(&data["feature"]["enabled"]) == Some(true) {
            let ready = rpc(
                Some(owner),
                "smartshare.telephoneCooperation.init",
                json!({}),
            )
            .await
            .is_ok();
            tx.send_modify(|c| c.more.continuity.phone_ready = ready);
        }
    }
    continuity::restore_pending(Some(owner), tx).await;
    settings::read_radio(Some(owner), tx).await;
    account::read_pins(owner, tx).await;
}
pub(super) fn shutdown_account() {
    account::shutdown();
}
pub(super) async fn shutdown(owner: u32, tx: &watch::Sender<Cache>) {
    television::close_windows(Some(owner), tx).await;
    if tx.borrow().more.continuity.phone_ready {
        let _ = rpc(
            Some(owner),
            "smartshare.telephoneCooperation.uninit",
            json!({}),
        )
        .await;
    }
    account::shutdown();
}

pub(super) fn worker(
    owner: Option<u32>,
    tx: watch::Sender<Cache>,
    jobs: &mut tokio::task::JoinSet<()>,
) -> tokio::sync::mpsc::UnboundedSender<MoreRequest> {
    let (send, mut recv) = tokio::sync::mpsc::unbounded_channel();
    if let Some(owner) = owner {
        let quick_tx = tx.clone();
        jobs.spawn(async move { settings::quick_features(owner, &quick_tx).await });
        let init_tx = tx.clone();
        jobs.spawn(async move { initialize(owner, &init_tx).await });
    }
    jobs.spawn(async move {
        let mut timer=tokio::time::interval(Duration::from_secs(1));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                request=recv.recv()=>{
                    let Some(request)=request else{break};
                    if matches!(request, MoreRequest::Read(_)) {
                        let read_tx = tx.clone();
                        tokio::spawn(async move { handle(owner, &read_tx, request).await; });
                    } else {
                        handle(owner,&tx,request).await;
                    }
                },
                _=timer.tick(),if owner.is_some()=>{
                    let _=tx.send_if_modified(|c|c.more.camera.expire() | c.more.continuity.expire() | c.more.earphones.expire());
                    television::tick(owner,&tx).await;
                    continuity::tick(owner,&tx).await;
                },
            }
        }
    });
    send
}

async fn handle(owner: Option<u32>, tx: &watch::Sender<Cache>, request: MoreRequest) {
    let writing = matches!(request, MoreRequest::Toggle(..) | MoreRequest::Choice(..));
    tx.send_modify(|c| {
        c.more.note.clear();
        match &request {
            MoreRequest::Toggle(t, enabled) => {
                c.more.settings.pending_toggle = Some(Toggle {
                    kind: t.kind.clone(),
                    enabled: *enabled,
                })
            }
            MoreRequest::Choice(t, value) => {
                c.more.settings.pending_choice = Some(Choice {
                    kind: t.kind,
                    value: *value,
                })
            }
            _ => {}
        }
    });
    let result: Result<()> = match request {
        MoreRequest::Read(section) => match section {
            Section::Camera => camera::read(owner, tx).await,
            Section::Television => refresh_catalog(owner, tx).await,
            Section::Continuity => settings::read_continuity(owner, tx).await,
            Section::Earphones => {
                let result = refresh_catalog(owner, tx).await;
                if result.is_ok() {
                    earphone::read_auto(owner, tx).await;
                }
                result
            }
            Section::Settings => settings::read(owner, tx).await,
            Section::Account => account::read(tx).await,
        },
        MoreRequest::Toggle(toggle, enabled) => settings::set(owner, tx, toggle, enabled).await,
        MoreRequest::Choice(choice, value) => settings::set_choice(owner, tx, choice, value).await,
        MoreRequest::SelectCamera(source, connect) => {
            camera::select(owner, tx, source, connect).await
        }
        MoreRequest::Cast(device, mode, window) => {
            television::cast(owner, tx, device, mode, window).await
        }
        MoreRequest::CastWindows(device) => television::windows(owner, tx, device).await,
        MoreRequest::CloseCastWindows => {
            television::close_windows(owner, tx).await;
            Ok(())
        }
        MoreRequest::VerifyCast(verification, code) => {
            television::verify_code(owner, tx, verification, code).await
        }
        MoreRequest::CancelVerification(verification) => {
            television::cancel_verify(owner, tx, verification, false).await
        }
        MoreRequest::Notice(request, action) => {
            continuity::respond(owner, tx, request, action).await
        }
        MoreRequest::Call(call, action) => continuity::call(owner, tx, call, action).await,
        MoreRequest::CancelDrag(revision) => continuity::cancel_drag(owner, tx, revision).await,
        MoreRequest::DismissNotice(revision) => {
            tx.send_modify(|c| c.more.continuity.notices.retain(|n| n.revision != revision));
            Ok(())
        }
        MoreRequest::Earphone(device, action) => earphone::action(owner, tx, device, action).await,
        MoreRequest::Account(action) => account::action(owner, tx, action).await,
        MoreRequest::ReadSystem => settings::read_system(owner, tx).await,
        MoreRequest::ReadShortcuts => {
            tx.send_modify(|c| {
                c.more.settings.conflict = None;
                c.more.settings.shortcuts.clear();
            });
            let (desktop, clipboard) = tokio::join!(
                shortcuts::read(owner, tx, false),
                shortcuts::read(owner, tx, true)
            );
            desktop.and(clipboard)
        }
        MoreRequest::ReadRadio => {
            settings::read_radio(owner, tx).await;
            Ok(())
        }
        MoreRequest::RepairRadio => settings::repair_radio(owner, tx).await,
        MoreRequest::Override(id, old, key) => {
            shortcuts::update(owner, tx, id, old, key, true).await
        }
        MoreRequest::Shortcut(state, old, key) => shortcuts::set(owner, tx, state, old, key).await,
        MoreRequest::Explorer(enabled) => settings::set_explorer(tx, enabled).await,
        MoreRequest::SendTo(enabled) => settings::set_send_to(tx, enabled).await,
        MoreRequest::Startup(enabled) => settings::set_startup(tx, enabled).await,
        MoreRequest::DisplaySettings => settings::open_display_settings(owner, tx).await,
        MoreRequest::ResetShortcuts(clipboard) => {
            settings::reset_shortcuts(owner, tx, clipboard).await
        }
        MoreRequest::PowerSave(enabled) => settings::set_power_save(owner, tx, enabled).await,
        MoreRequest::PinDevice(id, pinned) => account::set_pinned(owner, tx, id, pinned).await,
    };
    if writing {
        tx.send_modify(|c| {
            c.more.settings.pending_toggle = None;
            c.more.settings.pending_choice = None;
            c.more.settings.write_revision += 1;
        });
    }
    if let Err(error) = result {
        report_failure(tx, &error);
    }
}

#[cfg(test)]
thread_local! {
    static SENT:std::cell::RefCell<Vec<(String,Value)>>=const{std::cell::RefCell::new(Vec::new())};
    static REPLIES:std::cell::RefCell<std::collections::HashMap<String,Value>>=std::cell::RefCell::new(std::collections::HashMap::new());
}
#[cfg(test)]
async fn rpc(_: Option<u32>, method: &str, args: Value) -> Result<Value> {
    SENT.with_borrow_mut(|sent| sent.push((method.into(), args)));
    Ok(REPLIES.with_borrow(|responses| responses.get(method).cloned().unwrap_or(json!({}))))
}

#[test]
fn clipboard_shortcut_ignores_subscription_ack() {
    let mut state = MoreState::default();
    let event = "smartshare.relayBox.event.clipboardSync.showClipboardWindow";
    assert!(!state.event(event, &json!({"subscribed":true})));
    assert!(state.continuity.clipboard_open_request.is_none());
    assert!(state.event(event, &json!({})));
    assert!(state.continuity.clipboard_open_request.is_some());
}

#[tokio::test]
async fn toggle_readback_clears_pending_and_does_not_repeat_a_write() {
    let (tx, _) = watch::channel(Cache::default());
    let read = "smartshare.relayBox.clipboardSync.getSwitch";
    let write = "smartshare.relayBox.clipboardSync.setSwitch";
    let request = MoreRequest::Toggle(
        Toggle {
            kind: ToggleKind::Clipboard,
            enabled: false,
        },
        true,
    );
    REPLIES.with_borrow_mut(|r| r.insert(read.into(), json!({"enabled":false})));
    SENT.with_borrow_mut(|s| s.clear());
    handle(Some(7), &tx, request.clone()).await;
    {
        let c = tx.borrow();
        assert!(c.more.settings.pending_toggle.is_none());
        assert!(!c.more.settings.toggles[0].enabled);
        assert!(c.more.note.contains("开关未生效"));
    }
    REPLIES.with_borrow_mut(|r| r.insert(read.into(), json!({"enabled":true})));
    handle(Some(7), &tx, request).await;
    assert!(tx.borrow().more.settings.toggles[0].enabled);
    tx.send_modify(|c| c.tools.preparing_send = true);
    REPLIES.with_borrow_mut(|r| {
        r.insert(
            "smartshare.midrop.task.status.get".into(),
            json!({"statuses":[]}),
        )
    });
    handle(
        Some(7),
        &tx,
        MoreRequest::Toggle(
            Toggle {
                kind: ToggleKind::Clipboard,
                enabled: true,
            },
            false,
        ),
    )
    .await;
    assert!(tx.borrow().more.note.contains("请先结束正在进行的互联操作"));
    SENT.with_borrow_mut(|s| {
        assert_eq!(s.iter().filter(|(m, _)| m == write).count(), 1);
        s.clear();
    });
    REPLIES.with_borrow_mut(|r| r.clear());
}
