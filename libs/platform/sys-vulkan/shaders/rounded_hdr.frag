#version 450
#extension GL_GOOGLE_include_directive : require
// Rounded rectangle blit into the unified 10-bpc Gamma 2.2 HDR scene (1.0 = peak_comp).
// Converts the SDR texture via sdrToHdr; border is passed premultiplied in Gamma 2.2 H.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform RoundedHdr {
    vec4 sdrToHdr[3];
    vec4 border;
    vec2 size;
    float radius;
    float width;
    float opacity;
    float signalGain;
    ivec2 cropOrigin;
    ivec2 cropSize;
    uint flags;
} p;

const uint DITHER = 1u;

#include "crop.glsl"
#include "blue.glsl"
#include "sdr_to_hdr.glsl"

void main() {
    vec4 sampleColor = p.cropSize.x > 0 ? sampleCropped(uv) : texture(source, uv);
    if (p.signalGain != 1.0) {
        sampleColor.rgb = min(sampleColor.rgb, vec3(sampleColor.a)) * p.signalGain;
    }
    vec4 converted = vec4(0.0);
    if (sampleColor.a > 0.0) {
        vec3 h = sdrToHdr(sampleColor.rgb / sampleColor.a, p.sdrToHdr);
        converted = vec4(h * sampleColor.a, sampleColor.a);
    }
    if (p.radius == 0.0 && p.width == 0.0) {
        vec4 outColor = converted * p.opacity;
        if ((p.flags & DITHER) != 0u && outColor.a >= 1.0) {
            outColor.rgb = min(floor(clamp(outColor.rgb, 0.0, 1.0) * 1023.0 + threshold(ivec2(gl_FragCoord.xy))), 1023.0) / 1023.0;
        }
        pixel = outColor;
        return;
    }
    float r = clamp(p.radius, 0.0, min(p.size.x, p.size.y) * 0.5);
    vec2 q = abs((uv - 0.5) * p.size) - 0.5 * p.size + r;
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
    float outer = clamp(0.5 - d, 0.0, 1.0);
    float inner = clamp(0.5 - d - p.width, 0.0, 1.0);
    vec4 outColor = (converted * inner + p.border * (outer - inner)) * p.opacity;
    if ((p.flags & DITHER) != 0u && outColor.a >= 1.0) {
        outColor.rgb = min(floor(clamp(outColor.rgb, 0.0, 1.0) * 1023.0 + threshold(ivec2(gl_FragCoord.xy))), 1023.0) / 1023.0;
    }
    pixel = outColor;
}
