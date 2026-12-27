use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraSource {
    id: String,
    device: String,
    side: String,
    pub name: String,
}
impl CameraSource {
    fn parse(v: &Value) -> Option<Self> {
        let id = string(&v["cameraId"])?;
        let (device, side) = Self::split(&id, v["facing"].as_str());
        Some(Self {
            id,
            device,
            side,
            name: label(v, &["deviceName"], "摄像头"),
        })
    }
    fn split(id: &str, facing: Option<&str>) -> (String, String) {
        let lower = id.to_ascii_lowercase();
        for side in ["front", "back"] {
            if lower.ends_with(&format!("_{side}")) {
                return (id[..id.len() - side.len() - 1].into(), side.into());
            }
        }
        (
            id.into(),
            facing
                .filter(|s| s.eq_ignore_ascii_case("front") || s.eq_ignore_ascii_case("back"))
                .unwrap_or("")
                .to_ascii_lowercase(),
        )
    }
    pub fn label(&self) -> String {
        if matches!(self.side.as_str(), "front" | "back") {
            let side = if self.side == "front" {
                "前置"
            } else {
                "后置"
            };
            if self.name.ends_with(&format!("（{side}）"))
                || self.name.ends_with(&format!("({side})"))
            {
                return self.name.clone();
            }
        }
        format!(
            "{}{}",
            self.name,
            match self.side.as_str() {
                "front" => " · 前置",
                "back" => " · 后置",
                _ => "",
            }
        )
    }
    fn args(&self, selected: bool) -> Value {
        self.args_with(selected, false)
    }
    fn args_with(&self, selected: bool, reset: bool) -> Value {
        json!({"cameraId":self.device,"facing":self.side,"isSelected":selected,"isReset":reset})
    }
}
#[derive(Clone, Default)]
pub struct CameraState {
    pub sources: Vec<CameraSource>,
    pub selected: Option<CameraSource>,
    pub connected: bool,
    pub prompt: bool,
    pub note: String,
    pub last_error: Option<String>,
    pub loaded: bool,
    revision: u64,
    pending: Option<Instant>,
    open_devices: Vec<String>,
    uncertain: bool,
}
impl CameraState {
    pub fn idle(&self) -> bool {
        self.selected.is_none() && self.open_devices.is_empty() && !self.uncertain
    }
    pub fn can_select(&self, source: &CameraSource) -> bool {
        self.sources.contains(source) && !self.uncertain
    }
    fn merge(&mut self, v: &Value, clear: bool) {
        if let Some(items) = v.as_array() {
            if clear {
                self.sources.clear();
            }
            for source in items.iter().filter_map(CameraSource::parse).take(32) {
                self.sources.retain(|old| old.id != source.id);
                self.sources.push(source);
            }
            self.sources.truncate(32);
            self.loaded = true;
            self.revision += 1;
        }
    }
    pub(super) fn event(&mut self, action: &str, params: &Value) -> bool {
        let v = params.pointer("/eventData/payload").unwrap_or(params);
        match action {
            "showCombinedPrompt" => {
                self.prompt = true;
                self.note = "有应用请求使用协同摄像头，请选择来源".into();
            }
            "closeCombinedPrompt" => {
                self.prompt = false;
                self.revision += 1;
            }
            "addDistributedCamera" => self.merge(&v["cameras"], false),
            "removeDistributedCamera" => {
                let Some(id) = string(&v["deviceId"]) else {
                    return false;
                };
                self.sources.retain(|s| s.id != id && s.device != id);
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|s| s.id == id || s.device == id)
                {
                    self.uncertain = true;
                    self.note = "已选摄像头离线，连接状态未确认".into();
                }
                self.revision += 1;
            }
            "clearDistributedCamera" => {
                self.sources.clear();
                self.revision += 1;
                if self.selected.is_some() {
                    self.uncertain = true;
                }
            }
            "openClose" => {
                let Some(id) = string(&v["deviceId"]) else {
                    return false;
                };
                let Some(open) = flag(&v["open"]) else {
                    return false;
                };
                self.open_devices.retain(|old| old != &id);
                if open {
                    self.open_devices.push(id);
                }
            }
            "updateCameraBallState" => {
                let Some(selected) = &self.selected else {
                    return false;
                };
                let Some(id) = field(v, &["deviceId", "cameraId"]) else {
                    return false;
                };
                let (device, side) = CameraSource::split(&id, v["facing"].as_str());
                if !selected.device.eq_ignore_ascii_case(&device) || selected.side != side {
                    return false;
                }
                let Some(combined) = flag(&v["isCombined"]) else {
                    return false;
                };
                self.connected = combined;
                if combined {
                    self.last_error = None;
                }
                if !combined {
                    self.selected = None;
                }
                self.pending = None;
                self.uncertain = false;
                self.prompt = false;
                self.note = if combined {
                    "摄像头已连接"
                } else {
                    "摄像头已断开"
                }
                .into();
                self.revision += 1;
            }
            "resetSelectItem" => {
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|s| string(&v["cameraId"]).as_deref() == Some(s.id.as_str()))
                {
                    self.selected = None;
                    self.connected = false;
                    self.pending = None;
                    self.uncertain = false;
                    self.revision += 1;
                } else {
                    return false;
                }
            }
            "exception" => {
                self.pending = None;
                self.connected = false;
                self.revision += 1;
                self.uncertain = self.selected.is_some();
                let code = string(&v["exceptionId"]).and_then(|s| s.parse::<i64>().ok());
                if code == Some(15) && self.selected.is_some() && self.open_devices.is_empty() {
                    self.selected = None;
                    self.uncertain = false;
                }
                let reason = match code {
                    Some(1) => "摄像头正被占用",
                    Some(3) => "摄像头设备已禁用",
                    Some(4 | 7 | 8) => "请检查手机摄像头授权",
                    Some(10) => "手机正在使用热点",
                    Some(15) => "当前应用不支持摄像头协同，请换用支持协同的视频应用",
                    Some(21) => "对端已关闭摄像头",
                    _ => "摄像头协同失败，请检查设备与驱动",
                };
                self.last_error = Some(match code {
                    Some(n) => format!("{reason}（错误 {n}）"),
                    None => reason.to_owned(),
                });
                self.note.clear();
            }
            _ => return false,
        }
        true
    }
    pub(super) fn expire(&mut self) -> bool {
        if self
            .pending
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(30))
        {
            self.pending = None;
            self.uncertain = true;
            self.note = "等待摄像头确认超时，可尝试断开".into();
            return true;
        }
        false
    }
}

