//! The live avatar on the GPU (wgpu, through eframe): the parts `avatar::build_with` makes, skinned on the GPU
//! from the bone matrices of each frame, shaded with the same math as `shade` (the avatar library's pixel
//! shaders, see there) and drawn with 4x MSAA into a texture egui shows like any image.

use crate::editor::data::{Data, Pose};
use crate::editor::work::Size;
use crate::{shade, skeleton};
use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;

const SHADER: &str = r#"
struct Frame {
    // Model to clip (the console's fixed camera and the screen's placement, avedit::stage) and model normals
    // to the lighting space.
    mvp: mat4x4<f32>,
    nrm: mat4x4<f32>,
    ldir: array<vec4<f32>, 3>,
    lcol: array<vec4<f32>, 3>,
    ambient: vec4<f32>,
    // The camera eye in the model space (the rim's view vector is eye - position, as the console's vertex
    // shader hands the pixel shader the view-space position).
    eye: vec4<f32>,
    // Expression slices (0x920ac900): mouth, eyebrow side 0, eyebrow side 1, eye side 0; eye side 1.
    face: vec4<f32>,
    face2: vec4<f32>,
    bones: array<mat4x4<f32>, 72>,
};

struct Mat {
    kind: vec4<f32>,
    has: array<vec4<f32>, 2>,
    cc: array<vec4<f32>, 3>,
    tones: array<vec4<f32>, 9>,
    // c5 rimLightColour: rgb and the rim power (each material's own).
    rim: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var<uniform> mat: Mat;
@group(1) @binding(1) var t0: texture_2d_array<f32>;
@group(1) @binding(2) var t1: texture_2d_array<f32>;
@group(1) @binding(3) var t2: texture_2d_array<f32>;
@group(1) @binding(4) var t3: texture_2d_array<f32>;
@group(1) @binding(5) var t4: texture_2d_array<f32>;
@group(1) @binding(6) var t5: texture_2d_array<f32>;
@group(1) @binding(7) var smp: sampler;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv01: vec4<f32>,
    @location(3) uv23: vec4<f32>,
    @location(4) uv45: vec4<f32>,
    @location(5) col: vec4<f32>,
    @location(6) wts: vec4<f32>,
    @location(7) bones: vec4<u32>,
    @location(8) nuv: f32,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) nrm: vec3<f32>,
    @location(1) uv01: vec4<f32>,
    @location(2) uv23: vec4<f32>,
    @location(3) uv45: vec4<f32>,
    @location(4) col: vec4<f32>,
    @location(5) nuv: f32,
    @location(6) view: vec3<f32>,
};

@vertex
fn vs(v: VIn) -> VOut {
    var p = vec3<f32>(0.0);
    var n = vec3<f32>(0.0);
    var tw = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let w = v.wts[k];
        if (w > 0.0) {
            let m = frame.bones[min(v.bones[k], 71u)];
            p += w * (m * vec4<f32>(v.pos, 1.0)).xyz;
            n += w * (m * vec4<f32>(v.nrm, 0.0)).xyz;
            tw += w;
        }
    }
    if (tw > 0.0) {
        p = p / tw;
        n = n / tw;
    } else {
        p = v.pos;
        n = v.nrm;
    }
    var o: VOut;
    o.clip = frame.mvp * vec4<f32>(p, 1.0);
    o.nrm = (frame.nrm * vec4<f32>(n, 0.0)).xyz;
    o.view = (frame.nrm * vec4<f32>(frame.eye.xyz - p, 0.0)).xyz;
    o.uv01 = v.uv01;
    o.uv23 = v.uv23;
    o.uv45 = v.uv45;
    o.col = v.col;
    o.nuv = v.nuv;
    return o;
}

fn uvk(i: VOut, k: u32) -> vec2<f32> {
    switch k {
        case 0u: { return i.uv01.xy; }
        case 1u: { return i.uv01.zw; }
        case 2u: { return i.uv23.xy; }
        case 3u: { return i.uv23.zw; }
        case 4u: { return i.uv45.xy; }
        default: { return i.uv45.zw; }
    }
}

