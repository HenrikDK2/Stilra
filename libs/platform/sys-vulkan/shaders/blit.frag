#version 450
#extension GL_GOOGLE_include_directive : require
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(constant_id=0) const bool simple = false;
layout(push_constant) uniform Blit {
    float opacity;
    float signalGain;
    ivec2 cropOrigin;
    ivec2 cropSize;
    vec2 edgeOrigin;
    vec2 edgeSize;
} p;
#include "crop.glsl"
void main() {
    // A unit opacity multiplier leaves the sampled alpha intact for blending.
    if (simple || (p.edgeSize.x == 0.0 && p.opacity == 1.0 && p.signalGain == 1.0 && p.cropSize.x == 0)) {
        pixel = texture(source, uv);
        return;
    }
    vec4 sampleColor;
    if (p.edgeSize.x > 0.0) {
        // The sampler clamps full textures. For a viewport crop, limit sampling
        // to its own texel centers so adjacent pixels cannot bleed into a strip.
        vec2 at = clamp(gl_FragCoord.xy - p.edgeOrigin, vec2(0.5), p.edgeSize - 0.5) / p.edgeSize;
        if (p.cropSize.x > 0) {
            vec2 size = vec2(p.cropSize);
            vec2 local = clamp(at * size, vec2(0.5), size - 0.5);
            at = (vec2(p.cropOrigin) + local) / vec2(textureSize(source, 0));
        }
        sampleColor = texture(source, at);
    } else {
        sampleColor = p.cropSize.x > 0 ? sampleCropped() : texture(source, uv);
    }
    if (p.signalGain != 1.0) {
        sampleColor.rgb = min(sampleColor.rgb, vec3(sampleColor.a)) * p.signalGain;
    }
    pixel = sampleColor * p.opacity;
}
