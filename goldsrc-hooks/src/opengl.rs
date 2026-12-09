//! What the modules that call GL themselves share: finding a function in
//! `opengl32.dll`, the engine's own GL; keeping a module's table of them
//! once loaded; and switching the matrix mode for a moment.
//!
//! The modules (`gl_zoom`, `crosshair_outline`, `deathmsg::backdrop`,
//! `gun_fov`) each keep a small table of the calls they need. The engine's
//! `qgl*` slots are not used: their addresses differ per build, and
//! `opengl32.dll` is loaded before anything draws.

#![cfg(target_arch = "x86")]

use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

pub(crate) const GL_MODELVIEW: u32 = 0x1700;
pub(crate) const GL_PROJECTION: u32 = 0x1701;
const GL_MATRIX_MODE: u32 = 0x0ba0;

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

/// A module's table in `cell`, loading it with `load` the first time. A
/// failure is not kept, so a later call can still load it. Only the engine's
/// thread loads tables, so no other load can land between the check and
/// the store; if one did, the table already kept is the one returned.
pub(crate) fn kept<T>(
    cell: &'static OnceLock<T>,
    load: impl FnOnce() -> Result<T, String>,
) -> Result<&'static T, String> {
    if let Some(table) = cell.get() {
        return Ok(table);
    }
    let loaded = load()?;
    Ok(cell.get_or_init(|| loaded))
}

type GetIntegervFn = unsafe extern "system" fn(u32, *mut i32);
type MatrixModeFn = unsafe extern "system" fn(u32);

struct Matrix {
    get_integerv: GetIntegervFn,
    matrix_mode: MatrixModeFn,
}

static MATRIX: OnceLock<Matrix> = OnceLock::new();

fn matrix() -> Result<&'static Matrix, String> {
    kept(&MATRIX, || {
        // Safety: the exported functions' own signatures (stdcall).
        unsafe {
            Ok(Matrix {
                get_integerv: std::mem::transmute::<usize, GetIntegervFn>(export(
                    c"glGetIntegerv",
                )?),
                matrix_mode: std::mem::transmute::<usize, MatrixModeFn>(export(c"glMatrixMode")?),
            })
        }
    })
}

/// Runs `work` with `mode` (`GL_MODELVIEW`, `GL_PROJECTION`) the current
/// matrix mode, then puts back the one that was current. Fails, without
/// calling `work`, when the GL calls cannot be had.
///
/// Safety: on the engine's thread with its GL context current.
pub(crate) unsafe fn in_matrix_mode<R>(mode: u32, work: impl FnOnce() -> R) -> Result<R, String> {
    let m = matrix()?;
    let mut was: i32 = mode as i32;
    // Safety: the caller's; one int out.
    unsafe { (m.get_integerv)(GL_MATRIX_MODE, &mut was) };
    if was != mode as i32 {
        // Safety: the caller's.
        unsafe { (m.matrix_mode)(mode) };
    }
    let out = work();
    if was != mode as i32 {
        // Safety: the caller's; the mode GL itself reported.
        unsafe { (m.matrix_mode)(was as u32) };
    }
    Ok(out)
}
