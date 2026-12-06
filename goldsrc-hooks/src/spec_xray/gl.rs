//! The GL state around x-ray's silhouette pass (#1297, #1742): the model in
//! its team's colour, shaded by the engine's own lighting of it so its form
//! reads, a little see-through, with no outline of its own; no depth writes
//! and the depth test turned round; all put back afterwards. And fog for the
//! players drawn after the solid entities (#1603). From `opengl32.dll`'s own
//! exports (and `glBlendColor` from the driver), the engine's GL, on the
//! engine's thread.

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
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
const GL_CONSTANT_COLOR: u32 = 0x8001;
const GL_ONE_MINUS_CONSTANT_ALPHA: u32 = 0x8004;
const GL_TEXTURE_ENV: u32 = 0x2300;
const GL_TEXTURE_ENV_MODE: u32 = 0x2200;
const GL_COMBINE: i32 = 0x8570;
const GL_COMBINE_RGB: u32 = 0x8571;
const GL_COMBINE_ALPHA: u32 = 0x8572;
const GL_RGB_SCALE: u32 = 0x8573;
const GL_SOURCE0_RGB: u32 = 0x8580;
const GL_SOURCE0_ALPHA: u32 = 0x8588;
const GL_PRIMARY_COLOR: i32 = 0x8577;
const GL_REPLACE: i32 = 0x1e01;

/// The texture unit's settings the silhouette changes, put back after the
/// pass. Saved and set one by one, never with `GL_TEXTURE_BIT`: that would
/// also put back the texture binding, behind the engine's record of what it
/// last bound, so its next draw of that skin would skip the bind.
const TEX_ENV_SAVED: [u32; 6] = [
    GL_TEXTURE_ENV_MODE,
    GL_COMBINE_RGB,
    GL_SOURCE0_RGB,
    GL_COMBINE_ALPHA,
    GL_SOURCE0_ALPHA,
    GL_RGB_SCALE,
];

/// What [`TEX_ENV_SAVED`] is set to for a light gain of `gain`: the combiner
/// passes the vertex colour (the engine's light) alone, times `gain`,
/// whatever skin is bound.
fn tex_env_for_gain(gain: f32) -> [i32; 6] {
    [
        GL_COMBINE,
        GL_REPLACE,
        GL_PRIMARY_COLOR,
        GL_REPLACE,
        GL_PRIMARY_COLOR,
        gain as i32,
    ]
}

/// The in-view outline's line width per pixel of picture height: 3 px at
/// 1080 lines, of which the outer half shows past the player, whatever the
/// distance.
const LINE_PER_HEIGHT: f32 = 1.0 / 360.0;
/// The thinnest outline: below 2 px its outer half is gone.
const LINE_WIDTH_MIN: f32 = 2.0;
/// The widest outline: past 8 px (4K and up) it starts to swallow thin parts,
/// and some drivers cap wide lines near there anyway.
const LINE_WIDTH_MAX: f32 = 8.0;

/// How much of the engine's own lighting of the model shades the silhouette:
/// the colour runs from `1 - LIGHT_SHARE` of the team colour where the model
/// is unlit to all of it where it is fully lit. Enough for an arm, a pack or
/// a leg to read apart from the body by its shade, never so little light that
/// a player in a dark corner turns black (0.4 left the shading too faint to
/// tell an arm from the chest, 0.9 turned a player in shade brown, in game).
const LIGHT_SHARE: f32 = 0.65;
/// How opaque the silhouette is: the wall behind shows through a little.
/// Where two layers of the model overlap on screen the overlap is a little
/// more opaque; at 0.8 that showed as patchy facets on a near player.
const OPACITY: f32 = 0.85;
/// The engine's light on a model sits mostly between a third and a half of
/// full, so taken as it is the silhouette comes out dark; the texture unit's
/// combiner takes it twice (`GL_RGB_SCALE`, which only takes 1, 2 or 4),
/// clamped at full, before fog mixes it.
const LIGHT_GAIN: f32 = 2.0;

