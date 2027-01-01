use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Touch,
    File,
    Trust,
    Power,
    Hotspot,
    Edge,
    Clipboard,
    AutoCar,
    ClipboardMsg,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    Accept,
    Reject,
    Auto,
    Open,
    Disable,
}
impl NoticeAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Accept => "确认",
            Self::Reject => "取消",
            Self::Auto => "以后自动连接",
            Self::Open => "打开",
            Self::Disable => "不再提示",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestNotice {
    pub kind: NoticeKind,
    pub revision: u64,
    device: String,
    code: i64,
    pub title: String,
    pub detail: String,
    pub busy: bool,
    received: Instant,
}
impl RequestNotice {
    pub fn options(&self) -> Vec<NoticeAction> {
        if self.busy {
            return vec![];
        }
        match self.kind {
            NoticeKind::Clipboard => vec![NoticeAction::Reject],
            NoticeKind::ClipboardMsg => match self.code {
                0 => vec![NoticeAction::Disable],
                1 => vec![NoticeAction::Open],
                _ => vec![],
            },
            NoticeKind::Hotspot => vec![
                NoticeAction::Accept,
                NoticeAction::Reject,
                NoticeAction::Auto,
            ],
            _ => vec![NoticeAction::Accept, NoticeAction::Reject],
        }
    }
}
#[derive(Clone, Debug)]
pub struct Notice {
    pub revision: u64,
    pub title: String,
    pub detail: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallAction {
    Answer,
    Reject,
    Hangup,
    Mute,
}
impl CallAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Answer => "接听",
            Self::Reject => "拒接",
            Self::Hangup => "挂断",
            Self::Mute => "切换静音",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    device: String,
    address: String,
    pub name: String,
    pub answered: bool,
    pub muted: bool,
    pub duration: String,
    pub revision: u64,
    busy: Option<Instant>,
}
impl Call {
    pub fn options(&self) -> Vec<CallAction> {
        if self.busy.is_some() {
            return vec![];
        }
        if self.answered {
            vec![CallAction::Mute, CallAction::Hangup]
        } else {
            vec![CallAction::Answer, CallAction::Reject]
        }
    }
}
#[derive(Clone, Default)]
pub struct ContinuityState {
    pub clipboard_open_request: Option<Instant>,
    pub requests: Vec<RequestNotice>,
    pub notices: Vec<Notice>,
    pub calls: Vec<Call>,
    pub phone_ready: bool,
    pub drag: Option<(u64, u64, u64)>,
    pub clipboard_progress: Option<(u64, u64)>,
    revision: u64,
    drag_cancelling: bool,
    edge_selected: Option<String>,
    edge_start: Option<String>,
    edge_result: Option<bool>,
    netcollab_set_time: bool,
    expired_files: Vec<(String, i64)>,
    uncertain: bool,
}
impl ContinuityState {
    pub fn idle(&self) -> bool {
        self.requests.is_empty()
            && self.calls.is_empty()
            && self.drag.is_none()
            && self.edge_selected.is_none()
            && !self.uncertain
    }
    fn next(&mut self) -> u64 {
        self.revision += 1;
        self.revision
    }
    fn notice(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        let title = title.into();
        let detail = detail.into();
        self.notices
            .retain(|n| n.title != title || n.detail != detail);
        let revision = self.next();
        self.notices.insert(
            0,
            Notice {
                revision,
                title,
                detail,
            },
        );
        self.notices.truncate(20);
    }
    fn request(
        &mut self,
        kind: NoticeKind,
        device: String,
        code: i64,
        title: String,
        detail: String,
    ) {
        if self.requests.iter().any(|request| {
            request.kind == kind
                && request.device == device
                && request.code == code
                && request.detail == detail
        }) {
            return;
        }
        self.requests.retain(|request| {
            request.kind != kind || kind == NoticeKind::Edge && request.device != device
        });
        let revision = self.next();
        self.requests.insert(
            0,
            RequestNotice {
                kind,
                device,
                code,
                title,
                detail,
                revision,
                busy: false,
                received: Instant::now(),
            },
        );
        self.requests.truncate(20);
    }
    fn clear_kind(&mut self, kind: NoticeKind) {
        self.requests.retain(|r| r.kind != kind);
    }
    fn call_event(&mut self, action: &str, v: &Value) -> bool {
        let Some(device) = id(v) else { return false };
        match action {
            "phoneToastShow" => {
                let revision = self.next();
                let address = string(&v["address"]).unwrap_or_default();
                let answered = flag(&v["isAnswered"]).unwrap_or(false);
                let name = label(v, &["contactName", "address", "deviceName"], "手机来电");
                self.calls.retain(|c| c.device != device);
                self.calls.push(Call {
                    device,
                    address,
                    name,
                    answered,
                    muted: false,
                    duration: String::new(),
                    revision,
                    busy: None,
                });
            }
            "phoneToastClose" => {
                self.calls.retain(|c| c.device != device);
            }
            "teleActive" => {
                let rev = self.next();
                if let Some(call) = self.calls.iter_mut().find(|c| c.device == device) {
                    call.answered = true;
                    call.busy = None;
                    call.revision = rev;
                } else {
                    return false;
                }
            }
            "contactNameUpdate" => {
                if let Some(call) = self.calls.iter_mut().find(|c| {
                    c.device == device
                        && string(&v["address"]).is_none_or(|address| address == c.address)
                }) {
                    call.name = label(v, &["contactName", "address"], "手机来电");
                } else {
                    return false;
                }
            }
            "teleTimeUpdate" => {
                if let Some(call) = self
                    .calls
                    .iter_mut()
                    .find(|c| c.device == device && c.answered)
                {
                    let duration = v["duration"].as_u64().unwrap_or(0);
                    let minutes = v["minutes"].as_u64().unwrap_or(duration / 60);
                    let seconds = v["seconds"].as_u64().unwrap_or(duration % 60).min(59);
                    call.duration = format!("{minutes:02}:{seconds:02}");
                } else {
                    return false;
                }
            }
            "teleToast" => {
                let code = string(&v["exceptionId"]).or_else(|| string(&v["type"]));
                let detail = match code.as_deref() {
                    Some("1") => "已在其他设备接听",
                    Some("2") => "麦克风不可用",
                    Some("3") => "扬声器不可用",
                    Some("4") => "网络已断开",
                    Some("5") => "正在通话中",
                    _ => "手机通话状态发生变化，请检查设备",
                };
                self.notice("电话协同", detail)
            }
            _ => return false,
        }
        true
    }
    pub(super) fn event(&mut self, method: &str, v: &Value) -> bool {
        if let Some(action) = method.strip_prefix("smartshare.telephoneCooperation.event.") {
            return self.call_event(action, v);
        }
        match method {
            "smartshare.handoff.event.preemtFailed" => {
                self.notice("应用接力", "设备正忙，请稍后重试")
            }
            "smartshare.audioShare.event.showAudioMsg" => self.notice(
                "音乐接力",
                format!(
                    "正在播放来自 {} 的音乐",
                    label(v, &["deviceName", "name"], "手机")
                ),
            ),
            "smartshare.audioShare.event.closeAudioMsg" => {
                self.notices.retain(|n| n.title != "音乐接力")
            }
            "smartshare.nfcShare.event.arrived" => {
                let Some(device) = id(v) else { return false };
                let count = string(&v["count"])
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                if count < 1 {
                    return false;
                }
                self.request(
                    NoticeKind::Touch,
                    device,
                    count,
                    "碰一碰接收".into(),
                    format!("{} 发来 {count} 个文件", label(v, &["deviceName"], "手机")),
                );
            }
            "smartshare.nfcShare.event.failed" | "smartshare.nfcShare.event.succeeded" => {
                if id(v).is_none_or(|device| {
                    self.requests
                        .iter()
                        .any(|r| r.kind == NoticeKind::Touch && r.device == device)
                }) {
                    self.clear_kind(NoticeKind::Touch);
                }
                self.notice(
                    "碰一碰",
                    if method.ends_with("succeeded") {
                        "文件接收成功"
                    } else {
                        "传输失败"
                    },
                );
            }
            "smartshare.distributedFile.event.distFile.showToast" => {
                let code = string(&v["id"]).and_then(|n| n.parse().ok()).unwrap_or(-1);
                if code < 0 {
                    return false;
                }
                let title = label(v, &["title"], "跨设备文件");
                let detail = label(v, &["content"], "请核对文件访问请求");
                self.request(
                    NoticeKind::File,
                    id(v).unwrap_or_default(),
                    code,
                    title,
                    detail,
                );
            }
            "smartshare.distributedFile.event.distFile.showP2PConflictToast" => {
                self.notice("跨设备文件", "设备正忙，请先结束其他互联操作")
            }
            "smartshare.distributedFile.event.miTrust.showPermissionAuthenticationToast" => {
                let code = string(&v["type"])
                    .and_then(|n| n.parse::<i64>().ok())
                    .unwrap_or(-1);
                if !matches!(code, 0..=10 | 12) {
                    return false;
                }
                let name = label(v, &["deviceName"], "手机");
                let detail = match code {
                    0 | 7 => format!("请在 {name} 上授权访问文件"),
                    1 => format!("{name} 拒绝了文件访问"),
                    2 => "授权已超时，请重新尝试".into(),
                    6 => format!("请使用 Windows 身份认证信任 {name}"),
                    8 | 9 | 10 => format!("请在 {name} 上完成锁屏密码认证"),
                    12 => "请在手机上授权 AI 搜索服务".into(),
                    _ => "请检查设备身份与互联权限".into(),
                };
                if code == 6 {
                    self.request(
                        NoticeKind::Trust,
                        name,
                        code,
                        "跨设备身份认证".into(),
                        detail,
                    );
                } else {
                    self.notice("跨设备文件认证", detail);
                }
            }
            "smartshare.distributedFile.event.miTrust.closePermissionAuthenticationToast" => {
                self.clear_kind(NoticeKind::Trust)
            }
            "smartshare.lowPowerNotification.event.arrived"
            | "smartshare.lowPowerNotification.event.powerSavingModeActivated" => {
                let enable = method.ends_with("arrived");
                let name = label(v, &["deviceName"], "手机");
                let level = string(&v["level"])
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0)
                    .max(0);
                let minutes = string(&v["time"])
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0)
                    .max(0);
                let remaining = if minutes < 60 {
                    format!("{minutes} 分钟")
                } else {
                    format!("{} 小时 {} 分钟", minutes / 60, minutes % 60)
                };
                let detail = if enable {
                    if level > 0 {
                        format!(
                            "“{name}”电量低于 {level}%，建议开启省电模式，开启后可继续使用 {remaining}。"
                        )
                    } else {
                        format!(
                            "“{name}”电量较低，建议开启省电模式，开启后可继续使用 {remaining}。"
                        )
                    }
                } else {
                    format!("“{name}”已开启省电模式，充电至 50% 或充满时自动退出。")
                };
                self.request(
                    NoticeKind::Power,
                    id(v).unwrap_or_default(),
                    i64::from(enable),
                    if enable {
                        "手机电量低"
                    } else {
                        "手机已开启省电模式"
                    }
                    .into(),
                    detail,
                );
            }
            "smartshare.lowPowerNotification.event.lyraChannelDisconnected" => {
                self.clear_kind(NoticeKind::Power)
            }
            "smartshare.netcollab.event.initiateConnect" => {
                let Some(device) = field(v, &["devId", "deviceId"]) else {
                    return false;
                };
                let token = string(&v["requestId"])
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                self.request(
                    NoticeKind::Hotspot,
                    device,
                    token,
                    "自动热点连接请求".into(),
                    "附近暂无可用网络，连接该设备热点可能产生移动数据费用。".into(),
                );
            }
            "smartshare.netcollab.event.terminateConnect" => {
                if flag(&v["setTime"]) == Some(true) {
                    self.netcollab_set_time = true;
                }
                self.clear_kind(NoticeKind::Hotspot);
            }
            "smartshare.netcollab.event.status" => {
                if matches!(string(&v["status"]).as_deref(), Some("5" | "6" | "8"))
                    && let Some(device) = field(v, &["devId", "deviceId"])
                {
                    self.requests.retain(|r| {
                        r.kind != NoticeKind::Hotspot || !r.device.eq_ignore_ascii_case(&device)
                    });
                }
            }
            "smartshare.netcollab.event.toast" | "smartshare.netcollab.event.toastWithData" => {
                match string(&v["toast"]).as_deref() {
                    Some("0" | "4") => self.notice("网络协同", "连接失败"),
                    Some("1") => self.notice(
                        "网络协同",
                        "建议切换到热点模式，开启后电脑将使用当前连接设备的热点上网",
                    ),
                    Some("2") => {
                        let device = field(v, &["devId", "deviceId"]).unwrap_or_default();
                        let token = string(&v["requestId"])
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        self.request(
                            NoticeKind::AutoCar,
                            device,
                            token,
                            "下次自动连接".into(),
                            "上车后，若本机无网络且汽车热点已开启，自动连接同账号汽车热点。".into(),
                        );
                    }
                    Some("3") => self.notice("网络协同", "设备正忙"),
                    Some("5") => {
                        let detail = string(&v["data"])
                            .map(|name| format!("已连接热点：{name}"))
                            .unwrap_or_else(|| "热点已连接".into());
                        self.notice("网络协同", detail);
                    }
                    _ => return false,
                }
            }
            "smartshare.netcollab.event.deviceUpdate" => {
                let updated = v.get("device").filter(|d| d.is_object()).unwrap_or(v);
                if let Some(device) = field(updated, &["devId", "deviceId"]) {
                    let offline = updated.get("devOnline").is_some_and(|value| {
                        value == false
                            || value.as_i64() == Some(0)
                            || value.as_str().is_some_and(|text| {
                                text == "0" || text.eq_ignore_ascii_case("false")
                            })
                    });
                    if offline {
                        self.requests.retain(|r| {
                            r.kind != NoticeKind::Hotspot || !r.device.eq_ignore_ascii_case(&device)
                        });
                    }
                }
            }
            "smartshare.netcollab.event.deviceRemove" => {
                if let Some(id) = id(v) {
                    self.requests
                        .retain(|r| r.kind != NoticeKind::Hotspot || r.device != id);
                }
            }
            "smartshare.padshare.event.dragdrop.showProgressPage" => {
                let revision = self.next();
                self.drag = Some((revision, 0, 0));
                self.drag_cancelling = false;
            }
            "smartshare.padshare.event.dragdrop.updateProgress" => {
                let Some((revision, _, _)) = self.drag else {
                    return false;
                };
                let Some(total) = v["totalLen"].as_u64().filter(|n| *n > 0) else {
                    return false;
                };
                let Some(sent) = v["transferredLen"].as_u64() else {
                    return false;
                };
                self.drag = Some((revision, sent.min(total), total));
            }
            "smartshare.padshare.event.dragdrop.closeProgressPage" => {
                self.drag = None;
                self.drag_cancelling = false;
            }
            "smartshare.padshare.event.mouseTrigger.promptWindowShow" => {
                self.notice("屏幕边缘快捷连接", "移到指定边缘后可选择附近的平板")
            }
            "smartshare.padshare.event.mouseTrigger.triggerWindowShow" => {
                self.clear_kind(NoticeKind::Edge);
                self.edge_selected = None;
                if let Some(devices) = v["devices"].as_array() {
                    for device in devices.iter().take(12) {
                        if let Some(id) = id(device) {
                            self.request(
                                NoticeKind::Edge,
                                id,
                                0,
                                "屏幕边缘键鼠共享".into(),
                                format!("连接 {}", label(device, &["name", "deviceName"], "平板")),
                            );
                        }
                    }
                }
            }
            "smartshare.padshare.event.mouseTrigger.deviceAdd" => {
                let device = v.get("device").unwrap_or(v);
                if let Some(id) = id(device) {
                    self.request(
                        NoticeKind::Edge,
                        id,
                        0,
                        "屏幕边缘键鼠共享".into(),
                        format!("连接 {}", label(device, &["name", "deviceName"], "平板")),
                    );
                }
            }
            "smartshare.padshare.event.mouseTrigger.deviceLost" => {
                let device = v.get("device").unwrap_or(v);
                if let Some(id) = id(device) {
                    self.requests
                        .retain(|r| r.kind != NoticeKind::Edge || r.device != id);
                }
            }
            "smartshare.padshare.event.mouseTrigger.triggerWindowClose" => {
                self.clear_kind(NoticeKind::Edge);
                self.edge_selected = None;
            }
            "smartshare.padshare.event.mouseTrigger.confirmResult" => {
                let target = id(v);
                if let Some(selected) = &self.edge_selected {
                    if target.as_ref() != Some(selected) {
                        return false;
                    }
                    if flag(&v["canStart"]) == Some(true) {
                        self.edge_start = target;
                    } else {
                        self.edge_selected = None;
                        self.notice("键鼠共享", "设备暂时无法连接");
                    }
                }
            }
            "smartshare.padshare.event.mouseTrigger.connectResult" => {
                self.edge_result = flag(&v["success"]);
                self.edge_selected = None;
                self.clear_kind(NoticeKind::Edge);
            }
            "smartshare.relayBox.event.showClipBoardMsg"
            | "smartshare.relayBox.event.showSmartClipBoardMsg" => {
                let content: String = string(&v["message"])
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect();
                if content.is_empty() {
                    return false;
                }
                let browsing = method == "smartshare.relayBox.event.showSmartClipBoardMsg";
                let pad = flag(&v["isPad"]) == Some(true);
                let web = content.starts_with("https://") || content.starts_with("http://");
                let code = if !browsing {
                    0
                } else if web {
                    1
                } else {
                    2
                };
                self.request(
                    NoticeKind::ClipboardMsg,
                    if browsing && web {
                        content.clone()
                    } else {
                        String::new()
                    },
                    code,
                    if browsing {
                        if pad {
                            "平板正在浏览"
                        } else {
                            "手机正在浏览"
                        }
                    } else {
                        "已复制到剪贴板"
                    }
                    .into(),
                    content,
                );
            }
            "smartshare.relayBox.event.closeAllMsg" => {
                self.clear_kind(NoticeKind::ClipboardMsg);
            }
            "smartshare.relayBox.event.clipboardSync.showClipboardWindow" => {
                self.clipboard_open_request = Some(Instant::now());
            }
            "smartshare.relayBox.event.clipboardSync.popUpDialog" => {
                let code = string(&v["type"])
                    .and_then(|n| n.parse::<i64>().ok())
                    .unwrap_or(-1);
                if code == 2 {
                    self.clear_kind(NoticeKind::Clipboard);
                    self.clipboard_progress = None;
                    self.notice("跨设备剪贴板", "同步发生冲突，请重新复制");
                } else if matches!(code, 0 | 1 | 3) {
                    self.request(
                        NoticeKind::Clipboard,
                        id(v).unwrap_or_default(),
                        code,
                        "正在接收剪贴板内容".into(),
                        format!("来自 {}", label(v, &["deviceName"], "设备")),
                    );
                }
            }
            "smartshare.relayBox.event.clipboardSync.transferProgress" => {
                let Some(total) = v["totalLength"].as_u64().filter(|n| *n > 0) else {
                    return false;
                };
                let Some(current) = v["transferredLength"].as_u64() else {
                    return false;
                };
                self.clipboard_progress = Some((current.min(total), total));
            }
            "smartshare.relayBox.event.clipboardSync.closeDialog" => {
                self.clear_kind(NoticeKind::Clipboard);
                self.clipboard_progress = None;
            }
            "smartshare.hwRadio.event.stateChange" | "smartshare.hwRadio.event.repairFailed" => {
                self.notice("互联无线状态", "无线网卡或蓝牙状态已发生变化")
            }
            "smartshare.power.event.powerSaveModeChanged" => {
                self.notice("互联省电模式", "省电模式状态已变化")
            }
            "smartshare.desktop.event.showRemoteSwitchOffWindow"
            | "smartshare.desktop.event.showPhoneSettingClosedTip" => self.notice(
                "手机未开启妙享桌面",
                "请前往手机的设置 > 设备互联，打开妙享桌面开关",
            ),
            "smartshare.desktop.event.phoneAppUninstalled" => self.notice("妙享桌面", "应用已卸载"),
            "smartshare.desktop.event.maxScreenWarning" => self.notice(
                "妙享桌面",
                "窗口数量超过限制，请先关闭开启的窗口后再尝试打开新的应用",
            ),
            "smartshare.desktop.event.unSupportScreenShare" => {
                self.notice("妙享桌面", "当前设备不支持")
            }
            "smartshare.desktop.event.showAPUsedWindow" => {
                self.notice("妙享桌面", "设备热点已开启，请关闭热点重试")
            }
            "smartshare.desktop.event.showRunPinAppTips" => match string(&v["type"]).as_deref() {
                Some("0") => self.notice(
                    "当前手机无法连接",
                    "请保持手机和电脑的 Wi-Fi、蓝牙打开并登录同一小米账号",
                ),
                Some("1") => self.notice("妙享桌面", "设备正忙，请稍后再试"),
                Some("2") => self.notice(
                    "非同账号手机不支持添加到桌面",
                    "请确保手机和电脑登录同一小米账号",
                ),
                Some("3") => self.notice("妙享桌面", "当前应用已添加"),
                _ => return false,
            },
            "smartshare.desktop.event.screenShareConflict" => {
                self.notice("妙享桌面", "设备正忙，请稍后再试")
            }
            "smartshare.desktop.event.screenSharePermission" => {
                let name = label(v, &["deviceName"], "手机");
                self.notice(
                    "请前往互联设备开启权限",
                    format!("请前往“{name}”的设置 > 隐私与安全 > 互联权限，授权屏幕权限后使用"),
                );
            }
            _ => return false,
        }
        true
    }
    pub(super) fn expire(&mut self) -> bool {
        let before = self.requests.len();
        let mut expired_files = Vec::new();
        self.requests.retain(|r| {
            let limit = match r.kind {
                NoticeKind::Trust => 60,
                NoticeKind::Clipboard => 300,
                NoticeKind::ClipboardMsg => 10,
                NoticeKind::File if r.code == 1 => 30,
                NoticeKind::File => 5,
                _ => 30,
            };
            let keep = r.received.elapsed() < Duration::from_secs(limit);
            if !keep && r.kind == NoticeKind::File {
                expired_files.push((r.device.clone(), r.code));
            }
            keep
        });
        if !expired_files.is_empty() {
            self.expired_files.extend(expired_files);
        }
        let mut changed = before != self.requests.len();
        for call in &mut self.calls {
            if call
                .busy
                .is_some_and(|at| at.elapsed() > Duration::from_secs(15))
            {
                call.busy = None;
                changed = true;
            }
        }
        changed
    }
}

