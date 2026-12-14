use std::path::Path;

use crate::error::TunnelError;

#[cfg(windows)]
pub fn is_administrator() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

#[cfg(not(windows))]
pub fn is_administrator() -> bool {
    false
}

#[cfg(windows)]
pub fn disable_console_quick_edit() {
    use windows_sys::Win32::System::Console::{
        ENABLE_EXTENDED_FLAGS, ENABLE_QUICK_EDIT_MODE, GetConsoleMode, GetStdHandle,
        STD_INPUT_HANDLE, SetConsoleMode,
    };

    unsafe {
        let handle = GetStdHandle(STD_INPUT_HANDLE);
        if handle.is_null() {
            return;
        }
        let mut mode = 0u32;
        if GetConsoleMode(handle, &mut mode) != 0 {
            let next_mode = (mode & !ENABLE_QUICK_EDIT_MODE) | ENABLE_EXTENDED_FLAGS;
            let _ = SetConsoleMode(handle, next_mode);
        }
    }
}

#[cfg(not(windows))]
pub fn disable_console_quick_edit() {}

/// Launch `exe_path` elevated via UAC and display its window normally.
#[cfg(windows)]
pub fn launch_elevated_binary(exe_path: &Path, args: &str) -> Result<(), TunnelError> {
    shell_execute_runas(
        exe_path,
        args,
        windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
    )
}

/// Launch `exe_path` elevated via UAC with its window hidden (for background services).
#[cfg(windows)]
pub fn launch_elevated_hidden(exe_path: &Path, args: &str) -> Result<(), TunnelError> {
    shell_execute_runas(
        exe_path,
        args,
        windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE,
    )
}

#[cfg(windows)]
fn shell_execute_runas(exe_path: &Path, args: &str, show_cmd: i32) -> Result<(), TunnelError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    fn to_wide_null(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    let verb = to_wide_null(std::ffi::OsStr::new("runas"));
    let file = to_wide_null(exe_path.as_os_str());
    let params = to_wide_null(std::ffi::OsStr::new(args));
    let work_dir = exe_path
        .parent()
        .map(|p| to_wide_null(p.as_os_str()))
        .unwrap_or_else(|| to_wide_null(std::ffi::OsStr::new(".")));

    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            if args.is_empty() {
                std::ptr::null()
            } else {
                params.as_ptr()
            },
            work_dir.as_ptr(),
            show_cmd,
        )
    };

    if (res as usize) <= 32 {
        return Err(TunnelError::Io(std::io::Error::last_os_error()));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn launch_elevated_binary(_exe_path: &Path, _args: &str) -> Result<(), TunnelError> {
    Err(TunnelError::UnsupportedPlatform)
}

#[cfg(not(windows))]
pub fn launch_elevated_hidden(_exe_path: &Path, _args: &str) -> Result<(), TunnelError> {
    Err(TunnelError::UnsupportedPlatform)
}
