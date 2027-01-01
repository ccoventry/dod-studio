//! Tests for `gl.rs`.

use std::cell::{Cell, RefCell};

use super::*;

/// A GL that answers from `enabled`, keeps its two texture units as a real one
/// does, and records every call that changes state, and the draws, in order.
struct Recorder {
    enabled: Vec<u32>,
    active_texture: bool,
    units: Cell<Units>,
    /// What each `push_attrib` saved of the units: nothing without
    /// `GL_TEXTURE_BIT`.
    saved: RefCell<Vec<Option<Units>>>,
    /// The textures this GL context knows.
    textures: RefCell<Vec<u32>>,
    calls: RefCell<Vec<String>>,
}

/// The texture units: the active one, and what is bound and switched on on
/// units 0 and 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Units {
    active: u32,
    bound: [u32; 2],
    on: [bool; 2],
}

/// The units as the engine leaves them for a model.
const ENGINE_UNITS: Units = Units {
    active: GL_TEXTURE0,
    bound: [SKIN, LIGHTMAP],
    on: [true, false],
};

/// The texture the engine has on unit 0 before a pass.
const SKIN: u32 = 7;
/// The one it has on unit 1 (the world's light, from drawing the world).
const LIGHTMAP: u32 = 8;

impl Recorder {
    fn with(enabled: &[u32]) -> Self {
        Self {
            enabled: enabled.to_vec(),
            active_texture: true,
            units: Cell::new(ENGINE_UNITS),
            saved: RefCell::new(Vec::new()),
            textures: RefCell::new(vec![SKIN, LIGHTMAP]),
            calls: RefCell::new(Vec::new()),
        }
    }

    /// Changes the active unit's binding or switch.
    fn on_active_unit(&self, change: impl FnOnce(&mut u32, &mut bool)) {
        let mut units = self.units.get();
        let slot = (units.active - GL_TEXTURE0) as usize;
        change(&mut units.bound[slot], &mut units.on[slot]);
        self.units.set(units);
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
            GL_ACTIVE_TEXTURE => out[0] = self.units.get().active as i32,
            GL_TEXTURE_BINDING_2D => {
                self.on_active_unit(|bound, _| out[0] = *bound as i32);
            }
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
        if cap == GL_TEXTURE_2D {
            self.on_active_unit(|_, on| *on = true);
        }
        self.note(format!("enable {cap:#x}"));
    }
    unsafe fn disable(&self, cap: u32) {
        if cap == GL_TEXTURE_2D {
            self.on_active_unit(|_, on| *on = false);
        }
        self.note(format!("disable {cap:#x}"));
    }
    unsafe fn push_attrib(&self, mask: u32) {
        let units = (mask & GL_TEXTURE_BIT != 0).then(|| self.units.get());
        self.saved.borrow_mut().push(units);
        self.note(format!("push_attrib {mask:#x}"));
    }
    unsafe fn pop_attrib(&self) {
        if let Some(units) = self.saved.borrow_mut().pop().unwrap() {
            self.units.set(units);
        }
        self.note("pop_attrib".to_string());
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
    unsafe fn has_active_texture(&self) -> bool {
        self.active_texture
    }
    unsafe fn active_texture(&self, unit: u32) {
        self.units.set(Units {
            active: unit,
            ..self.units.get()
        });
        self.note(format!("active_texture {unit:#x}"));
    }
    unsafe fn is_texture(&self, id: u32) -> bool {
        self.textures.borrow().contains(&id)
    }
    unsafe fn bind_texture(&self, id: u32) {
        self.on_active_unit(|bound, _| *bound = id);
        self.note(format!("bind_texture {id}"));
    }
    unsafe fn make_texture(&self) -> u32 {
        let id = 100;
        self.textures.borrow_mut().push(id);
        self.on_active_unit(|bound, _| *bound = id);
        self.note(format!("make_texture {id}"));
        id
    }
    unsafe fn tex_env(&self, name: u32, value: i32) {
        self.note(format!("tex_env {name:#x} {value:#x}"));
    }
    unsafe fn tex_env_colour(&self, value: [f32; 4]) {
        self.note(format!("tex_env_colour {value:?}"));
    }
}

const GL_LEQUAL: u32 = 0x0203;

const GREEN: Look = Look {
    colour: [60, 200, 60],
    outline_in_view: false,
    solid: false,
};

/// The recorder's frame: `GL_LEQUAL`, so hidden means `GL_GREATER`.
const FRAME: Depth = Depth {
    behind: GL_GREATER,
    in_front: GL_LEQUAL,
};

fn pass_now(look: Look) -> PassNow {
    PassNow {
        look,
        depth: FRAME,
        width: 3.0,
        engine_unit: GL_TEXTURE0,
    }
}

/// `look` with the outlines of players in view.
fn outlined(look: Look) -> Look {
    Look {
        outline_in_view: true,
        ..look
    }
}

/// `PASS` and `STAND_IN` are one static each: tests that run a pass take
/// turns, or one test's pass would be "running" in another's. No stand-in
/// texture yet at the start of a turn.
fn pass_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    STAND_IN.store(0, Ordering::Relaxed);
    turn
}

