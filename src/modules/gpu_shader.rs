use eframe::glow::{self, HasContext};

/// True GPU Hardware Stress Engine using an OpenGL GLSL 330 Fragment Shader (Raymarching Mandelbulb + ALU)
/// with incremental VRAM texture allocation (no UI hitching), GL_OUT_OF_MEMORY detection,
/// and guarded sampler binding.
pub struct GpuShaderRenderer {
    program: glow::Program,
    vao: glow::VertexArray,
    u_time: Option<glow::UniformLocation>,
    u_extreme: Option<glow::UniformLocation>,
    u_has_vram: Option<glow::UniformLocation>,
    u_vram_tex: Option<glow::UniformLocation>,
    vram_textures: Vec<glow::Texture>,
    vram_pattern_16mb: Option<Vec<u8>>,
    vram_oom_capped: bool,
    pub vram_allocated_mb: usize,
}

const VERT_SRC_330: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    v_uv = pos * 2.0 - 1.0;
    gl_Position = vec4(v_uv, 0.0, 1.0);
}
"#;

const FRAG_SRC_330: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform float u_time;
uniform int u_extreme;
uniform int u_has_vram;
uniform sampler2D u_vram_tex;

float sdMandelbulb(vec3 p) {
    vec3 z = p;
    float dr = 1.0;
    float r = 0.0;
    int max_iter = u_extreme != 0 ? 12 : 5;
    for (int i = 0; i < 12; i++) {
        if (i >= max_iter) break;
        r = length(z);
        if (r > 2.2) break;
        float theta = acos(clamp(z.z / max(r, 0.0001), -1.0, 1.0));
        float phi = atan(z.y, z.x);
        dr = pow(r, 7.0) * 8.0 * dr + 1.0;
        float zr = pow(r, 8.0);
        theta = theta * 8.0 + u_time * 0.25;
        phi = phi * 8.0 - u_time * 0.18;
        z = zr * vec3(sin(theta) * cos(phi), sin(phi) * sin(theta), cos(theta));
        z += p;
    }
    return 0.5 * log(max(r, 0.0001)) * r / max(dr, 0.0001);
}

void main() {
    vec2 uv = v_uv;
    uv.x *= 1.85;
    float ang = u_time * 0.55;
    mat2 rot = mat2(cos(ang), -sin(ang), sin(ang), cos(ang));

    vec3 ro = vec3(0.0, 0.0, -2.35);
    vec3 rd = normalize(vec3(uv, 1.45));
    ro.xz = rot * ro.xz;
    rd.xz = rot * rd.xz;

    float t = 0.0;
    float glow_acc = 0.0;
    int steps = u_extreme != 0 ? 140 : 42;
    for (int i = 0; i < 140; i++) {
        if (i >= steps) break;
        vec3 p = ro + rd * t;
        float d = sdMandelbulb(p);
        glow_acc += 0.014 / (0.015 + abs(d));
        if (d < 0.0015 || t > 5.5) break;
        t += d * 0.72;
    }

    vec3 col = 0.5 + 0.5 * cos(u_time * 0.8 + vec3(0.0, 2.1, 4.2) + glow_acc * 0.22);
    col *= clamp(glow_acc * 0.085, 0.0, 1.6);

    // Extra ALU + VRAM bandwidth sampling in extreme mode (only samples u_vram_tex when bound)
    if (u_extreme != 0) {
        vec3 vram_sample = vec3(0.0);
        if (u_has_vram != 0) {
            vec2 tex_uv = fract(v_uv * 0.5 + 0.5 + vec2(u_time * 0.17, u_time * 0.11));
            vram_sample = texture(u_vram_tex, tex_uv).rgb;
        }
        vec3 acc = col + vram_sample * 0.05;
        for (int k = 0; k < 48; k++) {
            acc = sin(acc * 3.14159 + vec3(float(k) * 0.13 + u_time));
        }
        col = mix(col, abs(acc) * 0.35 + col, 0.14);
    }
    frag_color = vec4(col, 1.0);
}
"#;

