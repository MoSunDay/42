//! Pure-functional unit quaternion math matching `Mat4::trs` intrinsic Z-Y-X Euler order.
//!
//! Eliminates Euler gimbal-lock twists during wide weapon swings, 180-degree turns, and
//! animation cross-fade blending via shortest-arc spherical linear interpolation (`slerp`).

use super::math3d::Mat4;

/// Unit quaternion `(x, y, z, w)` representing a 3D rotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    #[inline]
    pub fn dot(self, o: Quat) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    #[inline]
    pub fn normalized(self) -> Quat {
        let len = self.dot(self).sqrt();
        if len < 1e-8 {
            Self::IDENTITY
        } else {
            let inv = 1.0 / len;
            Quat::new(self.x * inv, self.y * inv, self.z * inv, self.w * inv)
        }
    }

    /// Hamilton product `self * rhs` (applies `rhs` first, then `self`, matching `Mat4::mul`).
    #[inline]
    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, r: Quat) -> Quat {
        Quat::new(
            self.w * r.x + self.x * r.w + self.y * r.z - self.z * r.y,
            self.w * r.y - self.x * r.z + self.y * r.w + self.z * r.x,
            self.w * r.z + self.x * r.y - self.y * r.x + self.z * r.w,
            self.w * r.w - self.x * r.x - self.y * r.y - self.z * r.z,
        )
    }

    /// Construct from intrinsic Z-Y-X Euler angles in degrees (`rot_z * rot_y * rot_x`),
    /// matching `Mat4::trs(pos, [rx, ry, rz], scl)` verbatim.
    #[inline]
    pub fn from_euler_zyx_deg(rot_deg: [f32; 3]) -> Quat {
        let (sx, cx) = (rot_deg[0].to_radians() * 0.5).sin_cos();
        let (sy, cy) = (rot_deg[1].to_radians() * 0.5).sin_cos();
        let (sz, cz) = (rot_deg[2].to_radians() * 0.5).sin_cos();
        let qz = Quat::new(0.0, 0.0, sz, cz);
        let qy = Quat::new(0.0, sy, 0.0, cy);
        let qx = Quat::new(sx, 0.0, 0.0, cx);
        qz.mul(qy).mul(qx).normalized()
    }

    /// Convert unit quaternion to row-major 4x4 rotation matrix matching `Mat4`.
    #[inline]
    pub fn to_mat4(self) -> Mat4 {
        let q = self.normalized();
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let xx = x * x;
        let yy = y * y;
        let zz = z * z;
        let xy = x * y;
        let xz = x * z;
        let yz = y * z;
        let wx = w * x;
        let wy = w * y;
        let wz = w * z;
        Mat4 {
            m: [
                [1.0 - 2.0 * (yy + zz), 2.0 * (xy - wz), 2.0 * (xz + wy), 0.0],
                [2.0 * (xy + wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz - wx), 0.0],
                [2.0 * (xz - wy), 2.0 * (yz + wx), 1.0 - 2.0 * (xx + yy), 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    /// Extract intrinsic Z-Y-X Euler angles in degrees (`[rx, ry, rz]`) matching `Mat4::trs`.
    #[inline]
    pub fn to_euler_zyx_deg(self) -> [f32; 3] {
        let m = self.to_mat4().m;
        let sin_y = (-m[2][0]).clamp(-1.0, 1.0);
        let ry = sin_y.asin();
        let (rx, rz) = if sin_y.abs() < 0.99999 {
            (m[2][1].atan2(m[2][2]), m[1][0].atan2(m[0][0]))
        } else {
            // Gimbal lock fallback: fold roll into X while preserving exact rotation matrix.
            ((-m[1][2]).atan2(m[1][1]), 0.0)
        };
        [rx.to_degrees(), ry.to_degrees(), rz.to_degrees()]
    }

    /// Shortest-arc spherical linear interpolation (`t in 0.0..=1.0`).
    #[inline]
    pub fn slerp(self, other: Quat, t: f32) -> Quat {
        let u = t.clamp(0.0, 1.0);
        let a = self.normalized();
        let mut b = other.normalized();
        let mut dot = a.dot(b);
        if dot < 0.0 {
            b = Quat::new(-b.x, -b.y, -b.z, -b.w);
            dot = -dot;
        }
        if dot > 0.9995 {
            return Quat::new(
                a.x + (b.x - a.x) * u,
                a.y + (b.y - a.y) * u,
                a.z + (b.z - a.z) * u,
                a.w + (b.w - a.w) * u,
            )
            .normalized();
        }
        let theta_0 = dot.clamp(-1.0, 1.0).acos();
        let sin_theta_0 = theta_0.sin().max(1e-6);
        let theta = theta_0 * u;
        let s0 = (theta_0 - theta).sin() / sin_theta_0;
        let s1 = theta.sin() / sin_theta_0;
        Quat::new(
            a.x * s0 + b.x * s1,
            a.y * s0 + b.y * s1,
            a.z * s0 + b.z * s1,
            a.w * s0 + b.w * s1,
        )
        .normalized()
    }
}

/// Shortest-arc quaternion SLERP between two intrinsic Z-Y-X Euler degree triples.
#[inline]
pub fn slerp_euler_zyx_deg(a_deg: [f32; 3], b_deg: [f32; 3], t: f32) -> [f32; 3] {
    if t <= 1e-6 {
        return a_deg;
    }
    if t >= 1.0 - 1e-6 {
        return b_deg;
    }
    let qa = Quat::from_euler_zyx_deg(a_deg);
    let qb = Quat::from_euler_zyx_deg(b_deg);
    qa.slerp(qb, t).to_euler_zyx_deg()
}
