#version 450
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(set=1,binding=0) uniform sampler2D cube;

layout(push_constant) uniform Icc {
    vec4 rows[3];
    vec4 src;
    vec4 dst;
    vec3 srcY;
    uint srcTransfer;
    vec3 dstY;
    uint dstTransfer;
    vec4 tone;
} p;

const float m1 = 2610.0/16384.0, m2 = 2523.0/32.0;
const float c1 = 3424.0/4096.0, c2 = 2413.0/128.0, c3 = 2392.0/128.0;

vec3 encodePQ(vec3 nits) {
    vec3 v = pow(clamp(nits / 10000.0, 0.0, 1.0), vec3(m1));
    vec3 d = ((c1 - 1.0) + (c2 - c3) * v) / (1.0 + c3 * v);
    vec3 logRatio = mix(log(1.0 + d), d * (1.0 - 0.5 * d), lessThan(abs(d), vec3(0.001)));
    return exp(m2 * logRatio);
}

vec3 decodePQ(vec3 signal) {
    vec3 t = log(max(signal, 1e-8)) / m2;
    vec3 d = mix(exp(t) - 1.0, t * (1.0 + 0.5 * t), lessThan(abs(t), vec3(0.001)));
    return 10000.0 * pow(max(1.0 - c1 + d, 0.0) / ((c2 - c3) - c3 * d), vec3(1.0 / m1));
}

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

vec3 mapSDR(vec3 signal) {
    vec3 light = p.src.x * pow(signal, vec3(2.2));
    vec3 rgb = vec3(dot(p.rows[0].xyz, light), dot(p.rows[1].xyz, light), dot(p.rows[2].xyz, light));
    float peak = min(p.dst.x, p.dst.y);
    if (any(lessThan(rgb, vec3(0.0))) || any(greaterThan(rgb, vec3(peak)))) {
        float luminance = dot(p.dstY, rgb);
        float neutral = clamp(luminance, 0.0, peak);
        float scale = 1.0;
        for (int i = 0; i < 3; ++i) {
            if (rgb[i] < 0.0) scale = min(scale, neutral / (luminance - rgb[i]));
            else if (rgb[i] > peak) scale = min(scale, (peak - neutral) / (rgb[i] - luminance));
        }
        rgb = clamp(neutral + scale * (rgb - neutral), 0.0, peak);
    }
    return round(pow(clamp(rgb / peak, 0.0, 1.0), vec3(1.0 / 2.2)) * 255.0) / 255.0;
}

void main() {
    vec3 sampleValue = texelFetch(source, ivec2(gl_FragCoord.xy), 0).rgb;
    if (p.dstTransfer == 1) {
        float peak = clamp(p.dst.y, 1.0, 10000.0);
        vec3 pq = round(encodePQ(sampleValue) * 1023.0) / 1023.0;
        vec3 inputSignal = pow(clamp(decodePQ(pq) / peak, 0.0, 1.0), vec3(1.0 / 2.2));
        vec3 mapped = round(clamp(interpolate(inputSignal), 0.0, 1.0) * 16383.0) / 16383.0;
        vec3 outputSignal = encodePQ(pow(mapped, vec3(2.2)) * peak);
        pixel = vec4(round(outputSignal * 1023.0) / 1023.0, 1.0);
    } else {
        pixel = vec4(round(clamp(interpolate(mapSDR(sampleValue)), 0.0, 1.0) * 255.0) / 255.0, 1.0);
    }
}
