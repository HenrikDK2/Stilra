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
} p;
#include "crop.glsl"
void main() {
    // A unit opacity multiplier leaves the sampled alpha intact for blending.
    if (simple || (p.opacity == 1.0 && p.signalGain == 1.0 && p.cropSize.x == 0)) {
        pixel = texture(source, uv);
        return;
    }
    vec4 sampleColor = p.cropSize.x > 0 ? sampleCropped() : texture(source, uv);
    if (p.signalGain != 1.0) {
        sampleColor.rgb = min(sampleColor.rgb, vec3(sampleColor.a)) * p.signalGain;
    }
    pixel = sampleColor * p.opacity;
}