/// The look of the pass running now, for [`draw_steps`]: set by
/// [`silhouette_pass_on`] for its length. Engine thread only; atomics so it
/// can be a `static`.
struct Pass {
    active: AtomicBool,
    colour: AtomicU32,
    outline_in_view: AtomicBool,
    /// The depth test for "behind what is drawn" ([`behind`]).
    behind: AtomicU32,
    /// The frame's own depth test: "in front of what is drawn".
    in_front: AtomicU32,
    /// The in-view outline's line width ([`line_width`]), as `f32` bits.
    width: AtomicU32,
    /// Whether the driver gave `glBlendColor`: without it the silhouette is
    /// opaque ([`paint`]).
    see_through: AtomicBool,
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

    fn start(&self, look: Look, depth: Depth, width: f32, see_through: bool) {
        self.width.store(width.to_bits(), Ordering::Relaxed);
        let [r, g, b] = look.colour;
        self.colour
            .store(u32::from_le_bytes([r, g, b, 0]), Ordering::Relaxed);
        self.outline_in_view
            .store(look.outline_in_view, Ordering::Relaxed);
        self.behind.store(depth.behind, Ordering::Relaxed);
        self.in_front.store(depth.in_front, Ordering::Relaxed);
        self.see_through.store(see_through, Ordering::Relaxed);
        self.active.store(true, Ordering::Relaxed);
    }

    fn depth(&self) -> Depth {
        Depth {
            behind: self.behind.load(Ordering::Relaxed),
            in_front: self.in_front.load(Ordering::Relaxed),
        }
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
    in_front: AtomicU32::new(GL_LESS),
    width: AtomicU32::new(0),
    see_through: AtomicBool::new(false),
};

/// The two depth tests the steps use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Depth {
    /// Passes only behind what is drawn ([`behind`]).
    behind: u32,
    /// The frame's own test: passes only in front of what is drawn.
    in_front: u32,
}

impl Depth {
    fn for_frame(depth_func: u32) -> Self {
        Self {
            behind: behind(depth_func),
            in_front: depth_func,
        }
    }
}

/// What a step paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Lines in the flat team colour.
    Outline,
    /// The model, shaded by its own lighting, in the team colour.
    Silhouette,
}

/// One draw of the model in the pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    depth_func: u32,
    polygon_mode: u32,
    kind: Kind,
}

/// The draws of one model for `look`, in order. Nothing writes depth, so a
/// later step simply paints over an earlier one:
/// - with an outline for players in view, lines in the player's colour where
///   they are in view; the player himself, drawn after the pass, covers their
///   inner half, which leaves a crisp outline in his team's colour (#1743:
///   the old pushed-out shell left a faint, dark ring round a player standing
///   in a dark spot). Where he is hidden the lines fail the depth test, so
///   none show inside his see-through silhouette;
/// - the silhouette: the model where he is hidden, exactly his own shape,
///   nothing pushed out (#1742), with no outline of its own: its edge is the
///   model's own edge, as smooth as the frame's other edges.
fn steps(look: Look, depth: Depth) -> impl Iterator<Item = Step> {
    let outline = look.outline_in_view.then_some(Step {
        depth_func: depth.in_front,
        polygon_mode: GL_LINE,
        kind: Kind::Outline,
    });
    let silhouette = Step {
        depth_func: depth.behind,
        polygon_mode: GL_FILL,
        kind: Kind::Silhouette,
    };
    outline.into_iter().chain([silhouette])
}

/// The colour state a step draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Paint {
    fog_colour: [f32; 4],
    fog_start: f32,
    fog_end: f32,
    /// `glBlendColor` for blending `GL_CONSTANT_COLOR`,
    /// `GL_ONE_MINUS_CONSTANT_ALPHA`; `None` for no blending.
    blend: Option<[f32; 4]>,
    /// How many times the engine's light is taken before fog: 1 with
    /// texturing off, 2 or 4 through the texture unit's combiner
    /// ([`LIGHT_GAIN`]).
    light_gain: f32,
}

