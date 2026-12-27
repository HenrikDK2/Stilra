// Converts straight SDR electrical RGB (Gamma 2.2) into the unified Gamma 2.2 H
// compositing space (1.0 = peak_comp) via a pre-scaled 3x3 matrix in rows[0..2].xyz.
// Optional destination luminance weights in rows[0..2].w enable luminance-preserving
// gamut compression; all zeros fall back to clamping.
vec3 sdrToHdr(vec3 straight, vec4 rows[3]) {
    vec3 lin = pow(clamp(straight, 0.0, 1.0), vec3(2.2));
    vec3 h = vec3(
        dot(rows[0].xyz, lin),
        dot(rows[1].xyz, lin),
        dot(rows[2].xyz, lin)
    );
    if (any(lessThan(h, vec3(0.0))) || any(greaterThan(h, vec3(1.0)))) {
        vec3 dstY = vec3(rows[0].w, rows[1].w, rows[2].w);
        if (dot(dstY, vec3(1.0)) > 0.0) {
            float y = dot(dstY, h);
            float neutral = clamp(y, 0.0, 1.0);
            if (neutral <= 0.0 || neutral >= 1.0) {
                h = vec3(neutral);
            } else {
                float gain = 1.0;
                for (int i = 0; i < 3; ++i) {
                    if (h[i] < 0.0) gain = min(gain, neutral / (y - h[i]));
                    else if (h[i] > 1.0) gain = min(gain, (1.0 - neutral) / (h[i] - y));
                }
                h = clamp(neutral + gain * (h - y), 0.0, 1.0);
            }
        } else {
            h = clamp(h, 0.0, 1.0);
        }
    }
    return pow(clamp(h, 0.0, 1.0), vec3(1.0 / 2.2));
}
