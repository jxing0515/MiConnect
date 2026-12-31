use super::*;
use async_channel::Receiver;
use std::sync::Arc;

#[derive(Clone)]
pub enum Action {
    Tool(Request),
    Control(Control),
    More(MoreRequest),
    Refresh(Instant),
    Exit,
}

#[derive(Clone)]
pub struct Device {
    pub name: String,
    pub kind: &'static str,
    pub connected: bool,
    pub battery: Option<u8>,
    pub id: String,
    pub pin_id: String,
    pub pinned: bool,
}

#[derive(Clone, Default)]
pub struct View {
    pub tools: Tools,
    pub controls: Controls,
    pub more: MoreState,
    pub devices: Vec<Device>,
    pub connected_count: Option<usize>,
    pub listening: bool,
    pub cached: Option<bool>,
    pub updated: Option<Instant>,
    pub completed_refresh: Option<Instant>,
    pub failed: bool,
    pub stopped: usize,
    pub services: ServiceReport,
}

#[derive(Clone)]
pub(super) struct Bridge {
    commands: Receiver<Action>,
    pending_send: PendingSend,
    publish_fn: Arc<dyn Fn(View) + Send + Sync>,
}
pub(super) fn attr(v: &Value, k: &str) -> Option<String> {
    match &v[k] {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        _ => None,
    }
}
pub(super) fn same(a: &Value, b: &Value) -> bool {
    const KEYS: [&str; 5] = ["deviceId", "id", "idhash", "idHash", "devId"];
    KEYS.iter().filter_map(|k| attr(a, k)).any(|key| {
        KEYS.iter()
            .filter_map(|k| attr(b, k))
            .any(|other| key.eq_ignore_ascii_case(&other))
    })
}
impl View {
    pub(super) fn from_cache(c: &Cache, listening: bool, failed: bool) -> Self {
        let catalog = c.catalog.as_ref().map_or(&[][..], |s| s.devices.as_slice());
        let connections = c
            .connections
            .as_ref()
            .map_or(&[][..], |s| s.devices.as_slice());
        let mut devices = vec![];
        let build = |d: &Value, connected: bool| -> Device {
            let kind = match attr(d, "deviceType").as_deref() {
                Some("1") => "手机",
                Some("2") => "平板",
                Some("4") => "电视",
                Some("5") => "耳机",
                _ => "设备",
            };
            let name = ["name", "modelName", "podName"]
                .iter()
                .find_map(|k| attr(d, k))
                .unwrap_or_else(|| format!("小米{kind}"));
            let pin = c.more.pinned.iter().find(|pin| same(pin, d));
            let alias = |value: &Value| {
                ["deviceId", "id", "idhash", "idHash", "devId"]
                    .iter()
                    .find_map(|k| attr(value, k))
            };
            let id = alias(d).unwrap_or_default();
            let pin_id = pin.and_then(alias).unwrap_or_else(|| id.clone());
            Device {
                name,
                kind,
                connected,
                battery: c.levels.value(d),
                id,
                pin_id,
                pinned: pin.is_some(),
            }
        };
        for d in catalog.iter().chain(
            connections
                .iter()
                .filter(|v| !catalog.iter().any(|a| same(a, v))),
        ) {
            let connected = connections.iter().any(|v| same(d, v));
            devices.push(build(d, connected));
        }
        for pin in &c.more.pinned {
            let pin_id = ["deviceId", "id", "idhash", "idHash", "devId"]
                .iter()
                .find_map(|k| attr(pin, k))
                .unwrap_or_default();
            if pin_id.is_empty()
                || devices.iter().any(|device| {
                    device.pin_id.eq_ignore_ascii_case(&pin_id)
                        || device.id.eq_ignore_ascii_case(&pin_id)
                })
            {
                continue;
            }
            devices.push(build(pin, false));
        }
        devices.sort_by_key(|device| !device.pinned);
        Self {
            connected_count: c
                .connections
                .as_ref()
                .map(|_| devices.iter().filter(|d| d.connected).count()),
            devices,
            tools: c.tools.clone(),
            stopped: c.services.stopped(),
            services: c.services.clone(),
            controls: c.controls.clone(),
            more: c.more.clone(),
            listening,
            cached: c.catalog.as_ref().and_then(|s| s.cached),
            updated: c.catalog.as_ref().map(|s| s.updated),
            completed_refresh: c.completed_refresh,
            failed: failed || c.failed_catalog_revision == Some(c.catalog_revision),
        }
    }
}
impl Bridge {
    pub(super) fn host_cache(&self, mut cache: Cache) -> Cache {
        cache.tools.unsent = self.pending_send.borrow().clone();
        cache.pending_send = Some(self.pending_send.clone());
        cache
    }

