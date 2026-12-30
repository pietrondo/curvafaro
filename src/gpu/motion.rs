//! SH-4 camera matrix extraction & reprojection motion-vector math (`v0.3.0`).
//!
//! Dreamcast's PowerVR2 Tile Accelerator receives already-projected 2D screen-space
//! vertices `(x, y, 1/w)`. To feed temporal upscalers such as NVIDIA DLSS / Streamline,
//! we derive per-pixel 2D motion vectors by reprojecting depth samples from the
//! current frame through `reproj = prev_vp * inverse(curr_vp)`.
//!
//! Matrices follow the SH-4 `XMTRX` (`FTRV`) column-major layout: element `(row, col)`
//! is stored at `m[col * 4 + row]`.

/// SH-4 `FPSCR.FR` bit selecting which FP register bank acts as `XMTRX`.
const FPSCR_FR: u32 = 1 << 21;

/// Column-major 4x4 matrix matching SH-4 `XMTRX` (`m[col * 4 + row]`).
pub type Mat4 = [f32; 16];

/// Identity 4x4 matrix.
pub const IDENTITY: Mat4 = [
    1.0, 0.0, 0.0, 0.0, // col 0
    0.0, 1.0, 0.0, 0.0, // col 1
    0.0, 0.0, 1.0, 0.0, // col 2
    0.0, 0.0, 0.0, 1.0, // col 3
];

/// Multiplies two column-major 4x4 matrices (`a * b`).
pub fn mat4_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut acc = 0.0f64;
            for k in 0..4 {
                acc += a[k * 4 + row] as f64 * b[col * 4 + k] as f64;
            }
            out[col * 4 + row] = acc as f32;
        }
    }
    out
}

/// Transforms a homogeneous 4D vector `(x, y, z, w)` by a column-major `Mat4`.
pub fn mat4_mul_vec4(m: &Mat4, v: [f32; 4]) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for row in 0..4 {
        let mut acc = 0.0f64;
        for col in 0..4 {
            acc += m[col * 4 + row] as f64 * v[col] as f64;
        }
        out[row] = acc as f32;
    }
    out
}

/// Inverts a column-major 4x4 matrix using Gauss-Jordan elimination in `f64`.
/// Returns `None` if the matrix is singular or contains non-finite values.
pub fn mat4_inverse(m: &Mat4) -> Option<Mat4> {
    if !m.iter().all(|v| v.is_finite()) {
        return None;
    }
    let mut aug = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            aug[r][c] = m[c * 4 + r] as f64;
        }
        aug[r][4 + r] = 1.0;
    }

    for col in 0..4 {
        let mut pivot_row = col;
        let mut best = aug[col][col].abs();
        for r in (col + 1)..4 {
            let v = aug[r][col].abs();
            if v > best {
                best = v;
                pivot_row = r;
            }
        }
        if best < 1e-10 {
            return None;
        }
        if pivot_row != col {
            aug.swap(col, pivot_row);
        }
        let inv_diag = 1.0 / aug[col][col];
        for j in col..8 {
            aug[col][j] *= inv_diag;
        }
        for r in 0..4 {
            if r == col {
                continue;
            }
            let factor = aug[r][col];
            if factor == 0.0 {
                continue;
            }
            for j in col..8 {
                aug[r][j] -= factor * aug[col][j];
            }
        }
    }

    let mut out = [0.0f32; 16];
    for r in 0..4 {
        for c in 0..4 {
            let v = aug[r][4 + c] as f32;
            if !v.is_finite() {
                return None;
            }
            out[c * 4 + r] = v;
        }
    }
    Some(out)
}

/// Returns true if `m` looks like a plausible finite, non-degenerate camera VP matrix.
pub fn is_valid_camera_matrix(m: &Mat4) -> bool {
    if !m.iter().all(|v| v.is_finite()) {
        return false;
    }
    let norm_sq: f64 = m.iter().map(|&v| (v as f64) * (v as f64)).sum();
    if norm_sq < 1e-6 || norm_sq > 1e12 {
        return false;
    }
    mat4_inverse(m).is_some()
}

/// Extracts the active SH-4 `XMTRX` register bank as a column-major `Mat4` if valid.
pub fn extract_sh4_xmtrx(fr: &[u32; 16], xf: &[u32; 16], fpscr: u32) -> Option<Mat4> {
    let bank = if fpscr & FPSCR_FR != 0 { fr } else { xf };
    let mut m = [0.0f32; 16];
    for (i, &bits) in bank.iter().enumerate() {
        m[i] = f32::from_bits(bits);
    }
    is_valid_camera_matrix(&m).then_some(m)
}

