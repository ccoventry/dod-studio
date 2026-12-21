// studio/src-tauri/src/render_custom_args_log.rs
//
// The activity log's hash-to-arguments line for Custom-codec renders (#1886).
// A take line says `codec=custom args=<hash>`; this logs, once per hash per
// log day file, which arguments that hash is. The wording is in
// `messages::render`.

use crate::messages::render::{codec_label, custom_args_defined, custom_args_hash};
use lock_recover::lock_or_recover;
use native::hlcr::config::RenderCodec;
use std::collections::HashSet;
use std::sync::Mutex;

/// (day file, hash) pairs already defined in this run.
type Seen = HashSet<(String, String)>;

/// Marks `custom_args` (`Some` only for a Custom codec's render) as defined
/// in log day file `day`, and returns whether that is new, i.e. the line is
/// still to be written. A new day starts again, since each day's file is read
/// on its own.
fn mark_defined(seen: &mut Seen, day: &str, custom_args: Option<&str>) -> bool {
    let Some(args) = custom_args else {
        return false;
    };
    seen.retain(|(seen_day, _)| seen_day == day);
    seen.insert((day.to_string(), custom_args_hash(args)))
}

/// What a job's take lines print after `codec=`, and its custom arguments
/// when the codec is Custom (`None` otherwise). Pure: safe under the jobs
/// lock.
pub fn take_codec(codec: &RenderCodec, custom_args: &str) -> (String, Option<String>) {
    let label = codec_label(codec.to_str_id(), custom_args);
    let args = (*codec == RenderCodec::Custom).then(|| custom_args.to_string());
    (label, args)
}

/// Logs the definition line for a Custom render's arguments the first time
/// they end a render in today's log file. Call it with the jobs lock released:
/// it writes to the log. The log gives the day of the file the line goes to,
/// so a render ending at midnight can't be marked for one day and written
/// into the next (#2000).
pub fn log_custom_args_once(custom_args: Option<&str>) {
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    native::log_markdown_on_day(|day| {
        let first = mark_defined(
            lock_or_recover(&SEEN).get_or_insert_with(Seen::new),
            day,
            custom_args,
        );
        custom_args.filter(|_| first).map(custom_args_defined)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_is_defined_once_per_day_and_never_for_other_codecs() {
        let mut seen = Seen::new();
        assert!(!mark_defined(&mut seen, "20261207", None));
        assert!(mark_defined(&mut seen, "20261207", Some("-crf 18")));
        assert!(!mark_defined(&mut seen, "20261207", Some("-crf 18")));
        assert!(
            !mark_defined(&mut seen, "20261207", Some("  -crf   18 ")),
            "the same arguments with other spacing are the same hash"
        );
        assert!(mark_defined(&mut seen, "20261207", Some("-crf 20")));
    }

    #[test]
    fn only_a_custom_codec_has_arguments_to_define() {
        let (label, args) = take_codec(&RenderCodec::Custom, "-crf 1");
        assert_eq!(label, codec_label("custom", "-crf 1"));
        assert!(label.starts_with("custom args="));
        assert_eq!(args.as_deref(), Some("-crf 1"));
        assert_eq!(
            take_codec(&RenderCodec::ProRes, "-crf 1"),
            ("prores".to_string(), None)
        );
    }

    #[test]
    fn a_new_log_day_defines_the_hash_again() {
        let mut seen = Seen::new();
        assert!(mark_defined(&mut seen, "20261207", Some("-crf 18")));
        assert!(mark_defined(&mut seen, "20261208", Some("-crf 18")));
        assert!(!mark_defined(&mut seen, "20261208", Some("-crf 18")));
    }
}
