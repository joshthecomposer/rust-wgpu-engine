use super::skellington::Bone;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Other,
    Pelvis,
    Spine,
    Neck,
    Head,
    Shoulder,
    UpperArm,
    Forearm,
    Hand,
    Thigh,
    Calf,
    Foot,
    Helper,
}

#[derive(Clone, Copy, Debug)]
pub struct LegChain {
    pub ids: [usize; 3],
    pub sole_height: f32,
}

/// Immutable, indexed by skinning ID. Missing chains disable only the corresponding feature.
#[derive(Debug, Default)]
pub struct HumanoidRig {
    roles: Vec<Role>,
    pub pelvis: Option<usize>,
    pub legs: Option<[LegChain; 2]>,
    pub spine: Vec<usize>,
}

impl HumanoidRig {
    pub fn resolve(root: &Bone) -> Self {
        let mut rig = Self::default();
        rig.visit(root);
        let Some(pelvis) = find_pelvis(root, &rig) else {
            return rig;
        };
        rig.pelvis = Some(pelvis.id);
        rig.roles[pelvis.id] = Role::Pelvis;
        let mut parent = pelvis;
        while let Some(next) = parent.children.iter().find(|c| rig.role(c) == Role::Spine) {
            rig.spine.push(next.id);
            parent = next;
        }
        if let [Some(left), Some(right)] = ["left", "right"].map(|side| rig.leg(pelvis, side)) {
            rig.legs = Some([left, right]);
        }
        rig
    }

    fn visit(&mut self, bone: &Bone) {
        if self.roles.len() <= bone.id {
            self.roles.resize(bone.id + 1, Role::Other);
        }
        self.roles[bone.id] = classify(&normalized(bone));
        for child in &bone.children {
            self.visit(child);
        }
    }

    pub fn role(&self, bone: &Bone) -> Role {
        self.roles[bone.id]
    }

    fn leg(&self, pelvis: &Bone, side: &str) -> Option<LegChain> {
        let thigh = pelvis.children.iter().find(|b| {
            let name = normalized(b);
            self.role(b) == Role::Thigh && (name.starts_with(side) || name.ends_with(&side[..1]))
        })?;
        let calf = thigh.children.iter().find(|b| self.role(b) == Role::Calf)?;
        let foot = calf.children.iter().find(|b| self.role(b) == Role::Foot)?;
        Some(LegChain {
            ids: [thigh.id, calf.id, foot.id],
            sole_height: foot.offset.inverse().w_axis.y,
        })
    }
}

fn find_pelvis<'a>(bone: &'a Bone, rig: &HumanoidRig) -> Option<&'a Bone> {
    if rig.role(bone) == Role::Pelvis
        || bone
            .children
            .iter()
            .filter(|b| rig.role(b) == Role::Thigh)
            .count()
            == 2
    {
        return Some(bone);
    }
    bone.children.iter().find_map(|b| find_pelvis(b, rig))
}

fn normalized(bone: &Bone) -> String {
    bone.name
        .rsplit(':')
        .next()
        .unwrap()
        .to_ascii_lowercase()
        .replace(['_', '-', ' '], "")
}

fn classify(name: &str) -> Role {
    use Role::*;
    if [
        "toe",
        "weapon",
        "weapanchor",
        "rope",
        "twist",
        "finger",
        "thumb",
        "socket",
        "handindex",
        "handmiddle",
        "handring",
        "handpinky",
    ]
    .iter()
    .any(|s| name.contains(s))
    {
        return Helper;
    }
    let part = name
        .strip_prefix("left")
        .or_else(|| name.strip_prefix("right"))
        .unwrap_or(name);
    match part {
        "hips" | "pelvis" => Pelvis,
        "head" => Head,
        "arm" => UpperArm,
        s if s.starts_with("spine") => Spine,
        s if s.starts_with("neck") => Neck,
        s if s.starts_with("clavicle") || s.starts_with("shoulder") => Shoulder,
        s if s.starts_with("upperarm") => UpperArm,
        s if s.starts_with("lowerarm") || s.starts_with("forearm") => Forearm,
        s if s.starts_with("hand") => Hand,
        s if s.starts_with("thigh") || s.starts_with("upleg") => Thigh,
        s if s.starts_with("calf") || s.starts_with("leg") => Calf,
        s if s.starts_with("foot") => Foot,
        _ => Other,
    }
}
