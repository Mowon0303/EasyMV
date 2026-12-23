use glow::HasContext;

pub const FULLSCREEN_VERT: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos[3] = vec2[3](
        vec2(-1.0, -1.0),
        vec2( 3.0, -1.0),
        vec2(-1.0,  3.0)
    );
    vec2 p = pos[gl_VertexID];
    gl_Position = vec4(p, 0.0, 1.0);
    v_uv = p * 0.5 + 0.5;
}
"#;

/// Pass 1: Direct zero-copy Cinema Minimalist compositor.
/// - Home screen: pure OLED matte charcoal `#0A0B0D` (zero fog, zero gimmick gradients).
/// - Video playback: pure `#000000` letterboxing, whisper-thin 1px neutral split seam,
///   and filmic cubic top/bottom gradient scrims when HUD is visible (zero heavy overlay boxes!).
pub const VIDEO_COMPOSITE_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 FragColor;

uniform sampler2D u_tex0;
uniform sampler2D u_tex1;
uniform int u_has0;
uniform int u_has1;
uniform vec2 u_video_size0;
uniform vec2 u_video_size1;
uniform vec2 u_resolution;
uniform int u_split_mode;      // 0 = Single, 1 = SideBySide, 2 = Curtain
uniform float u_split_ratio;   // Animated divider position [0.05 .. 0.95]
uniform float u_split_blend;   // Animated transition 0 = Single, 1 = Split
uniform float u_hud_alpha;     // Animated cinema scrim opacity 0..1
uniform float u_scale;         // DPI scale factor
uniform int u_drop_zone;       // -1 none, 0 replace0, 1 splitLeft, 2 splitRight, 3 replace1
uniform float u_divider_hover; // 0..1 hover/drag emphasis on divider

vec3 sample_fitted(sampler2D tex, vec2 vid_size, vec2 box_min, vec2 box_max, vec2 px) {
    vec2 box_size = max(box_max - box_min, vec2(1.0));
    vec2 vs = max(vid_size, vec2(1.0));
    float box_aspect = box_size.x / box_size.y;
    float vid_aspect = vs.x / vs.y;

    vec2 draw_size = box_size;
    if (vid_aspect > box_aspect) {
        draw_size.y = box_size.x / vid_aspect;
    } else {
        draw_size.x = box_size.y * vid_aspect;
    }

    vec2 draw_min = box_min + (box_size - draw_size) * 0.5;
    vec2 uv = (px - draw_min) / draw_size;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return vec3(0.0); // Pure OLED black
    }
    return texture(tex, vec2(uv.x, 1.0 - uv.y)).rgb;
}

