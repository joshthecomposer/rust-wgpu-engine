"""Set BEVY_GAME_DIR to the destination project before running Blender.
Run Blender --background --factory-startup --python-exit-code 1 --python scripts/export_models.py.
Static assets only. Animated meshes are managed by characters.py.
"""
import json
import re
import struct
import zlib
import os
from pathlib import Path

import bpy
import numpy as np

GAME = Path(os.environ["BEVY_GAME_DIR"]).expanduser().resolve()
if not (GAME / "Cargo.toml").is_file():
    raise ValueError("Set BEVY_GAME_DIR to the Bevy project directory")
SRC = Path(__file__).resolve().parents[1]
OUT = GAME / "assets/models"


def config(name):
    return json.loads((SRC / "config" / (name + ".json")).read_text())


def selected():
    refs = {}

    def include(key, reason):
        refs.setdefault(key, set()).add(reason)

    for entity in config("world_data")["entities"]:
        include(entity["entity_type"], "world")
    for group in ("weapon_pools_config", "weapon_anim_map"):
        for weapon in config(group)["weapon_types"]:
            include(weapon, group)
    for wave in config("round_data")["rounds"]:
        for key in wave.get("unarmed", []) + wave.get("weapons", []):
            include(key, "rounds")
    profiles = (SRC / "src/state_machines/enemy/mod.rs").read_text()
    for key in re.findall(r'entity_type:\s*"([^"]+)"', profiles):
        include(key, "enemy profile")
    if '"SphereProjectile"' in (SRC / "src/entity_manager.rs").read_text():
        include("SphereProjectile", "projectile")
    include("Peasant1", "animation preview")
    return refs


def packed_map(metal, rough):
    # glTF stores roughness in green and metallic in blue, both linear.
    def channel(path):
        image = bpy.data.images.load(str(path), check_existing=False)
        image.colorspace_settings.name = "Non-Color"
        w, h = image.size
        pixels = np.empty(w*h*4, dtype=np.float32)
        image.pixels.foreach_get(pixels)
        bpy.data.images.remove(image)
        return np.rint(pixels.reshape(h, w, 4)[::-1, :, 0]*255).astype('u1')

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    m, r = channel(metal), channel(rough)
    h, w = m.shape
    rows = np.zeros((h, 1 + 3*w), dtype='u1')
    rows[:, 1::3], rows[:, 2::3], rows[:, 3::3] = 255, r, m
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">2I5B", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows.tobytes())) + chunk(b"IEND", b""))


class GLB:
    def __init__(self, name):
        self.data = bytearray()
        self.doc = dict(asset=dict(version="2.0", generator="WiseModel to GLB"),
                        scene=0, scenes=[dict(name=name, nodes=[0])],
                        nodes=[dict(name=name, children=[1]), dict(name=name+"_mesh", mesh=0)],
                        accessors=[], bufferViews=[], textures=[], images=[])

    def view(self, data):
        views = self.doc["bufferViews"]
        views.append(dict(buffer=0, byteOffset=len(self.data), byteLength=len(data)))
        self.data.extend(data)
        self.data.extend(bytes(-len(self.data) % 4))
        return len(views)-1

    def accessor(self, values, dtype="<f4", bounds=False):
        a = np.ascontiguousarray(values, dtype=dtype).reshape(len(values), -1)
        assert np.isfinite(a).all()
        acc = dict(bufferView=self.view(a.tobytes()), count=len(a),
                   componentType={"<f4":5126, "<u2":5123, "<u4":5125}[dtype],
                   type={1:"SCALAR", 2:"VEC2", 3:"VEC3", 4:"VEC4", 16:"MAT4"}[a.shape[1]])
        if bounds:
            acc.update(min=a.min(axis=0).tolist(), max=a.max(axis=0).tolist())
        self.doc["accessors"].append(acc)
        return len(self.doc["accessors"])-1

    def texture(self, data):
        assert data.startswith(b"\x89PNG")
        i = len(self.doc["images"])
        self.doc["images"].append(dict(bufferView=self.view(data), mimeType="image/png"))
        self.doc["textures"].append(dict(source=i, sampler=0))
        return dict(index=i)

    def write(self, path):
        self.doc["buffers"] = [dict(byteLength=len(self.data))]
        header = json.dumps(self.doc, separators=(",", ":"), allow_nan=False).encode()
        header += b" " * (-len(header) % 4)
        path.write_bytes(struct.pack("<4sIII4s", b"glTF", 2, 28+len(header)+len(self.data),
                                    len(header), b"JSON") + header +
                         struct.pack("<I4s", len(self.data), b"BIN\0") + self.data)


