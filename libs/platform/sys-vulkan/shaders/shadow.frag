#version 450
#extension GL_GOOGLE_include_directive : require
// SDR shadow of an HDR surface image, as stilra-color Rows::argb8888 writes it:
// destination light (color.glsl) encoded by the SDR destination's linear, gamma 2.2
// or sRGB curve, then premultiplied by the source coverage widened to eight bits.
// Writes BGRA8 codes; the CLEAR flag of src_tf writes transparent black instead.
// A PQ destination writes A2R10G10B10 codes instead, as Rows::argb2101010 reads
// them: absolute light PQ-encoded, premultiplied by coverage widened to two bits.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

#include "color.glsl"
#include "texel.glsl"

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
    vec4 texel = sourceTexel(uv);
    if ((p.src_tf & CLEAR) != 0u) { pixel = vec4(0.0); return; }
    if ((p.src_tf & OPAQUE) != 0u) texel.a = 1.0;
    bool pq = p.dst_tf == PQ;
    float coverage = round(texel.a * (pq ? 3.0 : 255.0));
    if (coverage == 0.0) { pixel = vec4(0.0); return; }
    vec3 light = toLight(sourceSignal(texel.rgb / texel.a));
    if (pq) {
        vec3 code = vec3(pqEncode(light.r), pqEncode(light.g), pqEncode(light.b)) * 1023.0;
        pixel = vec4(round(code * coverage / 3.0) / 1023.0, coverage / 3.0);
        return;
    }
    vec3 signal = vec3(encode(light.r), encode(light.g), encode(light.b));
    pixel = vec4(round(signal * coverage), coverage) / 255.0;
}
