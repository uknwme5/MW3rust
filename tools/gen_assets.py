#!/usr/bin/env python3
"""MW3rust — Original 3D asset generator (Phase 2).

Generates detailed Wavefront .obj/.mtl meshes and matching PBR-inspired
albedo + normal PNG textures completely from scratch using Python + Pillow.
No third-party models or textures are downloaded or copied.

Coordinate convention (matches MW3rust engine):
  * metres, Y-up, right-handed
  * Enemy soldier: feet at y=0, facing -Z
  * Viewmodels: origin at weapon centre of mass, barrel -Z, hands +Z

All faces are triangulated with explicit vertex normals and UVs so the
`tobj` loader (triangulate: true, single_index: true) parses them cleanly.
"""

from __future__ import annotations

import math
import os
import random
from pathlib import Path

from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "models"
OUT.mkdir(parents=True, exist_ok=True)


# ---------------------------------------------------------------------------
# Geometry primitives
# ---------------------------------------------------------------------------

def vadd(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def vsub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def vmul(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def vdot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def vcross(a, b):
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def vnorm(a):
    l = math.sqrt(vdot(a, a))
    if l < 1e-9:
        return (0.0, 1.0, 0.0)
    return (a[0] / l, a[1] / l, a[2] / l)


class Mesh:
    def __init__(self):
        self.verts: list[tuple[float, float, float]] = []
        self.norms: list[tuple[float, float, float]] = []
        self.uvs: list[tuple[float, float]] = []
        self.faces: list[tuple[tuple[int, int, int], tuple[int, int, int], tuple[int, int, int], str]] = []

    def vertex(self, p, n, uv):
        self.verts.append(p)
        self.norms.append(vnorm(n))
        self.uvs.append(uv)
        return len(self.verts)

    def tri(self, a, b, c, mat):
        self.faces.append((a, b, c, mat))

    def quad(self, a, b, c, d, mat):
        self.tri(a, b, c, mat)
        self.tri(a, c, d, mat)

    def box(self, center, size, mat, rot=None, uv_scale=1.0):
        """Axis-aligned or rotated box with outward-facing CCW winding."""
        cx, cy, cz = center
        hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5

        def xform(p):
            if rot is None:
                return p
            # rot = (rx, ry, rz) Euler in radians
            x, y, z = p
            rx, ry, rz = rot
            if rx:
                c, s = math.cos(rx), math.sin(rx)
                y, z = y * c - z * s, y * s + z * c
            if ry:
                c, s = math.cos(ry), math.sin(ry)
                x, z = x * c + z * s, -x * s + z * c
            if rz:
                c, s = math.cos(rz), math.sin(rz)
                x, y = x * c - y * s, x * s + y * c
            return (x, y, z)

        faces = [
            # (normal, 4 corners in CCW order viewed from outside, uv dims)
            ((0, 0, 1), [(-hx, -hy, hz), (hx, -hy, hz), (hx, hy, hz), (-hx, hy, hz)], (size[0], size[1])),
            ((0, 0, -1), [(hx, -hy, -hz), (-hx, -hy, -hz), (-hx, hy, -hz), (hx, hy, -hz)], (size[0], size[1])),
            ((1, 0, 0), [(hx, -hy, hz), (hx, -hy, -hz), (hx, hy, -hz), (hx, hy, hz)], (size[2], size[1])),
            ((-1, 0, 0), [(-hx, -hy, -hz), (-hx, -hy, hz), (-hx, hy, hz), (-hx, hy, -hz)], (size[2], size[1])),
            ((0, 1, 0), [(-hx, hy, hz), (hx, hy, hz), (hx, hy, -hz), (-hx, hy, -hz)], (size[0], size[2])),
            ((0, -1, 0), [(-hx, -hy, -hz), (hx, -hy, -hz), (hx, -hy, hz), (-hx, -hy, hz)], (size[0], size[2])),
        ]
        for n, corners, (uw, vh) in faces:
            rn = vnorm(xform(n))
            idx = []
            uvs = [(0, 0), (uw * uv_scale, 0), (uw * uv_scale, vh * uv_scale), (0, vh * uv_scale)]
            for c, uv in zip(corners, uvs):
                p = xform(c)
                idx.append(self.vertex(vadd(p, center), rn, uv))
            self.quad(idx[0], idx[1], idx[2], idx[3], mat)

    def cylinder(self, p0, p1, r0, r1=None, segs=14, mat="metal", caps=True, uv_scale=1.0):
        """Cylinder/tapered cone along arbitrary axis, outward CCW winding."""
        if r1 is None:
            r1 = r0
        d = vsub(p1, p0)
        length = math.sqrt(vdot(d, d))
        if length < 1e-7:
            return
        d = vmul(d, 1.0 / length)
        ref = (0.0, 1.0, 0.0) if abs(d[1]) < 0.9 else (1.0, 0.0, 0.0)
        u = vnorm(vcross(ref, d))
        v = vcross(d, u)  # u x v = d

        ring0, ring1 = [], []
        for i in range(segs):
            a = 2.0 * math.pi * i / segs
            ca, sa = math.cos(a), math.sin(a)
            radial = vadd(vmul(u, ca), vmul(v, sa))
            n = vnorm(vadd(radial, vmul(d, (r0 - r1) / length)))
            uv0 = (ca * r0 * uv_scale, 0.0)
            uv1 = (ca * r1 * uv_scale, length * uv_scale)
            c0 = vadd(p0, vmul(radial, r0))
            c1 = vadd(p1, vmul(radial, r1))
            ring0.append(self.vertex(c0, n, uv0))
            ring1.append(self.vertex(c1, n, uv1))
        for i in range(segs):
            j = (i + 1) % segs
            self.quad(ring0[i], ring0[j], ring1[j], ring1[i], mat)
        if caps:
            c0 = self.vertex(p0, vmul(d, -1.0), (0.5, 0.5))
            c1 = self.vertex(p1, d, (0.5, 0.5))
            r0v = []
            r1v = []
            for i in range(segs):
                a = 2.0 * math.pi * i / segs
                ca, sa = math.cos(a), math.sin(a)
                radial = vadd(vmul(u, ca), vmul(v, sa))
                r0v.append(self.vertex(vadd(p0, vmul(radial, r0)), vmul(d, -1.0), (0.5 + ca * 0.5, 0.5 + sa * 0.5)))
                r1v.append(self.vertex(vadd(p1, vmul(radial, r1)), d, (0.5 + ca * 0.5, 0.5 + sa * 0.5)))
            for i in range(segs):
                j = (i + 1) % segs
                self.tri(c0, r0v[j], r0v[i], mat)
                self.tri(c1, r1v[i], r1v[j], mat)

    def sphere(self, center, radii, mat, rings=10, segs=16, uv_scale=1.0):
        """Ellipsoid with outward CCW winding."""
        rx, ry, rz = radii
        grid = []
        for r in range(rings + 1):
            phi = math.pi * r / rings
            sp, cp = math.sin(phi), math.cos(phi)
            row = []
            for s in range(segs):
                theta = 2.0 * math.pi * s / segs
                ct, st = math.cos(theta), math.sin(theta)
                p = (center[0] + rx * sp * ct, center[1] + ry * cp, center[2] + rz * sp * st)
                n = vnorm((sp * ct / rx, cp / ry, sp * st / rz))
                row.append(self.vertex(p, n, (s / segs * uv_scale, r / rings * uv_scale)))
            grid.append(row)
        for r in range(rings):
            for s in range(segs):
                sn = (s + 1) % segs
                a = grid[r][s]       # top ring, theta s
                b = grid[r + 1][s]   # bottom ring, theta s
                c = grid[r + 1][sn]  # bottom ring, theta s+1
                d = grid[r][sn]      # top ring, theta s+1
                # Outward-facing winding: (s, theta) -> (s+1, theta) -> (s+1, theta+1)
                # progresses clockwise when viewed from outside, so order a,d,c,b.
                if r == 0:
                    # North pole: a and d coincide; use the upper cap triangle only.
                    self.tri(a, c, b, mat)
                elif r == rings - 1:
                    # South pole: b and c coincide; avoid zero-area triangle.
                    self.tri(a, d, c, mat)
                else:
                    self.quad(a, d, c, b, mat)

    def write_obj(self, path: Path, name: str):
        lines = [f"# MW3rust original generated asset: {name}", f"o {name}"]
        for x, y, z in self.verts:
            lines.append(f"v {x:.6f} {y:.6f} {z:.6f}")
        for u, v in self.uvs:
            lines.append(f"vt {u:.6f} {v:.6f}")
        for nx, ny, nz in self.norms:
            lines.append(f"vn {nx:.6f} {ny:.6f} {nz:.6f}")
        last_mat = None
        for a, b, c, mat in self.faces:
            if mat != last_mat:
                lines.append(f"usemtl {mat}")
                last_mat = mat
            lines.append(f"f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}")
        path.write_text("\n".join(lines) + "\n")


# ---------------------------------------------------------------------------
# Material & texture definitions
# ---------------------------------------------------------------------------

# name -> (Kd diffuse, Ks specular, albedo file, normal file)
MATERIALS: dict[str, tuple[tuple[float, float, float], tuple[float, float, float], str, str]] = {
    # Enemy cloth/armour uses a neutral woven albedo so Kd controls the palette:
    # olive drab fatigues, muted coyote tan pouches, slate/charcoal plate
    # carrier, ranger green helmet, dark boots/gloves, natural skin.
    "uniform":   ((0.32, 0.36, 0.25), (0.02, 0.02, 0.02), "soldier_albedo.png", "soldier_normal.png"),
    "coyote":    ((0.45, 0.39, 0.30), (0.03, 0.03, 0.03), "soldier_albedo.png", "soldier_normal.png"),
    "vest":      ((0.28, 0.30, 0.32), (0.05, 0.05, 0.05), "soldier_albedo.png", "soldier_normal.png"),
    "helmet":    ((0.26, 0.30, 0.23), (0.10, 0.10, 0.10), "soldier_albedo.png", "soldier_normal.png"),
    "skin":      ((0.72, 0.54, 0.42), (0.01, 0.01, 0.01), "soldier_albedo.png", "soldier_normal.png"),
    "leather":   ((0.22, 0.18, 0.14), (0.05, 0.05, 0.05), "soldier_albedo.png", "soldier_normal.png"),
    "gunmetal":  ((0.18, 0.19, 0.20), (0.65, 0.65, 0.65), "weapon_albedo.png", "weapon_normal.png"),
    "polymer":   ((0.22, 0.23, 0.21), (0.08, 0.08, 0.08), "weapon_albedo.png", "weapon_normal.png"),
    "tan_poly":  ((0.46, 0.39, 0.29), (0.06, 0.06, 0.06), "weapon_albedo.png", "weapon_normal.png"),
    "wood":      ((0.36, 0.22, 0.12), (0.04, 0.04, 0.04), "weapon_albedo.png", "weapon_normal.png"),
    "optic":     ((0.09, 0.16, 0.18), (0.55, 0.55, 0.55), "weapon_albedo.png", "weapon_normal.png"),
    "glove":     ((0.20, 0.19, 0.17), (0.02, 0.02, 0.02), "weapon_albedo.png", "weapon_normal.png"),
    "sleeve":    ((0.25, 0.29, 0.20), (0.02, 0.02, 0.02), "weapon_albedo.png", "weapon_normal.png"),
    "cuff":      ((0.17, 0.19, 0.15), (0.03, 0.03, 0.03), "weapon_albedo.png", "weapon_normal.png"),
    "olive":     ((0.30, 0.34, 0.24), (0.12, 0.12, 0.12), "prop_albedo.png", "prop_normal.png"),
    "sandbag":   ((0.52, 0.47, 0.36), (0.01, 0.01, 0.01), "prop_albedo.png", "prop_normal.png"),
    "rust":      ((0.42, 0.22, 0.14), (0.22, 0.22, 0.22), "prop_albedo.png", "prop_normal.png"),
}


def write_mtl(path: Path, name: str):
    lines = [f"# MW3rust original generated materials: {name}"]
    for mname, (kd, ks, alb, nrm) in MATERIALS.items():
        lines += [
            f"newmtl {mname}",
            f"Kd {kd[0]:.4f} {kd[1]:.4f} {kd[2]:.4f}",
            f"Ks {ks[0]:.4f} {ks[1]:.4f} {ks[2]:.4f}",
            "Ns 24.0",
            f"map_Kd {alb}",
            f"map_Bump {nrm}",
            "",
        ]
    path.write_text("\n".join(lines))


def generate_texture(name: str, size: int, seed: int, base: tuple[int, int, int],
                     detail: str):
    """Generate original albedo + tangent-space normal PNG pair."""
    rng = random.Random(seed)
    alb = Image.new("RGB", (size, size))
    height = Image.new("L", (size, size))
    ap = alb.load()
    hp = height.load()

    for y in range(size):
        for x in range(size):
            n1 = rng.uniform(-1, 1)
            # Multi-scale coherent noise via periodic sin/cos modulation
            wave = (
                math.sin(x * 0.09 + seed) * math.cos(y * 0.07 - seed) * 0.5
                + math.sin((x + y) * 0.21) * 0.25
                + math.sin(x * 0.41) * math.sin(y * 0.37) * 0.15
            )
            if detail == "weave":
                # Keep tactical cloth calm: low-frequency folds + fine structured
                # weave, without per-pixel white noise that shimmers as stripes.
                h = 0.5 + wave * 0.16 + n1 * 0.025
                warp = math.sin(x * 0.21) * 0.5 + math.sin(y * 0.19 + 1.7) * 0.5
                h += (((x + int(warp * 2)) // 4 + y // 4) % 2) * 0.06 - 0.03
            else:
                h = 0.5 + wave * 0.35 + n1 * 0.12
                if detail == "brushed":
                    h += math.sin(y * 1.7) * 0.12 + math.sin(x * 0.03) * 0.08
                elif detail == "burlap":
                    h += ((x // 2) % 2) * 0.1 - ((y // 2) % 2) * 0.1
                elif detail == "grit":
                    h += (rng.random() - 0.5) * 0.22
            h = max(0.0, min(1.0, h))
            hp[x, y] = int(h * 255)
            shade = 0.78 + h * 0.38
            r = max(0, min(255, int(base[0] * shade)))
            g = max(0, min(255, int(base[1] * shade)))
            b = max(0, min(255, int(base[2] * shade)))
            ap[x, y] = (r, g, b)

    # Sobel-derive tangent-space normal map from height
    hpx = height.load()
    nrm = Image.new("RGB", (size, size))
    np = nrm.load()
    strength = 2.6
    for y in range(size):
        for x in range(size):
            xm, xp = (x - 1) % size, (x + 1) % size
            ym, yp = (y - 1) % size, (y + 1) % size
            dx = (hpx[xp, ym] + 2 * hpx[xp, y] + hpx[xp, yp]) - (hpx[xm, ym] + 2 * hpx[xm, y] + hpx[xm, yp])
            dy = (hpx[xm, yp] + 2 * hpx[x, yp] + hpx[xp, yp]) - (hpx[xm, ym] + 2 * hpx[x, ym] + hpx[xp, ym])
            nx = -dx / 255.0 * strength
            ny = -dy / 255.0 * strength
            nz = 1.0
            l = math.sqrt(nx * nx + ny * ny + nz * nz)
            np[x, y] = (
                int((nx / l * 0.5 + 0.5) * 255),
                int((ny / l * 0.5 + 0.5) * 255),
                int((nz / l * 0.5 + 0.5) * 255),
            )
    alb.save(OUT / name, optimize=True)
    nrm.save(OUT / name.replace("_albedo", "_normal"), optimize=True)


# ---------------------------------------------------------------------------
# 1. Enemy soldier (feet y=0, facing -Z, height ~1.80m)
# ---------------------------------------------------------------------------

def build_soldier() -> Mesh:
    m = Mesh()
    # Boots & lower legs (soles sit exactly on y = 0)
    for sx in (-1.0, 1.0):
        hx = sx * 0.135
        # Combat boot (upper, toe cap, sole)
        m.box((hx, 0.070, -0.035), (0.15, 0.095, 0.28), "leather")
        m.sphere((hx, 0.075, -0.175), (0.078, 0.060, 0.085), "leather", 6, 10)
        m.box((hx, 0.025, -0.035), (0.16, 0.05, 0.31), "leather")
        # Shin / calf
        m.cylinder((hx, 0.10, 0.0), (hx, 0.49, 0.01), 0.072, 0.084, 12, "uniform")
        # Knee pad
        m.sphere((hx, 0.50, -0.055), (0.085, 0.085, 0.045), "leather", 6, 10)
        # Thigh
        m.cylinder((hx, 0.50, 0.01), (sx * 0.12, 0.90, 0.015), 0.090, 0.105, 12, "uniform")
        # Cargo pocket (muted coyote tan accent on the olive drab fatigues)
        m.box((hx + sx * 0.075, 0.70, 0.015), (0.05, 0.13, 0.12), "coyote")
        # Belt strap
        m.box((hx, 0.92, 0.01), (0.17, 0.055, 0.17), "leather")

    # Pelvis, hips & torso
    m.box((0.0, 0.98, 0.01), (0.35, 0.16, 0.22), "uniform")
    m.box((0.0, 1.20, 0.0), (0.40, 0.38, 0.24), "uniform")
    # Plate carrier with front & rear ballistic plates
    m.box((0.0, 1.24, -0.095), (0.36, 0.42, 0.09), "vest")
    m.box((0.0, 1.24, 0.105), (0.36, 0.40, 0.08), "vest")
    # MOLLE magazine pouches (3 front coyote, 3 upper slate to layer the carrier)
    for i in (-1, 0, 1):
        m.box((i * 0.095, 1.14, -0.155), (0.075, 0.15, 0.055), "coyote")
        m.box((i * 0.095, 1.30, -0.155), (0.070, 0.085, 0.05), "vest")
    # Radio + antenna on left chest
    m.box((-0.17, 1.28, -0.14), (0.06, 0.12, 0.05), "leather")
    m.cylinder((-0.17, 1.34, -0.14), (-0.19, 1.58, -0.11), 0.006, 0.004, 6, "gunmetal")
    # Shoulder pads
    for sx in (-1.2, 1.2):
        m.box((sx * 0.205, 1.385, 0.0), (0.15, 0.105, 0.21), "vest")

    # Arms wrapped around the rifle: right (+X) hand on pistol grip,
    # left (-X) hand supporting the handguard.  Connected shoulder -> elbow -> glove.
    # Right arm
    m.cylinder((0.235, 1.35, 0.0), (0.245, 1.14, -0.08), 0.070, 0.058, 12, "uniform")
    m.sphere((0.245, 1.13, -0.095), (0.060, 0.060, 0.055), "leather", 6, 10)
    m.cylinder((0.245, 1.13, -0.095), (0.045, 1.085, -0.215), 0.055, 0.044, 12, "uniform")
    m.box((0.025, 1.060, -0.235), (0.078, 0.082, 0.090), "glove")
    # Left arm
    m.cylinder((-0.235, 1.35, 0.0), (-0.255, 1.17, -0.15), 0.070, 0.058, 12, "uniform")
    m.sphere((-0.255, 1.16, -0.165), (0.060, 0.060, 0.055), "leather", 6, 10)
    m.cylinder((-0.255, 1.16, -0.165), (-0.035, 1.115, -0.470), 0.055, 0.044, 12, "uniform")
    m.box((-0.020, 1.110, -0.485), (0.080, 0.080, 0.100), "glove")

    # Neck & balaclava
    m.cylinder((0.0, 1.41, 0.0), (0.0, 1.53, 0.0), 0.075, 0.070, 12, "leather")
    # Head
    m.sphere((0.0, 1.63, -0.01), (0.098, 0.115, 0.105), "skin", 10, 14)
    # Goggles / ballistic eyewear
    m.box((0.0, 1.66, -0.098), (0.17, 0.055, 0.035), "optic")
    m.box((0.0, 1.66, -0.112), (0.15, 0.036, 0.010), "helmet")
    # FAST ballistic helmet dome
    m.sphere((0.0, 1.70, 0.005), (0.122, 0.115, 0.128), "helmet", 10, 16)
    # Helmet rim / brim
    m.cylinder((0.0, 1.65, -0.02), (0.0, 1.68, -0.02), 0.128, 0.122, 16, "helmet")
    # NVG shroud mount
    m.box((0.0, 1.74, -0.125), (0.045, 0.045, 0.035), "gunmetal")
    # Headset ear cups
    for sx in (-1.0, 1.0):
        m.box((sx * 0.115, 1.62, -0.01), (0.035, 0.075, 0.075), "leather")

    # Rifle held in both hands (pointing -Z)
    m.box((0.0, 1.12, -0.30), (0.055, 0.085, 0.24), "gunmetal")
    m.cylinder((0.0, 1.135, -0.42), (0.0, 1.135, -0.74), 0.016, 0.014, 10, "gunmetal")
    m.box((0.0, 1.12, -0.50), (0.055, 0.065, 0.20), "polymer")
    m.box((0.0, 1.07, -0.31), (0.040, 0.14, 0.055), "gunmetal", rot=(0.22, 0, 0))
    m.box((0.0, 1.055, -0.225), (0.040, 0.115, 0.050), "polymer", rot=(-0.22, 0, 0))
    m.box((0.0, 1.13, -0.16), (0.045, 0.09, 0.14), "polymer")
    m.box((0.0, 1.20, -0.30), (0.035, 0.045, 0.085), "optic")
    return m


# ---------------------------------------------------------------------------
# 2. First-person weapon viewmodels (barrel -Z, gloved hands/arms +Z)
# ---------------------------------------------------------------------------

def add_gloved_hands(m: Mesh, left_grip, right_grip, mat_poly="polymer"):
    """Tactical gloved forearms reaching from +Z camera toward weapon grips."""
    # Right hand on pistol grip
    rx, ry, rz = right_grip
    m.box((rx, ry, rz), (0.075, 0.085, 0.09), "glove")
    m.cylinder((rx + 0.015, ry - 0.055, rz + 0.30), (rx, ry, rz + 0.03), 0.055, 0.048, 10, "sleeve")
    m.cylinder((rx + 0.025, ry - 0.10, rz + 0.52), (rx + 0.015, ry - 0.055, rz + 0.30), 0.062, 0.055, 10, "sleeve")
    # Sleeve cuff
    m.cylinder((rx + 0.025, ry - 0.10, rz + 0.50), (rx + 0.025, ry - 0.10, rz + 0.55), 0.066, 0.066, 10, "cuff")
    # Left hand on handguard
    lx, ly, lz = left_grip
    m.box((lx, ly, lz), (0.080, 0.080, 0.105), "glove")
    m.cylinder((lx - 0.14, ly - 0.075, lz + 0.36), (lx - 0.01, ly - 0.015, lz + 0.03), 0.052, 0.046, 10, "sleeve")
    m.cylinder((lx - 0.22, ly - 0.14, lz + 0.58), (lx - 0.14, ly - 0.075, lz + 0.36), 0.060, 0.052, 10, "sleeve")
    m.cylinder((lx - 0.22, ly - 0.14, lz + 0.56), (lx - 0.22, ly - 0.14, lz + 0.61), 0.064, 0.064, 10, "cuff")


def build_m4a1() -> Mesh:
    m = Mesh()
    # Upper & lower receiver
    m.box((0, 0.0, -0.04), (0.062, 0.078, 0.22), "gunmetal")
    m.box((0, -0.055, 0.0), (0.056, 0.045, 0.17), "gunmetal")
    # Ejection port & brass deflector
    m.box((0.033, 0.018, -0.06), (0.008, 0.030, 0.060), "polymer")
    m.box((0.036, -0.01, -0.02), (0.018, 0.025, 0.035), "gunmetal")
    # Charging handle & forward assist
    m.box((0, 0.045, 0.035), (0.070, 0.018, 0.025), "gunmetal")
    m.cylinder((0.032, 0.015, -0.10), (0.050, 0.015, -0.10), 0.010, 0.010, 8, "gunmetal")
    # Picatinny rail handguard (ribbed)
    m.cylinder((0, 0.005, -0.16), (0, 0.005, -0.44), 0.036, 0.034, 12, "polymer")
    for i in range(7):
        z = -0.18 - i * 0.038
        m.box((0, 0.042, z), (0.044, 0.014, 0.014), "gunmetal")
        for sx in (-1, 1):
            m.box((sx * 0.038, 0.005, z), (0.010, 0.018, 0.014), "gunmetal")
    # Gas block & front sight
    m.cylinder((0, 0.005, -0.45), (0, 0.005, -0.50), 0.022, 0.020, 10, "gunmetal")
    m.box((0, 0.045, -0.48), (0.016, 0.055, 0.018), "gunmetal")
    # Barrel + birdcage flash hider
    m.cylinder((0, 0.005, -0.48), (0, 0.005, -0.78), 0.013, 0.012, 10, "gunmetal")
    m.cylinder((0, 0.005, -0.78), (0, 0.005, -0.84), 0.017, 0.017, 10, "gunmetal")
    # Curved 30-round magazine
    for i in range(4):
        m.box((0, -0.10 - i * 0.032, -0.075 - i * 0.008), (0.038, 0.034, 0.062), "gunmetal", rot=(0.08 * i, 0, 0))
    # Pistol grip
    m.box((0, -0.115, 0.055), (0.042, 0.115, 0.052), "polymer", rot=(-0.25, 0, 0))
    # Trigger guard
    m.box((0, -0.085, 0.015), (0.018, 0.010, 0.055), "gunmetal")
    # Buffer tube & adjustable stock
    m.cylinder((0, 0.0, 0.07), (0, 0.0, 0.26), 0.016, 0.016, 10, "gunmetal")
    m.box((0, -0.018, 0.23), (0.050, 0.095, 0.13), "polymer")
    m.box((0, -0.065, 0.24), (0.045, 0.035, 0.10), "polymer")
    # Holographic optic: open rectangular hood (keeps the target visible in ADS)
    m.box((0, 0.056, -0.05), (0.048, 0.014, 0.090), "gunmetal")
    for sx in (-1.0, 1.0):
        m.box((sx * 0.024, 0.088, -0.05), (0.008, 0.058, 0.078), "gunmetal")
    m.box((0, 0.118, -0.05), (0.056, 0.008, 0.078), "optic")
    # Reticle post / emitter at the optical centre (y = 0.088)
    m.box((0, 0.088, -0.070), (0.004, 0.004, 0.004), "optic")
    # Laser/light module on right rail
    m.box((0.045, 0.015, -0.30), (0.028, 0.028, 0.085), "gunmetal")
    add_gloved_hands(m, (-0.015, -0.045, -0.34), (0.0, -0.145, 0.055))
    return m


def build_acr() -> Mesh:
    m = Mesh()
    # Distinctive monolithic upper receiver (FDE/tan)
    m.box((0, 0.005, -0.10), (0.064, 0.090, 0.42), "tan_poly")
    m.box((0, -0.055, 0.01), (0.056, 0.045, 0.16), "tan_poly")
    # Long ventilated top rail
    m.box((0, 0.056, -0.18), (0.048, 0.016, 0.44), "gunmetal")
    for i in range(9):
        m.box((0, 0.066, -0.02 - i * 0.045), (0.044, 0.008, 0.014), "gunmetal")
    # Side vent slots
    for sx in (-1, 1):
        for i in range(5):
            m.box((sx * 0.033, 0.015, -0.18 - i * 0.045), (0.005, 0.022, 0.024), "gunmetal")
    # Barrel & muzzle brake
    m.cylinder((0, 0.005, -0.32), (0, 0.005, -0.80), 0.014, 0.012, 10, "gunmetal")
    m.cylinder((0, 0.005, -0.80), (0, 0.005, -0.86), 0.017, 0.017, 10, "gunmetal")
    # Curved magazine
    for i in range(4):
        m.box((0, -0.10 - i * 0.035, -0.06 - i * 0.006), (0.038, 0.036, 0.060), "tan_poly", rot=(0.07 * i, 0, 0))
    # Pistol grip & trigger guard
    m.box((0, -0.115, 0.055), (0.042, 0.115, 0.052), "tan_poly", rot=(-0.25, 0, 0))
    m.box((0, -0.085, 0.015), (0.018, 0.010, 0.055), "gunmetal")
    # Skeletonised stock
    m.cylinder((0, 0.0, 0.10), (0, 0.0, 0.28), 0.016, 0.016, 10, "gunmetal")
    m.box((0, 0.025, 0.25), (0.048, 0.030, 0.12), "tan_poly")
    m.box((0, -0.065, 0.25), (0.048, 0.030, 0.12), "tan_poly")
    m.box((0, -0.02, 0.30), (0.050, 0.115, 0.028), "tan_poly")
    # Armored reflex optic: open hood with tinted side/top plates (the HUD
    # reticle draws the clean circular aperture ring + post + red dot inside).
    m.box((0, 0.062, -0.07), (0.056, 0.014, 0.105), "gunmetal")
    for sx in (-1.0, 1.0):
        m.box((sx * 0.028, 0.096, -0.07), (0.008, 0.062, 0.086), "optic")
    m.box((0, 0.130, -0.07), (0.064, 0.008, 0.086), "optic")
    # Reflex reticle emitter at the optical centre (y = 0.096)
    m.box((0, 0.096, -0.090), (0.004, 0.004, 0.004), "gunmetal")
    add_gloved_hands(m, (-0.015, -0.045, -0.38), (0.0, -0.145, 0.055))
    return m


def build_m870() -> Mesh:
    m = Mesh()
    # Receiver (blued steel)
    m.box((0, 0.0, -0.02), (0.062, 0.082, 0.22), "gunmetal")
    # Ejection port
    m.box((0.033, 0.012, -0.04), (0.006, 0.028, 0.068), "polymer")
    # Cylindrical barrel + magazine tube
    m.cylinder((0, 0.025, -0.12), (0, 0.025, -0.80), 0.017, 0.016, 12, "gunmetal")
    m.cylinder((0, -0.020, -0.12), (0, -0.020, -0.70), 0.015, 0.015, 10, "gunmetal")
    # Ribbed pump fore-end
    m.cylinder((0, -0.020, -0.25), (0, -0.020, -0.50), 0.034, 0.034, 12, "polymer")
    for i in range(9):
        m.cylinder((0, -0.020, -0.265 - i * 0.026), (0, -0.020, -0.275 - i * 0.026), 0.036, 0.036, 12, "gunmetal")
    # Bead front sight
    m.sphere((0, 0.048, -0.78), (0.006, 0.006, 0.006), "optic", 4, 6)
    # Tactical stock with pistol grip
    m.box((0, -0.110, 0.085), (0.044, 0.115, 0.055), "polymer", rot=(-0.28, 0, 0))
    m.box((0, 0.0, 0.13), (0.046, 0.060, 0.14), "polymer")
    m.box((0, -0.040, 0.27), (0.052, 0.135, 0.14), "polymer")
    m.box((0, -0.110, 0.27), (0.048, 0.025, 0.12), "polymer")
    # Shell saddle (4 shells on receiver side)
    for i in range(4):
        m.cylinder((0.038, 0.005, -0.08 + i * 0.036), (0.038, 0.065, -0.08 + i * 0.036), 0.008, 0.008, 8, "rust")
    add_gloved_hands(m, (0.0, -0.065, -0.37), (0.0, -0.145, 0.085))
    return m


def build_rpg() -> Mesh:
    m = Mesh()
    # Olive steel launch tube
    m.cylinder((0, 0.0, -0.62), (0, 0.0, 0.34), 0.043, 0.043, 16, "olive")
    # Rear flare & venturi
    m.cylinder((0, 0.0, 0.34), (0, 0.0, 0.40), 0.043, 0.064, 16, "gunmetal")
    # Wooden heat shield over central section
    m.cylinder((0, 0.0, -0.34), (0, 0.0, 0.10), 0.052, 0.052, 14, "wood")
    for i in range(6):
        m.cylinder((0, 0.0, -0.30 + i * 0.068), (0, 0.0, -0.29 + i * 0.068), 0.054, 0.054, 14, "gunmetal")
    # Front sight post (blade tip marks the aim point in ADS)
    m.box((0, 0.095, -0.55), (0.010, 0.105, 0.014), "gunmetal")
    # Rear sight: open-top U-notch cutout — protective ears flank the post
    # line left/right and the bridge sits below, forming the sight aperture.
    for sx in (-1.0, 1.0):
        m.box((sx * 0.017, 0.075, 0.22), (0.012, 0.040, 0.016), "gunmetal")
    m.box((0, 0.051, 0.22), (0.046, 0.013, 0.018), "gunmetal")
    # Pistol grip & trigger assembly
    m.box((0, -0.105, -0.05), (0.040, 0.115, 0.050), "polymer", rot=(-0.2, 0, 0))
    m.box((0, -0.075, 0.02), (0.022, 0.012, 0.055), "gunmetal")
    # PG-7VL rocket warhead protruding from muzzle
    m.cylinder((0, 0.0, -0.62), (0, 0.0, -0.76), 0.050, 0.048, 14, "olive")
    m.cylinder((0, 0.0, -0.76), (0, 0.0, -0.86), 0.048, 0.006, 14, "gunmetal")
    add_gloved_hands(m, (0.0, -0.045, -0.30), (0.0, -0.135, -0.05))
    return m


# ---------------------------------------------------------------------------
# 3. Military environment props
# ---------------------------------------------------------------------------

def build_sandbag_wall() -> Mesh:
    m = Mesh()
    for row in range(3):
        for col in range(4):
            x = (col - 1.5) * 0.52 + (0.26 if row % 2 else 0.0)
            y = 0.11 + row * 0.20
            m.sphere((x, y, 0.0), (0.27, 0.11, 0.18), "sandbag", 6, 12)
            m.box((x, y, 0.0), (0.42, 0.17, 0.26), "sandbag")
    return m


def build_ammo_crate() -> Mesh:
    m = Mesh()
    m.box((0, 0.28, 0), (0.86, 0.54, 0.56), "olive")
    # Reinforced corner battens
    for sx in (-1, 1):
        for sz in (-1, 1):
            m.box((sx * 0.41, 0.28, sz * 0.26), (0.06, 0.56, 0.06), "wood")
    # Lid seam + metal latches
    m.box((0, 0.55, 0), (0.90, 0.04, 0.60), "wood")
    for sx in (-1, 1):
        m.box((sx * 0.28, 0.47, -0.295), (0.07, 0.10, 0.02), "gunmetal")
    # Stencil hash marks
    for i in range(3):
        m.box((-0.18 + i * 0.16, 0.30, -0.285), (0.09, 0.025, 0.006), "sandbag")
    return m


def build_oil_drum() -> Mesh:
    m = Mesh()
    m.cylinder((0, 0.0, 0), (0, 0.88, 0), 0.29, 0.29, 20, "rust")
    for y in (0.08, 0.44, 0.80):
        m.cylinder((0, y, 0), (0, y + 0.035, 0), 0.30, 0.30, 20, "gunmetal")
    # Bung caps
    m.cylinder((0.15, 0.89, 0.0), (0.15, 0.905, 0.0), 0.035, 0.035, 8, "gunmetal")
    m.cylinder((-0.15, 0.89, 0.0), (-0.15, 0.905, 0.0), 0.025, 0.025, 8, "gunmetal")
    return m


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------

def main():
    print(f"Generating MW3rust original assets into {OUT}")
    # Generate 512x512 PBR-style albedo + normal textures
    generate_texture("soldier_albedo.png", 512, 101, (150, 146, 138), "weave")
    generate_texture("weapon_albedo.png", 512, 202, (92, 94, 92), "brushed")
    generate_texture("prop_albedo.png", 512, 303, (120, 112, 94), "grit")

    for name, builder in [
        ("enemy_soldier", build_soldier),
        ("m4a1_fp", build_m4a1),
        ("acr_fp", build_acr),
        ("m870_fp", build_m870),
        ("rpg_fp", build_rpg),
        ("sandbag_wall", build_sandbag_wall),
        ("ammo_crate", build_ammo_crate),
        ("oil_drum", build_oil_drum),
    ]:
        mesh = builder()
        mesh.write_obj(OUT / f"{name}.obj", name)
        write_mtl(OUT / f"{name}.mtl", name)
        obj_path = OUT / f"{name}.obj"
        txt = obj_path.read_text().replace(f"o {name}\n", f"mtllib {name}.mtl\no {name}\n", 1)
        obj_path.write_text(txt)
        print(f"  {name}.obj: {len(mesh.verts)} verts, {len(mesh.faces)} tris, "
              f"{obj_path.stat().st_size:,} bytes")
    print("Done.")


if __name__ == "__main__":
    main()
