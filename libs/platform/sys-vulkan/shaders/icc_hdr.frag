#version 450
#extension GL_GOOGLE_include_directive : require
// Samples the unified 10-bpc Gamma 2.2 HDR scene directly (skipping any PQ round-trip),
// interpolates the 3D ICC calibration cube, scales by peakComp, and encodes dithered PQ.
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(set=1,binding=0) uniform sampler2D cube;

layout(push_constant) uniform EncodeHdr {
    float peakComp;
    uint flags;
} p;

const uint DITHER = 1u;
const float m1 = 2610.0/16384.0, m2 = 2523.0/32.0;
const float c1 = 3424.0/4096.0, c2 = 2413.0/128.0, c3 = 2392.0/128.0;

#include "blue.glsl"
#include "pq_code.glsl"

vec3 node(ivec3 cell, int side) {
    return texelFetch(cube, ivec2(cell.g * side + cell.b, cell.r), 0).rgb;
}

vec3 interpolate(vec3 signal) {
    int side = textureSize(cube, 0).y;
    vec3 pos = clamp(signal, 0.0, 1.0) * (side - 1);
    ivec3 cell = min(ivec3(pos), ivec3(side - 2));
    vec3 f = pos - vec3(cell);
    vec3 a = mix(node(cell, side), node(cell + ivec3(0, 0, 1), side), f.b);
    vec3 b = mix(node(cell + ivec3(0, 1, 0), side), node(cell + ivec3(0, 1, 1), side), f.b);
    vec3 c = mix(node(cell + ivec3(1, 0, 0), side), node(cell + ivec3(1, 0, 1), side), f.b);
    vec3 d = mix(node(cell + ivec3(1, 1, 0), side), node(cell + ivec3(1, 1, 1), side), f.b);
    return mix(mix(a, b, f.g), mix(c, d, f.g), f.r);
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    vec3 inputSignal = clamp(texelFetch(source, at, 0).rgb, 0.0, 1.0);
    vec3 mapped = clamp(interpolate(inputSignal), 0.0, 1.0);
    float peak = clamp(p.peakComp, 1.0, 10000.0);
    vec3 light = pow(mapped, vec3(2.2)) * peak;
    vec3 signal = clamp(pqSignal(light), 0.0, 1.0);
    float d = (p.flags & DITHER) != 0u ? (1.0 - threshold(at)) : 0.5;
    vec3 code = min(floor(signal * 1023.0 + d), 1023.0);
    pixel = vec4(code / 1023.0, 1.0);
}
