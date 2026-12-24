"""
Бойцы «Особняк 5×5» из Blender, по частям. Оружие и руки от первого лица строит сам клиент: client/src/guns.rs.
Всё процедурно, кодом: скачанных ассетов нет.

Соглашения: Z вверх, +Y вперёд. Каждая деталь нарисована относительно своего сустава в игре:
таз (0,0,0), голова (0,0,1.46), плечи (0,0,1.36), ноги (±0.11,0,0.85). Экспорт в glTF переводит оси:
вперёд становится -Z, вверх +Y, как в three.js.

Запуск в корне проекта:
  /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup --python tools/blender/make_assets.py -- web tools/out/preview
"""
import bmesh
import bpy
import math
import os
import sys
from mathutils import Vector

ARGS = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
OUT = ARGS[0] if ARGS else 'web'
PREVIEW = ARGS[1] if len(ARGS) > 1 else None
os.makedirs(OUT, exist_ok=True)


def material(name, rgb, rough=0.75, metal=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    p = m.node_tree.nodes['Principled BSDF']
    p.inputs['Base Color'].default_value = (rgb[0], rgb[1], rgb[2], 1.0)
    p.inputs['Roughness'].default_value = rough
    p.inputs['Metallic'].default_value = metal
    m.diffuse_color = (rgb[0], rgb[1], rgb[2], 1.0)
    return m


class Part:
    """Один объект Blender: грани с несколькими материалами."""

    def __init__(self, name):
        self.name = name
        self.v, self.f, self.fm, self.mats = [], [], [], []

    def _mi(self, mat):
        if mat not in self.mats:
            self.mats.append(mat)
        return self.mats.index(mat)

    def _pt(self, p):
        self.v.append((float(p[0]), float(p[1]), float(p[2])))
        return len(self.v) - 1

    def _quad(self, a, b, c, d, mat):
        self.f.append((a, b, c, d))
        self.fm.append(self._mi(mat))

    def sphere(self, c, r, mat, sc=(1, 1, 1), seg=14, ring=9):
        rows = []
        for i in range(ring + 1):
            th = math.pi * i / ring
            row = []
            for j in range(seg):
                ph = 2 * math.pi * j / seg
                x, y, z = math.sin(th) * math.cos(ph), math.sin(th) * math.sin(ph), math.cos(th)
                row.append(self._pt((c[0] + sc[0] * r * x, c[1] + sc[1] * r * y, c[2] + sc[2] * r * z)))
            rows.append(row)
        for i in range(ring):
            for j in range(seg):
                j2 = (j + 1) % seg
                self._quad(rows[i][j], rows[i + 1][j], rows[i + 1][j2], rows[i][j2], mat)

    def tube(self, p, q, r, mat, seg=12, r2=None):
        p, q = Vector(p), Vector(q)
        d = (q - p).normalized()
        u = d.orthogonal().normalized()
        w = d.cross(u).normalized()
        r2 = r if r2 is None else r2
        a, b = [], []
        for j in range(seg):
            ph = 2 * math.pi * j / seg
            o = u * math.cos(ph) + w * math.sin(ph)
            a.append(self._pt(p + o * r))
            b.append(self._pt(q + o * r2))
        for j in range(seg):
            j2 = (j + 1) % seg
            self._quad(a[j], b[j], b[j2], a[j2], mat)

    def rbox(self, c, s, mat, r=0.035, n=4):
        """Коробка со скруглёнными рёбрами: точки куба отображаются на скруглённый куб радиуса r."""
        half = (s[0] / 2, s[1] / 2, s[2] / 2)
        r = min(r, 0.45 * min(half))

        def mapp(P):
            a = [P[i] * half[i] for i in range(3)]
            q = [max(-(half[i] - r), min(half[i] - r, a[i])) for i in range(3)]
            d = [a[i] - q[i] for i in range(3)]
            L = math.sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
            v = [q[i] + r * d[i] / L for i in range(3)]
            return (c[0] + v[0], c[1] + v[1], c[2] + v[2])

        for ax in range(3):
            b, cc = [i for i in range(3) if i != ax]
            for sg in (-1, 1):
                grid = []
                for i in range(n + 1):
                    row = []
                    for j in range(n + 1):
                        P = [0.0, 0.0, 0.0]
                        P[ax], P[b], P[cc] = sg, -1 + 2 * i / n, -1 + 2 * j / n
                        row.append(self._pt(mapp(P)))
                    grid.append(row)
                for i in range(n):
                    for j in range(n):
                        if sg > 0:
                            self._quad(grid[i][j], grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1], mat)
                        else:
                            self._quad(grid[i][j], grid[i][j + 1], grid[i + 1][j + 1], grid[i + 1][j], mat)

    def build(self):
        me = bpy.data.meshes.new(self.name)
        me.from_pydata(self.v, [], self.f)
        for m in self.mats:
            me.materials.append(m)
        me.update()
        for poly, idx in zip(me.polygons, self.fm):
            poly.material_index = idx
        bm = bmesh.new()
        bm.from_mesh(me)
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(me)
        bm.free()
        for poly in me.polygons:
            poly.use_smooth = True
        ob = bpy.data.objects.new(self.name, me)
        bpy.context.scene.collection.objects.link(ob)
        return ob


