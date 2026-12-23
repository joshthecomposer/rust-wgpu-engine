use glam::{vec3, Vec3, Vec4};

/// Three bands of real spherical harmonics, accumulated from the unfogged sky.
#[derive(Default)]
pub(super) struct Projection {
    sums: [Vec3; 9],
    weight: f32,
}

impl Projection {
    pub(super) fn add_face(&mut self, layer: usize, face: &image::RgbaImage) {
        // Diffuse light varies slowly. Bound startup work even for large skies.
        let size = face.width().min(128);
        for row in 0..size {
            for col in 0..size {
                let s = (col as f32 + 0.5) / size as f32;
                let t = (row as f32 + 0.5) / size as f32;
                let pixel = face.get_pixel(
                    (s * face.width() as f32) as u32,
                    (t * face.height() as f32) as u32,
                );
                let rgb = vec3(linear(pixel[0]), linear(pixel[1]), linear(pixel[2]));
                let u = 2.0 * s - 1.0;
                let v = 2.0 * t - 1.0;
                // Inverse cube lookup, including the Z flip in skybox.wgsl.
                let ray = match layer {
                    0 => vec3(1.0, -v, u),
                    1 => vec3(-1.0, -v, -u),
                    2 => vec3(u, 1.0, -v),
                    3 => vec3(u, -1.0, v),
                    4 => vec3(u, -v, -1.0),
                    5 => vec3(-u, -v, 1.0),
                    _ => unreachable!(),
                };
                let inv_len = ray.length_recip();
                let [x, y, z] = (ray * inv_len).to_array();
                // Relative solid angle of a cube texel shrinks toward the corners.
                let weight = inv_len * inv_len * inv_len;
                self.weight += weight;
                // Fold SH normalization and Lambert convolution (1, 2/3, 1/4)
                // into the projection. Keep basis order aligned with lighting.wgsl.
                let basis = [
                    1.0,
                    2.0 * x,
                    2.0 * y,
                    2.0 * z,
                    3.75 * x * y,
                    3.75 * y * z,
                    3.75 * z * x,
                    0.9375 * (x * x - y * y),
                    0.3125 * (3.0 * z * z - 1.0),
                ];
                for (sum, factor) in self.sums.iter_mut().zip(basis) {
                    *sum += rgb * (weight * factor);
                }
            }
        }
    }

    pub(super) fn finish(self) -> [Vec4; 9] {
        // LDR skies lack calibrated exposure. Match the old ambient luminance
        // at intensity 1, limiting gain on nearly black cubemaps.
        let mean = self.sums[0] / self.weight;
        let luminance = mean.dot(vec3(0.2126, 0.7152, 0.0722));
        let exposure = 0.13 / luminance.max(0.001);
        self.sums
            .map(|sum| (sum * (exposure / self.weight)).extend(0.0))
    }
}

fn linear(byte: u8) -> f32 {
    let c = byte as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
