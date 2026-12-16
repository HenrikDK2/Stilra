#version 450
#extension GL_GOOGLE_include_directive : require
// PQ-encodes destination light in cd/m² (from COLOR) into dithered ten-bit codes
// (pq_code.glsl). The 16×16 tile is the CPU table (blue.glsl): the pattern depends
// on the pixel only, never on time.
// ENCODE writes the ten-bit framebuffer only; an 8 bpc variant exists on the CPU (`Depth::Eight`).
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

const float m1 = 2610.0/16384.0, m2 = 2523.0/32.0;
const float c1 = 3424.0/4096.0, c2 = 2413.0/128.0, c3 = 2392.0/128.0;

#include "blue.glsl"
#include "pq_code.glsl"

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    pixel = pqCode(texelFetch(source, at, 0).rgb, at);
}
