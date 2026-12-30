//! Read-only Windows counters and foreground game hints. No worker or process enumeration.
#![cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME},
    System::{ProcessStatus::*, Threading::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub fn memory_bytes() -> Option<usize> {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of_val(&m) as u32;
    m.cb = size;
    // SAFETY: the current-process pseudo handle is valid for the call. The
    // output has the exact requested size and isn't retained by Windows.
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size) };
    (ok != 0).then_some(m.WorkingSetSize)
}

/// Cumulative process and system kernel+user time, both in 100 ns units.
pub fn cpu_times() -> Option<(u64, u64)> {
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    let [mut born, mut exit, mut kernel, mut user, mut idle, mut sys, mut users] =
        [FILETIME::default(); 7];
    // SAFETY: all outputs are distinct stack values, valid for both synchronous calls.
    unsafe {
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut born,
            &mut exit,
            &mut kernel,
            &mut user,
        ) == 0
            || GetSystemTimes(&mut idle, &mut sys, &mut users) == 0
        {
            return None;
        }
    }
    Some((ticks(kernel) + ticks(user), ticks(sys) + ticks(users)))
}

pub fn foreground_game(extra: &str) -> bool {
    let mut state = 0;
    let mut pid = 0;
    let mut class = [0u16; 64];
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: Windows owns the foreground HWND. All buffers are valid for the
    // lengths passed. A disappearing window or unavailable process is skipped.
    // No handle is kept between polls or used after CloseHandle.
    let n = unsafe {
        if SHQueryUserNotificationState(&mut state) >= 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN {
            return true;
        }
        let hwnd = GetForegroundWindow();
        if hwnd.is_null()
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid == 0
            || pid == std::process::id()
        {
            return false;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return false;
        }
        GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32)
    };
    let Some(full) = path.get(..len as usize) else {
        return false;
    };
    let name = full.rsplit(|&ch| ch == 92).next().unwrap_or_default();
    let name = String::from_utf16_lossy(name).to_ascii_lowercase();
    let class = String::from_utf16_lossy(class.get(..n as usize).unwrap_or_default());
    matches!(
        name.as_str(),
        "minecraft.windows.exe"
            | "robloxplayerbeta.exe"
            | "valorant-win64-shipping.exe"
            | "cs2.exe"
            | "dota2.exe"
            | "fortniteclient-win64-shipping.exe"
            | "genshinimpact.exe"
            | "gta5.exe"
    ) || (matches!(name.as_str(), "javaw.exe" | "java.exe")
        && matches!(class.as_str(), "GLFW30" | "LWJGL"))
        || extra
            .split(',')
            .any(|x| !x.trim().is_empty() && x.trim().eq_ignore_ascii_case(&name))
}
