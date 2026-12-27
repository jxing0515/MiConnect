use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToggleKind {
    Feature(String),
    Handoff,
    Notification,
    RemoteFiles,
    PreferLan,
    AutoCar,
    Clipboard,
    DesktopTaskbar,
    HideTitle,
    PadEdge,
}

const FEATURES: &[(&str, &str)] = &[
    ("connection", "跨设备互联"),
    ("miDrop", "小米互传"),
    ("smartDesktop", "妙享桌面"),
    ("padMirrorClone", "平板镜像"),
    ("padMirrorExtend", "平板扩展"),
    ("padShare", "键鼠共享"),
    ("netCollab", "手机网络共享"),
    ("cameraCooperation", "摄像头协同"),
    ("earphoneQuickConnect", "耳机快连"),
    ("audioShare", "音乐接力"),
    ("telephoneCooperation", "电话协同"),
    ("nfcShareOpenDesktop", "碰一碰"),
    ("lowPowerNotification", "设备低电量提醒"),
    ("powerSavingMode", "互联省电模式"),
];

impl ToggleKind {
    fn spec(&self) -> Option<(&'static str, &'static str, &'static str, bool)> {
        Some(match self {
            Self::Feature(_) => return None,
            Self::Handoff => ("handoff.getSwitch", "handoff.setSwitch", "on", false),
            Self::Notification => (
                "appSetting.getShowNotification",
                "appSetting.setShowNotification",
                "show",
                false,
            ),
            Self::RemoteFiles => (
                "appSetting.getRemoteFileManagement",
                "appSetting.setRemoteFileManagement",
                "enabled",
                false,
            ),
            Self::PreferLan => (
                "desktop.getCanSupportWlan",
                "desktop.setCanSupportWlan",
                "support",
                false,
            ),
            Self::AutoCar => (
                "netcollab.getAutoConnectCar",
                "netcollab.setAutoConnectCar",
                "autoConnected",
                false,
            ),
            Self::Clipboard => (
                "relayBox.clipboardSync.getSwitch",
                "relayBox.clipboardSync.setSwitch",
                "enabled",
                false,
            ),
            Self::DesktopTaskbar => (
                "desktop.getTaskbarSwitch",
                "desktop.setTaskbarSwitch",
                "on",
                false,
            ),
            Self::HideTitle => (
                "desktop.getTitleState",
                "desktop.setTitleState",
                "show",
                true,
            ),
            Self::PadEdge => (
                "padshare.mouseTrigger.getSettings",
                "padshare.mouseTrigger.setSettings",
                "on",
                false,
            ),
        })
    }
    pub fn title(&self) -> &'static str {
        match self {
            Self::Feature(key) => FEATURES
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, title)| *title)
                .unwrap_or("互联功能"),
            Self::Handoff => "应用接力",
            Self::Notification => "跨设备通知",
            Self::RemoteFiles => "跨设备文件服务",
            Self::PreferLan => "优先局域网互联",
            Self::AutoCar => "自动连接汽车网络",
            Self::Clipboard => "剪贴板同步",
            Self::DesktopTaskbar => "妙享桌面任务栏入口",
            Self::HideTitle => "自动隐藏妙享桌面标题栏",
            Self::PadEdge => "屏幕边缘快捷连接",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toggle {
    pub kind: ToggleKind,
    pub enabled: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceKind {
    MirrorBar,
    ExtendBar,
    MirrorAudio,
    ExtendAudio,
    MirrorRatio,
    PadPosition,
}
impl ChoiceKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::MirrorBar => "镜像控制栏",
            Self::ExtendBar => "扩展控制栏",
            Self::MirrorAudio => "镜像音频输出",
            Self::ExtendAudio => "扩展音频输出",
            Self::MirrorRatio => "镜像比例",
            Self::PadPosition => "键鼠共享位置",
        }
    }
    pub fn options(self) -> &'static [&'static str] {
        match self {
            Self::MirrorBar | Self::ExtendBar => &["隐藏", "左侧", "右侧"],
            Self::MirrorAudio | Self::ExtendAudio | Self::MirrorRatio => &["平板", "电脑"],
            Self::PadPosition => &["左侧", "上方", "右侧", "下方"],
        }
    }
    fn spec(self) -> (&'static str, &'static str, &'static str, Option<u8>, bool) {
        match self {
            Self::MirrorBar => (
                "padshare.coop.getDockerStatus",
                "padshare.coop.setDockerStatus",
                "dockerStatus",
                Some(0),
                false,
            ),
            Self::ExtendBar => (
                "padshare.coop.getDockerStatus",
                "padshare.coop.setDockerStatus",
                "dockerStatus",
                Some(1),
                false,
            ),
            Self::MirrorAudio => (
                "padshare.coop.getAudioSource",
                "padshare.coop.setAudioSource",
                "usePcAudio",
                Some(0),
                true,
            ),
            Self::ExtendAudio => (
                "padshare.coop.getAudioSource",
                "padshare.coop.setAudioSource",
                "usePcAudio",
                Some(1),
                true,
            ),
            Self::MirrorRatio => (
                "padshare.coop.getPadResolution",
                "padshare.coop.setPadResolution",
                "followPc",
                None,
                true,
            ),
            Self::PadPosition => (
                "padshare.share.getMonitorPosition",
                "padshare.share.setMonitorPosition",
                "position",
                None,
                false,
            ),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub kind: ChoiceKind,
    pub value: u8,
}
#[derive(Clone, Default)]
pub struct RadioStatus {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub note: String,
}
#[derive(Clone, Default)]
pub struct SettingsState {
    pub pending_toggle: Option<Toggle>,
    pub pending_choice: Option<Choice>,
    pub(super) write_revision: u64,
    pub region: String,
    pub conflict: Option<(u8, String, String)>,
    pub toggles: Vec<Toggle>,
    pub choices: Vec<Choice>,
    pub radio: RadioStatus,
    pub shortcuts: std::collections::BTreeMap<u8, Option<String>>,
    pub explorer: Option<super::super::shell::SendTo>,
    pub send_to: Option<bool>,
    pub send_to_blocked: bool,
    pub send_to_note: String,
    pub startup: Option<bool>,
    pub startup_blocked: bool,
    pub startup_note: String,
    pub power_save: Option<bool>,
    pub loaded: bool,
}
impl SettingsState {
    pub(super) fn power_flag(&mut self, enabled: bool) -> bool {
        let changed = self.power_save != Some(enabled);
        self.power_save = Some(enabled);
        changed
    }
    pub(super) fn auto_car(&mut self, enabled: bool) -> bool {
        let Some(row) = self
            .toggles
            .iter_mut()
            .find(|row| row.kind == ToggleKind::AutoCar)
        else {
            return false;
        };
        if row.enabled == enabled {
            false
        } else {
            row.enabled = enabled;
            true
        }
    }
    pub(super) fn clipboard_switch(&mut self, enabled: bool) -> bool {
        let Some(row) = self
            .toggles
            .iter_mut()
            .find(|toggle| toggle.kind == ToggleKind::Clipboard)
        else {
            return false;
        };
        if row.enabled == enabled {
            return false;
        }
        row.enabled = enabled;
        true
    }
    pub(super) fn radio_event(&mut self, method: &str, v: &Value) -> bool {
        if v["subscribed"] == true || v["subscribed"] == 1 {
            return false;
        }
        if method == "smartshare.midrop.event.hwRadioStateChanged" {
            let Some(on) = flag(&v["on"]) else {
                return false;
            };
            if on {
                self.radio.wifi = Some(true);
                self.radio.bluetooth = Some(true);
                self.radio.note.clear();
            } else {
                self.radio.wifi = None;
                self.radio.bluetooth = None;
                self.radio.note = "无线模块状态已变化，请重新检查".into();
            }
            return true;
        }
        if method == "smartshare.hwRadio.event.repairFailed" {
            let name = match string(&v["type"]).as_deref() {
                Some("0") => "蓝牙",
                Some("1") => "Wi-Fi",
                _ => "蓝牙或 Wi-Fi",
            };
            self.radio.wifi = None;
            self.radio.bluetooth = None;
            self.radio.note = format!("未能开启{name}，请检查系统设置");
            return true;
        }
        if method == "smartshare.hwRadio.event.stateChange" {
            let Some(enabled) = flag(&v["state"]) else {
                return false;
            };
            match string(&v["type"]).as_deref() {
                Some("0") => self.radio.bluetooth = Some(enabled),
                Some("1") => self.radio.wifi = Some(enabled),
                _ => return false,
            }
            self.radio.note.clear();
            return true;
        }
        false
    }
}

async fn get_toggle(owner: Option<u32>, kind: &ToggleKind) -> Result<bool> {
    if let ToggleKind::Feature(key) = kind {
        ensure!(FEATURES.iter().any(|(k, _)| *k == key), "未知功能");
        let data = rpc(
            owner,
            "smartshare.featureSettings.getFeature",
            json!({"feature":key}),
        )
        .await?;
        return flag(&data["feature"]["enabled"]).context("功能状态不可用");
    }
    let (read, _, field, invert) = kind.spec().unwrap();
    let data = rpc(owner, &format!("smartshare.{read}"), json!({})).await?;
    Ok(flag(&data[field]).context("开关状态不可用")? ^ invert)
}
async fn get_choice(owner: Option<u32>, kind: ChoiceKind) -> Result<u8> {
    let (read, _, field, project, boolean) = kind.spec();
    let args = project.map_or(json!({}), |project| json!({"projectStatus":project}));
    let data = rpc(owner, &format!("smartshare.{read}"), args).await?;
    let value = if boolean {
        u8::from(flag(&data[field]).context("选项状态不可用")?)
    } else {
        string(&data[field]).context("选项不可用")?.parse::<u8>()?
    };
    ensure!((value as usize) < kind.options().len(), "未知选项");
    Ok(value)
}
fn store_toggle(tx: &watch::Sender<Cache>, toggle: Toggle) {
    tx.send_modify(|c| {
        let list = &mut c.more.settings.toggles;
        if let Some(row) = list.iter_mut().find(|row| row.kind == toggle.kind) {
            *row = toggle;
        } else {
            list.push(toggle);
        }
    });
}
pub(super) async fn read_continuity(owner: Option<u32>, tx: &watch::Sender<Cache>) -> Result<()> {
    for kind in [
        ToggleKind::Handoff,
        ToggleKind::Notification,
        ToggleKind::RemoteFiles,
    ] {
        if let Ok(enabled) = get_toggle(owner, &kind).await {
            store_toggle(tx, Toggle { kind, enabled });
        }
    }
    Ok(())
}
pub(super) async fn quick_features(owner: u32, tx: &watch::Sender<Cache>) {
    let Ok(data) = rpc(Some(owner), "smartshare.featureSettings.getAll", json!({})).await else {
        return;
    };
    let Some(features) = data["features"].as_array() else {
        return;
    };
    tx.send_if_modified(|c| {
        let state = &mut c.more.settings;
        if state.loaded {
            return false;
        }
        let mut changed = false;
        for feature in features {
            let (Some(key), Some(enabled)) = (feature["key"].as_str(), flag(&feature["enabled"]))
            else {
                continue;
            };
            if !matches!(
                key,
                "smartDesktop" | "padMirrorClone" | "padMirrorExtend" | "padShare"
            ) {
                continue;
            }
            let kind = ToggleKind::Feature(key.into());
            if !state.toggles.iter().any(|t| t.kind == kind) {
                state.toggles.push(Toggle { kind, enabled });
                changed = true;
            }
        }
        changed
    });
}

pub(super) async fn read_system(owner: Option<u32>, tx: &watch::Sender<Cache>) -> Result<()> {
    let (region, _, send_to, startup, _) = tokio::join!(
        tokio::task::spawn_blocking(super::super::region::summary),
        read_explorer(tx),
        read_send_to(tx),
        read_startup(tx),
        read_radio(owner, tx)
    );
    let region = region?;
    tx.send_modify(|c| c.more.settings.region = region);
    send_to?;
    startup
}

pub(super) async fn read(owner: Option<u32>, tx: &watch::Sender<Cache>) -> Result<()> {
    let revision = tx.borrow().more.settings.write_revision;
    let catalog = rpc(owner, "smartshare.featureSettings.getAll", json!({})).await?;
    let mut toggles: Vec<_> = catalog["features"]
        .as_array()
        .context("缺少功能目录")?
        .iter()
        .filter_map(|v| {
            let key = v["key"].as_str()?;
            if !FEATURES.iter().any(|(known, _)| *known == key) {
                return None;
            }
            Some(Toggle {
                kind: ToggleKind::Feature(key.into()),
                enabled: flag(&v["enabled"])?,
            })
        })
        .collect();
    for kind in [
        ToggleKind::Handoff,
        ToggleKind::Notification,
        ToggleKind::RemoteFiles,
        ToggleKind::PreferLan,
        ToggleKind::AutoCar,
        ToggleKind::Clipboard,
        ToggleKind::DesktopTaskbar,
        ToggleKind::HideTitle,
        ToggleKind::PadEdge,
    ] {
        if let Ok(enabled) = get_toggle(owner, &kind).await {
            toggles.push(Toggle { kind, enabled });
        }
    }
    let mut choices = Vec::new();
    for kind in [
        ChoiceKind::MirrorBar,
        ChoiceKind::ExtendBar,
        ChoiceKind::MirrorAudio,
        ChoiceKind::ExtendAudio,
        ChoiceKind::MirrorRatio,
        ChoiceKind::PadPosition,
    ] {
        if let Ok(value) = get_choice(owner, kind).await {
            choices.push(Choice { kind, value });
        }
    }
    tx.send_modify(|c| {
        let previous = &mut c.more.settings;
        // A late page read must not revert a newer write and readback.
        if previous.write_revision != revision && previous.loaded {
            return;
        }
        previous.toggles = toggles;
        previous.choices = choices;
        previous.loaded = true;
    });
    Ok(())
}
fn parse_radio(value: Result<Value>) -> Option<bool> {
    value.ok().and_then(|v| flag(&v["state"]))
}
pub(super) async fn read_radio(owner: Option<u32>, tx: &watch::Sender<Cache>) {
    let (wifi, bluetooth) = tokio::join!(
        rpc(owner, "smartshare.hwRadio.getState", json!({"type":1})),
        rpc(owner, "smartshare.hwRadio.getState", json!({"type":0})),
    );
    let wifi = parse_radio(wifi);
    let bluetooth = parse_radio(bluetooth);
    tx.send_modify(|c| {
        c.more.settings.radio = RadioStatus {
            wifi,
            bluetooth,
            note: if wifi.is_none() || bluetooth.is_none() {
                "无线状态读取失败，请重试".into()
            } else {
                String::new()
            },
        };
    });
}
pub(super) async fn repair_radio(owner: Option<u32>, tx: &watch::Sender<Cache>) -> Result<()> {
    let owner = require_owner(owner)?;
    read_radio(Some(owner), tx).await;
    let current = tx.borrow().more.settings.radio.clone();
    if current.wifi == Some(true) && current.bluetooth == Some(true) {
        note(tx, "蓝牙和 Wi-Fi 已开启");
        return Ok(());
    }
    let result = call_timeout(
        Devices,
        Some(owner),
        "smartshare.hwRadio.repair",
        json!({}),
        Duration::from_secs(10),
    )
    .await;
    read_radio(Some(owner), tx).await;
    match result {
        Ok(_) => {
            let radio = tx.borrow().more.settings.radio.clone();
            note(
                tx,
                if radio.wifi == Some(true) && radio.bluetooth == Some(true) {
                    "蓝牙和 Wi-Fi 已开启"
                } else {
                    "已请求开启无线模块，请稍后重新检查"
                },
            );
            Ok(())
        }
        Err(error) => {
            note(
                tx,
                format!(
                    "开启无线模块失败：{}",
                    error.to_string().chars().take(80).collect::<String>()
                ),
            );
            Err(error)
        }
    }
}
pub(super) async fn read_send_to(tx: &watch::Sender<Cache>) -> Result<()> {
    let result = tokio::task::spawn_blocking(super::super::shell::send_to).await?;
    tx.send_modify(|c| {
        let settings = &mut c.more.settings;
        match result {
            Ok(super::super::shell::SendTo::Installed) => {
                settings.send_to = Some(true);
                settings.send_to_blocked = false;
                settings.send_to_note.clear();
            }
            Ok(super::super::shell::SendTo::Absent) => {
                settings.send_to = Some(false);
                settings.send_to_blocked = false;
                settings.send_to_note.clear();
            }
            Ok(super::super::shell::SendTo::Other) => {
                settings.send_to = Some(false);
                settings.send_to_blocked = true;
                settings.send_to_note = "「发送到」中已有同名快捷方式指向其他程序，未修改".into();
            }
            Err(error) => {
                settings.send_to = None;
                settings.send_to_blocked = false;
                settings.send_to_note = format!(
                    "发送到菜单状态不可用：{}",
                    error.to_string().chars().take(80).collect::<String>()
                );
            }
        }
    });
    Ok(())
}
pub(super) async fn set_send_to(tx: &watch::Sender<Cache>, enabled: bool) -> Result<()> {
    let result =
        tokio::task::spawn_blocking(move || super::super::shell::set_send_to(enabled)).await?;
    read_send_to(tx).await?;
    result?;
    note(
        tx,
        if enabled {
            "已添加到「发送到」菜单"
        } else {
            "已从「发送到」菜单移除"
        },
    );
    Ok(())
}

pub(super) async fn read_startup(tx: &watch::Sender<Cache>) -> Result<()> {
    let result = tokio::task::spawn_blocking(super::super::shell::startup).await?;
    tx.send_modify(|c| {
        let settings = &mut c.more.settings;
        match result {
            Ok(super::super::shell::Startup::Enabled) => {
                settings.startup = Some(true);
                settings.startup_blocked = false;
                settings.startup_note.clear();
            }
            Ok(super::super::shell::Startup::Absent) => {
                settings.startup = Some(false);
                settings.startup_blocked = false;
                settings.startup_note.clear();
            }
            Ok(super::super::shell::Startup::Other) => {
                settings.startup = Some(false);
                settings.startup_blocked = true;
                settings.startup_note = "登录启动项已有同名值指向其他目标，未修改".into();
            }
            Err(error) => {
                settings.startup = None;
                settings.startup_blocked = false;
                settings.startup_note = format!(
                    "登录启动项状态不可用：{}",
                    error.to_string().chars().take(80).collect::<String>()
                );
            }
        }
    });
    Ok(())
}
pub(super) async fn set_startup(tx: &watch::Sender<Cache>, enabled: bool) -> Result<()> {
    let result =
        tokio::task::spawn_blocking(move || super::super::shell::set_startup(enabled)).await?;
    read_startup(tx).await?;
    result?;
    note(
        tx,
        if enabled {
            "已添加到登录启动项"
        } else {
            "已从登录启动项移除"
        },
    );
    Ok(())
}

pub(super) async fn set_power_save(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    enabled: bool,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    let data = rpc(
        owner,
        "smartshare.power.setBatteryPowerSaveMode",
        json!({"powerSaveMode":enabled}),
    )
    .await?;
    let actual = flag(&data["powerSaveMode"])
        .or_else(|| flag(&data["data"]["powerSaveMode"]))
        .unwrap_or(enabled);
    tx.send_modify(|c| {
        c.more.settings.power_flag(actual);
    });
    ensure!(actual == enabled, "互联省电模式未确认");
    note(
        tx,
        if enabled {
            "已请求开启互联省电模式"
        } else {
            "已请求关闭互联省电模式"
        },
    );
    Ok(())
}
pub(super) async fn open_display_settings(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
) -> Result<()> {
    let data = rpc(owner, "smartshare.system.openDisplaySettings", json!({})).await?;
    ensure!(
        flag(&data["opened"]) == Some(true),
        "未能打开 Windows 显示设置"
    );
    note(tx, "已请求打开 Windows 显示设置");
    Ok(())
}
pub(super) async fn reset_shortcuts(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    clipboard: bool,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    let method = if clipboard {
        "smartshare.desktop.resetClipboardShortcuts"
    } else {
        "smartshare.desktop.resetShortcuts"
    };
    rpc(owner, method, json!({})).await?;
    shortcuts::read(owner, tx, clipboard).await?;
    note(
        tx,
        if clipboard {
            "已请求恢复剪贴板默认快捷键，请核对当前快捷键"
        } else {
            "已请求恢复妙享桌面默认快捷键，请核对当前快捷键"
        },
    );
    Ok(())
}
pub(super) async fn set(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: Toggle,
    enabled: bool,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    ensure!(selected.enabled != enabled, "开关值无变化");
    if get_toggle(owner, &selected.kind).await? == enabled {
        store_toggle(
            tx,
            Toggle {
                kind: selected.kind,
                enabled,
            },
        );
        return Ok(());
    }
    if !enabled {
        let idle = {
            let c = tx.borrow();
            c.more.idle()
                && c.controls.idle_for_restore()
                && c.tools.incoming.is_empty()
                && !c.transfer_inflight
                && !c.transfer_uncertain
        };
        ensure!(idle, "请先结束正在进行的互联操作");
        let statuses = rpc(owner, "smartshare.midrop.task.status.get", json!({})).await?;
        ensure!(
            statuses["statuses"]
                .as_array()
                .is_some_and(|rows| rows.iter().all(transfer_finished)),
            "存在活动任务或状态未知"
        );
    }
    let telephone =
        matches!(&selected.kind,ToggleKind::Feature(key) if key=="telephoneCooperation");
    if telephone && !enabled && tx.borrow().more.continuity.phone_ready {
        rpc(owner, "smartshare.telephoneCooperation.uninit", json!({})).await?;
        tx.send_modify(|c| c.more.continuity.phone_ready = false);
    }
    let result = if let ToggleKind::Feature(key) = &selected.kind {
        rpc(
            owner,
            "smartshare.featureSettings.setFeature",
            json!({"feature":key,"enabled":enabled}),
        )
        .await
    } else {
        let (_, write, field, invert) = selected.kind.spec().unwrap();
        rpc(
            owner,
            &format!("smartshare.{write}"),
            json!({(field):enabled^invert}),
        )
        .await
    };
    let actual = get_toggle(owner, &selected.kind).await?;
    store_toggle(
        tx,
        Toggle {
            kind: selected.kind,
            enabled: actual,
        },
    );
    if telephone && actual {
        let ready = rpc(owner, "smartshare.telephoneCooperation.init", json!({}))
            .await
            .is_ok();
        tx.send_modify(|c| c.more.continuity.phone_ready = ready);
        ensure!(ready, "电话协同初始化未确认");
    }
    result?;
    ensure!(actual == enabled, "开关未生效");
    note(tx, "设置已更新");
    Ok(())
}
pub(super) async fn set_choice(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: Choice,
    value: u8,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    ensure!(
        (value as usize) < selected.kind.options().len()
            && get_choice(owner, selected.kind).await? == selected.value,
        "选项已变化，请刷新"
    );
    let (_, write, field, project, boolean) = selected.kind.spec();
    let mut args = project.map_or(json!({}), |n| json!({"projectStatus":n}));
    args[field] = if boolean {
        json!(value == 1)
    } else {
        json!(value)
    };
    rpc(owner, &format!("smartshare.{write}"), args).await?;
    let actual = get_choice(owner, selected.kind).await?;
    tx.send_modify(|c| {
        if let Some(row) = c
            .more
            .settings
            .choices
            .iter_mut()
            .find(|row| row.kind == selected.kind)
        {
            row.value = actual;
        }
    });
    ensure!(actual == value, "设置未生效");
    note(tx, "设置已更新");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radio_events_update_independent_states() {
        let mut state = SettingsState::default();
        assert!(state.radio_event(
            "smartshare.hwRadio.event.stateChange",
            &json!({"type":"1","state":0})
        ));
        assert_eq!(state.radio.wifi, Some(false));
        assert_eq!(state.radio.bluetooth, None);
        assert!(state.radio_event(
            "smartshare.hwRadio.event.stateChange",
            &json!({"type":"0","state":1})
        ));
        assert_eq!(state.radio.bluetooth, Some(true));
        assert!(state.radio_event(
            "smartshare.hwRadio.event.repairFailed",
            &json!({"type":"0"})
        ));
        assert_eq!(state.radio.wifi, None);
        assert!(state.radio.note.contains("蓝牙"));
        assert!(state.radio_event(
            "smartshare.midrop.event.hwRadioStateChanged",
            &json!({"on":true})
        ));
        assert_eq!(state.radio.wifi, Some(true));
        assert!(!state.radio_event(
            "smartshare.hwRadio.event.stateChange",
            &json!({"subscribed":true,"type":"1","state":0})
        ));
    }

    #[tokio::test]
    async fn shortcut_reset_does_not_claim_success_without_readback() {
        let (tx, _) = watch::channel(Cache::default());
        assert!(reset_shortcuts(Some(7), &tx, true).await.is_err());
        let cache = tx.borrow();
        assert_eq!(cache.more.settings.shortcuts.get(&10), Some(&None));
        assert!(!cache.more.settings.shortcuts.contains_key(&1));
        assert!(!cache.more.note.contains("已恢复"));
    }

    #[tokio::test]
    async fn power_save_requires_confirmation() {
        let (tx, _) = watch::channel(Cache::default());
        super::super::REPLIES.with_borrow_mut(|replies| {
            replies.insert(
                "smartshare.power.setBatteryPowerSaveMode".into(),
                json!({"powerSaveMode":true}),
            );
        });
        set_power_save(Some(7), &tx, true).await.unwrap();
        assert_eq!(tx.borrow().more.settings.power_save, Some(true));
        super::super::REPLIES.with_borrow_mut(|replies| {
            replies.insert(
                "smartshare.power.setBatteryPowerSaveMode".into(),
                json!({"powerSaveMode":false}),
            );
        });
        assert!(set_power_save(Some(7), &tx, true).await.is_err());
        super::super::REPLIES.with_borrow_mut(|replies| replies.clear());
    }
    #[tokio::test]
    async fn read_radio_sets_known_state() {
        let (tx, _) = watch::channel(Cache::default());
        super::super::REPLIES.with_borrow_mut(|replies| {
            replies.insert("smartshare.hwRadio.getState".into(), json!({"state":true}));
        });
        read_radio(Some(7), &tx).await;
        let radio = tx.borrow().more.settings.radio.clone();
        assert_eq!(radio.wifi, Some(true));
        assert_eq!(radio.bluetooth, Some(true));
        assert!(radio.note.is_empty());
        super::super::REPLIES.with_borrow_mut(|replies| replies.clear());
    }
    #[test]
    fn auto_car_event_updates_loaded_toggle() {
        let mut state = SettingsState::default();
        assert!(!state.auto_car(true));
        state.toggles.push(Toggle {
            kind: ToggleKind::AutoCar,
            enabled: false,
        });
        assert!(state.auto_car(true));
        assert!(state.toggles[0].enabled);
        assert!(!state.auto_car(true));
    }
    #[test]
    fn clipboard_feature_toggle_is_not_duplicated() {
        assert!(!FEATURES.iter().any(|(key, _)| *key == "clipboardSync"));
        assert!(
            !FEATURES
                .iter()
                .any(|(key, _)| *key == "remoteFileManagement")
        );
        assert!(FEATURES.iter().all(|(_, title)| *title != "剪贴板同步"));
        let mut state = SettingsState {
            toggles: vec![Toggle {
                kind: ToggleKind::Clipboard,
                enabled: true,
            }],
            ..Default::default()
        };
        assert!(state.clipboard_switch(false));
        assert!(!state.clipboard_switch(false));
        assert!(!state.toggles[0].enabled);
    }
}

async fn read_explorer(tx: &watch::Sender<Cache>) {
    let status = tokio::task::spawn_blocking(super::super::shell::explorer)
        .await
        .ok()
        .and_then(Result::ok);
    tx.send_modify(|c| c.more.settings.explorer = status);
}
pub(super) async fn set_explorer(tx: &watch::Sender<Cache>, enabled: bool) -> Result<()> {
    let result =
        tokio::task::spawn_blocking(move || super::super::shell::set_explorer(enabled)).await?;
    read_explorer(tx).await;
    result?;
    note(
        tx,
        if enabled {
            "已添加右键发送菜单"
        } else {
            "已移除右键发送菜单"
        },
    );
    Ok(())
}