/// The calls [`apply`] makes for `step` painted as `paint`, 3 px lines.
fn applied(step: Step, paint: Paint) -> Vec<String> {
    let mut calls = Vec::new();
    let units = [
        ("active_texture 0x84c0", &SHADE_ENV[..], paint.shade),
        ("active_texture 0x84c1", &TINT_ENV[..], paint.tint),
    ];
    for (unit, env, constant) in units {
        calls.extend([unit.to_string(), "enable 0xde1".to_string()]);
        for (name, value) in env {
            calls.push(format!("tex_env {name:#x} {value:#x}"));
        }
        calls.push(format!("tex_env_colour {constant:?}"));
    }
    calls.push("active_texture 0x84c0".to_string());
    if paint.blend {
        calls.extend([
            "enable 0xbe2".to_string(),
            "blend_func 0x1 0x303".to_string(),
        ]);
    } else {
        calls.push("disable 0xbe2".to_string());
    }
    calls.extend([
        "disable 0xb60".to_string(),
        "depth_mask 0".to_string(),
        "line_width 3".to_string(),
        format!("depth_func {:#x}", step.depth_func),
        format!("polygon_mode 0x408 {:#x}", step.polygon_mode),
    ]);
    calls
}

/// The fragment colour and alpha `paint` gives where the engine's light is
/// `light`: worked out from the settings the two units get.
fn fragment(paint: Paint, light: f32) -> [f32; 4] {
    let vertex = [light, light, light, 1.0];
    let shade = combined(&SHADE_ENV, paint.shade, vertex, vertex);
    combined(&TINT_ENV, paint.tint, vertex, shade)
}

