//! The overview code's error types (#1382): what failed, as a value a caller
//! can match on. Each `Display` is the text the code returned as a `String`
//! before these existed, built from the message catalogs, so a log line or a
//! toast reads the same. The Tauri commands turn an error into text at their
//! edge (`overview_manager.rs`).

use std::fmt;

/// `path: why`, the text of a file the code could not read or write.
fn path_failed(path: &str, why: &dyn fmt::Display) -> String {
    crate::messages::path_failed(path, why)
}

/// Why a map's BSP could not be read for an overview (`level.rs`).
#[derive(Debug)]
pub enum LevelError {
    /// The file is shorter than the BSP header.
    ShorterThanHeader,
    /// The header's version is not GoldSrc's 30.
    NotGoldSrc30 { version: i32 },
    /// A read ran off the end of the file or a lump, at this byte.
    Truncated { at: usize },
    /// A lump's offset and length point past the end of the file.
    LumpPastEnd { index: usize },
    /// The texture lump's count is more than its bytes can hold.
    TextureCountTooBig { count: usize, bytes: usize },
    /// A face names an edge that is not in the edge list.
    FaceEdgePastEnd,
    /// An edge names a vertex that is not in the vertex list.
    EdgeVertexPastEnd,
    /// The entities lump is not valid entity text (`maps::bsp_entities`,
    /// which still reports plain text).
    Entities(String),
    /// The map file could not be read.
    Read {
        path: String,
        source: std::io::Error,
    },
}

impl fmt::Display for LevelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ShorterThanHeader => f.write_str(crate::messages::bsp::SHORTER_THAN_HEADER),
            Self::NotGoldSrc30 { version } => {
                f.write_str(&crate::messages::overview::not_goldsrc_30(*version))
            }
            Self::Truncated { at } => f.write_str(&crate::messages::bsp::truncated_at(at)),
            Self::LumpPastEnd { index } => f.write_str(&crate::messages::bsp::lump_past_end(index)),
            Self::TextureCountTooBig { count, bytes } => f.write_str(
                &crate::messages::overview::texture_count_too_big(*count, *bytes),
            ),
            Self::FaceEdgePastEnd => {
                f.write_str(&crate::messages::overview::face_edge_past_the_end())
            }
            Self::EdgeVertexPastEnd => {
                f.write_str(&crate::messages::overview::edge_vertex_past_the_end())
            }
            Self::Entities(why) => f.write_str(why),
            Self::Read { path, source } => f.write_str(&path_failed(path, source)),
        }
    }
}

impl std::error::Error for LevelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Why a drawing could not be encoded as the game's image (`image.rs`).
#[derive(Debug, PartialEq, Eq)]
pub enum ImageError {
    /// The high-quality copy does not cut into 8x6 square tiles.
    NotTileable { width: u32, height: u32 },
    /// The pixel buffer does not hold `width * height` RGBA pixels.
    PixelDataWrongSize,
    /// The game needs both sides of an overview texture a multiple of 128.
    NotAMultipleOf128 { width: u32, height: u32 },
    /// The image is bigger than the game's 1024x768 texture limit.
    BiggerThanTheGameAllows { width: u32, height: u32 },
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::messages::overview as msg;
        match *self {
            Self::NotTileable { width, height } => f.write_str(&msg::not_tileable(width, height)),
            Self::PixelDataWrongSize => f.write_str(&msg::pixel_data_wrong_size()),
            Self::NotAMultipleOf128 { width, height } => {
                f.write_str(&msg::not_a_multiple_of_128(width, height))
            }
            Self::BiggerThanTheGameAllows { width, height } => {
                f.write_str(&msg::bigger_than_the_game_allows(width, height))
            }
        }
    }
}

impl std::error::Error for ImageError {}

/// Why the reach grid could not be built (`reach.rs`).
#[derive(Debug, PartialEq, Eq)]
pub enum ReachError {
    /// The Overviews page asked for another map before this one was done.
    Cancelled,
    /// The map has no walkable floor to measure reach on.
    NoFloors,
}

/// What [`ReachError::Cancelled`] reads as.
pub const CANCELLED: &str = "cancelled";

impl fmt::Display for ReachError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str(CANCELLED),
            Self::NoFloors => f.write_str(&crate::messages::overview::map_has_no_floors()),
        }
    }
}

impl std::error::Error for ReachError {}

/// Why a scene could not be built from a level (`scene.rs`).
#[derive(Debug, PartialEq, Eq)]
pub enum SceneError {
    /// The reach grid failed or was cancelled.
    Reach(ReachError),
    /// Nothing drawable is reachable from the spawns.
    NothingReachableFromSpawns,
}

impl SceneError {
    /// The page asked for another map: not a failure to report.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Reach(ReachError::Cancelled))
    }
}

impl From<ReachError> for SceneError {
    fn from(e: ReachError) -> Self {
        Self::Reach(e)
    }
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reach(e) => e.fmt(f),
            Self::NothingReachableFromSpawns => {
                f.write_str(&crate::messages::overview::nothing_reachable_from_spawns())
            }
        }
    }
}

impl std::error::Error for SceneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Reach(e) => Some(e),
            _ => None,
        }
    }
}

/// Why a map's scene could not be made (`overview::scene_for`).
#[derive(Debug)]
pub enum OverviewError {
    /// The map could not be read.
    Level(LevelError),
    /// The map was read but its scene could not be built, or was cancelled.
    Scene(SceneError),
}

impl From<LevelError> for OverviewError {
    fn from(e: LevelError) -> Self {
        Self::Level(e)
    }
}

impl From<SceneError> for OverviewError {
    fn from(e: SceneError) -> Self {
        Self::Scene(e)
    }
}

