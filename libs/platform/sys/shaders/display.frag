#version 450
#extension GL_GOOGLE_include_directive : require
// Display-only PQ codes drawn after captures copied the frame, as the CPU path
// writes them (wm backend/sprite.rs, session/idle/veil.rs): the veil and the
// software pointer blend on eight-bit SDR codes before the PQ conversion, and
// the conversion rounds (no dither). rows[0].w is the veil alpha (0-255),
// rows[1].w the mode:
//   VEIL:   frame codes darkened by the veil.
//   SDR:    the premultiplied sprite over the veiled frame codes, in signal space;
//           clear sprite texels keep the codes unless a veil shows.
//   CODES:  the sprite over HDR content: its own PQ codes over the codes ENCODE
//           wrote from the light, blended code by code.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D frame;
layout(set=1,binding=0) uniform sampler2D light;
layout(set=2,binding=0) uniform sampler2D sprite;

#include "color.glsl"
#include "blue.glsl"

const uint VEIL = 0u, SDR = 1u, CODES = 2u;

uvec3 bytes(vec3 unorm) {
    return uvec3(round(clamp(unorm, 0.0, 1.0) * 255.0));
}

vec3 rounded(vec3 signal) {
    vec3 nits = toLight(signal / 255.0);
    vec3 pq = clamp(vec3(pqEncode(nits.r), pqEncode(nits.g), pqEncode(nits.b)), 0.0, 1.0);
    return round(pq * 1023.0);
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    uint veil = uint(round(p.rows[0].w));
    uint mode = uint(round(p.rows[1].w));
    uvec4 over = mode == VEIL ? uvec4(0u) : uvec4(round(texture(sprite, uv) * 255.0));

    if (mode == CODES) {
        if (over.a == 0u) discard;
        // Straight sprite color, rounded like the CPU unpremultiply.
        uvec3 straight = min((over.rgb * 255u + over.a / 2u) / over.a, uvec3(255u));
        uvec3 top = uvec3(rounded(vec3(straight)));
        vec3 nits = texelFetch(light, at, 0).rgb;
        vec3 pq = clamp(vec3(pqEncode(nits.r), pqEncode(nits.g), pqEncode(nits.b)), 0.0, 1.0);
        uvec3 under = uvec3(min(floor(pq * 1023.0 + threshold(at)), 1023.0));
        uvec3 code = over.a == 255u ? top : (under * (255u - over.a) + top * over.a + 127u) / 255u;
        pixel = vec4(vec3(code) / 1023.0, 1.0);
        return;
    }

    if (over.a == 0u && veil == 0u) discard;
    uvec3 under = (bytes(texelFetch(frame, at, 0).rgb) * (255u - veil) + 127u) / 255u;
    uvec3 blended = over.a == 255u
        ? over.rgb
        : min(over.rgb + (under * (255u - over.a) + 127u) / 255u, uvec3(255u));
    pixel = vec4(rounded(vec3(blended)) / 1023.0, 1.0);
}
