//! The GL state around x-ray's silhouette pass (#1297, #1742): the model in
//! its team's colour, shaded by the engine's own lighting of it so its form
//! reads, a little see-through, with no outline of its own; no depth writes
//! and the depth test turned round; all put back afterwards. And fog for the
//! players drawn after the solid entities (#1603). From `opengl32.dll`'s own
//! exports (and `glActiveTexture` from the driver), the engine's GL, on the
//! engine's thread.
//!
//! The colour comes from texture units 0 and 1, never from fog or a blend
//! colour, which come after every texture unit: HLAE's alpha matte turns an
//! entity white with a texture on unit 2, and only what is before it turns
//! white too (#1759).

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the GL calls are 32-bit only")
)]

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// What the pass draws: the player's colour, whether players in plain view
/// get an outline too (`ds_spec_xray_show 2`), and whether the silhouette is
/// solid instead of a little see-through (`hlae_matte.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) colour: [u8; 3],
    pub(super) outline_in_view: bool,
    pub(super) solid: bool,
}

/// Runs `draw` (the renderer's `StudioDrawPlayer`) with the pass's common
/// state, then puts it back. Each `StudioDrawPoints` call inside it goes
/// through [`draw_steps`], which draws the look's steps. `false` when GL or
/// its second texture unit is not available (nothing drawn).
///
/// Safety: on the engine's thread, with its GL context current.
pub(super) unsafe fn silhouette_pass(look: Look, draw: impl FnOnce()) -> bool {
    match imp::get() {
        Some(gl) => unsafe { silhouette_pass_on(gl, look, draw) },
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

/// For `ds_debug_status`: whether this session can draw silhouettes.
pub(super) fn driver_status() -> &'static str {
    driver_words(imp::active_texture_found())
}

/// The status words for `found`: `None` before the first pass asked.
fn driver_words(found: Option<bool>) -> &'static str {
    match found {
        None => "GL not asked yet",
        Some(true) => "coloured by texture unit (glActiveTexture found)",
        Some(false) => "none can be drawn (no glActiveTexture from the driver)",
    }
}

