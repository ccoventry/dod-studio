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
            unsafe { shell_pass_on(gl, everywhere, draw) };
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
    Fog::from_on(imp::get().is_some_and(|gl| unsafe { gl.is_enabled(GL_FOG) }))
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
        Some(gl) => unsafe { with_pass_fog_on(gl, in_pass, draw) },
        None => draw(),
    }
}

const GL_DEPTH_FUNC: u32 = 0x0b74;
const GL_DEPTH_WRITEMASK: u32 = 0x0b72;
const GL_TEXTURE_2D: u32 = 0x0de1;
const GL_FOG: u32 = 0x0b60;
const GL_LESS: u32 = 0x0201;
const GL_GREATER: u32 = 0x0204;
const GL_GEQUAL: u32 = 0x0206;
const GL_ALWAYS: u32 = 0x0207;

/// The few GL calls the shell pass and the fog switch make: the engine's GL
/// in game, a recorder in the tests.
trait GlCalls {
    unsafe fn get_integer(&self, name: u32) -> i32;
    unsafe fn get_boolean(&self, name: u32) -> u8;
    unsafe fn is_enabled(&self, cap: u32) -> bool;
    unsafe fn depth_func(&self, func: u32);
    unsafe fn depth_mask(&self, mask: u8);
    unsafe fn enable(&self, cap: u32);
    unsafe fn disable(&self, cap: u32);
}

/// The depth test for "behind what is drawn": `GL_GREATER`, or `GL_LESS`
/// when the depth range is reversed (`GL_GEQUAL` normal).
fn behind(depth_func: u32) -> u32 {
    if depth_func == GL_GEQUAL || depth_func == GL_GREATER {
        GL_LESS
    } else {
        GL_GREATER
    }
}

/// [`shell_pass`] on `gl`: switches what the shell needs, draws, and puts
/// back exactly what it switched, in reverse order.
///
/// Safety: as [`shell_pass`].
unsafe fn shell_pass_on(gl: &impl GlCalls, everywhere: bool, draw: impl FnOnce()) {
    unsafe {
        let func = gl.get_integer(GL_DEPTH_FUNC) as u32;
        let mask = gl.get_boolean(GL_DEPTH_WRITEMASK);
        let textured = gl.is_enabled(GL_TEXTURE_2D);
        let fogged = gl.is_enabled(GL_FOG);
        gl.depth_func(if everywhere { GL_ALWAYS } else { behind(func) });
        gl.depth_mask(0);
        if textured {
            gl.disable(GL_TEXTURE_2D);
        }
        if fogged {
            gl.disable(GL_FOG);
        }
        draw();
        if fogged {
            gl.enable(GL_FOG);
        }
        if textured {
            gl.enable(GL_TEXTURE_2D);
        }
        gl.depth_mask(mask);
        gl.depth_func(func);
    }
}

/// [`with_pass_fog`] on `gl`.
///
/// Safety: as [`with_pass_fog`].
unsafe fn with_pass_fog_on(gl: &impl GlCalls, in_pass: Fog, draw: impl FnOnce()) {
    let now = Fog::from_on(unsafe { gl.is_enabled(GL_FOG) });
    let turn_on = fog_to_turn_on(in_pass, now);
    if turn_on {
        unsafe { gl.enable(GL_FOG) };
    }
    draw();
    if turn_on {
        unsafe { gl.disable(GL_FOG) };
    }
}

#[cfg(target_arch = "x86")]
mod imp {
    use std::sync::OnceLock;

    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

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

    impl super::GlCalls for Gl {
        unsafe fn get_integer(&self, name: u32) -> i32 {
            let mut value = 0i32;
            unsafe { (self.get_integerv)(name, &mut value) };
            value
        }

        unsafe fn get_boolean(&self, name: u32) -> u8 {
            let mut value = 1u8;
            unsafe { (self.get_booleanv)(name, &mut value) };
            value
        }

        unsafe fn is_enabled(&self, cap: u32) -> bool {
            unsafe { (self.is_enabled)(cap) != 0 }
        }

