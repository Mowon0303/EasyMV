use crate::shaders::{compile_program, TEXT_FRAG, TEXT_VERT};
use bytemuck::{Pod, Zeroable};
use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight,
};
use glow::HasContext;
use std::collections::HashMap;

const ATLAS_SIZE: i32 = 1024;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TextVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

#[derive(Clone, Copy)]
struct AtlasEntry {
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    width: i32,
    height: i32,
    left: i32,
    top: i32,
}

#[derive(Debug, Clone, Copy)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextWeight {
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl TextWeight {
    fn to_cosmic(self) -> Weight {
        match self {
            TextWeight::Regular => Weight::NORMAL,
            TextWeight::Medium => Weight::MEDIUM,
            TextWeight::SemiBold => Weight::SEMIBOLD,
            TextWeight::Bold => Weight::BOLD,
        }
    }
}

/// GPU glyph atlas text renderer backed by `cosmic-text` with explicit font weight hierarchy
/// and crisp Windows modern UI font selection (`Microsoft YaHei UI` + `Segoe UI` fallback).
pub struct TextRenderer {
    font_system: FontSystem,
    swash_cache: SwashCache,
    atlas_tex: glow::Texture,
    entries: HashMap<CacheKey, AtlasEntry>,
    cursor_x: i32,
    cursor_y: i32,
    row_height: i32,

    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    vertices: Vec<TextVertex>,
}

