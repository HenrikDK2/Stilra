#version 450
#extension GL_GOOGLE_include_directive : require
// Samples an SDR texture (or an existing Gamma 2.2 H layer when PASSTHROUGH is set),
// converts straight SDR RGB into unified Gamma 2.2 H (1.0 = peak_comp), applies
// optional blue-noise dithering on opaque writes, and emits premultiplied RGBA.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform BlitHdr {
    vec4 sdrToHdr[3];
    float opacity;
    float signalGain;
    ivec2 cropOrigin;
    ivec2 cropSize;
    vec2 edgeOrigin;
    vec2 edgeSize;
    uint flags;
} p;

const uint DITHER = 1u;
const uint PASSTHROUGH = 2u;

#include "crop.glsl"
#include "blue.glsl"
#include "sdr_to_hdr.glsl"

void main() {
    vec2 at = uv;
    if (p.edgeSize.x > 0.0) {
        at = clamp(gl_FragCoord.xy - p.edgeOrigin, vec2(0.5), p.edgeSize - 0.5) / p.edgeSize;
    }
    bool passthrough = (p.flags & PASSTHROUGH) != 0u;
    vec4 sampleColor;
    if (p.cropSize.x > 0) {
        if (passthrough) {
            vec2 texSize = vec2(textureSize(source, 0));
            sampleColor = texture(source, (vec2(p.cropOrigin) + at * vec2(p.cropSize)) / texSize);
        } else {
            sampleColor = sampleCropped(at);
        }
    } else {
        sampleColor = texture(source, at);
    }
    if (p.signalGain != 1.0) {
        sampleColor.rgb = min(sampleColor.rgb, vec3(sampleColor.a)) * p.signalGain;
    }
    float alpha = clamp(sampleColor.a * p.opacity, 0.0, 1.0);
    if (alpha <= 0.0 || sampleColor.a <= 0.0) {
        pixel = vec4(0.0);
        return;
    }
    vec3 straight = clamp(sampleColor.rgb / sampleColor.a, 0.0, 1.0);
    vec3 h = passthrough ? straight : sdrToHdr(straight, p.sdrToHdr);
    if ((p.flags & DITHER) != 0u && alpha >= 1.0) {
        h = min(floor(h * 1023.0 + threshold(ivec2(gl_FragCoord.xy))), 1023.0) / 1023.0;
    }
    pixel = vec4(h * alpha, alpha);
}
