//! Fast 3D linear algebra (Vec3, Mat4, TRS, LookAt, Catmull-Rom, smooth vertex normals).

use std::ops::{Add, Mul, Sub};

#[derive(Debug, Clone, Copy, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const ONE: Vec3 = Vec3 { x: 1.0, y: 1.0, z: 1.0 };
    pub const UP: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline]
    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline]
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }

    #[inline]
    pub fn normalized(self) -> Vec3 {
        let l = self.len().max(1e-8);
        Vec3::new(self.x / l, self.y / l, self.z / l)
    }

    #[inline]
    pub fn lerp(self, o: Vec3, t: f32) -> Vec3 {
        Vec3::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }

    #[inline]
    pub fn clamp01(self) -> Vec3 {
        Vec3::new(
            self.x.clamp(0.0, 1.0),
            self.y.clamp(0.0, 1.0),
            self.z.clamp(0.0, 1.0),
        )
    }

    #[inline]
    pub fn mul_elem(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }

    #[inline]
    pub fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    #[inline]
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    #[inline]
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Vec3;
    #[inline]
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

/// Row-major 4x4 homogeneous matrix `m[row][col]`.
#[derive(Debug, Clone, Copy)]
pub struct Mat4 {
    pub m: [[f32; 4]; 4],
}

