#version 450
#extension GL_GOOGLE_include_directive : require
layout(location=0) out vec4 pixel;
#include "blur.glsl"

// effects/frost.rs xorshift noise: 256 nibbles (value + 8), eight per word.
const uint NOISE[32] = uint[32](
    0xa5371a3au, 0xf30b12cau, 0xb38592a7u, 0x92733354u, 0x467ff063u, 0x3a48418au,
    0x1289959bu, 0xd8cedc13u, 0xce4f2740u, 0x2ca9eb78u, 0x4c654497u, 0xc432025cu,
    0x2949609du, 0x42c618e3u, 0x5930fcc4u, 0xea9de997u, 0x443f6aa0u, 0xabd9d3dbu,
    0xaab9c5aau, 0x06b6a130u, 0xc720f2c9u, 0x4d64e78fu, 0x7c301c06u, 0xd7a64542u,
    0x24825c71u, 0x549c84f0u, 0xfca74590u, 0x7f2fe2a2u, 0x6bef674eu, 0x4d5f53c5u,
    0x6c5cb96au, 0x66903584u);

vec3 cell(ivec2 pos) {
    ivec2 anchor = pos * p.scale;
    if (p.scale == 1) return fetch(anchor);
    // A one-pixel stroke must contribute equally at every phase of the
    // four-pixel grid. The existing halo already covers this footprint.
    if (p.pass == 4) {
        vec3 sum = vec3(0.0);
        for (int y = -2; y < 2; ++y)
            for (int x = -2; x < 2; ++x) {
                // Clamp to the same clipped layer even when reading the wallpaper directly.
                ivec2 pos = anchor + ivec2(x, y) - p.src_origin;
                ivec2 index = clamp(pos, ivec2(0), p.src_size - 1);
                sum += texelFetch(source, p.src_offset + index, 0).rgb;
            }
        return sum / 16.0;
    }
    int hi = p.scale / 4;
    int lo = -hi - 1;
    ivec2 first = clamp(anchor + lo - p.src_origin, ivec2(0), p.src_size - 1);
    ivec2 last = clamp(anchor + hi - p.src_origin, ivec2(0), p.src_size - 1);
    return 0.25 * (texelFetch(source, first, 0).rgb
                 + texelFetch(source, ivec2(last.x, first.y), 0).rgb
                 + texelFetch(source, ivec2(first.x, last.y), 0).rgb
                 + texelFetch(source, last, 0).rgb);
}

vec3 expandRow(ivec2 pos, float fx) {
    return floor(mix(fetch(pos), fetch(pos + ivec2(1, 0)), fx) * 255.0 + 0.5);
}

// Integer frost of effects/frost.rs on 0..255 channels; the phase follows output pixels.
vec3 frost(vec3 color, ivec2 pos) {
    if (p.frost == 0) return color;
    int index = (pos.y & 15) * 16 + (pos.x & 15);
    int noise = int((NOISE[index >> 3] >> uint((index & 7) * 4)) & 15u) - 8;
    int bias = (192 + noise) * p.frost + 50;
    ivec3 channels = (ivec3(color) * (100 - p.frost) + bias) / 100;
    return vec3(channels);
}

vec3 tap(ivec2 index, bool clampTaps) {
    if (clampTaps) index = clamp(index, ivec2(0), p.src_size - 1);
    return texelFetch(source, index, 0).rgb;
}

vec3 gaussian(ivec2 center, ivec2 axis, bool clampTaps) {
    vec3 sum = tap(center, clampTaps);
    // Gaussian weights by recurrence: w(k) = ratio^(k*k), so each step
    // multiplies the weight by the ratio and the ratio by ratio^2.
    float weight = 1.0;
    float ratio = p.ratio;
    float growth = p.ratio * p.ratio;
    for (int k = 1; k <= p.reach; ++k) {
        weight *= ratio;
        ratio *= growth;
        ivec2 offset = k * axis;
        sum += weight * (tap(center - offset, clampTaps) + tap(center + offset, clampTaps));
    }
    return sum * p.norm;
}

void main() {
    ivec2 pos = ivec2(gl_FragCoord.xy) + p.dst_origin;
    if (p.pass == 2) {
        vec2 coord = (vec2(pos) + (p.scale > 1 ? 0.5 : 0.0)) / float(p.scale);
        ivec2 base = ivec2(floor(coord));
        vec2 f = fract(coord);
        vec3 a = expandRow(base, f.x);
        vec3 b = expandRow(base + ivec2(0, 1), f.x);
        vec3 color = floor(mix(a, b, floor(f.y * 256.0) / 256.0) + 0.5);
        pixel = vec4(frost(color, pos) / 255.0, 1.0);
        return;
    }
    if (p.pass == 3 || p.pass == 4) {
        pixel = vec4(cell(pos), 1.0);
        return;
    }
    ivec2 center = pos - p.src_origin;
    // The horizontal scratch image includes the vertical halo. At scale
    // greater than one the downsampled image includes the horizontal halo
    // too. At scale one the horizontal pass reads the clipped layer itself.
    vec3 color;
    if (p.pass == 1) {
        color = gaussian(center, ivec2(0, 1), false);
    } else if (p.scale > 1) {
        color = gaussian(center, ivec2(1, 0), false);
    } else {
        color = gaussian(center, ivec2(1, 0), true);
    }
    pixel = vec4(color, 1.0);
}
