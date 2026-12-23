A 3D game engine built in Rust with OpenGL.

## PLAY ON ITCH
https://terminatormunky.itch.io/fight-the-guys-demo

This is still a dev build so hit F a couple times if you want to leave free camera and go to 3rd person.
WASD moves your character, Left Mouse basic attack, Right Mouse block (doesn't actually mitigate damage yet), Q E are abilities.

## Windows Setup

### Prerequisites

1. **Install MSVC Toolchain**
   - Download and install [Visual Studio Build Tools 2022](https://my.visualstudio.com/Downloads?q=Visual%20Studio%202022)
   - Select "Desktop development with C++" workload

### Running
Run `cargo desktop` from the root directory.

## Specular highlights on models

Static and animated meshes can use the same optional maps. Place the PNGs beside
the mesh file and add the following entries alongside its diffuse texture.

```text
TEXTURE_DIFFUSE: psx_knight.png
TEXTURE_METALLIC: PSX_Knight_Metallic.png
TEXTURE_ROUGHNESS: PSX_Knight_Roughness.png
```

Use grayscale maps aligned with the diffuse UVs. The loader reads the red channel
as linear data. White metallic pixels tint highlights with the base color. Black
metallic pixels give a weak, neutral highlight. Darker roughness produces sharper,
stronger highlights, and white roughness removes them.

With only a metallic map, roughness defaults to 0.5. With only a roughness map,
the surface is nonmetallic. Omit both maps to keep diffuse-only lighting.

Optional mesh settings multiply the global ImGui controls for that model only.
Each defaults to 1.0. For example, to boost highlight brightness by 25% while
leaving the other controls unchanged, add these lines to the mesh file.

```text
MATERIAL_METALLIC: 1.0
MATERIAL_ROUGHNESS: 1.0
MATERIAL_SPECULAR: 1.25
MATERIAL_SHARPNESS: 1.0
```

Use nonnegative values. Metallic and roughness saturate at 1 after scaling.
The Blender exporters currently omit these settings and the two map references,
so preserve them when re-exporting a mesh.
