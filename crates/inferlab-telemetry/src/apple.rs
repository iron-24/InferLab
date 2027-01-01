//! Read-only system counters. No privileged helpers or repeated child processes.
use super::Values;
use core_foundation::{
    base::{CFType, CFTypeRef, TCFType},
    dictionary::{CFDictionary, CFDictionaryRef},
    number::CFNumber,
    string::{CFString, CFStringRef},
};
use std::{ptr, sync::OnceLock};

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const libc::c_char) -> CFDictionaryRef;
    fn IOServiceGetMatchingService(port: u32, matching: CFDictionaryRef) -> u32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: CFStringRef,
        allocator: *const libc::c_void,
        options: u32,
    ) -> CFTypeRef;
    fn IOObjectRelease(object: u32) -> i32;
}
unsafe extern "C" {
    fn mach_host_self() -> libc::mach_port_t;
}
fn port() -> libc::mach_port_t {
    static PORT: OnceLock<libc::mach_port_t> = OnceLock::new();
    // SAFETY: retain one send right for the lifetime of this process.
    *PORT.get_or_init(|| unsafe { mach_host_self() })
}
pub(super) fn cpu_ticks() -> Option<[u64; 2]> {
    let mut ticks = [0u32; 4];
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: the buffer is four integer words, matching HOST_CPU_LOAD_INFO_COUNT.
    let status = unsafe {
        libc::host_statistics(
            port(),
            libc::HOST_CPU_LOAD_INFO,
            ticks.as_mut_ptr().cast(),
            &mut count,
        )
    };
    if status != libc::KERN_SUCCESS || count != 4 {
        return None;
    }
    Some([
        ticks.iter().map(|&x| x as u64).sum(),
        ticks[libc::CPU_STATE_IDLE as usize] as u64,
    ])
}
fn gpu() -> Option<f64> {
    let key = CFString::new("PerformanceStatistics");
    // SAFETY: IOKit consumes the matching dictionary. Release the service once
    // after the copy; Core Foundation owns the returned property via Create.
    let property = unsafe {
        let dict = IOServiceMatching(c"AGXAccelerator".as_ptr());
        if dict.is_null() {
            return None;
        }
        let service = IOServiceGetMatchingService(0, dict);
        if service == 0 {
            return None;
        }
        let raw =
            IORegistryEntryCreateCFProperty(service, key.as_concrete_TypeRef(), ptr::null(), 0);
        IOObjectRelease(service);
        if raw.is_null() {
            return None;
        }
        CFType::wrap_under_create_rule(raw)
    };
    let stats = property.downcast::<CFDictionary>()?;
    let key = CFString::new("Device Utilization %");
    let raw = *stats.find(key.as_CFTypeRef())?;
    // SAFETY: this property-list dictionary retains its values throughout the lookup.
    let value = unsafe { CFType::wrap_under_get_rule(raw) }
        .downcast::<CFNumber>()?
        .to_i64()?;
    (0..=100).contains(&value).then_some(value as f64)
}
pub(super) fn read(values: &mut Values) {
    if let Some(pct) = gpu() {
        values.insert("client_gpu_pct".into(), pct);
    }
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: the VM statistics struct contains only integers. The kernel gets
    // the size of the allocation in words. Older kernels can fill a prefix.
    unsafe {
        let mut vm: libc::vm_statistics64 = std::mem::zeroed();
        let page = libc::sysconf(libc::_SC_PAGESIZE);
        if page > 0
            && libc::host_statistics64(
                port(),
                libc::HOST_VM_INFO64,
                ptr::addr_of_mut!(vm).cast(),
                &mut count,
            ) == libc::KERN_SUCCESS
        {
            let gib = page as f64 / 1073741824.;
            values.insert("client_wired_gib".into(), vm.wire_count as f64 * gib);
            if count as usize * 4
                >= std::mem::offset_of!(libc::vm_statistics64, compressor_page_count) + 4
            {
                values.insert(
                    "client_compressor_gib".into(),
                    vm.compressor_page_count as f64 * gib,
                );
            }
        }
    }
}
