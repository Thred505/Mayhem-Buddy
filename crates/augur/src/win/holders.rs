//! The Windows side of "Memory holders": the loaded DLLs' written-to regions, ReadProcessMemory on
//! this process's own handle (a page that's gone is an error the scan counts, never a fault), the
//! DLLs' names and the clock. Only this process is read: League's never is. The scan itself is
//! `holders::scan`.

use crate::holders::{self, Holders, ScanCaps, ScanPart, Span};
use crate::walk::{HeapIs, heap_is};
use std::time::Instant;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Memory::{MEM_COMMIT, MEM_IMAGE};
use windows::Win32::System::Threading::GetCurrentProcess;

/// Every committed DLL region a scan reads, in address order.
fn parts() -> Vec<ScanPart> {
    let mut parts = Vec::new();
    super::regions(|r| {
        if r.State == MEM_COMMIT && r.Type == MEM_IMAGE && holders::scannable(r.Protect.0) {
            parts.push(ScanPart {
                module: r.AllocationBase.addr(),
                base: r.BaseAddress.addr(),
                size: r.RegionSize,
            });
        }
    });
    parts
}

/// Scan this process's DLLs for what points into `span` and at each heap.
pub fn holders(span: Option<Span>) -> Holders {
    let started = Instant::now();
    let (heaps, process, _) = super::heap_list();
    let named: Vec<(usize, HeapIs)> = heaps
        .iter()
        .enumerate()
        .map(|(i, &h)| {
            (h, heap_is(h, &heaps, process).unwrap_or(HeapIs::Other(u8::try_from(i + 1).unwrap_or(u8::MAX))))
        })
        .collect();
    let me = unsafe { GetCurrentProcess() };
    let user = std::env::var("USERNAME").ok();
    let read = |at: usize, buf: &mut [u8]| {
        let mut got = 0usize;
        let from = std::ptr::without_provenance::<core::ffi::c_void>(at);
        unsafe { ReadProcessMemory(me, from, buf.as_mut_ptr().cast(), buf.len(), Some(&raw mut got)) }
            .ok()
            .map(|()| got)
    };
    let name = |module: usize| {
        super::module_path(Some(HMODULE(std::ptr::without_provenance_mut(module))))
            .map(|p| holders::dll_name(&p, user.as_deref()))
    };
    holders::scan(&parts(), span, &named, ScanCaps::REAL, read, name, || started.elapsed())
}

/// Allocate a `startup_facts::CHECK_BLOCK` block as Rust does (the process heap), and read the
/// heap's bytes in use before, with it and after it's freed, and whether it was an allocation of its
/// own. `None` when Windows doesn't give the heap's figure.
pub fn heap_check() -> Option<crate::startup_facts::HeapCheck> {
    use windows::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    let started = Instant::now();
    let used = || super::heap_summary().map(|(used, _)| used);
    let before = used()?;
    let mut block = vec![0u8; crate::startup_facts::CHECK_BLOCK];
    let last = block.len() - 1;
    (block[0], block[last]) = (1, 1);
    let block = std::hint::black_box(block);
    let with = used()?;
    let at = block.as_ptr().addr();
    let mut r = MEMORY_BASIC_INFORMATION::default();
    let size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>();
    let queried = unsafe { VirtualQuery(Some(block.as_ptr().cast()), &mut r, size) } != 0;
    let (heaps, _, _) = super::heap_list();
    let own = queried && crate::startup_facts::own_allocation(at, r.AllocationBase.addr(), &heaps);
    drop(block);
    let after = used()?;
    Some(crate::startup_facts::HeapCheck { before, with, after, own, took: started.elapsed() })
}

/// The loaded DLLs from outside Windows, by file name (`startup_facts::outside_names`), and how long
/// listing them took; `None` when Windows doesn't give its folder.
pub fn outside_dlls() -> Option<(Vec<String>, std::time::Duration)> {
    use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
    let started = Instant::now();
    let mut modules: Vec<usize> = Vec::new();
    super::regions(|r| {
        if r.Type == MEM_IMAGE && modules.last() != Some(&r.AllocationBase.addr()) {
            modules.push(r.AllocationBase.addr());
        }
    });
    // The system's own Windows folder: on a shared (Terminal Server) install, GetWindowsDirectoryW
    // gives the user's private one instead.
    let mut dir = [0u16; 512];
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut dir)) } as usize;
    let windows = crate::startup_facts::windows_folder(&dir, n)?;
    let own = super::module_path(None).unwrap_or_default();
    let paths: Vec<String> = modules
        .into_iter()
        .filter_map(|m| super::module_path(Some(HMODULE(std::ptr::without_provenance_mut(m)))))
        .collect();
    let user = std::env::var("USERNAME").ok();
    Some((crate::startup_facts::outside_names(&paths, &windows, &own, user.as_deref()), started.elapsed()))
}
