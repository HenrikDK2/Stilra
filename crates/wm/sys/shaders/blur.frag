#version 450
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform Blur {
    ivec2 dst_origin;
    ivec2 src_origin;
    int scale;
    float sigma;
    int reach;
    int pass;
} p;

vec3 fetch(ivec2 pos) {
    ivec2 index = clamp(pos - p.src_origin, ivec2(0), textureSize(source, 0) - 1);
    return texelFetch(source, index, 0).rgb;
}

vec3 cell(ivec2 pos) {
    ivec2 anchor = pos * p.scale;
    if (p.scale == 1) return fetch(anchor);
    int hi = p.scale / 4;
    int lo = -hi - 1;
    return 0.25 * (fetch(anchor + ivec2(lo)) + fetch(anchor + ivec2(hi, lo))
                 + fetch(anchor + ivec2(lo, hi)) + fetch(anchor + ivec2(hi)));
}

vec3 expandRow(ivec2 pos, float fx) {
    return floor(mix(fetch(pos), fetch(pos + ivec2(1, 0)), fx) * 255.0 + 0.5);
}

void main() {
    ivec2 pos = ivec2(gl_FragCoord.xy) + p.dst_origin;
    if (p.pass == 2) {
        vec2 coord = (vec2(pos) + (p.scale > 1 ? 0.5 : 0.0)) / float(p.scale);
        ivec2 base = ivec2(floor(coord));
        vec2 f = fract(coord);
        vec3 a = expandRow(base, f.x);
        vec3 b = expandRow(base + ivec2(0, 1), f.x);
        pixel = vec4(floor(mix(a, b, floor(f.y * 256.0) / 256.0) + 0.5) / 255.0, 1.0);
        return;
    }
    vec3 sum = vec3(0.0);
    float weights = 0.0;
    for (int k = -p.reach; k <= p.reach; ++k) {
        float t = p.reach == 0 ? 0.0 : float(k) / p.sigma;
        float w = exp(-0.5 * t * t);
        vec3 tap = p.pass == 0 ? cell(pos + ivec2(k, 0)) : fetch(pos + ivec2(0, k));
        sum += w * tap;
        weights += w;
    }
    pixel = vec4(sum / weights, 1.0);
}
