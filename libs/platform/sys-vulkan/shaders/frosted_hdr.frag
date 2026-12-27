#version 450
#extension GL_GOOGLE_include_directive : require
// Composites an SDR client surface (converted via sdrToHdr into Gamma 2.2 H) over a
// blurred HDR backdrop (RGBA16F grid cells in Gamma 2.2 H) into the unified 10-bpc
// Gamma 2.2 HDR target.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(set=1,binding=0) uniform sampler2D client;
layout(push_constant) uniform FrostedHdr {
    vec4 sdrToHdr[3];
    ivec2 dst_origin;
    ivec2 src_origin;
    ivec2 src_size;
    int scale;
    float opacity;
    float clientOpacity;
    uint flags;
} p;

const uint DITHER = 1u;

#include "blue.glsl"
#include "sdr_to_hdr.glsl"

vec3 fetchCell(ivec2 pos) {
    ivec2 index = clamp(pos - p.src_origin, ivec2(0), p.src_size - 1);
    return texelFetch(source, index, 0).rgb;
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    vec4 raw = texture(client, uv);
    float frontAlpha = clamp(raw.a * p.clientOpacity, 0.0, 1.0);
    vec3 hFront = raw.a > 0.0 ? sdrToHdr(raw.rgb / raw.a, p.sdrToHdr) : vec3(0.0);
    if (frontAlpha >= 1.0) {
        vec3 color = hFront;
        if ((p.flags & DITHER) != 0u && p.opacity >= 1.0) {
            color = min(floor(color * 1023.0 + threshold(at)), 1023.0) / 1023.0;
        }
        pixel = vec4(color * p.opacity, p.opacity);
        return;
    }

    ivec2 pos = at + p.dst_origin;
    vec2 grid = (vec2(pos) + 0.5) / float(p.scale);
    ivec2 base = ivec2(floor(grid));
    vec2 weight = fract(grid);
    vec3 topLeft = fetchCell(base);
    vec3 topRight = fetchCell(base + ivec2(1, 0));
    vec3 bottomLeft = fetchCell(base + ivec2(0, 1));
    vec3 bottomRight = fetchCell(base + ivec2(1, 1));
    vec3 background = mix(mix(topLeft, topRight, weight.x),
                          mix(bottomLeft, bottomRight, weight.x), weight.y);

    vec3 color = clamp(hFront * frontAlpha + background * (1.0 - frontAlpha), 0.0, 1.0);
    if ((p.flags & DITHER) != 0u && p.opacity >= 1.0) {
        color = min(floor(color * 1023.0 + threshold(at)), 1023.0) / 1023.0;
    }
    pixel = vec4(color * p.opacity, p.opacity);
}