        unsafe fn depth_func(&self, func: u32) {
            unsafe { (self.depth_func)(func) }
        }

        unsafe fn depth_mask(&self, mask: u8) {
            unsafe { (self.depth_mask)(mask) }
        }

        unsafe fn enable(&self, cap: u32) {
            unsafe { (self.enable)(cap) }
        }

        unsafe fn disable(&self, cap: u32) {
            unsafe { (self.disable)(cap) }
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
    /// No engine GL off the 32-bit build: [`get`] never hands one out.
    pub(super) struct Gl;

    impl super::GlCalls for Gl {
        unsafe fn get_integer(&self, _name: u32) -> i32 {
            0
        }
        unsafe fn get_boolean(&self, _name: u32) -> u8 {
            0
        }
        unsafe fn is_enabled(&self, _cap: u32) -> bool {
            false
        }
        unsafe fn depth_func(&self, _func: u32) {}
        unsafe fn depth_mask(&self, _mask: u8) {}
        unsafe fn enable(&self, _cap: u32) {}
        unsafe fn disable(&self, _cap: u32) {}
    }

    pub(super) fn get() -> Option<&'static Gl> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A GL that answers from `enabled` and records every call that changes
    /// state, and the draw, in order.
    struct Recorder {
        enabled: Vec<u32>,
        calls: RefCell<Vec<String>>,
    }

    impl Recorder {
        fn with(enabled: &[u32]) -> Self {
            Self {
                enabled: enabled.to_vec(),
                calls: RefCell::new(Vec::new()),
            }
        }

        fn note(&self, call: String) {
            self.calls.borrow_mut().push(call);
        }

        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }

    impl GlCalls for Recorder {
        unsafe fn get_integer(&self, _name: u32) -> i32 {
            GL_LESS as i32
        }
        unsafe fn get_boolean(&self, _name: u32) -> u8 {
            1
        }
        unsafe fn is_enabled(&self, cap: u32) -> bool {
            self.enabled.contains(&cap)
        }
        unsafe fn depth_func(&self, func: u32) {
            self.note(format!("depth_func {func:#x}"));
        }
        unsafe fn depth_mask(&self, mask: u8) {
            self.note(format!("depth_mask {mask}"));
        }
        unsafe fn enable(&self, cap: u32) {
            self.note(format!("enable {cap:#x}"));
        }
        unsafe fn disable(&self, cap: u32) {
            self.note(format!("disable {cap:#x}"));
        }
    }

    #[test]
    fn the_shell_is_drawn_without_fog_and_fog_comes_back_after_it() {
        let gl = Recorder::with(&[GL_FOG, GL_TEXTURE_2D]);
        unsafe { shell_pass_on(&gl, false, || gl.note("draw".to_string())) };
        assert_eq!(
            gl.calls(),
            [
                "depth_func 0x204",
                "depth_mask 0",
                "disable 0xde1",
                "disable 0xb60",
                "draw",
                "enable 0xb60",
                "enable 0xde1",
                "depth_mask 1",
                "depth_func 0x201",
            ]
        );
    }

    #[test]
    fn a_shell_pass_without_fog_never_touches_fog() {
        let gl = Recorder::with(&[GL_TEXTURE_2D]);
        unsafe { shell_pass_on(&gl, true, || gl.note("draw".to_string())) };
        let calls = gl.calls();
        assert!(!calls.iter().any(|c| c.ends_with("0xb60")), "{calls:?}");
        assert_eq!(
            calls[0], "depth_func 0x207",
            "outline: depth test passes everywhere"
        );
    }

    #[test]
    fn held_players_get_fog_back_only_when_the_pass_had_it() {
        let gl = Recorder::with(&[]);
        unsafe { with_pass_fog_on(&gl, Fog::On, || gl.note("draw".to_string())) };
        assert_eq!(gl.calls(), ["enable 0xb60", "draw", "disable 0xb60"]);

        let gl = Recorder::with(&[]);
        unsafe { with_pass_fog_on(&gl, Fog::Off, || gl.note("draw".to_string())) };
        assert_eq!(gl.calls(), ["draw"]);
    }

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
