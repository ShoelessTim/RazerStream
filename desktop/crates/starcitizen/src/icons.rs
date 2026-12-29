//! Line icons for the keys, from the shapes in icons.txt.

use std::collections::HashMap;
use std::sync::OnceLock;

type Point = (f32, f32);

enum Shape {
    Line(Vec<Point>),
    Fill(Vec<Point>),
    Dot(Point, f32),
    Circle(Point, f32),
}

pub struct Icon(Vec<Shape>);

/// The icon called `name`, if there is one.
pub fn find(name: &str) -> Option<&'static Icon> {
    static ICONS: OnceLock<HashMap<&'static str, Icon>> = OnceLock::new();
    ICONS
        .get_or_init(|| {
            include_str!("icons.txt")
                .lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| l.split_once(':'))
                .map(|(name, shapes)| (name, parse(shapes).unwrap_or_else(|| panic!("icons.txt: {name}"))))
                .collect()
        })
        .get(name)
}

fn point(text: &str) -> Option<Point> {
    let (x, y) = text.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn parse(shapes: &str) -> Option<Icon> {
    let mut icon = vec![];
    for shape in shapes.split(';') {
        let words: Vec<&str> = shape.split_whitespace().collect();
        let number = |i: usize| words.get(i)?.parse::<f32>().ok();
        icon.push(match *words.first()? {
            "d" => Shape::Dot(point(words.get(1)?)?, number(2)?),
            "o" => Shape::Circle(point(words.get(1)?)?, number(2)?),
            "a" => {
                let ((x, y), r, from, to) = (point(words.get(1)?)?, number(2)?, number(3)?, number(4)?);
                let steps = ((to - from).abs() / 12.0).ceil().max(2.0) as usize;
                Shape::Line(
                    (0..=steps)
                        .map(|i| (from + (to - from) * i as f32 / steps as f32).to_radians())
                        .map(|a| (x + r * a.cos(), y + r * a.sin()))
                        .collect(),
                )
            }
            first => {
                let filled = first == "f";
                let closed = filled || words.last() == Some(&"z");
                let mut points =
                    words.iter().filter(|w| **w != "f" && **w != "z").map(|w| point(w)).collect::<Option<Vec<_>>>()?;
                if closed {
                    points.push(*points.first()?);
                }
                if filled {
                    Shape::Fill(points)
                } else {
                    Shape::Line(points)
                }
            }
        });
    }
    Some(Icon(icon))
}

impl Icon {
    /// How far a pixel is from the icon's ink; negative is inside it. The icon
    /// is `size` pixels across, centred on `centre`, with lines `width` wide.
    pub fn distance(&self, at: Point, centre: Point, size: f32, width: f32) -> f32 {
        let scale = size / 24.0;
        // Work on the icon's own grid, then scale the answer.
        let p = ((at.0 - centre.0) / scale + 12.0, (at.1 - centre.1) / scale + 12.0);
        let half = width / 2.0 / scale;
        let nearest = self.0.iter().map(|shape| match shape {
            Shape::Dot(c, r) => (p.0 - c.0).hypot(p.1 - c.1) - r,
            Shape::Circle(c, r) => ((p.0 - c.0).hypot(p.1 - c.1) - r).abs() - half,
            Shape::Line(points) => outline(points, p).abs() - half,
            Shape::Fill(points) => polygon(points, p),
        });
        nearest.fold(f32::MAX, f32::min) * scale
    }
}

/// Distance to the nearest of the lines joining `points`.
fn outline(points: &[Point], p: Point) -> f32 {
    points.windows(2).map(|w| segment(w[0], w[1], p)).fold(f32::MAX, f32::min)
}

fn segment(a: Point, b: Point, p: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// Distance to the edge of a closed shape; negative is inside. The last point
/// repeats the first.
pub fn polygon(points: &[Point], p: Point) -> f32 {
    let mut inside = false;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
    }
    let d = outline(points, p);
    if inside {
        -d
    } else {
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_loads_and_fits_its_grid() {
        assert!(find("gear").is_some() && find("nope").is_none());
        for line in include_str!("icons.txt").lines().filter(|l| !l.starts_with('#')) {
            let name = line.split(':').next().unwrap();
            let icon = find(name).unwrap();
            for shape in &icon.0 {
                let (points, r) = match shape {
                    Shape::Line(p) | Shape::Fill(p) => (p.clone(), 0.0),
                    Shape::Dot(c, r) | Shape::Circle(c, r) => (vec![*c], *r),
                };
                for (x, y) in points {
                    assert!(x - r >= 0.0 && x + r <= 24.0 && y - r >= 0.0 && y + r <= 24.0, "{name}: {x},{y}");
                }
            }
        }
    }

    #[test]
    fn distances_are_negative_inside() {
        let square = [(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0), (2.0, 2.0)];
        assert_eq!(polygon(&square, (5.0, 4.0)), -2.0);
        assert_eq!(polygon(&square, (10.0, 5.0)), 2.0);
    }
}
