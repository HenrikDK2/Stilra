// stilra-color Transform::pixel up to destination light, shared by COLOR,
// DISPLAY and SHADOW: decode, HLG OOTF, matrix, BT.2390 roll-off and chroma compression.
// The includer declares nothing named here.
layout(push_constant) uniform Color {
    vec4 rows[3];
    vec4 src;
    vec4 dst;
    vec3 src_y;
    uint src_tf;
    vec3 dst_y;
    uint dst_tf;
    vec4 tone;
} p;

const uint SRGB = 0, PQ = 1, HLG = 2, GAMMA22 = 3, LINEAR = 4;
// Bit of src_tf: the source is opaque, its alpha channel undefined.
const uint OPAQUE = 256;

// Source transfer code without flags.
#define SRC_TF (p.src_tf & 255u)

const float m1 = 2610.0/16384.0, m2 = 2523.0/32.0;
const float c1 = 3424.0/4096.0, c2 = 2413.0/128.0, c3 = 2392.0/128.0;
const float A = 0.17883277, B = 0.28466892, C = 0.5599107;

float pqEncode(float nits) {
    if (nits <= 0.0) return 0.0;
    float v = pow(min(nits / 10000.0, 1.0), m1);
    float d = ((c1 - 1.0) + (c2 - c3) * v) / (1.0 + c3 * v);
    // log(1+d) loses precision near white.
    float logRatio = abs(d) < 0.001 ? d * (1.0 - 0.5 * d) : log(1.0 + d);
    return exp(m2 * logRatio);
}

float pqDecode(float v) {
    if (v <= 0.0) return 0.0;
    float t = log(min(v, 1.0)) / m2;
    float d = abs(t) < 0.001 ? t * (1.0 + 0.5 * t) : exp(t) - 1.0;
    return 10000.0 * pow(max(1.0 - c1 + d, 0.0) / ((c2 - c3) - c3 * d), 1.0 / m1);
}

float decode(float v) {
    if (SRC_TF == PQ) return pqDecode(v);
    if (SRC_TF == HLG) {
        float e = mix(p.src.w, 1.0, v);
        return e <= 0.5 ? e * e / 3.0 : (exp((e - C) / A) + B) / 12.0;
    }
    if (SRC_TF == LINEAR) return v * p.src.x;
    if (SRC_TF == GAMMA22) return pow(v, 2.2) * p.src.x;
    return p.src.x * (v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4));
}

float mapNits(float y) {
    float x = clamp((pqEncode(y) - p.tone.x) / p.tone.y, 0.0, 1.0);
    float k = 1.5 * p.tone.z - 0.5;
    float roll = x;
    if (x >= k) {
        float t = (x - k) / (1.0 - k);
        float u = 1.0 - t;
        roll = u*u*((1.0 + 2.0*t)*k + t*(1.0-k)) + t*t*(3.0-2.0*t)*p.tone.z;
    }
    return pqDecode(p.tone.x + p.tone.y * (roll + p.tone.w * pow(1.0 - roll, 4.0)));
}

// Straight source signal as the transfer reads it: [0, 1], except linear light
// (scRGB), which keeps its extended range above 1.0.
vec3 sourceSignal(vec3 straight) {
    return SRC_TF == LINEAR ? max(straight, 0.0) : clamp(straight, 0.0, 1.0);
}

// Straight source signal in [0, 1] to destination-linear light in cd/m².
vec3 toLight(vec3 signal) {
    vec3 light = vec3(decode(signal.r), decode(signal.g), decode(signal.b));
    if (SRC_TF == HLG) {
        float y = dot(p.src_y, light);
        light *= y > 0.0 ? p.src.y * pow(y, p.src.z - 1.0) : 0.0;
    }
    vec3 rgb = vec3(dot(p.rows[0].xyz, light), dot(p.rows[1].xyz, light),
                    dot(p.rows[2].xyz, light));
    float y = dot(p.dst_y, rgb);
    if (p.tone.y > 0.0) {
        float mapped = mapNits(y);
        rgb = y > 0.0 ? rgb * (mapped / y) : vec3(mapped);
        y = mapped;
    }
    float peak = p.dst_tf != PQ && p.dst_tf != HLG ? min(p.dst.x, p.dst.y) : p.dst.y;
    bool inside = all(greaterThanEqual(rgb, vec3(0.0))) && all(lessThanEqual(rgb, vec3(peak)));
    if (!inside) {
        float neutral = clamp(y, 0.0, peak);
        // At either endpoint only the neutral color fits. A neutral source
        // beyond the range would otherwise divide zero by zero.
        if (neutral <= 0.0 || neutral >= peak) return vec3(neutral);
        float gain = 1.0;
        for (int i = 0; i < 3; ++i) {
            if (rgb[i] < 0.0) gain = min(gain, neutral / (y - rgb[i]));
            else if (rgb[i] > peak) gain = min(gain, (peak - neutral) / (rgb[i] - y));
        }
        rgb = clamp(neutral + gain * (rgb - y), 0.0, peak);
    }
    return rgb;
}
