#version 450
#extension GL_GOOGLE_include_directive : require
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform Rounded {
    vec4 border;
    vec2 size;
    float radius;
    float width;
    float opacity;
    float signalGain;
    ivec2 cropOrigin;
    ivec2 cropSize;
} p;
#include "crop.glsl"
void main() {
    vec4 sampleColor = p.cropSize.x > 0 ? sampleCropped(uv) : texture(source, uv);
    if (p.signalGain != 1.0) {
        sampleColor.rgb = min(sampleColor.rgb, vec3(sampleColor.a)) * p.signalGain;
    }
    // Borderless squares have full coverage, including pixel centers at their edges.
    // Avoid SDF roundoff changing their quantized opacity.
    if (p.radius == 0.0 && p.width == 0.0) {
        pixel = sampleColor * p.opacity;
        return;
    }
    float r = clamp(p.radius, 0.0, min(p.size.x, p.size.y) * 0.5);
    vec2 q = abs((uv - 0.5) * p.size) - 0.5 * p.size + r;
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
    float outer = clamp(0.5 - d, 0.0, 1.0);
    float inner = clamp(0.5 - d - p.width, 0.0, 1.0);
    pixel = (sampleColor * inner + p.border * (outer - inner)) * p.opacity;
}
