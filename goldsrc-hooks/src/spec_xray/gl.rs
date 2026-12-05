//! The GL state around x-ray's silhouette pass (#1297, #1742): one flat
//! colour (fog that is total at every distance, so every pixel is the fog
//! colour whatever the engine's light and textures give), no blending, no
//! depth writes, the depth test turned round, and a thin rim drawn as lines;
//! all put back afterwards. And fog for the players drawn after the solid
//! entities (#1603). From `opengl32.dll`'s own exports, the engine's GL, on
//! the engine's thread.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// What the pass draws: the player's colour and whether players in plain view
/// get an outline too (`ds_spec_xray_show 2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) colour: [u8; 3],
    pub(super) outline_in_view: bool,
}

/// Runs `draw` (the renderer's `StudioDrawPlayer`) with the pass's common
/// state, then puts it back. Each `StudioDrawPoints` call inside it goes
/// through [`draw_steps`], which draws the look's steps. `false` when GL is
/// not available (nothing drawn).
///
/// Safety: on the engine's thread, with its GL context current.
pub(super) unsafe fn silhouette_pass(look: Look, draw: impl FnOnce()) -> bool {
    match imp::get() {
        Some(gl) => {
            unsafe { silhouette_pass_on(gl, look, draw) };
            true
        }
        None => false,
    }
}

/// Draws one `StudioDrawPoints` call (`draw`) once per step of the running
/// pass's look ([`steps`]). Outside [`silhouette_pass`] it draws nothing:
/// the caller only comes here during the pass.
///
/// Safety: on the engine's thread, inside [`silhouette_pass`]'s `draw`.
pub(super) unsafe fn draw_steps(draw: impl Fn()) {
    if let Some(gl) = imp::get() {
        unsafe { draw_steps_in_pass(gl, draw) };
    }
}

/// Whether a silhouette pass is running: the renderer's draws inside it go
/// through [`draw_steps`], and a player drawn inside it gets no pass of his
/// own. The one record of it ([`silhouette_pass`] sets it only when it
/// draws).
pub(super) fn in_pass() -> bool {
    PASS.active.load(Ordering::Relaxed)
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
const GL_BLEND: u32 = 0x0be2;
const GL_FOG_BIT: u32 = 0x0080;
const GL_FOG_MODE: u32 = 0x0b65;
const GL_FOG_START: u32 = 0x0b63;
const GL_FOG_END: u32 = 0x0b64;
const GL_FOG_COLOR: u32 = 0x0b66;
const GL_FOG_COORD_SRC: u32 = 0x8450;
const GL_FRAGMENT_DEPTH: u32 = 0x8452;
const GL_LINEAR: u32 = 0x2601;
const GL_FRONT: u32 = 0x0404;
const GL_BACK: u32 = 0x0405;
const GL_FRONT_AND_BACK: u32 = 0x0408;
const GL_POLYGON_MODE: u32 = 0x0b40;
const GL_LINE_WIDTH: u32 = 0x0b21;
const GL_VIEWPORT: u32 = 0x0ba2;
const GL_LINE: u32 = 0x1b01;
const GL_FILL: u32 = 0x1b02;
const GL_LESS: u32 = 0x0201;
const GL_GREATER: u32 = 0x0204;
const GL_GEQUAL: u32 = 0x0206;
const GL_ALWAYS: u32 = 0x0207;

/// The rim's line width per pixel of picture height: 3 px at 1080 lines, of
/// which the outer half shows past the fill, whatever the distance.
const LINE_PER_HEIGHT: f32 = 1.0 / 360.0;
/// The thinnest rim: below 2 px its outer half is gone.
const LINE_WIDTH_MIN: f32 = 2.0;
/// The widest rim: past 8 px (4K and up) it starts to swallow thin parts, and
/// some drivers cap wide lines near there anyway.
const LINE_WIDTH_MAX: f32 = 8.0;
/// The rim's colour as a share of the player's: dark enough to part the
/// silhouette from a bright wall, still the team's hue.
const RIM_SHARE: f32 = 0.35;

/// The look of the pass running now, for [`draw_steps`]: set by
/// [`silhouette_pass_on`] for its length. Engine thread only; atomics so it
/// can be a `static`.
struct Pass {
    active: AtomicBool,
    colour: AtomicU32,
    outline_in_view: AtomicBool,
    /// The depth test for "behind what is drawn" ([`behind`]).
    behind: AtomicU32,
    /// The rim's line width ([`line_width`]), as `f32` bits.
    width: AtomicU32,
}

impl Pass {
    fn look(&self) -> Look {
        let [r, g, b, _] = self.colour.load(Ordering::Relaxed).to_le_bytes();
        Look {
            colour: [r, g, b],
            outline_in_view: self.outline_in_view.load(Ordering::Relaxed),
        }
    }

    fn width(&self) -> f32 {
        f32::from_bits(self.width.load(Ordering::Relaxed))
    }

    fn start(&self, look: Look, behind: u32, width: f32) {
        self.width.store(width.to_bits(), Ordering::Relaxed);
        let [r, g, b] = look.colour;
        self.colour
            .store(u32::from_le_bytes([r, g, b, 0]), Ordering::Relaxed);
        self.outline_in_view
            .store(look.outline_in_view, Ordering::Relaxed);
        self.behind.store(behind, Ordering::Relaxed);
        self.active.store(true, Ordering::Relaxed);
    }

    fn end(&self) {
        self.active.store(false, Ordering::Relaxed);
    }
}

static PASS: Pass = Pass {
    active: AtomicBool::new(false),
    colour: AtomicU32::new(0),
    outline_in_view: AtomicBool::new(false),
    behind: AtomicU32::new(GL_GREATER),
    width: AtomicU32::new(0),
};

/// One draw of the model in the pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    depth_func: u32,
    polygon_mode: u32,
    colour: [u8; 3],
}

