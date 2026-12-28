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
