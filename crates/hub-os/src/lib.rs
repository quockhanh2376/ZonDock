//! Native window helpers (spec §4 hub-os). Windows today; other platforms report Unsupported.
//!
//! The hook records the window the user typed the prompt in; the widget later brings that same
//! window forward, after checking the handle still belongs to the same program.

/// A top-level window as seen when the prompt was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    /// Native handle as a decimal string.
    pub id: String,
    /// Executable file name of the owning process, e.g. `WindowsTerminal.exe`.
    pub app: String,
    pub title: String,
}

/// Outcome of a focus request (spec §9 `focus_session`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The window is in front now.
    Window,
    /// The window is gone, or its handle now belongs to another program.
    Unavailable,
    /// The window exists but the OS refused to bring it forward.
    Denied,
    Unsupported,
}

impl Focus {
    pub fn as_str(self) -> &'static str {
        match self {
            Focus::Window => "window",
            Focus::Unavailable => "unavailable",
            Focus::Denied => "denied",
            Focus::Unsupported => "unsupported",
        }
    }
}

#[cfg(windows)]
pub use win::{focus_window, foreground_window};

#[cfg(not(windows))]
pub fn foreground_window() -> Option<WindowInfo> {
    None
}

#[cfg(not(windows))]
pub fn focus_window(_id: &str, _app: &str) -> Focus {
    Focus::Unsupported
}

#[cfg(windows)]
mod win {
    use super::{Focus, WindowInfo};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HWND},
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
            SetForegroundWindow, ShowWindow, SW_RESTORE,
        },
    };

    fn process_name(hwnd: HWND) -> Option<String> {
        let mut pid = 0u32;
        // SAFETY: plain Win32 calls with valid out-pointers; the process handle is closed below.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok =
                QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
            CloseHandle(process);
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            path.rsplit(['\\', '/']).next().map(str::to_owned)
        }
    }

    pub fn foreground_window() -> Option<WindowInfo> {
        // SAFETY: GetForegroundWindow takes no arguments; GetWindowTextW writes at most buf.len() units.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
            Some(WindowInfo {
                id: (hwnd as usize).to_string(),
                app: process_name(hwnd)?,
                title: String::from_utf16_lossy(&buf[..n]),
            })
        }
    }

    pub fn focus_window(id: &str, app: &str) -> Focus {
        let Ok(raw) = id.parse::<usize>() else {
            return Focus::Unavailable;
        };
        let hwnd = raw as HWND;
        // SAFETY: IsWindow accepts any value; the other calls only run on a live window.
        unsafe {
            // Handles are reused once a window closes: only trust it if the same program owns it.
            let same_app = process_name(hwnd).is_some_and(|name| name.eq_ignore_ascii_case(app));
            if IsWindow(hwnd) == 0 || !same_app {
                return Focus::Unavailable;
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            if SetForegroundWindow(hwnd) != 0 {
                Focus::Window
            } else {
                Focus::Denied
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_handles_are_never_focused() {
        assert_ne!(focus_window("not-a-number", "x.exe"), Focus::Window);
        assert_ne!(focus_window("0", "WindowsTerminal.exe"), Focus::Window);
    }
}
