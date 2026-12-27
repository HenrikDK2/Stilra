#version 450
#extension GL_GOOGLE_include_directive : require
// Converts any color-managed or HDR surface (PQ, HLG, scRGB, P3, sRGB) directly into
// the unified 10-bpc Gamma 2.2 HDR compositing space (1.0 = peak_comp in p.dst.y),
// premultiplied by alpha * p.dst.z. Reuses shaders::Color push constants verbatim.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

#include "color.glsl"
#include "texel.glsl"
#include "blue.glsl"

// Bit 10 of src_tf: apply 10-bit blue-noise dither on opaque writes.
const uint DITHER = 1024u;

void main() {
    vec4 texel = sourceTexel(uv);
    if ((p.src_tf & OPAQUE) != 0u) texel.a = 1.0;
    float opacity = clamp(p.dst.z, 0.0, 1.0);
    float alpha = clamp(texel.a * opacity, 0.0, 1.0);
    if (alpha <= 0.0 || texel.a <= 0.0) {
        pixel = vec4(0.0);
        return;
    }
    vec3 signal = sourceSignal(texel.rgb / texel.a);
    vec3 light = toLight(signal);
    float peak = max(p.dst.y, 1e-6);
    vec3 h = pow(clamp(light / peak, 0.0, 1.0), vec3(1.0 / 2.2));
    if ((p.src_tf & DITHER) != 0u && alpha >= 1.0) {
        h = min(floor(h * 1023.0 + threshold(ivec2(gl_FragCoord.xy))), 1023.0) / 1023.0;
    }
    pixel = vec4(h * alpha, alpha);
}
