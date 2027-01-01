use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    pub logged_in: Option<bool>,
    pub name: Option<String>,
    id: Option<String>,
    pub busy: bool,
    pub status: String,
}
impl Account {
    fn parse(v: &Value) -> Result<Self> {
        let logged_in = flag(&v["is_login"]).context("账号登录状态未知")?;
        Ok(Self {
            logged_in: Some(logged_in),
            name: if logged_in {
                field(v, &["user_name"]).map(|s| s.chars().take(100).collect())
            } else {
                None
            },
            id: if logged_in {
                field(v, &["user_id"])
            } else {
                None
            },
            busy: false,
            status: if logged_in {
                "已登录"
            } else {
                "尚未登录"
            }
            .into(),
        })
    }
}
#[derive(Clone)]
pub enum AccountAction {
    StartBusiness,
    Login,
    Logout(Account),
    Manage,
    ComputerInfo,
}

#[cfg(not(test))]
async fn business(method: &str, args: Value, seconds: u64) -> Result<Value> {
    super::super::call_timeout(Cpu, None, method, args, Duration::from_secs(seconds)).await
}
#[cfg(test)]
async fn business(method: &str, args: Value, _: u64) -> Result<Value> {
    rpc(None, method, args).await
}

async fn profile() -> Result<Account> {
    Account::parse(&business("get_login_info", json!({}), 8).await?)
}

pub(super) async fn read(tx: &watch::Sender<Cache>) -> Result<()> {
    match profile().await {
        Ok(profile) => {
            tx.send_modify(|c| c.more.account = profile);
            Ok(())
        }
        Err(error) => {
            tx.send_modify(|c| {
                c.more.account = Account {
                    status: "暂时无法读取账号信息，请启动小米账号服务后重试".into(),
                    ..Default::default()
                }
            });
            Err(error)
        }
    }
}

#[cfg(not(test))]
static BUSINESS_HOST: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
#[cfg(not(test))]
pub(super) fn shutdown() {
    let child = BUSINESS_HOST.lock().ok().and_then(|mut guard| guard.take());
    if let Some(mut child) = child {
        if child.try_wait().ok().flatten().is_none() {
            let _ = child.kill();
            let _ = child.wait();
            println!("owned business host exited");
        }
    }
}
#[cfg(test)]
pub(super) fn shutdown() {}

#[cfg(not(test))]
async fn ensure_business() -> Result<()> {
    let (pipe, exe) = Cpu.target();
    match ClientOptions::new().open(pipe) {
        Ok(client) => {
            verify(&client, exe)?;
            return Ok(());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("业务管道不可访问"),
    }
    if let Some(mut old) = BUSINESS_HOST.lock().ok().and_then(|mut guard| guard.take()) {
        if old.try_wait().ok().flatten().is_none() {
            let _ = old.kill();
            let _ = old.wait();
        }
    }
    let path = signed_host(exe).await?;
    let mut child = Command::new(&path)
        .current_dir(path.parent().context("runtime directory")?)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x08000000)
        .spawn()?;
    let pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(15);
    let outcome: Result<()> = async {
        loop {
            if let Ok(client) = ClientOptions::new().open(pipe) {
                ensure!(verify(&client, exe)? == pid, "小米账号服务身份已变化");
                return Ok(());
            }
            if child.try_wait()?.is_some() {
                bail!("小米账号服务提前退出");
            }
            ensure!(Instant::now() < deadline, "小米账号服务未就绪");
            sleep(Duration::from_millis(200)).await;
        }
    }
    .await;
    if outcome.is_ok() {
        if let Ok(mut guard) = BUSINESS_HOST.lock() {
            *guard = Some(child);
        }
    } else {
        let _ = child.kill();
        let _ = child.wait();
    }
    outcome
}
#[cfg(test)]
async fn ensure_business() -> Result<()> {
    Ok(())
}

