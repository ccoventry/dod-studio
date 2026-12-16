//! What Studio reads about the drive under each path given (#2014): whether
//! the drive is there (`disk::drive_is_there`), its volume key
//! (`disk::volume_key`, which tells a disk mounted in a folder apart from the
//! drive holding the folder) and its free space (`disk::get_available_bytes`).
//! Run it before and after a drive is unplugged or a disk mounted in a
//! folder is dismounted, to see what a running batch's drive watch sees.
//!
//!     cargo run -p native --example drive_probe -- D:\vhdmount\cap X:\cap

use native::sys::disk;
use std::path::Path;

fn main() {
    for arg in std::env::args().skip(1) {
        let path = Path::new(&arg);
        println!("{}", path.display());
        println!("  drive_is_there:      {}", disk::drive_is_there(path));
        println!("  volume_key:          {:?}", disk::volume_key(path));
        println!(
            "  get_available_bytes: {:?}",
            disk::get_available_bytes(path)
        );
    }
}