    pub(super) fn publish(&self, c: &Cache, listening: bool, failed: bool) {
        let mut view = View::from_cache(c, listening, failed);
        if !listening && c.pending_send.is_none() {
            view.tools.unsent = self.pending_send.borrow().clone();
        }
        (self.publish_fn)(view)
    }
}
pub(super) async fn next_action(ui: Option<&Bridge>) -> Option<Action> {
    match ui {
        Some(u) => {
            let action = u.commands.recv().await.ok()?;
            match &action {
                Action::Tool(Request::Send(_, files)) => {
                    u.pending_send.send_replace(Some(files.clone()));
                }
                Action::Tool(Request::DismissUnsent(files)) => {
                    u.pending_send.send_modify(|slot| {
                        slot.take_if(|old| Arc::ptr_eq(old, files));
                    });
                }
                _ => {}
            }
            Some(action)
        }
        None => std::future::pending().await,
    }
}
pub(super) async fn refresh(pid: Option<u32>, tx: &watch::Sender<Cache>, base: u64) -> Result<()> {
    finish_refresh(tx, base, rpc(pid, LIST, json!({})).await)
}
fn finish_refresh(tx: &watch::Sender<Cache>, base: u64, data: Result<Value>) -> Result<()> {
    let mut status = Ok(());
    tx.send_if_modified(|c| match data.and_then(|v| c.update(LIST, &v, base)) {
        Ok(b) => b,
        Err(e) => {
            status = Err(e);
            if base != c.catalog_revision {
                return false;
            }
            c.failed_catalog_revision = Some(base);
            true
        }
    });
    status
}
pub fn backend(
    own: bool,
    commands: Receiver<Action>,
    publish: impl Fn(View) + Send + Sync + 'static,
) -> Result<()> {
    let ui = Bridge {
        commands,
        pending_send: watch::channel(None).0,
        publish_fn: Arc::new(publish),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            if own {
                let mut retries=0usize;
                loop {
                    let started=Instant::now();
                    let outcome = supervise(
                        Duration::from_secs(365 * 86400),
                        Duration::from_secs(1),
                        |budget| {
                            ui.publish(&Cache::default(), false, false);
                            run_host(budget, Some(&ui))
                        },
                    )
                    .await;
                    if outcome.is_ok() {
                        return Ok(());
                    }
                    if started.elapsed()>=Duration::from_secs(120){retries=0}
                    if ui.commands.is_closed(){return Ok(())}
                    let transient=outcome.as_ref().is_err_and(|e|{
                        let reason=e.to_string();
                        reason.contains("no retries left") || reason.contains("listener failed") || reason.contains("snapshot") || reason.contains("exited before ready")
                    });
                    let services = services::preflight().await;
                    let failed = Cache {
                        services,
                        ..Default::default()
                    };
                    ui.publish(&failed, false, true);
                    let retry=if transient && retries<2{
                        let delay=[3,12][retries];retries+=1;
                        Some(tokio::time::Instant::now()+Duration::from_secs(delay))
                    }else{None};
                    loop {
                        let command=tokio::select!{
                            cmd=next_action(Some(&ui))=>cmd,
                            _=async{if let Some(at)=retry{tokio::time::sleep_until(at).await}else{std::future::pending::<()>().await}}=>break,
                        };
                        match command {
                            Some(Action::Refresh(_)) => {retries=0;break},
                            Some(Action::Control(_) | Action::Tool(_) | Action::More(_)) => {
                                ui.publish(&failed, false, true)
                            }
                            _ => return Ok(()),
                        }
                    }
                }
            }
            let (tx, mut state) = watch::channel(ui.host_cache(Cache::default()));
            let mut hw = tokio::task::JoinSet::new();
            let mut links = tokio::task::JoinSet::new();
            let mut jobs = tokio::task::JoinSet::new();
            let queue = tools::worker(None, tx.clone(), &mut jobs);
            let mut more_jobs = tokio::task::JoinSet::new();
            more_jobs.spawn(more::monitor_headsets(tx.clone()));
            let more_queue = more::worker(None, tx.clone(), &mut more_jobs);
            let mut action = Action::Refresh(Instant::now());
            loop {
                match action {
                    Action::Exit => break,
                    Action::Refresh(request) => {
                        let base = tx.borrow().catalog_revision;
                        let _ = refresh(None, &tx, base).await;
                        tx.send_modify(|c| c.completed_refresh = Some(request));
                    }
                    Action::Control(request) => {
                        controls::dispatch(None, &tx, request, &mut hw, &mut links)
                    }
                    Action::Tool(request) => queue
                        .send(request)
                        .map_err(|_| anyhow::anyhow!("tool worker stopped"))?,
                    Action::More(request) => more_queue
                        .send(request)
                        .map_err(|_| anyhow::anyhow!("more worker stopped"))?,
                }
                let next = loop {
                    ui.publish(&state.borrow_and_update(), false, false);
                    tokio::select! {
                        _=state.changed()=>{},
                        Some(_)=hw.join_next()=>{},
                        Some(_)=links.join_next()=>{},
                        cmd=next_action(Some(&ui))=>break cmd
                    }
                };
                let Some(next) = next else { break };
                action = next;
            }
            Ok(())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_catalog_stays_stale_until_a_new_catalog_arrives() {
        let mut c = Cache::default();
        let data = json!({"devices":[{"deviceId":"phone"}],"devicesAreCached":false});
        c.update(LIST, &data, 0).unwrap();
        let tx = watch::channel(c).0;
        assert!(finish_refresh(&tx, 1, Ok(json!({}))).is_err());
        tx.send_modify(|c| {
            c.update(CONNECTION, &json!({"devices":[]}), 0).unwrap();
        });
        let v = View::from_cache(&tx.borrow(), true, false);
        assert!(v.failed && v.devices.len() == 1);
        tx.send_modify(|c| {
            c.update(CHANGED, &json!({"devices":[]}), 0).unwrap();
        });
        assert!(finish_refresh(&tx, 1, Err(anyhow::anyhow!("late"))).is_err());
        assert!(!View::from_cache(&tx.borrow(), true, false).failed);
        assert!(finish_refresh(&tx, 2, Err(anyhow::anyhow!("offline"))).is_err());
        assert!(View::from_cache(&tx.borrow(), false, false).failed);
        finish_refresh(&tx, 2, Ok(data)).unwrap();
        assert!(!View::from_cache(&tx.borrow(), false, false).failed);
    }
    #[tokio::test]
    async fn dropped_send_is_recoverable_without_replaying_it() {
        let (cmd, commands) = async_channel::unbounded();
        let (views, output) = async_channel::unbounded();
        let ui = Bridge {
            commands,
            pending_send: watch::channel(None).0,
            publish_fn: Arc::new(move |view| {
                views.try_send(view).unwrap();
            }),
        };
        let file = std::env::current_dir().unwrap().join("Cargo.toml");
        let target = Target {
            id: 123,
            name: "测试手机".into(),
        };
        cmd.try_send(Action::Tool(Request::Send(
            target.clone(),
            Arc::from([file.clone()]),
        )))
        .unwrap();
        drop(next_action(Some(&ui)).await);
        ui.publish(&Cache::default(), false, true);
        let failed = output.try_recv().unwrap();
        let files = failed.tools.unsent.unwrap();
        assert_eq!(&*files, std::slice::from_ref(&file));
        ui.publish(&ui.host_cache(Cache::default()), true, false);
        assert!(Arc::ptr_eq(
            &files,
            output.try_recv().unwrap().tools.unsent.as_ref().unwrap()
        ));
        assert!(ui.commands.is_empty());
        cmd.try_send(Action::Tool(Request::DismissUnsent(files)))
            .unwrap();
        drop(next_action(Some(&ui)).await);
        ui.publish(&Cache::default(), false, true);
        assert!(output.try_recv().unwrap().tools.unsent.is_none());
        let (tx, _) = watch::channel(ui.host_cache(Cache::default()));
        tools::handle(None, &tx, Request::Share).await;
        cmd.try_send(Action::Tool(Request::Send(target, [file].into())))
            .unwrap();
        let Some(Action::Tool(request)) = next_action(Some(&ui)).await else {
            panic!()
        };
        tools::handle(None, &tx, request).await;
        assert!(tx.borrow().tools.share_note.contains("已提交"));
        ui.publish(&Cache::default(), false, true);
        assert!(output.try_recv().unwrap().tools.unsent.is_none());
    }

    #[test]
    fn connection_alias_and_disconnect() -> Result<()> {
        let mut c = Cache::default();
        c.update(LIST,&json!({"devicesAreCached":true,"devices":[{"id":"A","idHash":"XYZ","name":"test","deviceType":1}]}),0)?;
        assert_eq!(View::from_cache(&c, true, false).connected_count, None);
        c.update(CONNECTION, &json!({"devices":[{"deviceId":"xyz"}]}), 0)?;
        let view = View::from_cache(&c, true, false);
        assert_eq!(view.devices.len(), 1);
        assert_eq!(view.connected_count, Some(1));
        assert!(view.devices[0].connected);
        assert_eq!(view.devices[0].name, "test");
        c.update(CONNECTION, &json!({"devices":[]}), 0)?;
        assert!(!View::from_cache(&c, true, false).devices[0].connected);
        c.more.pinned = vec![
            json!({"deviceId":"offline","deviceType":1,"name":"离线常用"}),
            json!({"deviceId":"A","name":"test"}),
        ];
        let view = View::from_cache(&c, true, false);
        assert_eq!(view.devices[0].name, "test");
        assert!(view.devices[0].pinned);
        assert_eq!(view.devices[0].pin_id, "A");
        assert_eq!(view.devices[1].name, "离线常用");
        assert!(view.devices[1].pinned);
        assert!(!view.devices[1].connected);
        assert_eq!(view.connected_count, Some(0));
        Ok(())
    }
}
