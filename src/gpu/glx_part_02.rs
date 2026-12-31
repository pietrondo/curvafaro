const VS_PVR2: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec4 a_base;
layout(location = 3) in vec4 a_off;
uniform float screen_w;
uniform float screen_h;
out vec2 v_uv;
out vec4 v_base;
out vec4 v_off;
void main() {
    float ndc_x = (a_pos.x / screen_w) * 2.0 - 1.0;
    float ndc_y = (a_pos.y / screen_h) * 2.0 - 1.0;
    float inv_w = max(a_pos.z, 1e-6);
    float w = 1.0 / inv_w;
    float z_ndc = clamp(inv_w / (1.0 + inv_w), 0.0, 1.0);
    float z_gl = z_ndc * 2.0 - 1.0;
    gl_Position = vec4(ndc_x * w, ndc_y * w, z_gl * w, w);
    v_uv = a_uv;
    v_base = a_base;
    v_off = a_off;
}
"#;

const FS_PVR2: &str = r#"#version 330 core
in vec2 v_uv;
in vec4 v_base;
in vec4 v_off;
uniform sampler2D tex0;
uniform float alpha_ref;
uniform uint flags;
out vec4 frag;
vec2 apply_uv(vec2 uv, uint f) {
    float u = uv.x;
    float v = uv.y;
    if ((f & 256u) != 0u) {
        u = clamp(u, 0.0, 1.0);
    } else if ((f & 64u) != 0u) {
        float fu = abs(mod(u, 2.0));
        u = (fu > 1.0) ? (2.0 - fu) : fu;
    } else {
        u = fract(u);
    }
    if ((f & 512u) != 0u) {
        v = clamp(v, 0.0, 1.0);
    } else if ((f & 128u) != 0u) {
        float fv = abs(mod(v, 2.0));
        v = (fv > 1.0) ? (2.0 - fv) : fv;
    } else {
        v = fract(v);
    }
    return vec2(u, v);
}
void main() {
    vec4 col = v_base;
    bool has_tex = (flags & 1u) != 0u;
    if (has_tex) {
        vec2 uv = apply_uv(v_uv, flags);
        vec4 tc = texture(tex0, uv);
        if ((flags & 1024u) != 0u) {
            float yy = tc.r * 255.0;
            float uu = tc.g * 255.0 - 128.0;
            float vv = tc.b * 255.0 - 128.0;
            tc.r = clamp((yy + 1.375 * vv) / 255.0, 0.0, 1.0);
            tc.g = clamp((yy - 0.34375 * uu - 0.6875 * vv) / 255.0, 0.0, 1.0);
            tc.b = clamp((yy + 1.71875 * uu) / 255.0, 0.0, 1.0);
            tc.a = 1.0;
        }
        if ((flags & 8u) != 0u) {
            tc.a = 1.0;
        }
        uint inst = (flags >> 1u) & 3u;
        if (inst == 0u) {
            col = tc;
        } else if (inst == 1u) {
            col = vec4(tc.rgb * v_base.rgb, tc.a);
        } else if (inst == 2u) {
            col = vec4(tc.rgb * tc.a + v_base.rgb * (1.0 - tc.a), v_base.a);
        } else {
            col = tc * v_base;
        }
        if ((flags & 32u) != 0u) {
            col.rgb = clamp(col.rgb + v_off.rgb, 0.0, 1.0);
        }
    }
    if ((flags & 16u) != 0u && col.a < alpha_ref) {
        discard;
    }
    frag = clamp(col, 0.0, 1.0);
}
"#;

const VS_FULLSCREEN: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 uv = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_uv = uv;
    gl_Position = vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}
"#;

const FS_UPSCALE: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag;
uniform sampler2D src_tex;
uniform sampler2D depth_tex;
uniform float tex_w;
uniform float tex_h;
uniform float inv_w;
uniform float inv_h;
uniform int mode;
uniform float sharpness;
uniform uint flags;
uniform float uv_scale_y;

float luma(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }

vec4 cubic_weights(float f) {
    float f2 = f * f;
    float f3 = f2 * f;
    return vec4(
        -0.5 * f3 + f2 - 0.5 * f,
         1.5 * f3 - 2.5 * f2 + 1.0,
        -1.5 * f3 + 2.0 * f2 + 0.5 * f,
         0.5 * f3 - 0.5 * f2
    );
}

