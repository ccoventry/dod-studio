//! Putting the camera somewhere else after `client.dll` has worked out its
//! view: what `spectator_deathcam` and `spectator_grenade` share.

use crate::engine::{self, RefParamsPartial, Vec3};

/// How far below the camera the gun is parked: well outside any view.
const GUN_OUT_OF_VIEW: f32 = 4096.0;

/// Makes `origin` and `angles` (pitch, yaw, roll) this frame's view, with no
/// gun in it. Call it from a `V_CalcRefdef` hook, after the client's own, on
/// the engine's thread: the client has just placed the gun, and the renderer
/// reads it next. The engine places it again on the next frame.
pub fn place(params: &mut RefParamsPartial, origin: [f32; 3], angles: [f32; 3]) {
    params.viewangles = angles;
    params.vieworg = origin;
    let (forward, right, up) = angle_vectors(angles);
    params.forward = forward;
    params.right = right;
    params.up = up;

    let Some(engfuncs) = engine::engfuncs() else {
        return;
    };
    // Safety: the engine's own accessor, on its thread.
    let viewmodel = unsafe { (engfuncs.get_view_model)() };
    if !viewmodel.is_null() {
        // Safety: the engine's own viewmodel entity, which lives as long as
        // the session.
        unsafe {
            (*viewmodel).origin = Vec3 {
                x: origin[0] - up[0] * GUN_OUT_OF_VIEW,
                y: origin[1] - up[1] * GUN_OUT_OF_VIEW,
                z: origin[2] - up[2] * GUN_OUT_OF_VIEW,
            };
        }
    }
}

/// GoldSrc's `AngleVectors` (`mathlib.c`): pitch, yaw, roll in degrees to the
/// view's forward, right and up.
fn angle_vectors(angles: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let [pitch, yaw, roll] = angles.map(f32::to_radians);
    let (sp, cp) = pitch.sin_cos();
    let (sy, cy) = yaw.sin_cos();
    let (sr, cr) = roll.sin_cos();
    let forward = [cp * cy, cp * sy, -sp];
    let right = [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp];
    let up = [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp];
    (forward, right, up)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_vectors_matches_the_engine_for_the_axes() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        let (forward, right, up) = angle_vectors([0.0, 0.0, 0.0]);
        assert!(close(forward, [1.0, 0.0, 0.0]), "{forward:?}");
        assert!(close(right, [0.0, -1.0, 0.0]), "{right:?}");
        assert!(close(up, [0.0, 0.0, 1.0]), "{up:?}");
        // Looking straight down: forward is -z, up is +x.
        let (forward, _, up) = angle_vectors([90.0, 0.0, 0.0]);
        assert!(close(forward, [0.0, 0.0, -1.0]), "{forward:?}");
        assert!(close(up, [1.0, 0.0, 0.0]), "{up:?}");
        // Yaw 90: forward is +y, right is +x.
        let (forward, right, _) = angle_vectors([0.0, 90.0, 0.0]);
        assert!(close(forward, [0.0, 1.0, 0.0]), "{forward:?}");
        assert!(close(right, [1.0, 0.0, 0.0]), "{right:?}");
    }
}
