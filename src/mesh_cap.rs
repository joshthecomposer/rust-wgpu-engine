//! Geometry-only caps for independent, directed boundary loops.
use glam::Vec3;
use std::collections::HashMap;

// Position identity joins vertices split at UV or normal seams. Callers must
// compute shared intersections consistently, including on reversed edges.
fn key(p: Vec3) -> [u32; 3] {
    p.to_array().map(|x| if x == 0.0 { 0 } else { x.to_bits() })
}

#[derive(Default)]
struct Junction {
    incoming: usize,
    outgoing: usize,
    next: Vec3,
    visited: bool,
}

/// Emit triangles wound like the supplied edges. Each loop is a separate
/// disk (no holes). Skip open, branching or unsuitable components intact.
pub fn triangle_fans(edges: &[[Vec3; 2]]) -> Vec<[Vec3; 3]> {
    let mut nodes = HashMap::<_, Junction>::new();
    for &[a, b] in edges {
        let node = nodes.entry(key(a)).or_default();
        node.outgoing += 1;
        node.next = b;
        nodes.entry(key(b)).or_default().incoming += 1;
    }

    let mut triangles = Vec::new();
    let mut ring = Vec::new();
    for &[start, _] in edges {
        ring.clear();
        let mut p = start;
        loop {
            let node = nodes.get_mut(&key(p)).unwrap();
            if node.visited || node.incoming != 1 || node.outgoing != 1 || !p.is_finite() {
                break;
            }
            node.visited = true;
            ring.push(p);
            p = node.next;
            if p == start {
                if let Some(center) = fan_center(&ring) {
                    triangles.extend(pairs(&ring).map(|(a, b)| [center, a, b]));
                }
                break;
            }
        }
    }
    triangles
}

fn pairs(ring: &[Vec3]) -> impl Iterator<Item = (Vec3, Vec3)> + '_ {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
}

fn fan_center(ring: &[Vec3]) -> Option<Vec3> {
    if ring.len() < 3 {
        return None;
    }
    let origin = ring[0];
    let center = origin + ring.iter().map(|&p| p - origin).sum::<Vec3>() / ring.len() as f32;
    let area = pairs(ring)
        .map(|(a, b)| (a - center).cross(b - center))
        .sum::<Vec3>();
    let normal = area.try_normalize()?;

    // A skin-weight cut can be uneven. In projection onto the average
    // plane, require every wedge to advance and the loop to turn exactly
    // once. This also rejects stars that wind around the center twice.
    let mut turn = 0.0;
    for (a, b) in pairs(ring) {
        let u = (a - center).reject_from_normalized(normal);
        let v = (b - center).reject_from_normalized(normal);
        let cross = u.cross(v).dot(normal);
        if cross <= area.length() * 1e-7 {
            return None;
        }
        turn += cross.atan2(u.dot(v));
    }
    ((turn - std::f32::consts::TAU).abs() < 0.001).then_some(center)
}