/// What `kind` paints in the team `colour`; `see_through` when the driver has
/// `glBlendColor`.
///
/// The fragment the engine draws, with the skin left out, is its own lighting
/// of the model, the vertex colour (for the silhouette taken [`LIGHT_GAIN`]
/// times by the texture unit's combiner). Fog mixes it with the fog colour by
/// a factor that is the same at every distance ([`fog_range`]):
/// - the outline: all fog colour, the flat team colour;
/// - the silhouette: `1 - LIGHT_SHARE` of white plus `LIGHT_SHARE` of the
///   light, a grey from dim to full; blending then multiplies it by the team
///   colour and lays it over the picture at [`OPACITY`]. So a part the engine
///   lights more (an arm turned to the light in front of a chest turned away)
///   is a lighter shade of the same colour, never another hue. Without
///   `glBlendColor` the fog colour is the team colour instead: opaque, and
///   the light lifts it towards white rather than darkening it.
fn paint(kind: Kind, colour: [u8; 3], see_through: bool) -> Paint {
    match kind {
        Kind::Outline => {
            let (fog_start, fog_end) = fog_range(0.0);
            Paint {
                fog_colour: rgba(colour),
                fog_start,
                fog_end,
                blend: None,
                light_gain: 1.0,
            }
        }
        Kind::Silhouette => {
            let (fog_start, fog_end) = fog_range(LIGHT_SHARE);
            if see_through {
                let [r, g, b, _] = rgba(colour);
                Paint {
                    fog_colour: [1.0; 4],
                    fog_start,
                    fog_end,
                    blend: Some([r * OPACITY, g * OPACITY, b * OPACITY, OPACITY]),
                    light_gain: LIGHT_GAIN,
                }
            } else {
                Paint {
                    fog_colour: rgba(colour),
                    fog_start,
                    fog_end,
                    blend: None,
                    light_gain: LIGHT_GAIN,
                }
            }
        }
    }
}

/// How far linear fog's ramp runs (`end - start`), in units of eye distance:
/// so far that over a map's whole depth (8192 units at most) the factor moves
/// by less than 1 %, a constant for all purposes.
const FOG_SPAN: f32 = 1.0e6;

/// Linear fog's `start` and `end` for a fog factor of `keep` at every
/// distance (`keep` of the fragment's own colour, the rest fog colour). For
/// 0 the fog ends before the eye (`start` -2, `end` -1), exactly 0 everywhere.
fn fog_range(keep: f32) -> (f32, f32) {
    if keep <= 0.0 {
        (-2.0, -1.0)
    } else {
        let end = keep * FOG_SPAN;
        (end - FOG_SPAN, end)
    }
}

/// The in-view outline's line width for a picture `height` pixels tall: 2 to
/// 8.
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
    unsafe fn blend_func(&self, src: u32, dst: u32);
    /// Whether [`GlCalls::blend_colour`] does anything: `glBlendColor` is not
    /// one of `opengl32.dll`'s exports, the driver hands it out.
    unsafe fn has_blend_colour(&self) -> bool;
    unsafe fn blend_colour(&self, value: [f32; 4]);
    /// `glGetTexEnviv(GL_TEXTURE_ENV, name)`.
    unsafe fn get_tex_env(&self, name: u32) -> i32;
    /// `glTexEnvi(GL_TEXTURE_ENV, name, value)`.
    unsafe fn tex_env(&self, name: u32, value: i32);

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

/// The capability the pass switches and puts back: texture, off so the
/// fragment is the engine's lighting alone, never the skin, or on with the
/// combiner passing only that light ([`tex_env_for_gain`]). Blending is set
/// per step and goes back with `GL_COLOR_BUFFER_BIT`.
const OFF_FOR_PASS: [u32; 1] = [GL_TEXTURE_2D];

/// The attribute groups saved round the pass: fog (on or off and its
/// settings) and the colour buffer's (blending on or off, its function and
/// constant colour).
const PASS_ATTRIBS: u32 = GL_FOG_BIT | GL_COLOR_BUFFER_BIT;

