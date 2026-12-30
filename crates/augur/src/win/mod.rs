//! Windows-only parts: process setup, the League window and client, screen capture, Windows OCR,
//! the mouse hook, the overlay window's HWND, and the console and error box.

pub mod capture;
pub mod client;
pub mod client_window;
pub mod env;
pub mod holders;
pub mod hook;
pub mod ocr;
pub mod overlay;

/// Take the one-Augur-at-a-time lock, named `Local\Augur-MayhemBuddy` (per login session). `false` when
/// another Augur holds it (even one running with more rights). The lock is held until the process
/// ends. If Windows can't make the lock at all, this says `true`: a second Augur is better than
/// none.
pub fn first_instance() -> bool {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::HSTRING;
    // Made before the call, so nothing runs between the call and `GetLastError`.
    let name = HSTRING::from(augur_sign::contract::APP_LOCK);
    unsafe {
        // The handle is never closed: it is the lock, and Windows frees it when the process ends.
        if let Err(e) = CreateMutexW(None, false, &name) {
            // An Augur running elevated owns the lock, and a normal one is refused it.
            return e.code() != ERROR_ACCESS_DENIED.to_hresult();
        }
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// The running Augur's main window, once it's shown: eframe makes it hidden and shows it after its
/// first frame. `None` before then.
pub fn running_window() -> Option<windows::Win32::Foundation::HWND> {
    use augur_sign::contract::{MAIN_CLASS, MAIN_TITLE};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
    use windows::core::HSTRING;
    // The class is the window library's default; the title is the app's.
    let hwnd = unsafe { FindWindowW(&HSTRING::from(MAIN_CLASS), &HSTRING::from(MAIN_TITLE)) }.ok()?;
    unsafe { IsWindowVisible(hwnd) }.as_bool().then_some(hwnd)
}

/// Bring `window` to the front, restored if it was minimized. The restore is only asked for, not
/// waited on: `ShowWindow` on another process's window waits for its thread, and a hung Augur would
/// keep this one from ending.
pub fn raise(window: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
    };
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
    }
}

/// The monitor info of the monitor this process's window titled `title` is on; `None` while there's
/// no such window, or Windows doesn't say.
fn monitor_info(title: &str) -> Option<windows::Win32::Graphics::Gdi::MONITORINFO> {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    use windows::core::HSTRING;
    let (class, title) = (HSTRING::from(augur_sign::contract::MAIN_CLASS), HSTRING::from(title));
    let pid = unsafe { GetCurrentProcessId() };
    let mut after = None;
    // Another process's window by the same name can come first: the first 8 are looked through.
    for _ in 0..8 {
        let hwnd = unsafe { FindWindowExW(None, after, &class, &title) }.ok()?;
        if hwnd.is_invalid() {
            return None;
        }
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut owner)) };
        if owner == pid {
            let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..MONITORINFO::default() };
            if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
                return None;
            }
            return Some(info);
        }
        after = Some(hwnd);
    }
    None
}

/// The work area (the screen less the taskbar) of the monitor this process's window titled `title`
/// is on, in physical pixels; `None` while there's no such window, or Windows doesn't say.
pub fn work_area(title: &str) -> Option<augur_core::geometry::Rect> {
    monitor_info(title).map(|i| rect_of(i.rcWork))
}

/// The whole of that monitor, in physical pixels: what a Borderless game covers there.
pub fn monitor(title: &str) -> Option<augur_core::geometry::Rect> {
    monitor_info(title).map(|i| rect_of(i.rcMonitor))
}

fn rect_of(r: windows::Win32::Foundation::RECT) -> augur_core::geometry::Rect {
    augur_core::geometry::Rect {
        x: r.left,
        y: r.top,
        w: r.right.saturating_sub(r.left),
        h: r.bottom.saturating_sub(r.top),
    }
}

/// Where the pointer is on screen, in physical pixels; `None` when Windows doesn't say.
pub fn cursor() -> Option<(i32, i32)> {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&raw mut p) }.ok()?;
    Some((p.x, p.y))
}

/// Physical pixels everywhere, scaled displays included.
pub fn init() {
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
}

/// WinRT for the OCR engine, on the calling thread. Not on the window's thread: the window
/// library wants that one for itself.
pub fn init_winrt() {
    unsafe {
        let _ =
            windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
    }
}