impl fmt::Display for OverviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Level(e) => e.fmt(f),
            Self::Scene(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for OverviewError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Level(e) => Some(e),
            Self::Scene(e) => Some(e),
        }
    }
}

/// Why an overview could not be written or its edits kept (`files.rs`).
#[derive(Debug)]
pub enum FilesError {
    /// A file or folder could not be created, written or copied.
    Io {
        path: String,
        source: std::io::Error,
    },
    /// The page's saved edits could not be removed.
    RemoveEdits(std::io::Error),
    /// The page's drawing did not arrive as valid base64.
    DrawingIncomplete(base64::DecodeError),
    /// The page's edits could not be written as JSON.
    EditsNotJson(serde_json::Error),
    /// The drawing could not be encoded as the game's image.
    Image(ImageError),
}

impl FilesError {
    /// A failed file operation on `path`.
    pub fn io(path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }
}

impl From<ImageError> for FilesError {
    fn from(e: ImageError) -> Self {
        Self::Image(e)
    }
}

impl fmt::Display for FilesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => f.write_str(&path_failed(path, source)),
            Self::RemoveEdits(e) => e.fmt(f),
            Self::DrawingIncomplete(e) => {
                f.write_str(&crate::messages::overview_drawing_incomplete(e))
            }
            Self::EditsNotJson(e) => e.fmt(f),
            Self::Image(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for FilesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } | Self::RemoveEdits(source) => Some(source),
            Self::DrawingIncomplete(e) => Some(e),
            Self::EditsNotJson(e) => Some(e),
            Self::Image(e) => Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    fn io() -> std::io::Error {
        std::io::Error::other("disk full")
    }

    // The expected strings are what dev produced before the types existed.
    #[test]
    fn level_error_text_is_the_old_text() {
        let text = |e: LevelError| e.to_string();
        assert_eq!(
            text(LevelError::ShorterThanHeader),
            "file is shorter than a BSP header"
        );
        assert_eq!(
            text(LevelError::NotGoldSrc30 { version: 29 }),
            "BSP version 29 is not GoldSrc's 30"
        );
        assert_eq!(
            text(LevelError::Truncated { at: 12 }),
            "truncated at byte 12"
        );
        assert_eq!(
            text(LevelError::LumpPastEnd { index: 3 }),
            "lump 3 runs past the end of the file"
        );
        assert_eq!(
            text(LevelError::TextureCountTooBig { count: 9, bytes: 4 }),
            "texture lump claims 9 textures but holds only 4 bytes"
        );
        assert_eq!(
            text(LevelError::FaceEdgePastEnd),
            "a face names an edge past the end"
        );
        assert_eq!(
            text(LevelError::EdgeVertexPastEnd),
            "an edge names a vertex past the end"
        );
        assert_eq!(text(LevelError::Entities("bad".into())), "bad");
        let read = LevelError::Read {
            path: "m.bsp".into(),
            source: io(),
        };
        assert_eq!(read.to_string(), "m.bsp: disk full");
        assert!(read.source().is_some());
    }

    #[test]
    fn image_error_text_is_the_old_text() {
        assert_eq!(
            ImageError::NotTileable {
                width: 100,
                height: 50
            }
            .to_string(),
            "100x50 doesn't cut into 8x6 square tiles of 128 to 2048 pixels"
        );
        assert_eq!(
            ImageError::PixelDataWrongSize.to_string(),
            "the pixel data is not the image's size"
        );
        assert_eq!(
            ImageError::NotAMultipleOf128 {
                width: 100,
                height: 50
            }
            .to_string(),
            "100x50: the game needs both sides a multiple of 128"
        );
        assert_eq!(
            ImageError::BiggerThanTheGameAllows {
                width: 2048,
                height: 2048
            }
            .to_string(),
            "2048x2048 is more than the game's 1024x768"
        );
    }

    #[test]
    fn reach_scene_and_overview_error_text_is_the_old_text() {
        assert_eq!(ReachError::Cancelled.to_string(), "cancelled");
        assert_eq!(ReachError::NoFloors.to_string(), "the map has no floors");
        assert_eq!(
            SceneError::NothingReachableFromSpawns.to_string(),
            "nothing is reachable from the spawns"
        );
        let cancelled = SceneError::from(ReachError::Cancelled);
        assert_eq!(cancelled.to_string(), "cancelled");
        assert!(cancelled.is_cancelled());
        assert!(!SceneError::NothingReachableFromSpawns.is_cancelled());
        assert_eq!(
            OverviewError::from(cancelled).to_string(),
            "cancelled",
            "a cancelled scene reads as it did when it was a String"
        );
        assert_eq!(
            OverviewError::from(LevelError::Truncated { at: 1 }).to_string(),
            "truncated at byte 1"
        );
    }

    #[test]
    fn files_error_text_is_the_old_text() {
        let e = FilesError::io(std::path::Path::new("a/b.txt"), io());
        assert_eq!(e.to_string(), "a/b.txt: disk full");
        assert!(e.source().is_some());
        assert_eq!(FilesError::RemoveEdits(io()).to_string(), "disk full");
        assert_eq!(
            FilesError::from(ImageError::PixelDataWrongSize).to_string(),
            "the pixel data is not the image's size"
        );
        let json = serde_json::from_str::<u8>("x").unwrap_err();
        let json_text = json.to_string();
        assert_eq!(FilesError::EditsNotJson(json).to_string(), json_text);
        use base64::Engine as _;
        let bad = base64::engine::general_purpose::STANDARD
            .decode(b"!")
            .unwrap_err();
        let bad_text = bad.to_string();
        assert_eq!(
            FilesError::DrawingIncomplete(bad).to_string(),
            format!("the drawing did not arrive whole: {bad_text}")
        );
    }
}
