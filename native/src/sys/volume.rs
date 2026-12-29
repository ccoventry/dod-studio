//! Which volume a folder is on (#1553). A drive letter names whatever is
//! plugged in: another USB stick at `E:` has the same paths and none of the
//! files. The volume's serial number, set when it was formatted, tells them
//! apart, so a record of files on one volume is never judged against
//! another.

use std::path::Path;

/// The serial number of the volume `path` is on, or `None` when it can't be
/// read (the drive away, a path Windows can't resolve, another OS). On a
/// `subst` drive, which has none of its own, that of the drive behind it.
#[cfg(windows)]
pub fn serial_of(path: &Path) -> Option<u32> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumePathNameW(file_name: *const u16, volume_path: *mut u16, length: u32) -> i32;
        fn GetVolumeInformationW(
            root_path: *const u16,
            volume_name: *mut u16,
            volume_name_size: u32,
            serial_number: *mut u32,
            max_component_length: *mut u32,
            file_system_flags: *mut u32,
            file_system_name: *mut u16,
            file_system_name_size: u32,
        ) -> i32;
    }
    let behind = super::subst_drive::path_behind(path);
    let path = behind.as_deref().unwrap_or(path);
    let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut root = vec![0u16; 1024];
    // SAFETY: `name` is NUL-terminated and `root` is valid for its length.
    if unsafe { GetVolumePathNameW(name.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
        return None;
    }
    let mut serial = 0u32;
    // SAFETY: `root` is NUL-terminated (the call above wrote it) and
    // `serial` outlives the call; the other outputs are optional.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
    (ok != 0).then_some(serial)
}

#[cfg(not(windows))]
pub fn serial_of(_: &Path) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two folders on one volume have its one serial.
    #[cfg(windows)]
    #[test]
    fn folders_on_one_volume_share_its_serial() {
        let dir = crate::test_support::Scratch::new("volume_serial");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let here = serial_of(dir.path()).unwrap();
        assert_eq!(serial_of(&dir.join("sub")), Some(here));
        // Also one that is gone, so an Undo can tell its drive is the right one.
        assert_eq!(serial_of(&dir.join("gone").join("too")), Some(here));
    }
}
