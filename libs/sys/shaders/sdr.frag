#version 450
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D scene;
layout(set=1,binding=0) uniform sampler2D correction;
layout(push_constant) uniform Tuning {
    vec4 rows[3];
    vec4 src;
    vec4 dst;
    vec4 srcY;
    vec3 dstY;
} p;
void main() {
    vec3 light = pow(texture(scene, uv).rgb, vec3(2.2)) * (p.src.x / p.dst.x);
    vec3 rgb = vec3(dot(p.rows[0].xyz, light), dot(p.rows[1].xyz, light),
                    dot(p.rows[2].xyz, light));
    if (any(lessThan(rgb, vec3(0))) || any(greaterThan(rgb, vec3(1)))) {
        float y = dot(p.dstY, rgb);
        float neutral = clamp(y, 0.0, 1.0);
        float gain = 1.0;
        for (int i = 0; i < 3; ++i) {
            if (rgb[i] < 0.0) gain = min(gain, neutral / (y - rgb[i]));
            else if (rgb[i] > 1.0) gain = min(gain, (1.0 - neutral) / (rgb[i] - y));
        }
        rgb = neutral + gain * (rgb - y);
    }
    ivec3 code = ivec3(round(pow(clamp(rgb, 0.0, 1.0), vec3(1.0 / 2.2)) * 255.0));
    pixel = vec4(texelFetch(correction, ivec2(code.r, 0), 0).r,
                 texelFetch(correction, ivec2(code.g, 0), 0).g,
                 texelFetch(correction, ivec2(code.b, 0), 0).b, 1);
}
