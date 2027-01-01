use super::*;

// Tool tests use a deterministic transport and never touch real device pipes.
#[cfg(test)]
thread_local! {
 static CALLS:std::cell::RefCell<Vec<(String,Value)>>=const{std::cell::RefCell::new(Vec::new())};
 static TASK_STATUS:std::cell::RefCell<Option<Value>>=const{std::cell::RefCell::new(None)};
 static DISCOVERY:std::cell::Cell<u8>=const{std::cell::Cell::new(1)};
 static FOLDER:std::cell::RefCell<String>=const{std::cell::RefCell::new(String::new())};
 static RECEIVER:std::cell::RefCell<String>=const{std::cell::RefCell::new(String::new())};
 static FAIL:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
 static LOST_REPLY:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
#[cfg(test)]
async fn guarded_call(
    _: Query,
    pid: Option<u32>,
    method: &str,
    params: Value,
    _: Duration,
    allowed: impl FnOnce() -> bool,
) -> Result<Value> {
    if FAIL.get() {
        bail!("mock pipe open failure");
    }
    ensure!(allowed(), "mock call cancelled");
    rpc(pid, method, params).await
}
#[cfg(test)]
async fn rpc(_: Option<u32>, method: &str, params: Value) -> Result<Value> {
    CALLS.with_borrow_mut(|calls| calls.push((method.into(), params.clone())));
    if method == "smartshare.midrop.createSendTask" && LOST_REPLY.get() {
        bail!("mock lost reply");
    }
    Ok(match method {
        NEARBY => {
            tokio::task::yield_now().await;
            json!({"devices":[{"id":"123","name":"测试手机"},{"id":7,"name":"离线","offline":true}]})
        }
        STATUS => TASK_STATUS
            .with_borrow(|status| status.clone().unwrap_or_else(|| json!({"statuses":[]}))),
        DISCOVERY_STATUS => json!({"status":DISCOVERY.get()}),
        "smartshare.midrop.switchDeviceDiscoveryStatus" => {
            DISCOVERY.set(if params["controlCenterStatus"] == true {
                2
            } else if params["settingPageStatus"] == true {
                1
            } else {
                0
            });
            json!({})
        }
        DOWNLOAD_FOLDER => FOLDER.with_borrow(|folder| json!({"downloadFolder":folder})),
        "smartshare.midrop.setDownloadFolder" => {
            FOLDER.with_borrow_mut(|folder| {
                *folder = params["downloadFolder"].as_str().unwrap().into()
            });
            json!({})
        }
        "smartshare.midrop.getDeviceName" => {
            RECEIVER.with_borrow(|name| json!({"deviceName":name}))
        }
        "smartshare.midrop.setDeviceName" => {
            if let Some(name) = params["deviceName"].as_str() {
                RECEIVER.with_borrow_mut(|current| *current = name.into());
            }
            json!({})
        }
        "smartshare.relayBox.clipboardSync.getSwitch" => json!({"enabled":true}),
        _ => json!({}),
    })
}
use std::path::PathBuf;

const NEARBY: &str = "smartshare.midrop.getCachedDeviceList";
const STATUS: &str = "smartshare.midrop.task.status.get";
const CANCEL_PENDING: &str = "已提交取消请求，等待任务状态更新";
const DISCOVERY_STATUS: &str = "smartshare.midrop.getDeviceDiscoveryStatus";
const DOWNLOAD_FOLDER: &str = "smartshare.midrop.getDownloadFolder";
const SHOW: &str = "smartshare.relayBox.clipboardSync.showClipboardList";
const CLIP: &str = "smartshare.relayBox.event.clipboardSync";
#[derive(Clone, Debug, PartialEq)]
pub struct ReceivedFile {
    pub device: String,
    pub task: i32,
    pub name: String,
    pub at: Instant,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub id: u32,
    pub name: String,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Clip {
    pub image: Option<std::sync::Arc<gpui::Image>>,
    pub icons: Vec<String>,
    device: String,
    seq: i32,
    pub source: String,
    pub preview: String,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Incoming {
    device: String,
    task: i32,
    nonce: i32,
    channel: i32,
    pub sender: String,
    pub count: u32,
    pub files: Vec<String>,
    received: Instant,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct TransferId {
    device: String,
    task: i32,
    direction: Option<i32>,
    nonce: Option<i32>,
}

#[derive(Clone)]
struct StagedArchive {
    path: PathBuf,
    device: String,
    task: Option<i32>,
    nonce: Option<i32>,
    submitted: Instant,
    complete: bool,
}

impl TransferId {
    // cancelTask cannot distinguish direction or nonce.
    fn same_cancel_key(&self, other: &Self) -> bool {
        self.device == other.device && self.task == other.task
    }

    fn matches_progress(&self, key: &Self) -> bool {
        self.device == key.device
            && self.task == key.task
            && key.direction.is_none_or(|v| Some(v) == self.direction)
            && key.nonce.is_none_or(|v| Some(v) == self.nonce)
    }

    fn parse(status: &Value) -> Option<Self> {
        let device = text(&status["deviceId"])?.parse::<u32>().ok()?.to_string();
        let task = text(&status["taskId"])?.parse::<i32>().ok()?;
        if task <= 0 {
            return None;
        }
        let direction = text(&status["type"])
            .or_else(|| text(&status["task"]["taskType"]))
            .and_then(|v| v.parse().ok());
        let nonce = text(&status["task"]["nounce"]).and_then(|v| v.parse().ok());
        Some(Self {
            device,
            task,
            direction,
            nonce,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferTask {
    id: Option<TransferId>,
    peers: std::sync::Arc<[TransferId]>,
    pub label: String,
    pub heading: String,
    pub status: &'static str,
    pub failed: bool,
    pub progress: Option<(u64, u64)>,
    pub active: bool,
    pub cancelling: bool,
    pub finished: bool,
}

impl TransferTask {
    fn owns_progress(&self, key: &TransferId) -> bool {
        self.active
            && self.id.as_ref().is_some_and(|id| id.matches_progress(key))
            && self
                .peers
                .iter()
                .filter(|id| id.matches_progress(key))
                .nth(1)
                .is_none()
    }

    pub fn removable(&self) -> bool {
        self.finished && self.id.is_some()
    }
    pub fn can_cancel(&self) -> bool {
        self.active
            && !self.cancelling
            && self.id.as_ref().is_some_and(|id| {
                self.peers
                    .iter()
                    .filter(|peer| peer.same_cancel_key(id))
                    .nth(1)
                    .is_none()
            })
    }
    pub fn percent(&self) -> Option<u8> {
        self.progress
            .filter(|(_, total)| *total > 0)
            .map(|(current, total)| (100u128 * current.min(total) as u128 / total as u128) as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiveScope {
    Off,
    Account,
    Everyone,
}
impl ReceiveScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "关闭接收",
            Self::Account => "仅同账号",
            Self::Everyone => "所有人",
        }
    }
    fn parse(value: &Value) -> Option<Self> {
        match text(&value["status"])?.as_str() {
            "0" => Some(Self::Off),
            "1" => Some(Self::Account),
            "2" => Some(Self::Everyone),
            _ => None,
        }
    }
    fn args(self) -> Value {
        json!({"controlCenterStatus":self==Self::Everyone,"settingPageStatus":self!=Self::Off})
    }
}
impl Incoming {
    fn expired(&self) -> bool {
        self.received.elapsed() >= Duration::from_secs(120)
    }
    fn same_request(&self, other: &Self) -> bool {
        self.device == other.device
            && self.task == other.task
            && self.nonce == other.nonce
            && self.channel == other.channel
            && self.count == other.count
    }
    fn parse(v: &Value) -> Option<Self> {
        let device = text(&v["deviceId"])?;
        let task = i32::try_from(v["taskId"].as_i64()?).ok()?;
        let count = u32::try_from(v["fileCount"].as_u64()?).ok()?;
        if device.is_empty() || task <= 0 || count == 0 {
            return None;
        }
        Some(Self {
            device,
            task,
            count,
            nonce: v["nounce"].as_i64()?.try_into().ok()?,
            channel: v["channel"].as_i64()?.try_into().ok()?,
            sender: v["deviceName"]
                .as_str()
                .unwrap_or("附近设备")
                .chars()
                .take(64)
                .collect(),
            files: v["files"]
                .as_array()
                .into_iter()
                .flatten()
                .take(10)
                .filter_map(|f| {
                    f["fileName"]
                        .as_str()
                        .map(|s| s.chars().take(160).collect())
                })
                .collect(),
            received: Instant::now(),
        })
    }
    fn args(&self, accept: bool) -> Value {
        let mut args = json!({"deviceId":self.device,"taskId":self.task});
        if accept {
            args["fileCount"] = json!(self.count);
            args["nounce"] = json!(self.nonce);
            args["channel"] = json!(self.channel);
        }
        args
    }
}
#[derive(Clone, Copy, Default, PartialEq)]
enum ClipLoad {
    #[default]
    Idle,
    Checking,
    Dirty,
    Waiting(Instant),
    Empty,
    Timeout,
    Failed,
}

#[derive(Clone, Default)]
pub struct Tools {
    pub incoming: Vec<Incoming>,
    pub targets: Vec<Target>,
    pub tasks: Vec<TransferTask>,
    pub unsent: Option<std::sync::Arc<[PathBuf]>>,
    pub preparing_send: bool,
    preparation: Option<std::sync::Arc<archive::Preparation>>,
    active_transfers: bool,
    check_idle_after: Option<Instant>,
    pub receive_scope: Option<ReceiveScope>,
    pub download_folder: Option<String>,
    pub receiver_name: Option<String>,
    pub receiver_note: String,
    pub receiver_loading: bool,
    pub clips: Vec<Clip>,
    pub received: Option<ReceivedFile>,
    pub share_note: String,
    pub clip_note: String,
    pub share_open: bool,
    receiver_open: bool,
    pub clip_open: bool,
    pub(super) dirty: bool,
    near_revision: u64,
    discovery_retry: Option<(Instant, u8)>,
    clip_load: ClipLoad,
    seen_requests: Vec<Incoming>,
    incoming_revision: u64,
    cancelling: std::collections::HashMap<TransferId, Instant>,
    hidden_tasks: std::collections::HashSet<TransferId>,
    staged: Vec<StagedArchive>,
    submissions: std::collections::HashMap<String, usize>,
}
#[derive(Clone)]
pub enum Request {
    Receiver(bool),
    Share,
    Clipboard,
    Close,
    Send(Target, std::sync::Arc<[PathBuf]>),
    DismissUnsent(std::sync::Arc<[PathBuf]>),
    HideTask(TransferTask),
    Copy(Clip),
    Paste(Clip, PasteTarget, Instant),
    DeleteClip(Clip),
    OpenReceived(ReceivedFile),
    Answer(Incoming, bool),
    Cancel(TransferTask),
    SetScope(ReceiveScope, ReceiveScope),
    SetDownloadFolder(String, PathBuf),
    SetReceiverName { previous: String, requested: String },
    OpenDownloadFolder,
}
fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn targets(v: &Value) -> Result<Vec<Target>> {
    Ok(v["devices"]
        .as_array()
        .context("missing targets")?
        .iter()
        .filter(|d| d["offline"] != true)
        .filter_map(|d| {
            let id = text(&d["id"])?.parse().ok()?;
            let name = d["name"].as_str()?.trim().to_owned();
            (!name.is_empty()).then_some(Target { id, name })
        })
        .collect())
}
fn thumbnail(value: &Value) -> Option<std::sync::Arc<gpui::Image>> {
    use base64::prelude::*;
    let data = value.as_str()?;
    if data.is_empty() || data.len() > 1_048_576 {
        return None;
    }
    let bytes = BASE64_STANDARD.decode(data).ok()?;
    let format = match image::guess_format(&bytes).ok()? {
        image::ImageFormat::Jpeg => gpui::ImageFormat::Jpeg,
        image::ImageFormat::Png => gpui::ImageFormat::Png,
        _ => return None,
    };
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if w == 0 || h == 0 || w > 1024 || h > 1024 || w * h > 512 * 512 {
        return None;
    }
    Some(std::sync::Arc::new(gpui::Image::from_bytes(format, bytes)))
}
fn file_icon(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" => "🖼",
        "mov" | "mp4" | "mkv" | "avi" | "webm" => "🎬",
        "mp3" | "wav" | "flac" | "aac" => "🎵",
        "zip" | "rar" | "7z" | "tar" => "📦",
        "xlsx" | "xls" | "csv" => "📊",
        _ => "📄",
    }
}
fn clips(v: &Value) -> Vec<Clip> {
    v["list"]
        .as_array()
        .into_iter()
        .flatten()
        .take(20)
        .filter_map(|d| {
            let items = d["thumbnailData"].as_array()?;
            if items.is_empty() {
                return None;
            }
            let mut names = Vec::new();
            let mut icons = Vec::new();
            let mut count = 0;
            let mut plain = None;
            let mut rich = None;
            let mut picture = None;
            for item in items {
                match text(&item["dataType"]).as_deref() {
                    Some(kind @ ("1" | "2")) => {
                        let name = if kind == "1" {
                            "图片"
                        } else {
                            item["fileName"]
                                .as_str()
                                .and_then(|s| s.rsplit(['/', '\\']).next())
                                .filter(|s| !s.is_empty())
                                .unwrap_or("文件")
                        };
                        let icon = if kind == "1" { "🖼" } else { file_icon(name) };
                        if count == 0 && matches!(icon, "🖼" | "🎬") {
                            picture = thumbnail(&item["transferData"])
                        }
                        if icons.len() < 3 {
                            icons.push(icon.to_owned())
                        }
                        if names.len() < 2 {
                            names.push(name.chars().take(30).collect::<String>())
                        }
                        count += 1;
                    }
                    Some(kind @ ("3" | "4")) => {
                        if let Some(value) = item["transferData"].as_str().filter(|v| !v.is_empty())
                        {
                            let field = if kind == "3" { &mut plain } else { &mut rich };
                            if field.is_none() {
                                let mut preview: String = value.chars().take(79).collect();
                                if item["isCompleteData"] == false || value.len() > preview.len() {
                                    preview.push('…')
                                }
                                *field = Some(preview);
                            }
                        }
                    }
                    _ => {}
                }
            }
            let preview = plain.or(rich).unwrap_or_else(|| match count {
                0 => "剪贴板内容".to_owned(),
                1 => names.join("、"),
                _ => format!("{} · 共 {count} 项", names.join("、")),
            });
            Some(Clip {
                image: picture,
                icons,
                seq: d["seqId"].as_i64()?.try_into().ok()?,
                device: d["deviceId"].as_str()?.to_owned(),
                source: d["deviceName"]
                    .as_str()
                    .unwrap_or("其他设备")
                    .chars()
                    .take(48)
                    .collect(),
                preview: preview
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect(),
            })
        })
        .collect()
}
fn task_state(row: &Value) -> usize {
    usize::from(transfer_state(&row["state"]).unwrap_or(99))
}

fn active_task(state: usize, id: Option<&TransferId>) -> bool {
    state <= 5 && !(state == 2 && id.is_some_and(|id| id.direction == Some(1)))
}

fn task_rows(status: &Value, progress: &Value) -> Vec<TransferTask> {
    let labels = [
        "排队中",
        "创建热点",
        "等待接收",
        "连接中",
        "接收中",
        "发送中",
        "失败",
        "连接超时",
        "已取消",
        "对方取消",
        "中止",
        "已拒绝",
        "完成",
    ];
    let all = status["statuses"].as_array().into_iter().flatten();
    let peers: std::sync::Arc<[TransferId]> = all
        .clone()
        .filter(|s| !transfer_finished(s))
        .filter_map(TransferId::parse)
        .collect();
    let rows = all.filter(|s| s["event"] != "taskArrived");
    rows.clone()
        .filter(|s| task_state(s) <= 5)
        .chain(
            rows.clone()
                .filter(|s| transfer_state(&s["state"]).is_none()),
        )
        .chain(rows.filter(|s| transfer_finished(s)))
        .take(30)
        .map(|s| {
            let state = task_state(s);
            let status = labels.get(state).copied().unwrap_or("状态未同步");
            let id = TransferId::parse(s);
            let name = s["task"]["deviceName"].as_str().unwrap_or("互传任务");
            let direction = match id.as_ref().and_then(|id| id.direction) {
                Some(0) => "发送至 ",
                Some(1) => "来自 ",
                _ => "",
            };
            let heading = format!("{direction}{name}");
            let row = format!("{heading} · {status}");
            let active = active_task(state, id.as_ref());
            let finished = transfer_finished(s);
            let mut task = TransferTask {
                id,
                peers: peers.clone(),
                label: row,
                heading,
                status,
                failed: finished && state != 12,
                progress: None,
                active,
                finished,
                cancelling: false,
            };
            if active {
                let mut matches = progress["progresses"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|p| TransferId::parse(p).is_some_and(|key| task.owns_progress(&key)));
                if let Some(p) = matches.next()
                    && matches.next().is_none()
                    && let (Some(n), Some(total)) =
                        (p["currentProgress"].as_u64(), p["totalProgress"].as_u64())
                    && total > 0
                {
                    task.progress = Some((n.min(total), total));
                }
            }
            task
        })
        .collect()
}
impl Tools {
    pub fn cancelling_preparation(&self) -> bool {
        self.preparation
            .as_ref()
            .is_some_and(|flag| flag.cancelled())
    }
    pub fn preparation_cancel(&self) -> Option<impl Fn() -> bool + use<>> {
        let flag = self.preparation.clone()?;
        if !flag.is_open() {
            return None;
        }
        Some(move || flag.cancel())
    }
    fn await_transfer_status(&mut self) {
        // A submission can precede its first status row by several polling cycles.
        self.active_transfers = true;
        self.check_idle_after = Some(Instant::now() + Duration::from_secs(5));
    }

    pub fn can_answer(&self, item: &Incoming) -> bool {
        !item.expired() && self.incoming.contains(item)
    }

    pub fn clip_loading(&self) -> bool {
        matches!(
            self.clip_load,
            ClipLoad::Checking | ClipLoad::Dirty | ClipLoad::Waiting(_)
        )
    }

    pub fn clip_heading(&self) -> &'static str {
        match self.clip_load {
            ClipLoad::Checking => "正在检查剪贴板同步",
            ClipLoad::Dirty | ClipLoad::Waiting(_) => "正在读取跨设备记录",
            ClipLoad::Empty => "暂无剪贴板记录",
            ClipLoad::Timeout => "读取剪贴板超时",
            ClipLoad::Failed => "无法读取剪贴板",
            ClipLoad::Idle => "跨设备剪贴板",
        }
    }

    pub fn can_use_clip(&self, clip: &Clip) -> bool {
        self.clip_open && !self.clip_loading() && self.clips.contains(clip)
    }

    pub fn transfers_busy(&self) -> bool {
        self.preparing_send
            || self.active_transfers
            || !self.incoming.is_empty()
            || !self.cancelling.is_empty()
    }

    fn record_received(&mut self, device: String, task: i32, name: String) {
        if self.received.as_ref().is_some_and(|row| {
            row.device.eq_ignore_ascii_case(&device) && row.task == task && row.name == name
        }) {
            return;
        }
        self.received = Some(ReceivedFile {
            device,
            task,
            name,
            at: Instant::now(),
        });
    }
    fn update_staged(&mut self, value: &Value, terminal: bool) {
        let task = value.get("task").filter(|v| v.is_object()).unwrap_or(value);
        let device = text(&task["deviceId"]).or_else(|| text(&value["deviceId"]));
        let Some(number) = text(&task["taskId"])
            .or_else(|| text(&value["taskId"]))
            .and_then(|n| n.parse::<i32>().ok())
            .filter(|n| *n > 0)
        else {
            return;
        };
        let nonce = text(&task["nounce"])
            .or_else(|| text(&value["nounce"]))
            .and_then(|n| n.parse::<i32>().ok());
        if value["receive"] == true
            || text(&value["type"])
                .or_else(|| text(&task["taskType"]))
                .as_deref()
                == Some("1")
        {
            return;
        }
        let source = task["files"]
            .as_array()
            .filter(|files| files.len() == 1)
            .and_then(|files| files[0]["fileName"].as_str());
        for archive in &mut self.staged {
            if device.as_deref() != Some(archive.device.as_str())
                || archive.task.is_some_and(|id| id != number)
                || archive
                    .nonce
                    .is_some_and(|old| nonce.is_some_and(|new| old != new))
            {
                continue;
            }
            let named = source.is_some_and(|source| {
                archive
                    .path
                    .to_str()
                    .is_some_and(|path| path.eq_ignore_ascii_case(source))
                    || archive
                        .path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case(source))
            });
            if named {
                archive.task = Some(number);
                archive.nonce = nonce.or(archive.nonce);
            } else if task.get("files").is_some()
                || archive.task != Some(number)
                || archive.nonce.is_none()
            {
                continue;
            }
            if terminal && archive.nonce == nonce {
                archive.complete = true;
            }
        }
    }
    fn suppress(&mut self, item: Incoming) {
        self.seen_requests.retain(|old| !old.same_request(&item));
        self.seen_requests.insert(0, item);
        self.seen_requests.truncate(64);
    }

    fn add_incoming(&mut self, item: Incoming) -> bool {
        if self
            .seen_requests
            .iter()
            .chain(&self.incoming)
            .any(|old| old.same_request(&item))
        {
            return false;
        }
        self.remove_incoming(|old| old.device == item.device && old.task == item.task);
        self.incoming.insert(0, item);
        if self.incoming.len() > 16 {
            if let Some(old) = self.incoming.pop() {
                self.suppress(old);
            }
        }
        self.incoming_revision += 1;
        true
    }

    fn remove_incoming(&mut self, mut predicate: impl FnMut(&Incoming) -> bool) -> bool {
        let removed: Vec<_> = self
            .incoming
            .extract_if(.., |item| predicate(item))
            .collect();
        let changed = !removed.is_empty();
        for item in removed {
            self.suppress(item);
        }
        if changed {
            self.incoming_revision += 1;
        }
        changed
    }

    fn reconcile_incoming(&mut self, status: &Value) {
        for row in status["statuses"].as_array().into_iter().flatten() {
            let Some(id) = TransferId::parse(row) else {
                continue;
            };
            let state = transfer_state(&row["state"]);
            if state == Some(2) && id.direction == Some(1) {
                if let Some(item) = Incoming::parse(&row["task"]) {
                    if item.device == id.device && item.task == id.task {
                        self.add_incoming(item);
                    }
                }
            } else if state.is_some() && state != Some(2) {
                self.remove_incoming(|item| {
                    item.device == id.device
                        && item.task == id.task
                        && id.nonce.is_none_or(|nonce| nonce == item.nonce)
                });
            }
        }
    }

    pub(super) fn event(&mut self, m: &str, p: &Value) -> bool {
        if self.share_open
            && m == "smartshare.midrop.event.updateProgress"
            && let (Some(key), Some(current), Some(total)) = (
                TransferId::parse(p),
                p["currentProgress"].as_u64(),
                p["totalProgress"].as_u64(),
            )
            && total > 0
        {
            if let Some(row) = self.tasks.iter_mut().find(|t| t.owns_progress(&key)) {
                if row
                    .progress
                    .is_some_and(|(n, size)| size == total && current < n)
                {
                    return false;
                }
                row.progress = Some((current.min(total), total));
                return true;
            }
        }
        if self.share_open
            && matches!(
                m,
                "smartshare.midrop.event.deviceAdded"
                    | "smartshare.midrop.event.deviceUpdated"
                    | "smartshare.midrop.event.deviceRemoved"
            )
        {
            let d = p.get("device").filter(|v| v.is_object()).unwrap_or(p);
            self.near_revision = self.near_revision.wrapping_add(1);
            if let Some(id) = text(&d["id"]).and_then(|id| id.parse::<u32>().ok()) {
                if m.ends_with("deviceRemoved") || d["offline"] == true {
                    self.targets.retain(|t| t.id != id);
                    return true;
                }
                if let Some(name) = d["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    if let Some(t) = self.targets.iter_mut().find(|t| t.id == id) {
                        t.name = name.into()
                    } else {
                        self.targets.push(Target {
                            id,
                            name: name.into(),
                        })
                    }
                    return true;
                }
            }
            self.dirty = true;
            return true;
        }
        if matches!(
            m,
            "smartshare.midrop.event.taskCreated"
                | "smartshare.midrop.event.taskStateChanged"
                | "smartshare.midrop.event.taskSucceeded"
                | "smartshare.midrop.event.taskFailed"
        ) {
            let terminal =
                m.ends_with("taskSucceeded") || m.ends_with("taskFailed") || transfer_finished(p);
            self.update_staged(p, terminal);
        }
        if m == "smartshare.midrop.event.taskSucceeded"
            && let Some((device, task, name)) = received_task(p)
        {
            self.record_received(device, task, name);
        }
        if m == "smartshare.midrop.event.createSendTaskResult" {
            let device = text(&p["deviceId"]);
            let Some(result) = text(&p["result"]).and_then(|v| v.parse::<i64>().ok()) else {
                return false;
            };
            if result == 0 {
                self.update_staged(p, false);
                self.await_transfer_status();
                return true;
            }
            // A device-only failure can be a replay of an earlier send, including a loose file.
            let index = device.and_then(|device| {
                if self.submissions.get(&device) != Some(&1)
                    || p.get("files").is_some()
                    || p.get("task").is_some()
                    || text(&p["taskId"]).as_deref() != Some("0")
                    || text(&p["fileCount"]).as_deref() != Some("1")
                {
                    return None;
                }
                let mut matches = self
                    .staged
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| a.device == device);
                let (i, archive) = matches.next()?;
                (archive.task.is_none() && matches.next().is_none()).then_some(i)
            });
            let removed = index.is_some();
            if let Some(index) = index {
                let entry = self.staged.remove(index);
                let _ = archive::remove(&entry.path);
            }
            if removed || self.share_open {
                self.share_note = "未能创建发送任务，请稍后重试".into();
                self.dirty = self.share_open;
                return true;
            }
            return false;
        }
        if m == "smartshare.midrop.event.hideAllTips"
            || m == "smartshare.midrop.event.notStartedTaskRemoved"
        {
            self.incoming_revision += 1;
            let changed = if m.ends_with("hideAllTips") {
                self.remove_incoming(|_| true)
            } else if let Some(id) = text(&p["device"]["id"]).or_else(|| text(&p["deviceId"])) {
                let task = text(&p["taskId"])
                    .or_else(|| text(&p["task"]["taskId"]))
                    .and_then(|v| v.parse::<i32>().ok());
                self.remove_incoming(|d| d.device == id && task.is_none_or(|task| d.task == task))
            } else {
                false
            };
            self.dirty = self.share_open;
            return changed;
        }
        if m == "smartshare.midrop.event.taskArrived" {
            if let Some(item) = Incoming::parse(&p["task"]) {
                self.dirty = self.share_open;
                return self.add_incoming(item);
            }
        }
        if matches!(
            m,
            "smartshare.midrop.event.taskCreated"
                | "smartshare.midrop.event.taskFailed"
                | "smartshare.midrop.event.taskSucceeded"
                | "smartshare.midrop.event.taskStateChanged"
        ) {
            let task = if p["task"].is_object() { &p["task"] } else { p };
            self.incoming_revision += 1;
            let id = text(&task["deviceId"]);
            let number = text(&task["taskId"]).and_then(|v| v.parse::<i32>().ok());
            let nonce = text(&task["nounce"]).and_then(|v| v.parse::<i32>().ok());
            let state = transfer_state(p.get("state").unwrap_or(&task["state"]));
            let waiting = m.ends_with("taskStateChanged") && (state.is_none() || state == Some(2));
            let changed = !waiting
                && self.remove_incoming(|d| {
                    number == Some(d.task)
                        && id.as_ref() == Some(&d.device)
                        && nonce.is_none_or(|nonce| nonce == d.nonce)
                });
            self.dirty = self.share_open;
            let started = !self.active_transfers
                && !m.ends_with("taskSucceeded")
                && !m.ends_with("taskFailed")
                && state.is_none_or(|s| s <= 5);
            if started || m.ends_with("taskCreated") {
                self.await_transfer_status();
            }
            return changed || started;
        }
        if self.share_open && m.starts_with("smartshare.midrop.event.") {
            self.dirty = true;
            return false;
        }
        if !self.clip_open {
            return false;
        }
        if m == CLIP && p["event_type"] == "data_sync_notify" {
            self.clips.clear();
            self.clip_note = "正在更新…".into();
            self.clip_load = ClipLoad::Dirty;
            return true;
        }
        if m == "smartshare.relayBox.event.clipboardSync.thumbnailDataList" {
            if matches!(self.clip_load, ClipLoad::Dirty | ClipLoad::Checking) {
                return false;
            }
            self.clips = clips(p);
            self.clip_load = if !self.clips.is_empty() {
                ClipLoad::Idle
            } else if p["list"].as_array().is_some_and(Vec::is_empty) {
                ClipLoad::Empty
            } else {
                ClipLoad::Failed
            };
            self.clip_note = match self.clip_load {
                ClipLoad::Empty => "在其他设备上复制内容后，记录会显示在这里。",
                ClipLoad::Failed => "未能识别返回的记录，请刷新重试。",
                _ => "",
            }
            .into();
            return true;
        }
        if m == "smartshare.relayBox.event.clipboardSync.requestResult" {
            let error = p["errorType"].as_i64().unwrap_or(0);
            if error == 0 {
                return false;
            }
            if error == 4 {
                let sequence = p["seqId"].as_i64().and_then(|n| i32::try_from(n).ok());
                let device = p["deviceId"].as_str();
                if sequence.is_some() && device.is_some() {
                    let before = self.clips.len();
                    self.clips.retain(|clip| {
                        Some(clip.seq) != sequence
                            || !device.is_some_and(|d| clip.device.eq_ignore_ascii_case(d))
                    });
                    if before != self.clips.len() {
                        self.clip_note = "剪贴板中的源文件已不存在，请在原设备重新复制".into();
                        return true;
                    }
                }
            }
            self.clip_note = match error {
                1 => "剪贴板接收失败，请在原设备重新复制",
                2 => "剪贴板接收超时，请检查两台设备的连接",
                4 => "剪贴板中的源文件已不存在，请在原设备重新复制",
                5 => "请打开原设备的 Wi-Fi 后重新复制",
                6 => "原设备的剪贴板服务正忙，请稍后再试",
                _ => "无法获取内容，请在源设备重新复制",
            }
            .into();
            return true;
        }
        false
    }
}
fn received_task(value: &Value) -> Option<(String, i32, String)> {
    let task = value.get("task").filter(|v| v.is_object()).unwrap_or(value);
    let direction = text(&value["type"])
        .or_else(|| text(&task["taskType"]))
        .or_else(|| text(&task["type"]));
    if direction.as_deref() != Some("1") {
        return None;
    }
    let state = text(&value["state"])
        .or_else(|| text(&task["state"]))
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(12);
    if state != 12 {
        return None;
    }
    let device = text(&task["deviceId"]).or_else(|| text(&value["deviceId"]))?;
    let task_id = text(&task["taskId"])
        .or_else(|| text(&value["taskId"]))
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|id| *id > 0)?;
    let name = task["files"]
        .as_array()
        .and_then(|files| files.first())
        .and_then(|file| file["fileName"].as_str())
        .unwrap_or("收到的文件")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    Some((device, task_id, name))
}
fn payload(to: &Target, paths: &[PathBuf]) -> Result<Value> {
    ensure!(
        !paths.is_empty()
            && paths
                .iter()
                .all(|p| p.is_absolute() && p.to_str().is_some()),
        "invalid selection"
    );
    let parent = paths[0].parent().context("parent")?;
    ensure!(
        paths.iter().all(|p| p.parent() == Some(parent)),
        "different directories"
    );
    Ok(json!({"deviceId":to.id.to_string(),"files":paths,"selectedParentDir":parent,"type":3}))
}
async fn fetch_tasks(pid: Option<u32>, tx: &watch::Sender<Cache>) {
    let requested = Instant::now();
    let revision = tx.borrow().tools.incoming_revision;
    let status = rpc(pid, STATUS, json!({})).await.and_then(|v| {
        ensure!(v["statuses"].is_array(), "missing tasks");
        Ok(v)
    });
    // The panel only shows 30 rows and clears them on close. Maintenance needs the full snapshot.
    let rows = status.as_ref().ok().and_then(|s| s["statuses"].as_array());
    let active = rows.is_some_and(|rows| rows.iter().any(|row| !transfer_finished(row)));
    let progress = if tx.borrow().tools.share_open
        && rows.is_some_and(|rows| rows.iter().any(|row| task_state(row) <= 5))
    {
        rpc(pid, "smartshare.midrop.task.progress.get", json!({}))
            .await
            .unwrap_or_default()
    } else {
        Value::Null
    };
    tx.send_modify(|c| {
        let t = &mut c.tools;
        const UNAVAILABLE: &str = "传输任务状态尚未同步，请稍候再试";
        let Ok(status) = status else {
            t.active_transfers = true;
            t.share_note = UNAVAILABLE.into();
            return;
        };
        if t.share_note == UNAVAILABLE {
            t.share_note.clear();
        }
        if revision == t.incoming_revision {
            t.active_transfers = active || t.check_idle_after.is_some_and(|at| requested < at);
            t.reconcile_incoming(&status);
        } else {
            t.active_transfers |= active;
        }
        for row in status["statuses"].as_array().into_iter().flatten() {
            t.update_staged(row, transfer_finished(row));
        }
        // Only expire missing submissions after a successful status read.
        // A still-active task renews its lease even if no progress event arrived.
        for staged in t.staged.iter_mut().filter(|a| !a.complete) {
            let active = status["statuses"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| {
                    !transfer_finished(row)
                        && TransferId::parse(row).is_some_and(|id| {
                            id.direction != Some(1)
                                && id.device == staged.device
                                && staged.task.is_none_or(|n| n == id.task)
                                && staged
                                    .nonce
                                    .is_none_or(|n| id.nonce.is_none_or(|other| other == n))
                        })
                });
            if active {
                staged.submitted = Instant::now()
            } else if staged.submitted.elapsed() >= Duration::from_secs(30 * 60) {
                staged.complete = true
            }
        }
        let mut tasks = task_rows(&status, &progress);
        t.hidden_tasks.retain(|id| {
            tasks
                .iter()
                .any(|row| row.finished && row.id.as_ref() == Some(id))
        });
        tasks.retain(|row| {
            !row.finished
                || row
                    .id
                    .as_ref()
                    .is_none_or(|id| !t.hidden_tasks.contains(id))
        });
        let mut expired = false;
        t.cancelling.retain(|id, time| {
            let active = status["statuses"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| {
                    active_task(task_state(row), Some(id))
                        && TransferId::parse(row).as_ref() == Some(id)
                });
            let pending = time.elapsed() < Duration::from_secs(15);
            expired |= active && !pending;
            active && pending
        });
        if t.share_note == CANCEL_PENDING && t.cancelling.is_empty() {
            t.share_note = if expired {
                "未确认取消，请核对任务状态后重试".into()
            } else {
                String::new()
            };
        }
        for task in &mut tasks {
            if task.id.as_ref().is_some_and(|id| task.owns_progress(id))
                && let Some(previous) = t.tasks.iter().find(|old| old.id == task.id && old.active)
                && let Some(progress) = previous.progress
                && task
                    .progress
                    .is_none_or(|(n, total)| total == progress.1 && n < progress.0)
            {
                task.progress = Some(progress);
            }
            task.cancelling = task
                .id
                .as_ref()
                .is_some_and(|id| t.cancelling.contains_key(id));
        }
        let mut latest: Option<(String, i32, String)> = None;
        for row in status["statuses"].as_array().into_iter().flatten() {
            if let Some((device, task, name)) = received_task(row)
                && latest.as_ref().is_none_or(|(_, old, _)| task > *old)
            {
                latest = Some((device, task, name));
            }
        }
        if let Some((device, task, name)) = latest {
            t.record_received(device, task, name);
        }
        t.tasks = tasks;
    });
}

// The RPC pipe can accept connections before individual modules are ready.
// Only retry idempotent reads, never actions or settings writes.
async fn read_field(pid: Option<u32>, method: &'static str, field: &str) -> Result<Value> {
    let first = rpc(pid, method, json!({})).await;
    if first.as_ref().is_ok_and(|v| !v[field].is_null()) {
        return first;
    }
    sleep(Duration::from_millis(450)).await;
    rpc(pid, method, json!({})).await
}

async fn read_receiver_name(pid: Option<u32>) -> Option<String> {
    let data = read_field(pid, "smartshare.midrop.getDeviceName", "deviceName")
        .await
        .ok()?;
    let name = data["deviceName"].as_str()?.trim();
    (!name.is_empty() && name.chars().count() <= 128 && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

async fn read_receiver(pid: Option<u32>, tx: &watch::Sender<Cache>) {
    tx.send_modify(|c| c.tools.receiver_loading = true);
    let (scope, folder, name) = tokio::join!(
        read_field(pid, DISCOVERY_STATUS, "status"),
        read_field(pid, DOWNLOAD_FOLDER, "downloadFolder"),
        read_receiver_name(pid)
    );
    tx.send_modify(|c| {
        c.tools.receiver_loading = false;
        c.tools.receive_scope = scope.ok().and_then(|v| ReceiveScope::parse(&v));
        c.tools.download_folder = folder
            .ok()
            .and_then(|v| v["downloadFolder"].as_str().map(str::to_owned));
        c.tools.receiver_name = name;
        c.tools.receiver_note =
            if c.tools.receive_scope.is_none() || c.tools.download_folder.is_none() {
                "部分接收设置尚未读取，请重试刷新".into()
            } else if c.tools.receiver_name.is_none() {
                "尚未读取到接收名称，可重试刷新".into()
            } else {
                String::new()
            };
    });
}

async fn fetch_share(pid: Option<u32>, tx: &watch::Sender<Cache>, manual: bool) {
    let revision = tx.borrow().tools.near_revision;
    let ((), (), ()) = tokio::join!(
        async {
            let near = rpc(pid, NEARBY, json!({})).await;
            let near = near.and_then(|v| targets(&v));
            tx.send_modify(|c| {
                if revision != c.tools.near_revision {
                    c.tools.dirty = true;
                    return;
                }
                if c.tools.share_note == "正在查找接收方…"
                    || c.tools.share_note == "获取接收方失败，请检查互传开关"
                {
                    c.tools.share_note.clear();
                }
                if near.is_err() && c.tools.share_note.is_empty() {
                    c.tools.share_note = "获取接收方失败，请检查互传开关".into();
                }
                if let Ok(targets) = near {
                    c.tools.targets = targets;
                    if !c.tools.targets.is_empty() {
                        c.tools.discovery_retry = None;
                    }
                }
            });
        },
        fetch_tasks(pid, tx),
        async {
            if manual {
                read_receiver(pid, tx).await;
            }
        }
    );
}

fn mutation_owner(pid: Option<u32>) -> Result<Option<u32>> {
    #[cfg(not(test))]
    if pid.is_none() {
        let (name, exe) = Devices.target();
        let pipe = ClientOptions::new().open(name)?;
        return Ok(Some(verify(&pipe, exe)?));
    }
    Ok(pid)
}

async fn cancel_task(pid: Option<u32>, tx: &watch::Sender<Cache>, selected: TransferTask) {
    let Ok(pid) = mutation_owner(pid) else {
        tx.send_modify(|c| {
            c.tools.share_note = "互联服务已变化，请重新打开 MiConnect 后重试".into()
        });
        return;
    };
    let Some(id) = selected
        .id
        .filter(|_| selected.active && !selected.cancelling)
    else {
        return;
    };
    let current = |c: &Cache| {
        c.tools
            .tasks
            .iter()
            .any(|t| t.can_cancel() && t.id.as_ref() == Some(&id))
    };
    if !current(&tx.borrow()) {
        return;
    }
    let fresh = rpc(pid, STATUS, json!({})).await;
    // cancelTask only accepts deviceId and taskId; check all rows, not just the visible 30.
    let unique = fresh.is_ok_and(|v| {
        let mut candidates = v["statuses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let key = TransferId::parse(row)?;
                let state = task_state(row);
                (key.same_cancel_key(&id) && !transfer_finished(row)).then_some((row, key, state))
            });
        candidates.next().is_some_and(|(row, key, state)| {
            key == id && row["event"] != "taskArrived" && active_task(state, Some(&key))
        }) && candidates.next().is_none()
    });
    if !unique || !current(&tx.borrow()) {
        tx.send_modify(|c| c.tools.share_note = "任务已变化或无法核实，未发送取消请求".into());
        fetch_tasks(pid, tx).await;
        return;
    }
    tx.send_modify(|c| {
        c.transfer_inflight = true;
        c.tools.cancelling.insert(id.clone(), Instant::now());
        for task in &mut c.tools.tasks {
            if task.id.as_ref() == Some(&id) {
                task.cancelling = true;
            }
        }
    });
    let confirmed = rpc(
        pid,
        "smartshare.midrop.cancelTask",
        json!({"deviceId":id.device,"taskId":id.task,"allTask":false}),
    )
    .await
    .is_ok();
    tx.send_modify(|c| {
        c.transfer_inflight = false;
        c.transfer_uncertain |= !confirmed;
        c.tools.share_note = if confirmed {
            CANCEL_PENDING
        } else {
            "取消结果未确认，请核对任务状态"
        }
        .into();
    });
    fetch_tasks(pid, tx).await;
}
async fn request_list(pid: u32, tx: &watch::Sender<Cache>) {
    tx.send_modify(|c| {
        let t = &mut c.tools;
        t.clip_open = true;
        t.clips.clear();
        t.clip_load = ClipLoad::Waiting(Instant::now());
        t.clip_note = "正在等待设备返回记录…".into();
    });
    if rpc(Some(pid), SHOW, json!({"open":true})).await.is_err() {
        tx.send_modify(|c| {
            if matches!(c.tools.clip_load, ClipLoad::Waiting(_)) {
                c.tools.clip_load = ClipLoad::Failed;
                c.tools.clip_note = "请检查跨设备剪贴板开关后刷新。".into();
            }
        });
    }
}
pub(super) async fn handle(pid: Option<u32>, tx: &watch::Sender<Cache>, req: Request) {
    // Receiver settings run in a separate window; only tray navigation closes clipboard history.
    if matches!(req, Request::Share | Request::Close) && tx.borrow().tools.clip_open {
        tx.send_modify(|c| {
            c.tools.clip_open = false;
            c.tools.clips.clear();
            c.tools.clip_note.clear();
            c.tools.clip_load = ClipLoad::Idle;
        });
        if pid.is_some() {
            let _ = rpc(pid, SHOW, json!({"open":false})).await;
        }
    }
    match req {
        Request::Receiver(open) => {
            tx.send_if_modified(|c| {
                let t = &mut c.tools;
                t.receiver_open = open;
                if !open && !t.share_open {
                    t.receive_scope = None;
                    t.download_folder = None;
                    t.receiver_name = None;
                    t.receiver_note.clear();
                }
                !open
            });
            if open {
                read_receiver(pid, tx).await;
            }
        }
        Request::Close => tx.send_modify(|c| {
            let t = &mut c.tools;
            t.share_open = false;
            t.discovery_retry = None;
            t.dirty = false;
            t.targets.clear();
            t.tasks.clear();
            t.share_note.clear();
            if t.receiver_open {
                return;
            }
            t.receive_scope = None;
            t.download_folder = None;
            t.receiver_name = None;
            t.receiver_note.clear();
        }),
        Request::Answer(item, accept) => {
            let Some(pid) = pid else {
                tx.send_modify(|c| {
                    c.tools.share_note = "未连接到互传服务，请重新打开 MiConnect 后重试".into()
                });
                return;
            };
            if !tx.borrow().tools.can_answer(&item) {
                tx.send_modify(|c| c.tools.share_note = "请求已失效".into());
                return;
            }
            let method = if accept {
                "smartshare.midrop.receiveTask"
            } else {
                "smartshare.midrop.rejectTask"
            };
            let mut attempted = false;
            let confirmed = guarded_call(
                Devices,
                Some(pid),
                method,
                item.args(accept),
                Duration::from_secs(8),
                || {
                    tx.send_modify(|c| {
                        attempted = !item.expired() && c.tools.remove_incoming(|q| q == &item);
                        if attempted {
                            c.transfer_inflight = true;
                            if accept {
                                c.tools.await_transfer_status();
                            }
                            c.tools.share_note = if accept {
                                "正在请求接收…"
                            } else {
                                "正在拒绝请求…"
                            }
                            .into();
                        }
                    });
                    attempted
                },
            )
            .await
            .is_ok();
            if !attempted {
                tx.send_modify(|c| {
                    c.tools.share_note = if c.tools.can_answer(&item) {
                        "无法连接互传服务，请重试"
                    } else {
                        "请求已失效"
                    }
                    .into()
                });
                return;
            }
            let note = {
                tx.send_if_modified(|c| {
                    c.transfer_inflight = false;
                    c.transfer_uncertain |= !confirmed;
                    false
                });
                if !confirmed {
                    "未确认处理结果，请检查任务"
                } else if accept {
                    "已请求接收，请查看任务"
                } else {
                    "已拒绝请求"
                }
            };
            tx.send_modify(|c| c.tools.share_note = note.into());
            fetch_share(Some(pid), tx, false).await;
        }
        Request::Cancel(task) => cancel_task(pid, tx, task).await,
        Request::SetScope(previous, requested) => {
            let Ok(pid) = mutation_owner(pid) else {
                tx.send_modify(|c| {
                    c.tools.share_note = "互联服务已变化，请重新打开 MiConnect 后重试".into()
                });
                return;
            };
            let current = rpc(pid, DISCOVERY_STATUS, json!({}))
                .await
                .ok()
                .and_then(|v| ReceiveScope::parse(&v));
            if current != Some(previous) || previous == requested {
                tx.send_modify(|c| c.tools.share_note = "接收范围已变化，请重新确认".into());
            } else {
                let changed = rpc(
                    pid,
                    "smartshare.midrop.switchDeviceDiscoveryStatus",
                    requested.args(),
                )
                .await
                .is_ok();
                read_receiver(pid, tx).await;
                let verified = changed && tx.borrow().tools.receive_scope == Some(requested);
                tx.send_modify(|c| {
                    c.tools.share_note = if verified {
                        "接收范围已更新"
                    } else {
                        "未能确认接收范围已生效"
                    }
                    .into()
                });
                return;
            }
            read_receiver(pid, tx).await;
        }
        Request::SetDownloadFolder(previous, path) => {
            let Ok(pid) = mutation_owner(pid) else {
                tx.send_modify(|c| {
                    c.tools.share_note = "互联服务已变化，请重新打开 MiConnect 后重试".into()
                });
                return;
            };
            let current = rpc(pid, DOWNLOAD_FOLDER, json!({}))
                .await
                .ok()
                .and_then(|v| v["downloadFolder"].as_str().map(str::to_owned));
            if !current
                .as_deref()
                .is_some_and(|folder| folder.eq_ignore_ascii_case(&previous))
                || !path.is_absolute()
                || !path.is_dir()
                || path.to_str().is_none()
            {
                tx.send_modify(|c| {
                    c.tools.share_note = "接收目录已变化或无法访问，请重新选择".into()
                });
                read_receiver(pid, tx).await;
                return;
            }
            let changed = rpc(
                pid,
                "smartshare.midrop.setDownloadFolder",
                json!({"downloadFolder":path}),
            )
            .await
            .is_ok();
            read_receiver(pid, tx).await;
            let verified = changed
                && tx
                    .borrow()
                    .tools
                    .download_folder
                    .as_deref()
                    .is_some_and(|folder| {
                        path.to_str()
                            .is_some_and(|path| folder.eq_ignore_ascii_case(path))
                    });
            tx.send_modify(|c| {
                c.tools.share_note = if verified {
                    "接收目录已更新"
                } else {
                    "未能确认接收目录已生效"
                }
                .into()
            });
        }
        Request::OpenReceived(item) => {
            let Some(pid) = pid else { return };
            let valid = {
                let t = &tx.borrow().tools;
                t.share_open
                    && t.received.as_ref().is_some_and(|row| row == &item)
                    && item.at.elapsed() < Duration::from_secs(600)
            };
            let note = if !valid {
                "接收记录已变化，未打开收到的文件"
            } else if rpc(Some(pid), "smartshare.midrop.executeFile", json!({}))
                .await
                .is_ok()
            {
                tx.send_modify(|c| c.tools.received = None);
                "已请求打开收到的文件，请先核对文件来源与类型"
            } else {
                "无法打开收到的文件，请从下载目录查看"
            };
            tx.send_modify(|c| c.tools.share_note = note.into());
        }
        Request::SetReceiverName {
            previous,
            requested,
        } => {
            let Some(pid) = pid else {
                tx.send_modify(|c| {
                    c.tools.receiver_note = "未连接到互联服务，接收名称未修改".into()
                });
                return;
            };
            let name = requested.trim().to_owned();
            let valid = {
                let t = &tx.borrow().tools;
                (t.share_open || t.receiver_open)
                    && !name.is_empty()
                    && name.chars().count() <= 128
                    && !name.chars().any(char::is_control)
                    && t.receiver_name.as_deref() == Some(previous.as_str())
                    && previous != name
            };
            let current = if valid {
                read_receiver_name(Some(pid)).await
            } else {
                None
            };
            let note = if !valid {
                "接收名称无效、未变化或已更新，未修改"
            } else if current.as_deref() != Some(previous.as_str()) {
                tx.send_modify(|c| c.tools.receiver_name = current);
                "接收名称已变化或无法核对，未修改，请刷新后重试"
            } else if rpc(
                Some(pid),
                "smartshare.midrop.setDeviceName",
                json!({"deviceName": name}),
            )
            .await
            .is_err()
            {
                "接收名称未确认，请刷新"
            } else {
                match read_receiver_name(Some(pid)).await {
                    Some(actual) if actual == name => {
                        tx.send_modify(|c| c.tools.receiver_name = Some(actual));
                        "已更新接收名称"
                    }
                    Some(actual) => {
                        tx.send_modify(|c| c.tools.receiver_name = Some(actual));
                        "接收名称未确认，已显示读回的名称"
                    }
                    None => "已提交接收名称，但无法读回确认，请刷新",
                }
            };
            tx.send_modify(|c| c.tools.receiver_note = note.into());
        }
        Request::OpenDownloadFolder => {
            if rpc(pid, "smartshare.midrop.downloadFileExplorer", json!({}))
                .await
                .is_err()
            {
                tx.send_modify(|c| c.tools.share_note = "无法打开接收文件夹".into());
            }
        }
        Request::Share => {
            tx.send_modify(|c| {
                c.tools.share_open = true;
                c.tools.discovery_retry = Some((Instant::now(), 0));
                c.tools.share_note = "正在查找接收方…".into()
            });
            fetch_share(pid, tx, true).await;
        }
        Request::Clipboard => {
            if tx.borrow().tools.clip_loading() {
                return;
            }
            tx.send_modify(|c| {
                c.tools.share_open = false;
                c.tools.dirty = false;
                c.tools.clips.clear();
                c.tools.clip_load = ClipLoad::Checking;
                c.tools.clip_note.clear();
            });
            if let Some(pid) = pid {
                let enabled = read_field(
                    Some(pid),
                    "smartshare.relayBox.clipboardSync.getSwitch",
                    "enabled",
                )
                .await;
                match enabled.as_ref().ok().and_then(|v| v["enabled"].as_bool()) {
                    Some(true) => request_list(pid, tx).await,
                    other => {
                        tx.send_modify(|c| {
                            let t = &mut c.tools;
                            t.clips.clear();
                            t.clip_open = false;
                            t.clip_load = if other == Some(false) {
                                ClipLoad::Idle
                            } else {
                                ClipLoad::Failed
                            };
                            t.clip_note = if other == Some(false) {
                                "请在设置的「互联功能」中开启剪贴板同步"
                            } else {
                                "暂时无法获取剪贴板开关状态"
                            }
                            .into();
                        });
                    }
                }
            } else {
                tx.send_modify(|c| {
                    c.tools.clip_load = ClipLoad::Failed;
                    c.tools.clip_note = "请退出其他前端后使用 --own 模式".into();
                })
            }
        }
        Request::DeleteClip(ref clip) | Request::Copy(ref clip) => {
            let Some(pid) = pid else { return };
            let delete = matches!(req, Request::DeleteClip(_));
            let method = if delete {
                "smartshare.relayBox.clipboardSync.deleteListItem"
            } else {
                "smartshare.relayBox.clipboardSync.startCopy"
            };
            let valid = || tx.borrow().tools.can_use_clip(clip);
            let note = if !valid() {
                "记录已变化，请重新选择"
            } else {
                let args = json!({"seqId":clip.seq,"seq_id":clip.seq,"deviceId":clip.device,"device_id":clip.device});
                match guarded_call(
                    Devices,
                    Some(pid),
                    method,
                    args,
                    Duration::from_secs(8),
                    valid,
                )
                .await
                {
                    Ok(_) if delete => {
                        tx.send_modify(|c| c.tools.clips.retain(|row| row != clip));
                        "已请求删除记录"
                    }
                    Ok(_) => "已请求复制，请检查本机剪贴板",
                    Err(_) if delete => "删除请求未确认，请刷新核对",
                    Err(_) => "复制请求未确认，请检查源设备",
                }
            };
            tx.send_modify(|c| c.tools.clip_note = note.into());
        }
        Request::Paste(clip, target, confirmed) => {
            let Some(pid) = pid else { return };
            let valid = || {
                let c = tx.borrow();
                c.tools.can_use_clip(&clip) && target.ready(confirmed)
            };
            if !valid() {
                return;
            }
            let args = json!({"seqId":clip.seq,"seq_id":clip.seq,"deviceId":clip.device,"device_id":clip.device});
            let _ = guarded_call(
                Devices,
                Some(pid),
                "smartshare.relayBox.clipboardSync.startPaste",
                args,
                Duration::from_secs(8),
                valid,
            )
            .await;
        }
        Request::HideTask(task) => tx.send_modify(|c| {
            let t = &mut c.tools;
            if t.share_open && task.removable() && t.tasks.contains(&task) {
                if let Some(id) = task.id.clone() {
                    t.hidden_tasks.insert(id);
                }
                t.tasks.retain(|row| row != &task);
                t.share_note = "已移除本次记录，文件未删除".into();
            }
        }),
        Request::DismissUnsent(files) => tx.send_modify(|c| {
            if c.tools
                .unsent
                .as_ref()
                .is_some_and(|old| std::sync::Arc::ptr_eq(old, &files))
            {
                c.tools.unsent = None;
            }
        }),
        Request::Send(to, original) => {
            let cancel = archive::Cancel::default();
            tx.send_modify(|c| {
                c.tools.preparation = Some(cancel.0.clone());
                c.tools.unsent = None;
                c.tools.preparing_send = true;
                c.tools.share_note = "正在核对接收方…".into();
            });
            let known = tx.borrow().tools.targets.contains(&to);
            let valid = known
                && rpc(pid, NEARBY, json!({}))
                    .await
                    .and_then(|v| targets(&v))
                    .is_ok_and(|items| items.contains(&to));
            let mut prepared = None;
            if valid {
                tx.send_modify(|c| {
                    c.tools.share_note =
                        format!("正在检查 {} 项，文件夹和多目录文件将打包…", original.len())
                });
                let updates = tx.clone();
                let mut last: Option<Instant> = None;
                let progress = move |files: usize, bytes: u64| {
                    if last.is_some_and(|at| at.elapsed() < Duration::from_millis(200)) {
                        return;
                    }
                    last = Some(Instant::now());
                    updates.send_modify(|c| {
                        c.tools.share_note = format!(
                            "打包中 · 已完成 {files} 个文件 · 已写入 {:.1} MiB",
                            bytes as f64 / 1048576.0
                        )
                    });
                };
                match archive::prepare(original.clone(), cancel.0.clone(), progress).await {
                    Ok(file) => prepared = file,
                    Err(error) => {
                        let cancelled = !cancel.0.close();
                        tx.send_modify(|c| {
                            c.tools.preparation = None;
                            c.tools.preparing_send = false;
                            c.tools.unsent = (!original.is_empty()).then_some(original);
                            c.tools.share_note = if cancelled {
                                "已取消准备，未发送".into()
                            } else {
                                format!("文件准备失败，未发送：{error:#}")
                            };
                        });
                        return;
                    }
                }
            }
            let valid = valid
                && !cancel.0.cancelled()
                && tx.borrow().tools.targets.contains(&to)
                && (prepared.is_none() || {
                    tx.send_modify(|c| c.tools.share_note = "打包完成，正在核对接收方…".into());
                    rpc(pid, NEARBY, json!({}))
                        .await
                        .and_then(|v| targets(&v))
                        .is_ok_and(|items| items.contains(&to))
                });
            let paths = prepared
                .as_ref()
                .map_or(original.as_ref(), |file| std::slice::from_ref(&file.path));
            let mut submitted = false;
            let args = (valid && prepared.as_ref().is_none_or(|file| file.path.is_file()))
                .then(|| payload(&to, paths).ok())
                .flatten();
            // Only one side can claim this batch: cancellation or submission.
            let note = if !cancel.0.close() {
                "已取消准备，未发送"
            } else if !valid {
                "接收方已变化，未发送"
            } else if let Some(args) = args {
                tx.send_modify(|c| {
                    c.tools.preparation = None;
                    c.tools.share_note = "正在提交发送任务…".into();
                });
                let confirmed = guarded_call(
                    Devices,
                    pid,
                    "smartshare.midrop.createSendTask",
                    args,
                    Duration::from_secs(8),
                    || {
                        // Only a write attempt makes retry unsafe, even if the reply is lost.
                        submitted = true;
                        tx.send_modify(|c| {
                            *c.tools.submissions.entry(to.id.to_string()).or_default() += 1;
                            if let Some(file) = prepared.take() {
                                c.tools.staged.push(StagedArchive {
                                    path: file.persist(),
                                    device: to.id.to_string(),
                                    task: None,
                                    nonce: None,
                                    submitted: Instant::now(),
                                    complete: false,
                                });
                            }
                            if let Some(pending) = &c.pending_send {
                                pending.send_modify(|slot| {
                                    slot.take_if(|old| std::sync::Arc::ptr_eq(old, &original));
                                });
                            }
                            c.transfer_inflight = true;
                        });
                        true
                    },
                )
                .await
                .is_ok();
                tx.send_if_modified(|c| {
                    c.transfer_inflight = false;
                    c.transfer_uncertain |= submitted && !confirmed;
                    false
                });
                if confirmed {
                    "已提交，请查看传输任务"
                } else if !submitted {
                    "无法连接互传服务，未发送。请恢复文件选择后重试"
                } else {
                    "结果未确认，请核对任务后再试"
                }
            } else {
                "文件已变化，未发送"
            };
            drop(prepared);
            tx.send_modify(|c| {
                c.tools.preparation = None;
                c.tools.preparing_send = false;
                if submitted {
                    c.tools.await_transfer_status();
                } else if !original.is_empty() {
                    c.tools.unsent = Some(original);
                }
                c.tools.share_note = note.into();
            });
            fetch_share(pid, tx, false).await;
        }
    }
}
pub(super) fn worker(
    pid: Option<u32>,
    tx: watch::Sender<Cache>,
    jobs: &mut tokio::task::JoinSet<()>,
) -> tokio::sync::mpsc::UnboundedSender<Request> {
    let (send, mut recv) = tokio::sync::mpsc::unbounded_channel();
    jobs.spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
            req=recv.recv()=>match req{Some(r)=>handle(pid,&tx,r).await,None=>break},
            _=interval.tick(),if pid.is_some() || tx.borrow().tools.share_open || tx.borrow().tools.active_transfers=>tick(pid,&tx).await,
            }
        }
    });
    send
}
impl Tools {
    fn retry_discovery(&mut self, now: Instant) -> bool {
        let Some((start, step)) = self.discovery_retry else {
            return false;
        };
        if !self.share_open || !self.targets.is_empty() {
            self.discovery_retry = None;
            return false;
        }
        let delays = [2, 5, 10, 20];
        if now.duration_since(start).as_secs() < delays[step as usize] {
            return false;
        }
        self.discovery_retry = (step < 3).then_some((start, step + 1));
        true
    }
}

