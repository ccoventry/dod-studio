//! Leaves test-made demos out of a folder's list of demos and says so in the
//! activity log (#2135). Which demos those are is `hl_demo_auditor::test_demos`.

use std::path::{Path, PathBuf};

use hl_demo_auditor::test_demos::TestDemoFilter;

/// Takes the test-made demos out of `demos`, found under `folder`, unless the
/// "Show Test Demos" setting is on or `folder` is a test folder itself. Logs
/// how many it took, when any.
pub fn leave_out(folder: &Path, demos: &mut Vec<PathBuf>) {
    let count = TestDemoFilter::saved(&[folder]).take_out(demos);
    if count > 0 {
        crate::log_markdown(&crate::messages::test_demos::left_out(
            count,
            folder.display(),
        ));
    }
}
