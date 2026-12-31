/// Enumerates DXGI adapters and selects the highest-VRAM hardware GPU (preferring discrete NVIDIA/AMD).
fn pick_best_adapter(dxgi_dll: HModule) -> Option<(ComPtr, GpuInfo)> {
    let create_factory: FnCreateDxgiFactory1 = unsafe {
        let p = GetProcAddress(dxgi_dll, c"CreateDXGIFactory1".as_ptr());
        if p.is_null() {
            return None;
        }
        std::mem::transmute(p)
    };
    let mut factory: ComPtr = null_mut();
    if unsafe { create_factory(&IID_IDXGIFACTORY1, &mut factory) } < 0 || factory.is_null() {
        return None;
    }

    let enum_adapters1: unsafe extern "system" fn(ComPtr, u32, *mut ComPtr) -> HResult =
        unsafe { std::mem::transmute(vtbl(factory, 12)) };

    let mut best: Option<(ComPtr, GpuInfo, usize)> = None;
    for i in 0u32..16 {
        let mut adapter: ComPtr = null_mut();
        if unsafe { enum_adapters1(factory, i, &mut adapter) } < 0 || adapter.is_null() {
            break;
        }
        let get_desc1: unsafe extern "system" fn(ComPtr, *mut DxgiAdapterDesc1) -> HResult =
            unsafe { std::mem::transmute(vtbl(adapter, 10)) };
        let mut desc: DxgiAdapterDesc1 = unsafe { std::mem::zeroed() };
        if unsafe { get_desc1(adapter, &mut desc) } < 0 {
            unsafe { com_release(adapter) };
            continue;
        }
        if (desc.flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0 {
            unsafe { com_release(adapter) };
            continue;
        }
        let name_len = desc.description.iter().position(|&c| c == 0).unwrap_or(128);
        let name = String::from_utf16_lossy(&desc.description[..name_len]);
        let is_nvidia = desc.vendor_id == 0x10DE || name.to_ascii_uppercase().contains("NVIDIA");
        let vram_mb = (desc.dedicated_video_memory / (1024 * 1024)) as u32;
        let score = desc.dedicated_video_memory + if is_nvidia { 1 } else { 0 };
        let replace = match &best {
            None => true,
            Some((_, _, best_score)) => score > *best_score,
        };
        if replace {
            if let Some((old, _, _)) = best.take() {
                unsafe { com_release(old) };
            }
            let dlss = probe_dlss_runtime(is_nvidia);
            best = Some((
                adapter,
                GpuInfo {
                    backend: "GPU D3D11",
                    adapter_name: name,
                    vram_mb,
                    is_nvidia,
                    dlss,
                },
                score,
            ));
        } else {
            unsafe { com_release(adapter) };
        }
    }
    unsafe { com_release(factory) };
    best.map(|(a, info, _)| (a, info))
}

const HLSL_PVR2: &str = r#"
cbuffer BatchCB : register(b0) {
    float screen_w;
    float screen_h;
    float alpha_ref;
    uint flags;
};

struct VSIn {
    float3 pos  : POSITION;
    float2 uv   : TEXCOORD0;
    float4 base : COLOR0;
    float4 off  : COLOR1;
};

struct VSOut {
    float4 pos  : SV_Position;
    float2 uv   : TEXCOORD0;
    float4 base : COLOR0;
    float4 off  : COLOR1;
};

VSOut vs_pvr2(VSIn v) {
    VSOut o;
    float ndc_x = (v.pos.x / screen_w) * 2.0 - 1.0;
    float ndc_y = 1.0 - (v.pos.y / screen_h) * 2.0;
    float inv_w = max(v.pos.z, 1e-6);
    float w = 1.0 / inv_w;
    float z_ndc = saturate(inv_w / (1.0 + inv_w));
    o.pos = float4(ndc_x * w, ndc_y * w, z_ndc * w, w);
    o.uv = v.uv;
    o.base = v.base;
    o.off = v.off;
    return o;
}

Texture2D tex0 : register(t0);
SamplerState samp0 : register(s0);

float2 apply_uv(float2 uv, uint f) {
    // clamp_u = bit 8, clamp_v = bit 9, flip_u = bit 6, flip_v = bit 7
    float u = uv.x;
    float v = uv.y;
    if ((f & 256u) != 0u) {
        u = saturate(u);
    } else if ((f & 64u) != 0u) {
        float fu = abs(fmod(u, 2.0));
        u = (fu > 1.0) ? (2.0 - fu) : fu;
    } else {
        u = frac(u);
    }
    if ((f & 512u) != 0u) {
        v = saturate(v);
    } else if ((f & 128u) != 0u) {
        float fv = abs(fmod(v, 2.0));
        v = (fv > 1.0) ? (2.0 - fv) : fv;
    } else {
        v = frac(v);
    }
    return float2(u, v);
}

float4 ps_pvr2(VSOut i) : SV_Target {
    float4 col = i.base;
    bool has_tex = (flags & 1u) != 0u;
    if (has_tex) {
        float2 uv = apply_uv(i.uv, flags);
        float4 tc = tex0.Sample(samp0, uv);
        if ((flags & 1024u) != 0u) {
            // Decode PVR2 YUV422 (R=Y, G=U, B=V) on GPU using Dreamcast BT.601 coefficients.
            float yy = tc.r * 255.0;
            float uu = tc.g * 255.0 - 128.0;
            float vv = tc.b * 255.0 - 128.0;
            tc.r = saturate((yy + 1.375 * vv) / 255.0);
            tc.g = saturate((yy - 0.34375 * uu - 0.6875 * vv) / 255.0);
            tc.b = saturate((yy + 1.71875 * uu) / 255.0);
            tc.a = 1.0;
        }
        if ((flags & 8u) != 0u) {
            tc.a = 1.0;
        }
        uint inst = (flags >> 1u) & 3u;
        if (inst == 0u) {
            // Decal
            col = tc;
        } else if (inst == 1u) {
            // Modulate
            col = float4(tc.rgb * i.base.rgb, tc.a);
        } else if (inst == 2u) {
            // DecalAlpha
            col = float4(tc.rgb * tc.a + i.base.rgb * (1.0 - tc.a), i.base.a);
        } else {
            // ModulateAlpha
            col = tc * i.base;
        }
        if ((flags & 32u) != 0u) {
            col.rgb = saturate(col.rgb + i.off.rgb);
        }
    }
    if ((flags & 16u) != 0u && col.a < alpha_ref) {
        discard;
    }
    return saturate(col);
}
"#;

const HLSL_UPSCALE: &str = r#"
cbuffer UpscaleCB : register(b0) {
    float tex_w;
    float tex_h;
    float inv_w;
    float inv_h;
    uint mode;
    float sharpness;
    uint flags;
    float uv_scale_y;
};

struct FSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

FSOut vs_fullscreen(uint vid : SV_VertexID) {
    FSOut o;
    float2 uv = float2((vid << 1) & 2, vid & 2);
    o.uv = uv;
    o.pos = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    return o;
}

Texture2D src_tex : register(t0);
Texture2D<float> depth_tex : register(t1);
SamplerState lin_samp : register(s0);
SamplerState pt_samp  : register(s1);

float luma(float3 c) {
    return dot(c, float3(0.299, 0.587, 0.114));
}

float4 cubic_weights(float f) {
    float f2 = f * f;
    float f3 = f2 * f;
    return float4(
        -0.5 * f3 + f2 - 0.5 * f,
         1.5 * f3 - 2.5 * f2 + 1.0,
        -1.5 * f3 + 2.0 * f2 + 0.5 * f,
         0.5 * f3 - 0.5 * f2
    );
}

float4 sample_bicubic(float2 uv) {
    float2 coord = uv * float2(tex_w, tex_h) - 0.5;
    float2 f = frac(coord);
    float2 base = (floor(coord) + 0.5) * float2(inv_w, inv_h);
    float4 wx = cubic_weights(f.x);
    float4 wy = cubic_weights(f.y);
    float4 sum = 0.0;
    float3 mn = 1.0;
    float3 mx = 0.0;
    [unroll]
    for (int y = -1; y <= 2; y++) {
        float4 row = 0.0;
        [unroll]
        for (int x = -1; x <= 2; x++) {
            float2 p = base + float2(x * inv_w, y * inv_h);
            float4 s = src_tex.Sample(pt_samp, saturate(p));
            if (x >= 0 && x <= 1 && y >= 0 && y <= 1) {
                mn = min(mn, s.rgb);
                mx = max(mx, s.rgb);
            }
            row += s * wx[x + 1];
        }
        sum += row * wy[y + 1];
    }
    return float4(clamp(sum.rgb, mn, mx), 1.0);
}

// Edge-directed EASU-inspired base + Robust Contrast Adaptive Sharpening (RCAS).
// Keeps car contours, decals, and road markings sharp with minimal ringing.
float4 sample_fsr_rcas(float2 uv, float sharp) {
    float3 c  = src_tex.Sample(lin_samp, uv).rgb;
    float3 n  = src_tex.Sample(lin_samp, saturate(uv + float2(0.0, -inv_h))).rgb;
    float3 s  = src_tex.Sample(lin_samp, saturate(uv + float2(0.0,  inv_h))).rgb;
    float3 w  = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, 0.0))).rgb;
    float3 e  = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w, 0.0))).rgb;
    float3 nw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, -inv_h))).rgb;
    float3 ne = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w, -inv_h))).rgb;
    float3 sw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w,  inv_h))).rgb;
    float3 se = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w,  inv_h))).rgb;

    // Subtle edge-directed anti-aliasing along dominant diagonals/axes (cars & fences).
    float ln = luma(n); float ls = luma(s); float lw = luma(w); float le = luma(e);
    float d_diag1 = abs(luma(nw) - luma(se));
    float d_diag2 = abs(luma(ne) - luma(sw));
    float d_hv    = abs(ln - ls) + abs(lw - le);
    float3 diag_avg = (d_diag1 < d_diag2) ? 0.5 * (nw + se) : 0.5 * (ne + sw);
    float dir_w = saturate((d_hv - min(d_diag1, d_diag2)) * 1.5) * 0.18;
    float3 base = lerp(c, diag_avg, dir_w);

    float3 mn = min(c, min(min(n, s), min(w, e)));
    float3 mx = max(c, max(max(n, s), max(w, e)));

    float3 amp = saturate(min(mn, 1.0 - mx) / max(mx, 1e-4));
    amp = sqrt(amp);
    float peak = lerp(-0.10, -0.24, saturate(sharp));
    float3 weight = amp * peak;
    float3 out_c = (base + (n + s + w + e) * weight) / (1.0 + 4.0 * weight);
    return float4(clamp(out_c, mn, mx), 1.0);
}