fn has(k: u32) -> bool {
    return mat.has[k / 4u][k % 4u] > 0.5;
}

// A texture tap: nothing when the texture or the vertex's texture coordinates are missing; with `border`,
// nothing outside 0..1 (the face layers).
fn tap(t: texture_2d_array<f32>, i: VOut, k: u32, border: bool) -> vec4<f32> {
    return tapl(t, i, k, border, 0.0);
}

// A tap of one slice (clamped to the texture's own slices).
fn tapl(t: texture_2d_array<f32>, i: VOut, k: u32, border: bool, slice: f32) -> vec4<f32> {
    if (!has(k) || f32(k) >= i.nuv) {
        return vec4<f32>(0.0);
    }
    let uv = uvk(i, k);
    if (border && (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0)) {
        return vec4<f32>(0.0);
    }
    // A slice past the texture's count is slice 0 (0x9214d648..0x9214d654), not the last one.
    let n = i32(textureNumLayers(t));
    let s = i32(slice + 0.5);
    return textureSampleLevel(t, smp, uv, select(0, s, s >= 0 && s < n), 0.0);
}

fn layer(c: vec3<f32>, t: vec4<f32>, tone: vec3<f32>, skin: vec3<f32>) -> vec3<f32> {
    return mix(c, t.r * tone + vec3<f32>(t.g) + t.b * skin, t.a);
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    var c: vec3<f32>;
    var a = 1.0;
    if (mat.kind.x > 0.5) {
        let st = mat.tones[0].rgb;
        let f = tap(t0, i, 0u, true);
        c = mix(st, f.r * mat.tones[7].rgb + f.g * mat.tones[8].rgb + f.b * st, f.a);
        let es = tap(t5, i, 5u, true);
        c = mix(c, es.r * mat.tones[5].rgb, es.a);
        // The expression's slices: the mouth, and this head half's eyebrow and eye (mat.kind.z: side).
        let side1 = mat.kind.z > 0.5;
        let brow = select(frame.face.y, frame.face.z, side1);
        let eye = select(frame.face.w, frame.face2.x, side1);
        c = layer(c, tapl(t4, i, 4u, true, frame.face.x), mat.tones[2].rgb, st);
        c = layer(c, tapl(t3, i, 3u, true, eye), mat.tones[3].rgb, st);
        c = layer(c, tap(t1, i, 1u, true), mat.tones[6].rgb, st);
        c = layer(c, tapl(t2, i, 2u, true, brow), mat.tones[4].rgb, st);
    } else {
        var base = vec4<f32>(1.0);
        if (has(0u)) {
            base = tap(t0, i, 0u, false);
        }
        let ti = tap(t1, i, 1u, false);
        let tint = ti.r * mat.cc[0].rgb + ti.g * mat.cc[1].rgb + ti.b * mat.cc[2].rgb;
        c = mix(base.rgb, tint, ti.a);
        if (mat.kind.y < 0.0) {
            let d = tap(t2, i, 2u, false);
            c = mix(c, d.rgb, d.a);
        }
        // The transparent shaders start from (1 - Transparency) x texture alpha x vertex alpha.
        if (mat.kind.z > 0.5) {
            a = (1.0 - mat.kind.w) * base.a * i.col.a;
        }
    }
    c = c * i.col.rgb;
    let n = normalize(i.nrm);
    // albedo x (ambient + three lights) + rim; shiny parts add their sphere map (uv from the view-space
    // normal) times Reflectivity. The transparent shaders add the lights', rim's and reflection's blue to alpha.
    var l = vec3<f32>(0.0);
    for (var k = 0u; k < 3u; k++) {
        l += clamp(dot(n, frame.ldir[k].xyz), 0.0, 1.0) * frame.lcol[k].rgb;
    }
    // pow(1 - sat(N.V), rimLightColour.w), V towards the eye from this point.
    let rim = pow(1.0 - clamp(dot(n, normalize(i.view)), 0.0, 1.0), max(mat.rim.w, 0.0));
    var o = c * (l + frame.ambient.rgb) + rim * mat.rim.rgb;
    var eb = 0.0;
    if (mat.kind.x < 0.5 && mat.kind.y >= 0.0 && has(3u)) {
        let e = textureSampleLevel(t3, smp, vec2<f32>(0.5 + 0.5 * n.x, 0.5 - 0.5 * n.y), 0, 0.0);
        o += e.rgb * mat.kind.y;
        eb = e.b * mat.kind.y;
    }
    if (mat.kind.x < 0.5 && mat.kind.z > 0.5) {
        a = clamp(a + l.b + mat.rim.z * rim + eb, 0.0, 1.0);
    }
    let g = clamp(o, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(g * a, a);
}
"#;

/// The floor shadow (FUN_920fa380, shaders 0x9200cd90 / 0x9200cee0: shader_simpleshadow_vs / _ps): a quad of the
/// console's world times its matrix, the picture as it is.
const SHADOW_SHADER: &str = r#"
struct S { mvp: mat4x4<f32> };
@group(0) @binding(0) var<uniform> s: S;
@group(1) @binding(0) var tex: texture_2d_array<f32>;
@group(1) @binding(1) var smp: sampler;
struct VO { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@location(0) p: vec2<f32>, @location(1) uv: vec2<f32>) -> VO {
    var o: VO;
    o.pos = s.mvp * vec4<f32>(p.x, 0.0, p.y, 1.0);
    o.uv = uv;
    return o;
}
@fragment fn fs(i: VO) -> @location(0) vec4<f32> {
    let c = textureSample(tex, smp, i.uv, 0);
    return vec4<f32>(c.rgb * c.a, c.a);
}
"#;

const STRIDE: u64 = 112;
const FRAME_BYTES: u64 = 64 * 2 + 16 * 10 + 64 * 72;
const MAT_BYTES: u64 = 16 * 16;
const SAMPLES: u32 = 4;
/// egui-wgpu wants native textures as Rgba8Unorm holding gamma-space, premultiplied colour, which is also the
/// space the shading math works in (texture bytes as they are).
const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

struct Part {
    first: u32,
    count: u32,
    bind: wgpu::BindGroup,
    blend: bool,
}

struct Mesh {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    parts: Vec<Part>,
}

struct Target {
    w: u32,
    h: u32,
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::TextureView,
}

pub struct Gpu {
    rs: egui_wgpu::RenderState,
    opaque: wgpu::RenderPipeline,
    blend: wgpu::RenderPipeline,
    frame_layout: wgpu::BindGroupLayout,
    /// One constants buffer per avatar of a draw.
    frames: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    mat_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    dummy: wgpu::TextureView,
    /// Uploaded textures by their pixels' address, kept across builds (the decode cache shares them), with the
    /// pixels held so an address is not reused for other pixels.
    texs: HashMap<usize, (Arc<Vec<u8>>, wgpu::TextureView)>,
    /// Uploaded avatars by their parts, with the draw that last used each (the oldest goes past 24).
    meshes: Vec<(Arc<Vec<shade::Part>>, Option<Mesh>, u64)>,
    tick: u64,
    /// Render targets by slot: 0 the avatar, 1 its reflection in the mirror.
    targets: [Option<Target>; 2],
    textures: [Option<egui::TextureId>; 2],
    /// One avatar's constants as they go to its buffer, kept between draws (the live avatar draws 60 a second).
    frame_buf: Vec<u8>,
    /// The floor shadow: its pipeline, its quad, its picture and one matrix buffer per avatar of a draw.
    shadow_pipe: wgpu::RenderPipeline,
    shadow_ulayout: wgpu::BindGroupLayout,
    shadow_tlayout: wgpu::BindGroupLayout,
    shadow_quad: wgpu::Buffer,
    shadow_tex: Option<wgpu::BindGroup>,
    shadow_frames: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
}

/// The avatar's own render target.
pub const MAIN: usize = 0;
/// The mirror's reflection (EditorBG's scnMirrorStencil).
pub const MIRROR: usize = 1;

fn push_f32(b: &mut Vec<u8>, v: &[f32]) {
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
}

impl Drop for Gpu {
    /// The render targets' textures are egui's to draw until freed: an editor closed or a live avatar restarted (another account, a saved
    /// avatar) would leave them registered, with their views, until Encore ends.
    fn drop(&mut self) {
        let ids: Vec<egui::TextureId> = self.textures.iter_mut().filter_map(Option::take).collect();
        if ids.is_empty() {
            return;
        }
        let mut r = self.rs.renderer.write();
        for id in &ids {
            r.free_texture(id);
        }
    }
}

impl Gpu {
    pub fn new(rs: &egui_wgpu::RenderState) -> Gpu {
        let device = &rs.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("avatar"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform = |binding: u32, vis: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vis,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("avatar frame"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let mut entries = vec![uniform(0, wgpu::ShaderStages::FRAGMENT)];
        for b in 1..=6 {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: b,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            });
        }
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 7,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
        let mat_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("avatar material"),
            entries: &entries,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("avatar"),
            bind_group_layouts: &[Some(&frame_layout), Some(&mat_layout)],
            immediate_size: 0,
        });
        let attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 24,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 40,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 56,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 72,
                shader_location: 5,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 88,
                shader_location: 6,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint8x4,
                offset: 104,
                shader_location: 7,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 108,
                shader_location: 8,
            },
        ];
        let pipeline = |blend: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if blend { "avatar blended" } else { "avatar opaque" }),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: STRIDE,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(!blend),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOUR,
                        blend: Some(if blend {
                            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
                        } else {
                            wgpu::BlendState::REPLACE
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (opaque, blend) = (pipeline(false), pipeline(true));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("avatar"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let dummy = Self::upload(rs, 1, 1, 1, &[255, 255, 255, 255]);
        // The floor shadow: alpha blended over what is drawn, depth tested, no depth write (FUN_920f7d08).
        let shadow_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow"),
            source: wgpu::ShaderSource::Wgsl(SHADOW_SHADER.into()),
        });
        let shadow_ulayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow matrix"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX)],
        });
        let shadow_tlayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow picture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow"),
            bind_group_layouts: &[Some(&shadow_ulayout), Some(&shadow_tlayout)],
            immediate_size: 0,
        });
        let shadow_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
        ];
        let shadow_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &shadow_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shadow_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOUR,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // FUN_920fa0e8: (x, 0, z) for x, z in {-0.5, 0.5}, uv (x + 0.5, z + 0.5), a strip.
        let mut q = Vec::new();
        for (x, z) in [(-0.5f32, -0.5f32), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
            push_f32(&mut q, &[x, z, x + 0.5, z + 0.5]);
        }
        let shadow_quad = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("shadow quad"),
            contents: &q,
            usage: wgpu::BufferUsages::VERTEX,
        });
        Gpu {
            rs: rs.clone(),
            opaque,
            blend,
            frame_layout,
            frames: Vec::new(),
            mat_layout,
            sampler,
            dummy,
            texs: HashMap::new(),
            meshes: Vec::new(),
            tick: 0,
            targets: [None, None],
            textures: [None, None],
            frame_buf: Vec::with_capacity(FRAME_BYTES as usize),
            shadow_pipe,
            shadow_ulayout,
            shadow_tlayout,
            shadow_quad,
            shadow_tex: None,
            shadow_frames: Vec::new(),
        }
    }

    /// The floor shadow's picture (MEDIA/AvatarShadow.png), straight RGBA.
    pub fn set_shadow(&mut self, w: u32, h: u32, rgba: &[u8]) {
        let view = Self::upload(&self.rs, w, h, 1, rgba);
        let bind = self.rs.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow picture"),
            layout: &self.shadow_tlayout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.shadow_tex = Some(bind);
    }

    pub fn has_shadow(&self) -> bool {
        self.shadow_tex.is_some()
    }

    /// The texture a slot was last drawn into.
    pub fn texture(&self, slot: usize) -> Option<egui::TextureId> {
        self.textures.get(slot).copied().flatten()
    }

    fn upload(rs: &egui_wgpu::RenderState, w: u32, h: u32, layers: u32, rgba: &[u8]) -> wgpu::TextureView {
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: layers.max(1),
        };
        let t = rs.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("avatar texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        rs.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &t,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            size,
        );
        t.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    }

    /// Uploads a newly built avatar (once per build).
    fn set_parts(&mut self, parts: &Arc<Vec<shade::Part>>) {
        if let Some(m) = self.meshes.iter_mut().find(|m| Arc::ptr_eq(&m.0, parts)) {
            m.2 = self.tick;
            return;
        }
        if self.meshes.len() >= 24 {
            if let Some(k) = (0..self.meshes.len())
                .filter(|&k| self.meshes[k].2 < self.tick)
                .min_by_key(|&k| self.meshes[k].2)
            {
                self.meshes.remove(k);
            }
        }
        let device = &self.rs.device;
        let mut vb = Vec::new();
        let mut ib: Vec<u8> = Vec::new();
        let mut out = Vec::new();
        if self.texs.len() > 512 {
            self.texs.clear();
        }
        let mut vcount = 0u32;
        for p in parts.iter() {
            for v in &p.verts {
                push_f32(&mut vb, &v.pos);
                push_f32(&mut vb, &v.nrm);
                let mut uv = [0f32; 12];
                for (k, c) in v.uv.iter().take(6).enumerate() {
                    uv[2 * k] = c[0];
                    uv[2 * k + 1] = c[1];
                }
                push_f32(&mut vb, &uv);
                push_f32(&mut vb, &[v.col[0], v.col[1], v.col[2], v.alpha]);
                push_f32(&mut vb, &v.skin.map(|s| s.1));
                vb.extend_from_slice(&v.skin.map(|s| s.0));
                push_f32(&mut vb, &[v.uv.len().min(6) as f32]);
            }
            let first = (ib.len() / 4) as u32;
            for t in &p.tris {
                for &i in t {
                    ib.extend_from_slice(&(i + vcount).to_le_bytes());
                }
            }
            vcount += p.verts.len() as u32;
            // Material: kind (head, reflectivity or -1 off the shiny shaders, blends, transparency), which textures
            // are bound, colours.
            let mut m = Vec::with_capacity(MAT_BYTES as usize);
            let mut slots: [Option<&shade::Tex>; 6] = [None; 6];
            let blend;
            match &p.mat {
                shade::Mat::Body {
                    colour,
                    intensity,
                    decal,
                    cc,
                    reflect,
                    transparency,
                    env,
                    rim,
                } => {
                    blend = transparency.is_some();
                    push_f32(
                        &mut m,
                        &[0.0, reflect.unwrap_or(-1.0), if blend { 1.0 } else { 0.0 }, transparency.unwrap_or(0.0)],
                    );
                    slots[0] = colour.as_ref();
                    slots[1] = intensity.as_ref();
                    slots[2] = decal.as_ref();
                    slots[3] = env.as_ref();
                    let hs: Vec<f32> = slots.iter().map(|s| if s.is_some() { 1.0 } else { 0.0 }).collect();
                    push_f32(&mut m, &hs);
                    push_f32(&mut m, &[0.0, 0.0]);
                    for c in cc {
                        push_f32(&mut m, &[c[0], c[1], c[2], 0.0]);
                    }
                    push_f32(&mut m, &[0.0; 36]);
                    push_f32(&mut m, rim);
                }
                shade::Mat::Head { tex, tones, side, rim } => {
                    blend = false;
                    push_f32(&mut m, &[1.0, 0.0, f32::from(*side), 0.0]);
                    for (k, t) in tex.iter().enumerate() {
                        slots[k] = t.as_ref();
                    }
                    let hs: Vec<f32> = slots.iter().map(|s| if s.is_some() { 1.0 } else { 0.0 }).collect();
                    push_f32(&mut m, &hs);
                    push_f32(&mut m, &[0.0, 0.0]);
                    push_f32(&mut m, &[0.0; 12]);
                    for c in tones {
                        push_f32(&mut m, &[c[0], c[1], c[2], 0.0]);
                    }
                    push_f32(&mut m, rim);
                }
            }
            let mbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("avatar material"),
                contents: &m,
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let views: Vec<wgpu::TextureView> = slots
                .iter()
                .map(|s| match s {
                    Some(t) => {
                        let rs = &self.rs;
                        let e = self.texs.entry(Arc::as_ptr(&t.rgba) as usize);
                        e.or_insert_with(|| (t.rgba.clone(), Self::upload(rs, t.w as u32, t.h as u32, t.layers as u32, &t.rgba)))
                            .1
                            .clone()
                    }
                    None => self.dummy.clone(),
                })
                .collect();
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: mbuf.as_entire_binding(),
            }];
            for (k, v) in views.iter().enumerate() {
                entries.push(wgpu::BindGroupEntry {
                    binding: k as u32 + 1,
                    resource: wgpu::BindingResource::TextureView(v),
                });
            }
            entries.push(wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&self.sampler),
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("avatar material"),
                layout: &self.mat_layout,
                entries: &entries,
            });
            out.push(Part {
                first,
                count: (p.tris.len() * 3) as u32,
                bind,
                blend,
            });
        }
        if vb.is_empty() {
            self.meshes.push((parts.clone(), None, self.tick));
            return;
        }
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("avatar vertices"),
            contents: &vb,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("avatar indices"),
            contents: &ib,
            usage: wgpu::BufferUsages::INDEX,
        });
        self.meshes.push((parts.clone(), Some(Mesh { vbuf, ibuf, parts: out }), self.tick));
    }

    fn ensure_target(&mut self, slot: usize, w: u32, h: u32) {
        if self.targets[slot].as_ref().map(|t| t.w == w && t.h == h).unwrap_or(false) {
            return;
        }
        let device = &self.rs.device;
        let make = |format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("avatar target"),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let msaa = make(COLOUR, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let depth = make(DEPTH, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let resolve = make(COLOUR, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let mut r = self.rs.renderer.write();
        match self.textures[slot] {
            Some(id) => r.update_egui_texture_from_wgpu_texture(device, &resolve, wgpu::FilterMode::Linear, id),
            None => self.textures[slot] = Some(r.register_native_texture(device, &resolve, wgpu::FilterMode::Linear)),
        }
        drop(r);
        self.targets[slot] = Some(Target { w, h, msaa, depth, resolve });
    }

    /// Several avatars into one target in one pass, sharing its depth, in the order given (each opaque, then
    /// its transparent parts), as the console's draw list draws them.
    pub fn draw_many(&mut self, slot: usize, data: &Data, items: &[Item], w: u32, h: u32) {
        self.tick += 1;
        for it in items {
            self.set_parts(&it.parts);
        }
        self.ensure_target(slot, w.max(1), h.max(1));
        while self.frames.len() < items.len() {
            let device = &self.rs.device;
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("avatar frame"),
                size: FRAME_BYTES,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("avatar frame"),
                layout: &self.frame_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            });
            self.frames.push((buf, bind));
        }
        for (k, it) in items.iter().enumerate() {
            frame_bytes(data, it, &mut self.frame_buf);
            self.rs.queue.write_buffer(&self.frames[k].0, 0, &self.frame_buf);
        }
        while self.shadow_frames.len() < items.len() {
            let device = &self.rs.device;
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shadow matrix"),
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow matrix"),
                layout: &self.shadow_ulayout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            });
            self.shadow_frames.push((buf, bind));
        }
        for (k, it) in items.iter().enumerate() {
            if let Some(m) = &it.shadow {
                let mut u = Vec::with_capacity(64);
                for c in 0..4 {
                    push_f32(&mut u, &[m[0][c], m[1][c], m[2][c], m[3][c]]);
                }
                self.rs.queue.write_buffer(&self.shadow_frames[k].0, 0, &u);
            }
        }
        let Some(target) = &self.targets[slot] else { return };
        let mut enc = self
            .rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("avatar") });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("avatar"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa,
                    depth_slice: None,
                    resolve_target: Some(&target.resolve),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            for (k, it) in items.iter().enumerate() {
                // Each avatar's floor shadow first, then the avatar (FUN_920f7d08).
                if let (Some(_), Some(tex)) = (&it.shadow, &self.shadow_tex) {
                    pass.set_pipeline(&self.shadow_pipe);
                    pass.set_bind_group(0, &self.shadow_frames[k].1, &[]);
                    pass.set_bind_group(1, tex, &[]);
                    pass.set_vertex_buffer(0, self.shadow_quad.slice(..));
                    pass.draw(0..4, 0..1);
                }
                let Some(Some(mesh)) = self.meshes.iter().find(|m| Arc::ptr_eq(&m.0, &it.parts)).map(|m| m.1.as_ref()) else {
                    continue;
                };
                pass.set_bind_group(0, &self.frames[k].1, &[]);
                pass.set_vertex_buffer(0, mesh.vbuf.slice(..));
                pass.set_index_buffer(mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                for blended in [false, true] {
                    pass.set_pipeline(if blended { &self.blend } else { &self.opaque });
                    for p in mesh.parts.iter().filter(|p| p.blend == blended) {
                        pass.set_bind_group(1, &p.bind, &[]);
                        pass.draw_indexed(p.first..p.first + p.count, 0, 0..1);
                    }
                }
            }
        }
        self.rs.queue.submit([enc.finish()]);
    }
}

