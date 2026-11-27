use std::{
    fs,
    io::Cursor,
    path::{Component, Path},
    sync::{Mutex, OnceLock},
};

use base64::Engine;
use bytemuck::{Pod, Zeroable};
use egui::ColorImage;
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::thumbnail::{cache_path, color_image, save_cached};

pub fn is_model_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "gltf" | "obj"))
}

pub fn render_thumbnail(path: &Path, size: u32) -> Option<ColorImage> {
    let path = path.canonicalize().ok()?;
    let parent = path.parent()?;
    let load = |relative: &Path| {
        let file = parent.join(relative).canonicalize().ok()?;
        if file.starts_with(parent) {
            fs::read(file).ok()
        } else {
            None
        }
    };
    render_bytes(&path, &fs::read(&path).ok()?, size, load)
}

/// Resolve glTF buffer paths through the same source as the model, such as the
/// selected Git tree. Studio previews intentionally ignore materials/textures.
pub fn render_bytes(
    path: &Path,
    bytes: &[u8],
    size: u32,
    load: impl Fn(&Path) -> Option<Vec<u8>>,
) -> Option<ColorImage> {
    if size == 0 || size > 1024 {
        return None;
    }
    let vertices = mesh(path, bytes, load)?;
    let cache = cache_path("studio-mesh-v1", size, bytemuck::cast_slice(&vertices));
    if let Some(image) = cache.as_deref().and_then(|path| image::open(path).ok()) {
        return Some(color_image(image));
    }
    static GPU: OnceLock<Option<Mutex<Renderer>>> = OnceLock::new();
    let gpu = GPU
        .get_or_init(|| pollster::block_on(Renderer::new()).map(Mutex::new))
        .as_ref()?;
    let rgba = gpu.lock().ok()?.render(&vertices, size)?;
    let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(size, size, rgba)?);
    save_cached(cache.as_deref(), &image);
    Some(color_image(image))
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}

