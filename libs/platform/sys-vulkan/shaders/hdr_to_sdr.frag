#version 450
#extension GL_GOOGLE_include_directive : require
// Converts the unified 10-bpc Gamma 2.2 HDR scene (1.0 = peak_comp, BT.2020 or
// display primaries) into 8-bit SDR BGRA for on-demand screen capture:
// Gamma 2.2 decode to linear nits -> primaries matrix -> BT.2390 highlight roll-off
// targeting reference_white = max = W_out -> chroma compression -> Gamma 2.2 / sRGB encode.
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

#include "color.glsl"

float encodeSdr(float light, float white) {
    float relative = clamp(light / white, 0.0, 1.0);
    if (p.dst_tf == LINEAR) return relative;
    if (p.dst_tf == SRGB) {
        return relative <= 0.0031308
            ? 12.92 * relative
            : 1.055 * pow(relative, 1.0 / 2.4) - 0.055;
    }
    return pow(relative, 1.0 / 2.2);
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy) - ivec2(p.rows[2].w, p.dst.w);
    vec3 signal = clamp(texelFetch(source, at, 0).rgb, 0.0, 1.0);
    vec3 light = toLight(signal);
    float white = max(min(p.dst.x, p.dst.y), 1e-6);
    vec3 encoded = vec3(
        encodeSdr(light.r, white),
        encodeSdr(light.g, white),
        encodeSdr(light.b, white)
    );
    pixel = vec4(round(clamp(encoded, 0.0, 1.0) * 255.0) / 255.0, 1.0);
}
