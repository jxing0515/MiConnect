use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UtilityOperation {
    Ring,
    StopRing,
    Hotspot,
    StopHotspot,
}
use UtilityOperation::*;

impl UtilityOperation {
    pub fn label(self) -> &'static str {
        match self {
            Ring => "响铃查找",
            StopRing => "停止响铃",
            Hotspot => "连接手机网络",
            StopHotspot => "断开手机网络",
        }
    }

    fn is_ring(self) -> bool {
        matches!(self, Ring | StopRing)
    }

    fn starts(self) -> bool {
        matches!(self, Ring | Hotspot)
    }

    fn request(self, id: &str) -> (&'static str, Value) {
        match self {
            Ring => (
                "smartshare.deviceRing.startRingingDevice",
                json!({"deviceId":id}),
            ),
            StopRing => (
                "smartshare.deviceRing.stopRingingDevice",
                json!({"deviceId":id}),
            ),
            Hotspot => (
                "smartshare.netcollab.connect",
                json!({"devId":id,"phoneAutoConn":0}),
            ),
            StopHotspot => ("smartshare.netcollab.disconnect", json!({"devId":id})),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Idle,
    Starting(Instant),
    Active,
    Stopping(Instant),
    Unknown,
}

impl State {
    fn label(self) -> &'static str {
        match self {
            Self::Idle => "未启用",
            Self::Starting(_) => "连接中",
            Self::Active => "已启用",
            Self::Stopping(_) => "正在停止",
            Self::Unknown => "状态未确认",
        }
    }

    fn action(self, start: UtilityOperation, stop: UtilityOperation) -> Option<UtilityOperation> {
        match self {
            Self::Idle => Some(start),
            Self::Stopping(_) => None,
            _ => Some(stop),
        }
    }

    fn expire(&mut self, seconds: u64) -> bool {
        if matches!(*self, Self::Starting(at) | Self::Stopping(at) if at.elapsed()>=Duration::from_secs(seconds))
        {
            *self = Self::Unknown;
            return true;
        }
        false
    }
}

#[derive(Clone, Debug)]
pub struct UtilityDevice {
    id: String,
    aliases: Vec<String>,
    pub name: String,
    online: bool,
    ring: Option<State>,
    hotspot: Option<State>,
    revision: u64,
}

impl UtilityDevice {
    pub fn is_active(&self, operation: UtilityOperation) -> bool {
        self.online
            && match operation {
                Ring => self.ring == Some(State::Active),
                Hotspot => self.hotspot == Some(State::Active),
                _ => false,
            }
    }
    fn parse(data: &Value) -> Option<Self> {
        let aliases: Vec<_> = ["deviceId", "id", "idhash", "idHash", "devId"]
            .iter()
            .filter_map(|key| string(&data[key]))
            .collect();
        let id = aliases.first()?.clone();
        let ring = supports(data, "ringDevice").then_some(State::Idle);
        let hotspot = (string(&data["deviceType"]).as_deref() == Some("1")
            && supports(data, "hotspot"))
        .then_some(State::Idle);
        if ring.is_none() && hotspot.is_none() {
            return None;
        }
        let name = string(&data["name"])
            .or_else(|| string(&data["deviceName"]))
            .or_else(|| string(&data["modelName"]))
            .unwrap_or_else(|| "小米设备".into());
        Some(Self {
            id,
            aliases,
            name,
            online: false,
            ring,
            hotspot,
            revision: 0,
        })
    }

