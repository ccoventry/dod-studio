//! Minimal, dependency-free PE (Portable Executable) helper: walks a loaded
//! module's Import Address Table (IAT) to find a specific imported
//! function's writable slot, so it can be overwritten to intercept that
//! module's calls to it (used for `hw.dll`'s import of `LoadLibraryA`).
//!
//! This is deliberately hand-rolled instead of pulling in a PE-parsing crate:
//! we only need this one narrow operation, and every offset here is defined
//! by the (frozen, decades-stable) Windows PE/COFF format, not by GoldSrc.

use std::ffi::CStr;
use std::os::raw::{c_char, c_void};

#[repr(C)]
struct ImageDosHeader {
    e_magic: u16,
    _reserved: [u16; 29],
    e_lfanew: i32,
}

#[repr(C)]
struct ImageDataDirectory {
    virtual_address: u32,
    size: u32,
}

#[repr(C)]
struct ImageNtHeaders32 {
    signature: u32,
    file_header: ImageFileHeader,
    optional_header: ImageOptionalHeader32,
}

#[repr(C)]
struct ImageFileHeader {
    machine: u16,
    number_of_sections: u16,
    time_date_stamp: u32,
    pointer_to_symbol_table: u32,
    number_of_symbols: u32,
    size_of_optional_header: u16,
    characteristics: u16,
}

#[repr(C)]
struct ImageOptionalHeader32 {
    magic: u16,
    // MajorLinkerVersion..NumberOfRvaAndSizes -- 94 bytes we don't need
    // individual access to, up to DataDirectory[] at offset 96.
    _skip_to_data_dirs: [u8; 94],
    data_directory: [ImageDataDirectory; 16],
}

const IMAGE_DIRECTORY_ENTRY_IMPORT: usize = 1;

#[repr(C)]
struct ImageImportDescriptor {
    original_first_thunk: u32,
    _time_date_stamp: u32,
    _forwarder_chain: u32,
    name: u32,
    first_thunk: u32,
}

#[repr(C)]
struct ImageImportByName {
    _hint: u16,
    name: [c_char; 1],
}

const IMAGE_ORDINAL_FLAG32: u32 = 0x8000_0000;

unsafe fn rva<T>(base: *mut u8, rva: u32) -> *mut T {
    unsafe { base.add(rva as usize) as *mut T }
}

/// `IMAGE_FILE_LARGE_ADDRESS_AWARE`: 4 GB of address space instead of 2 on
/// 64-bit Windows (#430).
const IMAGE_FILE_LARGE_ADDRESS_AWARE: u16 = 0x20;

/// Whether the module at `base` (a loaded PE image) is large-address-aware.
///
/// # Safety
/// `base` must be the base of a PE image mapped in this process.
pub unsafe fn is_large_address_aware(base: *mut u8) -> bool {
    unsafe { (*nt_headers(base)).file_header.characteristics & IMAGE_FILE_LARGE_ADDRESS_AWARE != 0 }
}

/// Whether this process (`hl.exe`) gets 4 GB of address space rather than 2.
pub fn process_is_large_address_aware() -> bool {
    let base =
        unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(std::ptr::null()) };
    !base.is_null() && unsafe { is_large_address_aware(base as *mut u8) }
}

unsafe fn nt_headers(base: *mut u8) -> *mut ImageNtHeaders32 {
    unsafe {
        let dos = base as *const ImageDosHeader;
        rva(base, (*dos).e_lfanew as u32)
    }
}

/// Finds the writable IAT slot (a `*mut *mut c_void`, one pointer-sized cell)
/// that `importing_module` uses to call `import_name` from `from_dll`
/// (case-insensitive DLL name match, e.g. "KERNEL32.dll").
///
/// This is the same technique HLAE itself already uses (see
/// `AfxHookGoldSrc`'s `CAfxImportDllHook`) to intercept a *specific module's*
/// calls to a function, rather than inline-patching the function's own code
/// (which would affect every caller in the process, including the DLL that
/// exports it).
///
/// Safety: `importing_module` must point to a fully-mapped, valid PE image.
pub unsafe fn find_iat_slot(
    importing_module: *mut u8,
    from_dll: &str,
    import_name: &str,
) -> Option<*mut *mut c_void> {
    unsafe {
        let nt = nt_headers(importing_module);
        let dir = &(*nt).optional_header.data_directory[IMAGE_DIRECTORY_ENTRY_IMPORT];
        if dir.virtual_address == 0 {
            return None;
        }

        let mut desc: *mut ImageImportDescriptor = rva(importing_module, dir.virtual_address);
        while (*desc).name != 0 {
            let dll_name_ptr: *const c_char = rva(importing_module, (*desc).name);
            let dll_name = CStr::from_ptr(dll_name_ptr).to_string_lossy();
            if dll_name.eq_ignore_ascii_case(from_dll) {
                // Prefer OriginalFirstThunk (the by-name lookup table) to find
                // *which* slot corresponds to `import_name`; FirstThunk (same
                // index) is the actual IAT the code calls through, and is what
                // we overwrite.
                let lookup_rva = if (*desc).original_first_thunk != 0 {
                    (*desc).original_first_thunk
                } else {
                    (*desc).first_thunk
                };
                let mut lookup: *mut u32 = rva(importing_module, lookup_rva);
                let mut iat: *mut *mut c_void = rva(importing_module, (*desc).first_thunk);

                while *lookup != 0 {
                    if (*lookup & IMAGE_ORDINAL_FLAG32) == 0 {
                        let by_name: *const ImageImportByName = rva(importing_module, *lookup);
                        let name_ptr = (*by_name).name.as_ptr();
                        let candidate = CStr::from_ptr(name_ptr).to_string_lossy();
                        if candidate == import_name {
                            return Some(iat);
                        }
                    }
                    lookup = lookup.add(1);
                    iat = iat.add(1);
                }
                return None;
            }
            desc = desc.add(1);
        }
        None
    }
}

