//! Tests for `gl.rs`.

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
    if paint.light_gain != LightGain::Once {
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
    let cap = TEXTURE_SWITCH;
    assert!(calls.contains(&format!("disable {cap:#x}")), "{calls:?}");
    assert!(!calls.contains(&format!("enable {cap:#x}")), "{calls:?}");
}

#[test]
fn the_status_and_the_log_say_whether_the_silhouette_is_see_through() {
    assert!(blend_colour_words(Some(true)).contains("see-through"));
    assert!(blend_colour_words(Some(false)).contains("opaque"));
    assert!(blend_colour_words(None).contains("not asked"));
    assert!(blend_colour_log_line(true).contains("see-through"));
    assert!(blend_colour_log_line(false).contains("opaque"));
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
        (0.25..0.5).contains(&shade(0.0)),
        "unlit: well short of black, yet dark enough for parts to read apart, {}",
        shade(0.0)
    );
    assert!(
        shade(0.8) > shade(0.3),
        "a part lit more is a lighter shade"
    );
}

#[test]
fn the_silhouette_takes_the_engines_light_twice_and_never_the_skin() {
    let p = paint(Kind::Silhouette, GREEN.colour, true);
    assert_eq!(p.light_gain, LightGain::Twice);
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
        LightGain::Once,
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