/// The draws of one model for `look`, in order, `behind` being the depth test
/// that passes only behind what is drawn. Nothing writes depth, so a later
/// step simply paints over an earlier one:
/// - with an outline for players in view, lines in the player's colour
///   wherever they are; the player himself, drawn after the pass, covers
///   their inner half where he is in view, which leaves a crisp outline in
///   his team's colour (#1743: the old pushed-out shell left a faint, dark
///   ring round a player standing in a dark spot);
/// - the rim: lines in a darker shade where he is hidden, centred on the
///   model's edges, so the fill covers their inner half;
/// - the fill: the model in one flat colour where he is hidden, exactly his
///   own shape, nothing pushed out (#1742).
fn steps(look: Look, behind: u32) -> impl Iterator<Item = Step> {
    let outline = look.outline_in_view.then_some(Step {
        depth_func: GL_ALWAYS,
        polygon_mode: GL_LINE,
        colour: look.colour,
    });
    let rim = Step {
        depth_func: behind,
        polygon_mode: GL_LINE,
        colour: rim_colour(look.colour),
    };
    let fill = Step {
        depth_func: behind,
        polygon_mode: GL_FILL,
        colour: look.colour,
    };
    outline.into_iter().chain([rim, fill])
}

/// The rim's shade of `colour`.
fn rim_colour(colour: [u8; 3]) -> [u8; 3] {
    colour.map(|c| (c as f32 * RIM_SHARE).round() as u8)
}

/// The rim's line width for a picture `height` pixels tall: 2 to 8.
fn line_width(height: i32) -> f32 {
    (height.max(0) as f32 * LINE_PER_HEIGHT)
        .round()
        .clamp(LINE_WIDTH_MIN, LINE_WIDTH_MAX)
}

/// `colour` as GL's four floats, opaque.
fn rgba(colour: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = colour.map(|c| c as f32 / 255.0);
    [r, g, b, 1.0]
}

