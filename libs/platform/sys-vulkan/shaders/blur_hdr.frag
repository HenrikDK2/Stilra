#version 450
#extension GL_GOOGLE_include_directive : require
// Reconstructs blurred RGBA16F grid cells (in Gamma 2.2 H) into the unified
// 10-bpc Gamma 2.2 HDR target. Frost neutral tint scales by sdrWhiteG22 instead
// of 1.0 (peak_comp), and output quantizes to 10-bit (1023.0) with blue-noise dither.
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform BlurHdr {
    ivec2 dst_origin;
    ivec2 src_origin;
    ivec2 src_size;
    int scale;
    int frost;
    float sdrWhiteG22;
    uint flags;
} p;

const uint DITHER = 1u;

// effects/frost.rs xorshift noise: 256 nibbles (value + 8), eight per word.
const uint NOISE[32] = uint[32](
    0xa5371a3au, 0xf30b12cau, 0xb38592a7u, 0x92733354u, 0x467ff063u, 0x3a48418au,
    0x1289959bu, 0xd8cedc13u, 0xce4f2740u, 0x2ca9eb78u, 0x4c654497u, 0xc432025cu,
    0x2949609du, 0x42c618e3u, 0x5930fcc4u, 0xea9de997u, 0x443f6aa0u, 0xabd9d3dbu,
    0xaab9c5aau, 0x06b6a130u, 0xc720f2c9u, 0x4d64e78fu, 0x7c301c06u, 0xd7a64542u,
    0x24825c71u, 0x549c84f0u, 0xfca74590u, 0x7f2fe2a2u, 0x6bef674eu, 0x4d5f53c5u,
    0x6c5cb96au, 0x66903584u);

#include "blue.glsl"

vec3 fetchCell(ivec2 pos) {
    ivec2 index = clamp(pos - p.src_origin, ivec2(0), p.src_size - 1);
    return texelFetch(source, index, 0).rgb;
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    ivec2 pos = at + p.dst_origin;
    vec2 coord = (vec2(pos) + (p.scale > 1 ? 0.5 : 0.0)) / float(p.scale);
    ivec2 base = ivec2(floor(coord));
    vec2 f = fract(coord);
    vec3 a = mix(fetchCell(base), fetchCell(base + ivec2(1, 0)), f.x);
    vec3 b = mix(fetchCell(base + ivec2(0, 1)), fetchCell(base + ivec2(1, 1)), f.x);
    vec3 color = mix(a, b, f.y);
    if (p.frost > 0) {
        int index = (pos.y & 15) * 16 + (pos.x & 15);
        int noise = int((NOISE[index >> 3] >> uint((index & 7) * 4)) & 15u) - 8;
        float neutral = ((192.0 + float(noise)) / 255.0) * p.sdrWhiteG22;
        color = mix(color, vec3(neutral), float(p.frost) / 100.0);
    }
    color = clamp(color, 0.0, 1.0);
    if ((p.flags & DITHER) != 0u) {
        color = min(floor(color * 1023.0 + threshold(at)), 1023.0) / 1023.0;
    }
    pixel = vec4(color, 1.0);
}
