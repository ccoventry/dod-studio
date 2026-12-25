//! The game's map files: the BSP reader, a demo's map reference and whether
//! the map is installed, downloading a missing one (#604), the WAD files a
//! map needs (#1592), Studio's own library of map builds, put in place for the
//! demos that need them (#1547), and what a bullet went through (#621).

#[cfg(test)]
mod box_map;
pub mod bsp;
pub mod bsp_entities;
pub mod build_library;
pub mod build_placement;
pub mod build_plan;
pub mod crossing;
pub mod map_check;
pub mod map_fetch;
pub mod map_wads;
pub mod player_origins;
pub mod wad_fetch;
pub mod wall_check;

pub use map_check::{MapReference, MapStatus, check_demo, map_reference};

pub use map_fetch::{DEFAULT_MIRROR, FetchMapError, FetchOutcome, fetch_map, map_url};