    pub fn matches(&self, id: &str) -> bool {
        self.aliases
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(id))
    }

    fn same(&self, other: &Self) -> bool {
        other.aliases.iter().any(|alias| self.matches(alias))
    }

    pub fn options(&self) -> Vec<UtilityOperation> {
        if !self.online {
            return vec![];
        }
        [
            self.ring.and_then(|s| s.action(Ring, StopRing)),
            self.hotspot.and_then(|s| s.action(Hotspot, StopHotspot)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub fn has_activity(&self) -> bool {
        [self.ring, self.hotspot]
            .into_iter()
            .flatten()
            .any(|s| !matches!(s, State::Idle))
    }
    pub fn detail(&self) -> String {
        let mut parts = vec![];
        if !self.online {
            parts.push("未连接".to_string());
        }
        if let Some(state) = self.ring {
            parts.push(format!("响铃 {}", state.label()));
        }
        if let Some(state) = self.hotspot {
            parts.push(format!("热点 {}", state.label()));
        }
        parts.join(" · ")
    }

    fn state_mut(&mut self, op: UtilityOperation) -> Option<&mut State> {
        if op.is_ring() {
            self.ring.as_mut()
        } else {
            self.hotspot.as_mut()
        }
    }

    fn idle(&self) -> bool {
        [self.ring, self.hotspot]
            .into_iter()
            .flatten()
            .all(|state| state == State::Idle)
    }
}

impl Controls {
    pub(super) fn utility_index(
        &self,
        selected: &UtilityDevice,
        op: UtilityOperation,
    ) -> Option<usize> {
        let (index, current) = unique(
            self.utilities
                .iter()
                .enumerate()
                .filter(|(_, d)| d.same(selected)),
        )?;
        (current.id == selected.id
            && current.name == selected.name
            && current.revision == selected.revision
            && current.options().contains(&op))
        .then_some(index)
    }

    pub(in crate::session) fn sync_utilities(&mut self, catalog: &[Value], connections: &[Value]) {
        let mut devices = Vec::new();
        for item in catalog.iter().chain(
            connections
                .iter()
                .filter(|item| !catalog.iter().any(|known| desktop::same(known, item))),
        ) {
            let Some(mut device) = UtilityDevice::parse(item) else {
                continue;
            };
            device.online = connections.iter().any(|other| desktop::same(item, other));
            if let Some(old) = unique(self.utilities.iter().filter(|old| old.same(&device))) {
                if device.ring.is_some() {
                    device.ring = old.ring.or(device.ring);
                }
                if device.hotspot.is_some() {
                    device.hotspot = old.hotspot.or(device.hotspot);
                }
                device.revision = old.revision
                    + u64::from(
                        device.online != old.online
                            || device.id != old.id
                            || device.name != old.name,
                    );
                if (old.ring.is_some_and(|s| s != State::Idle) && device.ring.is_none())
                    || (old.hotspot.is_some_and(|s| s != State::Idle) && device.hotspot.is_none())
                {
                    self.utility_lost = true;
                }
            }
            devices.push(device);
        }
        self.utility_lost |= self
            .utilities
            .iter()
            .any(|old| !old.idle() && !devices.iter().any(|device| old.same(device)));
        self.utilities = devices;
    }

    pub(in crate::session) fn utility_event(&mut self, method: &str, params: &Value) -> bool {
        let Some(id) = ["deviceId", "devId", "idhash", "idHash"]
            .iter()
            .find_map(|key| string(&params[key]))
        else {
            return false;
        };
        let Some(device) = unique(
            self.utilities
                .iter_mut()
                .filter(|device| device.matches(&id)),
        ) else {
            return false;
        };
        let status = string(&params["status"]);
        let (state, next) = match method {
            "smartshare.deviceRing.event.updateDeviceRingStatus" => {
                let next = match status.as_deref() {
                    Some("1") => State::Idle,
                    Some("2") => State::Starting(Instant::now()),
                    Some("3") => State::Active,
                    Some("4") => State::Stopping(Instant::now()),
                    _ => return false,
                };
                (&mut device.ring, next)
            }
            "smartshare.deviceRing.event.deviceRingError" => (&mut device.ring, State::Unknown),
            "smartshare.netcollab.event.status" => {
                let next = match status.as_deref() {
                    Some("1" | "6") => State::Idle,
                    Some("0" | "2" | "3" | "4") => State::Starting(Instant::now()),
                    Some("5") => State::Active,
                    Some("7") => State::Stopping(Instant::now()),
                    Some("8") => State::Unknown,
                    _ => return false,
                };
                (&mut device.hotspot, next)
            }
            _ => return false,
        };
        let Some(state) = state.as_mut() else {
            return false;
        };
        if matches!(*state, State::Stopping(_))
            && matches!(next, State::Starting(_) | State::Active)
        {
            return false;
        }
        *state = next;
        device.revision += 1;
        true
    }

    pub(super) fn expire_utilities(&mut self) -> bool {
        let mut changed = false;
        for device in &mut self.utilities {
            let expired_ring = device.ring.as_mut().is_some_and(|s| s.expire(15));
            let expired_hotspot = device.hotspot.as_mut().is_some_and(|s| s.expire(30));
            if expired_ring || expired_hotspot {
                device.revision += 1;
                changed = true;
            }
        }
        changed
    }

    pub(super) fn utilities_idle(&self) -> bool {
        !self.utility_lost && self.utilities.iter().all(UtilityDevice::idle)
    }
}

pub(super) async fn run_utility(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    selected: UtilityDevice,
    op: UtilityOperation,
) -> Result<()> {
    ensure!(owner.is_some(), "requires owned host");
    let fresh = rpc(owner, LIST, json!({})).await?;
    let verified = unique_device(&fresh, &selected.id)
        .and_then(UtilityDevice::parse)
        .is_some_and(|device| {
            device.id == selected.id
                && device.name == selected.name
                && if op.is_ring() {
                    device.ring.is_some()
                } else {
                    device.hotspot.is_some()
                }
        });
    ensure!(verified, "device capability changed");
    let mut revision = None;
    tx.send_if_modified(|c| {
        let Some(index) = c.controls.utility_index(&selected, op) else {
            return false;
        };
        let current = &mut c.controls.utilities[index];
        let Some(state) = current.state_mut(op) else {
            return false;
        };
        *state = if op.starts() {
            State::Starting(Instant::now())
        } else {
            State::Stopping(Instant::now())
        };
        current.revision += 1;
        revision = Some(current.revision);
        true
    });
    let revision = revision.context("stale")?;
    let (method, args) = op.request(&selected.id);
    if rpc(owner, method, args).await.is_err() {
        tx.send_if_modified(|c| {
            let Some(current) = c
                .controls
                .utilities
                .iter_mut()
                .find(|device| device.id == selected.id && device.revision == revision)
            else {
                return false;
            };
            if let Some(state) = current.state_mut(op) {
                *state = State::Unknown;
            }
            current.revision += 1;
            true
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn independent_utility_commands_and_alias_callbacks() -> Result<()> {
        let (tx, _) = watch::channel(Cache::default());
        tx.send_modify(|c| {
            c.update(LIST,&json!({"devices":[{"deviceId":"A","idHash":"H","deviceType":1,"features":[1,2,3]}],"devicesAreCached":true}),0).unwrap();
        });
        assert!(tx.borrow().controls.utilities[0].options().is_empty());
        tx.send_modify(|c| {
            c.update(CONNECTION, &json!({"devices":[{"idHash":"h"}]}), 0)
                .unwrap();
        });
        let first = tx.borrow().controls.utilities[0].clone();
        assert_eq!(first.options(), vec![Ring, Hotspot]);
        let command = Control::Utility(first.clone(), Ring);
        assert!(tx.borrow().controls.can_confirm(&command));
        assert!(run_utility(None, &tx, first.clone(), Ring).await.is_err());
        run_utility(Some(7), &tx, first.clone(), Ring).await?;
        assert!(!tx.borrow().controls.can_confirm(&command));
        assert!(run_utility(Some(7), &tx, first, Ring).await.is_err());
        tx.send_modify(|c| {
            assert!(c.controls.utility_event(
                "smartshare.deviceRing.event.updateDeviceRingStatus",
                &json!({"idHash":"h","status":3})
            ));
        });
        let current = tx.borrow().controls.utilities[0].clone();
        assert_eq!(current.options(), vec![StopRing, Hotspot]);
        run_utility(Some(7), &tx, current, Hotspot).await?;
        tx.send_modify(|c| {
            assert!(c.controls.utility_event(
                "smartshare.netcollab.event.status",
                &json!({"devId":"A","status":5})
            ));
        });
        assert!(!tx.borrow().controls.utilities_idle());
        let current = tx.borrow().controls.utilities[0].clone();
        assert_eq!(current.options(), vec![StopRing, StopHotspot]);
        run_utility(Some(7), &tx, current, StopHotspot).await?;
        tx.send_modify(|c| {
            assert!(!c.controls.utility_event(
                "smartshare.netcollab.event.status",
                &json!({"devId":"A","status":5})
            ));
            assert!(c.controls.utility_event(
                "smartshare.netcollab.event.status",
                &json!({"devId":"A","status":1})
            ));
        });
        let current = tx.borrow().controls.utilities[0].clone();
        run_utility(Some(7), &tx, current, StopRing).await?;
        tx.send_modify(|c| {
            assert!(c.controls.utility_event(
                "smartshare.deviceRing.event.updateDeviceRingStatus",
                &json!({"devId":"A","status":1})
            ));
        });
        assert!(tx.borrow().controls.utilities_idle());
        let calls = SENT.with_borrow(|calls| {
            calls
                .iter()
                .filter(|(m, _)| {
                    m.starts_with("smartshare.deviceRing.")
                        || m.starts_with("smartshare.netcollab.")
                })
                .cloned()
                .collect::<Vec<_>>()
        });
        assert_eq!(
            calls,
            vec![
                (
                    "smartshare.deviceRing.startRingingDevice".to_string(),
                    json!({"deviceId":"A"})
                ),
                (
                    "smartshare.netcollab.connect".to_string(),
                    json!({"devId":"A","phoneAutoConn":0})
                ),
                (
                    "smartshare.netcollab.disconnect".to_string(),
                    json!({"devId":"A"})
                ),
                (
                    "smartshare.deviceRing.stopRingingDevice".to_string(),
                    json!({"deviceId":"A"})
                ),
            ]
        );
        Ok(())
    }
}