/// What a texture unit with the combiner settings `env` makes, as GL 1.3
/// defines `GL_COMBINE`: from its `constant`, the vertex colour and what the
/// unit before it made. A setting `env` leaves out panics when it is needed,
/// except the alpha's, which then is the unit before's.
fn combined(
    env: &[(u32, i32)],
    constant: [f32; 4],
    vertex: [f32; 4],
    previous: [f32; 4],
) -> [f32; 4] {
    let setting = |name: u32| {
        let found = env.iter().find(|(n, _)| *n == name);
        found.unwrap_or_else(|| panic!("{name:#x} not set")).1
    };
    let source = |name: u32| match setting(name) {
        GL_CONSTANT => constant,
        GL_PRIMARY_COLOR => vertex,
        GL_PREVIOUS => previous,
        other => panic!("source {other:#x}"),
    };
    let argument = |source_name: u32, operand_name: u32| {
        let [r, g, b, a] = source(source_name);
        match setting(operand_name) {
            GL_SRC_COLOR => [r, g, b],
            GL_SRC_ALPHA => [a; 3],
            other => panic!("operand {other:#x}"),
        }
    };
    assert_eq!(setting(GL_TEXTURE_ENV_MODE), GL_COMBINE);
    let first = argument(GL_SOURCE0_RGB, GL_OPERAND0_RGB);
    let second = || argument(GL_SOURCE1_RGB, GL_OPERAND1_RGB);
    let third = || argument(GL_SOURCE2_RGB, GL_OPERAND2_RGB);
    let mixed: [f32; 3] = match setting(GL_COMBINE_RGB) {
        GL_REPLACE => first,
        GL_MODULATE => std::array::from_fn(|i| first[i] * second()[i]),
        GL_INTERPOLATE => {
            std::array::from_fn(|i| first[i] * third()[i] + second()[i] * (1.0 - third()[i]))
        }
        other => panic!("GL_COMBINE_RGB {other:#x}"),
    };
    let [r, g, b] = mixed.map(|c| (c * setting(GL_RGB_SCALE) as f32).min(1.0));
    let alpha = if env.iter().any(|(name, _)| *name == GL_COMBINE_ALPHA) {
        assert_eq!(setting(GL_COMBINE_ALPHA), GL_REPLACE);
        assert_eq!(setting(GL_OPERAND0_ALPHA), GL_SRC_ALPHA);
        (source(GL_SOURCE0_ALPHA)[3] * setting(GL_ALPHA_SCALE) as f32).min(1.0)
    } else {
        previous[3]
    };
    [r, g, b, alpha]
}

/// What the picture shows for `fragment` over `under`.
fn laid_over(paint: Paint, [r, g, b, a]: [f32; 4], under: [f32; 3]) -> [f32; 3] {
    let keep = if paint.blend { 1.0 - a } else { 0.0 };
    let mut out = [r, g, b];
    for (out, under) in out.iter_mut().zip(under) {
        *out = (*out + under * keep).min(1.0);
    }
    out
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
}

#[test]
fn the_pass_puts_back_everything_its_steps_change() {
    let _turn = pass_turn();
    let gl = Recorder::with(&[GL_TEXTURE_2D]);
    unsafe { silhouette_pass_on(&gl, GREEN, || gl.note("draw".to_string())) };
    let want = [
        "push_attrib 0x4080",
        "draw",
        "line_width 1",
        "polygon_mode 0x408 0x1b02",
        "depth_mask 1",
        "depth_func 0x203",
        "pop_attrib",
    ];
    assert_eq!(gl.calls(), want);
    assert_eq!(
        PASS.width(),
        3.0,
        "the outline width for a 1080-line picture"
    );
}

#[test]
fn each_parts_steps_leave_the_texture_units_as_they_were_but_for_the_last_skin() {
    let _turn = pass_turn();
    let gl = Recorder::with(&[]);
    unsafe {
        silhouette_pass_on(&gl, GREEN, || {
            // The renderer binds the model's own skin in the part's draw.
            draw_steps_in_pass(&gl, || {
                assert_eq!(gl.units.get().on, [true, true], "both make the colour");
                assert_eq!(gl.units.get().active, GL_TEXTURE0, "the engine's");
                gl.bind_texture(9);
            });
        })
    };
    let want = Units {
        bound: [9, LIGHTMAP],
        ..ENGINE_UNITS
    };
    assert_eq!(
        gl.units.get(),
        want,
        "the engine takes 9 for bound and would skip its next bind of it"
    );
}

#[test]
fn a_unit_the_renderer_switches_itself_during_the_pass_stays_as_it_left_it() {
    let _turn = pass_turn();
    let gl = Recorder::with(&[]);
    // Multitexture still on after a brush, unit 1 active.
    gl.units.set(Units {
        active: GL_TEXTURE1,
        bound: [SKIN, LIGHTMAP],
        on: [true, true],
    });
    unsafe {
        silhouette_pass_on(&gl, GREEN, || {
            // The renderer turns it off before the model's first part.
            gl.disable(GL_TEXTURE_2D);
            gl.active_texture(GL_TEXTURE0);
            draw_steps_in_pass(&gl, || gl.bind_texture(9));
        })
    };
    let want = Units {
        bound: [9, LIGHTMAP],
        ..ENGINE_UNITS
    };
    assert_eq!(gl.units.get(), want);
}

