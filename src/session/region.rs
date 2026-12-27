use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_USERS},
};
const GEO: &str = r"Control Panel\International\Geo";
const USER: &str = r"Software\MI\micont\GeoOverride";
const SYSTEM: &str = r"S-1-5-18\Software\MI\micont\GeoOverride";

fn read(root: &RegKey, key: &str, name: &str) -> Result<Option<String>, ()> {
    match root.open_subkey(key).and_then(|k| k.get_value(name)) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}
fn valid(v: &str) -> bool {
    v.trim().len() == 2 && v.trim().bytes().all(|b| b.is_ascii_alphabetic())
}
fn label(v: &Result<Option<String>, ()>) -> String {
    match v {
        Ok(Some(s)) if valid(s) => s.trim().to_ascii_uppercase(),
        Ok(Some(_)) => "格式异常".into(),
        Ok(None) => "未设置".into(),
        Err(_) => "无法读取".into(),
    }
}
fn record(value: &Result<Option<String>, ()>, state: Result<Option<String>, ()>) -> &'static str {
    let s = match state {
        Ok(Some(s)) => s,
        Ok(None) => return "无还原记录",
        _ => return "记录不可读",
    };
    let mut fields = s.split('|');
    let (Some("v1"), Some(code)) = (fields.next(), fields.next()) else {
        return "还原记录异常";
    };
    if !valid(code) {
        return "还原记录异常";
    }
    match value {
        Ok(Some(v)) if v.eq_ignore_ascii_case(code) => "与记录一致",
        Err(_) => "无法核对",
        _ => "与记录不符",
    }
}
pub fn summary() -> String {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let system = RegKey::predef(HKEY_USERS);
    let a = read(&user, USER, "Name");
    let b = read(&system, SYSTEM, "Name");
    let state = match (&a, &b) {
        (Ok(None), Ok(None)) => "无地区覆盖",
        (Ok(Some(x)), Ok(Some(y))) if valid(x) && x.eq_ignore_ascii_case(y) => "两处覆盖一致",
        (Err(_), _) | (_, Err(_)) => "无法完整核对",
        _ => "覆盖值异常或不一致",
    };
    let mut msg = format!(
        "Windows 地区 · {}   {}\n用户 · {}（{}）\n服务 · {}（{}）",
        label(&read(&user, GEO, "Name")),
        state,
        label(&a),
        record(&a, read(&user, USER, "MiPCMPatch.Name.State")),
        label(&b),
        record(&b, read(&system, SYSTEM, "MiPCMPatch.Name.State"))
    );
    let old = read(&user, GEO, "XCN");
    let last = read(&user, r"Software\MI\micont", "MiPCMPatch.XCN.State");
    if old != Ok(None) || last != Ok(None) {
        msg.push_str(&format!(
            "\n旧版 XCN · {}（{}）",
            label(&old),
            record(&old, last)
        ))
    }
    msg
}
#[test]
fn distinguish_invalid_missing_and_inaccessible_regions() {
    assert_eq!(label(&Ok(Some("cn".into()))), "CN");
    assert_eq!(label(&Ok(None)), "未设置");
    assert_eq!(label(&Err(())), "无法读取");
    assert_eq!(label(&Ok(Some("中国".into()))), "格式异常");
    assert_eq!(
        record(&Ok(Some("CN".into())), Ok(Some("v1|US|CN".into()))),
        "与记录不符"
    );
}