/// Tracks previous/current camera VP matrices and builds reprojection matrices for motion vectors.
#[derive(Clone, Debug, Default)]
pub struct CameraMotionTracker {
    prev_vp: Option<Mat4>,
    curr_vp: Option<Mat4>,
    /// Maximum allowed element-wise delta before treating the frame as a camera cut.
    cut_threshold: f32,
}

/// Builds a column-major right-handed perspective projection matrix for D3D `[0, 1]` depth.
pub fn perspective(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let nf = 1.0 / (near - far);
    [
        f / aspect.max(1e-4), 0.0, 0.0, 0.0, // col 0
        0.0, f, 0.0, 0.0, // col 1
        0.0, 0.0, far * nf, -1.0, // col 2
        0.0, 0.0, far * near * nf, 0.0, // col 3
    ]
}

/// Default Dreamcast 4:3 perspective projection (`55°` vertical FOV).
pub fn perspective_4x3() -> Mat4 {
    perspective(55.0f32.to_radians(), 4.0 / 3.0, 0.5, 1000.0)
}

/// True when `m` is a pure rigid/affine view matrix (row 3 is `[0, 0, 0, 1]`).
pub fn is_affine_view_matrix(m: &Mat4) -> bool {
    m[3].abs() < 1e-4 && m[7].abs() < 1e-4 && m[11].abs() < 1e-4 && (m[15] - 1.0).abs() < 1e-3
}

/// Pushes the camera matrix for the current frame.
impl CameraMotionTracker {
    pub fn new() -> Self {
        Self {
            prev_vp: None,
            curr_vp: None,
            cut_threshold: 50.0,
        }
    }

    pub fn reset(&mut self) {
        self.prev_vp = None;
        self.curr_vp = None;
    }

