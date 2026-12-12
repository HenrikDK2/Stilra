#version 450
#extension GL_GOOGLE_include_directive : require
// PQ-encodes destination light in cd/m² (from COLOR) into ten-bit codes with a
// static blue-noise dither of ±0.5 LSB: code = floor(signal + threshold), so the
// result stays within one code of rounding and every attachment quantizes
// identically. The 16×16 tile is the CPU table (blue.glsl): the pattern depends
// on the pixel only, never on time.
// ENCODE writes the ten-bit framebuffer only; an 8 bpc variant exists on the CPU (`Depth::Eight`).
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

const float m1 = 2610.0/16384.0, m2 = 2523.0/32.0;
const float c1 = 3424.0/4096.0, c2 = 2413.0/128.0, c3 = 2392.0/128.0;

#include "blue.glsl"

vec3 pqEncode(vec3 nits) {
    vec3 v = pow(clamp(nits / 10000.0, 0.0, 1.0), vec3(m1));
    vec3 d = ((c1 - 1.0) + (c2 - c3) * v) / (1.0 + c3 * v);
    // log(1+d) loses precision near white.
    vec3 logRatio = mix(log(1.0 + d), d * (1.0 - 0.5 * d), lessThan(abs(d), vec3(0.001)));
    return mix(vec3(0.0), exp(m2 * logRatio), greaterThan(nits, vec3(0.0)));
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    vec3 light = texelFetch(source, at, 0).rgb;
    vec3 signal = clamp(pqEncode(light), 0.0, 1.0);
    vec3 code = min(floor(signal * 1023.0 + threshold(at)), 1023.0);
    pixel = vec4(code / 1023.0, 1.0);
}
