use eframe::glow::{self, HasContext};

/// True GPU Hardware Stress Engine using an OpenGL GLSL Fragment Shader (Raymarching Mandelbulb/Torus).
/// Runs 100% on GPU shader cores to drive discrete GPUs (RTX / RX / Arc) toward peak TDP load.
pub struct GpuShaderRenderer {
    program: glow::Program,
    vao: glow::VertexArray,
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

float sdMandelbulb(vec3 p) {
    vec3 z = p;
    float dr = 1.0;
    float r = 0.0;
    int max_iter = u_extreme != 0 ? 10 : 5;
    for (int i = 0; i < 10; i++) {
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
    int steps = u_extreme != 0 ? 110 : 42;
    for (int i = 0; i < 110; i++) {
        if (i >= steps) break;
        vec3 p = ro + rd * t;
        float d = sdMandelbulb(p);
        glow_acc += 0.014 / (0.015 + abs(d));
        if (d < 0.0015 || t > 5.5) break;
        t += d * 0.72;
    }

    vec3 col = 0.5 + 0.5 * cos(u_time * 0.8 + vec3(0.0, 2.1, 4.2) + glow_acc * 0.22);
    col *= clamp(glow_acc * 0.085, 0.0, 1.6);
    // Extra ALU stress pass in extreme mode to saturate shader pipelines
    if (u_extreme != 0) {
        vec3 acc = col;
        for (int k = 0; k < 24; k++) {
            acc = sin(acc * 3.14159 + vec3(float(k) * 0.13 + u_time));
        }
        col = mix(col, abs(acc) * 0.35 + col, 0.12);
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
            Ok(Self { program, vao })
        }
    }

    pub fn paint(&self, gl: &glow::Context, time_secs: f32, extreme: bool) {
        unsafe {
            gl.use_program(Some(self.program));
            if let Some(loc) = gl.get_uniform_location(self.program, "u_time") {
                gl.uniform_1_f32(Some(&loc), time_secs);
            }
            if let Some(loc) = gl.get_uniform_location(self.program, "u_extreme") {
                gl.uniform_1_i32(Some(&loc), if extreme { 1 } else { 0 });
            }
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
        }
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