# ---------- палитра ----------
SKIN = material('skin', (0.80, 0.60, 0.46), 0.6)
TEAM = {
    0: dict(jacket=(0.40, 0.33, 0.20), pants=(0.25, 0.24, 0.21), boots=(0.13, 0.10, 0.08), vest=(0.30, 0.27, 0.18),
            cap=(0.62, 0.12, 0.08), visor=(0.10, 0.10, 0.10), helmet=(0.20, 0.18, 0.14)),
    1: dict(jacket=(0.16, 0.24, 0.44), pants=(0.11, 0.15, 0.29), boots=(0.07, 0.07, 0.09), vest=(0.08, 0.10, 0.18),
            cap=(0.10, 0.14, 0.24), visor=(0.05, 0.08, 0.14), helmet=(0.12, 0.17, 0.30)),
}
MAT = {t: {k: material(f't{t}_{k}', v, 0.8 if k not in ('helmet', 'visor') else 0.45) for k, v in c.items()}
       for t, c in TEAM.items()}


# ---------- бойцы ----------
def part_leg(t):
    p = Part(f't{t}_leg')
    M = MAT[t]
    p.rbox((0, 0, -0.22), (0.17, 0.19, 0.44), M['pants'], r=0.05)     # бедро
    p.sphere((0, 0, -0.44), 0.09, M['pants'])                           # колено
    p.rbox((0, 0, -0.62), (0.15, 0.17, 0.36), M['pants'], r=0.05)     # голень
    p.rbox((0, 0.04, -0.8), (0.16, 0.28, 0.12), M['boots'], r=0.035)  # ботинок
    return p


def part_torso(t):
    p = Part(f't{t}_torso')
    M = MAT[t]
    p.rbox((0, 0, 0.96), (0.40, 0.25, 0.2), M['pants'], r=0.06)         # таз
    p.rbox((0, 0, 1.2), (0.46, 0.27, 0.5), M['jacket'], r=0.08, n=5)    # грудь и живот
    p.rbox((0, 0, 1.44), (0.44, 0.25, 0.1), M['jacket'], r=0.05)        # плечи
    if t == 0:
        p.rbox((0, 0.0, 1.16), (0.49, 0.29, 0.34), M['vest'], r=0.05)    # разгрузка
        p.rbox((0, 0.17, 1.18), (0.2, 0.05, 0.2), M['vest'], r=0.02)     # подсумок
    else:
        p.rbox((0, 0.0, 1.2), (0.5, 0.31, 0.42), M['vest'], r=0.06, n=5) # бронежилет
        p.rbox((0, 0.0, 0.92), (0.44, 0.27, 0.05), M['visor'], r=0.015)  # ремень
    return p


def part_head(t):
    p = Part(f't{t}_head')
    M = MAT[t]
    p.sphere((0, 0, 0.15), 0.125, SKIN, sc=(0.9, 1.0, 1.08))
    if t == 0:
        p.sphere((0, -0.01, 0.18), 0.135, M['visor'], sc=(1.05, 1.04, 1.1))
        p.rbox((0, 0, 0.3), (0.27, 0.27, 0.08), M['cap'], r=0.03)
        p.rbox((0, 0.13, 0.2), (0.22, 0.04, 0.05), M['visor'], r=0.015)
    else:
        p.sphere((0, 0, 0.19), 0.15, M['helmet'], sc=(1.04, 1.06, 0.9))
        p.rbox((0, 0.14, 0.13), (0.22, 0.05, 0.07), M['visor'], r=0.02)
    return p