#[test]
fn skins_go_on_the_unit_the_engine_has_active_whichever_it_is() {
    let _turn = pass_turn();
    let gl = Recorder::with(&[]);
    let engine = Units {
        active: GL_TEXTURE1,
        ..ENGINE_UNITS
    };
    gl.units.set(engine);
    unsafe {
        silhouette_pass_on(&gl, GREEN, || {
            draw_steps_in_pass(&gl, || gl.bind_texture(9));
        })
    };
    let want = Units {
        bound: [SKIN, 9],
        ..engine
    };
    assert_eq!(gl.units.get(), want);
}

#[test]
fn without_active_texture_nothing_is_drawn_and_fog_is_still_switched() {
    let _turn = pass_turn();
    let gl = Recorder {
        active_texture: false,
        ..Recorder::with(&[])
    };
    let drawn = unsafe { silhouette_pass_on(&gl, GREEN, || gl.note("draw".to_string())) };
    assert!(!drawn);
    assert_eq!(gl.calls(), Vec::<String>::new());
    unsafe { with_pass_fog_on(&gl, Fog::On, || {}) };
    assert_eq!(gl.calls(), ["enable 0xb60", "disable 0xb60"]);
}

#[test]
fn the_tint_unit_gets_one_texture_made_once_and_again_when_its_context_is_gone() {
    let _turn = pass_turn();
    let one_part = |gl: &Recorder| unsafe {
        silhouette_pass_on(gl, GREEN, || draw_steps_in_pass(gl, || {}));
    };
    let first = Recorder::with(&[]);
    one_part(&first);
    one_part(&first);
    let on_the_tint_unit = |gl: &Recorder| -> Vec<String> {
        let calls = gl.calls();
        let next = calls.iter().skip(1).cloned();
        calls
            .iter()
            .zip(next)
            .filter(|(c, _)| *c == "active_texture 0x84c1")
            .map(|(_, next)| next)
            .filter(|next| next.contains("texture"))
            .collect()
    };
    assert_eq!(
        on_the_tint_unit(&first),
        ["make_texture 100", "bind_texture 100"]
    );
    let after_a_mode_change = Recorder::with(&[]);
    one_part(&after_a_mode_change);
    assert_eq!(on_the_tint_unit(&after_a_mode_change), ["make_texture 100"]);
}

#[test]
fn the_status_and_the_log_say_whether_silhouettes_can_be_drawn() {
    assert!(driver_words(Some(true)).contains("found"));
    assert!(driver_words(Some(false)).contains("none can be drawn"));
    assert!(driver_words(None).contains("not asked"));
    assert!(driver_log_line(true).contains("can be drawn"));
    assert!(driver_log_line(false).contains("no silhouettes"));
}

#[test]
fn the_pass_saves_fog_and_blending() {
    for (group, what) in [
        (GL_FOG_BIT, "the fog switch"),
        (GL_COLOR_BUFFER_BIT, "the blend switch and function"),
    ] {
        assert_eq!(PASS_ATTRIBS & group, group, "{what}");
    }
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
    let [_, tint]: [&String; 2] = calls
        .iter()
        .filter(|c| c.starts_with("tex_env_colour"))
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let want = paint(Kind::Silhouette, GREEN).tint;
    assert_eq!(*tint, format!("tex_env_colour {want:?}"), "the pass's own");
}

