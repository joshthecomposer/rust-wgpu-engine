use glam::Vec3;

/// Return the joint and reachable endpoint, preserving both segment lengths.
/// The pole direction selects the side of the chain on which the joint bends.
pub(super) fn solve(
    root: Vec3,
    joint: Vec3,
    end: Vec3,
    target: Vec3,
    pole: Vec3,
) -> Option<(Vec3, Vec3)> {
    let a = root.distance(joint);
    let b = joint.distance(end);
    let margin = a.min(b) * 0.001;
    if margin < 1e-7 {
        return None;
    }
    let axis = (target - root)
        .try_normalize()
        .or_else(|| (end - root).try_normalize())?;
    let distance = target
        .distance(root)
        .clamp((a - b).abs() + margin, a + b - margin);
    let along = (a * a - b * b + distance * distance) / (2.0 * distance);
    let height = (a * a - along * along).max(0.0).sqrt();
    let bend = (pole - axis * pole.dot(axis))
        .try_normalize()
        .unwrap_or_else(|| axis.any_orthonormal_vector());
    Some((root + along * axis + height * bend, root + distance * axis))
}