// NVIDIA NIS-style directional luminance-adaptive edge sharpening with anti-ringing clamp.
float4 sample_nis(float2 uv, float sharp) {
    float3 c  = src_tex.Sample(lin_samp, uv).rgb;
    float3 n  = src_tex.Sample(lin_samp, saturate(uv + float2(0.0, -inv_h))).rgb;
    float3 s  = src_tex.Sample(lin_samp, saturate(uv + float2(0.0,  inv_h))).rgb;
    float3 w  = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, 0.0))).rgb;
    float3 e  = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w, 0.0))).rgb;
    float3 nw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, -inv_h))).rgb;
    float3 se = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w,  inv_h))).rgb;
    float3 blur = (n + s + w + e) * 0.25;
    float3 detail = c - blur;
    float edge = abs(luma(n) - luma(s)) + abs(luma(w) - luma(e)) + 0.5 * abs(luma(nw) - luma(se));
    float gain = saturate(sharp) * (0.7 + 0.65 * saturate(edge * 3.5));
    float3 mn = min(c, min(min(n, s), min(w, e)));
    float3 mx = max(c, max(max(n, s), max(w, e)));
    return float4(clamp(c + detail * gain, mn, mx), 1.0);
}

float lanczos_weight(float x) {
    float ax = abs(x);
    if (ax < 1e-4) return 1.0;
    if (ax >= 3.0) return 0.0;
    float pix = 3.14159265 * ax;
    return (sin(pix) / pix) * (sin(pix / 3.0) / (pix / 3.0));
}

