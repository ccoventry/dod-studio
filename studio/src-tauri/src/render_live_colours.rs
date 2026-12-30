//! Configuration › Render's "Colours" as Settings has it now (#2128): each
//! render reads it as it starts, as `render_live_resumable.rs` does, so a
//! change reaches the renders a running batch starts next.

use lock_recover::{read_or_recover, write_or_recover};
use native::hlcr::config::RenderColours;
use std::sync::{Arc, RwLock};

/// The value Settings saved last. Until Settings load, the old output.
#[derive(Clone)]
pub(crate) struct LiveRenderColours(Arc<RwLock<RenderColours>>);

impl Default for LiveRenderColours {
    fn default() -> Self {
        Self(Arc::new(RwLock::new(RenderColours::Untagged)))
    }
}

impl LiveRenderColours {
    /// Settings were loaded or saved with `id` (`AppSettings::render_colours`).
    /// Returns the choice when that changed it, for the activity log.
    pub fn saved(&self, id: &str) -> Option<RenderColours> {
        let new = RenderColours::from_str_id(id);
        let old = std::mem::replace(&mut *write_or_recover(&self.0), new);
        (old != new).then_some(new)
    }

    /// What a render starting now writes.
    pub fn now(&self) -> RenderColours {
        *read_or_recover(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scheduler's copy sees a save made after the batch started.
    #[test]
    fn a_change_saved_mid_batch_reaches_the_next_render() {
        let settings_side = LiveRenderColours::default();
        let scheduler_side = settings_side.clone();
        assert_eq!(scheduler_side.now(), RenderColours::Untagged);
        assert_eq!(settings_side.saved("untagged"), None, "no change");
        assert_eq!(settings_side.saved("bt709"), Some(RenderColours::Bt709));
        assert_eq!(scheduler_side.now(), RenderColours::Bt709);
    }
}