/// The hook-log line for the first `glActiveTexture` lookup.
fn driver_log_line(found: bool) -> &'static str {
    if found {
        "x-ray: glActiveTexture found: silhouettes can be drawn"
    } else {
        "x-ray: the driver gives no glActiveTexture: no silhouettes this session"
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
const GL_TEXTURE_BIT: u32 = 0x0004_0000;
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
const GL_ONE: u32 = 1;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const GL_ACTIVE_TEXTURE: u32 = 0x84e0;
const GL_TEXTURE0: u32 = 0x84c0;
const GL_TEXTURE1: u32 = 0x84c1;
const GL_TEXTURE_BINDING_2D: u32 = 0x8069;
const GL_TEXTURE_ENV: u32 = 0x2300;
const GL_TEXTURE_ENV_COLOR: u32 = 0x2201;
const GL_TEXTURE_ENV_MODE: u32 = 0x2200;
const GL_COMBINE: i32 = 0x8570;
const GL_COMBINE_RGB: u32 = 0x8571;
const GL_COMBINE_ALPHA: u32 = 0x8572;
const GL_RGB_SCALE: u32 = 0x8573;
const GL_ALPHA_SCALE: u32 = 0x0d1c;
const GL_SOURCE0_RGB: u32 = 0x8580;
const GL_SOURCE1_RGB: u32 = 0x8581;
const GL_SOURCE2_RGB: u32 = 0x8582;
const GL_SOURCE0_ALPHA: u32 = 0x8588;
const GL_OPERAND0_RGB: u32 = 0x8590;
const GL_OPERAND1_RGB: u32 = 0x8591;
const GL_OPERAND2_RGB: u32 = 0x8592;
const GL_OPERAND0_ALPHA: u32 = 0x8598;
const GL_INTERPOLATE: i32 = 0x8575;
const GL_CONSTANT: i32 = 0x8576;
const GL_PRIMARY_COLOR: i32 = 0x8577;
const GL_PREVIOUS: i32 = 0x8578;
const GL_SRC_COLOR: i32 = 0x0300;
const GL_SRC_ALPHA: i32 = 0x0302;
const GL_REPLACE: i32 = 0x1e01;
const GL_MODULATE: i32 = 0x2100;

/// The unit that works out the shade: the engine's own, with the skin bound.
const SHADE_UNIT: u32 = GL_TEXTURE0;
/// The unit that puts the colour and the opacity on the shade. Not a later
/// one: HLAE's alpha matte puts its white on unit 2.
const TINT_UNIT: u32 = GL_TEXTURE1;

/// The shade unit's combiner: the unit's constant colour where the engine's
/// light (the vertex colour) is full, its constant alpha where there is none,
/// in between by the light, all taken twice and clamped at full
/// ([`shade_constant`]). The skin is never read. No alpha setting: the tint
/// unit replaces the alpha.
const SHADE_ENV: [(u32, i32); 9] = [
    (GL_TEXTURE_ENV_MODE, GL_COMBINE),
    (GL_COMBINE_RGB, GL_INTERPOLATE),
    (GL_SOURCE0_RGB, GL_CONSTANT),
    (GL_OPERAND0_RGB, GL_SRC_COLOR),
    (GL_SOURCE1_RGB, GL_CONSTANT),
    (GL_OPERAND1_RGB, GL_SRC_ALPHA),
    (GL_SOURCE2_RGB, GL_PRIMARY_COLOR),
    (GL_OPERAND2_RGB, GL_SRC_COLOR),
    (GL_RGB_SCALE, LIGHT_GAIN),
];

/// The tint unit's combiner: the shade times the unit's constant colour, and
/// the constant's alpha as the fragment's.
const TINT_ENV: [(u32, i32); 11] = [
    (GL_TEXTURE_ENV_MODE, GL_COMBINE),
    (GL_COMBINE_RGB, GL_MODULATE),
    (GL_SOURCE0_RGB, GL_PREVIOUS),
    (GL_OPERAND0_RGB, GL_SRC_COLOR),
    (GL_SOURCE1_RGB, GL_CONSTANT),
    (GL_OPERAND1_RGB, GL_SRC_COLOR),
    (GL_RGB_SCALE, 1),
    (GL_COMBINE_ALPHA, GL_REPLACE),
    (GL_SOURCE0_ALPHA, GL_CONSTANT),
    (GL_OPERAND0_ALPHA, GL_SRC_ALPHA),
    (GL_ALPHA_SCALE, 1),
];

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
/// full, so taken as it is the silhouette comes out dark; the shade unit
/// takes it twice, clamped at full. `GL_RGB_SCALE` takes only 1, 2 or 4.
const LIGHT_GAIN: i32 = 2;

/// The look of the pass running now, for [`draw_steps`]: set by
/// [`silhouette_pass_on`] for its length. Engine thread only; atomics so it
/// can be a `static`.
struct Pass {
    active: AtomicBool,
    colour: AtomicU32,
    outline_in_view: AtomicBool,
    solid: AtomicBool,
    /// The depth test for "behind what is drawn" ([`behind`]).
    behind: AtomicU32,
    /// The frame's own depth test: "in front of what is drawn".
    in_front: AtomicU32,
    /// The in-view outline's line width ([`line_width`]), as `f32` bits.
    width: AtomicU32,
}

impl Pass {
    fn look(&self) -> Look {
        let [r, g, b, _] = self.colour.load(Ordering::Relaxed).to_le_bytes();
        Look {
            colour: [r, g, b],
            outline_in_view: self.outline_in_view.load(Ordering::Relaxed),
            solid: self.solid.load(Ordering::Relaxed),
        }
    }

    fn width(&self) -> f32 {
        f32::from_bits(self.width.load(Ordering::Relaxed))
    }

    fn start(&self, look: Look, depth: Depth, width: f32) {
        self.width.store(width.to_bits(), Ordering::Relaxed);
        let [r, g, b] = look.colour;
        self.colour
            .store(u32::from_le_bytes([r, g, b, 0]), Ordering::Relaxed);
        self.outline_in_view
            .store(look.outline_in_view, Ordering::Relaxed);
        self.solid.store(look.solid, Ordering::Relaxed);
        self.behind.store(depth.behind, Ordering::Relaxed);
        self.in_front.store(depth.in_front, Ordering::Relaxed);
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
    solid: AtomicBool::new(false),
    behind: AtomicU32::new(GL_GREATER),
    in_front: AtomicU32::new(GL_LESS),
    width: AtomicU32::new(0),
};

/// The texture bound on the tint unit, or 0 before the first pass: a unit
/// with none is skipped by GL. Its content is never read ([`TINT_ENV`]).
static STAND_IN: AtomicU32 = AtomicU32::new(0);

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
    /// The shade unit's constant colour ([`shade_constant`]).
    shade: [f32; 4],
    /// The tint unit's constant: the colour times the opacity, and the
    /// opacity.
    tint: [f32; 4],
    /// Laid over the picture at the tint's opacity, or painted over it.
    blend: bool,
}

/// What `kind` paints for `look`.
///
/// The fragment the engine draws, with the skin left out, is its own lighting
/// of the model, the vertex colour. The shade unit makes a grey of it, and the
/// tint unit multiplies that by the team colour and the opacity:
/// - the outline: no light in the shade, so the flat team colour;
/// - the silhouette: `1 - LIGHT_SHARE` of white plus `LIGHT_SHARE` of the
///   light taken [`LIGHT_GAIN`] times, a grey from dim to full, in the team
///   colour, laid over the picture at [`OPACITY`]. So a part the engine
///   lights more (an arm turned to the light in front of a chest turned away)
///   is a lighter shade of the same colour, never another hue.
///
/// The colour already holds the opacity, so blending adds it whole and only
/// dims the picture under it (`GL_ONE`, `GL_ONE_MINUS_SRC_ALPHA`). HLAE's
/// alpha matte swaps the colour for white and leaves the alpha: added whole,
/// that white is full white, not 85 % of it.
fn paint(kind: Kind, look: Look) -> Paint {
    let (light_share, opacity) = match kind {
        Kind::Outline => (0.0, 1.0),
        Kind::Silhouette if look.solid => (LIGHT_SHARE, 1.0),
        Kind::Silhouette => (LIGHT_SHARE, OPACITY),
    };
    let [r, g, b] = look.colour.map(|c| c as f32 / 255.0 * opacity);
    Paint {
        shade: shade_constant(light_share),
        tint: [r, g, b, opacity],
        blend: opacity < 1.0,
    }
}

/// The shade unit's constant for a shade with `share` of the light in it: in
/// its colour the shade at full light before the clamp, in its alpha the
/// shade with no light, `1 - share`, both divided by [`LIGHT_GAIN`], which
/// the unit multiplies back.
fn shade_constant(share: f32) -> [f32; 4] {
    let gain = LIGHT_GAIN as f32;
    let unlit = (1.0 - share) / gain;
    let lit = unlit + share;
    [lit, lit, lit, unlit]
}

/// The in-view outline's line width for a picture `height` pixels tall: 2 to
/// 8.
fn line_width(height: i32) -> f32 {
    (height.max(0) as f32 * LINE_PER_HEIGHT)
        .round()
        .clamp(LINE_WIDTH_MIN, LINE_WIDTH_MAX)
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
    unsafe fn polygon_mode(&self, face: u32, mode: u32);
    unsafe fn line_width(&self, width: f32);
    unsafe fn blend_func(&self, src: u32, dst: u32);
    /// Whether [`GlCalls::active_texture`] does anything: `glActiveTexture` is
    /// not one of `opengl32.dll`'s exports, the driver hands it out.
    unsafe fn has_active_texture(&self) -> bool;
    /// The unit the texture calls below are for.
    unsafe fn active_texture(&self, unit: u32);
    unsafe fn is_texture(&self, id: u32) -> bool;
    /// Binds `GL_TEXTURE_2D` on the active unit.
    unsafe fn bind_texture(&self, id: u32);
    /// A new one-texel texture, its content left undefined, bound on the
    /// active unit. One texel is complete under every filter, so it needs no
    /// mipmaps and no filter set.
    unsafe fn make_texture(&self) -> u32;
    /// `glTexEnvi(GL_TEXTURE_ENV, name, value)`.
    unsafe fn tex_env(&self, name: u32, value: i32);
    /// `glTexEnvfv(GL_TEXTURE_ENV, GL_TEXTURE_ENV_COLOR, value)`.
    unsafe fn tex_env_colour(&self, value: [f32; 4]);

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

/// The attribute groups saved round the pass: fog (on or off) and the colour
/// buffer's (blending on or off and its function). The texture units go back
/// after each part ([`with_units_saved`]).
const PASS_ATTRIBS: u32 = GL_FOG_BIT | GL_COLOR_BUFFER_BIT;

/// [`silhouette_pass`] on `gl`: saves the state the steps change, draws,
/// and puts all of it back. Fog and blending go back with [`PASS_ATTRIBS`],
/// as the engine or a map set them.
///
/// Safety: as [`silhouette_pass`].
unsafe fn silhouette_pass_on(gl: &impl GlCalls, look: Look, draw: impl FnOnce()) -> bool {
    unsafe {
        if !gl.has_active_texture() {
            return false;
        }
        let func = gl.get_integer(GL_DEPTH_FUNC) as u32;
        let mask = gl.get_boolean(GL_DEPTH_WRITEMASK);
        let mut polygon = [GL_FILL as i32; 2];
        gl.get_integers(GL_POLYGON_MODE, &mut polygon);
        let width = gl.get_float(GL_LINE_WIDTH);
        let mut viewport = [0i32; 4];
        gl.get_integers(GL_VIEWPORT, &mut viewport);
        gl.push_attrib(PASS_ATTRIBS);
        PASS.start(look, Depth::for_frame(func), line_width(viewport[3]));
        draw();
        PASS.end();
        gl.line_width(width);
        restore_polygon_mode(gl, polygon);
        gl.depth_mask(mask);
        gl.depth_func(func);
        gl.pop_attrib();
    }
    true
}

/// Runs `draw`, one part's steps, with the stand-in texture on the tint unit,
/// and puts every texture unit back after it. `draw` gets the unit the engine
/// has active, the one it binds skins on.
///
/// Round each part and not the whole pass: between them the renderer runs,
/// and a unit it switches itself (multitexture off after the world) must stay
/// as it left it. The unit active at the end and the skin bound on it stay
/// too: the engine keeps a record of both and skips a bind it thinks is made,
/// so putting back the skin from before the part would leave its next draw
/// with the wrong one.
///
/// Safety: as [`silhouette_pass`].
unsafe fn with_units_saved(gl: &impl GlCalls, draw: impl FnOnce(u32)) {
    unsafe {
        let engine_unit = gl.get_integer(GL_ACTIVE_TEXTURE) as u32;
        gl.push_attrib(GL_TEXTURE_BIT);
        gl.active_texture(TINT_UNIT);
        bind_stand_in(gl);
        gl.active_texture(engine_unit);
        draw(engine_unit);
        let unit = gl.get_integer(GL_ACTIVE_TEXTURE) as u32;
        let skin = gl.get_integer(GL_TEXTURE_BINDING_2D) as u32;
        gl.pop_attrib();
        gl.active_texture(unit);
        gl.bind_texture(skin);
    }
}

/// Binds [`STAND_IN`] on the active unit, making it first when there is none
/// or its GL context is gone (a video mode change).
///
/// Safety: as [`silhouette_pass`].
unsafe fn bind_stand_in(gl: &impl GlCalls) {
    let known = STAND_IN.load(Ordering::Relaxed);
    unsafe {
        if known != 0 && gl.is_texture(known) {
            gl.bind_texture(known);
        } else {
            STAND_IN.store(gl.make_texture(), Ordering::Relaxed);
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
        with_units_saved(gl, |engine_unit| {
            let pass = PassNow {
                look: PASS.look(),
                depth: PASS.depth(),
                width: PASS.width(),
                engine_unit,
            };
            draw_steps_on(gl, pass, draw)
        })
    };
}

/// The running pass, as its steps read it.
#[derive(Clone, Copy, Debug)]
struct PassNow {
    look: Look,
    depth: Depth,
    width: f32,
    engine_unit: u32,
}

/// One model part's steps on `gl`: each step sets the whole of the pass's
/// state before its draw, not only what differs from the last step, because
/// between two parts of a model (body, helmet, head, gear) the renderer turns
/// texturing back on and the engine's shadow turns depth writes on.
///
/// Safety: as [`draw_steps`].
unsafe fn draw_steps_on(gl: &impl GlCalls, pass: PassNow, draw: impl Fn()) {
    for step in steps(pass.look, pass.depth) {
        unsafe { apply(gl, step, paint(step.kind, pass.look), pass) };
        draw();
    }
}

/// Sets the state one step draws with: the two texture units as `paint` says
/// and the engine's own active again, its blending or none, no fog, no depth
/// writes, the outline's line width, the step's depth test and polygon mode.
///
/// Safety: as [`draw_steps`].
unsafe fn apply(gl: &impl GlCalls, step: Step, paint: Paint, pass: PassNow) {
    unsafe {
        set_unit(gl, SHADE_UNIT, &SHADE_ENV, paint.shade);
        set_unit(gl, TINT_UNIT, &TINT_ENV, paint.tint);
        gl.active_texture(pass.engine_unit);
        if paint.blend {
            gl.enable(GL_BLEND);
            gl.blend_func(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        } else {
            gl.disable(GL_BLEND);
        }
        gl.disable(GL_FOG);
        gl.depth_mask(0);
        gl.line_width(pass.width);
        gl.depth_func(step.depth_func);
        gl.polygon_mode(GL_FRONT_AND_BACK, step.polygon_mode);
    }
}

/// Turns texture `unit` on with the combiner settings `env` and `constant`,
/// and leaves it active.
///
/// Safety: as [`draw_steps`].
unsafe fn set_unit(gl: &impl GlCalls, unit: u32, env: &[(u32, i32)], constant: [f32; 4]) {
    unsafe {
        gl.active_texture(unit);
        gl.enable(GL_TEXTURE_2D);
        for &(name, value) in env {
            gl.tex_env(name, value);
        }
        gl.tex_env_colour(constant);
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
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    const GL_RGBA: u32 = 0x1908;
    const GL_UNSIGNED_BYTE: u32 = 0x1401;

    type GetIntegervFn = unsafe extern "system" fn(u32, *mut i32);
    type GetFloatvFn = unsafe extern "system" fn(u32, *mut f32);
    type GetBooleanvFn = unsafe extern "system" fn(u32, *mut u8);
    type EnumFn = unsafe extern "system" fn(u32);
    type MaskFn = unsafe extern "system" fn(u8);
    type IsEnabledFn = unsafe extern "system" fn(u32) -> u8;
    type VoidFn = unsafe extern "system" fn();
    type PolygonModeFn = unsafe extern "system" fn(u32, u32);
    type FloatFn = unsafe extern "system" fn(f32);
    type BlendFuncFn = unsafe extern "system" fn(u32, u32);
    type WglGetProcAddressFn = unsafe extern "system" fn(*const u8) -> usize;

    type TexEnviFn = unsafe extern "system" fn(u32, u32, i32);
    type TexEnvfvFn = unsafe extern "system" fn(u32, u32, *const f32);
    type BindTextureFn = unsafe extern "system" fn(u32, u32);
    type GenTexturesFn = unsafe extern "system" fn(i32, *mut u32);
    type TexImage2dFn =
        unsafe extern "system" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);

    pub(super) struct Gl {
        tex_envi: TexEnviFn,
        tex_envfv: TexEnvfvFn,
        bind_texture: BindTextureFn,
        gen_textures: GenTexturesFn,
        tex_image_2d: TexImage2dFn,
        is_texture: IsEnabledFn,
        wgl_get_proc_address: WglGetProcAddressFn,
        blend_func: BlendFuncFn,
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

        unsafe fn polygon_mode(&self, face: u32, mode: u32) {
            unsafe { (self.polygon_mode)(face, mode) }
        }

        unsafe fn line_width(&self, width: f32) {
            unsafe { (self.line_width)(width) }
        }

        unsafe fn blend_func(&self, src: u32, dst: u32) {
            unsafe { (self.blend_func)(src, dst) }
        }

        unsafe fn has_active_texture(&self) -> bool {
            active_texture(self).is_some()
        }

        unsafe fn active_texture(&self, unit: u32) {
            if let Some(active_texture) = active_texture(self) {
                unsafe { active_texture(unit) }
            }
        }

        unsafe fn is_texture(&self, id: u32) -> bool {
            unsafe { (self.is_texture)(id) != 0 }
        }

        unsafe fn bind_texture(&self, id: u32) {
            unsafe { (self.bind_texture)(super::GL_TEXTURE_2D, id) }
        }

        unsafe fn make_texture(&self) -> u32 {
            let mut id = 0u32;
            unsafe {
                (self.gen_textures)(1, &mut id);
                self.bind_texture(id);
                (self.tex_image_2d)(
                    super::GL_TEXTURE_2D,
                    0,
                    GL_RGBA as i32,
                    1,
                    1,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    std::ptr::null(),
                );
            }
            id
        }

        unsafe fn tex_env(&self, name: u32, value: i32) {
            unsafe { (self.tex_envi)(super::GL_TEXTURE_ENV, name, value) }
        }

        unsafe fn tex_env_colour(&self, value: [f32; 4]) {
            unsafe {
                (self.tex_envfv)(
                    super::GL_TEXTURE_ENV,
                    super::GL_TEXTURE_ENV_COLOR,
                    value.as_ptr(),
                )
            }
        }
    }

    static GL: OnceLock<Option<Gl>> = OnceLock::new();
    static ACTIVE_TEXTURE: OnceLock<Option<EnumFn>> = OnceLock::new();

    /// `glActiveTexture` (GL 1.3), from the driver through `wglGetProcAddress`,
    /// asked for once, by the first pass, where the engine's context is
    /// current (the driver answers only then).
    fn active_texture(gl: &Gl) -> Option<EnumFn> {
        *ACTIVE_TEXTURE.get_or_init(|| {
            // Safety: the export's own signature; the name is NUL-terminated.
            let found =
                unsafe { (gl.wgl_get_proc_address)(c"glActiveTexture".as_ptr() as *const u8) };
            // Some drivers answer 1, 2, 3 or -1 for "no such function".
            let active_texture = if matches!(found, 0..=3) || found == usize::MAX {
                None
            } else {
                // Safety: the driver's glActiveTexture, stdcall.
                Some(unsafe { std::mem::transmute::<usize, EnumFn>(found) })
            };
            let line = super::driver_log_line(active_texture.is_some());
            // Safety: once per process, on the engine's thread.
            unsafe { crate::debug::report(line) };
            active_texture
        })
    }

    /// Whether the driver gave `glActiveTexture`, once a pass has asked.
    pub(super) fn active_texture_found() -> Option<bool> {
        ACTIVE_TEXTURE.get().map(Option::is_some)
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
                tex_envi: t::<usize, TexEnviFn>(proc(c"glTexEnvi")?),
                blend_func: t::<usize, BlendFuncFn>(proc(c"glBlendFunc")?),
                tex_envfv: t::<usize, TexEnvfvFn>(proc(c"glTexEnvfv")?),
                bind_texture: t::<usize, BindTextureFn>(proc(c"glBindTexture")?),
                gen_textures: t::<usize, GenTexturesFn>(proc(c"glGenTextures")?),
                tex_image_2d: t::<usize, TexImage2dFn>(proc(c"glTexImage2D")?),
                is_texture: t::<usize, IsEnabledFn>(proc(c"glIsTexture")?),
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
        unsafe fn polygon_mode(&self, _face: u32, _mode: u32) {}
        unsafe fn line_width(&self, _width: f32) {}
        unsafe fn blend_func(&self, _src: u32, _dst: u32) {}
        unsafe fn has_active_texture(&self) -> bool {
            false
        }
        unsafe fn active_texture(&self, _unit: u32) {}
        unsafe fn is_texture(&self, _id: u32) -> bool {
            false
        }
        unsafe fn bind_texture(&self, _id: u32) {}
        unsafe fn make_texture(&self) -> u32 {
            0
        }
        unsafe fn tex_env(&self, _name: u32, _value: i32) {}
        unsafe fn tex_env_colour(&self, _value: [f32; 4]) {}
    }

    pub(super) fn get() -> Option<&'static Gl> {
        None
    }

    pub(super) fn active_texture_found() -> Option<bool> {
        None
    }
}

#[cfg(test)]
#[path = "gl_tests.rs"]
mod tests;
