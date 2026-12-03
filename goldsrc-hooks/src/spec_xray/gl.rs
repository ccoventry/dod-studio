//! The GL state around x-ray's shell pass (#1297): the depth test turned
//! round (or off, for the outline round players in view), no depth writes, no
//! texture and no fog, all put back afterwards; and fog for the players drawn
//! after the solid entities (#1603). From `opengl32.dll`'s own exports,
//! the engine's GL, on the engine's thread.

/// Runs `draw` with the depth test passing only behind what is already
/// drawn (`everywhere`: passing everywhere), no depth writes, texturing off
/// and fog off, then puts all four back. `false` when GL is not available
/// (nothing drawn). Fog off: the shell is added to the picture, so a fogged
/// shell (DoD's `cl_fog 1`, the default, fogs towards mid grey) adds grey to
/// whatever is behind it and every team's glow fades to white with distance.
///
/// Safety: on the engine's thread, with its GL context current.
pub(super) unsafe fn shell_pass(everywhere: bool, draw: impl FnOnce()) -> bool {
    match imp::get() {
        Some(gl) => {
            unsafe { gl.shell_pass(everywhere, draw) };
            true
        }
        None => false,
    }
}

/// Fog as the solid entities had it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fog {
    On,
    Off,
}

impl Fog {
    pub(super) fn from_on(on: bool) -> Self {
        if on { Fog::On } else { Fog::Off }
    }

    pub(super) fn is_on(self) -> bool {
        self == Fog::On
    }
}

/// Fog now. GoldSrc's fog (DoD's `cl_fog`, a map's `env_fog`) is the fixed
/// function `GL_FOG` for models on both builds: the Anniversary engine's fog
/// switch (`hw+0x24c080`) also sets a uniform, but on its world shaders
/// only, which never draw a model.
///
/// Safety: on the engine's thread, with its GL context current.
pub(super) unsafe fn fog_now() -> Fog {
    Fog::from_on(imp::get().is_some_and(|gl| unsafe { gl.fog_enabled() }))
}

/// Whether fog must be turned on to draw as the solid entities did: it was
/// on for them and is off now (the engine turns it off around
/// `HUD_DrawNormalTriangles`); fog turned on here is turned off afterwards,
/// and fog already on is left alone.
fn fog_to_turn_on(in_pass: Fog, now: Fog) -> bool {
    in_pass.is_on() && !now.is_on()
}

/// Runs `draw` with fog as it was in the solid pass, then puts it back.
///
/// Safety: on the engine's thread, with its GL context current.
pub(super) unsafe fn with_pass_fog(in_pass: Fog, draw: impl FnOnce()) {
    match imp::get() {
        Some(gl) => unsafe { gl.with_pass_fog(in_pass, draw) },
        None => draw(),
    }
}

#[cfg(target_arch = "x86")]
mod imp {
    use std::sync::OnceLock;

    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    const GL_DEPTH_FUNC: u32 = 0x0b74;
    const GL_DEPTH_WRITEMASK: u32 = 0x0b72;
    const GL_TEXTURE_2D: u32 = 0x0de1;
    const GL_FOG: u32 = 0x0b60;
    const GL_LESS: u32 = 0x0201;
    const GL_GREATER: u32 = 0x0204;
    const GL_GEQUAL: u32 = 0x0206;
    const GL_ALWAYS: u32 = 0x0207;

    type GetIntegervFn = unsafe extern "system" fn(u32, *mut i32);
    type GetBooleanvFn = unsafe extern "system" fn(u32, *mut u8);
    type EnumFn = unsafe extern "system" fn(u32);
    type MaskFn = unsafe extern "system" fn(u8);
    type IsEnabledFn = unsafe extern "system" fn(u32) -> u8;

    pub(super) struct Gl {
        get_integerv: GetIntegervFn,
        get_booleanv: GetBooleanvFn,
        depth_func: EnumFn,
        depth_mask: MaskFn,
        enable: EnumFn,
        disable: EnumFn,
        is_enabled: IsEnabledFn,
    }

    /// The depth test for "behind what is drawn": `GL_GREATER`, or
    /// `GL_LESS` when the depth range is reversed (`GL_GEQUAL` normal).
    fn behind(depth_func: u32) -> u32 {
        if depth_func == GL_GEQUAL || depth_func == GL_GREATER {
            GL_LESS
        } else {
            GL_GREATER
        }
    }

