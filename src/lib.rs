fn invoke(method: &str, body: &str) -> Vec<u8> {
    // Thrift binary v1, CALL InvokeJson, seq=1. No frame length.
    let mut bytes = b"\x80\x01\x00\x01\x00\x00\x00\x0aInvokeJson\x00\x00\x00\x01".to_vec();
    for (id, s) in [(1, method), (2, body)] {
        bytes.extend([11, 0, id]);
        bytes.extend((s.len() as u32).to_be_bytes());
        bytes.extend(s.as_bytes());
    }
    bytes.push(0);
    bytes
}
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Storage::FileSystem::{SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT},
    System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Query {
    Cpu,
    Devices,
}
use Query::*;

impl Query {
    fn target(self) -> (&'static str, &'static str) {
        match self {
            Cpu => (r"\\.\pipe\mi_pc_business_thrift", "XiaomiHost.exe"),
            Devices => (
                r"\\.\pipe\xpm2_mi_smart_share_host_thrift_v1",
                r"MiSmartShare\MiSmartShareHost.exe",
            ),
        }
    }
    fn request(self) -> Vec<u8> {
        let (method,body)=match self{
 Cpu=>("get_cpu_basic_info","{}".to_owned()),
 Devices=>("Invoke",json!({"jsonrpc":"2.0","method":"smartshare.deviceCenter.getDeviceList","params":{},"id":1}).to_string())};
        invoke(method, &body)
    }
    fn summary(self, v: Value) -> Result<String> {
        let obj = match self {
            Cpu => &v,
            Devices => {
                ensure!(
                    v.get("error").is_none(),
                    "JSON-RPC error code={:?}",
                    v["error"]["code"].as_i64()
                );
                ensure!(v["id"] == 1, "unexpected RPC id");
                &v["result"]
            }
        };
        let code = obj["code"]
            .as_i64()
            .or_else(|| obj["code"].as_str()?.parse().ok())
            .context("missing code")?;
        ensure!(code == 0, "business code={code}");
        let data = &obj["data"];
        Ok(match self {
            Cpu => {
                ensure!(
                    data["cpu_name"].is_string()
                        && !data["core_count"].is_null()
                        && !data["thread_count"].is_null(),
                    "missing CPU fields"
                );
                "cpu_name/core_count/thread_count present".into()
            }
            Devices => format!(
                "devices={} cached={}",
                data["devices"].as_array().context("missing devices")?.len(),
                data["devicesAreCached"]
                    .as_bool()
                    .context("missing cache flag")?
            ),
        })
    }
}

fn reply(mut r: impl Read) -> Result<Value> {
    let mut head = [0; 25];
    r.read_exact(&mut head)?;
    ensure!(
        &head == b"\x80\x01\x00\x02\x00\x00\x00\x0aInvokeJson\x00\x00\x00\x01\x0b\x00\x00",
        "unexpected Thrift reply"
    );
    let mut size = [0; 4];
    r.read_exact(&mut size)?;
    let n = u32::from_be_bytes(size) as usize;
    ensure!(n <= 4 * 1024 * 1024, "reply too large");
    let mut body = vec![0; n];
    r.read_exact(&mut body)?;
    let mut stop = [0];
    r.read_exact(&mut stop)?;
    ensure!(stop == [0], "missing STOP");
    Ok(serde_json::from_slice(&body)?)
}

fn verify(pipe: &impl AsRawHandle, exe: &str) -> Result<u32> {
    let mut pid = 0;
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    // Handles stay alive for each Win32 call. OwnedHandle releases the process handle.
    unsafe {
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return Err(std::io::Error::last_os_error()).context(format!("open PID {pid}"));
        }
        let proc = OwnedHandle::from_raw_handle(h);
        if QueryFullProcessImageNameW(proc.as_raw_handle(), 0, path.as_mut_ptr(), &mut len) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    let actual = String::from_utf16(&path[..len as usize])?;
    ensure!(
        [
            r"C:\Program Files\XiaomiConnect\Runtime",
            r"C:\Program Files\HyperFluent\Runtime",
            r"C:\Program Files\MI\XiaomiPCManager"
        ]
        .iter()
        .any(|root| actual.eq_ignore_ascii_case(&format!(r"{root}\6.0.2.47\{exe}"))),
        "unrecognized host PID {pid}"
    );
    Ok(pid)
}