pub(super) async fn respond(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: RequestNotice,
    action: NoticeAction,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    ensure!(selected.options().contains(&action), "响应操作已变化");
    let mut hotspot_phone = None;
    if selected.kind == NoticeKind::Hotspot && action != NoticeAction::Reject {
        let data = rpc(owner, LIST, json!({})).await?;
        ensure!(
            flag(&data["devicesAreCached"]) == Some(false),
            "设备列表尚未同步，暂时无法核对热点设备"
        );
        let Some(device) = data["devices"].as_array().and_then(|rows| {
            rows.iter().find(|d| {
                aliases(d)
                    .iter()
                    .any(|id| id.eq_ignore_ascii_case(&selected.device))
                    && matches!(string(&d["deviceType"]).as_deref(), Some("1" | "3"))
            })
        }) else {
            bail!("无法核对热点设备");
        };
        hotspot_phone = Some(matches!(
            string(&device["deviceType"]).as_deref(),
            Some("1")
        ));
        ensure!(
            action != NoticeAction::Auto || hotspot_phone == Some(true),
            "仅手机热点支持自动连接"
        );
    }
    let mut armed = false;
    tx.send_if_modified(|c| {
        let state = &mut c.more.continuity;
        let Some(request) = state
            .requests
            .iter_mut()
            .find(|r| r.revision == selected.revision && !r.busy)
        else {
            return false;
        };
        request.busy = true;
        armed = true;
        true
    });
    ensure!(armed, "请求已撤回或处理");
    let accept = action != NoticeAction::Reject;
    let (method, args) = match selected.kind {
        NoticeKind::Touch => (
            if accept {
                "smartshare.nfcShare.receiveTouchFiles"
            } else {
                "smartshare.nfcShare.rejectTouchFiles"
            },
            json!({}),
        ),
        NoticeKind::File => (
            "smartshare.distributedFile.distFile.toastResponse",
            json!({"id":selected.code,"event":if accept{1}else{2},"deviceId":selected.device}),
        ),
        NoticeKind::Trust => (
            if accept {
                "smartshare.distributedFile.miTrust.startAccessAuthentication"
            } else {
                "smartshare.distributedFile.miTrust.cancelAuthentication"
            },
            json!({}),
        ),
        NoticeKind::Power => {
            if accept {
                (
                    "smartshare.lowPowerNotification.powerSavingMode",
                    json!({"activate":selected.code==1}),
                )
            } else {
                (
                    "smartshare.lowPowerNotification.disconnectChannel",
                    json!({}),
                )
            }
        }
        NoticeKind::Hotspot => {
            let mut args = json!({"devId":selected.device});
            if selected.code > 0 {
                args["requestId"] = json!(selected.code);
            }
            if accept {
                args["mode"] = json!(2);
                args["phoneAutoConn"] = json!(if hotspot_phone == Some(false) {
                    0
                } else if action == NoticeAction::Auto {
                    1
                } else {
                    2
                });
                ("smartshare.netcollab.connectWithMode", args)
            } else {
                ("smartshare.netcollab.setLastNetCollabTime", args)
            }
        }
        NoticeKind::AutoCar => {
            if action == NoticeAction::Reject {
                tx.send_modify(|c| {
                    c.more
                        .continuity
                        .requests
                        .retain(|r| r.revision != selected.revision);
                });
                return Ok(());
            }
            (
                "smartshare.netcollab.setAutoConnectCar",
                json!({"autoConnected":true}),
            )
        }
        NoticeKind::Edge => {
            if accept {
                (
                    "smartshare.padshare.mouseTrigger.confirmShare",
                    json!({"deviceId":selected.device}),
                )
            } else {
                (
                    "smartshare.padshare.mouseTrigger.triggerWindowStatus",
                    json!({"show":false}),
                )
            }
        }
        NoticeKind::Clipboard => ("smartshare.relayBox.clipboardSync.cancelPaste", json!({})),
        NoticeKind::ClipboardMsg => {
            if action == NoticeAction::Open {
                (
                    "smartshare.relayBox.openSmartClipBoard",
                    json!({"url":selected.device}),
                )
            } else {
                ("smartshare.relayBox.disableClipBoardMsg", json!({}))
            }
        }
    };
    if selected.kind == NoticeKind::Edge && accept {
        tx.send_modify(|c| c.more.continuity.edge_selected = Some(selected.device.clone()));
    }
    let result = rpc(owner, method, args).await;
    tx.send_if_modified(|c| {
        let state = &mut c.more.continuity;
        if result.is_ok() {
            if selected.kind == NoticeKind::Edge {
                state.clear_kind(NoticeKind::Edge);
            } else {
                state.requests.retain(|r| r.revision != selected.revision);
                if selected.kind == NoticeKind::Clipboard {
                    state.clipboard_progress = None;
                }
            }
        } else {
            state.uncertain = true;
            if let Some(request) = state
                .requests
                .iter_mut()
                .find(|r| r.revision == selected.revision)
            {
                request.busy = false;
            }
            if selected.kind == NoticeKind::Edge {
                state.edge_selected = None;
            }
        }
        true
    });
    result?;
    Ok(())
}