def part_arms(t):
    """Обе руки, опора — плечи (0,0,1.36). Правая держит оружие: кисть в (0.10,0.36,-0.04) → игровая (0.1,-0.04,-0.36)."""
    p = Part(f't{t}_arms')
    M = MAT[t]
    for shoulder, elbow, hand in (
        ((0.27, 0, 0), (0.24, 0.14, -0.22), (0.10, 0.36, -0.04)),
        ((-0.27, 0, 0), (-0.26, 0.12, -0.22), (-0.04, 0.30, -0.06)),
    ):
        p.sphere(shoulder, 0.075, M['jacket'])
        p.tube(shoulder, elbow, 0.072, M['jacket'])
        p.sphere(elbow, 0.066, M['jacket'])
        p.tube(elbow, hand, 0.06, M['jacket'], r2=0.05)
        p.sphere(hand, 0.046, SKIN)
    return p


def clear_scene():
    for ob in list(bpy.data.objects):
        bpy.data.objects.remove(ob, do_unlink=True)
    for me in list(bpy.data.meshes):
        if me.users == 0:
            bpy.data.meshes.remove(me)


def export(names, path):
    bpy.ops.object.select_all(action='DESELECT')
    for ob in bpy.data.objects:
        if ob.name in names:
            ob.select_set(True)
            bpy.context.view_layer.objects.active = ob
    bpy.ops.export_scene.gltf(filepath=path, export_format='GLB', use_selection=True, export_yup=True,
                              export_apply=True, export_materials='EXPORT', export_normals=True)
    print('экспорт', path, len(names), 'объектов')


# ---------- превью ----------
def camera(loc, target, lens=50):
    cam = bpy.data.cameras.new('cam')
    cam.lens = lens
    ob = bpy.data.objects.new('cam', cam)
    bpy.context.scene.collection.objects.link(ob)
    ob.location = loc
    ob.rotation_euler = (Vector(target) - Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
    bpy.context.scene.camera = ob
    return ob


def render(path, names, loc, target, res=(800, 1000), lens=50):
    scn = bpy.context.scene
    for ob in bpy.data.objects:
        if ob.type == 'MESH':
            ob.hide_render = ob.name not in names
    cam = camera(loc, target, lens)
    scn.render.resolution_x, scn.render.resolution_y = res
    scn.render.filepath = path
    bpy.ops.render.render(write_still=True)
    bpy.data.objects.remove(cam, do_unlink=True)


def preview(folder):
    os.makedirs(folder, exist_ok=True)
    scn = bpy.context.scene
    scn.render.engine = 'BLENDER_WORKBENCH'
    scn.display.shading.light = 'STUDIO'
    scn.display.shading.color_type = 'MATERIAL'
    scn.world = bpy.data.worlds.new('w')
    scn.world.color = (0.55, 0.6, 0.66)
    pivots = {'leg': [(-0.11, 0, 0.85), (0.11, 0, 0.85)], 'torso': [(0, 0, 0)], 'head': [(0, 0, 1.46)], 'arms': [(0, 0, 1.36)]}
    for t in (0, 1):
        copies = []
        for ob in [o for o in bpy.data.objects if o.name.startswith(f't{t}_')]:
            for loc in pivots[ob.name.split('_', 1)[1]]:
                cp = ob.copy()
                cp.name = f'pv_{ob.name}_{len(copies)}'
                cp.location = loc
                bpy.context.scene.collection.objects.link(cp)
                copies.append(cp.name)
        render(os.path.join(folder, f'actor_t{t}.png'), copies, (2.4, 2.9, 1.25), (0, 0, 0.92), res=(700, 1000), lens=45)
        for n in copies:
            bpy.data.objects.remove(bpy.data.objects[n], do_unlink=True)
    print('превью в', folder)


def main():
    clear_scene()
    actor_names = []
    for t in (0, 1):
        for fn in (part_leg, part_torso, part_head, part_arms):
            actor_names.append(fn(t).build().name)
    export(actor_names, os.path.join(OUT, 'actors.glb'))
    if PREVIEW:
        preview(PREVIEW)


if __name__ == '__main__':
    main()