/// One section header, as the PE/COFF spec fixes it (40 bytes).
#[repr(C)]
struct ImageSectionHeader {
    _name: [u8; 8],
    virtual_size: u32,
    virtual_address: u32,
    _size_of_raw_data: u32,
    _pointer_to_raw_data: u32,
    _pointer_to_relocations: u32,
    _pointer_to_linenumbers: u32,
    _number_of_relocations: u16,
    _number_of_linenumbers: u16,
    characteristics: u32,
}

const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;

/// The module's `SizeOfImage`: every address from `base` up to `base` plus
/// this is mapped.
///
/// Safety: `base` must point at a fully-mapped, valid PE image.
pub unsafe fn image_size(base: *mut u8) -> Option<usize> {
    unsafe {
        let nt = nt_headers(base);
        if (*nt).signature != 0x0000_4550 {
            return None;
        }
        // SizeOfImage is at +56 of the optional header, so +54 of the bytes
        // after `magic`.
        let bytes = &(*nt).optional_header._skip_to_data_dirs;
        Some(u32::from_le_bytes([bytes[54], bytes[55], bytes[56], bytes[57]]) as usize)
    }
}

/// `(rva, length)` of the module's first executable section — the range worth
/// searching for a code signature.
///
/// Bounding the scan to executable bytes is not just a speed matter: a pattern
/// that also appears in `.data` or `.rdata` would make [`crate::scan`]'s
/// uniqueness check fail over a match that could never have been executed.
///
/// Safety: `base` must point at a fully-mapped, valid PE image.
pub unsafe fn code_range(base: *mut u8) -> Option<(usize, usize)> {
    unsafe {
        let nt = nt_headers(base);
        if (*nt).signature != 0x0000_4550 {
            return None;
        }
        // Section headers follow the optional header, whose size the file
        // header states rather than the format fixing it.
        let optional_size = (*nt).file_header.size_of_optional_header as usize;
        let first = (nt as *const u8).add(
            std::mem::size_of::<u32>() + std::mem::size_of::<ImageFileHeader>() + optional_size,
        ) as *const ImageSectionHeader;
        for i in 0..(*nt).file_header.number_of_sections as usize {
            let section = &*first.add(i);
            if section.characteristics & IMAGE_SCN_MEM_EXECUTE != 0 && section.virtual_size > 0 {
                return Some((
                    section.virtual_address as usize,
                    section.virtual_size as usize,
                ));
            }
        }
        None
    }
}

/// `(TimeDateStamp, SizeOfImage)` from the module's headers: together, which
/// compile of a DLL this is, for code that only trusts builds it was checked
/// against.
///
/// Safety: `base` must point at a fully-mapped, valid PE image.
pub unsafe fn image_identity(base: *mut u8) -> Option<(u32, u32)> {
    unsafe {
        let nt = nt_headers(base);
        if (*nt).signature != 0x0000_4550 {
            return None;
        }
        // SizeOfImage is 56 bytes into the optional header, inside the span
        // `ImageOptionalHeader32` skips.
        let optional = &(*nt).optional_header as *const ImageOptionalHeader32 as *const u8;
        let size_of_image = std::ptr::read_unaligned(optional.add(56) as *const u32);
        Some(((*nt).file_header.time_date_stamp, size_of_image))
    }
}

/// Which build a module is, for a log line: its `TimeDateStamp` and
/// `SizeOfImage` (see [`image_identity`]), so a user's log names the build a
/// signature or table didn't know.
pub fn identity_text(identity: Option<(u32, u32)>) -> String {
    match identity {
        Some((stamp, size)) => format!("timestamp {stamp:#x}, size {size:#x}"),
        None => "no readable PE header".to_string(),
    }
}

/// The reason code that only trusts the builds it was checked against gives
/// for any other build of `dll`, with that build's identity.
// Only the 32-bit modules that check a build call it.
#[cfg_attr(not(target_arch = "x86"), allow(dead_code))]
pub fn unknown_build(dll: &str, identity: Option<(u32, u32)>) -> String {
    format!(
        "{dll} is a build this was not checked against ({})",
        identity_text(identity)
    )
}

