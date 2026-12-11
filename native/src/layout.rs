use serde::{Deserialize, Serialize};

pub const GAP: f32 = 12.0;
pub const TASK_WIDTH: f32 = 220.0;
pub const TASK_MIN_HEIGHT: f32 = 68.0;
pub const NODE_WIDTH: f32 = 210.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn intersects(self, other: Self) -> bool {
        self.x < other.x + other.w
            && self.x + self.w > other.x
            && self.y < other.y + other.h
            && self.y + self.h > other.y
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
}

/// 从期望位置向下寻找不压住任何卡片的空位。宽度不足时逐行下移。
pub fn find_free_rect(mut desired: Rect, occupied: &[Rect], max_width: f32, top: f32) -> Rect {
    desired.w = desired.w.max(80.0);
    desired.h = desired.h.max(32.0);
    desired.x = desired
        .x
        .clamp(16.0, (max_width - desired.w - 16.0).max(16.0));
    desired.y = desired.y.max(top);
    for _ in 0..occupied.len().saturating_add(2) * 64 {
        let hits: Vec<Rect> = occupied
            .iter()
            .copied()
            .filter(|r| desired.intersects(*r))
            .collect();
        if hits.is_empty() {
            return desired;
        }
        let next_x = desired.x + desired.w + GAP;
        if next_x + desired.w + 16.0 <= max_width {
            desired.x = next_x;
        } else {
            desired.x = 16.0;
            desired.y = hits.iter().map(|r| r.bottom()).fold(desired.y, f32::max) + GAP;
        }
    }
    desired
}

pub fn grid_positions(
    count: usize,
    origin: (f32, f32),
    cell: (f32, f32),
    columns: usize,
) -> Vec<(f32, f32)> {
    let columns = columns.max(1);
    (0..count)
        .map(|i| {
            (
                origin.0 + (i % columns) as f32 * (cell.0 + GAP),
                origin.1 + (i / columns) as f32 * (cell.1 + GAP),
            )
        })
        .collect()
}

pub fn fit_view(bounds: Option<Rect>, viewport: (f32, f32)) -> (f32, f32, f32) {
    let Some(b) = bounds else {
        return (40.0, 40.0, 1.0);
    };
    let zoom = ((viewport.0 - 80.0) / b.w.max(1.0))
        .min((viewport.1 - 80.0) / b.h.max(1.0))
        .clamp(0.2, 2.0);
    (40.0 - b.x * zoom, 40.0 - b.y * zoom, zoom)
}

pub fn clamp_zoom(zoom: f32) -> f32 {
    zoom.clamp(0.2, 3.0)
}
pub fn clamp_mind_font(size: i64) -> i64 {
    size.clamp(10, 28)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BigGroup {
    pub id: String,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub group_ids: Vec<String>,
    #[serde(default)]
    pub columns: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_rect_never_overlaps_and_stays_in_bounds() {
        let occupied = vec![Rect {
            x: 20.0,
            y: 100.0,
            w: 220.0,
            h: 100.0,
        }];
        let r = find_free_rect(
            Rect {
                x: 20.0,
                y: 100.0,
                w: 220.0,
                h: 100.0,
            },
            &occupied,
            1000.0,
            80.0,
        );
        assert!(!r.intersects(occupied[0]));
        assert!(r.x >= 16.0 && r.right() <= 984.0);
    }

    #[test]
    fn narrow_canvas_pushes_down_instead_of_overlapping() {
        let a = Rect {
            x: 16.0,
            y: 100.0,
            w: 220.0,
            h: 68.0,
        };
        let r = find_free_rect(a, &[a], 260.0, 0.0);
        assert!(!r.intersects(a));
        assert!(r.y >= a.bottom() + GAP);
    }

    #[test]
    fn fit_empty_and_content_view() {
        assert_eq!(fit_view(None, (800.0, 600.0)), (40.0, 40.0, 1.0));
        let (_, _, zoom) = fit_view(
            Some(Rect {
                x: 0.0,
                y: 0.0,
                w: 2000.0,
                h: 100.0,
            }),
            (800.0, 600.0),
        );
        assert!(zoom > 0.0 && zoom < 1.0);
    }

    #[test]
    fn mind_font_is_clamped() {
        assert_eq!(clamp_mind_font(2), 10);
        assert_eq!(clamp_mind_font(40), 28);
    }
}
