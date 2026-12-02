use anyhow::{Result, ensure};
use caudex_core::{Point, StrokePoint};

pub const TILE_SIZE: f64 = 1024.0;
const MAX_INTERVALS: usize = 32_768;
pub type TileCoord = (i32, i32);

pub fn coord([x, y]: Point) -> TileCoord {
    (
        (x / TILE_SIZE).floor() as i32,
        (y / TILE_SIZE).floor() as i32,
    )
}

pub fn origin((x, y): TileCoord) -> Point {
    [f64::from(x) * TILE_SIZE, f64::from(y) * TILE_SIZE]
}

pub struct Segment {
    pub tile: TileCoord,
    pub points: Vec<StrokePoint>,
}

/// Split each line segment at every grid intersection. Using the interval
/// midpoint gives a single owner even when the line runs along a grid edge.
pub fn split(points: &[StrokePoint]) -> Result<Vec<Segment>> {
    let Some(first) = points.first() else {
        return Ok(Vec::new());
    };
    if points.len() == 1 {
        return Ok(vec![Segment {
            tile: coord(first.position),
            points: vec![*first],
        }]);
    }

    let mut segments: Vec<Segment> = Vec::new();
    let mut cuts = Vec::new();
    for pair in points.windows(2) {
        let a = pair[0];
        let b = pair[1];
        cuts.clear();
        cuts.extend([0.0, 1.0]);
        for axis in 0..2 {
            let start = a.position[axis];
            let end = b.position[axis];
            let first_edge = (start.min(end) / TILE_SIZE).floor() as i32 + 1;
            let last_edge = (start.max(end) / TILE_SIZE).floor() as i32;
            for edge in first_edge..=last_edge {
                let fraction = (f64::from(edge) * TILE_SIZE - start) / (end - start);
                if fraction > 0.0 && fraction < 1.0 {
                    cuts.push(fraction);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() <= 1.0e-12);
        for interval in cuts.windows(2) {
            let start = interval[0];
            let end = interval[1];
            let tile = coord(interpolate(a, b, start.midpoint(end)).position);
            let endpoint = boundary_point(a, b, end);
            if let Some(segment) = segments.last_mut().filter(|segment| segment.tile == tile) {
                segment.points.push(endpoint);
            } else {
                ensure!(
                    segments.len() < MAX_INTERVALS,
                    "stroke crosses too many canvas tiles"
                );
                segments.push(Segment {
                    tile,
                    points: vec![boundary_point(a, b, start), endpoint],
                });
            }
        }
    }
    Ok(segments)
}

fn boundary_point(a: StrokePoint, b: StrokePoint, fraction: f64) -> StrokePoint {
    let mut point = interpolate(a, b, fraction);
    if fraction > 0.0 && fraction < 1.0 {
        for coordinate in &mut point.position {
            let edge = (*coordinate / TILE_SIZE).round() * TILE_SIZE;
            let tolerance = coordinate.abs().max(TILE_SIZE) * f64::EPSILON * 4.0;
            if (*coordinate - edge).abs() <= tolerance {
                *coordinate = edge;
            }
        }
    }
    point
}

fn interpolate(a: StrokePoint, b: StrokePoint, fraction: f64) -> StrokePoint {
    if fraction == 0.0 {
        return a;
    }
    if fraction == 1.0 {
        return b;
    }
    let lerp = |a: f64, b: f64| (b - a).mul_add(fraction, a);
    StrokePoint {
        position: [
            lerp(a.position[0], b.position[0]),
            lerp(a.position[1], b.position[1]),
        ],
        // SpeedyNote treats a missing pressure as 1.0. Use this only when
        // constructing a boundary sample from mixed known and missing values.
        pressure: match (a.pressure, b.pressure) {
            (None, None) => None,
            (a, b) => Some(lerp(a.unwrap_or(1.0), b.unwrap_or(1.0))),
        },
        raw_pressure: None,
        timestamp_ms: a
            .timestamp_ms
            .zip(b.timestamp_ms)
            .map(|(a, b)| lerp(a as f64, b as f64).round() as i64),
        tilt: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f64, y: f64, pressure: Option<f64>) -> StrokePoint {
        StrokePoint {
            position: [x, y],
            pressure,
            raw_pressure: None,
            timestamp_ms: None,
            tilt: None,
        }
    }

    #[test]
    fn diagonal_crosses_negative_and_intermediate_tiles_without_copying_edges() -> Result<()> {
        let points = [
            point(-1025.0, -1025.0, Some(0.0)),
            point(2049.0, 2049.0, Some(1.0)),
        ];
        let parts = split(&points)?;
        assert_eq!(
            parts.iter().map(|p| p.tile).collect::<Vec<_>>(),
            [(-2, -2), (-1, -1), (0, 0), (1, 1), (2, 2),]
        );
        assert_eq!(parts[0].points[0], points[0]);
        assert_eq!(parts[4].points[1], points[1]);
        for pair in parts.windows(2) {
            assert_eq!(pair[0].points.last(), pair[1].points.first());
            assert!(pair[0].points[1].pressure > pair[0].points[0].pressure);
        }
        Ok(())
    }

    #[test]
    fn keeps_a_dot_and_does_not_create_a_zero_length_boundary_tile() -> Result<()> {
        let dot = point(0.0, 1024.0, None);
        assert_eq!(split(&[dot])?[0].tile, (0, 1));
        let parts = split(&[dot, point(-500.0, 1024.0, None)])?;
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].tile, (-1, 1));
        assert!(parts[0].points.iter().all(|point| point.pressure.is_none()));
        Ok(())
    }
}
