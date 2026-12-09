//! Render While Capturing (#1489): which capture drive a clip records to
//! when it can't record to the one the plan gave it: it can never fit there,
//! the batch holds for its room, or that drive can't be read.
//!
//! Renders delete takes as the batch runs, so the room on each capture drive
//! changes clip by clip in ways the plan at batch start (#1480) can only
//! guess. When renders fell behind, the plan's drive filled and the batch
//! held while other drives sat nearly empty. The plan still says where a
//! clip goes while it fits there; only a clip that doesn't moves.
//!
//! Pure: the caller measures each drive, this picks.

/// One capture drive as the pick weighs it, for the clip after the one
/// recording now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DriveRoom {
    /// What the drive has free now.
    pub free_bytes: u64,
    /// What the clip needs there to start: its estimate, what the clip
    /// recording now still writes there, and the headroom the drive keeps
    /// (`capture_room::RoomInputs::needed_bytes`, the same figure the hold
    /// checks the clip's own drive by).
    pub needed_bytes: u64,
}

impl DriveRoom {
    /// The clip fits there now, as `capture_room::decide`'s `Continue`.
    pub fn fits(&self) -> bool {
        self.free_bytes >= self.needed_bytes
    }

    /// What the drive keeps free beyond the clip's needs.
    fn left(&self) -> u64 {
        self.free_bytes.saturating_sub(self.needed_bytes)
    }
}

/// The drive, an index into `drives`, the clip goes to.
///
/// `current`, the drive the clip is on now (the plan's, or one picked for it
/// before; `None` when it is none of `drives`), while the clip fits there: a
/// batch whose plan works records as planned. Else the drive with the most room left after the clip, the first
/// in `drives` order on a tie, so the next clips have the most room too and
/// the same free space always picks the same drive. `None` when the clip fits
/// on no drive: the batch then holds for `current` as it did before (#1444).
/// A drive whose room can't be read (`None`) is never picked.
pub fn pick_drive(current: Option<usize>, drives: &[Option<DriveRoom>]) -> Option<usize> {
    if let Some(current) = current
        && drives
            .get(current)
            .copied()
            .flatten()
            .is_some_and(|room| room.fits())
    {
        return Some(current);
    }
    drives
        .iter()
        .enumerate()
        .filter_map(|(i, room)| room.filter(DriveRoom::fits).map(|room| (i, room.left())))
        // `max_by_key` keeps the last of equals: reversed, it keeps the first.
        .rev()
        .max_by_key(|&(_, left)| left)
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn room(free: u64, needed: u64) -> Option<DriveRoom> {
        Some(DriveRoom {
            free_bytes: free * GB,
            needed_bytes: needed * GB,
        })
    }

    #[test]
    fn a_clip_that_fits_its_planned_drive_stays_there() {
        // Even with far more room elsewhere: the plan holds while it works.
        let drives = [room(200, 150), room(2000, 150)];
        assert_eq!(pick_drive(Some(0), &drives), Some(0));
    }

    #[test]
    fn a_clip_that_does_not_fit_goes_to_the_drive_with_the_most_room_left() {
        // #1489's shape: H: (0) short, the others with room.
        let drives = [
            room(120, 150),
            room(400, 150),
            room(900, 150),
            room(300, 150),
        ];
        assert_eq!(pick_drive(Some(0), &drives), Some(2));
    }

    #[test]
    fn equal_room_picks_the_first_drive_in_folder_order() {
        let drives = [room(100, 150), room(500, 150), room(500, 150)];
        assert_eq!(pick_drive(Some(0), &drives), Some(1));
    }

    #[test]
    fn room_is_counted_after_each_drives_own_needs() {
        // The second drive has more free, but the clip recording now writes
        // there too, so it is left with less.
        let drives = [room(100, 150), room(600, 450), room(400, 150)];
        assert_eq!(pick_drive(Some(0), &drives), Some(2));
    }

    #[test]
    fn exactly_enough_fits() {
        let drives = [room(149, 150), room(150, 150)];
        assert_eq!(pick_drive(Some(0), &drives), Some(1));
    }

    #[test]
    fn no_drive_with_room_picks_none() {
        let drives = [room(100, 150), room(140, 150)];
        assert_eq!(pick_drive(Some(0), &drives), None);
    }

    #[test]
    fn a_drive_that_cannot_be_read_is_never_picked() {
        let drives = [room(100, 150), None, room(200, 150)];
        assert_eq!(pick_drive(Some(0), &drives), Some(2));
        assert_eq!(pick_drive(Some(1), &drives), Some(2));
        assert_eq!(pick_drive(Some(0), &[room(100, 150), None]), None);
    }

    #[test]
    fn a_clip_on_none_of_the_drives_picks_from_them_all() {
        assert_eq!(pick_drive(None, &[room(100, 150), room(300, 150)]), Some(1));
        assert_eq!(pick_drive(None, &[room(100, 150)]), None);
    }
}
