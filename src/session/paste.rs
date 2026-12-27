// Paste is bound to the window visible before the panel took focus.
// Never enumerate unrelated windows or fall back to another foreground app.
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
};

#[derive(Clone, PartialEq, Eq)]
pub struct PasteTarget {
    handle: usize,
    process: u32,
    thread: u32,
    title: String,
}
impl PasteTarget {
    pub fn capture() -> Option<Self> {
        unsafe { Self::inspect(GetForegroundWindow() as usize) }
    }
    fn inspect(handle: usize) -> Option<Self> {
        let hwnd = handle as *mut std::ffi::c_void;
        let mut process = 0;
        let mut title = [0u16; 512];
        let mut class = [0u16; 128];
        unsafe {
            if hwnd.is_null()
                || hwnd == GetShellWindow()
                || hwnd == GetDesktopWindow()
                || IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
            {
                return None;
            }
            let thread = GetWindowThreadProcessId(hwnd, &mut process);
            if thread == 0 || process == 0 || process == std::process::id() {
                return None;
            }
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if len == 0
                || matches!(
                    String::from_utf16_lossy(&class[..len as usize]).as_str(),
                    "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "NotifyIconOverflowWindow"
                        | "Progman"
                        | "WorkerW"
                        | "#32768"
                )
            {
                return None;
            }
            let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) as usize;
            if n == 0 || n >= title.len() - 1 {
                return None;
            }
            let title = String::from_utf16(&title[..n]).ok()?;
            if title.trim().is_empty() || title.chars().any(char::is_control) {
                return None;
            }
            Some(Self {
                handle,
                process,
                thread,
                title,
            })
        }
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn activate(&self) -> bool {
        Self::inspect(self.handle).as_ref() == Some(self)
            && unsafe { SetForegroundWindow(self.handle as *mut _) != 0 }
            && Self::capture().as_ref() == Some(self)
    }
    pub(super) fn ready(&self, confirmed: Instant) -> bool {
        self.matches_at(Self::capture().as_ref(), confirmed.elapsed())
    }
    fn matches_at(&self, foreground: Option<&Self>, elapsed: Duration) -> bool {
        foreground == Some(self) && elapsed < Duration::from_secs(2)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paste_requires_unchanged_foreground_and_recent_confirmation() {
        let target = PasteTarget {
            handle: 4,
            process: 7,
            thread: 3,
            title: "文档".into(),
        };
        assert!(target.matches_at(Some(&target), Duration::ZERO));
        assert!(!target.matches_at(None, Duration::ZERO));
        assert!(!target.matches_at(Some(&target), Duration::from_secs(2)));
        for other in [
            PasteTarget {
                handle: 5,
                ..target.clone()
            },
            PasteTarget {
                process: 8,
                ..target.clone()
            },
            PasteTarget {
                thread: 4,
                ..target.clone()
            },
            PasteTarget {
                title: "另一文档".into(),
                ..target.clone()
            },
        ] {
            assert!(!target.matches_at(Some(&other), Duration::ZERO));
        }
    }
}
