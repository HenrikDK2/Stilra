#version 450
#extension GL_GOOGLE_include_directive : require
// SDR shadow of an HDR surface image, as stilra-color Rows::argb8888 writes it:
// destination light (color.glsl) encoded by the SDR destination's linear, gamma 2.2
// or sRGB curve, then premultiplied by the source coverage widened to eight bits.
// Writes BGRA8 codes; the CLEAR flag of src_tf writes transparent black instead.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

#include "color.glsl"

// Bit of src_tf: write transparent black (a linear-light overlay's SDR backdrop).
const uint CLEAR = 512;

float encode(float light) {
    float relative = max(light, 0.0) / p.dst.x;
    float signal;
    if (p.dst_tf == LINEAR) signal = relative;
    else if (p.dst_tf == GAMMA22) signal = pow(relative, 1.0 / 2.2);
    else signal = relative <= 0.0031308
        ? 12.92 * relative
        : 1.055 * pow(relative, 1.0 / 2.4) - 0.055;
    return clamp(signal, 0.0, 1.0);
}

void main() {
    vec4 texel = texture(source, uv);
    if ((p.src_tf & CLEAR) != 0u) { pixel = vec4(0.0); return; }
    if ((p.src_tf & OPAQUE) != 0u) texel.a = 1.0;
    float coverage = round(texel.a * 255.0);
    if (coverage == 0.0) { pixel = vec4(0.0); return; }
    vec3 light = toLight(clamp(texel.rgb / texel.a, 0.0, 1.0));
    vec3 signal = vec3(encode(light.r), encode(light.g), encode(light.b));
    pixel = vec4(round(signal * coverage), coverage) / 255.0;
}