    impl Gl {
        pub(super) unsafe fn shell_pass(&self, everywhere: bool, draw: impl FnOnce()) {
            unsafe {
                let mut func = 0i32;
                (self.get_integerv)(GL_DEPTH_FUNC, &mut func);
                let mut mask = 1u8;
                (self.get_booleanv)(GL_DEPTH_WRITEMASK, &mut mask);
                let textured = (self.is_enabled)(GL_TEXTURE_2D) != 0;
                let fogged = self.fog_enabled();
                (self.depth_func)(if everywhere {
                    GL_ALWAYS
                } else {
                    behind(func as u32)
                });
                (self.depth_mask)(0);
                if textured {
                    (self.disable)(GL_TEXTURE_2D);
                }
                if fogged {
                    (self.disable)(GL_FOG);
                }
                draw();
                if fogged {
                    (self.enable)(GL_FOG);
                }
                if textured {
                    (self.enable)(GL_TEXTURE_2D);
                }
                (self.depth_mask)(mask);
                (self.depth_func)(func as u32);
            }
        }

        pub(super) unsafe fn fog_enabled(&self) -> bool {
            unsafe { (self.is_enabled)(GL_FOG) != 0 }
        }

        pub(super) unsafe fn with_pass_fog(&self, in_pass: super::Fog, draw: impl FnOnce()) {
            let now = super::Fog::from_on(unsafe { self.fog_enabled() });
            let turn_on = super::fog_to_turn_on(in_pass, now);
            if turn_on {
                unsafe { (self.enable)(GL_FOG) };
            }
            draw();
            if turn_on {
                unsafe { (self.disable)(GL_FOG) };
            }
        }
    }

    static GL: OnceLock<Option<Gl>> = OnceLock::new();

    fn load() -> Option<Gl> {
        let module = unsafe { GetModuleHandleA(c"opengl32.dll".as_ptr() as *const u8) };
        if module.is_null() {
            return None;
        }
        let proc = |name: &std::ffi::CStr| -> Option<usize> {
            unsafe { GetProcAddress(module, name.as_ptr() as *const u8) }.map(|p| p as usize)
        };
        // Safety: the exported functions' own signatures (stdcall).
        unsafe {
            use std::mem::transmute as t;
            Some(Gl {
                get_integerv: t::<usize, GetIntegervFn>(proc(c"glGetIntegerv")?),
                get_booleanv: t::<usize, GetBooleanvFn>(proc(c"glGetBooleanv")?),
                depth_func: t::<usize, EnumFn>(proc(c"glDepthFunc")?),
                depth_mask: t::<usize, MaskFn>(proc(c"glDepthMask")?),
                enable: t::<usize, EnumFn>(proc(c"glEnable")?),
                disable: t::<usize, EnumFn>(proc(c"glDisable")?),
                is_enabled: t::<usize, IsEnabledFn>(proc(c"glIsEnabled")?),
            })
        }
    }

    pub(super) fn get() -> Option<&'static Gl> {
        GL.get_or_init(load).as_ref()
    }
}

#[cfg(not(target_arch = "x86"))]
mod imp {
    pub(super) struct Gl;

    impl Gl {
        pub(super) unsafe fn shell_pass(&self, _everywhere: bool, _draw: impl FnOnce()) {}

        pub(super) unsafe fn fog_enabled(&self) -> bool {
            false
        }

        pub(super) unsafe fn with_pass_fog(&self, _in_pass: super::Fog, draw: impl FnOnce()) {
            draw()
        }
    }

    pub(super) fn get() -> Option<&'static Gl> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fog_is_turned_on_only_when_the_pass_had_it_and_it_is_off_now() {
        assert!(
            fog_to_turn_on(Fog::On, Fog::Off),
            "the engine turned it off"
        );
        assert!(!fog_to_turn_on(Fog::On, Fog::On), "already on: leave it");
        assert!(!fog_to_turn_on(Fog::Off, Fog::Off), "no fog in the pass");
        assert!(
            !fog_to_turn_on(Fog::Off, Fog::On),
            "never turned off either"
        );
    }
}