impl TextRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let font_system = FontSystem::new();
        let swash_cache = SwashCache::new();
        let prog = compile_program(gl, TEXT_VERT, TEXT_FRAG, "text")?;

        let (atlas_tex, vao, vbo) = unsafe {
            let tex = gl.create_texture().map_err(|e| e.to_string())?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_S,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_T,
                glow::CLAMP_TO_EDGE as i32,
            );
            let zeros = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize];
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                ATLAS_SIZE,
                ATLAS_SIZE,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&zeros)),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);

            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));

            let stride = std::mem::size_of::<TextVertex>() as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 8);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, stride, 16);

            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            (tex, vao, vbo)
        };

        Ok(Self {
            font_system,
            swash_cache,
            atlas_tex,
            entries: HashMap::new(),
            cursor_x: 1,
            cursor_y: 1,
            row_height: 0,
            prog,
            vao,
            vbo,
            vertices: Vec::with_capacity(2048),
        })
    }

    pub fn clear_batch(&mut self) {
        self.vertices.clear();
    }

    fn reset_atlas(&mut self, gl: &glow::Context) {
        self.entries.clear();
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.row_height = 0;
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.atlas_tex));
            let zeros = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize];
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                ATLAS_SIZE,
                ATLAS_SIZE,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&zeros)),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    fn get_or_upload(&mut self, gl: &glow::Context, key: CacheKey) -> Option<AtlasEntry> {
        if let Some(&entry) = self.entries.get(&key) {
            return Some(entry);
        }

        let (w, h, left, top, rgba) = {
            let image = self
                .swash_cache
                .get_image(&mut self.font_system, key)
                .as_ref()?;
            let w = image.placement.width as i32;
            let h = image.placement.height as i32;
            if w <= 0 || h <= 0 {
                return None;
            }
            let rgba: Vec<u8> = match image.content {
                SwashContent::Mask => {
                    let mut buf = Vec::with_capacity((w * h * 4) as usize);
                    for &a in &image.data {
                        buf.extend_from_slice(&[255, 255, 255, a]);
                    }
                    buf
                }
                SwashContent::Color => image.data.clone(),
                SwashContent::SubpixelMask => {
                    let mut buf = Vec::with_capacity((w * h * 4) as usize);
                    for chunk in image.data.chunks_exact(3) {
                        let a =
                            ((chunk[0] as u16 + chunk[1] as u16 + chunk[2] as u16) / 3) as u8;
                        buf.extend_from_slice(&[255, 255, 255, a]);
                    }
                    buf
                }
            };
            (w, h, image.placement.left, image.placement.top, rgba)
        };

        if self.cursor_x + w + 2 >= ATLAS_SIZE {
            self.cursor_x = 1;
            self.cursor_y += self.row_height + 2;
            self.row_height = 0;
        }
        if self.cursor_y + h + 2 >= ATLAS_SIZE {
            self.reset_atlas(gl);
        }

        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x += w + 2;
        self.row_height = self.row_height.max(h);

        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.atlas_tex));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                x,
                y,
                w,
                h,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&rgba)),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
        }

        let inv = 1.0 / ATLAS_SIZE as f32;
        let entry = AtlasEntry {
            uv_min: [x as f32 * inv, y as f32 * inv],
            uv_max: [(x + w) as f32 * inv, (y + h) as f32 * inv],
            width: w,
            height: h,
            left,
            top,
        };
        self.entries.insert(key, entry);
        Some(entry)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn queue_text_weighted(
        &mut self,
        gl: &glow::Context,
        text: &str,
        x: f32,
        center_y: f32,
        font_size: f32,
        weight: TextWeight,
        color: [f32; 4],
        align: TextAlign,
        max_width: Option<f32>,
        with_shadow: bool,
    ) -> f32 {
        if text.is_empty() || color[3] <= 0.002 {
            return 0.0;
        }

        let line_height = (font_size * 1.28).ceil();
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(font_size, line_height));
        buffer.set_size(&mut self.font_system, max_width, Some(line_height * 1.5));

        let attrs = Attrs::new()
            .family(Family::Name("Microsoft YaHei UI"))
            .weight(weight.to_cosmic());

        buffer.set_text(&mut self.font_system, text, attrs, Shaping::Advanced);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut drawn_width: f32 = 0.0;
        let mut glyphs_to_draw = Vec::new();
        if let Some(run) = buffer.layout_runs().next() {
            drawn_width = run.line_w;
            let origin_x = match align {
                TextAlign::Left => x,
                TextAlign::Center => x - run.line_w * 0.5,
                TextAlign::Right => x - run.line_w,
            };
            let baseline_y = center_y + font_size * 0.35;
            for glyph in run.glyphs.iter() {
                if let Some(mw) = max_width {
                    if glyph.x + glyph.w > mw {
                        break;
                    }
                }
                let phys = glyph.physical((origin_x, baseline_y), 1.0);
                glyphs_to_draw.push((phys.cache_key, phys.x, phys.y));
            }
        }

        let shadow_color = [0.0, 0.0, 0.0, color[3] * 0.45];
        for (cache_key, gx, gy) in glyphs_to_draw {
            if let Some(entry) = self.get_or_upload(gl, cache_key) {
                let x0 = (gx + entry.left) as f32;
                let y0 = (gy - entry.top) as f32;
                let x1 = x0 + entry.width as f32;
                let y1 = y0 + entry.height as f32;
                if with_shadow {
                    self.push_quad(
                        x0,
                        y0 + 1.0,
                        x1,
                        y1 + 1.0,
                        entry.uv_min,
                        entry.uv_max,
                        shadow_color,
                    );
                }
                self.push_quad(x0, y0, x1, y1, entry.uv_min, entry.uv_max, color);
            }
        }

        drawn_width
    }

    #[allow(clippy::too_many_arguments)]
    fn push_quad(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        uv0: [f32; 2],
        uv1: [f32; 2],
        color: [f32; 4],
    ) {
        let v0 = TextVertex { pos: [x0, y0], uv: [uv0[0], uv0[1]], color };
        let v1 = TextVertex { pos: [x1, y0], uv: [uv1[0], uv0[1]], color };
        let v2 = TextVertex { pos: [x1, y1], uv: [uv1[0], uv1[1]], color };
        let v3 = TextVertex { pos: [x0, y1], uv: [uv0[0], uv1[1]], color };
        self.vertices.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
    }

    pub fn flush(&mut self, gl: &glow::Context, width: f32, height: f32) {
        if self.vertices.is_empty() {
            return;
        }
        unsafe {
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.prog));
            let loc_res = gl.get_uniform_location(self.prog, "u_resolution");
            let loc_tex = gl.get_uniform_location(self.prog, "u_atlas");
            gl.uniform_2_f32(loc_res.as_ref(), width, height);
            gl.uniform_1_i32(loc_tex.as_ref(), 0);

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.atlas_tex));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytemuck::cast_slice(&self.vertices),
                glow::STREAM_DRAW,
            );
            gl.draw_arrays(glow::TRIANGLES, 0, self.vertices.len() as i32);

            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.vertices.clear();
    }

    pub fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_texture(self.atlas_tex);
            gl.delete_program(self.prog);
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vbo);
        }
    }
}