void main() {
    vec2 px = vec2(gl_FragCoord.x, u_resolution.y - gl_FragCoord.y);

    // Home workspace: calm, architectural pure matte obsidian (#0A0B0D)
    if (u_has0 == 0 && u_has1 == 0) {
        vec3 base = vec3(0.039, 0.043, 0.051);
        if (u_drop_zone >= 0) {
            vec2 inset_min = vec2(16.0);
            vec2 inset_max = u_resolution - vec2(16.0);
            float bd = min(
                min(px.x - inset_min.x, inset_max.x - px.x),
                min(px.y - inset_min.y, inset_max.y - px.y)
            );
            float rim = smoothstep(2.0, 0.0, abs(bd));
            base = mix(base, vec3(0.95, 0.96, 0.98), 0.04 + 0.35 * rim);
        }
        FragColor = vec4(base, 1.0);
        return;
    }

    vec3 col = vec3(0.0);
    if (u_split_blend < 0.005 || u_split_mode == 0) {
        if (u_has0 == 1) {
            col = sample_fitted(u_tex0, u_video_size0, vec2(0.0), u_resolution, px);
        }
    } else {
        float split_x = mix(u_resolution.x, u_resolution.x * u_split_ratio, u_split_blend);

        if (u_split_mode == 1) {
            if (px.x < split_x) {
                if (u_has0 == 1) {
                    col = sample_fitted(u_tex0, u_video_size0, vec2(0.0, 0.0), vec2(split_x, u_resolution.y), px);
                }
            } else {
                if (u_has1 == 1) {
                    col = sample_fitted(u_tex1, u_video_size1, vec2(split_x, 0.0), u_resolution, px);
                }
            }
        } else {
            if (px.x < split_x) {
                if (u_has0 == 1) {
                    col = sample_fitted(u_tex0, u_video_size0, vec2(0.0), u_resolution, px);
                }
            } else {
                if (u_has1 == 1) {
                    col = sample_fitted(u_tex1, u_video_size1, vec2(0.0), u_resolution, px);
                }
            }
        }

        // Ultra-clean 1px adaptive neutral seam (zero glow)
        float dist_div = abs(px.x - split_x);
        float line_w = mix(0.6, 1.25, u_divider_hover);
        float hairline = smoothstep(line_w + 0.7, 0.0, dist_div);
        float bg_luma = dot(col, vec3(0.299, 0.587, 0.114));
        vec3 seam_col = (bg_luma > 0.55) ? vec3(0.12, 0.13, 0.15) : vec3(0.92, 0.94, 0.97);
        float seam_a = mix(0.22, 0.72, u_divider_hover) * u_split_blend;
        col = mix(col, seam_col, hairline * seam_a);
    }

    // Filmic top & bottom gradient scrims (Apple TV / Netflix / Cinema aesthetic — zero overlay boxes!)
    if (u_hud_alpha > 0.002) {
        float top_h = 98.0 * u_scale;
        float top_t = clamp(1.0 - px.y / top_h, 0.0, 1.0);
        float top_scrim = top_t * top_t * 0.62 * u_hud_alpha;

        float bot_h = 136.0 * u_scale;
        float bot_t = clamp(1.0 - (u_resolution.y - px.y) / bot_h, 0.0, 1.0);
        float bot_scrim = bot_t * bot_t * 0.76 * u_hud_alpha;

        float scrim = clamp(top_scrim + bot_scrim, 0.0, 0.82);
        col = mix(col, vec3(0.02, 0.022, 0.028), scrim);
    }

    // Minimalist monochrome drag-and-drop highlight overlay
    if (u_drop_zone >= 0) {
        vec2 zmin = vec2(0.0);
        vec2 zmax = u_resolution;
        if (u_drop_zone == 1) {
            zmax.x = u_resolution.x * 0.5;
        } else if (u_drop_zone == 2 || u_drop_zone == 3) {
            zmin.x = u_resolution.x * 0.5;
        }
        vec2 inset_min = zmin + vec2(16.0);
        vec2 inset_max = zmax - vec2(16.0);
        if (px.x >= inset_min.x && px.x <= inset_max.x && px.y >= inset_min.y && px.y <= inset_max.y) {
            float bd = min(
                min(px.x - inset_min.x, inset_max.x - px.x),
                min(px.y - inset_min.y, inset_max.y - px.y)
            );
            float rim = smoothstep(2.0, 0.0, bd);
            col = mix(col, vec3(0.95, 0.96, 0.98), 0.08 + 0.50 * rim);
        }
    }

    FragColor = vec4(col, 1.0);
}
"#;

/// Pass 2A: Crisp architectural SDF primitives & minimalist hairline vector icons.
pub const UI_SHAPE_VERT: &str = r#"#version 330 core
layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_local;
layout(location = 2) in vec4 a_color;
layout(location = 3) in vec4 a_params;

uniform vec2 u_resolution;

out vec2 v_local;
out vec4 v_color;
out vec4 v_params;

void main() {
    vec2 ndc = vec2(
        (a_pos.x / u_resolution.x) * 2.0 - 1.0,
        1.0 - (a_pos.y / u_resolution.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
    v_local = a_local;
    v_color = a_color;
    v_params = a_params;
}
"#;

pub const UI_SHAPE_FRAG: &str = r#"#version 330 core
in vec2 v_local;
in vec4 v_color;
in vec4 v_params;
out vec4 FragColor;

float sd_box(vec2 p, vec2 b, float r) {
    float rr = min(r, min(b.x, b.y));
    vec2 q = abs(p) - (b - vec2(rr));
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rr;
}

float sd_segment(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a, ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

float sd_triangle(vec2 p, vec2 p0, vec2 p1, vec2 p2) {
    vec2 e0 = p1 - p0, e1 = p2 - p1, e2 = p0 - p2;
    vec2 v0 = p - p0,  v1 = p - p1,  v2 = p - p2;
    vec2 pq0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0.0, 1.0);
    vec2 pq1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0.0, 1.0);
    vec2 pq2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0.0, 1.0);
    float s = sign(e0.x * e2.y - e0.y * e2.x);
    vec2 d = min(min(
        vec2(dot(pq0, pq0), s * (v0.x * e0.y - v0.y * e0.x)),
        vec2(dot(pq1, pq1), s * (v1.x * e1.y - v1.y * e1.x))),
        vec2(dot(pq2, pq2), s * (v2.x * e2.y - v2.y * e2.x)));
    return -sqrt(d.x) * sign(d.y);
}