fn empty_hint(services: &ServiceReport, enabled: Option<bool>) -> &'static str {
    if enabled == Some(false) {
        "请在互联设置中开启摄像头协同，然后刷新"
    } else if services.stopped() > 0 {
        "部分服务已停止。请从托盘退出，重新双击 MiConnect.exe 并确认 UAC 后再打开视频应用"
    } else {
        "暂无来源，请检查手机互联状态和摄像头协同开关后刷新"
    }
}

pub(super) async fn read(owner: Option<u32>, tx: &watch::Sender<Cache>) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    let revision = tx.borrow().more.camera.revision;
    let result = rpc(
        owner,
        "smartshare.cameraCooperation.getCameraList",
        json!({}),
    )
    .await?;
    ensure!(result["cameras"].is_array(), "摄像头目录不可用");
    let enabled = if result["cameras"].as_array().is_some_and(Vec::is_empty) {
        rpc(
            owner,
            "smartshare.featureSettings.getFeature",
            json!({"feature":"cameraCooperation"}),
        )
        .await
        .ok()
        .and_then(|data| flag(&data["feature"]["enabled"]))
    } else {
        None
    };
    tx.send_if_modified(|c| {
        if c.more.camera.revision != revision {
            return false;
        }
        c.more.camera.merge(&result["cameras"], true);
        if c.more.camera.selected.is_some() || c.more.camera.prompt {
            return true;
        }
        c.more.camera.note = if c.more.camera.sources.is_empty() {
            empty_hint(&c.services, enabled)
        } else {
            "请在视频应用中选择“组合摄像头”，再选择下方手机镜头"
        }
        .into();
        true
    });
    Ok(())
}
pub(super) async fn select(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    source: CameraSource,
    connect: bool,
) -> Result<()> {
    let owner = Some(require_owner(owner)?);
    if connect {
        read(owner, tx).await?;
        let previous = tx.borrow().more.camera.selected.clone();
        if let Some(previous) = previous.filter(|previous| previous != &source) {
            rpc(
                owner,
                "smartshare.cameraCooperation.selectCombinedCamera",
                previous.args_with(false, true),
            )
            .await?;
            tx.send_if_modified(|c| {
                let state = &mut c.more.camera;
                if state.selected.as_ref() != Some(&previous) {
                    return false;
                }
                state.selected = None;
                state.connected = false;
                state.pending = None;
                state.revision += 1;
                state.note = "正在切换摄像头来源".into();
                true
            });
        }
    }
    let mut revision = None;
    tx.send_if_modified(|c| {
        let state = &mut c.more.camera;
        if connect {
            if state.uncertain
                || !state.sources.contains(&source)
                || state
                    .selected
                    .as_ref()
                    .is_some_and(|selected| selected != &source)
            {
                return false;
            }
            state.selected = Some(source.clone());
            state.last_error = None;
            state.connected = false;
        } else if state.selected.as_ref() != Some(&source) {
            return false;
        }
        state.revision += 1;
        revision = Some(state.revision);
        state.pending = Some(Instant::now());
        state.note = if connect {
            "等待摄像头连接"
        } else {
            "等待摄像头断开"
        }
        .into();
        true
    });
    let revision = revision.context("摄像头状态已变化")?;
    let result = rpc(
        owner,
        "smartshare.cameraCooperation.selectCombinedCamera",
        source.args(connect),
    )
    .await;
    if result.is_err() {
        tx.send_if_modified(|c| {
            let state = &mut c.more.camera;
            if state.revision != revision {
                return false;
            }
            state.pending = None;
            state.uncertain = true;
            state.note = "摄像头请求未确认，请核对后断开".into();
            true
        });
    }
    result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_error_survives_overlay_events_and_keeps_catalog() {
        let mut s = CameraState::default();
        s.event(
            "addDistributedCamera",
            &json!({"cameras":[{"cameraId":"k_front","deviceName":"手机（前置）"}]}),
        );
        assert_eq!(s.sources[0].label(), "手机（前置）");
        s.selected = Some(s.sources[0].clone());
        s.connected = true;
        s.event(
            "exception",
            &json!({"eventData":{"payload":{"exceptionId":"15"}}}),
        );
        for event in [
            "showCameraBall",
            "closeExceptionPrompt",
            "closeCombinedPrompt",
        ] {
            s.event(event, &json!({}));
        }
        assert!(!s.connected);
        assert!(s.can_select(&s.sources[0]));
        assert_eq!(s.sources.len(), 1);
        assert!(s.last_error.as_deref().unwrap().contains("错误 15"));
    }
    #[test]
    fn missing_sources_distinguish_disabled_and_stopped() {
        let report = ServiceReport(vec![("DistributedService", services::State::Stopped)]);
        assert!(empty_hint(&report, Some(true)).contains("双击 MiConnect.exe"));
        assert!(empty_hint(&report, Some(false)).contains("开启"));
        assert!(!empty_hint(&ServiceReport::default(), None).contains("已停止"));
    }

    #[tokio::test]
    async fn selecting_another_camera_resets_previous_source() -> Result<()> {
        let (tx, _) = watch::channel(Cache::default());
        let front =
            CameraSource::parse(&json!({"cameraId":"A_front","deviceName":"手机"})).unwrap();
        let back = CameraSource::parse(&json!({"cameraId":"A_back","deviceName":"手机"})).unwrap();
        super::super::REPLIES.with_borrow_mut(|replies| {
            replies.insert(
                "smartshare.cameraCooperation.getCameraList".into(),
                json!({"cameras":[{"cameraId":"A_front","deviceName":"手机"},{"cameraId":"A_back","deviceName":"手机"}]}),
            );
        });
        super::super::SENT.with_borrow_mut(Vec::clear);
        tx.send_modify(|c| {
            c.more.camera.sources = vec![front.clone(), back.clone()];
            c.more.camera.selected = Some(front);
        });
        select(Some(7), &tx, back.clone(), true).await?;
        let calls: Vec<_> = super::super::SENT.with_borrow(|sent| {
            sent.iter()
                .filter(|(method, _)| method == "smartshare.cameraCooperation.selectCombinedCamera")
                .map(|(_, args)| args.clone())
                .collect()
        });
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0],
            json!({"cameraId":"A","facing":"front","isSelected":false,"isReset":true})
        );
        assert_eq!(
            calls[1],
            json!({"cameraId":"A","facing":"back","isSelected":true,"isReset":false})
        );
        assert_eq!(tx.borrow().more.camera.selected, Some(back));
        super::super::REPLIES.with_borrow_mut(|replies| replies.clear());
        Ok(())
    }
    #[test]
    fn camera_events_and_facing_match() {
        let mut state = CameraState::default();
        state.event("addDistributedCamera",&json!({"eventData":{"payload":{"cameras":[{"cameraId":"A_front","deviceName":"手机"},{"cameraId":"A_back"}]}}}));
        assert_eq!(state.sources.len(), 2);
        let source = state.sources[0].clone();
        assert_eq!(
            source.args(true),
            json!({"cameraId":"A","facing":"front","isSelected":true,"isReset":false})
        );
        state.selected = Some(source);
        assert!(state.can_select(&state.sources[1].clone()));
        assert!(!state.event(
            "updateCameraBallState",
            &json!({"deviceId":"A","facing":"back","isCombined":true})
        ));
        assert!(state.event(
            "updateCameraBallState",
            &json!({"deviceId":"A","facing":"front","isCombined":true})
        ));
        assert!(state.connected);
        assert!(state.event(
            "updateCameraBallState",
            &json!({"deviceId":"A","facing":"front","isCombined":false})
        ));
        assert!(state.idle());
    }
}
