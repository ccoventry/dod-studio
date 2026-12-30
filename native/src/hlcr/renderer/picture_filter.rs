//! The filter a render's picture goes through before its encoder, put
//! together from the modules that each fix one thing about it.

use super::chroma_siting::GivenUp;
use super::{RenderJob, bottom_up_rows, chroma_siting, colour_matrix};

/// `job`'s filter chain, in the order its steps must run: the chroma location
/// tag off (#1680) before the conversion that would follow it, the
/// conversion to the chosen colours (#2128), the rows turned over (#2068).
/// `None` when the render needs no step. Logs the colours the render writes.
/// May start FFmpeg once to ask what it can do.
pub(super) async fn for_job(job: &RenderJob) -> Result<Option<String>, GivenUp> {
    let codec = job.config.target_codec;
    if colour_matrix::applies_to(job.is_hud, codec) {
        crate::log_markdown(&crate::messages::render::render_colours(
            &job.job_id,
            job.config.colours,
        ));
    }
    let steps = [
        chroma_siting::filter_for(job).await?,
        colour_matrix::filter_for(job.is_hud, &job.config),
        bottom_up_rows::filter_for(job.is_hud, codec),
    ];
    let chain = steps.into_iter().flatten().collect::<Vec<_>>().join(",");
    Ok((!chain.is_empty()).then_some(chain))
}

#[cfg(test)]
#[path = "picture_filter_tests.rs"]
mod tests;