float4 sample_lanczos3(float2 uv) {
    float2 coord = uv * float2(tex_w, tex_h) - 0.5;
    float2 f = frac(coord);
    float2 base = (floor(coord) + 0.5) * float2(inv_w, inv_h);
    float3 sum = 0.0;
    float3 mn = 1.0;
    float3 mx = 0.0;
    float wsum = 0.0;
    [unroll]
    for (int y = -2; y <= 3; y++) {
        float wy = lanczos_weight(float(y) - f.y);
        [unroll]
        for (int x = -2; x <= 3; x++) {
            float wx = lanczos_weight(float(x) - f.x);
            float w = wx * wy;
            float2 p = saturate(base + float2(x * inv_w, y * inv_h));
            float3 s = src_tex.Sample(pt_samp, p).rgb;
            if (x >= 0 && x <= 1 && y >= 0 && y <= 1) {
                mn = min(mn, s);
                mx = max(mx, s);
            }
            sum += s * w;
            wsum += w;
        }
    }
    float3 out_c = sum / max(wsum, 1e-5);
    return float4(clamp(out_c, mn, mx), 1.0);
}

// Edge-aware diagonal smoothing inspired by xBRZ / Eagle for crisp UI and low-res textures.
float4 sample_xbrz(float2 uv) {
    float3 c  = src_tex.Sample(pt_samp, uv).rgb;
    float3 n  = src_tex.Sample(pt_samp, saturate(uv + float2(0.0, -inv_h))).rgb;
    float3 s  = src_tex.Sample(pt_samp, saturate(uv + float2(0.0,  inv_h))).rgb;
    float3 w  = src_tex.Sample(pt_samp, saturate(uv + float2(-inv_w, 0.0))).rgb;
    float3 e  = src_tex.Sample(pt_samp, saturate(uv + float2( inv_w, 0.0))).rgb;
    float3 nw = src_tex.Sample(pt_samp, saturate(uv + float2(-inv_w, -inv_h))).rgb;
    float3 ne = src_tex.Sample(pt_samp, saturate(uv + float2( inv_w, -inv_h))).rgb;
    float3 sw = src_tex.Sample(pt_samp, saturate(uv + float2(-inv_w,  inv_h))).rgb;
    float3 se = src_tex.Sample(pt_samp, saturate(uv + float2( inv_w,  inv_h))).rgb;

    float ln = luma(n); float ls = luma(s); float lw = luma(w); float le = luma(e);
    float d1 = abs(ln - lw) + abs(ls - le) + abs(luma(nw) - luma(se)) * 0.5;
    float d2 = abs(ln - le) + abs(ls - lw) + abs(luma(ne) - luma(sw)) * 0.5;
    float3 diag1 = (nw + se) * 0.5;
    float3 diag2 = (ne + sw) * 0.5;
    float3 lin = src_tex.Sample(lin_samp, uv).rgb;
    float k = saturate(abs(d1 - d2) * 3.0);
    float3 edge_mix = (d1 < d2) ? lerp(c, diag1, 0.35 * k) : lerp(c, diag2, 0.35 * k);
    return float4(saturate(lerp(lin, edge_mix, 0.65)), 1.0);
}