fn open_management() -> Result<()> {
    #[cfg(not(test))]
    Command::new(r"C:\Windows\explorer.exe")
        .arg("https://account.xiaomi.com/")
        .creation_flags(0x08000000)
        .spawn()?;
    Ok(())
}
pub(super) async fn action(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    action: AccountAction,
) -> Result<()> {
    if matches!(action, AccountAction::Manage) {
        return open_management();
    }
    if matches!(action, AccountAction::ComputerInfo) {
        let info = business("get_cpu_basic_info", json!({}), 8).await?;
        let data = format!(
            "{} · {}",
            label(&info, &["cpu_name"], "CPU"),
            label(&info, &["core_count"], "核心数未知")
        );
        note(tx, data);
        return Ok(());
    }
    if matches!(action, AccountAction::Login) {
        let mut armed = false;
        tx.send_if_modified(|c| {
            if c.more.account.busy {
                return false;
            }
            c.more.account.busy = true;
            armed = true;
            true
        });
        ensure!(armed, "账号操作已在进行");
        let task_tx = tx.clone();
        tokio::spawn(async move {
            let result: Result<()> = async {
                ensure_business().await?;
                ensure!(profile().await?.logged_in == Some(false), "当前账号已登录");
                note(&task_tx, "请在小米官方登录窗口完成登录");
                business("request_login", json!({}), 180).await?;
                read(&task_tx).await?;
                ensure!(
                    task_tx.borrow().more.account.logged_in == Some(true),
                    "尚未完成登录"
                );
                note(&task_tx, "已登录小米账号");
                Ok(())
            }
            .await;
            task_tx.send_modify(|c| c.more.account.busy = false);
            if let Err(error) = result {
                super::report_failure(&task_tx, &error);
            }
        });
        return Ok(());
    }
    tx.send_modify(|c| c.more.account.busy = true);
    let result: Result<()> = async {
        match action {
            AccountAction::StartBusiness => ensure_business().await?,
            AccountAction::Login => {}
            AccountAction::Logout(expected) => {
                let owner = require_owner(owner)?;
                let current = profile().await?;
                ensure!(
                    current.logged_in == Some(true)
                        && current.id.is_some()
                        && current.id == expected.id,
                    "账号已变化，请刷新"
                );
                let idle = tx.borrow().locally_idle();
                ensure!(
                    idle && inspect_idle(Some(owner)).await?,
                    "请先结束传输和设备协同"
                );
                business("request_logout", json!({}), 8).await?;
                ensure!(profile().await?.logged_in == Some(false), "退出登录未确认");
                tx.send_modify(|c| {
                    c.catalog = None;
                    c.connections = None;
                    c.catalog_revision += 1;
                    c.revision += 1;
                    if let Some(pending) = &c.pending_send {
                        pending.send_replace(None);
                    }
                    c.tools = Tools::default();
                    c.controls = Controls::default();
                    c.levels = battery::Levels::default();
                    c.more = MoreState::default();
                });
            }
            _ => {}
        }
        read(tx).await?;
        Ok(())
    }
    .await;
    tx.send_modify(|c| c.more.account.busy = false);
    result
}

fn matches_pin(value: &Value, id: &str) -> bool {
    ["deviceId", "id", "idhash", "idHash", "devId"]
        .iter()
        .filter_map(|key| string(&value[*key]))
        .any(|value| value.eq_ignore_ascii_case(id))
}
pub(super) fn pin_list(data: &Value) -> Option<(String, &[Value])> {
    let current = string(&data["currentAccountId"])?;
    let mut accounts = data["accounts"]
        .as_array()?
        .iter()
        .filter(|a| string(&a["accountId"]).as_ref() == Some(&current));
    let devices = accounts.next()?["devices"].as_array()?;
    if accounts.next().is_some() || devices.len() > 50 || devices.iter().any(|d| id(d).is_none()) {
        return None;
    }
    Some((current, devices))
}

