#version 450
#extension GL_GOOGLE_include_directive : require
// COLOR then ENCODE in one pass, for opaque sources only: converts the source to
// destination light, quantizes it as COLOR's RGBA16F light image stores it, and
// writes the dithered ten-bit PQ codes ENCODE would (pq_code.glsl).
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

#include "color.glsl"
#include "texel.glsl"
#include "blue.glsl"
#include "pq_code.glsl"

// A half-float attachment store rounding toward zero (lavapipe, AMD color export):
// ten mantissa bits, and multiples of 2^-24 below the smallest normal half.
vec3 storedHalf(vec3 v) {
    vec3 normal = uintBitsToFloat(floatBitsToUint(v) & 0xffffe000u);
    vec3 small = trunc(v * 16777216.0) / 16777216.0;
    return mix(normal, small, lessThan(abs(v), vec3(6.103515625e-5)));
}

void main() {
    vec3 signal = sourceSignal(sourceTexel(uv).rgb);
    pixel = pqCode(storedHalf(toLight(signal)), ivec2(gl_FragCoord.xy));
}
