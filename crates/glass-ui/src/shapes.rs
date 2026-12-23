use crate::shaders::{compile_program, UI_SHAPE_FRAG, UI_SHAPE_VERT};
use bytemuck::{Pod, Zeroable};
use glow::HasContext;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum IconKind {
    Play = 2,
    Pause = 3,
    Speaker = 4,
    SplitSideBySide = 5,
    SplitCurtain = 6,
    SingleScreen = 7,
    SyncLink = 8,
    Fullscreen = 9,
    Close = 10,
    Minimize = 11,
    Maximize = 12,
    Pin = 13,
    Swap = 14,
    Plus = 15,
    List = 16,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShapeVertex {
    pos: [f32; 2],
    local: [f32; 2],
    color: [f32; 4],
    params: [f32; 4],
}

/// Single-draw-call batched renderer for anti-aliased SDF rounded boxes, circles, and vector icons.
pub struct ShapeRenderer {
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    vertices: Vec<ShapeVertex>,
}

impl ShapeRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let prog = compile_program(gl, UI_SHAPE_VERT, UI_SHAPE_FRAG, "ui_shape")?;
        let (vao, vbo) = unsafe {
            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));

            let stride = std::mem::size_of::<ShapeVertex>() as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 8);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, stride, 16);
            gl.enable_vertex_attrib_array(3);
            gl.vertex_attrib_pointer_f32(3, 4, glow::FLOAT, false, stride, 32);

            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            (vao, vbo)
        };
        Ok(Self {
            prog,
            vao,
            vbo,
            vertices: Vec::with_capacity(2048),
        })
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
    }

    pub fn push_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: [f32; 4],
    ) {
        if w <= 0.1 || h <= 0.1 || color[3] <= 0.002 {
            return;
        }
        let hw = w * 0.5;
        let hh = h * 0.5;
        let cx = x + hw;
        let cy = y + hh;
        self.push_quad_centered(cx, cy, hw + 2.0, hh + 2.0, color, [0.0, hw, hh, radius]);
    }

    pub fn push_round_outline(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: [f32; 4],
    ) {
        if w <= 0.1 || h <= 0.1 || color[3] <= 0.002 {
            return;
        }
        let hw = w * 0.5;
        let hh = h * 0.5;
        let cx = x + hw;
        let cy = y + hh;
        self.push_quad_centered(cx, cy, hw + 3.0, hh + 3.0, color, [1.0, hw, hh, radius]);
    }

    pub fn push_circle(&mut self, cx: f32, cy: f32, r: f32, color: [f32; 4]) {
        self.push_round_rect(cx - r, cy - r, r * 2.0, r * 2.0, r, color);
    }

    pub fn push_icon(
        &mut self,
        cx: f32,
        cy: f32,
        half_size: f32,
        kind: IconKind,
        extra: f32,
        color: [f32; 4],
    ) {
        if half_size <= 0.5 || color[3] <= 0.002 {
            return;
        }
        let pad = half_size + 2.0;
        self.push_quad_centered(
            cx,
            cy,
            pad,
            pad,
            color,
            [kind as u32 as f32, half_size, half_size, extra],
        );
    }

    fn push_quad_centered(
        &mut self,
        cx: f32,
        cy: f32,
        qw: f32,
        qh: f32,
        color: [f32; 4],
        params: [f32; 4],
    ) {
        let v0 = ShapeVertex {
            pos: [cx - qw, cy - qh],
            local: [-qw, -qh],
            color,
            params,
        };
        let v1 = ShapeVertex {
            pos: [cx + qw, cy - qh],
            local: [qw, -qh],
            color,
            params,
        };
        let v2 = ShapeVertex {
            pos: [cx + qw, cy + qh],
            local: [qw, qh],
            color,
            params,
        };
        let v3 = ShapeVertex {
            pos: [cx - qw, cy + qh],
            local: [-qw, qh],
            color,
            params,
        };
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
            gl.uniform_2_f32(loc_res.as_ref(), width, height);

            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytemuck::cast_slice(&self.vertices),
                glow::STREAM_DRAW,
            );
            gl.draw_arrays(glow::TRIANGLES, 0, self.vertices.len() as i32);
            gl.bind_vertex_array(None);
        }
        self.vertices.clear();
    }

    pub fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_program(self.prog);
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vbo);
        }
    }
}