fn run(q: Query) -> Result<String> {
    let start = Instant::now();
    let (name, exe) = q.target();
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(name)
        .context("connect")?;
    let pid = verify(&pipe, exe).context("verify")?;
    let rpc = Instant::now();
    eprintln!(
        "{q:?} PID={pid} runtime=6.0.2.47 connect+verify={:?}",
        start.elapsed()
    );
    pipe.write_all(&q.request()).context("send")?;
    let v = reply(pipe).context("receive")?;
    let info = q.summary(v)?;
    Ok(format!("{info} rpc={:?}", rpc.elapsed()))
}

fn collect(rx: mpsc::Receiver<(Query, Result<String>)>, budget: Duration) -> Result<()> {
    let start = Instant::now();
    let mut pending = vec![Cpu, Devices];
    let mut ok = 0;
    while !pending.is_empty() {
        let (q, result) = rx
            .recv_timeout(budget.saturating_sub(start.elapsed()))
            .with_context(|| format!("pending {pending:?}"))?;
        pending.retain(|p| *p != q);
        match result {
            Ok(s) => {
                println!("{q:?} {s}");
                ok += 1
            }
            Err(e) => eprintln!("{q:?} {e:#}"),
        }
    }
    if ok != 2 {
        bail!("{ok}/2 passed")
    }
    Ok(())
}

pub mod managed;
pub mod session;
pub mod signature;
pub fn probe() -> Result<()> {
    if std::env::args().len() > 1 {
        return session::entry();
    }
    // One-shot CLI only. Process exit releases even a stalled synchronous pipe.
    let (tx, rx) = mpsc::channel();
    for q in [Cpu, Devices] {
        let tx = tx.clone();
        thread::spawn(move || {
            let _ = tx.send((q, run(q)));
        });
    }
    drop(tx);
    collect(rx, Duration::from_secs(16))
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEAD: &[u8] = b"\x80\x01\x00\x02\x00\x00\x00\x0aInvokeJson\x00\x00\x00\x01\x0b\x00\x00";
    #[test]
    fn cached_and_empty() {
        for (items, flag, expected) in [
            (json!([]), false, "devices=0 cached=false"),
            (json!([{}, {}, {}]), true, "devices=3 cached=true"),
        ] {
            let body=json!({"id":1,"result":{"code":0,"data":{"devices":items,"devicesAreCached":flag}}}).to_string();
            let frame = [
                HEAD,
                &(body.len() as u32).to_be_bytes(),
                body.as_bytes(),
                &[0],
            ]
            .concat();
            assert_eq!(
                Devices.summary(reply(&frame[..]).unwrap()).unwrap(),
                expected
            );
        }
    }
    #[test]
    fn invalid_frames() {
        let frame = [HEAD, &2u32.to_be_bytes(), b"{}", &[0]].concat();
        for idx in [3, 8, 21, 22, 25, 31] {
            let mut bad = frame.clone();
            bad[idx] ^= 1;
            assert!(reply(&bad[..]).is_err());
        }
        assert!(reply(&frame[..30]).is_err());
    }
    #[test]
    fn errors_are_not_empty_lists() {
        assert!(Devices.summary(json!({"error":{"code":-1}})).is_err());
        assert!(
            Devices
                .summary(json!({"id":1,"result":{"code":1}}))
                .is_err()
        );
        assert!(
            Devices
                .summary(json!({"id":1,"result":{"code":0,"data":{}}}))
                .is_err()
        );
        assert!(Cpu.summary(json!({"code":-1})).is_err());
    }
    #[test]
    fn stalled_worker() {
        let (tx, rx) = mpsc::channel();
        tx.send((Cpu, Ok("ok".into()))).unwrap();
        assert!(
            collect(rx, Duration::from_millis(10))
                .unwrap_err()
                .to_string()
                .contains("Devices")
        );
    }
    #[test]
    fn absent_host() {
        let err = OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(
                r"\\.\pipe\xiaomi-probe-missing-{}",
                std::process::id()
            ))
            .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    }
}
