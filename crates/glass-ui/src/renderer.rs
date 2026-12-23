use crate::hud::{ButtonStyle, HitId, HudState, SurfaceDraw};
use crate::shaders::{compile_program, FULLSCREEN_VERT, VIDEO_COMPOSITE_FRAG};
use crate::shapes::{IconKind, ShapeRenderer};
use crate::text::{TextAlign, TextRenderer, TextWeight};
use glow::HasContext;
use player_core::{AppState, DropZone, SlotId, SplitLayout};

/// Lean, direct zero-copy Cinema Minimalist GPU renderer.
///   1. Direct Video + Filmic Scrim Composite Pass -> swapchain (no extra FBO copy, no blur overhead!)
///   2. Matte Architectural Surfaces, Hairlines, Controls & Weighted Typography Pass
///   3. Scissor-clipped Editorial List Rows Pass
pub struct GlassRenderer {
    empty_vao: glow::VertexArray,
    video_prog: glow::Program,
    shapes: ShapeRenderer,
    text: TextRenderer,
    pub width: i32,
    pub height: i32,
}

impl GlassRenderer {
    pub fn new(gl: &glow::Context, width: i32, height: i32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let empty_vao = unsafe { gl.create_vertex_array().map_err(|e| e.to_string())? };
        let video_prog = compile_program(gl, FULLSCREEN_VERT, VIDEO_COMPOSITE_FRAG, "video_comp")?;
        let shapes = ShapeRenderer::new(gl)?;
        let text = TextRenderer::new(gl)?;

        Ok(Self {
            empty_vao,
            video_prog,
            shapes,
            text,
            width: w,
            height: h,
        })
    }

    pub fn resize(&mut self, _gl: &glow::Context, width: i32, height: i32) {
        self.width = width.max(1);
        self.height = height.max(1);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        gl: &glow::Context,
        state: &AppState,
        hud: &HudState,
        scale: f32,
        _elapsed_sec: f32,
        video_tex0: Option<(glow::Texture, u32, u32)>,
        video_tex1: Option<(glow::Texture, u32, u32)>,
    ) {
        let w = self.width as f32;
        let h = self.height as f32;
        let s = scale.clamp(1.0, 2.5);

        let frame = hud.build_frame(state, w, h, s);

        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::BLEND);

