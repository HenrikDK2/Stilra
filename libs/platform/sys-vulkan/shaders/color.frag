#version 450
#extension GL_GOOGLE_include_directive : require
// stilra-color Transform::pixel up to destination light (color.glsl). Writes
// premultiplied destination-linear light in cd/m², so "over" blending mixes in light.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

#include "color.glsl"
#include "texel.glsl"

void main() {
    vec4 texel = sourceTexel(uv);
    if ((p.src_tf & OPAQUE) != 0u) texel.a = 1.0;
    if (texel.a == 0.0) { pixel = vec4(0.0); return; }
    vec3 signal = sourceSignal(texel.rgb / texel.a);
    pixel = vec4(toLight(signal) * texel.a, texel.a);
}