// Curved CRT: barrel distortion, phosphor grille, sharpness-driven scanlines,
// soft halation and vignette. Outside the tube mask returns black.
float4 sample_crt(float2 uv, float sharp) {
    float2 centered = uv * 2.0 - 1.0;
    float r2 = dot(centered, centered);
    float2 curved = centered * (1.0 + 0.045 * r2);
    float2 suv = curved * 0.5 + 0.5;
    float2 edge = min(suv, 1.0 - suv);
    float tube = saturate(min(edge.x, edge.y) * tex_h * 0.09);
    if (tube <= 0.0) {
        return float4(0.0, 0.0, 0.0, 1.0);
    }
    float3 c = sample_fsr_rcas(saturate(suv), sharp).rgb;
    float scan = 0.5 + 0.5 * sin(suv.y * tex_h * 3.14159265 * 2.0);
    float scan_depth = lerp(0.30, 0.75, saturate(sharp));
    float scan_mul = lerp(1.0, 0.72 + 0.28 * scan, scan_depth);
    float triad_pos = suv.x * tex_w * 3.0;
    float3 mask = float3(
        0.92 + 0.16 * saturate(cos(triad_pos * 2.0943951)),
        0.92 + 0.16 * saturate(cos((triad_pos - 1.0) * 2.0943951)),
        0.92 + 0.16 * saturate(cos((triad_pos - 2.0) * 2.0943951))
    );
    float3 gn = src_tex.Sample(lin_samp, saturate(suv + float2(0.0, -2.0 * inv_h))).rgb;
    float3 gs = src_tex.Sample(lin_samp, saturate(suv + float2(0.0,  2.0 * inv_h))).rgb;
    float3 gw = src_tex.Sample(lin_samp, saturate(suv + float2(-2.0 * inv_w, 0.0))).rgb;
    float3 ge = src_tex.Sample(lin_samp, saturate(suv + float2( 2.0 * inv_w, 0.0))).rgb;
    float3 glow = max(gn - 0.6, 0.0) + max(gs - 0.6, 0.0)
                + max(gw - 0.6, 0.0) + max(ge - 0.6, 0.0);
    c += glow * 0.12;
    float vig = saturate(1.0 - r2 * 0.16);
    float3 shaded = c * scan_mul * mask * (0.72 + 0.28 * vig) * tube;
    return float4(saturate(shaded * 1.12), 1.0);
}

