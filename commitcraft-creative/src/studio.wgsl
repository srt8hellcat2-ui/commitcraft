@group(0) @binding(0) var<uniform> view: mat4x4<f32>;

struct Surface {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
}

@vertex
fn vertex(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> Surface {
    return Surface(view * vec4<f32>(position, 1.0), normal);
}

@fragment
fn fragment(surface: Surface, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let n = normalize(select(-surface.normal, surface.normal, front));
    let key = max(dot(n, normalize(vec3<f32>(-0.55, 0.85, 0.7))), 0.0);
    let fill = max(dot(n, normalize(vec3<f32>(0.95, 0.25, 0.45))), 0.0);
    let rim = max(dot(n, normalize(vec3<f32>(0.2, 0.5, -0.9))), 0.0);
    let light = 0.19 + 0.57 * key + 0.25 * fill + 0.31 * rim;
    return vec4<f32>(vec3<f32>(0.60, 0.62, 0.65) * light, 1.0);
}