/// One avatar of a draw: its parts, pose, body size, matrices, eye, face and lights.
pub struct Item<'a> {
    pub parts: Arc<Vec<shade::Part>>,
    pub pose: &'a Pose,
    pub size: &'a Size,
    pub mvp: [[f32; 4]; 4],
    pub nrm: [[f32; 4]; 4],
    pub eye: [f32; 3],
    pub face: [u8; 5],
    pub rig: shade::Rig,
    /// The floor shadow quad's model-to-clip matrix (column vectors), if it has one.
    pub shadow: Option<[[f32; 4]; 4]>,
}

/// The per-avatar constants: matrices (by column, as WGSL stores them), lights, eye, face slices and the bones.
fn frame_bytes(data: &Data, it: &Item, u: &mut Vec<u8>) {
    let n = data.bones.len();
    let mut rot = vec![[0.0, 0.0, 0.0, 1.0]; n];
    let mut dt = vec![[0.0; 3]; n];
    for (i, &(t, r)) in it.pose.iter().enumerate().take(n) {
        dt[i] = t;
        rot[i] = r;
    }
    let posed = skeleton::pose_scaled(&data.bones, &rot, &dt, &it.size.scale, it.size.root);
    u.clear();
    for m in [&it.mvp, &it.nrm] {
        for c in 0..4 {
            push_f32(u, &[m[0][c], m[1][c], m[2][c], m[3][c]]);
        }
    }
    let rig = &it.rig;
    for d in rig.dirs {
        push_f32(u, &[d[0], d[1], d[2], 0.0]);
    }
    for d in rig.cols {
        push_f32(u, &[d[0], d[1], d[2], 0.0]);
    }
    push_f32(u, &[rig.ambient[0], rig.ambient[1], rig.ambient[2], 0.0]);
    push_f32(u, &[it.eye[0], it.eye[1], it.eye[2], 1.0]);
    let face = it.face;
    push_f32(u, &[face[0] as f32, face[1] as f32, face[2] as f32, face[3] as f32]);
    push_f32(u, &[face[4] as f32, 0.0, 0.0, 0.0]);
    // Per bone the affine v -> M (v - P) + T, column by column.
    for b in 0..72 {
        match (posed.get(b), data.bind.get(b)) {
            (Some((m, t)), Some(p)) => {
                let mp = [0, 1, 2].map(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2]);
                push_f32(
                    u,
                    &[
                        m[0][0], m[1][0], m[2][0], 0.0, m[0][1], m[1][1], m[2][1], 0.0, m[0][2], m[1][2], m[2][2], 0.0,
                    ],
                );
                push_f32(u, &[t[0] - mp[0], t[1] - mp[1], t[2] - mp[2], 1.0]);
            }
            _ => push_f32(u, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]),
        }
    }
}