/// The local date and time: year, month, day, hour, minute, second.
pub fn local_time() -> (u32, u32, u32, u32, u32, u32) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear.into(), t.wMonth.into(), t.wDay.into(), t.wHour.into(), t.wMinute.into(), t.wSecond.into())
}

/// Print to the terminal Augur was started from, if any. The exe has no console of its own.
pub fn attach_console() {
    unsafe {
        let _ = windows::Win32::System::Console::AttachConsole(
            windows::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

/// A plain error box, for a failure that stops Augur before or outside its window.
pub fn error_box(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
    use windows::core::HSTRING;
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("Augur"),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

/// This process's GDI and user objects and its private memory, now and the most so far. `None`
/// when the system doesn't say. Both calls are in user32 and kernel32, so no new DLL is loaded.
pub fn resources() -> Option<crate::resources::Resources> {
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_GDIOBJECTS_PEAK, GR_USEROBJECTS, GR_USEROBJECTS_PEAK, GetCurrentProcess,
        GetGuiResources,
    };
    unsafe {
        let me = GetCurrentProcess();
        let (gdi, user) = (GetGuiResources(me, GR_GDIOBJECTS), GetGuiResources(me, GR_USEROBJECTS));
        // A process with windows always holds some of each: 0 is the call failing.
        if gdi == 0 || user == 0 {
            return None;
        }
        let mut m = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let read = K32GetProcessMemoryInfo(me, (&raw mut m).cast::<PROCESS_MEMORY_COUNTERS>(), m.cb);
        read.as_bool().then(|| crate::resources::Resources {
            gdi,
            gdi_most: GetGuiResources(me, GR_GDIOBJECTS_PEAK),
            user,
            user_most: GetGuiResources(me, GR_USEROBJECTS_PEAK),
            private: m.PrivateUsage as u64,
            private_most: m.PeakPagefileUsage as u64,
        })
    }
}

/// Ask Windows to trim every heap's caches and give back what it can: `HeapOptimizeResources` on no
/// heap in particular is every heap with the low-fragmentation heap (Windows 8.1 and later). How
/// long it took, or Windows' error.
pub fn trim_heaps() -> Result<std::time::Duration, String> {
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    // HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: 1, Flags: 0 }, without another feature for it.
    let info: [u32; 2] = [1, 0];
    let started = std::time::Instant::now();
    unsafe {
        HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some((&raw const info).cast::<core::ffi::c_void>()),
            std::mem::size_of_val(&info),
        )
    }
    .map_err(|e| e.to_string())?;
    Ok(started.elapsed())
}

/// What private memory is made of now, by views that overlap. What Windows can't say is left at 0 or
/// `None`, and the line leaves it out. All in kernel32, so no new DLL is loaded. Only the process
/// heap is summarised: another component's heap may be unserialised, or destroyed while it's read.
pub fn memory() -> crate::resources::Memory {
    use crate::resources::Memory;
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    let started = std::time::Instant::now();
    let mut m = Memory::default();
    // Every region into the walk's numbers.
    let mut walk = crate::walk::Walk::default();
    regions(|r| walk.add(&region_of(r)));
    let (heaps, process, count) = heap_list();
    let walked = walk.finish(&heaps, process);
    (m.private, m.largest, m.big, m.found) = (walked.private, walked.largest, walked.big, walked.found);
    m.heap = heap_summary();
    m.heaps = count;
    let mut handles = 0u32;
    if unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut handles) }.is_ok() {
        m.handles = handles;
    }
    // Task Manager's figure, the private working set, where Windows fills it; else none.
    let mut c = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    let read = unsafe {
        K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb)
    };
    if read.as_bool() && c.PrivateWorkingSetSize > 0 {
        m.ram = Some(c.PrivateWorkingSetSize as u64);
    }
    if read.as_bool() && c.WorkingSetSize > 0 {
        m.working = Some((c.WorkingSetSize as u64, c.PeakWorkingSetSize as u64));
    }
    m.atlas = crate::resources::atlas();
    m.overlay = overlay::seen();
    m.counts = Some(crate::counts::now());
    m.read = started.elapsed();
    m
}

/// Every region of this process's address space, from address 0 while Windows answers, in order.
pub(crate) fn regions(mut f: impl FnMut(&windows::Win32::System::Memory::MEMORY_BASIC_INFORMATION)) {
    regions_from(0, |r| {
        f(r);
        true
    });
}