            // PASS 1: Direct Video + Filmic Scrim -> Default Swapchain
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, self.width, self.height);

            gl.use_program(Some(self.video_prog));
            gl.bind_vertex_array(Some(self.empty_vao));

            let (has0, vw0, vh0) = if let Some((tex, vw, vh)) = video_tex0 {
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                (1, vw.max(1) as f32, vh.max(1) as f32)
            } else {
                (0, 1.0, 1.0)
            };

            let (has1, vw1, vh1) = if let Some((tex, vw, vh)) = video_tex1 {
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                (1, vw.max(1) as f32, vh.max(1) as f32)
            } else {
                (0, 1.0, 1.0)
            };

            let split_mode = match state.layout {
                SplitLayout::Single => 0,
                SplitLayout::SideBySide { .. } => 1,
                SplitLayout::Curtain { .. } => 2,
            };
            let drop_zone_i = match hud.drop_zone {
                None => -1,
                Some(DropZone::ReplacePrimary) => 0,
                Some(DropZone::SplitLeft) => 1,
                Some(DropZone::SplitRight) => 2,
                Some(DropZone::ReplaceSecondary) => 3,
                Some(DropZone::AddSubtitle(SlotId::Primary)) => 0,
                Some(DropZone::AddSubtitle(SlotId::Secondary)) => 3,
            };

            gl.uniform_1_i32(gl.get_uniform_location(self.video_prog, "u_tex0").as_ref(), 0);
            gl.uniform_1_i32(gl.get_uniform_location(self.video_prog, "u_tex1").as_ref(), 1);
            gl.uniform_1_i32(gl.get_uniform_location(self.video_prog, "u_has0").as_ref(), has0);
            gl.uniform_1_i32(gl.get_uniform_location(self.video_prog, "u_has1").as_ref(), has1);
            gl.uniform_2_f32(
                gl.get_uniform_location(self.video_prog, "u_video_size0").as_ref(),
                vw0,
                vh0,
            );
            gl.uniform_2_f32(
                gl.get_uniform_location(self.video_prog, "u_video_size1").as_ref(),
                vw1,
                vh1,
            );
            gl.uniform_2_f32(
                gl.get_uniform_location(self.video_prog, "u_resolution").as_ref(),
                w,
                h,
            );
            gl.uniform_1_i32(
                gl.get_uniform_location(self.video_prog, "u_split_mode").as_ref(),
                split_mode,
            );
            gl.uniform_1_f32(
                gl.get_uniform_location(self.video_prog, "u_split_ratio").as_ref(),
                hud.split_ratio.value,
            );
            gl.uniform_1_f32(
                gl.get_uniform_location(self.video_prog, "u_split_blend").as_ref(),
                hud.split_blend.value,
            );
            gl.uniform_1_f32(
                gl.get_uniform_location(self.video_prog, "u_hud_alpha").as_ref(),
                frame.hud_alpha,
            );
            gl.uniform_1_f32(
                gl.get_uniform_location(self.video_prog, "u_scale").as_ref(),
                s,
            );
            gl.uniform_1_i32(
                gl.get_uniform_location(self.video_prog, "u_drop_zone").as_ref(),
                drop_zone_i,
            );
            gl.uniform_1_f32(
                gl.get_uniform_location(self.video_prog, "u_divider_hover").as_ref(),
                hud.divider_hover.value,
            );

            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
        }

        // PASS 2: Architectural Surfaces, Hairlines, Controls & Weighted Typography
        self.shapes.clear();
        self.text.clear_batch();

        for surf in &frame.surfaces {
            self.push_surface(surf);
        }

        // Subtle gliding flat hover wash (only for Ghost / MutedGhost / Danger buttons)
        if hud.hover_pill_a.value > 0.01 {
            if let Some(btn) = hud
                .hovered
                .and_then(|id| frame.buttons.iter().find(|b| b.id == id))
            {
                if matches!(
                    btn.style,
                    ButtonStyle::Ghost | ButtonStyle::MutedGhost | ButtonStyle::Danger
                ) {
                    let col = if btn.style == ButtonStyle::Danger {
                        [0.90, 0.24, 0.28, 0.28 * hud.hover_pill_a.value * btn.alpha]
                    } else {
                        [1.0, 1.0, 1.0, 0.09 * hud.hover_pill_a.value * btn.alpha]
                    };
                    self.shapes.push_round_rect(
                        hud.hover_pill_x.value,
                        hud.hover_pill_y.value,
                        hud.hover_pill_w.value,
                        hud.hover_pill_h.value,
                        btn.radius,
                        col,
                    );
                }
            }
        }

        // Buttons
        for btn in &frame.buttons {
            let is_pressed = hud.pressed == Some(btn.id);
            let is_hovered = hud.hovered == Some(btn.id);
            let press_scale = if is_pressed { 0.91 } else { 1.0 };
            let a = btn.alpha;

            let (fg, use_shadow) = match btn.style {
                ButtonStyle::SolidWhite => {
                    let fill_rgb = if is_hovered { 1.0 } else { 0.94 };
                    self.shapes.push_round_rect(
                        btn.rect.x,
                        btn.rect.y,
                        btn.rect.w,
                        btn.rect.h,
                        btn.radius,
                        [fill_rgb, fill_rgb, fill_rgb + 0.01, a],
                    );
                    ([0.04, 0.045, 0.055, a], false)
                }
                ButtonStyle::MatteOutlined => {
                    let bg = if is_hovered { 0.12 } else { 0.085 };
                    self.shapes.push_round_rect(
                        btn.rect.x,
                        btn.rect.y,
                        btn.rect.w,
                        btn.rect.h,
                        btn.radius,
                        [bg, bg + 0.005, bg + 0.012, a],
                    );
                    self.shapes.push_round_outline(
                        btn.rect.x,
                        btn.rect.y,
                        btn.rect.w,
                        btn.rect.h,
                        btn.radius,
                        [1.0, 1.0, 1.0, (if is_hovered { 0.22 } else { 0.13 }) * a],
                    );
                    ([0.94, 0.95, 0.97, a], false)
                }
                ButtonStyle::TabActive => {
                    // Razor-sharp 2px pure-white architectural underline indicator
                    self.shapes.push_round_rect(
                        btn.rect.x,
                        btn.rect.bottom() - 1.5,
                        btn.rect.w,
                        2.0 * s.min(1.5),
                        1.0,
                        [0.96, 0.97, 0.99, a],
                    );
                    ([0.96, 0.97, 0.99, a], false)
                }
                ButtonStyle::TabInactive => (
                    [0.92, 0.94, 0.97, (if is_hovered { 0.80 } else { 0.45 }) * a],
                    false,
                ),
                ButtonStyle::MutedGhost => (
                    [0.94, 0.95, 0.98, (if is_hovered { 0.95 } else { 0.54 }) * a],
                    btn.text_shadow,
                ),
                ButtonStyle::Danger => (
                    if is_hovered {
                        [1.0, 0.92, 0.92, a]
                    } else {
                        [0.94, 0.95, 0.98, 0.58 * a]
                    },
                    btn.text_shadow,
                ),
                ButtonStyle::Ghost => (
                    [0.97, 0.98, 1.0, (if is_hovered { 1.0 } else { 0.88 }) * a],
                    btn.text_shadow,
                ),
            };

            if let Some((icon, extra)) = btn.icon {
                let half = (btn.rect.h.min(btn.rect.w) * btn.icon_scale) * press_scale;
                self.shapes
                    .push_icon(btn.rect.cx(), btn.rect.cy(), half, icon, extra, fg);
            }
            if let Some(label) = &btn.label {
                self.text.queue_text_weighted(
                    gl,
                    label,
                    btn.rect.cx(),
                    btn.rect.cy(),
                    btn.font_size,
                    btn.weight,
                    fg,
                    TextAlign::Center,
                    Some(btn.rect.w),
                    use_shadow,
                );
            }
        }

        // Edge-to-Edge Elastic Cinema Scrubbers
        for sb in &frame.seek_bars {
            let a = sb.alpha;
            let track_h = (3.0 + 3.0 * sb.hover_t) * s;
            let ty = sb.rect.cy() - track_h * 0.5;

            self.shapes.push_round_rect(
                sb.rect.x,
                ty,
                sb.rect.w,
                track_h,
                track_h * 0.5,
                [1.0, 1.0, 1.0, 0.22 * a],
            );
            if let Some(hf) = sb.hover_frac {
                self.shapes.push_round_rect(
                    sb.rect.x,
                    ty,
                    sb.rect.w * hf,
                    track_h,
                    track_h * 0.5,
                    [1.0, 1.0, 1.0, 0.20 * sb.hover_t * a],
                );
            }
            if let Some(ab_a) = sb.ab_a {
                let ax = sb.rect.x + sb.rect.w * ab_a.clamp(0.0, 1.0);
                if let Some(ab_b) = sb.ab_b {
                    let bx = sb.rect.x + sb.rect.w * ab_b.clamp(0.0, 1.0);
                    self.shapes.push_round_rect(
                        ax.min(bx),
                        ty - 0.5,
                        (bx - ax).abs().max(3.0),
                        track_h + 1.0,
                        track_h * 0.5,
                        [0.95, 0.96, 0.98, 0.55 * a],
                    );
                } else {
                    self.shapes
                        .push_circle(ax, sb.rect.cy(), 3.8 * s, [1.0, 1.0, 1.0, 0.95 * a]);
                }
            }
            let fill_w = (sb.rect.w * sb.progress).max(track_h);
            let fill_a = if sb.focused { 0.96 } else { 0.72 } * a;
            self.shapes.push_round_rect(
                sb.rect.x,
                ty,
                fill_w.min(sb.rect.w),
                track_h,
                track_h * 0.5,
                [1.0, 1.0, 1.0, fill_a],
            );
            if sb.hover_t > 0.04 {
                let thumb_r = (3.5 + 3.0 * sb.hover_t) * s;
                let thumb_x = sb.rect.x + sb.rect.w * sb.progress;
                self.shapes.push_circle(
                    thumb_x,
                    sb.rect.cy(),
                    thumb_r,
                    [1.0, 1.0, 1.0, sb.hover_t * a],
                );
            }
        }

        // Minimal Hairline Volume Bars
        for vb in &frame.volume_bars {
            let a = vb.alpha;
            let th = 3.0 * s;
            let ty = vb.rect.cy() - th * 0.5;
            self.shapes.push_round_rect(
                vb.rect.x,
                ty,
                vb.rect.w,
                th,
                th * 0.5,
                [1.0, 1.0, 1.0, 0.22 * a],
            );
            let col = if vb.muted {
                [1.0, 1.0, 1.0, 0.30 * a]
            } else {
                [1.0, 1.0, 1.0, 0.92 * a]
            };
            let fw = (vb.rect.w * vb.value).max(0.0);
            if fw > 1.0 {
                self.shapes
                    .push_round_rect(vb.rect.x, ty, fw, th, th * 0.5, col);
            }
            self.shapes
                .push_circle(vb.rect.x + fw, vb.rect.cy(), 4.2 * s, col);
        }

        for td in &frame.texts {
            self.text.queue_text_weighted(
                gl,
                &td.text,
                td.x,
                td.cy,
                td.size,
                td.weight,
                td.color,
                td.align,
                td.max_w,
                td.shadow,
            );
        }

        self.shapes.flush(gl, w, h);
        self.text.flush(gl, w, h);

        // PASS 3: Scissor-Clipped Full-Width Editorial List Rows (zero boxed cards!)
        if let Some(clip) = frame.list_clip {
            if !frame.list_rows.is_empty() || frame.list_scroll_thumb.is_some() {
                let sc_x = (clip.x.floor() as i32).max(0);
                let sc_w = (clip.w.ceil() as i32).max(1);
                let sc_h = (clip.h.ceil() as i32).max(1);
                let sc_y = (self.height - (clip.bottom().ceil() as i32)).max(0);

                unsafe {
                    gl.enable(glow::SCISSOR_TEST);
                    gl.scissor(sc_x, sc_y, sc_w, sc_h);
                }

                self.shapes.clear();
                self.text.clear_batch();

                for row in &frame.list_rows {
                    let a = row.alpha;
                    let row_hovered = matches!(
                        hud.hovered,
                        Some(HitId::LibraryPlayRow(i))
                            | Some(HitId::LibrarySplitRow(i))
                            | Some(HitId::LibraryDeleteRow(i))
                            if i == row.index
                    );
                    let split_hovered = hud.hovered == Some(HitId::LibrarySplitRow(row.index));
                    let del_hovered = hud.hovered == Some(HitId::LibraryDeleteRow(row.index));

                    // Clean flat hover/active wash (no permanent heavy boxes!)
                    if row.is_playing || row_hovered {
                        self.shapes.push_round_rect(
                            row.rect.x,
                            row.rect.y + 2.0,
                            row.rect.w,
                            row.rect.h - 4.0,
                            8.0 * s,
                            [1.0, 1.0, 1.0, (if row.is_playing { 0.08 } else { 0.045 }) * a],
                        );
                    }

                    // Hairline bottom divider between editorial rows
                    self.shapes.push_round_rect(
                        row.rect.x + 8.0 * s,
                        row.rect.bottom() - 1.0,
                        row.rect.w - 16.0 * s,
                        1.0,
                        0.0,
                        [1.0, 1.0, 1.0, 0.055 * a],
                    );

                    // Minimalist bare Play glyph on left (no fat circle!)
                    let icon_x = row.rect.x + 18.0 * s;
                    let icon_col = if row.is_playing {
                        [1.0, 1.0, 1.0, a]
                    } else if row_hovered {
                        [0.95, 0.96, 0.98, 0.92 * a]
                    } else {
                        [1.0, 1.0, 1.0, 0.28 * a]
                    };
                    self.shapes.push_icon(
                        icon_x,
                        row.rect.cy(),
                        6.2 * s,
                        IconKind::Play,
                        0.0,
                        icon_col,
                    );

                    let title_x = row.rect.x + 38.0 * s;

                    if !row.compact {
                        // Wide Home editorial layout: Single clean horizontal line with right-aligned metadata & progress bar!
                        let meta_right = row.split_btn.x - 16.0 * s;
                        let prog_w = if row.progress.is_some() { 96.0 * s } else { 0.0 };
                        let time_w = if !row.time_label.is_empty() {
                            116.0 * s
                        } else {
                            0.0
                        };
                        let title_max_w = (meta_right - prog_w - time_w - title_x - 20.0 * s).max(120.0 * s);

                        self.text.queue_text_weighted(
                            gl,
                            &row.title,
                            title_x,
                            row.rect.cy(),
                            13.5 * s,
                            if row.is_playing || row_hovered {
                                TextWeight::Medium
                            } else {
                                TextWeight::Regular
                            },
                            [0.95, 0.96, 0.98, (if row_hovered { 1.0 } else { 0.88 }) * a],
                            TextAlign::Left,
                            Some(title_max_w),
                            false,
                        );

                        if !row.time_label.is_empty() {
                            self.text.queue_text_weighted(
                                gl,
                                &row.time_label,
                                meta_right,
                                row.rect.cy(),
                                12.0 * s,
                                TextWeight::Regular,
                                [0.52, 0.55, 0.61, a],
                                TextAlign::Right,
                                None,
                                false,
                            );
                        }

                        if let Some(prog) = row.progress {
                            let bx = meta_right - time_w - prog_w;
                            let bh = 2.5 * s;
                            let by = row.rect.cy() - bh * 0.5;
                            self.shapes.push_round_rect(
                                bx,
                                by,
                                prog_w,
                                bh,
                                bh * 0.5,
                                [1.0, 1.0, 1.0, 0.11 * a],
                            );
                            self.shapes.push_round_rect(
                                bx,
                                by,
                                (prog_w * prog).max(bh),
                                bh,
                                bh * 0.5,
                                [0.94, 0.95, 0.98, 0.82 * a],
                            );
                        }
                    } else {
                        // Compact Side-Drawer layout: clean 2-line hierarchy
                        let title_max_w = (row.split_btn.x - title_x - 8.0 * s).max(60.0 * s);
                        self.text.queue_text_weighted(
                            gl,
                            &row.title,
                            title_x,
                            row.rect.y + row.rect.h * 0.36,
                            12.5 * s,
                            if row.is_playing {
                                TextWeight::Medium
                            } else {
                                TextWeight::Regular
                            },
                            [0.95, 0.96, 0.98, (if row_hovered || row.is_playing { 1.0 } else { 0.86 }) * a],
                            TextAlign::Left,
                            Some(title_max_w),
                            false,
                        );
                        if !row.time_label.is_empty() {
                            self.text.queue_text_weighted(
                                gl,
                                &row.time_label,
                                title_x,
                                row.rect.y + row.rect.h * 0.70,
                                11.0 * s,
                                TextWeight::Regular,
                                [0.48, 0.51, 0.57, a],
                                TextAlign::Left,
                                Some(title_max_w),
                                false,
                            );
                        }
                    }

                    // Quiet right-side inline actions (Split + Delete)
                    if split_hovered {
                        self.shapes.push_round_rect(
                            row.split_btn.x,
                            row.split_btn.y,
                            row.split_btn.w,
                            row.split_btn.h,
                            6.0 * s,
                            [1.0, 1.0, 1.0, 0.12 * a],
                        );
                    }
                    self.shapes.push_icon(
                        row.split_btn.cx(),
                        row.split_btn.cy(),
                        7.0 * s,
                        IconKind::SplitSideBySide,
                        0.0,
                        [
                            1.0,
                            1.0,
                            1.0,
                            (if split_hovered {
                                1.0
                            } else if row_hovered {
                                0.72
                            } else {
                                0.24
                            }) * a,
                        ],
                    );

                    if del_hovered {
                        self.shapes.push_round_rect(
                            row.delete_btn.x,
                            row.delete_btn.y,
                            row.delete_btn.w,
                            row.delete_btn.h,
                            6.0 * s,
                            [0.90, 0.24, 0.28, 0.30 * a],
                        );
                    }
                    self.shapes.push_icon(
                        row.delete_btn.cx(),
                        row.delete_btn.cy(),
                        6.4 * s,
                        IconKind::Close,
                        0.0,
                        [
                            1.0,
                            1.0,
                            1.0,
                            (if del_hovered {
                                1.0
                            } else if row_hovered {
                                0.65
                            } else {
                                0.18
                            }) * a,
                        ],
                    );
                }

                if let Some(thumb) = frame.list_scroll_thumb {
                    self.shapes.push_round_rect(
                        thumb.x,
                        thumb.y,
                        thumb.w,
                        thumb.h,
                        thumb.w * 0.5,
                        [1.0, 1.0, 1.0, 0.22],
                    );
                }

                self.shapes.flush(gl, w, h);
                self.text.flush(gl, w, h);

                unsafe {
                    gl.disable(glow::SCISSOR_TEST);
                }
            }
        }

        // PASS 4: Topmost overlays (Scrubber time badge, drop hint, toasts)
        if !frame.overlay_surfaces.is_empty() || !frame.overlay_texts.is_empty() {
            self.shapes.clear();
            self.text.clear_batch();
            for surf in &frame.overlay_surfaces {
                self.push_surface(surf);
            }
            for td in &frame.overlay_texts {
                self.text.queue_text_weighted(
                    gl,
                    &td.text,
                    td.x,
                    td.cy,
                    td.size,
                    td.weight,
                    td.color,
                    td.align,
                    td.max_w,
                    td.shadow,
                );
            }
            self.shapes.flush(gl, w, h);
            self.text.flush(gl, w, h);
        }
    }

    fn push_surface(&mut self, surf: &SurfaceDraw) {
        if surf.fill[3] > 0.002 {
            self.shapes.push_round_rect(
                surf.rect.x,
                surf.rect.y,
                surf.rect.w,
                surf.rect.h,
                surf.radius,
                surf.fill,
            );
        }
        if let Some(border) = surf.border {
            if border[3] > 0.002 {
                self.shapes.push_round_outline(
                    surf.rect.x,
                    surf.rect.y,
                    surf.rect.w,
                    surf.rect.h,
                    surf.radius,
                    border,
                );
            }
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        self.shapes.destroy(gl);
        self.text.destroy(gl);
        unsafe {
            gl.delete_program(self.video_prog);
            gl.delete_vertex_array(self.empty_vao);
        }
    }
}