impl Mat4 {
    pub fn identity() -> Self {
        Self {
            m: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn translate(tx: f32, ty: f32, tz: f32) -> Self {
        let mut r = Self::identity();
        r.m[0][3] = tx;
        r.m[1][3] = ty;
        r.m[2][3] = tz;
        r
    }

    pub fn scale(sx: f32, sy: f32, sz: f32) -> Self {
        let mut r = Self::identity();
        r.m[0][0] = sx;
        r.m[1][1] = sy;
        r.m[2][2] = sz;
        r
    }

    pub fn rot_x(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        let mut r = Self::identity();
        r.m[1][1] = c;
        r.m[1][2] = -s;
        r.m[2][1] = s;
        r.m[2][2] = c;
        r
    }

    pub fn rot_y(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        let mut r = Self::identity();
        r.m[0][0] = c;
        r.m[0][2] = s;
        r.m[2][0] = -s;
        r.m[2][2] = c;
        r
    }

    pub fn rot_z(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        let mut r = Self::identity();
        r.m[0][0] = c;
        r.m[0][1] = -s;
        r.m[1][0] = s;
        r.m[1][1] = c;
        r
    }

    pub fn mul(&self, b: &Mat4) -> Mat4 {
        let mut out = [[0.0f32; 4]; 4];
        for r in 0..4 {
            for c in 0..4 {
                out[r][c] = self.m[r][0] * b.m[0][c]
                    + self.m[r][1] * b.m[1][c]
                    + self.m[r][2] * b.m[2][c]
                    + self.m[r][3] * b.m[3][c];
            }
        }
        Mat4 { m: out }
    }

    pub fn trs(pos: [f32; 3], rot_deg: [f32; 3], scl: [f32; 3]) -> Mat4 {
        let mut mat = Mat4::translate(pos[0], pos[1], pos[2]);
        if rot_deg[2].abs() > 1e-6 {
            mat = mat.mul(&Mat4::rot_z(rot_deg[2].to_radians()));
        }
        if rot_deg[1].abs() > 1e-6 {
            mat = mat.mul(&Mat4::rot_y(rot_deg[1].to_radians()));
        }
        if rot_deg[0].abs() > 1e-6 {
            mat = mat.mul(&Mat4::rot_x(rot_deg[0].to_radians()));
        }
        if (scl[0] - 1.0).abs() > 1e-6 || (scl[1] - 1.0).abs() > 1e-6 || (scl[2] - 1.0).abs() > 1e-6 {
            mat = mat.mul(&Mat4::scale(scl[0], scl[1], scl[2]));
        }
        mat
    }

    #[inline]
    /// Exact 4x4 Gauss-Jordan matrix inversion for row-major `Mat4` (identity fallback if singular).
    pub fn inverse(&self) -> Mat4 {
        let mut a = [[0.0f64; 8]; 4];
        for r in 0..4 {
            for c in 0..4 {
                a[r][c] = self.m[r][c] as f64;
                a[r][c + 4] = if r == c { 1.0 } else { 0.0 };
            }
        }
        for col in 0..4 {
            let (mut piv, mut best) = (col, a[col][col].abs());
            for (r, row) in a.iter().enumerate().skip(col + 1) {
                if row[col].abs() > best { best = row[col].abs(); piv = r; }
            }
            if best < 1e-12 { return Mat4::identity(); }
            if piv != col { a.swap(col, piv); }
            let inv_d = 1.0 / a[col][col];
            for v in a[col].iter_mut().skip(col) { *v *= inv_d; }
            for r in 0..4 {
                if r == col { continue; }
                let f = a[r][col];
                if f.abs() > 1e-15 {
                    for c in col..8 { a[r][c] -= f * a[col][c]; }
                }
            }
        }
        let mut out = [[0.0f32; 4]; 4];
        for r in 0..4 {
            for c in 0..4 { out[r][c] = a[r][c + 4] as f32; }
        }
        Mat4 { m: out }
    }

    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        Vec3::new(
            self.m[0][0] * p.x + self.m[0][1] * p.y + self.m[0][2] * p.z + self.m[0][3],
            self.m[1][0] * p.x + self.m[1][1] * p.y + self.m[1][2] * p.z + self.m[1][3],
            self.m[2][0] * p.x + self.m[2][1] * p.y + self.m[2][2] * p.z + self.m[2][3],
        )
    }

    /// Compute inverse-transpose of upper 3x3 for normal transformation.
    pub fn normal_matrix(&self) -> [[f32; 3]; 3] {
        let a = self.m;
        let c00 = a[1][1] * a[2][2] - a[1][2] * a[2][1];
        let c01 = -(a[1][0] * a[2][2] - a[1][2] * a[2][0]);
        let c02 = a[1][0] * a[2][1] - a[1][1] * a[2][0];
        let det = a[0][0] * c00 + a[0][1] * c01 + a[0][2] * c02;
        if det.abs() < 1e-8 {
            return [
                [a[0][0], a[0][1], a[0][2]],
                [a[1][0], a[1][1], a[1][2]],
                [a[2][0], a[2][1], a[2][2]],
            ];
        }
        let inv = 1.0 / det;
        let c10 = -(a[0][1] * a[2][2] - a[0][2] * a[2][1]);
        let c11 = a[0][0] * a[2][2] - a[0][2] * a[2][0];
        let c12 = -(a[0][0] * a[2][1] - a[0][1] * a[2][0]);
        let c20 = a[0][1] * a[1][2] - a[0][2] * a[1][1];
        let c21 = -(a[0][0] * a[1][2] - a[0][2] * a[1][0]);
        let c22 = a[0][0] * a[1][1] - a[0][1] * a[1][0];
        // Inverse-transpose is simply cofactor matrix / det!
        [
            [c00 * inv, c01 * inv, c02 * inv],
            [c10 * inv, c11 * inv, c12 * inv],
            [c20 * inv, c21 * inv, c22 * inv],
        ]
    }

    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
        let f = (target - eye).normalized();
        let r = f.cross(up).normalized();
        let u = r.cross(f);
        Mat4 {
            m: [
                [r.x, r.y, r.z, -r.dot(eye)],
                [u.x, u.y, u.z, -u.dot(eye)],
                [-f.x, -f.y, -f.z, f.dot(eye)],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn isometric_camera(yaw_deg: f32, pitch_deg: f32, target: Vec3, distance: f32) -> Mat4 {
        let yaw = yaw_deg.to_radians();
        let pitch = pitch_deg.to_radians();
        let cp = pitch.cos();
        let eye = Vec3::new(
            target.x + distance * yaw.sin() * cp,
            target.y + distance * pitch.sin(),
            target.z + distance * yaw.cos() * cp,
        );
        Self::look_at(eye, target, Vec3::UP)
    }
}

#[inline]
pub fn transform_normal_mat3(n: Vec3, nm: &[[f32; 3]; 3]) -> Vec3 {
    Vec3::new(
        nm[0][0] * n.x + nm[0][1] * n.y + nm[0][2] * n.z,
        nm[1][0] * n.x + nm[1][1] * n.y + nm[1][2] * n.z,
        nm[2][0] * n.x + nm[2][1] * n.y + nm[2][2] * n.z,
    )
    .normalized()
}

pub fn compute_vertex_normals(verts: &[Vec3], faces: &[[u32; 3]]) -> Vec<Vec3> {
    let mut normals = vec![Vec3::ZERO; verts.len()];
    for &[a, b, c] in faces {
        let v0 = verts[a as usize];
        let v1 = verts[b as usize];
        let v2 = verts[c as usize];
        let fnrm = (v1 - v0).cross(v2 - v0);
        normals[a as usize] = normals[a as usize] + fnrm;
        normals[b as usize] = normals[b as usize] + fnrm;
        normals[c as usize] = normals[c as usize] + fnrm;
    }
    for n in &mut normals {
        *n = n.normalized();
    }
    normals
}

pub fn catmull_rom_chain(points: &[Vec3], subdivisions: usize) -> Vec<Vec3> {
    if points.len() < 2 {
        return points.to_vec();
    }
    if points.len() == 2 {
        let mut out = Vec::with_capacity(subdivisions + 1);
        for s in 0..=subdivisions {
            let t = s as f32 / subdivisions.max(1) as f32;
            out.push(points[0].lerp(points[1], t));
        }
        return out;
    }
    let mut ext = Vec::with_capacity(points.len() + 2);
    ext.push(points[0] + (points[0] - points[1]));
    ext.extend_from_slice(points);
    let last = points.len() - 1;
    ext.push(points[last] + (points[last] - points[last - 1]));

    let mut out = Vec::new();
    for i in 1..(ext.len() - 2) {
        let (p0, p1, p2, p3) = (ext[i - 1], ext[i], ext[i + 1], ext[i + 2]);
        let n = if i < ext.len() - 3 { subdivisions } else { subdivisions + 1 };
        for s in 0..n {
            let t = s as f32 / subdivisions.max(1) as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let val = (p1 * 2.0
                + (p2 - p0) * t
                + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
                + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
                * 0.5;
            out.push(val);
        }
    }
    out
}