vec4 sample_bicubic(vec2 uv) {
    vec2 coord = uv * vec2(tex_w, tex_h) - 0.5;
    vec2 f = fract(coord);
    vec2 base = (floor(coord) + 0.5) * vec2(inv_w, inv_h);
    vec4 wx = cubic_weights(f.x);
    vec4 wy = cubic_weights(f.y);
    vec4 sum = vec4(0.0);
    vec3 mn = vec3(1.0);
    vec3 mx = vec3(0.0);
    for (int y = -1; y <= 2; y++) {
        vec4 row = vec4(0.0);
        for (int x = -1; x <= 2; x++) {
            vec2 p = base + vec2(float(x) * inv_w, float(y) * inv_h);
            vec4 s = texture(src_tex, clamp(p, 0.0, 1.0));
            if (x >= 0 && x <= 1 && y >= 0 && y <= 1) {
                mn = min(mn, s.rgb);
                mx = max(mx, s.rgb);
            }
            row += s * wx[x + 1];
        }
        sum += row * wy[y + 1];
    }
    return vec4(clamp(sum.rgb, mn, mx), 1.0);
}

vec4 sample_fsr_rcas(vec2 uv, float sharp) {
    vec3 c  = texture(src_tex, uv).rgb;
    vec3 n  = texture(src_tex, clamp(uv + vec2(0.0, -inv_h), 0.0, 1.0)).rgb;
    vec3 s  = texture(src_tex, clamp(uv + vec2(0.0,  inv_h), 0.0, 1.0)).rgb;
    vec3 w  = texture(src_tex, clamp(uv + vec2(-inv_w, 0.0), 0.0, 1.0)).rgb;
    vec3 e  = texture(src_tex, clamp(uv + vec2( inv_w, 0.0), 0.0, 1.0)).rgb;
    vec3 nw = texture(src_tex, clamp(uv + vec2(-inv_w, -inv_h), 0.0, 1.0)).rgb;
    vec3 ne = texture(src_tex, clamp(uv + vec2( inv_w, -inv_h), 0.0, 1.0)).rgb;
    vec3 sw = texture(src_tex, clamp(uv + vec2(-inv_w,  inv_h), 0.0, 1.0)).rgb;
    vec3 se = texture(src_tex, clamp(uv + vec2( inv_w,  inv_h), 0.0, 1.0)).rgb;
    float ln = luma(n); float ls = luma(s); float lw = luma(w); float le = luma(e);
    float d_diag1 = abs(luma(nw) - luma(se));
    float d_diag2 = abs(luma(ne) - luma(sw));
    float d_hv = abs(ln - ls) + abs(lw - le);
    vec3 diag_avg = (d_diag1 < d_diag2) ? 0.5 * (nw + se) : 0.5 * (ne + sw);
    float dir_w = clamp((d_hv - min(d_diag1, d_diag2)) * 1.5, 0.0, 1.0) * 0.18;
    vec3 base = mix(c, diag_avg, dir_w);
    vec3 mn = min(c, min(min(n, s), min(w, e)));
    vec3 mx = max(c, max(max(n, s), max(w, e)));
    vec3 amp = clamp(min(mn, vec3(1.0) - mx) / max(mx, vec3(1e-4)), 0.0, 1.0);
    amp = sqrt(amp);
    float peak = mix(-0.10, -0.24, clamp(sharp, 0.0, 1.0));
    vec3 weight = amp * peak;
    vec3 out_c = (base + (n + s + w + e) * weight) / (vec3(1.0) + 4.0 * weight);
    return vec4(clamp(out_c, mn, mx), 1.0);
}

