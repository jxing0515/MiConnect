use windows_sys::Win32::{Foundation::*, System::Services::*};

const NAMES: [&str; 6] = [
    "XiaomiService",
    "MAFSvr",
    "micont_service",
    "DistributedService",
    "handoff_service",
    "dist_service",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Stopped,
    Starting,
    Stopping,
    Paused,
    Pending,
    Missing,
    AccessDenied,
    Error(u32),
}

impl State {
    fn from_error(code: u32) -> Self {
        match code {
            ERROR_ACCESS_DENIED => Self::AccessDenied,
            ERROR_SERVICE_DOES_NOT_EXIST => Self::Missing,
            other => Self::Error(other),
        }
    }

    fn from_status(status: u32) -> Self {
        match status {
            SERVICE_RUNNING => Self::Running,
            SERVICE_STOPPED => Self::Stopped,
            SERVICE_START_PENDING => Self::Starting,
            SERVICE_STOP_PENDING => Self::Stopping,
            SERVICE_PAUSED => Self::Paused,
            SERVICE_CONTINUE_PENDING | SERVICE_PAUSE_PENDING => Self::Pending,
            other => Self::Error(other),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServiceReport(pub Vec<(&'static str, State)>);

impl ServiceReport {
    pub fn ready(&self) -> bool {
        self.0.len() == NAMES.len() && self.0.iter().all(|(_, s)| *s == State::Running)
    }

    pub fn stopped(&self) -> usize {
        self.0.iter().filter(|(_, s)| *s == State::Stopped).count()
    }

    pub fn description(&self) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        let mut groups = Vec::new();
        for (state, label) in [
            (State::Running, "运行"),
            (State::Stopped, "停止"),
            (State::Starting, "启动中"),
            (State::Stopping, "停止中"),
            (State::Paused, "暂停"),
            (State::Pending, "切换中"),
            (State::Missing, "缺失"),
            (State::AccessDenied, "拒绝访问"),
        ] {
            let count = self.0.iter().filter(|(_, s)| *s == state).count();
            if count != 0 {
                groups.push(format!("{label} {count}"));
            }
        }
        let errors = self
            .0
            .iter()
            .filter(|(_, s)| matches!(s, State::Error(_)))
            .count();
        if errors != 0 {
            groups.push(format!("查询错误 {errors}"));
        }
        Some(groups.join(" · "))
    }

    fn transitioning(&self) -> bool {
        self.0
            .iter()
            .any(|(_, s)| matches!(s, State::Starting | State::Stopping | State::Pending))
    }
}

pub(super) fn snapshot() -> ServiceReport {
    unsafe {
        let manager = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if manager.is_null() {
            let state = State::from_error(GetLastError());
            return ServiceReport(NAMES.map(|name| (name, state)).to_vec());
        }
        let states = NAMES.map(|name| {
            let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
            let service = OpenServiceW(manager, wide.as_ptr(), SERVICE_QUERY_STATUS);
            if service.is_null() {
                return (name, State::from_error(GetLastError()));
            }
            let mut status = SERVICE_STATUS::default();
            let state = if QueryServiceStatus(service, &mut status) != 0 {
                State::from_status(status.dwCurrentState)
            } else {
                State::from_error(GetLastError())
            };
            CloseServiceHandle(service);
            (name, state)
        });
        CloseServiceHandle(manager);
        ServiceReport(states.to_vec())
    }
}

async fn query() -> ServiceReport {
    tokio::task::spawn_blocking(snapshot)
        .await
        .unwrap_or_else(|_| {
            ServiceReport(
                NAMES
                    .map(|name| (name, State::Error(ERROR_GEN_FAILURE)))
                    .to_vec(),
            )
        })
}

pub(super) async fn preflight() -> ServiceReport {
    let mut report = query().await;
    let start = super::Instant::now();
    while report.transitioning() && start.elapsed() < super::Duration::from_secs(8) {
        super::sleep(super::Duration::from_millis(250)).await;
        report = query().await;
    }
    println!("services ready={} states={:?}", report.ready(), report.0);
    report
}

pub(super) async fn check(tx: &super::watch::Sender<super::Cache>) {
    let report = query().await;
    tx.send_if_modified(|c| {
        if c.services == report {
            return false;
        }
        println!("services ready={} states={:?}", report.ready(), report.0);
        c.services = report;
        true
    });
}

pub(super) fn managed() -> bool {
    std::env::var_os("XIAOMICONNECT_RESTORE_EVENT").is_some()
}

// The ordinary frontend can attest to an idle, closed host. The elevated
// worker independently checks process ownership before restoring services.
pub(super) fn host_opened() {
    use windows_sys::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    let Ok(name) = std::env::var("XIAOMICONNECT_HOST_OPENED_EVENT") else {
        return;
    };
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, wide.as_ptr());
        if !event.is_null() {
            SetEvent(event);
            CloseHandle(event);
        }
    }
}

pub(super) fn cleanup_signal(ready: bool) {
    use windows_sys::Win32::System::Threading::{
        EVENT_MODIFY_STATE, OpenEventW, ResetEvent, SetEvent,
    };
    let Ok(name) = std::env::var("XIAOMICONNECT_RESTORE_EVENT") else {
        return;
    };
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, wide.as_ptr());
        if !event.is_null() {
            if ready {
                SetEvent(event);
            } else {
                ResetEvent(event);
            }
            CloseHandle(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_mapping_includes_inaccessible_missing_and_pending() {
        for (raw, expected) in [
            (SERVICE_RUNNING, State::Running),
            (SERVICE_STOPPED, State::Stopped),
            (SERVICE_START_PENDING, State::Starting),
            (SERVICE_STOP_PENDING, State::Stopping),
            (SERVICE_PAUSED, State::Paused),
            (SERVICE_CONTINUE_PENDING, State::Pending),
        ] {
            assert_eq!(State::from_status(raw), expected);
        }
        assert_eq!(State::from_error(5), State::AccessDenied);
        assert_eq!(State::from_error(1060), State::Missing);
        assert_eq!(State::from_error(123), State::Error(123));
    }

    #[test]
    fn readiness_requires_every_service_running() {
        assert!(!ServiceReport::default().ready());
        let mut report = ServiceReport(NAMES.map(|name| (name, State::Running)).to_vec());
        assert!(report.ready());
        for state in [
            State::AccessDenied,
            State::Missing,
            State::Error(123),
            State::Starting,
            State::Stopping,
        ] {
            report.0[0].1 = state;
            assert_eq!(report.stopped(), 0);
            assert!(!report.ready());
        }
        report.0[0].1 = State::Stopped;
        assert_eq!(report.stopped(), 1);
        report.0[0].1 = State::Running;
        assert!(report.ready());
    }
}
