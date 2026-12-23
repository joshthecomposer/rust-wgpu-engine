//! Rebuild Kenney's static obelisk with `cargo run --example export_obelisk`.
use glam::Vec3;
use image::{Rgb, RgbImage};
use std::{collections::HashMap, fmt::Write, fs, path::Path};

// Project every upright face into the same atlas in model units. The base
// spans 0.307 units and the pyramid starts at y = 0.79235 in the source.
fn stone(x: f32, y: f32) -> Rgb<u8> {
    let x = x.abs();
    let diamond = x + (y - 0.605).abs() * 0.48;
    let rune = (diamond - 0.047).abs() < 0.005
        || diamond < 0.017
        || (x < 0.004 && (0.21..0.76).contains(&y) && diamond > 0.047)
        || ((x - 0.029).abs() < 0.003 && (0.29..0.405).contains(&y))
        || ((y - 0.295 - x).abs() < 0.006 && x < 0.03);
    let color = if y > 0.793 {
        [100, 222, 255]
    } else if rune || (y - 0.145).abs() < 0.006 || (y - 0.765).abs() < 0.005 {
        [75, 215, 255]
    } else if y < 0.08 || (0.105..0.17).contains(&y) || (0.74..0.792).contains(&y) {
        [27, 35, 56]
    } else if y < 0.10 || (y - 0.44).abs() < 0.008 {
        [98, 79, 66]
    } else if y < 0.44 {
        [43, 51, 73]
    } else {
        [55, 68, 92]
    };
    Rgb(color)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Path::new("resources/models/static/Obelisk");
    fs::create_dir_all(dir)?;
    let mut positions: Vec<Vec3> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut vertices = String::new();
    let mut ids = HashMap::new();
    let mut indices = Vec::new();
    for line in include_str!("../resources/models/obj/statue_obelisk.obj").lines() {
        let mut fields = line.split_whitespace();
        match fields.next() {
            Some(kind @ ("v" | "vn")) => {
                let xyz = fields.map(str::parse).collect::<Result<Vec<f32>, _>>()?;
                let list = if kind == "v" {
                    &mut positions
                } else {
                    &mut normals
                };
                list.push(Vec3::from_slice(&xyz));
            }
            Some("f") => {
                let face = fields.collect::<Vec<_>>();
                assert_eq!(face.len(), 3, "Expected triangular OBJ faces");
                for corner in face {
                    let mut parts = corner.split('/');
                    let vi = parts.next().unwrap().parse::<usize>()? - 1;
                    let ni = parts.nth(1).unwrap().parse::<usize>()? - 1;
                    let next = ids.len();
                    let index = ids.entry((vi, ni)).or_insert_with(|| {
                        let p = positions[vi];
                        let n = normals[ni];
                        let across = if n.x.abs() > n.z.abs() { p.z } else { p.x };
                        let u = 0.5 + across / 0.32;
                        let v = (0.89 - p.y) / 0.90;
                        let [x, y, z] = (p * 4.0).to_array();
                        let [a, b, c] = n.to_array();
                        writeln!(vertices, "VERT:\n{x:.6} {y:.6} {z:.6}\n{a:.6} {b:.6} {c:.6}\n{u:.6} {v:.6}\nNone").unwrap();
                        next
                    });
                    indices.push(index.to_string());
                }
            }
            _ => {}
        }
    }
    let mesh = format!(
        "MESH_NAME: Obelisk\nTEXTURE_DIFFUSE: diff.png\nVERTEX_COUNT: {}\n{vertices}INDEX_COUNT: {}\n{}\n",
        ids.len(), indices.len(), indices.join(" ")
    );
    fs::write(dir.join("mesh.txt"), mesh)?;
    RgbImage::from_fn(128, 384, |i, j| {
        stone(
            ((i as f32 + 0.5) / 128.0 - 0.5) * 0.32,
            0.89 - (j as f32 + 0.5) / 384.0 * 0.90,
        )
    })
    .save(dir.join("diff.png"))?;
    Ok(())
}