vec4 sample_nis(vec2 uv, float sharp) {
    vec3 c  = texture(src_tex, uv).rgb;
    vec3 n  = texture(src_tex, clamp(uv + vec2(0.0, -inv_h), 0.0, 1.0)).rgb;
    vec3 s  = texture(src_tex, clamp(uv + vec2(0.0,  inv_h), 0.0, 1.0)).rgb;
    vec3 w  = texture(src_tex, clamp(uv + vec2(-inv_w, 0.0), 0.0, 1.0)).rgb;
    vec3 e  = texture(src_tex, clamp(uv + vec2( inv_w, 0.0), 0.0, 1.0)).rgb;
    vec3 nw = texture(src_tex, clamp(uv + vec2(-inv_w, -inv_h), 0.0, 1.0)).rgb;
    vec3 se = texture(src_tex, clamp(uv + vec2( inv_w,  inv_h), 0.0, 1.0)).rgb;
    vec3 blur = (n + s + w + e) * 0.25;
    vec3 detail = c - blur;
    float edge = abs(luma(n) - luma(s)) + abs(luma(w) - luma(e)) + 0.5 * abs(luma(nw) - luma(se));
    float gain = clamp(sharp, 0.0, 1.0) * (0.7 + 0.65 * clamp(edge * 3.5, 0.0, 1.0));
    vec3 mn = min(c, min(min(n, s), min(w, e)));
    vec3 mx = max(c, max(max(n, s), max(w, e)));
    return vec4(clamp(c + detail * gain, mn, mx), 1.0);
}

float lanczos_weight(float x) {
    float ax = abs(x);
    if (ax < 1e-4) return 1.0;
    if (ax >= 3.0) return 0.0;
    float pix = 3.14159265 * ax;
    return (sin(pix) / pix) * (sin(pix / 3.0) / (pix / 3.0));
}

vec4 sample_lanczos3(vec2 uv) {
    vec2 coord = uv * vec2(tex_w, tex_h) - 0.5;
    vec2 f = fract(coord);
    vec2 base = (floor(coord) + 0.5) * vec2(inv_w, inv_h);
    vec3 sum = vec3(0.0);
    vec3 mn = vec3(1.0);
    vec3 mx = vec3(0.0);
    float wsum = 0.0;
    for (int y = -2; y <= 3; y++) {
        float wy = lanczos_weight(float(y) - f.y);
        for (int x = -2; x <= 3; x++) {
            float wx = lanczos_weight(float(x) - f.x);
            float w = wx * wy;
            vec2 p = clamp(base + vec2(float(x) * inv_w, float(y) * inv_h), 0.0, 1.0);
            vec3 s = texture(src_tex, p).rgb;
            if (x >= 0 && x <= 1 && y >= 0 && y <= 1) {
                mn = min(mn, s);
                mx = max(mx, s);
            }
            sum += s * w;
            wsum += w;
        }
    }
    vec3 out_c = sum / max(wsum, 1e-5);
    return vec4(clamp(out_c, mn, mx), 1.0);
}

vec4 sample_xbrz(vec2 uv) {
    vec3 c  = texture(src_tex, uv).rgb;
    vec3 n  = texture(src_tex, clamp(uv + vec2(0.0, -inv_h), 0.0, 1.0)).rgb;
    vec3 s  = texture(src_tex, clamp(uv + vec2(0.0,  inv_h), 0.0, 1.0)).rgb;
    vec3 w  = texture(src_tex, clamp(uv + vec2(-inv_w, 0.0), 0.0, 1.0)).rgb;
    vec3 e  = texture(src_tex, clamp(uv + vec2( inv_w, 0.0), 0.0, 1.0)).rgb;
    vec3 nw = texture(src_tex, clamp(uv + vec2(-inv_w, -inv_h), 0.0, 1.0)).rgb;
    vec3 ne = texture(src_tex, clamp(uv + vec2( inv_w, -inv_h), 0.0, 1.0)).rgb;
    vec3 sw = texture(src_tex, clamp(uv + vec2(-inv_w,  inv_h), 0.0, 1.0)).rgb;
    vec3 se = texture(src_tex, clamp(uv + vec2( inv_w,  inv_h), 0.0, 1.0)).rgb;
    float ln = luma(n); float ls = luma(s); float lw = luma(w); float le = luma(e);
    float d1 = abs(ln - lw) + abs(ls - le) + abs(luma(nw) - luma(se)) * 0.5;
    float d2 = abs(ln - le) + abs(ls - lw) + abs(luma(ne) - luma(sw)) * 0.5;
    vec3 diag1 = (nw + se) * 0.5;
    vec3 diag2 = (ne + sw) * 0.5;
    vec3 lin = texture(src_tex, uv).rgb;
    float k = clamp(abs(d1 - d2) * 3.0, 0.0, 1.0);
    vec3 edge_mix = (d1 < d2) ? mix(c, diag1, 0.35 * k) : mix(c, diag2, 0.35 * k);
    return vec4(clamp(mix(lin, edge_mix, 0.65), 0.0, 1.0), 1.0);
}