void main() {
    int kind = int(v_params.x + 0.5);
    float d = 1e5;
    float aa_px = 0.72;

    if (kind == 0) {
        d = sd_box(v_local, v_params.yz, v_params.w);
    } else if (kind == 1) {
        d = abs(sd_box(v_local, v_params.yz, v_params.w)) - 0.55;
    } else {
        float scale = max(v_params.y, 1.0);
        vec2 p = v_local / scale;
        aa_px = 0.95 / scale;
        float sw = 0.060;

        if (kind == 2) {
            d = sd_triangle(p, vec2(-0.34, -0.52), vec2(-0.34, 0.52), vec2(0.56, 0.0)) - 0.09;
        } else if (kind == 3) {
            float b1 = sd_box(p - vec2(-0.27, 0.0), vec2(0.125, 0.52), 0.08);
            float b2 = sd_box(p - vec2( 0.27, 0.0), vec2(0.125, 0.52), 0.08);
            d = min(b1, b2);
        } else if (kind == 4) {
            float body = sd_box(p - vec2(-0.48, 0.0), vec2(0.16, 0.19), 0.05);
            float cone = sd_triangle(p, vec2(-0.44, -0.16), vec2(-0.44, 0.16), vec2(0.06, -0.48)) - 0.03;
            float cone2 = sd_triangle(p, vec2(-0.44, 0.16), vec2(0.06, 0.48), vec2(0.06, -0.48)) - 0.03;
            d = min(body, min(cone, cone2));
            if (v_params.w < 0.5) {
                float x1 = sd_segment(p, vec2(0.28, -0.22), vec2(0.68, 0.22)) - sw;
                float x2 = sd_segment(p, vec2(0.68, -0.22), vec2(0.28, 0.22)) - sw;
                d = min(d, min(x1, x2));
            } else {
                vec2 wp = p - vec2(0.04, 0.0);
                float ang = abs(atan(wp.y, wp.x));
                if (wp.x > 0.0 && ang < 0.78) {
                    float w1 = abs(length(wp) - 0.34) - 0.052;
                    d = min(d, w1);
                    if (v_params.w > 1.5) {
                        float w2 = abs(length(wp) - 0.58) - 0.052;
                        d = min(d, w2);
                    }
                }
            }
        } else if (kind == 5) {
            float frame = abs(sd_box(p, vec2(0.70, 0.50), 0.14)) - sw;
            float div = sd_segment(p, vec2(0.0, -0.48), vec2(0.0, 0.48)) - sw;
            d = min(frame, div);
        } else if (kind == 6) {
            float frame = abs(sd_box(p, vec2(0.70, 0.50), 0.14)) - sw;
            float line = sd_segment(p, vec2(0.0, -0.66), vec2(0.0, 0.66)) - sw;
            float left_fill = sd_box(p - vec2(-0.33, 0.0), vec2(0.21, 0.33), 0.05);
            d = min(min(frame, line), left_fill);
        } else if (kind == 7) {
            d = abs(sd_box(p, vec2(0.70, 0.50), 0.14)) - sw;
        } else if (kind == 8) {
            float c1 = abs(sd_box(p - vec2(-0.28, 0.0), vec2(0.32, 0.20), 0.18)) - sw;
            float c2 = abs(sd_box(p - vec2( 0.28, 0.0), vec2(0.32, 0.20), 0.18)) - sw;
            d = min(c1, c2);
            if (v_params.w < 0.5) {
                float slash = sd_segment(p, vec2(-0.54, 0.48), vec2(0.54, -0.48)) - sw;
                d = min(d, slash);
            }
        } else if (kind == 9) {
            vec2 ap = abs(p);
            float h1 = sd_segment(ap, vec2(0.24, 0.56), vec2(0.56, 0.56)) - sw;
            float v1 = sd_segment(ap, vec2(0.56, 0.24), vec2(0.56, 0.56)) - sw;
            d = min(h1, v1);
        } else if (kind == 10) {
            float x1 = sd_segment(p, vec2(-0.40, -0.40), vec2(0.40, 0.40)) - sw;
            float x2 = sd_segment(p, vec2( 0.40, -0.40), vec2(-0.40, 0.40)) - sw;
            d = min(x1, x2);
        } else if (kind == 11) {
            d = sd_segment(p, vec2(-0.42, 0.0), vec2(0.42, 0.0)) - sw;
        } else if (kind == 12) {
            d = abs(sd_box(p, vec2(0.40, 0.40), 0.08)) - sw;
        } else if (kind == 13) {
            vec2 rp = vec2(p.x * 0.7071 + p.y * 0.7071, -p.x * 0.7071 + p.y * 0.7071);
            float top = sd_segment(rp, vec2(-0.26, -0.44), vec2(0.26, -0.44)) - sw;
            float stem = sd_box(rp - vec2(0.0, -0.15), vec2(0.13, 0.22), 0.04);
            float collar = sd_segment(rp, vec2(-0.36, 0.12), vec2(0.36, 0.12)) - sw;
            float tip = sd_segment(rp, vec2(0.0, 0.12), vec2(0.0, 0.62)) - 0.050;
            d = min(min(top, stem), min(collar, tip));
        } else if (kind == 14) {
            float l1 = sd_segment(p, vec2(-0.54, -0.22), vec2(0.52, -0.22)) - sw;
            float a1 = sd_segment(p, vec2(0.28, -0.44), vec2(0.52, -0.22)) - sw;
            float a2 = sd_segment(p, vec2(0.28,  0.00), vec2(0.52, -0.22)) - sw;
            float l2 = sd_segment(p, vec2(-0.52,  0.24), vec2(0.54,  0.24)) - sw;
            float b1 = sd_segment(p, vec2(-0.28,  0.02), vec2(-0.52, 0.24)) - sw;
            float b2 = sd_segment(p, vec2(-0.28,  0.46), vec2(-0.52, 0.24)) - sw;
            d = min(min(l1, min(a1, a2)), min(l2, min(b1, b2)));
        } else if (kind == 15) {
            float h = sd_segment(p, vec2(-0.44, 0.0), vec2(0.44, 0.0)) - sw;
            float v = sd_segment(p, vec2(0.0, -0.44), vec2(0.0, 0.44)) - sw;
            d = min(h, v);
        } else if (kind == 16) {
            float l1 = sd_segment(p, vec2(-0.50, -0.34), vec2(0.50, -0.34)) - sw;
            float l2 = sd_segment(p, vec2(-0.50,  0.00), vec2(0.50,  0.00)) - sw;
            float l3 = sd_segment(p, vec2(-0.50,  0.34), vec2(0.28,  0.34)) - sw;
            d = min(l1, min(l2, l3));
        }
    }

    float alpha = smoothstep(aa_px, -aa_px, d) * v_color.a;
    if (alpha <= 0.002) discard;
    FragColor = vec4(v_color.rgb, alpha);
}
"#;

