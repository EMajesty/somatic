use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

/// 2D point or vector in physical millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2Mm {
    pub x: f32,
    pub y: f32,
}

impl Vec2Mm {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }

    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn rotate_deg(self, angle_deg: f32) -> Self {
        let rad = angle_deg.to_radians();
        let (s, c) = rad.sin_cos();
        Self {
            x: self.x * c - self.y * s,
            y: self.x * s + self.y * c,
        }
    }

    pub fn snap_to_grid(self, pitch_mm: f32) -> Self {
        if pitch_mm <= 0.0 {
            return self;
        }
        Self {
            x: (self.x / pitch_mm).round() * pitch_mm,
            y: (self.y / pitch_mm).round() * pitch_mm,
        }
    }
}

impl Add for Vec2Mm {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Vec2Mm {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineSegmentMm {
    pub start: Vec2Mm,
    pub end: Vec2Mm,
}

/// Axis-aligned bounding rectangle in physical millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectMm {
    pub min: Vec2Mm,
    pub max: Vec2Mm,
}

impl RectMm {
    pub fn from_center_size(center: Vec2Mm, width_mm: f32, height_mm: f32) -> Self {
        let hw = width_mm * 0.5;
        let hh = height_mm * 0.5;
        Self {
            min: Vec2Mm::new(center.x - hw, center.y - hh),
            max: Vec2Mm::new(center.x + hw, center.y + hh),
        }
    }

    pub fn from_two_points(a: Vec2Mm, b: Vec2Mm) -> Self {
        Self {
            min: Vec2Mm::new(a.x.min(b.x), a.y.min(b.y)),
            max: Vec2Mm::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    pub fn from_rotated_center_size(
        center: Vec2Mm,
        width_mm: f32,
        height_mm: f32,
        rotation_deg: f32,
    ) -> Self {
        let hw = width_mm * 0.5;
        let hh = height_mm * 0.5;
        let corners = [
            Vec2Mm::new(-hw, -hh).rotate_deg(rotation_deg) + center,
            Vec2Mm::new(hw, -hh).rotate_deg(rotation_deg) + center,
            Vec2Mm::new(hw, hh).rotate_deg(rotation_deg) + center,
            Vec2Mm::new(-hw, hh).rotate_deg(rotation_deg) + center,
        ];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for p in corners {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
        Self {
            min: Vec2Mm::new(min_x, min_y),
            max: Vec2Mm::new(max_x, max_y),
        }
    }

    pub fn width(&self) -> f32 {
        (self.max.x - self.min.x).max(0.0)
    }

    pub fn height(&self) -> f32 {
        (self.max.y - self.min.y).max(0.0)
    }

    pub fn center(&self) -> Vec2Mm {
        Vec2Mm::new(
            (self.min.x + self.max.x) * 0.5,
            (self.min.y + self.max.y) * 0.5,
        )
    }

    pub fn contains_point(&self, p: Vec2Mm) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    pub fn contains_rect(&self, other: &Self) -> bool {
        other.min.x >= self.min.x
            && other.min.y >= self.min.y
            && other.max.x <= self.max.x
            && other.max.y <= self.max.y
    }

    pub fn intersects(&self, other: &Self) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
    }

    pub fn shrink(&self, amount_mm: f32) -> Self {
        Self {
            min: Vec2Mm::new(self.min.x + amount_mm, self.min.y + amount_mm),
            max: Vec2Mm::new(self.max.x - amount_mm, self.max.y - amount_mm),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignMode {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistributeAxis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MountingHole {
    pub label: String,
    pub position_mm: Vec2Mm,
    pub diameter_mm: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnclosureSpec {
    pub width_mm: f32,
    pub height_mm: f32,
    pub corner_radius_mm: f32,
    pub material: String,
    pub mounting_holes: Vec<MountingHole>,
}

impl Default for EnclosureSpec {
    fn default() -> Self {
        let w = 250.0;
        let h = 130.0;
        let inset = 6.0;
        Self {
            width_mm: w,
            height_mm: h,
            corner_radius_mm: 4.0,
            material: "Anodized Aluminum 2.0mm".to_owned(),
            mounting_holes: vec![
                MountingHole {
                    label: "M3-TL".to_owned(),
                    position_mm: Vec2Mm::new(inset, inset),
                    diameter_mm: 3.2,
                },
                MountingHole {
                    label: "M3-TR".to_owned(),
                    position_mm: Vec2Mm::new(w - inset, inset),
                    diameter_mm: 3.2,
                },
                MountingHole {
                    label: "M3-BL".to_owned(),
                    position_mm: Vec2Mm::new(inset, h - inset),
                    diameter_mm: 3.2,
                },
                MountingHole {
                    label: "M3-BR".to_owned(),
                    position_mm: Vec2Mm::new(w - inset, h - inset),
                    diameter_mm: 3.2,
                },
            ],
        }
    }
}

impl EnclosureSpec {
    pub fn bounds(&self) -> RectMm {
        RectMm {
            min: Vec2Mm::ZERO,
            max: Vec2Mm::new(self.width_mm, self.height_mm),
        }
    }
}
