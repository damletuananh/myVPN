use std::collections::HashSet;

#[cfg(windows)]
pub fn list_running_process_names() -> HashSet<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    let mut names = HashSet::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot.is_null() || snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return names;
        }

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                if !exe.is_empty() {
                    names.insert(exe);
                }

                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }

        let _ = CloseHandle(snapshot);
    }
    names
}

#[cfg(not(windows))]
pub fn list_running_process_names() -> HashSet<String> {
    HashSet::new()
}

pub fn is_any_target_running(targets: &[String]) -> bool {
    if targets.is_empty() {
        return false;
    }

    let running = list_running_process_names();
    targets.iter().any(|t| {
        let file = std::path::Path::new(t.trim())
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(t.trim())
            .to_ascii_lowercase();
        if file.is_empty() {
            return false;
        }
        let with_exe = if file.ends_with(".exe") {
            file.clone()
        } else {
            format!("{file}.exe")
        };
        running.contains(&file) || running.contains(&with_exe)
    })
}
