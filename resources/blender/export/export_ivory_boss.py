"""Run with Blender -b base_male_IK_001_Ivory8_Spread.blend -P export_ivory_boss.py."""
from pathlib import Path
import math

import bpy
from mathutils import Matrix, Vector

scene = bpy.context.scene
rig = scene.objects["RIG_CONTROL"]
out = Path(__file__).resolve().parents[2] / "models/animated/Boss1/ivory.txt"
# Match the engine's sphere and glow anchors (+/-0.32, 16.465, -0.96)
# to the eye sockets in the standing mesh, with the origin between the ankles.
units = 16.465 / 1.704
origin = Vector((0, -0.068, 0))
axes = Matrix.Rotation(-math.pi / 2, 3, "X")
branches = {"High": 67, "Low": 74, "Base": 69}
bones = [b for b in rig.data.bones if not b.name.startswith("IK_")]
ids = {b.name: i for i, b in enumerate(bones)}
parents = {}
for b in bones:
    parent = b.parent
    if b.name.startswith("SRC_foot"):
        # Bake the IK result under its calf instead of exporting the controller.
        parent = rig.data.bones["SRC_calf_" + b.name[-1]]
    parents[b.name] = parent.name if parent else None


def point(v):
    return axes @ (v - origin) * units


def transform(m):
    result = (axes @ m.to_3x3()).to_4x4()
    result.translation = point(m.translation)
    return result


def numbers(values):
    return " ".join(f"{v:.7g}" for v in values)


rest = {b.name: transform(b.matrix_local) for b in bones}


def write_frame(file, index, time, pose):
    print(f"KEYFRAME: {index}\nTIMESTAMP: {time:.7f}", file=file)
    for b in bones:
        parent = parents[b.name]
        local = pose[b.name]
        if parent:
            local = pose[parent].inverted() @ local
        pos, q, scale = local.decompose()
        print(numbers(pos), numbers((q.x, q.y, q.z, q.w)), numbers(scale), "",
              sep="\n", file=file)


def sample(frame, bob=0):
    scene.frame_set(frame)
    # Preserve the float above the encounter's moving world origin, including
    # the final elevation in Idle so the lower hands stay above the arena.
    pose = {b.name: transform(rig.matrix_world @ rig.pose.bones[b.name].matrix) for b in bones}
    for matrix in pose.values():
        matrix.translation.y += bob
    for name, matrix in pose.items():
        # WiseModel has no object visibility tracks. Tuck the duplicate chains
        # inside the elbow until they extend along the original forearm.
        for prefix, release in branches.items():
            if name.startswith(prefix):
                t = min(1, max(0, (frame - release + 5) / 6))
                scale = 0.001 + 0.999 * t * t * (3 - 2 * t)
                pivot = pose[prefix + "SRC_forearm_" + name[-1]].translation
                matrix.translation = pivot + (matrix.translation - pivot) * scale
                pose[name] = matrix @ Matrix.Scale(scale, 4)
                break
    return pose


def write_mesh(file):
    vertices = []
    for obj in [scene.objects["CharacterMesh"]] + sorted(
        (o for o in scene.objects if o.name.startswith("Forearm ")), key=lambda o: o.name
    ):
        mesh = obj.data
        mesh.calc_loop_triangles()
        for tri in mesh.loop_triangles:
            for i in tri.vertices:
                v = mesh.vertices[i]
                weights = sorted(((g.weight, obj.vertex_groups[g.group].name)
                                  for g in v.groups if g.weight > 0), reverse=True)[:4]
                assert weights and all(name in ids for _, name in weights)
                skin = " ".join(f"{name} {w:.7g}" for w, name in weights)
                vertices.append(f"VERT:\n{numbers(point(v.co))}\n{numbers(axes @ tri.normal)}\n0.5 0.5\n{skin}\n")
    print("MESH_DATA ################################\nTEXTURE_PROFILE: DecalCrisp",
          "TEXTURE_DIFFUSE: white.png", "MESH_NAME: Ivory", f"VERTEX_COUNT: {len(vertices)}",
          sep="\n", file=file)
    file.writelines(vertices)
    print(f"INDEX_COUNT: {len(vertices)}", file=file)
    print(*range(len(vertices)), file=file)


with out.open("w", encoding="utf8", newline="\n") as file:
    print("# WiseModel 0.0.1\n\nSKELETON_DATA ################################", file=file)
    print(f"BONECOUNT: {len(bones)}\nGLOBAL_TRANSFORM:", file=file)
    for row in Matrix.Identity(4):
        print(numbers(row), file=file)
    for name, matrix in rest.items():
        print(f"\nBONE_NAME: {name}\nPARENT_INDEX: {ids.get(parents[name], -1)}\nOFFSET_MATRIX:", file=file)
        for column in matrix.inverted().transposed():
            print(numbers(column), file=file)
    print("\nANIMATION_DATA ################################\nFPS: 30", file=file)
    # The loader drops the bind sample and selects the last clip as default.
    print("ANIMATION_NAME: Ascend\nDURATION: 5", file=file)
    write_frame(file, 0, 0, rest)
    for frame in sorted(set(range(1, 151, 3)) | set(range(61, 77)) | {117, 150}):
        write_frame(file, frame, frame / 30, sample(frame))
    print("ANIMATION_NAME: Idle\nDURATION: 4", file=file)
    write_frame(file, 0, 0, rest)
    for i in range(17):
        write_frame(file, i + 1, i / 4 + 1 / 30, sample(150, 0.09 * math.sin(i * math.pi / 8)))
    write_mesh(file)