// Compact single-pass FXAA luma-gradient edge antialiasing.
float3 apply_fxaa(float2 uv, float3 c) {
    float3 nw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w, -inv_h))).rgb;
    float3 ne = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w, -inv_h))).rgb;
    float3 sw = src_tex.Sample(lin_samp, saturate(uv + float2(-inv_w,  inv_h))).rgb;
    float3 se = src_tex.Sample(lin_samp, saturate(uv + float2( inv_w,  inv_h))).rgb;
    float lm = luma(c);
    float lnw = luma(nw); float lne = luma(ne); float lsw = luma(sw); float lse = luma(se);
    float lmin = min(lm, min(min(lnw, lne), min(lsw, lse)));
    float lmax = max(lm, max(max(lnw, lne), max(lsw, lse)));
    float2 dir;
    dir.x = -((lnw + lne) - (lsw + lse));
    dir.y =  ((lnw + lsw) - (lne + lse));
    float dir_reduce = max((lnw + lne + lsw + lse) * (0.25 * 0.125), 1.0 / 128.0);
    float rcp = 1.0 / (min(abs(dir.x), abs(dir.y)) + dir_reduce);
    dir = clamp(dir * rcp, float2(-8.0, -8.0), float2(8.0, 8.0)) * float2(inv_w, inv_h);
    float3 rgb_a = 0.5 * (
        src_tex.Sample(lin_samp, saturate(uv + dir * (1.0 / 3.0 - 0.5))).rgb +
        src_tex.Sample(lin_samp, saturate(uv + dir * (2.0 / 3.0 - 0.5))).rgb
    );
    float3 rgb_b = rgb_a * 0.5 + 0.25 * (
        src_tex.Sample(lin_samp, saturate(uv + dir * -0.5)).rgb +
        src_tex.Sample(lin_samp, saturate(uv + dir *  0.5)).rgb
    );
    float lb = luma(rgb_b);
    return (lb < lmin || lb > lmax) ? rgb_a : rgb_b;
}

float3 aces_tonemap(float3 x) {
    // Narkowicz fitted ACES filmic tone-mapping curve.
    return saturate((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14));
}

float3 sample_bloom(float2 uv) {
    float2 o1 = float2(inv_w * 2.0, inv_h * 2.0);
    float2 o2 = float2(inv_w * 4.5, inv_h * 4.5);
    float3 acc = 0.0;
    float2 offs[8] = {
        float2( o1.x,  0.0), float2(-o1.x,  0.0),
        float2( 0.0,  o1.y), float2( 0.0, -o1.y),
        float2( o2.x,  o2.y), float2(-o2.x,  o2.y),
        float2( o2.x, -o2.y), float2(-o2.x, -o2.y)
    };
    [unroll]
    for (int k = 0; k < 8; k++) {
        float3 s = src_tex.Sample(lin_samp, saturate(uv + offs[k])).rgb;
        float lm = luma(s);
        float bright = saturate((lm - 0.72) / 0.28);
        acc += s * (bright * bright);
    }
    // Subtle wide horizontal streak around bright highlights.
    float2 wide = float2(inv_w * 9.0, 0.0);
    float3 streak = src_tex.Sample(lin_samp, saturate(uv + wide)).rgb
                  + src_tex.Sample(lin_samp, saturate(uv - wide)).rgb
                  + src_tex.Sample(lin_samp, saturate(uv + wide * 2.0)).rgb
                  + src_tex.Sample(lin_samp, saturate(uv - wide * 2.0)).rgb;
    float sl = luma(streak) * 0.25;
    return acc * (1.0 / 8.0) + streak * saturate((sl - 0.7) * 3.0) * 0.09;
}