impl GpuShaderRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let program = gl.create_program().map_err(|e| e.to_string())?;
            let vs = compile_shader(gl, glow::VERTEX_SHADER, VERT_SRC_330)?;
            let fs = compile_shader(gl, glow::FRAGMENT_SHADER, FRAG_SRC_330)?;
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.link_program(program);
            let linked = gl.get_program_link_status(program);
            gl.detach_shader(program, vs);
            gl.detach_shader(program, fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            if !linked {
                let log = gl.get_program_info_log(program);
                gl.delete_program(program);
                return Err(format!("GLSL link failed: {log}"));
            }
            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let u_time = gl.get_uniform_location(program, "u_time");
            let u_extreme = gl.get_uniform_location(program, "u_extreme");
            let u_has_vram = gl.get_uniform_location(program, "u_has_vram");
            let u_vram_tex = gl.get_uniform_location(program, "u_vram_tex");
            Ok(Self {
                program,
                vao,
                u_time,
                u_extreme,
                u_has_vram,
                u_vram_tex,
                vram_textures: Vec::new(),
                vram_pattern_16mb: None,
                vram_oom_capped: false,
                vram_allocated_mb: 0,
            })
        }
    }

    /// Incrementally allocates up to 4 x 16 MB textures per frame (preventing UI freezes)
    /// and checks gl.get_error() so GL_OUT_OF_MEMORY stops cleanly on low-VRAM GPUs.
    fn sync_vram_pressure(&mut self, gl: &glow::Context, target_mb: usize) {
        let target_slots = (target_mb / 16).min(64);
        if target_slots < self.vram_textures.len() {
            self.vram_oom_capped = false;
        }
        unsafe {
            while self.vram_textures.len() > target_slots {
                if let Some(tex) = self.vram_textures.pop() {
                    gl.delete_texture(tex);
                }
            }
            if target_slots == 0 {
                self.vram_pattern_16mb = None;
                self.vram_allocated_mb = 0;
                return;
            }
            if self.vram_textures.len() < target_slots && !self.vram_oom_capped {
                let pattern = self.vram_pattern_16mb.get_or_insert_with(|| {
                    let mut p = vec![0u8; 2048 * 2048 * 4];
                    for (i, b) in p.iter_mut().enumerate() {
                        *b = ((i.wrapping_mul(31) ^ (i >> 7)) & 0xFF) as u8;
                    }
                    p
                });
                // Clear prior GL errors before allocation
                while gl.get_error() != glow::NO_ERROR {}
                let mut uploaded_this_frame = 0usize;
                while self.vram_textures.len() < target_slots && uploaded_this_frame < 4 {
                    let Ok(tex) = gl.create_texture() else { break };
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
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        2048,
                        2048,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        Some(pattern),
                    );
                    if gl.get_error() != glow::NO_ERROR {
                        gl.delete_texture(tex);
                        self.vram_oom_capped = true;
                        break;
                    }
                    self.vram_textures.push(tex);
                    uploaded_this_frame += 1;
                }
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
        }
        self.vram_allocated_mb = self.vram_textures.len() * 16;
    }

    pub fn paint(&mut self, gl: &glow::Context, time_secs: f32, extreme: bool, vram_target_mb: usize) {
        self.sync_vram_pressure(gl, if extreme { vram_target_mb } else { 0 });
        unsafe {
            gl.use_program(Some(self.program));
            if let Some(ref loc) = self.u_time {
                gl.uniform_1_f32(Some(loc), time_secs);
            }
            if let Some(ref loc) = self.u_extreme {
                gl.uniform_1_i32(Some(loc), if extreme { 1 } else { 0 });
            }
            let has_tex = !self.vram_textures.is_empty();
            if let Some(ref loc) = self.u_has_vram {
                gl.uniform_1_i32(Some(loc), if has_tex { 1 } else { 0 });
            }
            if has_tex {
                let idx = ((time_secs * 10.0) as usize) % self.vram_textures.len();
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.vram_textures[idx]));
                if let Some(ref loc) = self.u_vram_tex {
                    gl.uniform_1_i32(Some(loc), 0);
                }
            }
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        unsafe {
            for tex in self.vram_textures.drain(..) {
                gl.delete_texture(tex);
            }
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
        }
        self.vram_pattern_16mb = None;
        self.vram_allocated_mb = 0;
    }
}

unsafe fn compile_shader(
    gl: &glow::Context,
    shader_type: u32,
    src: &str,
) -> Result<glow::Shader, String> {
    let shader = gl.create_shader(shader_type).map_err(|e| e.to_string())?;
    gl.shader_source(shader, src);
    gl.compile_shader(shader);
    if !gl.get_shader_compile_status(shader) {
        let log = gl.get_shader_info_log(shader);
        gl.delete_shader(shader);
        return Err(format!("GLSL compile failed: {log}"));
    }
    Ok(shader)
}
