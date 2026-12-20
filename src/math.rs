use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vector2 {
    pub x: f32,
    pub y: f32,
}

impl Vector2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn dot(self, v: Self) -> f32 {
        self.x * v.x + self.y * v.y
    }
    pub fn length_sqr(self) -> f32 {
        self.dot(self)
    }
    pub fn length(self) -> f32 {
        self.length_sqr().sqrt()
    }
    pub fn normalize(&mut self) {
        let len = self.length();
        if len > 0.0 {
            self.x /= len;
            self.y /= len;
        }
    }
    pub fn normalized(self) -> Self {
        let mut out = self;
        out.normalize();
        out
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vector3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn dot(self, v: Self) -> f32 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }
    pub fn cross(self, v: Self) -> Self {
        Self {
            x: self.y * v.z - self.z * v.y,
            y: self.z * v.x - self.x * v.z,
            z: self.x * v.y - self.y * v.x,
        }
    }
    pub fn length_sqr(self) -> f32 {
        self.dot(self)
    }
    pub fn length(self) -> f32 {
        self.length_sqr().sqrt()
    }
    pub fn length_2d(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn normalize(&mut self) {
        let len = self.length();
        if len > 0.0 {
            self.x /= len;
            self.y /= len;
            self.z /= len;
        }
    }
    pub fn normalized(self) -> Self {
        let mut out = self;
        out.normalize();
        out
    }
    pub fn distance(self, v: Self) -> f32 {
        (self - v).length()
    }
    pub fn distance_sqr(self, v: Self) -> f32 {
        (self - v).length_sqr()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quaternion {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Quaternion {
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }
    pub fn rotate_vector(self, v: Vector3) -> Vector3 {
        let u = Vector3::new(self.x, self.y, self.z);
        let s = self.w;
        let uv = u.cross(v);
        v + uv * (2.0 * s) + u.cross(uv) * 2.0
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Matrix4x4 {
    pub mat: [[f32; 4]; 4],
}

impl Matrix4x4 {
    pub fn row(&self, index: usize) -> &[f32; 4] {
        &self.mat[index]
    }
    pub fn row_mut(&mut self, index: usize) -> &mut [f32; 4] {
        &mut self.mat[index]
    }
}

macro_rules! impl_vec_ops {
    ($ty:ty, [$($field:ident),+]) => {
        impl Add for $ty {
            type Output = Self;
            fn add(self, v: Self) -> Self {
                Self { $($field: self.$field + v.$field),+ }
            }
        }
        impl Sub for $ty {
            type Output = Self;
            fn sub(self, v: Self) -> Self {
                Self { $($field: self.$field - v.$field),+ }
            }
        }
        impl Mul<f32> for $ty {
            type Output = Self;
            fn mul(self, scalar: f32) -> Self {
                Self { $($field: self.$field * scalar),+ }
            }
        }
        impl Div<f32> for $ty {
            type Output = Self;
            fn div(self, scalar: f32) -> Self {
                Self { $($field: self.$field / scalar),+ }
            }
        }
        impl Neg for $ty {
            type Output = Self;
            fn neg(self) -> Self {
                Self { $($field: -self.$field),+ }
            }
        }
        impl MulAssign<f32> for $ty {
            fn mul_assign(&mut self, scalar: f32) {
                $(self.$field *= scalar;)+
            }
        }
        impl DivAssign<f32> for $ty {
            fn div_assign(&mut self, scalar: f32) {
                $(self.$field /= scalar;)+
            }
        }
        impl AddAssign for $ty {
            fn add_assign(&mut self, v: Self) {
                $(self.$field += v.$field;)+
            }
        }
        impl SubAssign for $ty {
            fn sub_assign(&mut self, v: Self) {
                $(self.$field -= v.$field;)+
            }
        }
    };
}

impl_vec_ops!(Vector2, [x, y]);
impl_vec_ops!(Vector3, [x, y, z]);

pub fn deg_to_rad(degrees: f32) -> f32 {
    degrees * std::f32::consts::PI / 180.0
}

pub fn rad_to_deg(radians: f32) -> f32 {
    radians * 180.0 / std::f32::consts::PI
}

/// Wraps into (-180, 180] the way the game's angle normalization does.
/// Uses one remainder instead of a loop, so huge or non-finite input cannot
/// stall the caller.
pub fn normalize_yaw(yaw: f32) -> f32 {
    if !yaw.is_finite() {
        return 0.0;
    }
    let wrapped = (yaw + 180.0).rem_euclid(360.0) - 180.0;
    if wrapped <= -180.0 {
        wrapped + 360.0
    } else {
        wrapped
    }
}

pub fn normalize_angle(angle: &mut f32) {
    *angle = normalize_yaw(*angle);
}

pub fn normalize_angles(angles: &mut Vector3) {
    normalize_angle(&mut angles.x);
    normalize_angle(&mut angles.y);
    angles.z = normalize_yaw(angles.z);
}

pub fn angle_vectors_left(
    angles: &Vector3,
    forward: Option<&mut Vector3>,
    left: Option<&mut Vector3>,
    up: Option<&mut Vector3>,
) {
    let (sy, cy) = (deg_to_rad(angles.y).sin(), deg_to_rad(angles.y).cos());
    let (sp, cp) = (deg_to_rad(angles.x).sin(), deg_to_rad(angles.x).cos());
    if let Some(out) = forward {
        *out = Vector3::new(cp * cy, cp * sy, -sp);
    }
    if let Some(out) = left {
        *out = Vector3::new(-sy, cy, 0.0);
    }
    if let Some(out) = up {
        *out = Vector3::new(sp * cy, sp * sy, cp);
    }
}

pub fn angle_vectors_2d(yaw: f32, forward: &mut Vector3, right: &mut Vector3) {
    let (sy, cy) = (deg_to_rad(yaw).sin(), deg_to_rad(yaw).cos());
    *forward = Vector3::new(cy, sy, 0.0);
    *right = Vector3::new(-sy, cy, 0.0);
}

pub fn vector_to_angle(forward: &Vector3) -> Vector3 {
    let mut angles = Vector3::default();
    if forward.x == 0.0 && forward.y == 0.0 {
        angles.x = if forward.z > 0.0 { -90.0 } else { 90.0 };
        angles.y = 0.0;
        return angles;
    }
    angles.x = rad_to_deg((-forward.z).atan2(forward.length_2d()));
    angles.y = rad_to_deg(forward.y.atan2(forward.x));
    angles.z = 0.0;
    angles
}

pub fn calculate_angle(src: &Vector3, dst: &Vector3) -> Vector3 {
    vector_to_angle(&(*dst - *src))
}

pub fn angle_distance(from: &Vector3, to: &Vector3) -> f32 {
    let delta = Vector3::new(
        normalize_yaw(to.x - from.x),
        normalize_yaw(to.y - from.y),
        normalize_yaw(to.z - from.z),
    );
    delta.length()
}
