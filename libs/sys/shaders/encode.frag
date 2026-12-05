#version 450
// PQ-encodes destination light in cd/m² (from COLOR) into ten-bit codes,
// rounded here so every attachment quantizes them identically.
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

const float m1 = 2610.0/16384.0, m2 = 2523.0/32.0;
const float c1 = 3424.0/4096.0, c2 = 2413.0/128.0, c3 = 2392.0/128.0;

float pqEncode(float nits) {
    if (nits <= 0.0) return 0.0;
    float v = pow(min(nits / 10000.0, 1.0), m1);
    float d = ((c1 - 1.0) + (c2 - c3) * v) / (1.0 + c3 * v);
    // log(1+d) loses precision near white.
    float logRatio = abs(d) < 0.001 ? d * (1.0 - 0.5 * d) : log(1.0 + d);
    return exp(m2 * logRatio);
}

void main() {
    vec3 light = texelFetch(source, ivec2(gl_FragCoord.xy), 0).rgb;
    vec3 signal = vec3(pqEncode(light.r), pqEncode(light.g), pqEncode(light.b));
    pixel = vec4(round(clamp(signal, 0.0, 1.0) * 1023.0) / 1023.0, 1.0);
}