pub(super) async fn call(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: Call,
    action: CallAction,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    let mut armed = false;
    tx.send_if_modified(|c| {
        if !c.more.continuity.phone_ready {
            return false;
        }
        let Some(call) = c.more.continuity.calls.iter_mut().find(|call| {
            call.device == selected.device
                && call.revision == selected.revision
                && call.options().contains(&action)
        }) else {
            return false;
        };
        call.busy = Some(Instant::now());
        armed = true;
        true
    });
    ensure!(armed, "来电状态已变化或电话协同未初始化");
    let method = match action {
        CallAction::Answer => "answer",
        CallAction::Reject => "reject",
        CallAction::Hangup => "hangup",
        CallAction::Mute => "silence",
    };
    let args = if action == CallAction::Mute {
        json!({"deviceId":selected.device,"silence":!selected.muted})
    } else {
        json!({"deviceId":selected.device})
    };
    let result = rpc(
        owner,
        &format!("smartshare.telephoneCooperation.{method}"),
        args,
    )
    .await;
    tx.send_if_modified(|c| {
        let Some(call) = c
            .more
            .continuity
            .calls
            .iter_mut()
            .find(|call| call.revision == selected.revision && call.device == selected.device)
        else {
            return false;
        };
        if action == CallAction::Mute || result.is_err() {
            call.busy = None;
        }
        if action == CallAction::Mute && result.is_ok() {
            call.muted = !selected.muted;
        }
        true
    });
    result?;
    Ok(())
}
pub(super) async fn cancel_drag(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    revision: u64,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    ensure!(
        tx.borrow()
            .more
            .continuity
            .drag
            .is_some_and(|(id, _, _)| id == revision)
            && !tx.borrow().more.continuity.drag_cancelling,
        "拖拽任务已变化"
    );
    let outcome: Result<()> = async {
        let mut active = Vec::new();
        for version in ["V10", "V20"] {
            let current = rpc(
                owner,
                &format!("smartshare.padshare.dragdrop.isUsing{version}"),
                json!({}),
            )
            .await?;
            if flag(&current["using"]).context("拖拽协议状态未知")? {
                active.push(version);
            }
        }
        ensure!(
            !active.is_empty()
                && tx
                    .borrow()
                    .more
                    .continuity
                    .drag
                    .is_some_and(|(id, _, _)| id == revision),
            "暂无进行中的拖拽传输"
        );
        tx.send_modify(|c| c.more.continuity.drag_cancelling = true);
        for version in active {
            rpc(
                owner,
                &format!("smartshare.padshare.dragdrop.cancel{version}"),
                json!({}),
            )
            .await?;
        }
        Ok(())
    }
    .await;
    if outcome.is_err() {
        tx.send_modify(|c| c.more.continuity.drag_cancelling = false);
    }
    outcome
}
pub(super) async fn restore_pending(owner: Option<u32>, tx: &watch::Sender<Cache>) {
    if owner.is_none() {
        return;
    }
    let Ok(data) = rpc(owner, "smartshare.netcollab.getPendingConnect", json!({})).await else {
        return;
    };
    if flag(&data["pending"]) != Some(true) {
        return;
    }
    let Some(device) = field(&data, &["devId", "deviceId"]) else {
        return;
    };
    let token = string(&data["requestId"])
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    tx.send_if_modified(|c| {
        c.more.continuity.event(
            "smartshare.netcollab.event.initiateConnect",
            &json!({"devId":device,"requestId":token}),
        )
    });
}
pub(super) async fn tick(owner: Option<u32>, tx: &watch::Sender<Cache>) {
    let mut start = None;
    let mut result = None;
    let mut expired = Vec::new();
    let mut set_time = false;
    tx.send_if_modified(|c| {
        let state = &mut c.more.continuity;
        start = state.edge_start.take();
        result = state.edge_result.take();
        expired = std::mem::take(&mut state.expired_files);
        set_time = std::mem::take(&mut state.netcollab_set_time);
        false
    });
    if set_time {
        let _ = rpc(
            owner,
            "smartshare.netcollab.setLastNetCollabTime",
            json!({}),
        )
        .await;
    }
    for (device, code) in expired {
        let _ = rpc(
            owner,
            "smartshare.distributedFile.distFile.toastResponse",
            json!({"id":code,"event":3,"deviceId":device}),
        )
        .await;
    }
    if let Some(id) = start {
        if rpc(
            owner,
            "smartshare.padshare.share.start",
            json!({"deviceId":id,"canPreemptOther":false}),
        )
        .await
        .is_err()
        {
            tx.send_modify(|c| {
                c.more.continuity.edge_selected = None;
                c.more.continuity.notice("键鼠共享", "连接请求未确认");
            });
        }
    }
    if let Some(success) = result {
        let _ = rpc(
            owner,
            "smartshare.padshare.mouseTrigger.padShareStatus",
            json!({"on":success}),
        )
        .await;
        let _ = rpc(
            owner,
            "smartshare.padshare.mouseTrigger.triggerWindowStatus",
            json!({"show":false}),
        )
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn touch_and_phone_are_scoped_to_current_request() -> Result<()> {
        let (tx, _) = watch::channel(Cache::default());
        tx.send_modify(|c| {
            c.more.continuity.phone_ready = true;
            c.more.continuity.event(
                "smartshare.nfcShare.event.arrived",
                &json!({"deviceId":"A","count":2}),
            );
        });
        let stale = tx.borrow().more.continuity.requests[0].clone();
        tx.send_modify(|c| {
            c.more.continuity.event(
                "smartshare.nfcShare.event.arrived",
                &json!({"deviceId":"B","count":1}),
            );
        });
        assert!(
            respond(Some(7), &tx, stale, NoticeAction::Accept)
                .await
                .is_err()
        );
        let current = tx.borrow().more.continuity.requests[0].clone();
        respond(Some(7), &tx, current, NoticeAction::Reject).await?;
        tx.send_modify(|c| {
            c.more.continuity.event(
                "smartshare.telephoneCooperation.event.phoneToastShow",
                &json!({"deviceId":"A","address":"test","isAnswered":false}),
            );
        });
        let call_state = tx.borrow().more.continuity.calls[0].clone();
        call(Some(7), &tx, call_state.clone(), CallAction::Answer).await?;
        assert!(
            call(Some(7), &tx, call_state, CallAction::Answer)
                .await
                .is_err()
        );
        tx.send_modify(|c| {
            c.more.continuity.event(
                "smartshare.telephoneCooperation.event.teleActive",
                &json!({"deviceId":"A"}),
            );
        });
        let call_state = tx.borrow().more.continuity.calls[0].clone();
        call(Some(7), &tx, call_state, CallAction::Mute).await?;
        assert!(tx.borrow().more.continuity.calls[0].muted);
        assert!(!tx.borrow().more.continuity.idle());
        tx.send_modify(|c| {
            c.more.continuity.event(
                "smartshare.telephoneCooperation.event.phoneToastClose",
                &json!({"deviceId":"A"}),
            );
        });
        assert!(tx.borrow().more.continuity.idle());
        Ok(())
    }
    #[tokio::test]
    async fn hotspot_phone_flag_and_rejection_are_checked() -> Result<()> {
        let (tx, _) = watch::channel(Cache::default());
        let car = json!({"deviceId":"car","devId":"car","deviceType":3,"name":"汽车"});
        let phone = json!({"deviceId":"phone","deviceId":"phone","deviceType":1,"name":"手机"});
        super::super::REPLIES.with_borrow_mut(|replies| {
            replies.insert(
                LIST.into(),
                json!({"devicesAreCached":false,"devices":[car, phone]}),
            );
        });
        tx.send_modify(|c| {
            c.more.continuity.event(
                "smartshare.netcollab.event.initiateConnect",
                &json!({"devId":"car","requestId":5}),
            );
        });
        let car_request = tx.borrow().more.continuity.requests[0].clone();
        assert_eq!(car_request.device, "car");
        assert!(
            respond(Some(7), &tx, car_request.clone(), NoticeAction::Auto)
                .await
                .is_err()
        );
        super::super::SENT.with_borrow_mut(Vec::clear);
        respond(Some(7), &tx, car_request, NoticeAction::Accept).await?;
        let calls = super::super::SENT.with_borrow(|sent| {
            sent.iter()
                .filter(|(method, _)| method == "smartshare.netcollab.connectWithMode")
                .map(|(_, args)| args.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(calls[0]["phoneAutoConn"], 0);
        assert_eq!(calls[0]["devId"], "car");
        tx.send_modify(|c| {
            c.more.continuity.event(
                "smartshare.netcollab.event.initiateConnect",
                &json!({"devId":"phone","requestId":6}),
            );
        });
        let phone_request = tx.borrow().more.continuity.requests[0].clone();
        assert_eq!(phone_request.device, "phone");
        super::super::SENT.with_borrow_mut(Vec::clear);
        respond(Some(7), &tx, phone_request, NoticeAction::Auto).await?;
        let calls = super::super::SENT.with_borrow(|sent| {
            sent.iter()
                .filter(|(method, _)| method == "smartshare.netcollab.connectWithMode")
                .map(|(_, args)| args.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(calls[0]["phoneAutoConn"], 1);
        super::super::REPLIES.with_borrow_mut(|replies| replies.clear());
        Ok(())
    }
    #[tokio::test]
    async fn clipboard_message_actions_are_bounded() -> Result<()> {
        let (tx, _) = watch::channel(Cache::default());
        tx.send_modify(|c| {
            assert!(c.more.continuity.event(
                "smartshare.relayBox.event.showSmartClipBoardMsg",
                &json!({"message":"https://example.com","isPad":false}),
            ));
        });
        let request = tx.borrow().more.continuity.requests[0].clone();
        assert_eq!(request.kind, NoticeKind::ClipboardMsg);
        assert_eq!(request.options(), vec![NoticeAction::Open]);
        respond(Some(7), &tx, request, NoticeAction::Open).await?;
        assert!(tx.borrow().more.continuity.requests.is_empty());
        tx.send_modify(|c| {
            assert!(c.more.continuity.event(
                "smartshare.relayBox.event.showClipBoardMsg",
                &json!({"message":"复制内容"}),
            ));
        });
        let request = tx.borrow().more.continuity.requests[0].clone();
        assert_eq!(request.options(), vec![NoticeAction::Disable]);
        respond(Some(7), &tx, request, NoticeAction::Disable).await?;
        assert!(tx.borrow().more.continuity.requests.is_empty());
        Ok(())
    }
    #[tokio::test]
    async fn file_request_timeout_is_queued_and_sent() -> Result<()> {
        let (tx, _) = watch::channel(Cache::default());
        tx.send_modify(|c| {
            assert!(c.more.continuity.event(
                "smartshare.distributedFile.event.distFile.showToast",
                &json!({"id":7,"deviceId":"phone","title":"文件访问","content":"请确认"}),
            ));
            c.more.continuity.requests[0].received -= Duration::from_secs(6);
        });
        tx.send_modify(|c| assert!(c.more.continuity.expire()));
        assert!(tx.borrow().more.continuity.requests.is_empty());
        assert_eq!(tx.borrow().more.continuity.expired_files.len(), 1);
        tick(Some(7), &tx).await;
        assert!(tx.borrow().more.continuity.expired_files.is_empty());
        Ok(())
    }
    #[tokio::test]
    async fn auto_car_prompt_can_be_declined() -> Result<()> {
        let (tx, _) = watch::channel(Cache::default());
        tx.send_modify(|c| {
            assert!(c.more.continuity.event(
                "smartshare.netcollab.event.toast",
                &json!({"toast":2,"devId":"car","requestId":9}),
            ));
        });
        let request = tx.borrow().more.continuity.requests[0].clone();
        assert_eq!(request.kind, NoticeKind::AutoCar);
        respond(Some(7), &tx, request, NoticeAction::Reject).await?;
        assert!(tx.borrow().more.continuity.requests.is_empty());
        Ok(())
    }
    #[tokio::test]
    async fn clipboard_request_is_cleared_after_response() -> Result<()> {
        let (tx, _) = watch::channel(Cache::default());
        tx.send_modify(|c| {
            assert!(c.more.continuity.event(
                "smartshare.relayBox.event.clipboardSync.popUpDialog",
                &json!({"type":0,"deviceId":"A","deviceName":"手机"}),
            ));
        });
        let request = tx.borrow().more.continuity.requests[0].clone();
        respond(Some(7), &tx, request, NoticeAction::Reject).await?;
        assert!(tx.borrow().more.continuity.requests.is_empty());
        assert!(tx.borrow().more.continuity.clipboard_progress.is_none());
        Ok(())
    }
}