vec4 sample_crt(vec2 uv, float sharp) {
    vec2 centered = uv * 2.0 - 1.0;
    float r2 = dot(centered, centered);
    vec2 curved = centered * (1.0 + 0.045 * r2);
    vec2 suv = curved * 0.5 + 0.5;
    vec2 edge = min(suv, 1.0 - suv);
    float tube = clamp(min(edge.x, edge.y) * tex_h * 0.09, 0.0, 1.0);
    if (tube <= 0.0) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    vec3 c = sample_fsr_rcas(clamp(suv, 0.0, 1.0), sharp).rgb;
    float scan = 0.5 + 0.5 * sin(suv.y * tex_h * 3.14159265 * 2.0);
    float scan_depth = mix(0.30, 0.75, clamp(sharp, 0.0, 1.0));
    float scan_mul = mix(1.0, 0.72 + 0.28 * scan, scan_depth);
    float triad_pos = suv.x * tex_w * 3.0;
    vec3 mask = vec3(
        0.92 + 0.16 * clamp(cos(triad_pos * 2.0943951), 0.0, 1.0),
        0.92 + 0.16 * clamp(cos((triad_pos - 1.0) * 2.0943951), 0.0, 1.0),
        0.92 + 0.16 * clamp(cos((triad_pos - 2.0) * 2.0943951), 0.0, 1.0)
    );
    vec3 gn = texture(src_tex, clamp(suv + vec2(0.0, -2.0 * inv_h), 0.0, 1.0)).rgb;
    vec3 gs = texture(src_tex, clamp(suv + vec2(0.0,  2.0 * inv_h), 0.0, 1.0)).rgb;
    vec3 gw = texture(src_tex, clamp(suv + vec2(-2.0 * inv_w, 0.0), 0.0, 1.0)).rgb;
    vec3 ge = texture(src_tex, clamp(suv + vec2( 2.0 * inv_w, 0.0), 0.0, 1.0)).rgb;
    vec3 glow = max(gn - 0.6, 0.0) + max(gs - 0.6, 0.0)
              + max(gw - 0.6, 0.0) + max(ge - 0.6, 0.0);
    c += glow * 0.12;
    float vig = clamp(1.0 - r2 * 0.16, 0.0, 1.0);
    vec3 shaded = c * scan_mul * mask * (0.72 + 0.28 * vig) * tube;
    return vec4(clamp(shaded * 1.12, 0.0, 1.0), 1.0);
}

vec3 apply_fxaa(vec2 uv, vec3 c) {
    vec3 nw = texture(src_tex, clamp(uv + vec2(-inv_w, -inv_h), 0.0, 1.0)).rgb;
    vec3 ne = texture(src_tex, clamp(uv + vec2( inv_w, -inv_h), 0.0, 1.0)).rgb;
    vec3 sw = texture(src_tex, clamp(uv + vec2(-inv_w,  inv_h), 0.0, 1.0)).rgb;
    vec3 se = texture(src_tex, clamp(uv + vec2( inv_w,  inv_h), 0.0, 1.0)).rgb;
    float lm = luma(c);
    float lnw = luma(nw); float lne = luma(ne); float lsw = luma(sw); float lse = luma(se);
    float lmin = min(lm, min(min(lnw, lne), min(lsw, lse)));
    float lmax = max(lm, max(max(lnw, lne), max(lsw, lse)));
    vec2 dir;
    dir.x = -((lnw + lne) - (lsw + lse));
    dir.y =  ((lnw + lsw) - (lne + lse));
    float dir_reduce = max((lnw + lne + lsw + lse) * (0.25 * 0.125), 1.0 / 128.0);
    float rcp = 1.0 / (min(abs(dir.x), abs(dir.y)) + dir_reduce);
    dir = clamp(dir * rcp, vec2(-8.0), vec2(8.0)) * vec2(inv_w, inv_h);
    vec3 rgb_a = 0.5 * (
        texture(src_tex, clamp(uv + dir * (1.0 / 3.0 - 0.5), 0.0, 1.0)).rgb +
        texture(src_tex, clamp(uv + dir * (2.0 / 3.0 - 0.5), 0.0, 1.0)).rgb
    );
    vec3 rgb_b = rgb_a * 0.5 + 0.25 * (
        texture(src_tex, clamp(uv + dir * -0.5, 0.0, 1.0)).rgb +
        texture(src_tex, clamp(uv + dir *  0.5, 0.0, 1.0)).rgb
    );
    float lb = luma(rgb_b);
    return (lb < lmin || lb > lmax) ? rgb_a : rgb_b;
}

