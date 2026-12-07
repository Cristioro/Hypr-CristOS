pub const TILE_WIDTH: i32 = 136;

pub struct Dimensions {
    pub width: i32,
    pub height: i32,
    pub columns: u32,
}

impl Dimensions {
    pub fn for_monitor(width: i32, height: i32) -> Self {
        let width = (width - 32).clamp(1, 760);
        let height = (height - 32).clamp(1, 600);
        Self {
            width,
            height,
            columns: ((width - 48) / TILE_WIDTH).max(1) as u32,
        }
    }
}

pub fn destination(selected: u32, count: u32, delta: i32) -> Option<u32> {
    let last = count.checked_sub(1)?;
    Some(selected.min(last).saturating_add_signed(delta).min(last))
}

#[cfg(test)]
mod tests {
    use super::{Dimensions, destination};

    #[test]
    fn fits_the_monitor_and_preserves_the_original_grid() {
        let full = Dimensions::for_monitor(1920, 1080);
        assert_eq!((full.width, full.height, full.columns), (760, 600, 5));
        let small = Dimensions::for_monitor(500, 460);
        assert_eq!((small.width, small.height, small.columns), (468, 428, 3));
    }

    #[test]
    fn arrows_are_clamped_to_existing_results() {
        assert_eq!(destination(0, 14, -5), Some(0));
        assert_eq!(destination(3, 14, 5), Some(8));
        assert_eq!(destination(11, 14, 5), Some(13));
        assert_eq!(destination(0, 0, 5), None);
    }
}
