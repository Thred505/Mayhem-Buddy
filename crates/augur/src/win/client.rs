//! The League client on this PC: its install folder from the running `LeagueClientUx.exe`, and the
//! `lockfile` there with the League Client API's port and password. Augur asks Windows only for the
//! process's file path; it never reads another process's memory. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use augur_core::riot::{Lockfile, parse_lockfile};
use std::path::PathBuf;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

const CLIENT_EXE: &str = "LeagueClientUx.exe";
/// League's default install folder, for when Windows won't give the process's path.
const DEFAULT_DIR: &str = r"C:\Riot Games\League of Legends";

/// The League install folder, while the client runs.
pub fn league_dir() -> Option<PathBuf> {
    let pid = find_process(CLIENT_EXE)?;
    Some(
        image_path(pid)
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from(DEFAULT_DIR)),
    )
}

/// The client's lockfile, while the client runs.
pub fn lockfile() -> Option<Lockfile> {
    let text = std::fs::read_to_string(league_dir()?.join("lockfile")).ok()?;
    parse_lockfile(&text)
}

fn find_process(exe: &str) -> Option<u32> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry =
            PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(exe) {
                found = Some(entry.th32ProcessID);
                break;
            }
            more = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn image_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size)
            .is_ok();
        let _ = CloseHandle(process);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..size as usize])))
    }
}
