//! Finding a GL function in `opengl32.dll`, the engine's own GL.
//!
//! The modules that draw or change GL state themselves (`gl_zoom`,
//! `crosshair_outline`, `deathmsg::backdrop`, `gun_fov`) each keep a small
//! table of the calls they need; this is the one lookup they share. The
//! engine's `qgl*` slots are not used: their addresses differ per build, and
//! `opengl32.dll` is loaded before anything draws.

#![cfg(target_arch = "x86")]

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

/// The address of `opengl32.dll`'s export `name`, for the caller to
/// `transmute` to that function's own (stdcall) signature. Fails while
/// `opengl32.dll` is not loaded or when it has no such export.
pub(crate) fn export(name: &std::ffi::CStr) -> Result<usize, String> {
    // Safety: a NUL-terminated module name; no reference is taken.
    let module = unsafe { GetModuleHandleA(c"opengl32.dll".as_ptr() as *const u8) };
    if module.is_null() {
        return Err("opengl32.dll is not loaded".to_string());
    }
    // Safety: a loaded module and a NUL-terminated export name.
    unsafe { GetProcAddress(module, name.as_ptr() as *const u8) }
        .map(|p| p as usize)
        .ok_or_else(|| format!("opengl32.dll has no {}", name.to_string_lossy()))
}
