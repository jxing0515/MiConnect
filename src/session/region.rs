use winreg::{RegKey, enums::HKEY_CURRENT_USER};
const GEO: &str = r"Control Panel\International\Geo";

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
        Ok(Some(_)) => "格式无法识别".into(),
        Ok(None) => "未设置".into(),
        Err(_) => "无法读取".into(),
    }
}
pub fn summary() -> String {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    format!("系统地区 · {}", label(&read(&user, GEO, "Name")))
}
#[test]
fn distinguish_invalid_missing_and_inaccessible_regions() {
    assert_eq!(label(&Ok(Some("cn".into()))), "CN");
    assert_eq!(label(&Ok(None)), "未设置");
    assert_eq!(label(&Err(())), "无法读取");
    assert_eq!(label(&Ok(Some("中国".into()))), "格式无法识别");
}