/// The few GL calls the pass and the fog switch make: the engine's GL in
/// game, a recorder in the tests.
trait GlCalls {
    /// `glGetIntegerv`, into `out`, which the caller sizes for `name` (the
    /// viewport's four, the polygon mode's two).
    unsafe fn get_integers(&self, name: u32, out: &mut [i32]);
    unsafe fn get_float(&self, name: u32) -> f32;
    unsafe fn get_boolean(&self, name: u32) -> u8;
    unsafe fn is_enabled(&self, cap: u32) -> bool;
    unsafe fn depth_func(&self, func: u32);
    unsafe fn depth_mask(&self, mask: u8);
    unsafe fn enable(&self, cap: u32);
    unsafe fn disable(&self, cap: u32);
    unsafe fn push_attrib(&self, mask: u32);
    unsafe fn pop_attrib(&self);
    unsafe fn fog_i(&self, name: u32, value: u32);
    unsafe fn fog_f(&self, name: u32, value: f32);
    unsafe fn fog_colour(&self, value: [f32; 4]);
    unsafe fn polygon_mode(&self, face: u32, mode: u32);
    unsafe fn line_width(&self, width: f32);

    unsafe fn get_integer(&self, name: u32) -> i32 {
        let mut value = [0i32];
        unsafe { self.get_integers(name, &mut value) };
        value[0]
    }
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

/// The capabilities turned off for the pass: texture (nothing to sample when
/// fog paints over it anyway) and blending (opaque, so a bright wall never
/// washes the colour out).
const OFF_FOR_PASS: [u32; 2] = [GL_TEXTURE_2D, GL_BLEND];

/// Linear fog that ends before the eye (`end` -1, `start` -2): every
/// fragment, at any distance, gets fog factor 0, which is the fog colour
/// alone. Fog comes after texturing and the vertex colour, so this paints a
/// part in one flat colour even where the engine turns its texture back on
/// for a mesh, which it does for heads and guns.
const FOG_START: f32 = -2.0;
const FOG_END: f32 = -1.0;

/// [`silhouette_pass`] on `gl`: saves the state the steps change, draws,
/// and puts all of it back. Fog (on or off, and its settings) goes back with
/// `GL_FOG_BIT`, as the engine or a map set it.
///
/// Safety: as [`silhouette_pass`].
unsafe fn silhouette_pass_on(gl: &impl GlCalls, look: Look, draw: impl FnOnce()) {
    unsafe {
        let func = gl.get_integer(GL_DEPTH_FUNC) as u32;
        let mask = gl.get_boolean(GL_DEPTH_WRITEMASK);
        let mut polygon = [GL_FILL as i32; 2];
        gl.get_integers(GL_POLYGON_MODE, &mut polygon);
        let width = gl.get_float(GL_LINE_WIDTH);
        let mut viewport = [0i32; 4];
        gl.get_integers(GL_VIEWPORT, &mut viewport);
        let was_on = OFF_FOR_PASS.map(|cap| gl.is_enabled(cap));
        gl.push_attrib(GL_FOG_BIT);
        PASS.start(look, behind(func), line_width(viewport[3]));
        draw();
        PASS.end();
        gl.line_width(width);
        restore_polygon_mode(gl, polygon);
        gl.depth_mask(mask);
        gl.depth_func(func);
        gl.pop_attrib();
        for (cap, on) in OFF_FOR_PASS.iter().zip(was_on) {
            if on {
                gl.enable(*cap);
            } else {
                gl.disable(*cap);
            }
        }
    }
}

/// Puts back the polygon mode `glGetIntegerv(GL_POLYGON_MODE)` gave: front
/// face, then back face.
///
/// Safety: as [`silhouette_pass`].
unsafe fn restore_polygon_mode(gl: &impl GlCalls, [front, back]: [i32; 2]) {
    unsafe {
        if front == back {
            gl.polygon_mode(GL_FRONT_AND_BACK, front as u32);
        } else {
            gl.polygon_mode(GL_FRONT, front as u32);
            gl.polygon_mode(GL_BACK, back as u32);
        }
    }
}

/// [`draw_steps`] on `gl` for the running pass: nothing outside one.
///
/// Safety: as [`draw_steps`].
unsafe fn draw_steps_in_pass(gl: &impl GlCalls, draw: impl Fn()) {
    if !in_pass() {
        return;
    }
    unsafe {
        draw_steps_on(
            gl,
            PASS.look(),
            PASS.behind.load(Ordering::Relaxed),
            PASS.width(),
            draw,
        )
    };
}

/// One model part's steps on `gl`: each step sets the whole of the pass's
/// state before its draw, not only what differs from the last step, because
/// between two parts of a model (body, helmet, head, gear) the renderer turns
/// texturing back on and the engine's shadow turns depth writes on.
///
/// Safety: as [`draw_steps`].
unsafe fn draw_steps_on(gl: &impl GlCalls, look: Look, behind: u32, width: f32, draw: impl Fn()) {
    for step in steps(look, behind) {
        unsafe { apply(gl, step, width) };
        draw();
    }
}

/// Sets the state one step draws with: texture and blending off, total fog in
/// the step's colour, no depth writes, the rim's line width, the step's depth
/// test and polygon mode.
///
/// Safety: as [`draw_steps`].
unsafe fn apply(gl: &impl GlCalls, step: Step, width: f32) {
    unsafe {
        for cap in OFF_FOR_PASS {
            gl.disable(cap);
        }
        gl.enable(GL_FOG);
        gl.fog_i(GL_FOG_MODE, GL_LINEAR);
        gl.fog_i(GL_FOG_COORD_SRC, GL_FRAGMENT_DEPTH);
        gl.fog_f(GL_FOG_START, FOG_START);
        gl.fog_f(GL_FOG_END, FOG_END);
        gl.fog_colour(rgba(step.colour));
        gl.depth_mask(0);
        gl.line_width(width);
        gl.depth_func(step.depth_func);
        gl.polygon_mode(GL_FRONT_AND_BACK, step.polygon_mode);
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
    type GetFloatvFn = unsafe extern "system" fn(u32, *mut f32);
    type GetBooleanvFn = unsafe extern "system" fn(u32, *mut u8);
    type EnumFn = unsafe extern "system" fn(u32);
    type MaskFn = unsafe extern "system" fn(u8);
    type IsEnabledFn = unsafe extern "system" fn(u32) -> u8;
    type VoidFn = unsafe extern "system" fn();
    type FogiFn = unsafe extern "system" fn(u32, i32);
    type FogfFn = unsafe extern "system" fn(u32, f32);
    type FogfvFn = unsafe extern "system" fn(u32, *const f32);
    type PolygonModeFn = unsafe extern "system" fn(u32, u32);
    type FloatFn = unsafe extern "system" fn(f32);

    pub(super) struct Gl {
        get_integerv: GetIntegervFn,
        get_floatv: GetFloatvFn,
        get_booleanv: GetBooleanvFn,
        depth_func: EnumFn,
        depth_mask: MaskFn,
        enable: EnumFn,
        disable: EnumFn,
        is_enabled: IsEnabledFn,
        push_attrib: EnumFn,
        pop_attrib: VoidFn,
        fogi: FogiFn,
        fogf: FogfFn,
        fogfv: FogfvFn,
        polygon_mode: PolygonModeFn,
        line_width: FloatFn,
    }

    impl super::GlCalls for Gl {
        unsafe fn get_integers(&self, name: u32, out: &mut [i32]) {
            unsafe { (self.get_integerv)(name, out.as_mut_ptr()) };
        }

        unsafe fn get_float(&self, name: u32) -> f32 {
            let mut value = 1.0f32;
            unsafe { (self.get_floatv)(name, &mut value) };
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

        unsafe fn push_attrib(&self, mask: u32) {
            unsafe { (self.push_attrib)(mask) }
        }

        unsafe fn pop_attrib(&self) {
            unsafe { (self.pop_attrib)() }
        }

        unsafe fn fog_i(&self, name: u32, value: u32) {
            unsafe { (self.fogi)(name, value as i32) }
        }

        unsafe fn fog_f(&self, name: u32, value: f32) {
            unsafe { (self.fogf)(name, value) }
        }

        unsafe fn fog_colour(&self, value: [f32; 4]) {
            unsafe { (self.fogfv)(super::GL_FOG_COLOR, value.as_ptr()) }
        }

        unsafe fn polygon_mode(&self, face: u32, mode: u32) {
            unsafe { (self.polygon_mode)(face, mode) }
        }

        unsafe fn line_width(&self, width: f32) {
            unsafe { (self.line_width)(width) }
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
                get_floatv: t::<usize, GetFloatvFn>(proc(c"glGetFloatv")?),
                get_booleanv: t::<usize, GetBooleanvFn>(proc(c"glGetBooleanv")?),
                depth_func: t::<usize, EnumFn>(proc(c"glDepthFunc")?),
                depth_mask: t::<usize, MaskFn>(proc(c"glDepthMask")?),
                enable: t::<usize, EnumFn>(proc(c"glEnable")?),
                disable: t::<usize, EnumFn>(proc(c"glDisable")?),
                is_enabled: t::<usize, IsEnabledFn>(proc(c"glIsEnabled")?),
                push_attrib: t::<usize, EnumFn>(proc(c"glPushAttrib")?),
                pop_attrib: t::<usize, VoidFn>(proc(c"glPopAttrib")?),
                fogi: t::<usize, FogiFn>(proc(c"glFogi")?),
                fogf: t::<usize, FogfFn>(proc(c"glFogf")?),
                fogfv: t::<usize, FogfvFn>(proc(c"glFogfv")?),
                polygon_mode: t::<usize, PolygonModeFn>(proc(c"glPolygonMode")?),
                line_width: t::<usize, FloatFn>(proc(c"glLineWidth")?),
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
        unsafe fn get_integers(&self, _name: u32, _out: &mut [i32]) {}
        unsafe fn get_float(&self, _name: u32) -> f32 {
            1.0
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
        unsafe fn push_attrib(&self, _mask: u32) {}
        unsafe fn pop_attrib(&self) {}
        unsafe fn fog_i(&self, _name: u32, _value: u32) {}
        unsafe fn fog_f(&self, _name: u32, _value: f32) {}
        unsafe fn fog_colour(&self, _value: [f32; 4]) {}
        unsafe fn polygon_mode(&self, _face: u32, _mode: u32) {}
        unsafe fn line_width(&self, _width: f32) {}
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
    /// state, and the draws, in order.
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
        unsafe fn get_integers(&self, name: u32, out: &mut [i32]) {
            match name {
                GL_DEPTH_FUNC => out[0] = GL_LESS as i32,
                GL_POLYGON_MODE => out.fill(GL_FILL as i32),
                GL_VIEWPORT => out.copy_from_slice(&[0, 0, 1920, 1080]),
                _ => {}
            }
        }
        unsafe fn get_float(&self, _name: u32) -> f32 {
            1.0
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
        unsafe fn push_attrib(&self, mask: u32) {
            self.note(format!("push_attrib {mask:#x}"));
        }
        unsafe fn pop_attrib(&self) {
            self.note("pop_attrib".to_string());
        }
        unsafe fn fog_i(&self, name: u32, value: u32) {
            self.note(format!("fog_i {name:#x} {value:#x}"));
        }
        unsafe fn fog_f(&self, name: u32, value: f32) {
            self.note(format!("fog_f {name:#x} {value}"));
        }
        unsafe fn fog_colour(&self, value: [f32; 4]) {
            self.note(format!("fog_colour {value:?}"));
        }
        unsafe fn polygon_mode(&self, face: u32, mode: u32) {
            self.note(format!("polygon_mode {face:#x} {mode:#x}"));
        }
        unsafe fn line_width(&self, width: f32) {
            self.note(format!("line_width {width}"));
        }
    }

    const GREEN: Look = Look {
        colour: [60, 200, 60],
        outline_in_view: false,
    };

    /// `PASS` is one static: tests that run a pass take turns, or one test's
    /// pass would be "running" in another's.
    fn pass_turn() -> std::sync::MutexGuard<'static, ()> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The calls [`apply`] makes for a step in `colour`, depth test `depth`
    /// and polygon mode `mode`, 3 px lines.
    fn applied(colour: [u8; 3], depth: u32, mode: u32) -> Vec<String> {
        vec![
            "disable 0xde1".to_string(),
            "disable 0xbe2".to_string(),
            "enable 0xb60".to_string(),
            "fog_i 0xb65 0x2601".to_string(),
            "fog_i 0x8450 0x8452".to_string(),
            "fog_f 0xb63 -2".to_string(),
            "fog_f 0xb64 -1".to_string(),
            format!("fog_colour {:?}", rgba(colour)),
            "depth_mask 0".to_string(),
            "line_width 3".to_string(),
            format!("depth_func {depth:#x}"),
            format!("polygon_mode 0x408 {mode:#x}"),
        ]
    }

    #[test]
    fn the_pass_puts_back_everything_its_steps_change() {
        let _turn = pass_turn();
        let gl = Recorder::with(&[GL_TEXTURE_2D, GL_BLEND]);
        unsafe { silhouette_pass_on(&gl, GREEN, || gl.note("draw".to_string())) };
        assert_eq!(
            gl.calls(),
            [
                "push_attrib 0x80",
                "draw",
                "line_width 1",
                "polygon_mode 0x408 0x1b02",
                "depth_mask 1",
                "depth_func 0x201",
                "pop_attrib",
                "enable 0xde1",
                "enable 0xbe2",
            ]
        );
        assert_eq!(PASS.width(), 3.0, "the rim width for a 1080-line picture");
    }

    #[test]
    fn what_was_off_before_the_pass_is_off_after_it() {
        let _turn = pass_turn();
        let gl = Recorder::with(&[]);
        unsafe { silhouette_pass_on(&gl, GREEN, || {}) };
        let calls = gl.calls();
        for cap in OFF_FOR_PASS {
            assert!(calls.contains(&format!("disable {cap:#x}")), "{calls:?}");
            assert!(!calls.contains(&format!("enable {cap:#x}")), "{calls:?}");
        }
    }

    #[test]
    fn the_pass_hands_its_steps_the_turned_round_depth_test() {
        let _turn = pass_turn();
        // The recorder's depth test is GL_LESS: hidden means GL_GREATER.
        let gl = Recorder::with(&[]);
        unsafe {
            silhouette_pass_on(&gl, GREEN, || {
                assert!(in_pass());
                draw_steps_in_pass(&gl, || gl.note("draw".to_string()));
            })
        };
        let calls = gl.calls();
        let draws = calls.iter().filter(|c| *c == "draw").count();
        assert_eq!(draws, 2, "rim and fill: {calls:?}");
        let tests: Vec<_> = calls
            .iter()
            .take_while(|c| *c != "line_width 1")
            .filter(|c| c.starts_with("depth_func"))
            .collect();
        assert_eq!(tests, ["depth_func 0x204", "depth_func 0x204"]);
        let colours: Vec<_> = calls
            .iter()
            .filter(|c| c.starts_with("fog_colour"))
            .cloned()
            .collect();
        assert_eq!(
            colours,
            [
                format!("fog_colour {:?}", rgba(rim_colour(GREEN.colour))),
                format!("fog_colour {:?}", rgba(GREEN.colour)),
            ],
            "the pass's own look"
        );
    }

    #[test]
    fn the_pass_is_over_when_it_returns() {
        let _turn = pass_turn();
        let gl = Recorder::with(&[]);
        unsafe { silhouette_pass_on(&gl, GREEN, || {}) };
        assert!(!in_pass());
        let after = Recorder::with(&[]);
        unsafe { draw_steps_in_pass(&after, || after.note("draw".to_string())) };
        assert_eq!(after.calls(), Vec::<String>::new(), "a draw after the pass");
    }

    #[test]
    fn each_model_draw_is_rim_lines_then_a_flat_fill_each_with_the_whole_state() {
        let gl = Recorder::with(&[]);
        unsafe { draw_steps_on(&gl, GREEN, GL_GREATER, 3.0, || gl.note("draw".to_string())) };
        let mut want = applied(rim_colour(GREEN.colour), GL_GREATER, GL_LINE);
        want.push("draw".to_string());
        want.extend(applied(GREEN.colour, GL_GREATER, GL_FILL));
        want.push("draw".to_string());
        assert_eq!(gl.calls(), want);
    }

    #[test]
    fn outlines_for_players_in_view_come_first_in_the_team_colour_through_everything() {
        let look = Look {
            outline_in_view: true,
            ..GREEN
        };
        let all: Vec<Step> = steps(look, GL_GREATER).collect();
        assert_eq!(all.len(), 3);
        assert_eq!(
            all[0],
            Step {
                depth_func: GL_ALWAYS,
                polygon_mode: GL_LINE,
                colour: look.colour,
            },
            "the outline: the player's own colour, never a dark ring (#1743)"
        );
        assert_eq!(all[1..], steps(GREEN, GL_GREATER).collect::<Vec<_>>()[..]);
        assert!(
            all.iter()
                .all(|s| s.depth_func != GL_ALWAYS || s.polygon_mode == GL_LINE),
            "the fill never ignores depth"
        );
    }

    #[test]
    fn the_fog_is_total_at_every_distance() {
        // Linear fog factor (end - d) / (end - start), clamped to 0..1: 0
        // (all fog colour) for every distance in front of the eye.
        for d in [0.0f32, 1.0, 100.0, 8192.0] {
            let factor = ((FOG_END - d) / (FOG_END - FOG_START)).clamp(0.0, 1.0);
            assert_eq!(factor, 0.0, "distance {d}");
        }
    }

    #[test]
    fn steps_use_the_reversed_test_when_the_depth_range_is_reversed() {
        assert_eq!(behind(GL_LESS), GL_GREATER);
        assert_eq!(behind(0x0203), GL_GREATER, "GL_LEQUAL");
        assert_eq!(behind(GL_GEQUAL), GL_LESS);
        assert!(steps(GREEN, GL_LESS).all(|s| s.depth_func == GL_LESS));
    }

    #[test]
    fn the_rim_is_a_darker_shade_of_the_team_colour() {
        assert_eq!(rim_colour([60, 200, 60]), [21, 70, 21]);
        assert_eq!(rim_colour([0, 0, 0]), [0, 0, 0]);
        assert_eq!(rim_colour([255, 255, 255]), [89, 89, 89]);
    }

    #[test]
    fn the_rim_keeps_about_the_same_width_on_screen_at_any_resolution() {
        assert_eq!(line_width(1080), 3.0);
        assert_eq!(line_width(2160), 6.0);
        assert_eq!(line_width(720), 2.0);
        assert_eq!(line_width(0), 2.0, "no viewport: the thinnest");
        assert_eq!(line_width(-5), 2.0);
        assert_eq!(line_width(100_000), 8.0);
    }

    #[test]
    fn a_polygon_mode_split_by_face_goes_back_face_by_face() {
        let gl = Recorder::with(&[]);
        unsafe { restore_polygon_mode(&gl, [GL_LINE as i32, GL_FILL as i32]) };
        assert_eq!(
            gl.calls(),
            ["polygon_mode 0x404 0x1b01", "polygon_mode 0x405 0x1b02"]
        );
    }

    #[test]
    fn colours_are_opaque_floats() {
        assert_eq!(rgba([255, 0, 51]), [1.0, 0.0, 0.2, 1.0]);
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