async fn tick(pid: Option<u32>, tx: &watch::Sender<Cache>) {
    tx.send_if_modified(|c| {
        if c.tools.retry_discovery(Instant::now()) {
            c.tools.dirty = true;
        }
        false
    });
    cleanup_staged(tx).await;
    tx.send_if_modified(|c| c.tools.remove_incoming(Incoming::expired));
    let (share, dirty, clip, expired) = {
        let c = tx.borrow();
        let t = &c.tools;
        (
            (t.share_open && t.dirty) || t.active_transfers || !t.cancelling.is_empty(),
            t.share_open && t.dirty,
            t.clip_open && t.clip_load == ClipLoad::Dirty,
            matches!(t.clip_load, ClipLoad::Waiting(start) if start.elapsed() >= Duration::from_secs(10)),
        )
    };
    if !(share || clip || expired || tx.borrow().tools.staged.iter().any(|a| !a.complete)) {
        return;
    }
    tx.send_modify(|c| {
        c.tools.dirty = false;
        if expired && matches!(c.tools.clip_load, ClipLoad::Waiting(_)) {
            c.tools.clip_load = ClipLoad::Timeout;
            c.tools.clip_note = "请检查设备连接，点击刷新重试。".into()
        }
    });
    if share {
        // Closed pages still need status, but not progress or discovery.
        // Empty discovery also gets a bounded startup retry window.
        if dirty {
            fetch_share(pid, tx, false).await;
        } else {
            fetch_tasks(pid, tx).await;
        }
    }
    if !share && tx.borrow().tools.staged.iter().any(|a| !a.complete) {
        fetch_tasks(pid, tx).await;
    }
    cleanup_staged(tx).await;
    if clip && let Some(pid) = pid {
        request_list(pid, tx).await
    }
}
pub(super) async fn cleanup_staged(tx: &watch::Sender<Cache>) {
    let mut completed = Vec::new();
    tx.send_if_modified(|c| {
        completed = c
            .tools
            .staged
            .extract_if(.., |a| a.complete)
            .map(|a| a.path)
            .collect();
        false
    });
    for path in completed {
        let _ = tokio::task::spawn_blocking(move || archive::remove(&path)).await;
    }
}