fn mesh(path: &Path, bytes: &[u8], load: impl Fn(&Path) -> Option<Vec<u8>>) -> Option<Vec<Vertex>> {
    let mut vertices = Vec::new();
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "obj" => {
            let (models, _) = tobj::load_obj_buf(
                &mut Cursor::new(bytes),
                &tobj::LoadOptions {
                    triangulate: true,
                    single_index: true,
                    ..Default::default()
                },
                |_| Ok(Default::default()),
            )
            .ok()?;
            for model in models {
                let mesh = model.mesh;
                for tri in mesh.indices.as_chunks::<3>().0 {
                    let points = [tri[0], tri[1], tri[2]].map(|index| {
                        let idx = index as usize * 3;
                        mesh.positions
                            .get(idx..idx + 3)
                            .map(|p| Vec3::new(p[0], p[1], p[2]))
                    });
                    if let [Some(a), Some(b), Some(c)] = points {
                        triangle(&mut vertices, [a, b, c]);
                    }
                }
            }
        }
        "gltf" => {
            let gltf = gltf::Gltf::from_slice(bytes).ok()?;
            let buffers = gltf
                .buffers()
                .map(|buffer| {
                    let data = match buffer.source() {
                        gltf::buffer::Source::Bin => gltf.blob.clone()?,
                        gltf::buffer::Source::Uri(uri) => {
                            if let Some(data) = uri.strip_prefix("data:") {
                                let (mime, payload) = data.split_once(',')?;
                                if !mime.ends_with(";base64") {
                                    return None;
                                }
                                base64::engine::general_purpose::STANDARD
                                    .decode(payload)
                                    .ok()?
                            } else {
                                let uri = decode_uri(uri)?;
                                let path = Path::new(&uri);
                                if uri.contains([':', '\\', '\0', '?', '#'])
                                    || !path.components().all(|p| {
                                        matches!(p, Component::Normal(_) | Component::CurDir)
                                    })
                                {
                                    return None;
                                }
                                load(path)?
                            }
                        }
                    };
                    (data.len() >= buffer.length()).then_some(data)
                })
                .collect::<Option<Vec<_>>>()?;
            let scene = gltf.default_scene().or_else(|| gltf.scenes().next())?;
            let mut nodes: Vec<_> = scene.nodes().map(|node| (node, Mat4::IDENTITY)).collect();
            let mut visited = 0;
            while let Some((node, parent)) = nodes.pop() {
                visited += 1;
                if visited > 20_000 || nodes.len() > 20_000 || vertices.len() > 3_000_000 {
                    return None;
                }
                let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
                nodes.extend(node.children().map(|child| (child, transform)));
                if let Some(mesh) = node.mesh() {
                    for primitive in mesh.primitives() {
                        let reader =
                            primitive.reader(|buf| buffers.get(buf.index()).map(Vec::as_slice));
                        let Some(positions) = reader.read_positions() else {
                            continue;
                        };
                        let points: Vec<_> = positions
                            .map(|p| transform.transform_point3(Vec3::from_array(p)))
                            .collect();
                        let indices: Vec<_> = reader.read_indices().map_or_else(
                            || (0..points.len() as u32).collect(),
                            |indices| indices.into_u32().collect(),
                        );
                        let mut emit = |ids: [u32; 3]| {
                            if let [Some(a), Some(b), Some(c)] =
                                ids.map(|id| points.get(id as usize).copied())
                            {
                                triangle(&mut vertices, [a, b, c]);
                            }
                        };
                        match primitive.mode() {
                            gltf::mesh::Mode::Triangles => {
                                for tri in indices.as_chunks::<3>().0 {
                                    emit([tri[0], tri[1], tri[2]]);
                                }
                            }
                            gltf::mesh::Mode::TriangleStrip => {
                                for (i, tri) in indices.windows(3).enumerate() {
                                    if i % 2 == 0 {
                                        emit([tri[0], tri[1], tri[2]]);
                                    } else {
                                        emit([tri[1], tri[0], tri[2]]);
                                    }
                                }
                            }
                            gltf::mesh::Mode::TriangleFan => {
                                for tri in indices.get(1..).unwrap_or_default().windows(2) {
                                    emit([indices[0], tri[0], tri[1]]);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        _ => return None,
    }

    if vertices.len() > 3_000_000 {
        return None;
    }
    let first = Vec3::from_array(vertices.first()?.position);
    let (min, max) = vertices.iter().fold((first, first), |(min, max), v| {
        let pos = Vec3::from_array(v.position);
        (min.min(pos), max.max(pos))
    });
    let center = min + (max - min) * 0.5;
    let scale = (max - min).max_element();
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    for vertex in &mut vertices {
        vertex.position = ((Vec3::from_array(vertex.position) - center) / scale).to_array();
    }
    Some(vertices)
}

fn decode_uri(uri: &str) -> Option<String> {
    let mut bytes = uri.bytes();
    let mut output = Vec::with_capacity(uri.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            output.push((high * 16 + low) as u8);
        } else {
            output.push(byte);
        }
    }
    String::from_utf8(output).ok()
}

fn triangle(vertices: &mut Vec<Vertex>, points: [Vec3; 3]) {
    let [a, b, c] = points;
    let normal = (b - a).cross(c - a).normalize_or_zero();
    if normal != Vec3::ZERO && normal.is_finite() && points.iter().all(|p| p.is_finite()) {
        vertices.extend(points.map(|position| Vertex {
            position: position.to_array(),
            normal: normal.to_array(),
        }));
    }
}

struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    camera: wgpu::BindGroup,
}

impl Renderer {
    async fn new() -> Option<Self> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .ok()?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .ok()?;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Studio lights"),
            source: wgpu::ShaderSource::Wgsl(include_str!("studio.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8UnormSrgb.into())],
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let view = Mat4::look_at_rh(Vec3::new(1.6, 1.15, 1.8), Vec3::ZERO, Vec3::Y);
        let camera_mat =
            (Mat4::orthographic_rh(-0.85, 0.85, -0.85, 0.85, 0.01, 10.0) * view).to_cols_array();
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&camera_mat),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let camera = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        Some(Self {
            device,
            queue,
            pipeline,
            camera,
        })
    }

    fn render(&self, vertices: &[Vertex], size: u32) -> Option<Vec<u8>> {
        let vertex_count = u32::try_from(vertices.len()).ok()?;
        let vertices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let extent = wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        };
        let texture = |format, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = texture(
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = texture(
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let mut commands = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.035,
                            g: 0.04,
                            b: 0.048,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.camera, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw(0..vertex_count, 0..1);
        }
        let stride = (size * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let output = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(stride) * u64::from(size),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        commands.copy_texture_to_buffer(
            color.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &output,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(size),
                },
            },
            extent,
        );
        self.queue.submit([commands.finish()]);
        let slice = output.slice(..);
        let (send, receive) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = send.send(result);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        receive.recv().ok()?.ok()?;
        let mapped = slice.get_mapped_range();
        Some(
            mapped
                .chunks_exact(stride as usize)
                .flat_map(|row| &row[..size as usize * 4])
                .copied()
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulates_and_normalizes_obj_geometry() {
        let source = b"v 10 10 0\nv 14 10 0\nv 14 14 0\nv 10 14 0\nf 1 2 3 4\n";
        let vertices = mesh(Path::new("quad.obj"), source, |_| None).unwrap();
        assert_eq!(vertices.len(), 6);
        assert!(vertices
            .iter()
            .all(|v| v.position[0].abs() == 0.5 && v.normal[2] == 1.0));
    }

    #[test]
    fn loads_external_gltf_geometry_through_the_supplied_source() {
        let positions = [0_f32, 0., 0., 1., 0., 0., 0., 1., 0.];
        let source = br#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"buffers":[{"uri":"mesh%20positions.bin","byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}]}"#;
        let vertices = mesh(Path::new("triangle.gltf"), source, |path| {
            assert_eq!(path, Path::new("mesh positions.bin"));
            Some(
                positions
                    .iter()
                    .flat_map(|value| value.to_le_bytes())
                    .collect(),
            )
        })
        .unwrap();
        assert_eq!(vertices.len(), 3);
        let invalid =
            String::from_utf8_lossy(source).replace("mesh%20positions.bin", "%2e%2e/positions.bin");
        assert!(
            mesh(Path::new("triangle.gltf"), invalid.as_bytes(), |_| panic!(
                "outside model directory"
            ))
            .is_none()
        );
    }
}
