// messages/downloads.rs
// A download's body read with a stall limit and a cancel
// (`utils::download`, #1616): why one stopped early. Each function returns
// the text only.

pub const CANCELLED: &str = "cancelled";

pub fn stalled(url: &str, seconds: f32) -> String {
    format!("{url} sent nothing for {seconds:.0} s, so the download stopped")
}

pub fn reader_ended(url: &str) -> String {
    format!("{url}: the download stopped without saying why")
}