#[test]
fn a_solid_look_reaches_the_steps_and_blends_nothing() {
    let _turn = pass_turn();
    let gl = Recorder::with(&[]);
    let solid = Look {
        solid: true,
        ..GREEN
    };
    unsafe {
        silhouette_pass_on(&gl, solid, || {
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
    unsafe { draw_steps_on(&gl, pass_now(GREEN), || gl.note("draw".to_string())) };
    let step = Step {
        depth_func: GL_GREATER,
        polygon_mode: GL_FILL,
        kind: Kind::Silhouette,
    };
    let mut want = applied(step, paint(Kind::Silhouette, GREEN));
    want.push("draw".to_string());
    assert_eq!(gl.calls(), want);
    assert!(
        steps(GREEN, FRAME).all(|s| s.polygon_mode == GL_FILL),
        "no border and no lines inside the body (#1742)"
    );
}

#[test]
fn outlines_for_players_in_view_come_first_in_the_team_colour_where_he_is_in_view() {
    let look = outlined(GREEN);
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
    let outline = paint(Kind::Outline, look);
    assert!(!outline.blend, "opaque");
    let [r, g, b] = look.colour.map(|c| c as f32 / 255.0);
    for light in [0.0, 0.4, 1.0] {
        let [fr, fg, fb, _] = fragment(outline, light);
        assert!(
            close([fr, fg, fb], [r, g, b]),
            "the player's own colour in any light, never a dark ring (#1743)"
        );
    }
}

/// The look checked in game on both builds (#1742), as the pass made it with
/// fog and a blend colour before #1759: 65 % of the light taken twice, 35 %
/// white, times the team colour, over the picture at 85 %.
fn look_of_1742(colour: [u8; 3], light: f32, under: [f32; 3]) -> [f32; 3] {
    let shade = 0.65 * (2.0 * light).min(1.0) + 0.35;
    let mut out = colour.map(|c| c as f32 / 255.0 * shade * 0.85);
    for (out, under) in out.iter_mut().zip(under) {
        *out += under * 0.15;
    }
    out
}

#[test]
fn the_picture_is_the_look_checked_in_game() {
    let p = paint(Kind::Silhouette, GREEN);
    for light in [0.0, 0.1, 0.33, 0.5, 0.7, 1.0] {
        for under in [[0.0; 3], [0.2, 0.5, 0.9], [1.0; 3]] {
            let now = laid_over(p, fragment(p, light), under);
            let then = look_of_1742(GREEN.colour, light, under);
            assert!(close(now, then), "light {light}: {now:?}, was {then:?}");
        }
    }
}

/// HLAE's alpha matte (`Replace::OnGlBegin`): a white texture without alpha
/// on unit 2, set to replace, so the colour is white and the alpha stays.
fn whitened([_, _, _, a]: [f32; 4]) -> [f32; 4] {
    [1.0, 1.0, 1.0, a]
}

#[test]
fn hlaes_alpha_matte_comes_out_full_white_over_its_black() {
    for kind in [Kind::Silhouette, Kind::Outline] {
        let p = paint(kind, GREEN);
        for light in [0.0, 0.5, 1.0] {
            let matte = laid_over(p, whitened(fragment(p, light)), [0.0; 3]);
            assert_eq!(matte, [1.0; 3], "{kind:?}, light {light}");
        }
    }
    assert!(
        [SHADE_UNIT, TINT_UNIT]
            .iter()
            .all(|unit| *unit < GL_TEXTURE0 + 2),
        "before HLAE's own, unit 2"
    );
}

#[test]
fn a_solid_silhouette_keeps_its_shades_over_the_key_mattes_black() {
    let solid = Look {
        solid: true,
        ..GREEN
    };
    let p = paint(Kind::Silhouette, solid);
    let full = GREEN.colour.map(|c| c as f32 / 255.0);
    for under in [[0.0; 3], [1.0; 3]] {
        assert!(
            close(laid_over(p, fragment(p, 1.0), under), full),
            "the whole team colour, whatever is under it"
        );
    }
    assert!(fragment(p, 0.1)[1] < fragment(p, 0.4)[1], "still shaded");
}

#[test]
fn the_shade_units_constant_stays_in_gls_range() {
    // GL clamps a texture unit's constant colour to 0..1.
    for share in [0.0, LIGHT_SHARE, 1.0] {
        let constant = shade_constant(share);
        assert!(
            constant.iter().all(|c| (0.0..=1.0).contains(c)),
            "{share}: {constant:?}"
        );
    }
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
    let look = outlined(GREEN);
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
