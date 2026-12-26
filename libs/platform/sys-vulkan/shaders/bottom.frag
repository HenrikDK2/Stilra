#version 450
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform Draw {
    vec4 border;
    vec2 size;
    float radius;
    float width;
    float opacity;
    layout(offset=64) vec4 phase;
    ivec2 cropOrigin;
    ivec2 cropSize;
    vec2 edgeOrigin;
    vec2 edgeSize;
} p;
void main() {
    vec2 placed = uv;
    if (p.edgeSize.x > 0.0) {
        placed = clamp(gl_FragCoord.xy - p.edgeOrigin, vec2(0.5), p.edgeSize - 0.5) / p.edgeSize;
    }
    vec2 at = p.cropSize.x > 0
        ? (vec2(p.cropOrigin) + placed * vec2(p.cropSize)) / vec2(textureSize(source, 0))
        : placed;
    float y = texture(source, at).g;
    vec2 crcb = texture(source, at - vec2(0, p.phase.z)).rb;
    float r = y + 2.0 * (1.0 - p.phase.x) * crcb.x;
    float b = y + 2.0 * (1.0 - p.phase.y) * crcb.y;
    float g = (y - p.phase.x * r - p.phase.y * b) / (1.0 - p.phase.x - p.phase.y);
    vec4 rgb = vec4(clamp(vec3(r, g, b), 0.0, 1.0), 1.0);
    if (p.phase.w == 0.0) {
        pixel = rgb * p.border.x;
        return;
    }
    float radius = clamp(p.radius, 0.0, min(p.size.x, p.size.y) * 0.5);
    vec2 q = abs((uv - 0.5) * p.size) - 0.5 * p.size + radius;
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    float outer = clamp(0.5 - d, 0.0, 1.0);
    float inner = clamp(0.5 - d - p.width, 0.0, 1.0);
    pixel = (rgb * inner + p.border * (outer - inner)) * p.opacity;
}
