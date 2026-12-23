//! Process-level coordination for the ASTRAL launcher.


#[cfg(windows)]
pub(crate) use win::{external_game, single_instance};
#[cfg(all(test, windows))]
pub(crate) use win::astral_game;

#[cfg(not(windows))]
pub(crate) fn external_game() -> Option<String> { None }
#[cfg(not(windows))]
pub(crate) fn single_instance() -> bool { true }

#[cfg(windows)]
mod win {
    
    use std::ffi::c_void;
    use std::os::windows::io::{FromRawHandle, OwnedHandle, RawHandle};
    use std::ptr::null;
    use std::sync::OnceLock;

    // Same layout as PROCESSENTRY32W in tlhelp32.h, including the pointer-sized heap ID.
    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        heap_id: usize,
        module_id: u32,
        threads: u32,
        parent_pid: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> RawHandle;
        fn Process32FirstW(snapshot: RawHandle, entry: *mut ProcessEntry) -> i32;
        fn Process32NextW(snapshot: RawHandle, entry: *mut ProcessEntry) -> i32;
        fn CreateMutexW(attributes: *const c_void, owner: i32, name: *const u16) -> RawHandle;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
        fn QueryFullProcessImageNameW(handle: RawHandle, flags: u32, name: *mut u16, count: *mut u32) -> i32;
        fn GetLastError() -> u32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> RawHandle;
        fn IsIconic(window: RawHandle) -> i32;
        fn ShowWindowAsync(window: RawHandle, command: i32) -> i32;
        fn SetForegroundWindow(window: RawHandle) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub(crate) fn single_instance() -> bool {
        static INSTANCE: OnceLock<Option<OwnedHandle>> = OnceLock::new();
        INSTANCE.get_or_init(|| {
            const ERROR_ALREADY_EXISTS: u32 = 183;
            const SW_RESTORE: i32 = 9;
            let name = wide(r"Local\ASTRAL.Launcher.V11.SingleInstance");
            // Existence of the named object is the guard. No thread owns the mutex.
            // SAFETY: null security attributes, nul-terminated name, non-inherited handle.
            let raw = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
            let error = unsafe { GetLastError() };
            if raw.is_null() {
                eprintln!("Could not create ASTRAL instance guard (Windows error {error})");
                return None;
            }
            // SAFETY: this process owns the newly opened handle, including on a duplicate.
            let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
            if error != ERROR_ALREADY_EXISTS {
                return Some(handle);
            }
            let title = wide("ASTRAL Launcher 1.2.3");
            // SAFETY: the title is nul-terminated. Windows validates the HWND on each call.
            unsafe {
                let window = FindWindowW(null(), title.as_ptr());
                if !window.is_null() {
                    if IsIconic(window) != 0 {
                        ShowWindowAsync(window, SW_RESTORE);
                    }
                    SetForegroundWindow(window);
                }
            }
            None
        }).is_some()
    }

    fn name_is(name: &[u16], expected: &[u8]) -> bool {
        name.len() == expected.len() && name.iter().zip(expected).all(|(&ch, &byte)| {
            ch <= 127 && (ch as u8).eq_ignore_ascii_case(&byte)
        })
    }

    pub(crate) fn astral_game(pid: u32) -> bool {
        use std::{ffi::OsString,os::windows::ffi::OsStringExt,path::Path};
        if pid == std::process::id() { return false; }
        // SAFETY: query-only handle with no inheritance, owned until the query completes.
        let h = unsafe { OpenProcess(0x1000, 0, pid) };
        if h.is_null() { return false; }
        let _handle = unsafe { OwnedHandle::from_raw_handle(h) };
        let mut buffer = vec![0u16; 32768];
        let mut count = buffer.len() as u32;
        // SAFETY: count is the capacity in writable UTF-16 code units.
        let result = unsafe { QueryFullProcessImageNameW(h, 0, buffer.as_mut_ptr(), &mut count) };
        result != 0 && crate::engine_name::is_engine(Path::new(&OsString::from_wide(&buffer[..count as usize])))
    }

    pub(crate) fn external_game() -> Option<String> {
        const TH32CS_SNAPPROCESS: u32 = 2;
        // SAFETY: a process-only snapshot needs no PID or process access rights.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot as isize == -1 || snapshot.is_null() {
            return None;
        }
        // SAFETY: the snapshot is valid and uniquely owned. All entry fields are integers.
        let _snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
        let mut entry: ProcessEntry = unsafe { std::mem::zeroed() };
        entry.size = size_of::<ProcessEntry>() as u32;
        // SAFETY: entry is writable and sized above. The snapshot remains open until return.
        let mut more = unsafe { Process32FirstW(snapshot, &mut entry) };
        while more != 0 {
            let end = entry.exe.iter().position(|&ch| ch == 0).unwrap_or(entry.exe.len());
            let name = &entry.exe[..end];
            if name_is(name, b"astral.exe") && astral_game(entry.pid) {
                return Some(format!("ASTRAL (PID {})", entry.pid));
            }
            if name_is(name, b"vodka.exe") || name_is(name, b"astral-lab.exe") {
                return Some(format!("VODKA (PID {})", entry.pid));
            }
            if name_is(name, b"larp.exe") {
                return Some(format!("LARP (PID {})", entry.pid));
            }
            more = unsafe { Process32NextW(snapshot, &mut entry) };
        }
        None
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn matches_only_game_names() {
            for (name, expected) in [("VoDKa.EXE", true), ("vodka-launcher.exe", false), ("vodka.exe.bak", false)] {
                assert_eq!(name_is(&name.encode_utf16().collect::<Vec<_>>(), b"vodka.exe"), expected);
            }
            assert!(name_is(&"LARP.EXE".encode_utf16().collect::<Vec<_>>(), b"larp.exe"));
        }
    }
}