/// The regions of this process's address space from `start`, in order, while Windows answers and `f`
/// says go on.
pub(crate) fn regions_from(
    start: usize,
    mut f: impl FnMut(&windows::Win32::System::Memory::MEMORY_BASIC_INFORMATION) -> bool,
) {
    use windows::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    let mut at = start;
    loop {
        let mut region = MEMORY_BASIC_INFORMATION::default();
        let size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>();
        let at_ptr = std::ptr::without_provenance::<core::ffi::c_void>(at);
        if unsafe { VirtualQuery(Some(at_ptr), &mut region, size) } == 0 || !f(&region) {
            return;
        }
        match region.BaseAddress.addr().checked_add(region.RegionSize) {
            Some(next) if next > at => at = next,
            _ => return,
        }
    }
}

/// The allocation that starts at `base`, read from there to its end (`walk::Committed`).
pub fn allocation(base: usize) -> crate::walk::AllocRead {
    let mut c = crate::walk::Committed::new(base);
    regions_from(base, |r| c.add(&region_of(r)));
    c.finish()
}

/// A VirtualQuery region as the walk takes it.
fn region_of(r: &windows::Win32::System::Memory::MEMORY_BASIC_INFORMATION) -> crate::walk::Region {
    use windows::Win32::System::Memory::MEM_COMMIT;
    crate::walk::Region {
        base: r.BaseAddress.addr(),
        alloc: r.AllocationBase.addr(),
        size: r.RegionSize as u64,
        committed: r.State == MEM_COMMIT,
        kind: kind_of(r),
    }
}

/// What a region is part of.
fn kind_of(r: &windows::Win32::System::Memory::MEMORY_BASIC_INFORMATION) -> crate::walk::Kind {
    use crate::walk::Kind;
    use windows::Win32::System::Memory::{MEM_FREE, MEM_IMAGE, MEM_PRIVATE};
    if r.State == MEM_FREE {
        Kind::Free
    } else if r.Type == MEM_PRIVATE {
        Kind::Private
    } else if r.Type == MEM_IMAGE {
        Kind::Image
    } else {
        Kind::Mapped
    }
}

/// The process's heaps as addresses, in Windows' order, the process heap, and how many heaps
/// Windows says there are. Past 64 the list is empty: Windows then fills none of the buffer.
pub(crate) fn heap_list() -> (Vec<usize>, Option<usize>, u32) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Memory::{GetProcessHeap, GetProcessHeaps};
    let mut buf = [HANDLE::default(); 64];
    let n = unsafe { GetProcessHeaps(&mut buf) };
    let heaps =
        if n as usize <= buf.len() { buf[..n as usize].iter().map(|h| h.0.addr()).collect() } else { vec![] };
    (heaps, unsafe { GetProcessHeap() }.ok().map(|h| h.0.addr()), n)
}

/// The file path of the loaded module `module` (`None`: this exe), or `None` when Windows can't say.
pub(crate) fn module_path(module: Option<windows::Win32::Foundation::HMODULE>) -> Option<String> {
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut path = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(module, &mut path) } as usize;
    (n > 0).then(|| String::from_utf16_lossy(&path[..n.min(path.len())]))
}

/// The process heap's bytes in use and bytes committed, by `HeapSummary` looked up by name:
/// Microsoft gives build 20348 as its first, and an import this Windows lacks stops the exe from
/// loading. Never the `windows` crate's own, which imports it. `None` when Windows can't say.
pub(crate) fn heap_summary() -> Option<(u64, u64)> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Memory::{GetProcessHeap, HEAP_SUMMARY};
    use windows::core::{BOOL, s, w};
    type Summary = unsafe extern "system" fn(HANDLE, u32, *mut HEAP_SUMMARY) -> BOOL;
    unsafe {
        let found =
            GetModuleHandleW(w!("kernel32.dll")).ok().and_then(|k| GetProcAddress(k, s!("HeapSummary")));
        found.zip(GetProcessHeap().ok()).and_then(|(f, heap)| {
            let summary = std::mem::transmute::<unsafe extern "system" fn() -> isize, Summary>(f);
            let mut sum =
                HEAP_SUMMARY { cb: std::mem::size_of::<HEAP_SUMMARY>() as u32, ..Default::default() };
            summary(heap, 0, &mut sum).as_bool().then_some((sum.cbAllocated as u64, sum.cbCommitted as u64))
        })
    }
}