float3 apply_cinematic_fx(float2 uv, float3 c, bool has_depth) {
    // 1) Soft atmospheric horizon haze using D32 depth (skip near cars & HUD).
    if (has_depth) {
        float z_ndc = depth_tex.Sample(pt_samp, uv).r;
        // Dreamcast z_ndc = inv_w / (1 + inv_w): distant track geometry sits near 0.0.
        float fog = saturate((0.065 - z_ndc) / 0.065) * 0.22;
        float3 fog_col = float3(0.56, 0.64, 0.76);
        c = lerp(c, fog_col, fog);
    }
    // 2) Bloom halo around bright headlights, brake lights, sun & reflections.
    float3 bloom = sample_bloom(uv);
    c += bloom * 0.42;
    // 3) Subtle ACES filmic tone mapping + contrast & saturation polish.
    float3 mapped = aces_tonemap(c * 1.12);
    mapped = saturate((mapped - 0.5) * 1.06 + 0.5);
    float lm = luma(mapped);
    mapped = saturate(lerp(float3(lm, lm, lm), mapped, 1.08));
    // 4) Gentle cinematic vignette.
    float2 vc = uv * 2.0 - 1.0;
    float vig = saturate(1.0 - dot(vc, vc) * 0.14);
    return saturate(mapped * (0.86 + 0.14 * vig));
}

float4 ps_upscale(FSOut i) : SV_Target {
    float2 uv = float2(i.uv.x, (i.uv.y - 0.5) * uv_scale_y + 0.5);
    float4 out_c;
    if (mode == 0u || mode == 5u) {
        out_c = sample_fsr_rcas(uv, sharpness);
    } else if (mode == 1u) {
        out_c = sample_nis(uv, sharpness);
    } else if (mode == 2u) {
        out_c = sample_bicubic(uv);
    } else if (mode == 4u) {
        out_c = float4(src_tex.Sample(pt_samp, uv).rgb, 1.0);
    } else if (mode == 6u) {
        out_c = sample_lanczos3(uv);
    } else if (mode == 7u) {
        out_c = sample_crt(uv, sharpness);
    } else if (mode == 8u) {
        out_c = sample_xbrz(uv);
    } else {
        out_c = float4(src_tex.Sample(lin_samp, uv).rgb, 1.0);
    }
    if ((flags & 1u) != 0u) {
        out_c.rgb = apply_fxaa(uv, out_c.rgb);
    }
    if ((flags & 2u) != 0u) {
        out_c.rgb = apply_cinematic_fx(uv, out_c.rgb, (flags & 4u) != 0u);
    }
    return float4(saturate(out_c.rgb), 1.0);
}

float4 ps_overlay(FSOut i) : SV_Target {
    return src_tex.Sample(lin_samp, i.uv);
}
"#;

fn compile_shader(
    compile: FnD3DCompile,
    source: &str,
    entry: &std::ffi::CStr,
    target: &std::ffi::CStr,
) -> Result<ComPtr, String> {
    let mut blob: ComPtr = null_mut();
    let mut err: ComPtr = null_mut();
    let hr = unsafe {
        compile(
            source.as_ptr() as *const c_void,
            source.len(),
            null(),
            null(),
            null(),
            entry.as_ptr(),
            target.as_ptr(),
            1 << 15, // D3DCOMPILE_OPTIMIZATION_LEVEL3
            0,
            &mut blob,
            &mut err,
        )
    };
    if hr < 0 || blob.is_null() {
        let msg = if !err.is_null() {
            let get_ptr: unsafe extern "system" fn(ComPtr) -> *const c_void =
                unsafe { std::mem::transmute(vtbl(err, 3)) };
            let get_sz: unsafe extern "system" fn(ComPtr) -> usize =
                unsafe { std::mem::transmute(vtbl(err, 4)) };
            let ptr = unsafe { get_ptr(err) } as *const u8;
            let sz = unsafe { get_sz(err) };
            let s = unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(ptr, sz)).into_owned() };
            unsafe { com_release(err) };
            s
        } else {
            format!("HRESULT 0x{:08x}", hr as u32)
        };
        return Err(format!("HLSL compile ({entry:?}) failed: {msg}"));
    }
    unsafe { com_release(err) };
    Ok(blob)
}

fn blob_bytes(blob: ComPtr) -> (*const c_void, usize) {
    unsafe {
        let get_ptr: unsafe extern "system" fn(ComPtr) -> *const c_void =
            std::mem::transmute(vtbl(blob, 3));
        let get_sz: unsafe extern "system" fn(ComPtr) -> usize =
            std::mem::transmute(vtbl(blob, 4));
        (get_ptr(blob), get_sz(blob))
    }
}