/// The loaded module at `base` as bytes, `SizeOfImage` long: what the table
/// checks below read, so each is a plain function of the image.
///
/// # Safety
///
/// `base` must be the base of a PE image the loader mapped, which stays
/// mapped while the slice is used.
// Only the 32-bit modules that check a table call it.
#[cfg_attr(not(target_arch = "x86"), allow(dead_code))]
pub unsafe fn mapped_image<'a>(base: *mut u8) -> Option<&'a [u8]> {
    unsafe {
        let size = image_size(base)?;
        Some(std::slice::from_raw_parts(base as *const u8, size))
    }
}

/// The little-endian `u32` at `offset` in `image`, if it is all there.
fn u32_at(image: &[u8], offset: usize) -> Option<usize> {
    let bytes = image.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
}

/// Whether the vftable at `vftable` (an offset in `image`, loaded at `base`)
/// is `class`'s, by its MSVC RTTI: the complete-object locator just before it
/// points at a type descriptor whose name (at +8) is `class`, NUL included.
// Only the 32-bit modules that check a table call it.
#[cfg_attr(not(target_arch = "x86"), allow(dead_code))]
pub fn vftable_is(image: &[u8], base: usize, vftable: usize, class: &[u8]) -> bool {
    let Some(locator) = vftable.checked_sub(4).and_then(|at| u32_at(image, at)) else {
        return false;
    };
    let Some(descriptor) = locator
        .checked_sub(base)
        .and_then(|at| u32_at(image, at.checked_add(12)?))
    else {
        return false;
    };
    let Some(name) = descriptor
        .checked_sub(base)
        .and_then(|at| at.checked_add(8))
    else {
        return false;
    };
    name.checked_add(class.len())
        .and_then(|end| image.get(name..end))
        .is_some_and(|got| got == class)
}

/// Whether the pointer-sized slot at `slot` in `image` (loaded at `base`)
/// holds an address inside the image.
// Only the 32-bit modules that check a table call it.
#[cfg_attr(not(target_arch = "x86"), allow(dead_code))]
pub fn slot_points_inside(image: &[u8], base: usize, slot: usize) -> bool {
    u32_at(image, slot)
        .is_some_and(|held| held.checked_sub(base).is_some_and(|at| at < image.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small image loaded at `BASE`: a vftable at 0x40 whose locator (at
    /// 0x20) names the type descriptor at 0x60, `.?AVCheckButton@vgui2@@`.
    const BASE: usize = 0x1000_0000;
    fn rtti_image(name: &[u8]) -> Vec<u8> {
        let mut image = vec![0u8; 0x100];
        image[0x3c..0x40].copy_from_slice(&((BASE + 0x20) as u32).to_le_bytes());
        image[0x2c..0x30].copy_from_slice(&((BASE + 0x60) as u32).to_le_bytes());
        image[0x68..0x68 + name.len()].copy_from_slice(name);
        image[0x40..0x44].copy_from_slice(&((BASE + 0x90) as u32).to_le_bytes());
        image
    }

    #[test]
    fn a_vftable_is_known_by_the_type_name_its_locator_points_at() {
        let class = b".?AVCheckButton@vgui2@@\0";
        let image = rtti_image(class);
        assert!(vftable_is(&image, BASE, 0x40, class));
        assert!(!vftable_is(&image, BASE, 0x40, b".?AVComboBox@vgui2@@\0"));
        // A table entry a few bytes off, as one from the wrong build would be.
        assert!(!vftable_is(&image, BASE, 0x44, class));
        // Past the image, or pointing below its base.
        assert!(!vftable_is(&image, BASE, 0x1000, class));
        assert!(!vftable_is(&image, BASE + 0x10, 0x40, class));
        assert!(!vftable_is(&image, BASE, 0, class));
    }

    #[test]
    fn a_slot_must_point_inside_the_image() {
        let image = rtti_image(b"x\0");
        assert!(slot_points_inside(&image, BASE, 0x40));
        assert!(!slot_points_inside(&image, BASE + 0x100, 0x40));
        assert!(!slot_points_inside(&image, BASE, 0x48));
        assert!(!slot_points_inside(&image, BASE, 0xfe));
    }

    #[test]
    fn an_unknown_build_is_named_by_its_timestamp_and_size() {
        assert_eq!(
            unknown_build("GameUI.dll", Some((0x5f28_cefc, 0xe_3000))),
            "GameUI.dll is a build this was not checked against (timestamp 0x5f28cefc, size 0xe3000)"
        );
    }

    #[test]
    fn a_module_without_a_readable_header_says_so() {
        assert_eq!(
            unknown_build("vgui2.dll", None),
            "vgui2.dll is a build this was not checked against (no readable PE header)"
        );
    }
}
