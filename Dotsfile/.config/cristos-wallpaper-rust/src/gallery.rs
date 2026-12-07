pub struct Layout {
    pub viewport: f64,
    pub height: f64,
    pub tile_width: f64,
    pub shear: f64,
    pub step: f64,
    leading: f64,
    trailing: f64,
    count: usize,
}

impl Layout {
    pub fn new(width: i32, height: i32, visible: usize, shear: f64, count: usize) -> Self {
        let viewport = f64::from(width);
        let height = f64::from(height);
        let tile_width = (viewport / visible.max(1) as f64 - 10.0).max(16.0);
        Self {
            viewport,
            height,
            tile_width,
            shear,
            step: tile_width + 4.0,
            leading: (-shear * height).max(0.0),
            trailing: (shear * height).max(0.0),
            count,
        }
    }

    pub fn max_scroll(&self) -> f64 {
        (self.leading + self.count as f64 * self.step - 4.0 + self.trailing - self.viewport)
            .max(0.0)
    }

    pub fn clip_offset(&self, offset: f64) -> f64 {
        offset.clamp(0.0, self.max_scroll())
    }

    pub fn tile_x(&self, index: usize) -> f64 {
        self.leading + index as f64 * self.step
    }

    pub fn centered(&self, index: usize) -> f64 {
        self.clip_offset(self.tile_x(index) + (self.tile_width - self.viewport) / 2.0)
    }

    pub fn show(&self, index: usize, offset: f64) -> f64 {
        let left = self.tile_x(index) - self.leading;
        let right = self.tile_x(index) + self.tile_width + self.trailing;
        self.clip_offset(if left < offset {
            left
        } else if right > offset + self.viewport {
            right - self.viewport
        } else {
            offset
        })
    }

    pub fn hit(&self, x: f64, y: f64, offset: f64) -> Option<usize> {
        if !(0.0..self.height).contains(&y) {
            return None;
        }
        let position = x + offset - self.leading - self.shear * y;
        if position < 0.0 || position % self.step >= self.tile_width {
            return None;
        }
        let index = (position / self.step) as usize;
        (index < self.count).then_some(index)
    }

    pub fn visible(&self, offset: f64) -> std::ops::Range<usize> {
        let first = (((offset - self.leading - self.trailing) / self.step)
            .floor()
            .max(0.0) as usize)
            .min(self.count);
        let after = ((((offset + self.viewport) / self.step).ceil() as usize) + 1).min(self.count);
        first..after
    }
}

pub fn selection(index: usize, delta: isize, count: usize, wrap: bool) -> usize {
    if count == 0 {
        return 0;
    }
    if wrap {
        (index as isize + delta).rem_euclid(count as isize) as usize
    } else {
        index.saturating_add_signed(delta).min(count - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, selection};

    #[test]
    fn click_follows_the_slanted_tile_and_skips_its_gap() {
        let layout = Layout::new(1920, 500, 7, -0.25, 20);
        let x = layout.tile_x(3);
        assert_eq!(layout.hit(x + 10.0, 0.0, 0.0), Some(3));
        assert_eq!(layout.hit(x - 100.0 + 10.0, 400.0, 0.0), Some(3));
        assert_eq!(layout.hit(x + layout.tile_width + 2.0, 0.0, 0.0), None);
    }

    #[test]
    fn current_selection_is_centered_and_extremes_are_clamped() {
        let layout = Layout::new(1920, 500, 7, -0.25, 20);
        let offset = layout.centered(10);
        let center = layout.tile_x(10) + layout.tile_width / 2.0 - offset;
        assert!((center - 960.0).abs() < 0.01);
        assert_eq!(layout.centered(0), 0.0);
        assert_eq!(layout.centered(19), layout.max_scroll());
    }

    #[test]
    fn arrows_stop_at_the_edge_and_tab_wraps() {
        assert_eq!(selection(0, -1, 7, false), 0);
        assert_eq!(selection(6, 1, 7, false), 6);
        assert_eq!(selection(6, 1, 7, true), 0);
        assert_eq!(selection(0, -1, 7, true), 6);
        assert_eq!(selection(0, 1, 0, true), 0);
    }

    #[test]
    fn wheel_scrolls_but_does_not_pass_the_edges() {
        let layout = Layout::new(1920, 500, 7, -0.25, 20);
        assert_eq!(layout.clip_offset(-250.0), 0.0);
        assert_eq!(layout.clip_offset(250.0), 250.0);
        assert_eq!(layout.clip_offset(f64::MAX), layout.max_scroll());
    }
}
