//! Errors of building a capture batch (`patch/runtime_batch.rs`).

/// The batch was built from no clips.
pub fn batch_has_no_clips() -> String {
    "the batch has no clips".to_string()
}
