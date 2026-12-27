use super::*;

pub const MOUSE: [(&str, &str); 4] = [
    ("MMouseButtonDown", "鼠标中键"),
    ("RMouseButtonDown", "鼠标右键"),
    ("XMouseButtonDown", "鼠标侧键 1"),
    ("XMouseButtonDown2", "鼠标侧键 2"),
];
pub const ACTIONS: [(u8, &str); 4] = [
    (1, "返回上一级"),
    (2, "返回桌面"),
    (3, "最近任务"),
    (10, "打开剪贴板"),
];

pub fn label(key: &str) -> &str {
    if key.is_empty() {
        return "未设置";
    }
    MOUSE
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(key, |(_, s)| *s)
}
fn api(state: u8) -> Result<&'static str> {
    match state {
        1..=3 => Ok("smartshare.desktop"),
        10 => Ok("smartshare.relayBox.clipboardSync"),
        _ => bail!("未知快捷键操作"),
    }
}
fn parts(key: &str) -> Result<(&str, &str)> {
    if key.is_empty() || MOUSE.iter().any(|(k, _)| *k == key) {
        return Ok((key, ""));
    }
    let (a, b) = key.split_once('+').context("缺少组合键")?;
    ensure!(
        matches!(a, "Ctrl" | "Alt" | "Shift")
            && (matches!(b.as_bytes(), [b'A'..=b'Z' | b'0'..=b'9'])
                || (1..=12).any(|n| b == format!("F{n}"))),
        "不支持此组合键"
    );
    Ok((a, b))
}
async fn get(owner: Option<u32>, state: u8) -> Result<String> {
    let data = rpc(
        owner,
        &format!("{}.getShortcutKey", api(state)?),
        json!({"state":state}),
    )
    .await?;
    ensure!(data["state"] == state, "快捷键编号不匹配");
    let mut keys = Vec::new();
    for field in ["firstKey", "secondKey"] {
        match data.get(field) {
            Some(Value::Null) => (),
            Some(Value::String(s)) => {
                if !s.is_empty() {
                    keys.push(s.as_str())
                }
            }
            _ => bail!("快捷键格式错误"),
        }
    }
    let key = keys.join("+");
    Ok(if key == "--" { String::new() } else { key })
}
pub(super) async fn read(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    clipboard: bool,
) -> Result<()> {
    let mut complete = true;
    for (state, _) in ACTIONS {
        if clipboard != (state == 10) {
            continue;
        }
        let value = get(owner, state).await.ok();
        complete &= value.is_some();
        tx.send_modify(|c| {
            c.more.settings.shortcuts.insert(state, value);
        });
    }
    ensure!(complete, "部分快捷键未能读取，请刷新后核对");
    Ok(())
}
pub(super) async fn set(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    state: u8,
    old: String,
    key: String,
) -> Result<()> {
    update(owner, tx, state, old, key, false).await
}
pub(super) async fn update(
    owner: Option<u32>,
    tx: &watch::Sender<Cache>,
    state: u8,
    old: String,
    key: String,
    force: bool,
) -> Result<()> {
    let attempt = (state, old.clone(), key.clone());
    if force {
        ensure!(
            tx.borrow().more.settings.conflict.as_ref() == Some(&attempt),
            "冲突请求已失效"
        )
    }
    tx.send_modify(|c| c.more.settings.conflict = None);
    let owner = Some(require_owner(owner)?);
    let api = api(state)?;
    let (first, second) = parts(&key)?;
    ensure!(old != key, "快捷键未变化");
    let actual = get(owner, state).await?;
    if actual != old {
        tx.send_modify(|c| {
            c.more.settings.shortcuts.insert(state, Some(actual));
        });
        bail!("快捷键已变化，请重新选择")
    }
    if !key.is_empty() {
        let check = rpc(
            owner,
            &format!("{api}.checkShortcut"),
            json!({"state":state,"firstKey":first,"secondKey":second,"thirdKey":""}),
        )
        .await?;
        let available = check["available"]
            .as_bool()
            .context("无法确认快捷键是否可用")?;
        if !available && !force {
            tx.send_modify(|c| c.more.settings.conflict = Some(attempt));
            bail!("快捷键冲突，请更换或再次确认覆盖")
        }
    }
    rpc(
        owner,
        &format!("{api}.updateShortcutKey"),
        json!({"state":state,"firstKey":first,"secondKey":second}),
    )
    .await?;
    let result = get(owner, state).await;
    tx.send_modify(|c| {
        c.more
            .settings
            .shortcuts
            .insert(state, result.as_ref().ok().cloned());
    });
    ensure!(result? == key, "快捷键未生效，已刷新当前值");
    note(tx, "快捷键已更新");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_combinations() {
        for key in ["Ctrl+Z", "Alt+0", "Shift+F12", "XMouseButtonDown2", ""] {
            assert!(parts(key).is_ok())
        }
        for key in [
            "Ctrl+Shift+A",
            "Alt+F0",
            "Alt+F13",
            "Ctrl+",
            "Win+A",
            "Shift+中",
        ] {
            assert!(parts(key).is_err())
        }
        assert!(api(4).is_err());
    }
    #[tokio::test]
    async fn clipboard_conflict_and_stale_selection_do_not_write() {
        let (tx, _) = watch::channel(Cache::default());
        SENT.with_borrow_mut(|v| v.clear());
        REPLIES.with_borrow_mut(|v| {
            v.insert(
                "smartshare.relayBox.clipboardSync.getShortcutKey".into(),
                json!({"state":10,"firstKey":"Ctrl","secondKey":"A"}),
            );
            v.insert(
                "smartshare.relayBox.clipboardSync.checkShortcut".into(),
                json!({"available":false}),
            );
        });
        for old in ["Ctrl+B", "Ctrl+A"] {
            assert!(
                set(Some(1), &tx, 10, old.into(), "Alt+V".into())
                    .await
                    .is_err()
            )
        }
        SENT.with_borrow(|v| {
            assert_eq!(v.len(), 3);
            assert!(v[2].0.ends_with(".checkShortcut"));
            assert_eq!(v[2].1["thirdKey"], "");
        });
        REPLIES.with_borrow_mut(|v| v.clear());
    }
    #[tokio::test]
    async fn clear_skips_conflict_check_and_verifies_readback() {
        let (tx, _) = watch::channel(Cache::default());
        SENT.with_borrow_mut(|v| v.clear());
        REPLIES.with_borrow_mut(|v| {
            v.insert(
                "smartshare.desktop.getShortcutKey".into(),
                json!({"state":2,"firstKey":"MMouseButtonDown","secondKey":""}),
            );
        });
        assert!(get(Some(1), 1).await.is_err());
        assert!(
            set(Some(1), &tx, 2, "MMouseButtonDown".into(), String::new())
                .await
                .is_err()
        );
        SENT.with_borrow(|v| {
            assert_eq!(v.len(), 4);
            assert!(v[2].0.ends_with(".updateShortcutKey"));
            assert_eq!(v[2].1["firstKey"], "");
        });
        REPLIES.with_borrow_mut(|v| v.clear());
    }
    #[tokio::test]
    async fn override_must_match_prior_explicit_conflict() {
        let (tx, _) = watch::channel(Cache::default());
        SENT.with_borrow_mut(|v| v.clear());
        REPLIES.with_borrow_mut(|v| {
            v.insert(
                "smartshare.desktop.getShortcutKey".into(),
                json!({"state":1,"firstKey":"Ctrl","secondKey":"Z"}),
            );
            v.insert(
                "smartshare.desktop.checkShortcut".into(),
                json!({"available":false}),
            );
        });
        assert!(
            update(Some(1), &tx, 1, "Ctrl+Z".into(), "Ctrl+T".into(), true)
                .await
                .is_err()
        );
        assert!(
            set(Some(1), &tx, 1, "Ctrl+Z".into(), "Ctrl+T".into())
                .await
                .is_err()
        );
        assert!(
            update(Some(1), &tx, 1, "Ctrl+Z".into(), "Ctrl+Y".into(), true)
                .await
                .is_err()
        );
        SENT.with_borrow(|v| assert!(!v.iter().any(|r| r.0.ends_with(".updateShortcutKey"))));
        let err = update(Some(1), &tx, 1, "Ctrl+Z".into(), "Ctrl+T".into(), true)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("未生效"));
        assert!(tx.borrow().more.settings.conflict.is_none());
        SENT.with_borrow(|v| {
            assert_eq!(
                v.iter()
                    .filter(|r| r.0.ends_with(".updateShortcutKey"))
                    .count(),
                1
            )
        });
        REPLIES.with_borrow_mut(|v| v.clear());
    }
}