    /// Pushes the camera VP (or affine view) matrix for the current frame.
    /// Pure affine SH-4 `XMTRX` view matrices (like Sega GT's) are automatically
    /// promoted to `proj_4x3 * view` so depth reprojection is perspective-accurate.
    /// Returns `prev_vp * inv(curr_vp)` when history is valid and not a camera cut.
    pub fn update(&mut self, curr: Mat4) -> Option<Mat4> {
        if !is_valid_camera_matrix(&curr) {
            self.reset();
            return None;
        }
        let curr_vp = if is_affine_view_matrix(&curr) {
            mat4_mul(&perspective_4x3(), &curr)
        } else {
            curr
        };
        let prev = self.curr_vp.replace(curr_vp);
        self.prev_vp = prev;
        let prev = prev?;
        let max_delta = prev
            .iter()
            .zip(curr_vp.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        if max_delta > self.cut_threshold {
            return None;
        }
        let inv_curr = mat4_inverse(&curr_vp)?;
        Some(mat4_mul(&prev, &inv_curr))
    }

    /// Computes normalized UV-space motion vector `(du, dv)` from a current-frame
    /// UV coordinate and depth `z_ndc` using `reproj = prev_vp * inv(curr_vp)`.
    pub fn reproject_uv(reproj: &Mat4, uv: [f32; 2], z_ndc: f32) -> [f32; 2] {
        let ndc_x = uv[0] * 2.0 - 1.0;
        let ndc_y = 1.0 - uv[1] * 2.0;
        let prev_clip = mat4_mul_vec4(reproj, [ndc_x, ndc_y, z_ndc, 1.0]);
        let inv_w = if prev_clip[3].abs() > 1e-6 {
            1.0 / prev_clip[3]
        } else {
            return [0.0, 0.0];
        };
        let prev_ndc_x = prev_clip[0] * inv_w;
        let prev_ndc_y = prev_clip[1] * inv_w;
        let prev_u = prev_ndc_x * 0.5 + 0.5;
        let prev_v = 0.5 - prev_ndc_y * 0.5;
        [prev_u - uv[0], prev_v - uv[1]]
    }
}

/// HLSL pixel shader computing per-pixel UV-space motion vectors (`RG16F`) from
/// the D32 depth buffer and `reproj = prev_vp * inverse(curr_vp)`.
pub const HLSL_MOTION_REPROJECTION: &str = r#"
cbuffer MotionCB : register(b0) {
    float4x4 reproj;
    float2 screen_size;
    float valid_history;
    float pad0;
};

struct FSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

Texture2D<float> depth_tex : register(t0);
SamplerState pt_samp : register(s0);

float2 ps_motion(FSOut i) : SV_Target {
    if (valid_history < 0.5) {
        return float2(0.0, 0.0);
    }
    float z_ndc = depth_tex.Sample(pt_samp, i.uv);
    float4 curr_ndc = float4(i.uv.x * 2.0 - 1.0, 1.0 - i.uv.y * 2.0, z_ndc, 1.0);
    float4 prev_clip = mul(reproj, curr_ndc);
    if (abs(prev_clip.w) < 1e-6) {
        return float2(0.0, 0.0);
    }
    float2 prev_ndc = prev_clip.xy / prev_clip.w;
    float2 prev_uv = float2(prev_ndc.x * 0.5 + 0.5, 0.5 - prev_ndc.y * 0.5);
    return prev_uv - i.uv;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn translate(tx: f32, ty: f32, tz: f32) -> Mat4 {
        let mut m = IDENTITY;
        m[12] = tx;
        m[13] = ty;
        m[14] = tz;
        m
    }

    #[test]
    fn mat4_inverse_recovers_identity() {
        let m = [
            2.0, 0.0, 0.0, 0.0, // col 0
            0.0, 1.5, 0.0, 0.0, // col 1
            0.0, 0.0, -1.2, -1.0, // col 2
            0.25, -0.5, -0.3, 1.0, // col 3
        ];
        let inv = mat4_inverse(&m).expect("matrix must be invertible");
        let prod = mat4_mul(&m, &inv);
        for r in 0..4 {
            for c in 0..4 {
                let expected = if r == c { 1.0 } else { 0.0 };
                let got = prod[c * 4 + r];
                assert!((got - expected).abs() < 1e-5, "({r},{c}) expected {expected}, got {got}");
            }
        }
    }

    #[test]
    fn motion_tracker_computes_exact_translation_uv_shift() {
        let mut tracker = CameraMotionTracker::new();
        assert!(tracker.update(translate(0.0, 0.0, 0.0)).is_none());

        // Camera shifts right by +0.2 in view space; promoted through perspective_4x3()
        // (focal_x = 1/tan(27.5deg) / (4/3) ~= 1.44146), at z_ndc = 0.5 UV shifts by ~ -0.14415.
        let reproj = tracker
            .update(translate(0.2, 0.0, 0.0))
            .expect("second frame must yield reprojection matrix");
        let mv = CameraMotionTracker::reproject_uv(&reproj, [0.5, 0.5], 0.5);
        assert!((mv[0] - (-0.144_145_7)).abs() < 1e-4, "expected perspective du~-0.1441, got {mv:?}");
        assert!(mv[1].abs() < 1e-5, "expected dv=0.0, got {mv:?}");
    }

    #[test]
    fn motion_tracker_invalidates_on_camera_cut() {
        let mut tracker = CameraMotionTracker::new();
        assert!(tracker.update(translate(0.0, 0.0, 0.0)).is_none());
        assert!(tracker.update(translate(200.0, 0.0, 0.0)).is_none());
    }

    #[test]
    fn extract_sh4_xmtrx_respects_fpscr_fr_bit() {
        let fr = [0u32; 16]; // singular / invalid
        let xf = IDENTITY.map(f32::to_bits);
        assert!(extract_sh4_xmtrx(&fr, &xf, 0).is_some());
        assert!(extract_sh4_xmtrx(&fr, &xf, FPSCR_FR).is_none());
    }

    #[test]
    fn real_sega_gt_affine_xmtrx_promotes_to_perspective_vp() {
        // Real camera frames captured from Sega GT PAL (scene=1645 & scene=1646).
        let v1: Mat4 = [
            0.038, 0.063, -0.997, 0.0,
            0.000, -0.998, -0.064, 0.0,
            -0.999, 0.002, -0.038, 0.0,
            0.000, 16.755, 1.067, 1.0,
        ];
        let v2: Mat4 = [
            0.055, 0.063, -0.996, 0.0,
            0.000, -0.998, -0.064, 0.0,
            -0.998, 0.004, -0.055, 0.0,
            0.000, 16.758, 1.067, 1.0,
        ];
        assert!(is_affine_view_matrix(&v1));
        assert!(is_valid_camera_matrix(&perspective_4x3()));

        let mut tracker = CameraMotionTracker::new();
        assert!(tracker.update(v1).is_none());
        let reproj = tracker.update(v2).expect("must produce perspective reprojection");
        let mv = CameraMotionTracker::reproject_uv(&reproj, [0.5, 0.5], 0.5);
        assert!(mv[0].is_finite() && mv[1].is_finite());
        assert!(mv[0].abs() + mv[1].abs() > 1e-4, "expected non-zero motion vector, got {mv:?}");
    }
}
