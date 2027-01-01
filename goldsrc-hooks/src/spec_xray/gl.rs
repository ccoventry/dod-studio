//! The GL state around x-ray's silhouette pass (#1297, #1742): the model in
//! its team's colour, shaded by the engine's own lighting of it so its form
//! reads, a little see-through, with no outline of its own; no depth writes
//! and the depth test turned round; all put back afterwards. And fog for the
//! players drawn after the solid entities (#1603). From `opengl32.dll`'s own
//! exports (and `glBlendColor` from the driver), the engine's GL, on the
//! engine's thread.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the GL calls are 32-bit only")
)]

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

/// For `ds_debug_status`: which silhouette this session draws, by whether
/// the driver gave `glBlendColor`.
pub(super) fn blend_colour_status() -> &'static str {
    blend_colour_words(imp::blend_colour_found())
}

/// The status words for `found`: `None` before the first pass asked.
fn blend_colour_words(found: Option<bool>) -> &'static str {
    match found {
        None => "glBlendColor not asked yet",
        Some(true) => "see-through (glBlendColor found)",
        Some(false) => "opaque (no glBlendColor from the driver)",
    }
}

/// The hook-log line for the first `glBlendColor` lookup.
fn blend_colour_log_line(found: bool) -> &'static str {
    if found {
        "x-ray: glBlendColor found: silhouettes are see-through"
    } else {
        "x-ray: the driver gives no glBlendColor: silhouettes are opaque"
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

/// How many times a step takes the engine's light before fog. `GL_RGB_SCALE`
/// takes only 1, 2 or 4, so it is a choice, not a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LightGain {
    /// Texturing off: the fragment is the vertex colour as it is.
    Once,
    /// Texturing on, the combiner passing the vertex colour alone, doubled.
    Twice,
}

impl LightGain {
    /// `GL_RGB_SCALE` for this gain.
    fn scale(self) -> i32 {
        match self {
            Self::Once => 1,
            Self::Twice => 2,
        }
    }
}

/// What [`TEX_ENV_SAVED`] is set to for `gain`: the combiner passes the
/// vertex colour (the engine's light) alone, scaled, whatever skin is bound.
fn tex_env_for_gain(gain: LightGain) -> [i32; 6] {
    [
        GL_COMBINE,
        GL_REPLACE,
        GL_PRIMARY_COLOR,
        GL_REPLACE,
        GL_PRIMARY_COLOR,
        gain.scale(),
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
/// combiner takes it twice, clamped at full, before fog mixes it.
const LIGHT_GAIN: LightGain = LightGain::Twice;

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
///   inner half, which leaves a crisp outline in his team's colour that
///   reads even round a player standing in a dark spot (#1743). Where he is
///   hidden the lines fail the depth test, so none show inside his
///   see-through silhouette;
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
    /// How many times the engine's light is taken before fog ([`LIGHT_GAIN`]
    /// for the silhouette).
    light_gain: LightGain,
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
                light_gain: LightGain::Once,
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

/// The capability the pass switches and puts back: texture, off for the
/// outline, on for the silhouette with the combiner passing only the
/// engine's light, never the skin ([`tex_env_for_gain`]). Blending is set per
/// step and goes back with `GL_COLOR_BUFFER_BIT`.
const TEXTURE_SWITCH: u32 = GL_TEXTURE_2D;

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
        let texture_was_on = gl.is_enabled(TEXTURE_SWITCH);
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
        if texture_was_on {
            gl.enable(TEXTURE_SWITCH);
        } else {
            gl.disable(TEXTURE_SWITCH);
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

/// Sets the state one step draws with: texture off, or on with the combiner
/// passing only the engine's light when `paint` takes it twice; fog as
/// `paint` says, its blending or none, no depth writes, the outline's line
/// width, the step's depth test and polygon mode.
///
/// Safety: as [`draw_steps`].
unsafe fn apply(gl: &impl GlCalls, step: Step, paint: Paint, width: f32) {
    unsafe {
        if paint.light_gain != LightGain::Once {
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
            let blend_color = if matches!(found, 0..=3) || found == usize::MAX {
                None
            } else {
                // Safety: the driver's glBlendColor, stdcall.
                Some(unsafe { std::mem::transmute::<usize, BlendColorFn>(found) })
            };
            let line = super::blend_colour_log_line(blend_color.is_some());
            // Safety: once per process, on the engine's thread.
            unsafe { crate::debug::report(line) };
            blend_color
        })
    }

    /// Whether the driver gave `glBlendColor`, once a pass has asked.
    pub(super) fn blend_colour_found() -> Option<bool> {
        BLEND_COLOR.get().map(Option::is_some)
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

    pub(super) fn blend_colour_found() -> Option<bool> {
        None
    }
}

#[cfg(test)]
#[path = "gl_tests.rs"]
mod tests;