def normalize(a):
    lengths = np.linalg.norm(a, axis=-1, keepdims=True)
    assert (lengths > 0).all()
    return a / lengths


def export(name, entity):
    file = SRC / entity["mesh_path"]
    text = file.read_text()
    glb = GLB(name)
    root = glb.doc["nodes"][0]
    root.update(scale=entity["scale_correction"], rotation=normalize(np.array(entity["rot_correction"])).tolist())
    if "BONE_NAME:" in text:
        raise ValueError(f"{name}: use scripts/characters.py for animated models")
    vertices = []
    for vertex in text.split("VERT:\n")[1:]:
        lines = vertex.splitlines()
        vertices.append(np.fromstring(" ".join(lines[:3]), sep=" "))
    v = np.asarray(vertices)
    assert v.shape == (int(re.search(r"VERTEX_COUNT: (\d+)", text)[1]), 8)
    idx = re.search(r"INDEX_COUNT: (\d+)\s+([\d\s]+)", text)
    indices = np.fromstring(idx[2], dtype=int, sep=" ")
    assert len(indices) == int(idx[1]) and len(indices)%3 == 0 and 0 <= indices.min() <= indices.max() < len(v)
    attrs = dict(POSITION=glb.accessor(v[:, :3], bounds=True),
                 NORMAL=glb.accessor(normalize(v[:, 3:6])), TEXCOORD_0=glb.accessor(v[:, 6:]))
    glb.doc["meshes"] = [dict(name=name, primitives=[dict(attributes=attrs, material=0,
                                                        indices=glb.accessor(indices, "<u4"))])]
    maps = {}
    for kind, path in re.findall(r"TEXTURE_(DIFFUSE|METALLIC|ROUGHNESS): (.+)", text):
        maps[kind] = (SRC if path.startswith("resources/") else file.parent) / path
    crisp = "TEXTURE_PROFILE: DecalCrisp" in text
    glb.doc["samplers"] = [dict(magFilter=9728, minFilter=9728) if crisp else dict(magFilter=9729, minFilter=9729)]
    pbr = dict(baseColorTexture=glb.texture(maps["DIFFUSE"].read_bytes()), metallicFactor=0.0)
    if "METALLIC" in maps:
        pbr.update(metallicFactor=1.0, metallicRoughnessTexture=glb.texture(packed_map(maps["METALLIC"], maps["ROUGHNESS"])))
    material = dict(name=name, pbrMetallicRoughness=pbr)
    if "alpha" in maps["DIFFUSE"].name.lower():
        material.update(alphaMode="MASK", doubleSided=True)
    glb.doc["materials"] = [material]
    glb.write(OUT / (name+".glb"))
    return dict(source=entity["mesh_path"], scene="models/"+name+".glb#Scene0",
                triangles=len(indices)//3, bones=0,
                clips=[], item_bones={})


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    entities = config("entity_config")["entity_types"]
    existing = json.loads((OUT / "manifest.json").read_text())
    manifest = {k: v for k, v in existing.items() if v["source"].endswith(".blend")}
    for name, reasons in sorted(selected().items()):
        if name in manifest:
            continue
        entity = entities[name]
        if entity["mesh_path"]:
            print("Exporting", name, flush=True)
            manifest[name] = dict(export(name, entity), references=sorted(reasons))
    (OUT / "manifest.json").write_text(json.dumps(manifest, indent=2)+"\n")
    print("Exported", len(manifest), "models")


if __name__ == "__main__":
    main()