vec3 aces_tonemap(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

vec3 sample_bloom(vec2 uv) {
    vec2 o1 = vec2(inv_w * 2.0, inv_h * 2.0);
    vec2 o2 = vec2(inv_w * 4.5, inv_h * 4.5);
    vec3 acc = vec3(0.0);
    vec2 offs[8] = vec2[8](
        vec2( o1.x,  0.0), vec2(-o1.x,  0.0),
        vec2( 0.0,  o1.y), vec2( 0.0, -o1.y),
        vec2( o2.x,  o2.y), vec2(-o2.x,  o2.y),
        vec2( o2.x, -o2.y), vec2(-o2.x, -o2.y)
    );
    for (int k = 0; k < 8; k++) {
        vec3 s = texture(src_tex, clamp(uv + offs[k], 0.0, 1.0)).rgb;
        float lm = luma(s);
        float bright = clamp((lm - 0.72) / 0.28, 0.0, 1.0);
        acc += s * (bright * bright);
    }
    vec2 wide = vec2(inv_w * 9.0, 0.0);
    vec3 streak = texture(src_tex, clamp(uv + wide, 0.0, 1.0)).rgb
                + texture(src_tex, clamp(uv - wide, 0.0, 1.0)).rgb
                + texture(src_tex, clamp(uv + wide * 2.0, 0.0, 1.0)).rgb
                + texture(src_tex, clamp(uv - wide * 2.0, 0.0, 1.0)).rgb;
    float sl = luma(streak) * 0.25;
    return acc * (1.0 / 8.0) + streak * clamp((sl - 0.7) * 3.0, 0.0, 1.0) * 0.09;
}

vec3 apply_cinematic_fx(vec2 uv, vec3 c, bool has_depth) {
    if (has_depth) {
        float z_ndc = texture(depth_tex, uv).r;
        float fog = clamp((0.065 - z_ndc) / 0.065, 0.0, 1.0) * 0.22;
        vec3 fog_col = vec3(0.56, 0.64, 0.76);
        c = mix(c, fog_col, fog);
    }
    vec3 bloom = sample_bloom(uv);
    c += bloom * 0.42;
    vec3 mapped = aces_tonemap(c * 1.12);
    mapped = clamp((mapped - 0.5) * 1.06 + 0.5, 0.0, 1.0);
    float lm = luma(mapped);
    mapped = clamp(mix(vec3(lm), mapped, 1.08), 0.0, 1.0);
    vec2 vc = uv * 2.0 - 1.0;
    float vig = clamp(1.0 - dot(vc, vc) * 0.14, 0.0, 1.0);
    return clamp(mapped * (0.86 + 0.14 * vig), 0.0, 1.0);
}

void main() {
    vec2 uv = vec2(v_uv.x, (v_uv.y - 0.5) * uv_scale_y + 0.5);
    vec4 out_c;
    if (mode == 0 || mode == 5) {
        out_c = sample_fsr_rcas(uv, sharpness);
    } else if (mode == 1) {
        out_c = sample_nis(uv, sharpness);
    } else if (mode == 2) {
        out_c = sample_bicubic(uv);
    } else if (mode == 4) {
        out_c = vec4(texture(src_tex, uv).rgb, 1.0);
    } else if (mode == 6) {
        out_c = sample_lanczos3(uv);
    } else if (mode == 7) {
        out_c = sample_crt(uv, sharpness);
    } else if (mode == 8) {
        out_c = sample_xbrz(uv);
    } else {
        out_c = vec4(texture(src_tex, uv).rgb, 1.0);
    }
    if ((flags & 1u) != 0u) {
        out_c.rgb = apply_fxaa(uv, out_c.rgb);
    }
    if ((flags & 2u) != 0u) {
        out_c.rgb = apply_cinematic_fx(uv, out_c.rgb, (flags & 4u) != 0u);
    }
    frag = vec4(clamp(out_c.rgb, 0.0, 1.0), 1.0);
}
"#;

const FS_OVERLAY: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag;
uniform sampler2D tex0;
void main() {
    frag = texture(tex0, v_uv);
}
"#;