/// Pass 2B: Crisp RGBA glyph atlas shader for `cosmic-text`.
pub const TEXT_VERT: &str = r#"#version 330 core
layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec4 a_color;

uniform vec2 u_resolution;

out vec2 v_uv;
out vec4 v_color;

void main() {
    vec2 ndc = vec2(
        (a_pos.x / u_resolution.x) * 2.0 - 1.0,
        1.0 - (a_pos.y / u_resolution.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
    v_uv = a_uv;
    v_color = a_color;
}
"#;

pub const TEXT_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
in vec4 v_color;
out vec4 FragColor;

uniform sampler2D u_atlas;

void main() {
    vec4 s = texture(u_atlas, v_uv);
    float a = s.a * v_color.a;
    if (a <= 0.002) discard;
    FragColor = vec4(s.rgb * v_color.rgb, a);
}
"#;

pub fn compile_program(
    gl: &glow::Context,
    vert_src: &str,
    frag_src: &str,
    label: &str,
) -> Result<glow::Program, String> {
    unsafe {
        let vs = gl
            .create_shader(glow::VERTEX_SHADER)
            .map_err(|e| format!("{label} VS create failed: {e}"))?;
        gl.shader_source(vs, vert_src);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            let log = gl.get_shader_info_log(vs);
            gl.delete_shader(vs);
            return Err(format!("{label} VS compile error:\n{log}"));
        }

        let fs = gl
            .create_shader(glow::FRAGMENT_SHADER)
            .map_err(|e| format!("{label} FS create failed: {e}"))?;
        gl.shader_source(fs, frag_src);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            let log = gl.get_shader_info_log(fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            return Err(format!("{label} FS compile error:\n{log}"));
        }

        let prog = gl
            .create_program()
            .map_err(|e| format!("{label} program create failed: {e}"))?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        gl.detach_shader(prog, vs);
        gl.detach_shader(prog, fs);
        gl.delete_shader(vs);
        gl.delete_shader(fs);

        if !gl.get_program_link_status(prog) {
            let log = gl.get_program_info_log(prog);
            gl.delete_program(prog);
            return Err(format!("{label} link error:\n{log}"));
        }

        Ok(prog)
    }
}
