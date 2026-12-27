#version 450
#extension GL_GOOGLE_include_directive : require
// PQ-encodes the unified 10-bpc Gamma 2.2 HDR scene (1.0 = peakComp) into ten-bit PQ
// codes. Uses 1.0 - threshold(at) to pair inversely with scene-write blue-noise dithering.
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

layout(push_constant) uniform EncodeHdr {
    float peakComp;
    uint flags;
} p;

const uint DITHER = 1u;
const float m1 = 2610.0/16384.0, m2 = 2523.0/32.0;
const float c1 = 3424.0/4096.0, c2 = 2413.0/128.0, c3 = 2392.0/128.0;

#include "blue.glsl"
#include "pq_code.glsl"

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    vec3 c = max(texelFetch(source, at, 0).rgb, vec3(0.0));
    vec3 light = p.peakComp * pow(c, vec3(2.2));
    vec3 signal = clamp(pqSignal(light), 0.0, 1.0);
    float d = (p.flags & DITHER) != 0u ? (1.0 - threshold(at)) : 0.5;
    vec3 code = min(floor(signal * 1023.0 + d), 1023.0);
    pixel = vec4(code / 1023.0, 1.0);
}