pub(super) async fn list_targets() -> Result<()> {
    for target in targets(&rpc(None, NEARBY, json!({})).await?)? {
        println!("{:?}", target.name);
    }
    Ok(())
}
pub(super) async fn send_test(name: &str, path: &str) -> Result<()> {
    let path = PathBuf::from(path);
    ensure!(
        path.is_absolute()
            && path
                .file_name()
                .and_then(|v| v.to_str())
                .is_some_and(|s| s.starts_with("XiaomiConnect-test-") && s.ends_with(".txt"))
            && std::fs::read(&path)? == b"XiaomiConnect transfer test\n",
        "only generated test file"
    );
    let (tx, _) = watch::channel(Cache::default());
    handle(None, &tx, Request::Share).await;
    let candidates: Vec<_> = tx
        .borrow()
        .tools
        .targets
        .iter()
        .filter(|t| {
            t.name
                .split_whitespace()
                .collect::<String>()
                .eq_ignore_ascii_case(&name.split_whitespace().collect::<String>())
        })
        .cloned()
        .collect();
    // Never select a receiver by list position or partial name.
    ensure!(
        candidates.len() == 1,
        "expected one matching receiver, got {}",
        candidates.len()
    );
    handle(
        None,
        &tx,
        Request::Send(candidates[0].clone(), [path].into()),
    )
    .await;
    ensure!(
        tx.borrow().tools.share_note == "已提交，请查看传输任务",
        "{}",
        tx.borrow().tools.share_note
    );
    println!("{}", tx.borrow().tools.share_note);
    Ok(())
}
pub(super) async fn inspect() -> Result<()> {
    let list = rpc(None, NEARBY, json!({})).await?;
    let status = rpc(None, STATUS, json!({})).await?;
    let discovery = rpc(
        None,
        "smartshare.midrop.getDeviceDiscoveryStatus",
        json!({}),
    )
    .await?;
    let folder = rpc(None, DOWNLOAD_FOLDER, json!({})).await;
    let clip = rpc(
        None,
        "smartshare.relayBox.clipboardSync.getSwitch",
        json!({}),
    )
    .await?;
    println!(
        "targets={} tasks={} discovery={:?} download_folder={} clipboard_enabled={:?}",
        targets(&list)?.len(),
        task_rows(&status, &Value::Null).len(),
        discovery["status"].as_i64(),
        folder.is_ok_and(|v| v["downloadFolder"].as_str().is_some()),
        clip["enabled"].as_bool()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn discovery_retries_are_bounded_and_stop_on_close() {
        let start = Instant::now();
        let mut tools = Tools::default();
        tools.share_open = true;
        tools.discovery_retry = Some((start, 0));
        let attempts: Vec<_> = (0..60)
            .filter(|s| tools.retry_discovery(start + Duration::from_secs(*s)))
            .collect();
        assert_eq!(attempts, [2, 5, 10, 20]);
        tools.discovery_retry = Some((start, 0));
        tools.share_open = false;
        assert!(!tools.retry_discovery(start + Duration::from_secs(3)));
        assert!(tools.discovery_retry.is_none());
    }
    use super::*;
    fn calls(name: &str) -> Vec<Value> {
        CALLS.with_borrow(|c| {
            c.iter()
                .filter(|(n, _)| n == name)
                .map(|(_, args)| args.clone())
                .collect()
        })
    }
    fn context() -> watch::Sender<Cache> {
        CALLS.with_borrow_mut(Vec::clear);
        TASK_STATUS.with_borrow_mut(|value| *value = None);
        DISCOVERY.set(1);
        FOLDER.with_borrow_mut(|folder| *folder = "C:\\Downloads".into());
        RECEIVER.with_borrow_mut(|name| *name = "测试电脑".into());
        FAIL.set(false);
        LOST_REPLY.set(false);
        watch::channel(Cache::default()).0
    }
    fn simulate(tx: &watch::Sender<Cache>, name: &str, data: Value) {
        tx.send_if_modified(|c| c.tools.event(name, &data));
    }
    #[tokio::test]
    async fn unavailable_initial_snapshot_retries_and_clears_warning() {
        let tx = context();
        TASK_STATUS.with_borrow_mut(|v| *v = Some(json!({})));
        handle(Some(7), &tx, Request::Share).await;
        assert!(tx.borrow().tools.transfers_busy());
        assert!(tx.borrow().tools.share_note.contains("尚未同步"));
        TASK_STATUS.with_borrow_mut(|v| *v = None);
        tick(Some(7), &tx).await;
        assert!(!tx.borrow().tools.transfers_busy());
        assert!(tx.borrow().tools.share_note.is_empty());
    }

    #[tokio::test]
    async fn unknown_status_blocks_maintenance_until_a_verified_refresh() {
        let tx = context();
        for row in [json!({}), json!({"state":99}), json!({"state":"bad"})] {
            let mut rows = vec![json!({"state":12}); 30];
            rows.push(row);
            TASK_STATUS.with_borrow_mut(|v| *v = Some(json!({"statuses":rows})));
            handle(Some(7), &tx, Request::Share).await;
            assert!(tx.borrow().tools.transfers_busy());
            assert!(!tx.borrow().locally_idle());
            let task = tx.borrow().tools.tasks[0].clone();
            assert!(task.label.contains("状态未同步"));
            assert!(!task.can_cancel() && !task.removable());
            handle(Some(7), &tx, Request::Close).await;
            TASK_STATUS.with_borrow_mut(|v| *v = Some(json!({"statuses":[{"state":"12"}]})));
            tick(Some(7), &tx).await;
            assert!(!tx.borrow().tools.transfers_busy());
        }
        simulate(
            &tx,
            "smartshare.midrop.event.taskStateChanged",
            json!({"state":99}),
        );
        assert!(tx.borrow().tools.transfers_busy());
    }

    #[tokio::test]
    async fn maintenance_guard_survives_hidden_tasks_and_closed_page() {
        let tx = context();
        let mut rows = vec![json!({"state":12}); 30];
        rows.push(json!({"deviceId":22,"taskId":18,"state":"5","type":0}));
        TASK_STATUS.with_borrow_mut(|v| *v = Some(json!({"statuses":rows})));
        handle(Some(7), &tx, Request::Share).await;
        assert!(tx.borrow().tools.transfers_busy());
        assert!(tx.borrow().tools.tasks[0].active);
        handle(Some(7), &tx, Request::Close).await;
        assert!(tx.borrow().tools.transfers_busy());
        TASK_STATUS.with_borrow_mut(|v| *v = Some(json!({})));
        tick(Some(7), &tx).await;
        assert!(tx.borrow().tools.transfers_busy());
        TASK_STATUS.with_borrow_mut(|v| *v = Some(json!({"statuses":[{"state":"12"}]})));
        tick(Some(7), &tx).await;
        assert!(!tx.borrow().tools.transfers_busy());
    }

    #[tokio::test]
    async fn only_named_online_target_and_existing_files() {
        let tx = context();
        handle(None, &tx, Request::Share).await;
        let mut target = tx.borrow().tools.targets[0].clone();
        assert_eq!(tx.borrow().tools.targets.len(), 1);
        let file = std::env::current_dir().unwrap().join("Cargo.toml");
        let method = "smartshare.midrop.createSendTask";
        handle(None, &tx, Request::Send(target.clone(), [].into())).await;
        assert!(calls(method).is_empty());
        handle(
            None,
            &tx,
            Request::Send(target.clone(), [file.clone()].into()),
        )
        .await;
        let req = &calls(method)[0];
        assert_eq!(req["deviceId"], "123");
        assert_eq!(req["files"], json!([file]));
        assert_eq!(req["type"], 3);
        assert!(tx.borrow().tools.transfers_busy());
        target.name = "changed".into();
        handle(None, &tx, Request::Send(target, [file.clone()].into())).await;
        assert_eq!(calls(method).len(), 1);
        let failed = tx.borrow().tools.unsent.clone().unwrap();
        assert_eq!(&*failed, &[file]);
        assert!(tx.borrow().tools.transfers_busy());
        handle(None, &tx, Request::Close).await;
        tick(None, &tx).await;
        assert!(tx.borrow().tools.transfers_busy());
        // Simulate a delayed status read after the submission window.
        tx.send_modify(|c| c.tools.check_idle_after = Some(Instant::now()));
        TASK_STATUS.with_borrow_mut(|v| *v = Some(json!({})));
        tick(None, &tx).await;
        assert!(tx.borrow().tools.transfers_busy());
        TASK_STATUS.with_borrow_mut(|v| *v = None);
        tick(None, &tx).await;
        assert!(!tx.borrow().tools.transfers_busy());
        simulate(
            &tx,
            "smartshare.midrop.event.createSendTaskResult",
            json!({"deviceId":123,"taskId":7,"result":0}),
        );
        tick(None, &tx).await;
        assert!(tx.borrow().tools.transfers_busy());
        handle(None, &tx, Request::DismissUnsent(failed)).await;
        assert!(tx.borrow().tools.unsent.is_none());
        assert_eq!(calls(method).len(), 1);
    }
    #[test]
    fn withdrawn_requests_are_removed() {
        let mut t = Tools::default();
        for id in [1, 2] {
            assert!(t.event(
                "smartshare.midrop.event.taskArrived",
                &json!({"task":{"taskId":1,"deviceId":id,"fileCount":1,"channel":1,"nounce":1}})
            ));
        }
        assert!(t.event(
            "smartshare.midrop.event.notStartedTaskRemoved",
            &json!({"device":{"id":"2"}})
        ));
        assert_eq!(t.incoming.len(), 1);
        assert_eq!(t.incoming[0].device, "1");
        assert!(t.event("smartshare.midrop.event.hideAllTips", &json!({})));
        assert!(t.incoming.is_empty());
    }
    #[test]
    fn task_presentation_separates_peer_status_and_failure() {
        let status = json!({"statuses":[
            {"deviceId":7,"taskId":42,"type":0,"state":5,"task":{"deviceName":"K90"}},
            {"deviceId":7,"taskId":43,"type":1,"state":6,"task":{"deviceName":"Pad"}}
        ]});
        let rows = task_rows(&status, &Value::Null);
        assert_eq!(rows[0].heading, "发送至 K90");
        assert_eq!(rows[0].status, "发送中");
        assert!(rows[0].active && !rows[0].failed && !rows[0].finished);
        assert_eq!(rows[0].label, "发送至 K90 · 发送中");
        assert_eq!(rows[1].heading, "来自 Pad");
        assert_eq!(rows[1].status, "失败");
        assert!(rows[1].finished && rows[1].failed && !rows[1].active);
    }

    #[test]
    fn progress_key_includes_device() {
        let data =
            json!({"statuses":[{"deviceId":3,"taskId":8,"state":5},{"taskId":7,"state":12}]});
        let p = json!({"progresses":[{"deviceId":7,"taskId":8,"currentProgress":9,"totalProgress":10},{"deviceId":"3","taskId":8,"currentProgress":4,"totalProgress":10}]});
        let rows = task_rows(&data, &p);
        assert_eq!(rows[0].percent(), Some(40));
        assert!(rows[1].label.ends_with("完成"));
    }
    #[tokio::test]
    async fn progress_requires_unique_identity_even_beyond_visible_rows() {
        let tx = context();
        let mut rows =
            vec![json!({"deviceId":3,"taskId":8,"state":5,"type":0,"task":{"nounce":11}})];
        rows.resize(30, json!({"state":5}));
        rows.push(json!({"deviceId":3,"taskId":8,"state":4,"type":1,"task":{"nounce":12}}));
        let status = json!({"statuses":rows});
        let mut p = json!({"deviceId":3,"taskId":8,"currentProgress":4,"totalProgress":10});
        assert_eq!(
            task_rows(&status, &json!({"progresses":[p]}))[0].percent(),
            None
        );
        TASK_STATUS.with_borrow_mut(|v| *v = Some(status));
        handle(Some(7), &tx, Request::Share).await;
        let event = "smartshare.midrop.event.updateProgress";
        simulate(&tx, event, p.clone());
        assert_eq!(tx.borrow().tools.tasks[0].percent(), None);
        p["type"] = json!(0);
        p["task"] = json!({"nounce":11});
        simulate(&tx, event, p);
        fetch_tasks(Some(7), &tx).await;
        assert_eq!(tx.borrow().tools.tasks[0].percent(), Some(40));
    }

    #[tokio::test]
    async fn answer_connection_failure_keeps_request_for_manual_retry() {
        for accept in [true, false] {
            let tx = context();
            simulate(
                &tx,
                "smartshare.midrop.event.taskArrived",
                json!({"task":{"taskId":18,"deviceId":22,"fileCount":1,"channel":1,"nounce":2}}),
            );
            let item = tx.borrow().tools.incoming[0].clone();
            FAIL.set(true);
            handle(Some(7), &tx, Request::Answer(item.clone(), accept)).await;
            assert!(tx.borrow().tools.incoming.contains(&item));
            assert!(tx.borrow().tools.share_note.contains("重试"));
            assert!(!tx.borrow().transfer_uncertain);
            FAIL.set(false);
            handle(Some(7), &tx, Request::Answer(item, accept)).await;
            assert!(tx.borrow().tools.incoming.is_empty());
            assert_eq!(
                calls(if accept {
                    "smartshare.midrop.receiveTask"
                } else {
                    "smartshare.midrop.rejectTask"
                })
                .len(),
                1
            );
        }
    }

    #[tokio::test]
    async fn changed_request_and_double_accept() {
        let tx = context();
        let arrive = |nonce| {
            simulate(
                &tx,
                "smartshare.midrop.event.taskArrived",
                json!({"task":{"taskId":18,"deviceId":22,"fileCount":1,"channel":1,"nounce":nonce,"files":[{"fileName":"example.txt"}]}}),
            )
        };
        arrive(1);
        let first = tx.borrow().tools.incoming[0].clone();
        arrive(2);
        let second = tx.borrow().tools.incoming[0].clone();
        handle(Some(7), &tx, Request::Answer(first, true)).await;
        assert!(calls("smartshare.midrop.receiveTask").is_empty());
        handle(Some(7), &tx, Request::Answer(second.clone(), true)).await;
        handle(Some(7), &tx, Request::Answer(second, true)).await;
        arrive(2);
        assert!(tx.borrow().tools.incoming.is_empty());
        let received = calls("smartshare.midrop.receiveTask");
        assert_eq!(received.len(), 1);
        assert_eq!(received[0]["nounce"], 2);
        assert_eq!(received[0]["channel"], 1);
        arrive(3);
        let item = tx.borrow().tools.incoming[0].clone();
        handle(Some(7), &tx, Request::Answer(item, false)).await;
        assert_eq!(
            calls("smartshare.midrop.rejectTask"),
            vec![json!({"deviceId":"22","taskId":18})]
        );
    }

    #[tokio::test]
    async fn cancel_rejects_ambiguous_wire_id_beyond_visible_rows() {
        let tx = context();
        let mut rows =
            vec![json!({"deviceId":22,"taskId":18,"type":0,"state":5,"task":{"nounce":1}})];
        rows.resize(30, json!({"state":5,"deviceId":33,"taskId":77}));
        rows.push(json!({"deviceId":"22","taskId":18,"type":1,"state":4,"task":{"nounce":2}}));
        let set_status =
            |rows: &[Value]| TASK_STATUS.with_borrow_mut(|v| *v = Some(json!({"statuses":rows})));
        set_status(&rows[..1]);
        handle(Some(7), &tx, Request::Share).await;
        let selected = tx.borrow().tools.tasks[0].clone();
        assert!(selected.can_cancel());
        set_status(&rows);
        handle(Some(7), &tx, Request::Cancel(selected)).await;
        assert!(calls("smartshare.midrop.cancelTask").is_empty());
        assert!(!tx.borrow().tools.tasks[0].can_cancel());
        rows[30]["state"] = json!(99);
        set_status(&rows);
        fetch_tasks(Some(7), &tx).await;
        assert!(!tx.borrow().tools.tasks[0].can_cancel());
        rows[30]["state"] = json!(12);
        set_status(&rows);
        fetch_tasks(Some(7), &tx).await;
        assert!(tx.borrow().tools.tasks[0].can_cancel());
    }

    #[tokio::test]
    async fn cancel_requires_fresh_active_identity_and_is_not_repeated() {
        let tx = context();
        let status = |nonce, state| json!({"statuses":[{"deviceId":22,"taskId":18,"type":0,"state":state,"task":{"nounce":nonce,"deviceName":"手机"}}]});
        TASK_STATUS.with_borrow_mut(|v| *v = Some(status(1, 5)));
        handle(Some(7), &tx, Request::Share).await;
        let original = tx.borrow().tools.tasks[0].clone();
        TASK_STATUS.with_borrow_mut(|v| *v = Some(status(2, 5)));
        handle(Some(7), &tx, Request::Cancel(original)).await;
        let method = "smartshare.midrop.cancelTask";
        assert!(calls(method).is_empty());
        let current = tx.borrow().tools.tasks[0].clone();
        handle(Some(7), &tx, Request::Cancel(current.clone())).await;
        handle(Some(7), &tx, Request::Cancel(current)).await;
        assert_eq!(
            calls(method),
            vec![json!({"deviceId":"22","taskId":18,"allTask":false})]
        );
        assert!(tx.borrow().tools.tasks[0].cancelling);
        TASK_STATUS.with_borrow_mut(|v| *v = Some(status(2, 8)));
        tick(Some(7), &tx).await;
        assert!(!tx.borrow().tools.tasks[0].active);
        assert!(!tx.borrow().tools.tasks[0].cancelling);
        assert!(!tx.borrow().tools.share_note.contains("等待任务状态更新"));
    }

    #[tokio::test]
    async fn scope_change_rechecks_current_and_reads_back() {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        assert_eq!(tx.borrow().tools.receive_scope, Some(ReceiveScope::Account));
        handle(
            Some(7),
            &tx,
            Request::SetScope(ReceiveScope::Off, ReceiveScope::Everyone),
        )
        .await;
        let method = "smartshare.midrop.switchDeviceDiscoveryStatus";
        assert!(calls(method).is_empty());
        handle(
            Some(7),
            &tx,
            Request::SetScope(ReceiveScope::Account, ReceiveScope::Everyone),
        )
        .await;
        assert_eq!(
            calls(method),
            vec![json!({"controlCenterStatus":true,"settingPageStatus":true})]
        );
        assert_eq!(
            tx.borrow().tools.receive_scope,
            Some(ReceiveScope::Everyone)
        );
        handle(Some(7), &tx, Request::OpenDownloadFolder).await;
        assert_eq!(
            calls("smartshare.midrop.downloadFileExplorer"),
            vec![json!({})]
        );
    }

    #[tokio::test]
    async fn stale_or_invalid_receiver_edits_never_write() {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        for (previous, requested) in [
            ("旧名称", "新名称"),
            ("测试电脑", "   "),
            ("测试电脑", "a\nb"),
        ] {
            handle(
                Some(7),
                &tx,
                Request::SetReceiverName {
                    previous: previous.into(),
                    requested: requested.into(),
                },
            )
            .await;
        }
        assert!(calls("smartshare.midrop.setDeviceName").is_empty());
    }
    #[tokio::test]
    async fn unavailable_receiver_name_finishes_refresh_and_can_retry() {
        let tx = context();
        RECEIVER.with_borrow_mut(String::clear);
        handle(Some(7), &tx, Request::Receiver(true)).await;
        assert!(!tx.borrow().tools.receiver_loading);
        assert!(tx.borrow().tools.receiver_note.contains("尚未读取"));
        RECEIVER.with_borrow_mut(|name| *name = "电脑".into());
        handle(Some(7), &tx, Request::Receiver(true)).await;
        let c = tx.borrow();
        assert!(!c.tools.receiver_loading && c.tools.receiver_note.is_empty());
        assert_eq!(c.tools.receiver_name.as_deref(), Some("电脑"));
    }

    #[tokio::test]
    async fn receiver_refresh_does_not_close_the_tray_clipboard() {
        let tx = context();
        handle(Some(7), &tx, Request::Clipboard).await;
        assert!(tx.borrow().tools.clip_open);
        for open in [true, true, false] {
            handle(Some(7), &tx, Request::Receiver(open)).await;
            assert!(tx.borrow().tools.clip_open);
            assert!(!tx.borrow().tools.receiver_loading);
        }
        assert_eq!(calls(SHOW), vec![json!({"open":true})]);
        handle(Some(7), &tx, Request::Close).await;
        assert_eq!(calls(SHOW).last(), Some(&json!({"open":false})));
    }

    #[tokio::test]
    async fn receiver_window_survives_tray_close() {
        let tx = context();
        handle(Some(7), &tx, Request::Receiver(true)).await;
        assert!(!tx.borrow().tools.share_open);
        handle(Some(7), &tx, Request::Share).await;
        handle(Some(7), &tx, Request::Close).await;
        assert_eq!(tx.borrow().tools.receiver_name.as_deref(), Some("测试电脑"));
        handle(
            Some(7),
            &tx,
            Request::SetReceiverName {
                previous: "测试电脑".into(),
                requested: "新名称".into(),
            },
        )
        .await;
        assert_eq!(tx.borrow().tools.receiver_name.as_deref(), Some("新名称"));
        handle(Some(7), &tx, Request::Receiver(false)).await;
        assert!(tx.borrow().tools.receiver_name.is_none());
        handle(Some(7), &tx, Request::Share).await;
        handle(Some(7), &tx, Request::Receiver(true)).await;
        handle(Some(7), &tx, Request::Receiver(false)).await;
        assert!(tx.borrow().tools.share_open);
    }
    #[tokio::test]
    async fn receiver_name_changed_during_confirmation_is_not_overwritten() {
        let tx = context();
        handle(Some(7), &tx, Request::Receiver(true)).await;
        RECEIVER.with_borrow_mut(|v| *v = "别处修改".into());
        handle(
            Some(7),
            &tx,
            Request::SetReceiverName {
                previous: "测试电脑".into(),
                requested: "本次修改".into(),
            },
        )
        .await;
        assert!(calls("smartshare.midrop.setDeviceName").is_empty());
        assert_eq!(tx.borrow().tools.receiver_name.as_deref(), Some("别处修改"));
        assert!(tx.borrow().tools.receiver_note.contains("未修改"));
    }

    #[tokio::test]
    async fn receiver_name_reads_and_writes_with_readback() {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        assert_eq!(tx.borrow().tools.receiver_name.as_deref(), Some("测试电脑"));
        handle(
            Some(7),
            &tx,
            Request::SetReceiverName {
                previous: "测试电脑".into(),
                requested: "  新名称  ".into(),
            },
        )
        .await;
        assert_eq!(tx.borrow().tools.receiver_name.as_deref(), Some("新名称"));
        assert!(tx.borrow().tools.receiver_note.contains("已更新"));
        handle(
            Some(7),
            &tx,
            Request::SetReceiverName {
                previous: "新名称".into(),
                requested: "新名称".into(),
            },
        )
        .await;
        assert!(tx.borrow().tools.receiver_note.contains("未修改"));
        handle(
            Some(7),
            &tx,
            Request::SetReceiverName {
                previous: "新名称".into(),
                requested: "x".repeat(129),
            },
        )
        .await;
        assert_eq!(tx.borrow().tools.receiver_name.as_deref(), Some("新名称"));
        assert_eq!(calls("smartshare.midrop.setDeviceName").len(), 1);
    }

    #[tokio::test]
    async fn folder_change_requires_same_previous_and_valid_directory() {
        let tx = context();
        let folder = std::env::current_dir().unwrap();
        let method = "smartshare.midrop.setDownloadFolder";
        handle(
            Some(7),
            &tx,
            Request::SetDownloadFolder("wrong".into(), folder.clone()),
        )
        .await;
        handle(
            Some(7),
            &tx,
            Request::SetDownloadFolder("C:\\Downloads".into(), folder.join("Cargo.toml")),
        )
        .await;
        assert!(calls(method).is_empty());
        handle(
            Some(7),
            &tx,
            Request::SetDownloadFolder("C:\\Downloads".into(), folder.clone()),
        )
        .await;
        assert_eq!(calls(method), vec![json!({"downloadFolder":folder})]);
        assert_eq!(
            tx.borrow().tools.download_folder.as_deref(),
            folder.to_str()
        );
    }

    #[tokio::test]
    async fn missed_incoming_is_recovered_without_resurrecting_answered_items() {
        let tx = context();
        let incoming = json!({"deviceId":2,"taskId":8,"fileCount":1,"nounce":5,"channel":1});
        TASK_STATUS.with_borrow_mut(|v| {
            *v = Some(
                json!({"statuses":[{"deviceId":2,"taskId":8,"type":1,"state":2,"task":incoming}]}),
            )
        });
        handle(Some(7), &tx, Request::Share).await;
        let request = tx.borrow().tools.incoming[0].clone();
        assert!(!tx.borrow().tools.tasks[0].can_cancel());
        handle(Some(7), &tx, Request::Answer(request, false)).await;
        handle(Some(7), &tx, Request::Close).await;
        handle(Some(7), &tx, Request::Share).await;
        assert!(tx.borrow().tools.incoming.is_empty());
    }
    #[tokio::test]
    async fn repeated_clip_refresh_preserves_deadline_and_timeout_allows_retry() {
        let tx = context();
        handle(Some(9), &tx, Request::Clipboard).await;
        let started = Instant::now() - Duration::from_secs(11);
        assert!(tx.borrow().tools.clip_loading());
        tx.send_modify(|c| c.tools.clip_load = ClipLoad::Waiting(started));
        handle(Some(9), &tx, Request::Clipboard).await;
        assert_eq!(calls(SHOW).len(), 1);
        tick(Some(9), &tx).await;
        assert!(tx.borrow().tools.clip_heading().contains("超时"));
        assert!(!tx.borrow().tools.clip_loading());
        handle(Some(9), &tx, Request::Clipboard).await;
        assert_eq!(calls(SHOW).len(), 2);
        simulate(
            &tx,
            "smartshare.relayBox.event.clipboardSync.thumbnailDataList",
            json!({"list":[]}),
        );
        assert!(tx.borrow().tools.clip_heading().contains("暂无"));
        simulate(
            &tx,
            "smartshare.relayBox.event.clipboardSync.thumbnailDataList",
            json!({}),
        );
        assert!(tx.borrow().tools.clip_heading().contains("无法读取"));
    }

    #[tokio::test]
    async fn clipboard_late_snapshot_cannot_enable_copy_or_delete_during_sync() {
        let tx = context();
        handle(Some(9), &tx, Request::Clipboard).await;
        let event = "smartshare.relayBox.event.clipboardSync.thumbnailDataList";
        let data = json!({"list":[{"seqId":5,"deviceId":"a","thumbnailData":[{"dataType":3,"transferData":"sample"}]}]});
        simulate(&tx, event, data.clone());
        let item = tx.borrow().tools.clips[0].clone();
        simulate(&tx, CLIP, json!({"event_type":"data_sync_notify"}));
        simulate(&tx, event, data.clone());
        assert!(tx.borrow().tools.clips.is_empty());
        handle(Some(9), &tx, Request::Copy(item.clone())).await;
        handle(Some(9), &tx, Request::DeleteClip(item.clone())).await;
        assert!(calls("smartshare.relayBox.clipboardSync.startCopy").is_empty());
        assert!(calls("smartshare.relayBox.clipboardSync.deleteListItem").is_empty());
        tick(Some(9), &tx).await;
        simulate(&tx, event, data);
        handle(Some(9), &tx, Request::Copy(item)).await;
        assert_eq!(
            calls("smartshare.relayBox.clipboardSync.startCopy").len(),
            1
        );
    }

    #[tokio::test]
    async fn clipboard_lifetime_and_stale_click() {
        let tx = context();
        let event = "smartshare.relayBox.event.clipboardSync.thumbnailDataList";
        let data = json!({"list":[{"seqId":5,"deviceId":"a","deviceName":"device","thumbnailData":[{"dataType":3,"transferData":"sample"}]}]});
        handle(None, &tx, Request::Clipboard).await;
        assert!(calls(SHOW).is_empty());
        handle(Some(9), &tx, Request::Clipboard).await;
        simulate(&tx, event, data.clone());
        let item = tx.borrow().tools.clips[0].clone();
        assert_eq!(item.preview, "sample");
        assert!(tx.borrow().tools.clip_note.is_empty());
        handle(Some(9), &tx, Request::Copy(item.clone())).await;
        simulate(&tx, CLIP, json!({"event_type":"data_sync_notify"}));
        handle(Some(9), &tx, Request::Copy(item)).await;
        assert_eq!(
            calls("smartshare.relayBox.clipboardSync.startCopy"),
            vec![json!({"deviceId":"a","device_id":"a","seqId":5,"seq_id":5})]
        );
        handle(Some(9), &tx, Request::Close).await;
        simulate(&tx, event, data);
        assert!(tx.borrow().tools.clips.is_empty());
        assert_eq!(
            calls(SHOW),
            vec![json!({"open":true}), json!({"open":false})]
        );
    }
    #[test]
    fn received_file_requires_successful_receive() {
        let mut t = Tools::default();
        let _ = t.event(
            "smartshare.midrop.event.taskSucceeded",
            &json!({"task":{"deviceId":"22","taskId":9,"type":0,"files":[{"fileName":"sent.txt"}]}}),
        );
        assert!(t.received.is_none());
        let _ = t.event(
            "smartshare.midrop.event.taskSucceeded",
            &json!({"task":{"deviceId":"22","taskId":9,"type":1,"files":[{"fileName":"got.txt"}]}}),
        );
        let received = t.received.as_ref().unwrap();
        assert_eq!(received.name, "got.txt");
        assert_eq!(received.task, 9);
        let row = json!({"deviceId":"22","taskId":12,"type":"1","state":"12","task":{"taskId":12,"files":[{"fileName":"later.pdf"}]}});
        assert_eq!(received_task(&row).unwrap().2, "later.pdf");
        assert!(
            received_task(&json!({"deviceId":"22","taskId":12,"type":"1","state":7})).is_none()
        );
    }
    #[tokio::test]
    async fn open_received_requires_current_record_and_forwards_command() {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        let item = ReceivedFile {
            device: "22".into(),
            task: 12,
            name: "a.txt".into(),
            at: Instant::now(),
        };
        handle(Some(7), &tx, Request::OpenReceived(item.clone())).await;
        assert!(calls("smartshare.midrop.executeFile").is_empty());
        tx.send_modify(|c| c.tools.received = Some(item.clone()));
        handle(Some(7), &tx, Request::OpenReceived(item)).await;
        assert_eq!(calls("smartshare.midrop.executeFile"), vec![json!({})]);
        assert!(tx.borrow().tools.received.is_none());
    }
    #[tokio::test]
    async fn clipboard_delete_checks_record_and_calls_host() -> Result<()> {
        let tx = context();
        let clip = Clip {
            device: "device".into(),
            seq: 5,
            source: "手机".into(),
            image: None,
            icons: vec![],
            preview: "文本".into(),
        };
        tx.send_modify(|c| {
            c.tools.clip_open = true;
            c.tools.clips.push(clip.clone());
        });
        handle(Some(9), &tx, Request::DeleteClip(clip)).await;
        assert!(tx.borrow().tools.clips.is_empty());
        assert_eq!(
            calls("smartshare.relayBox.clipboardSync.deleteListItem"),
            vec![json!({"deviceId":"device","device_id":"device","seqId":5,"seq_id":5})]
        );
        Ok(())
    }
    #[test]
    fn clipboard_request_result_warns_and_drops_missing_record() {
        let mut t = Tools::default();
        t.clip_open = true;
        t.clips.push(Clip {
            device: "device".into(),
            seq: 5,
            source: "手机".into(),
            image: None,
            icons: vec![],
            preview: "文本".into(),
        });
        assert!(t.event(
            "smartshare.relayBox.event.clipboardSync.requestResult",
            &json!({"errorType":4,"seqId":5,"deviceId":"device"}),
        ));
        assert!(t.clips.is_empty());
        assert!(t.clip_note.contains("源文件已不存在"));
        assert!(t.event(
            "smartshare.relayBox.event.clipboardSync.requestResult",
            &json!({"errorType":6}),
        ));
        assert!(t.clip_note.contains("服务正忙"));
    }
    #[test]
    fn previews_bounded() {
        let one = json!({"seqId":1,"deviceId":"demo","thumbnailData":[{"dataType":3,"transferData":"测".repeat(120)}]});
        let rows = clips(&json!({"list":vec![one;26]}));
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[0].preview.chars().count(), 80);
    }
    #[tokio::test]
    async fn stale_staged_archive_is_removed() -> Result<()> {
        let tx = context();
        let directory = tempfile::Builder::new()
            .prefix("XiaomiConnect-Send-")
            .tempdir()?;
        let name = directory
            .path()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let path = directory.path().join(format!("{name}.zip"));
        std::fs::write(&path, b"zip")?;
        let _root = directory.keep();
        tx.send_modify(|c| {
            c.tools.staged.push(StagedArchive {
                path: path.clone(),
                device: "1".into(),
                task: Some(1),
                nonce: None,
                submitted: Instant::now() - Duration::from_secs(31 * 60),
                complete: false,
            })
        });
        tick(Some(7), &tx).await;
        assert!(tx.borrow().tools.staged.is_empty());
        assert!(!path.exists());
        Ok(())
    }
    #[tokio::test]
    async fn cancelling_preparation_keeps_selection_and_cannot_cancel_next_send() -> Result<()> {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        let target = tx.borrow().tools.targets[0].clone();
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("a.txt");
        std::fs::write(&path, b"abc")?;
        let send = || {
            handle(
                Some(7),
                &tx,
                Request::Send(target.clone(), [path.clone()].into()),
            )
        };
        let (_, old) = tokio::join!(biased; send(), async {
            let snapshot = tx.borrow().tools.preparation_cancel().unwrap();
            assert!(snapshot());
            assert!(tx.borrow().tools.cancelling_preparation());
            snapshot
        });
        assert!(calls("smartshare.midrop.createSendTask").is_empty());
        assert_eq!(
            tx.borrow().tools.unsent.as_deref(),
            Some(std::slice::from_ref(&path))
        );
        assert!(tx.borrow().tools.share_note.contains("已取消"));
        let (_, (next, late_cancel)) = tokio::join!(biased; send(), async {
            assert!(!old());
            let snapshot = tx.borrow().tools.clone();
            let late_cancel = snapshot.preparation_cancel().unwrap();
            (snapshot, late_cancel)
        });
        assert_eq!(calls("smartshare.midrop.createSendTask").len(), 1);
        assert!(!late_cancel());
        assert!(next.preparation_cancel().is_none());
        assert!(!next.cancelling_preparation());
        Ok(())
    }

    #[tokio::test]
    async fn missing_file_in_batch_identifies_the_item_without_sending() -> Result<()> {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        let target = tx.borrow().tools.targets[0].clone();
        let temp = tempfile::tempdir()?;
        let first = temp.path().join("保留.txt");
        std::fs::write(&first, b"ok")?;
        let files = [first, temp.path().join("已移走.txt")];
        handle(Some(7), &tx, Request::Send(target, files.clone().into())).await;
        let cache = tx.borrow();
        assert!(calls("smartshare.midrop.createSendTask").is_empty());
        assert_eq!(cache.tools.unsent.as_deref(), Some(files.as_slice()));
        assert!(cache.tools.share_note.contains("已移走.txt"));
        Ok(())
    }

    #[tokio::test]
    async fn busy_archive_member_is_recoverable_and_never_submitted() -> Result<()> {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        let target = tx.borrow().tools.targets[0].clone();
        let temp = tempfile::tempdir()?;
        let writer = std::fs::File::create(temp.path().join("还在写入.txt"))?;
        let files = std::sync::Arc::from([temp.path().to_owned()]);
        FAIL.set(true);
        handle(
            Some(7),
            &tx,
            Request::Send(target, std::sync::Arc::clone(&files)),
        )
        .await;
        FAIL.set(false);
        drop(writer);
        assert!(calls("smartshare.midrop.createSendTask").is_empty());
        let cache = tx.borrow();
        assert_eq!(cache.tools.unsent.as_ref(), Some(&files));
        assert!(cache.tools.share_note.contains("还在写入.txt"));
        assert!(cache.tools.staged.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn lost_send_reply_keeps_zip_until_matching_completion() -> Result<()> {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        let target = tx.borrow().tools.targets[0].clone();
        let temp = tempfile::tempdir()?;
        std::fs::write(temp.path().join("a.txt"), b"abc")?;
        let files: std::sync::Arc<[PathBuf]> = [temp.path().to_owned()].into();
        let pending = watch::channel(Some(files.clone())).0;
        tx.send_modify(|c| c.pending_send = Some(pending.clone()));
        LOST_REPLY.set(true);
        handle(Some(7), &tx, Request::Send(target, files)).await;
        LOST_REPLY.set(false);
        assert!(pending.borrow().is_none());
        assert_eq!(tx.borrow().tools.staged.len(), 1);
        let zip = tx.borrow().tools.staged[0].path.clone();
        assert!(zip.is_file() && tx.borrow().tools.unsent.is_none());
        assert!(tx.borrow().transfer_uncertain);
        simulate(
            &tx,
            "smartshare.midrop.event.taskSucceeded",
            json!({"deviceId":123,"taskId":42,"task":{"files":[{"fileName":zip.file_name().unwrap().to_str().unwrap()}]}}),
        );
        cleanup_staged(&tx).await;
        assert!(!zip.exists());
        assert_eq!(calls("smartshare.midrop.createSendTask").len(), 1);
        Ok(())
    }
    #[tokio::test]
    async fn failed_connection_preserves_selection_without_staging_or_submitting() -> Result<()> {
        let tx = context();
        handle(None, &tx, Request::Share).await;
        let target = tx.borrow().tools.targets[0].clone();
        let temp = tempfile::tempdir()?;
        std::fs::create_dir_all(temp.path().join("one"))?;
        std::fs::create_dir_all(temp.path().join("two"))?;
        let first = temp.path().join("one/a.txt");
        let second = temp.path().join("two/b.txt");
        std::fs::write(&first, b"a")?;
        std::fs::write(&second, b"b")?;
        FAIL.set(true);
        for files in [vec![first.clone()], vec![first, second]] {
            let files: std::sync::Arc<[PathBuf]> = files.into();
            let pending = watch::channel(Some(files.clone())).0;
            tx.send_modify(|c| c.pending_send = Some(pending.clone()));
            handle(Some(7), &tx, Request::Send(target.clone(), files.clone())).await;
            let cache = tx.borrow();
            assert!(cache.tools.staged.is_empty());
            assert!(!cache.transfer_uncertain && !cache.transfer_inflight);
            assert!(calls("smartshare.midrop.createSendTask").is_empty());
            assert!(cache.tools.share_note.contains("未发送"));
            assert!(std::sync::Arc::ptr_eq(
                cache.tools.unsent.as_ref().unwrap(),
                &files
            ));
            assert!(std::sync::Arc::ptr_eq(
                pending.borrow().as_ref().unwrap(),
                &files
            ));
            assert!(cache.tools.submissions.is_empty() && !cache.tools.transfers_busy());
        }
        FAIL.set(false);
        let files = tx.borrow().tools.unsent.clone().unwrap();
        handle(Some(7), &tx, Request::Send(target, files)).await;
        assert_eq!(calls("smartshare.midrop.createSendTask").len(), 1);
        assert!(
            tx.borrow()
                .pending_send
                .as_ref()
                .unwrap()
                .borrow()
                .is_none()
        );
        simulate(
            &tx,
            "smartshare.midrop.event.createSendTaskResult",
            json!({"deviceId":123,"taskId":0,"result":301,"fileCount":1}),
        );
        assert!(tx.borrow().tools.staged.is_empty());
        Ok(())
    }
    #[test]
    fn ambiguous_receipts_do_not_claim_or_delete_a_different_archive() {
        let mut tools = Tools::default();
        for path in ["first.zip", "second.zip"] {
            tools.staged.push(StagedArchive {
                path: path.into(),
                device: "123".into(),
                task: None,
                nonce: None,
                submitted: Instant::now(),
                complete: false,
            });
        }
        let result = "smartshare.midrop.event.createSendTaskResult";
        tools.event(result, &json!({"deviceId":123,"taskId":8,"result":0}));
        assert!(tools.staged.iter().all(|a| a.task.is_none()));
        tools.event(
            result,
            &json!({"deviceId":123,"taskId":0,"result":301,"fileCount":1}),
        );
        assert_eq!(tools.staged.len(), 2);
        let created = json!({"deviceId":123,"taskId":8,"task":{"nounce":9,"files":[{"fileName":"first.zip"}]}});
        tools.event("smartshare.midrop.event.taskCreated", &created);
        tools.event(result, &json!({"deviceId":123,"taskId":8,"result":0}));
        assert_eq!(tools.staged[0].task, Some(8));
        assert_eq!(tools.staged[1].task, None);
        let finished = "smartshare.midrop.event.taskSucceeded";
        for event in [
            json!({"deviceId":123,"taskId":8}),
            json!({"deviceId":123,"taskId":8,"task":{"nounce":10,"files":[{"fileName":"first.zip"}]}}),
            json!({"deviceId":123,"taskId":8,"task":{"nounce":9,"files":[{"fileName":"other.zip"}]}}),
        ] {
            tools.event(finished, &event);
            assert!(!tools.staged[0].complete);
        }
        tools.event(finished, &created);
        assert!(tools.staged[0].complete);
        assert!(!tools.staged[1].complete);
    }
    #[tokio::test]
    async fn late_failure_after_loose_file_does_not_remove_next_zip() -> Result<()> {
        let tx = context();
        handle(Some(7), &tx, Request::Share).await;
        let target = tx.borrow().tools.targets[0].clone();
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("a.txt");
        std::fs::write(&path, b"abc")?;
        for source in [path, temp.path().to_owned()] {
            handle(Some(7), &tx, Request::Send(target.clone(), [source].into())).await;
        }
        let zip = tx.borrow().tools.staged[0].path.clone();
        simulate(
            &tx,
            "smartshare.midrop.event.createSendTaskResult",
            json!({"deviceId":123,"taskId":0,"result":301,"fileCount":1}),
        );
        let retained = zip.is_file();
        simulate(
            &tx,
            "smartshare.midrop.event.taskSucceeded",
            json!({"deviceId":123,"taskId":42,"task":{"files":[{"fileName":zip.file_name().unwrap().to_str().unwrap()}]}}),
        );
        cleanup_staged(&tx).await;
        assert!(retained);
        assert!(!zip.exists());
        Ok(())
    }
    #[test]
    fn create_send_result_failure_cleans_archive_and_reports() -> Result<()> {
        let tx = context();
        let directory = tempfile::Builder::new()
            .prefix("XiaomiConnect-Send-")
            .tempdir()?;
        let name = directory
            .path()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let path = directory.path().join(format!("{name}.zip"));
        std::fs::write(&path, b"zip")?;
        let _root = directory.keep();
        tx.send_modify(|c| {
            c.tools.share_open = true;
            c.tools.submissions.insert("123".into(), 1);
            c.tools.staged.push(StagedArchive {
                path: path.clone(),
                device: "123".into(),
                task: None,
                nonce: None,
                submitted: Instant::now(),
                complete: false,
            });
        });
        simulate(
            &tx,
            "smartshare.midrop.event.createSendTaskResult",
            json!({"deviceId":123,"taskId":0,"result":301,"fileCount":1}),
        );
        assert!(tx.borrow().tools.staged.is_empty());
        assert!(!path.exists());
        let note = &tx.borrow().tools.share_note;
        assert!(note.contains("未能创建发送任务") && !note.contains("301"));
        Ok(())
    }
    #[test]
    fn clip_files_and_picture_are_bounded() {
        let image = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/lskAAAAASUVORK5CYII=";
        let items = clips(&json!({"list":[
            {"seqId":7,"deviceId":"a","thumbnailData":[{"dataType":1,"transferData":image}]},
            {"seqId":8,"deviceId":"a","thumbnailData":[{"dataType":"2","fileName":"/hidden/one.zip"},{"dataType":2,"fileName":"two.mp4"},{"dataType":2,"fileName":"three.png"}]}
        ]}));
        assert!(items[0].image.is_some());
        assert_eq!(items[1].icons.len(), 3);
        assert_eq!(items[1].preview, "one.zip、two.mp4 · 共 3 项");
        assert!(thumbnail(&json!("bad")).is_none());
        assert!(thumbnail(&json!("a".repeat(1048577))).is_none());
    }
    #[test]
    fn incremental_nearby_and_progress_do_not_regress() {
        let mut t = Tools {
            share_open: true,
            ..Default::default()
        };
        for method in ["deviceAdded", "deviceUpdated"] {
            assert!(t.event(
                &format!("smartshare.midrop.event.{method}"),
                &json!({"device":{"id":"22","name":method}})
            ));
        }
        assert_eq!(t.targets.len(), 1);
        assert_eq!(t.targets[0].name, "deviceUpdated");
        assert!(t.event("smartshare.midrop.event.deviceRemoved", &json!({"id":22})));
        assert!(t.targets.is_empty());
        t.tasks = task_rows(
            &json!({"statuses":[{"state":5,"deviceId":22,"taskId":4,"type":0}]}),
            &Value::Null,
        );
        for n in [42, 19] {
            t.event(
                "smartshare.midrop.event.updateProgress",
                &json!({"deviceId":22,"taskId":4,"currentProgress":n,"totalProgress":100}),
            );
        }
        assert_eq!(t.tasks[0].percent(), Some(42));
    }
    #[tokio::test]
    async fn hidden_completed_task_does_not_hide_reused_id() {
        let tx = context();
        let status = |state| {
            TASK_STATUS.with_borrow_mut(|v| {
                *v = Some(json!({"statuses":[{"state":state,"deviceId":2,"taskId":19,"type":0}]}))
            })
        };
        status(12);
        handle(Some(7), &tx, Request::Share).await;
        let task = tx.borrow().tools.tasks[0].clone();
        handle(Some(7), &tx, Request::HideTask(task)).await;
        fetch_tasks(Some(7), &tx).await;
        assert!(tx.borrow().tools.tasks.is_empty());
        status(5);
        fetch_tasks(Some(7), &tx).await;
        let active = tx.borrow().tools.tasks[0].clone();
        handle(Some(7), &tx, Request::HideTask(active)).await;
        assert_eq!(tx.borrow().tools.tasks.len(), 1);
    }
    #[tokio::test]
    async fn active_archive_survives_thirty_minutes() {
        let tx = context();
        TASK_STATUS.with_borrow_mut(|v| {
            *v = Some(json!({"statuses":[{"state":5,"deviceId":2,"taskId":19,"type":0}]}))
        });
        tx.send_modify(|c| {
            c.tools.staged.push(StagedArchive {
                path: PathBuf::from("unwritten.zip"),
                device: "2".into(),
                task: Some(19),
                nonce: None,
                submitted: Instant::now() - Duration::from_secs(1900),
                complete: false,
            })
        });
        tick(Some(7), &tx).await;
        assert_eq!(tx.borrow().tools.staged.len(), 1);
        assert!(tx.borrow().tools.staged[0].submitted.elapsed() < Duration::from_secs(5));
    }
}