/// [`silhouette_pass`] on `gl`: saves the state the steps change, draws,
/// and puts all of it back. Fog and blending go back with [`PASS_ATTRIBS`],
/// as the engine or a map set them.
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
        let tex_env = TEX_ENV_SAVED.map(|name| gl.get_tex_env(name));
        gl.push_attrib(PASS_ATTRIBS);
        PASS.start(
            look,
            Depth::for_frame(func),
            line_width(viewport[3]),
            gl.has_blend_colour(),
        );
        draw();
        PASS.end();
        gl.line_width(width);
        restore_polygon_mode(gl, polygon);
        gl.depth_mask(mask);
        gl.depth_func(func);
        gl.pop_attrib();
        for (name, value) in TEX_ENV_SAVED.iter().zip(tex_env) {
            gl.tex_env(*name, value);
        }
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
    let pass = PassNow {
        look: PASS.look(),
        depth: PASS.depth(),
        width: PASS.width(),
        see_through: PASS.see_through.load(Ordering::Relaxed),
    };
    unsafe { draw_steps_on(gl, pass, draw) };
}

/// The running pass, as its steps read it.
#[derive(Clone, Copy, Debug)]
struct PassNow {
    look: Look,
    depth: Depth,
    width: f32,
    see_through: bool,
}

/// One model part's steps on `gl`: each step sets the whole of the pass's
/// state before its draw, not only what differs from the last step, because
/// between two parts of a model (body, helmet, head, gear) the renderer turns
/// texturing back on and the engine's shadow turns depth writes on.
///
/// Safety: as [`draw_steps`].
unsafe fn draw_steps_on(gl: &impl GlCalls, pass: PassNow, draw: impl Fn()) {
    for step in steps(pass.look, pass.depth) {
        let paint = paint(step.kind, pass.look.colour, pass.see_through);
        unsafe { apply(gl, step, paint, pass.width) };
        draw();
    }
}

