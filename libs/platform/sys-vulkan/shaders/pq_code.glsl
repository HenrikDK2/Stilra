// Ten-bit PQ codes of destination light in cd/m², shared by ENCODE and COLOR_PQ:
// a static blue-noise dither of ±0.5 LSB, code = floor(signal + threshold), so the
// result stays within one code of rounding and every attachment quantizes
// identically. The includer defines m1, m2, c1, c2 and c3 and includes blue.glsl.

vec3 pqSignal(vec3 nits) {
    vec3 v = pow(clamp(nits / 10000.0, 0.0, 1.0), vec3(m1));
    vec3 d = ((c1 - 1.0) + (c2 - c3) * v) / (1.0 + c3 * v);
    // log(1+d) loses precision near white.
    vec3 logRatio = mix(log(1.0 + d), d * (1.0 - 0.5 * d), lessThan(abs(d), vec3(0.001)));
    return mix(vec3(0.0), exp(m2 * logRatio), greaterThan(nits, vec3(0.0)));
}

vec4 pqCode(vec3 light, ivec2 at) {
    vec3 signal = clamp(pqSignal(light), 0.0, 1.0);
    vec3 code = min(floor(signal * 1023.0 + threshold(at)), 1023.0);
    return vec4(code / 1023.0, 1.0);
}
