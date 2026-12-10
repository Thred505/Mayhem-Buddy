//! augur.exe, the launcher people download once. At each start it checks for a newer signed app,
//! installs it in place, and runs `%LOCALAPPDATA%\Augur\app\augur-app.exe`. With arguments
//! (`augur.exe --check`) it runs the app with them and waits.

// No console window for a double-click run; the arguments' output goes to the terminal they came from.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    win::main()
}

/// The PE load config, there for one field. With `dependent_load_flags`, Windows looks for the DLLs
/// augur.exe imports in System32 only, not first in augur.exe's own folder, which is often Downloads,
/// where a planted DLL of the same name would run. The linker points the PE header at
/// `_load_config_used` by its name, and takes the size from its first field. The layout is
/// IMAGE_LOAD_CONFIG_DIRECTORY64 up to SEHandlerCount (112 bytes). Every other field is 0, so nothing
/// else changes.
#[cfg(windows)]
#[cfg_attr(not(target_env = "gnu"), allow(dead_code))]
#[repr(C)]
struct LoadConfig {
    size: u32,
    time_date_stamp: u32,
    major_version: u16,
    minor_version: u16,
    global_flags_clear: u32,
    global_flags_set: u32,
    critical_section_default_timeout: u32,
    de_commit_free_block_threshold: u64,
    de_commit_total_free_threshold: u64,
    lock_prefix_table: u64,
    maximum_allocation_size: u64,
    virtual_memory_threshold: u64,
    process_affinity_mask: u64,
    process_heap_flags: u32,
    csd_version: u16,
    dependent_load_flags: u16,
    edit_list: u64,
    security_cookie: u64,
    se_handler_table: u64,
    se_handler_count: u64,
}

/// LOAD_LIBRARY_SEARCH_SYSTEM32.
#[cfg(windows)]
#[cfg_attr(not(target_env = "gnu"), allow(dead_code))]
const SYSTEM32_ONLY: u16 = 0x0800;

/// Only for the gnu toolchain, which has none; MSVC's runtime brings its own.
#[cfg(all(windows, target_env = "gnu"))]
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
#[used]
static _load_config_used: LoadConfig = LoadConfig {
    size: size_of::<LoadConfig>() as u32,
    time_date_stamp: 0,
    major_version: 0,
    minor_version: 0,
    global_flags_clear: 0,
    global_flags_set: 0,
    critical_section_default_timeout: 0,
    de_commit_free_block_threshold: 0,
    de_commit_total_free_threshold: 0,
    lock_prefix_table: 0,
    maximum_allocation_size: 0,
    virtual_memory_threshold: 0,
    process_affinity_mask: 0,
    process_heap_flags: 0,
    csd_version: 0,
    dependent_load_flags: SYSTEM32_ONLY,
    edit_list: 0,
    security_cookie: 0,
    se_handler_table: 0,
    se_handler_count: 0,
};

#[cfg(all(windows, test))]
mod load_config_tests {
    use super::*;

    #[test]
    fn the_load_config_is_the_112_byte_layout_with_the_flag_at_0x4e() {
        assert_eq!(size_of::<LoadConfig>(), 112);
        assert_eq!(std::mem::offset_of!(LoadConfig, dependent_load_flags), 0x4E);
        assert_eq!(
            u32::from(SYSTEM32_ONLY),
            windows::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32.0
        );
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("augur.exe, the launcher, runs on Windows. Here, run the app itself: cargo run -p augur");
    std::process::ExitCode::FAILURE
}