pub(super) async fn read_pins(owner: u32, tx: &watch::Sender<Cache>) -> Result<String> {
    let data = rpc(
        Some(owner),
        "smartshare.devicepin.getPinnedDevices",
        json!({}),
    )
    .await?;
    let (account, _) = pin_list(&data).context("无法核对置顶列表，请刷新重试")?;
    tx.send_if_modified(|c| c.more.apply_pins(&data));
    Ok(account)
}
pub(super) async fn set_pinned(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    id: String,
    pinned: bool,
) -> Result<()> {
    let owner = require_owner(owner)?;
    let previous = tx.borrow().more.pin_account.clone();
    let account = read_pins(owner, tx).await?;
    ensure!(
        previous.is_none_or(|old| old == account),
        "账号已变化，请重新选择"
    );
    {
        let c = tx.borrow();
        let view = View::from_cache(&c, true, false);
        let mut rows = view
            .devices
            .iter()
            .filter(|d| d.pin_id.eq_ignore_ascii_case(&id));
        let row = rows.next().context("设备已变化，请刷新")?;
        ensure!(
            !id.is_empty()
                && rows.next().is_none()
                && c.more.pinned.iter().filter(|d| matches_pin(d, &id)).count()
                    == usize::from(row.pinned),
            "设备标识冲突，请刷新"
        );
        if row.pinned == pinned {
            drop(c);
            note(tx, "置顶状态已是最新");
            return Ok(());
        }
    }
    rpc(
        Some(owner),
        "smartshare.devicepin.setDevicePinned",
        json!({"deviceId":id,"pinned":pinned}),
    )
    .await?;
    ensure!(
        read_pins(owner, tx).await? == account,
        "账号已变化，请重新核对置顶状态"
    );
    let matches = tx
        .borrow()
        .more
        .pinned
        .iter()
        .filter(|item| matches_pin(item, &id))
        .count();
    ensure!(matches == usize::from(pinned), "置顶状态未确认");
    note(
        tx,
        if pinned {
            "已置顶设备"
        } else {
            "已取消置顶"
        },
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_state_parsing_omits_id_from_display() {
        let account =
            Account::parse(&json!({"is_login":"1","user_id":"123","user_name":"用户"})).unwrap();
        assert_eq!(account.logged_in, Some(true));
        assert_eq!(account.name.as_deref(), Some("用户"));
        let account = Account::parse(&json!({"is_login":0})).unwrap();
        assert_eq!(account.logged_in, Some(false));
    }
    #[test]
    fn pinned_devices_parse_current_account() {
        let mut more = MoreState::default();
        let data = json!({
            "currentAccountId":"a2",
            "accounts":[
                {"accountId":"a1","devices":[{"deviceId":"old"}]},
                {"accountId":"a2","devices":[{"deviceId":"P"}]}
            ]
        });
        assert!(more.apply_pins(&data));
        assert_eq!(more.pinned.len(), 1);
        assert_eq!(more.pinned[0]["deviceId"], "P");
        assert!(!more.apply_pins(&data));
        assert!(!more.apply_pins(&json!({"currentAccountId":"a2"})));
    }
    #[tokio::test]
    async fn pinned_devices_skip_repeat_writes_and_reject_incomplete_readback() {
        let mut c = Cache::default();
        c.update(
            LIST,
            &json!({"devicesAreCached":false,"devices":[{"deviceId":"P"}]}),
            0,
        )
        .unwrap();
        let tx = watch::channel(c).0;
        let get = "smartshare.devicepin.getPinnedDevices";
        let set = "smartshare.devicepin.setDevicePinned";
        let pins = json!({"currentAccountId":"a","accounts":[{"accountId":"a","devices":[{"deviceId":"P"}]}]});
        REPLIES.with_borrow_mut(|r| {
            r.insert(get.into(), pins.clone());
        });
        SENT.with_borrow_mut(Vec::clear);
        set_pinned(Some(7), &tx, "P".into(), true).await.unwrap();
        assert!(SENT.with_borrow(|s| s.iter().all(|(m, _)| m != set)));
        REPLIES.with_borrow_mut(|r| {
            r.insert(
                get.into(),
                json!({"currentAccountId":"a","accounts":[{"accountId":"a"}]}),
            );
        });
        assert!(set_pinned(Some(7), &tx, "P".into(), false).await.is_err());
        assert_eq!(tx.borrow().more.pinned.len(), 1);
        assert!(SENT.with_borrow(|s| s.iter().all(|(m, _)| m != set)));
        REPLIES.with_borrow_mut(|r| {
            r.insert(
                get.into(),
                json!({"currentAccountId":"b","accounts":[{"accountId":"b","devices":[]}]}),
            );
        });
        assert!(set_pinned(Some(7), &tx, "P".into(), true).await.is_err());
        assert!(tx.borrow().more.pinned.is_empty());
        assert!(SENT.with_borrow(|s| s.iter().all(|(m, _)| m != set)));
        REPLIES.with_borrow_mut(|r| {
            r.insert(get.into(), pins);
        });
        read_pins(7, &tx).await.unwrap();
        handle(Some(7), &tx, MoreRequest::PinDevice("P".into(), false)).await;
        assert!(!tx.borrow().more.pin_busy);
        assert!(tx.borrow().more.note.contains("置顶状态未确认"));
        assert_eq!(
            SENT.with_borrow(|s| s.iter().filter(|(m, _)| m == set).count()),
            1
        );
        tx.send_modify(|c| {
            c.update(
                CHANGED,
                &json!({"devices":[{"deviceId":"P"},{"deviceId":"p"}]}),
                0,
            )
            .unwrap();
        });
        assert!(set_pinned(Some(7), &tx, "P".into(), false).await.is_err());
        assert_eq!(
            SENT.with_borrow(|s| s.iter().filter(|(m, _)| m == set).count()),
            1
        );
    }

    #[tokio::test]
    async fn login_does_not_block_worker_and_releases_busy() {
        let (tx, _) = watch::channel(Cache::default());
        action(None, &tx, AccountAction::Login).await.unwrap();
        assert!(tx.borrow().more.account.busy);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!tx.borrow().more.account.busy);
        assert!(!tx.borrow().more.note.is_empty());
    }
}