/// Sets the state one step draws with: texture off, fog as `paint` says, its
/// blending or none, no depth writes, the outline's line width, the step's
/// depth test and polygon mode.
///
/// Safety: as [`draw_steps`].
unsafe fn apply(gl: &impl GlCalls, step: Step, paint: Paint, width: f32) {
    unsafe {
        if paint.light_gain > 1.0 {
            gl.enable(GL_TEXTURE_2D);
            for (name, value) in TEX_ENV_SAVED.iter().zip(tex_env_for_gain(paint.light_gain)) {
                gl.tex_env(*name, value);
            }
        } else {
            gl.disable(GL_TEXTURE_2D);
        }
        match paint.blend {
            Some(constant) => {
                gl.enable(GL_BLEND);
                gl.blend_func(GL_CONSTANT_COLOR, GL_ONE_MINUS_CONSTANT_ALPHA);
                gl.blend_colour(constant);
            }
            None => gl.disable(GL_BLEND),
        }
        gl.enable(GL_FOG);
        gl.fog_i(GL_FOG_MODE, GL_LINEAR);
        gl.fog_i(GL_FOG_COORD_SRC, GL_FRAGMENT_DEPTH);
        gl.fog_f(GL_FOG_START, paint.fog_start);
        gl.fog_f(GL_FOG_END, paint.fog_end);
        gl.fog_colour(paint.fog_colour);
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
    type BlendFuncFn = unsafe extern "system" fn(u32, u32);
    type BlendColorFn = unsafe extern "system" fn(f32, f32, f32, f32);
    type WglGetProcAddressFn = unsafe extern "system" fn(*const u8) -> usize;

    type GetTexEnvivFn = unsafe extern "system" fn(u32, u32, *mut i32);
    type TexEnviFn = unsafe extern "system" fn(u32, u32, i32);

    pub(super) struct Gl {
        get_tex_enviv: GetTexEnvivFn,
        tex_envi: TexEnviFn,
        blend_func: BlendFuncFn,
        wgl_get_proc_address: WglGetProcAddressFn,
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

        unsafe fn blend_func(&self, src: u32, dst: u32) {
            unsafe { (self.blend_func)(src, dst) }
        }

        unsafe fn get_tex_env(&self, name: u32) -> i32 {
            let mut value = 0i32;
            unsafe { (self.get_tex_enviv)(super::GL_TEXTURE_ENV, name, &mut value) };
            value
        }

        unsafe fn tex_env(&self, name: u32, value: i32) {
            unsafe { (self.tex_envi)(super::GL_TEXTURE_ENV, name, value) }
        }

        unsafe fn has_blend_colour(&self) -> bool {
            blend_color(self).is_some()
        }

        unsafe fn blend_colour(&self, [r, g, b, a]: [f32; 4]) {
            if let Some(blend_color) = blend_color(self) {
                unsafe { blend_color(r, g, b, a) }
            }
        }
    }

    static GL: OnceLock<Option<Gl>> = OnceLock::new();
    static BLEND_COLOR: OnceLock<Option<BlendColorFn>> = OnceLock::new();

    /// `glBlendColor` (GL 1.4), from the driver through `wglGetProcAddress`,
    /// asked for once, inside the first pass, where the engine's context is
    /// current (the driver answers only then).
    fn blend_color(gl: &Gl) -> Option<BlendColorFn> {
        *BLEND_COLOR.get_or_init(|| {
            // Safety: the export's own signature; the name is NUL-terminated.
            let found = unsafe { (gl.wgl_get_proc_address)(c"glBlendColor".as_ptr() as *const u8) };
            // Some drivers answer 1, 2, 3 or -1 for "no such function".
            if matches!(found, 0..=3) || found == usize::MAX {
                None
            } else {
                // Safety: the driver's glBlendColor, stdcall.
                Some(unsafe { std::mem::transmute::<usize, BlendColorFn>(found) })
            }
        })
    }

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
                get_tex_enviv: t::<usize, GetTexEnvivFn>(proc(c"glGetTexEnviv")?),
                tex_envi: t::<usize, TexEnviFn>(proc(c"glTexEnvi")?),
                blend_func: t::<usize, BlendFuncFn>(proc(c"glBlendFunc")?),
                wgl_get_proc_address: t::<usize, WglGetProcAddressFn>(proc(c"wglGetProcAddress")?),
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
        unsafe fn blend_func(&self, _src: u32, _dst: u32) {}
        unsafe fn has_blend_colour(&self) -> bool {
            false
        }
        unsafe fn blend_colour(&self, _value: [f32; 4]) {}
        unsafe fn get_tex_env(&self, _name: u32) -> i32 {
            0
        }
        unsafe fn tex_env(&self, _name: u32, _value: i32) {}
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
        blend_colour: bool,
        calls: RefCell<Vec<String>>,
    }

    impl Recorder {
        fn with(enabled: &[u32]) -> Self {
            Self {
                enabled: enabled.to_vec(),
                blend_colour: true,
                calls: RefCell::new(Vec::new()),
            }
        }

        fn without_blend_colour() -> Self {
            Self {
                blend_colour: false,
                ..Self::with(&[])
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
                GL_DEPTH_FUNC => out[0] = GL_LEQUAL as i32,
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
        unsafe fn blend_func(&self, src: u32, dst: u32) {
            self.note(format!("blend_func {src:#x} {dst:#x}"));
        }
        unsafe fn has_blend_colour(&self) -> bool {
            self.blend_colour
        }
        unsafe fn blend_colour(&self, value: [f32; 4]) {
            self.note(format!("blend_colour {value:?}"));
        }
        /// What a fresh texture unit says: `GL_MODULATE` for every combiner
        /// and the mode, `GL_TEXTURE` for the sources, scale 1.
        unsafe fn get_tex_env(&self, name: u32) -> i32 {
            match name {
                GL_SOURCE0_RGB | GL_SOURCE0_ALPHA => 0x1702,
                GL_RGB_SCALE => 1,
                _ => 0x2100,
            }
        }
        unsafe fn tex_env(&self, name: u32, value: i32) {
            self.note(format!("tex_env {name:#x} {value:#x}"));
        }
    }

    /// The fresh texture unit's settings going back, in [`TEX_ENV_SAVED`]'s
    /// order.
    const TEX_ENV_BACK: [&str; 6] = [
        "tex_env 0x2200 0x2100",
        "tex_env 0x8571 0x2100",
        "tex_env 0x8580 0x1702",
        "tex_env 0x8572 0x2100",
        "tex_env 0x8588 0x1702",
        "tex_env 0x8573 0x1",
    ];

    const GL_LEQUAL: u32 = 0x0203;

    const GREEN: Look = Look {
        colour: [60, 200, 60],
        outline_in_view: false,
    };

    /// The recorder's frame: `GL_LEQUAL`, so hidden means `GL_GREATER`.
    const FRAME: Depth = Depth {
        behind: GL_GREATER,
        in_front: GL_LEQUAL,
    };

    fn pass_now(look: Look, see_through: bool) -> PassNow {
        PassNow {
            look,
            depth: FRAME,
            width: 3.0,
            see_through,
        }
    }

    /// `PASS` is one static: tests that run a pass take turns, or one test's
    /// pass would be "running" in another's.
    fn pass_turn() -> std::sync::MutexGuard<'static, ()> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The calls [`apply`] makes for `step` painted as `paint`, 3 px lines.
    fn applied(step: Step, paint: Paint) -> Vec<String> {
        let mut calls = Vec::new();
        if paint.light_gain > 1.0 {
            calls.push("enable 0xde1".to_string());
            for (name, value) in TEX_ENV_SAVED.iter().zip(tex_env_for_gain(paint.light_gain)) {
                calls.push(format!("tex_env {name:#x} {value:#x}"));
            }
        } else {
            calls.push("disable 0xde1".to_string());
        }
        match paint.blend {
            Some(constant) => calls.extend([
                "enable 0xbe2".to_string(),
                "blend_func 0x8001 0x8004".to_string(),
                format!("blend_colour {constant:?}"),
            ]),
            None => calls.push("disable 0xbe2".to_string()),
        }
        calls.extend([
            "enable 0xb60".to_string(),
            "fog_i 0xb65 0x2601".to_string(),
            "fog_i 0x8450 0x8452".to_string(),
            format!("fog_f 0xb63 {}", paint.fog_start),
            format!("fog_f 0xb64 {}", paint.fog_end),
            format!("fog_colour {:?}", paint.fog_colour),
            "depth_mask 0".to_string(),
            "line_width 3".to_string(),
            format!("depth_func {:#x}", step.depth_func),
            format!("polygon_mode 0x408 {:#x}", step.polygon_mode),
        ]);
        calls
    }

    /// Linear fog's factor at eye distance `d` for `(start, end)`, clamped as
    /// GL does: the share of the fragment's own colour that is kept.
    fn fog_factor((start, end): (f32, f32), d: f32) -> f32 {
        ((end - d) / (end - start)).clamp(0.0, 1.0)
    }

    #[test]
    fn the_pass_puts_back_everything_its_steps_change() {
        let _turn = pass_turn();
        let gl = Recorder::with(&[GL_TEXTURE_2D]);
        unsafe { silhouette_pass_on(&gl, GREEN, || gl.note("draw".to_string())) };
        let mut want = vec![
            "push_attrib 0x4080",
            "draw",
            "line_width 1",
            "polygon_mode 0x408 0x1b02",
            "depth_mask 1",
            "depth_func 0x203",
            "pop_attrib",
        ];
        want.extend(TEX_ENV_BACK);
        want.push("enable 0xde1");
        assert_eq!(gl.calls(), want);
        assert_eq!(
            PASS.width(),
            3.0,
            "the outline width for a 1080-line picture"
        );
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
    fn the_pass_saves_blending_with_fog() {
        assert_eq!(PASS_ATTRIBS & GL_FOG_BIT, GL_FOG_BIT);
        assert_eq!(
            PASS_ATTRIBS & GL_COLOR_BUFFER_BIT,
            GL_COLOR_BUFFER_BIT,
            "blend switch, function and constant colour go back with it"
        );
    }

    #[test]
    fn the_pass_hands_its_steps_the_turned_round_depth_test() {
        let _turn = pass_turn();
        let gl = Recorder::with(&[]);
        unsafe {
            silhouette_pass_on(&gl, GREEN, || {
                assert!(in_pass());
                draw_steps_in_pass(&gl, || gl.note("draw".to_string()));
            })
        };
        let calls = gl.calls();
        let draws = calls.iter().filter(|c| *c == "draw").count();
        assert_eq!(draws, 1, "the silhouette alone: {calls:?}");
        let tests: Vec<_> = calls
            .iter()
            .take_while(|c| *c != "line_width 1")
            .filter(|c| c.starts_with("depth_func"))
            .collect();
        assert_eq!(tests, ["depth_func 0x204"]);
        let tints: Vec<_> = calls
            .iter()
            .filter(|c| c.starts_with("blend_colour"))
            .cloned()
            .collect();
        assert_eq!(
            tints,
            [format!(
                "blend_colour {:?}",
                paint(Kind::Silhouette, GREEN.colour, true).blend.unwrap()
            )],
            "the pass's own colour"
        );
    }

    #[test]
    fn without_blend_colour_the_pass_draws_opaque() {
        let _turn = pass_turn();
        let gl = Recorder::without_blend_colour();
        unsafe {
            silhouette_pass_on(&gl, GREEN, || {
                draw_steps_in_pass(&gl, || gl.note("draw".to_string()));
            })
        };
        let calls = gl.calls();
        assert!(!calls.iter().any(|c| c.starts_with("blend_")), "{calls:?}");
        assert!(calls.contains(&"disable 0xbe2".to_string()), "{calls:?}");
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
    fn each_model_draw_is_one_shaded_silhouette_with_the_whole_state_and_no_lines() {
        let gl = Recorder::with(&[]);
        unsafe { draw_steps_on(&gl, pass_now(GREEN, true), || gl.note("draw".to_string())) };
        let step = Step {
            depth_func: GL_GREATER,
            polygon_mode: GL_FILL,
            kind: Kind::Silhouette,
        };
        let mut want = applied(step, paint(Kind::Silhouette, GREEN.colour, true));
        want.push("draw".to_string());
        assert_eq!(gl.calls(), want);
        assert!(
            steps(GREEN, FRAME).all(|s| s.polygon_mode == GL_FILL),
            "no border and no lines inside the body (#1742)"
        );
    }

    #[test]
    fn outlines_for_players_in_view_come_first_in_the_team_colour_where_he_is_in_view() {
        let look = Look {
            outline_in_view: true,
            ..GREEN
        };
        let all: Vec<Step> = steps(look, FRAME).collect();
        assert_eq!(all.len(), 2);
        assert_eq!(
            all[0],
            Step {
                depth_func: GL_LEQUAL,
                polygon_mode: GL_LINE,
                kind: Kind::Outline,
            },
            "the frame's own test: never drawn where he is hidden, so no lines \
             show through his see-through silhouette"
        );
        assert_eq!(all[1..], steps(GREEN, FRAME).collect::<Vec<_>>()[..]);
        let outline = paint(Kind::Outline, look.colour, true);
        assert_eq!(outline.blend, None, "opaque");
        assert_eq!(
            outline.fog_colour,
            rgba(look.colour),
            "the player's own colour, never a dark ring (#1743)"
        );
        assert_eq!(fog_factor((outline.fog_start, outline.fog_end), 500.0), 0.0);
    }

    #[test]
    fn the_silhouette_is_the_team_colour_shaded_by_the_models_own_light_and_see_through() {
        let p = paint(Kind::Silhouette, [200, 50, 100], true);
        assert_eq!(
            p.fog_colour, [1.0; 4],
            "a grey from the light, tinted by the blend"
        );
        let [r, g, b, a] = p.blend.unwrap();
        assert_eq!(a, OPACITY);
        assert!((0.7..1.0).contains(&a), "a little see-through, not a ghost");
        let team = rgba([200, 50, 100]);
        for (tint, team) in [r, g, b].iter().zip(team) {
            assert!((tint - team * OPACITY).abs() < 1e-6);
        }
        // What lands for a fragment the engine lit at `light`, before the
        // picture underneath: tint * (fog mix of light and white).
        let keep = fog_factor((p.fog_start, p.fog_end), 300.0);
        let shade = |light: f32| keep * light + (1.0 - keep);
        assert!(
            (shade(1.0) - 1.0).abs() < 1e-3,
            "fully lit: the team colour"
        );
        assert!(
            (shade(0.0) - (1.0 - LIGHT_SHARE)).abs() < 1e-2,
            "unlit: still well short of black"
        );
        assert!(
            shade(0.8) > shade(0.3),
            "a part lit more is a lighter shade"
        );
    }

    #[test]
    fn the_silhouette_takes_the_engines_light_twice_and_never_the_skin() {
        let p = paint(Kind::Silhouette, GREEN.colour, true);
        assert_eq!(p.light_gain, 2.0, "GL_RGB_SCALE takes only 1, 2 or 4");
        assert_eq!(
            tex_env_for_gain(p.light_gain),
            [
                GL_COMBINE,
                GL_REPLACE,
                GL_PRIMARY_COLOR,
                GL_REPLACE,
                GL_PRIMARY_COLOR,
                2
            ],
            "the vertex colour alone, whatever skin the engine binds"
        );
        assert_eq!(
            paint(Kind::Outline, GREEN.colour, true).light_gain,
            1.0,
            "the outline: texture off, all fog"
        );
        let calls = {
            let gl = Recorder::with(&[]);
            let step = Step {
                depth_func: GL_GREATER,
                polygon_mode: GL_FILL,
                kind: Kind::Silhouette,
            };
            unsafe { apply(&gl, step, p, 3.0) };
            gl.calls()
        };
        assert_eq!(calls[0], "enable 0xde1", "{calls:?}");
        assert!(
            calls.contains(&"tex_env 0x8573 0x2".to_string()),
            "{calls:?}"
        );
    }

    #[test]
    fn the_texture_unit_goes_back_as_it_was_after_a_pass_that_drew() {
        let _turn = pass_turn();
        let gl = Recorder::with(&[GL_TEXTURE_2D]);
        unsafe {
            silhouette_pass_on(&gl, GREEN, || {
                draw_steps_in_pass(&gl, || gl.note("draw".to_string()));
            })
        };
        let calls = gl.calls();
        let after: Vec<_> = calls
            .iter()
            .skip_while(|c| *c != "pop_attrib")
            .skip(1)
            .map(String::as_str)
            .collect();
        let mut want: Vec<&str> = TEX_ENV_BACK.to_vec();
        want.push("enable 0xde1");
        assert_eq!(after, want);
    }

    #[test]
    fn without_blend_colour_the_silhouette_is_opaque_in_the_team_colour() {
        let p = paint(Kind::Silhouette, [60, 200, 60], false);
        assert_eq!(p.blend, None);
        assert_eq!(p.fog_colour, rgba([60, 200, 60]));
        assert!(
            fog_factor((p.fog_start, p.fog_end), 300.0) > 0.0,
            "still shaded"
        );
    }

    #[test]
    fn the_fog_factor_is_the_same_at_every_distance() {
        for keep in [0.0, LIGHT_SHARE] {
            let range = fog_range(keep);
            for d in [0.0f32, 1.0, 100.0, 8192.0] {
                let factor = fog_factor(range, d);
                assert!(
                    (factor - keep).abs() < 0.01,
                    "keep {keep}, distance {d}: {factor}"
                );
            }
        }
        assert_eq!(fog_range(0.0), (-2.0, -1.0), "total: exactly 0 everywhere");
    }

    #[test]
    fn steps_use_the_reversed_test_when_the_depth_range_is_reversed() {
        assert_eq!(behind(GL_LESS), GL_GREATER);
        assert_eq!(behind(GL_LEQUAL), GL_GREATER);
        assert_eq!(behind(GL_GEQUAL), GL_LESS);
        let reversed = Depth::for_frame(GL_GEQUAL);
        assert_eq!(
            reversed,
            Depth {
                behind: GL_LESS,
                in_front: GL_GEQUAL
            }
        );
        let look = Look {
            outline_in_view: true,
            ..GREEN
        };
        let tests: Vec<u32> = steps(look, reversed).map(|s| s.depth_func).collect();
        assert_eq!(tests, [GL_GEQUAL, GL_LESS]);
    }

    #[test]
    fn the_outline_keeps_about_the_same_width_on_screen_at_any_resolution() {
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
