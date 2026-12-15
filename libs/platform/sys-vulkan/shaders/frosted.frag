#version 450
#extension GL_GOOGLE_include_directive : require
#include "blur.glsl"
#include "blue.glsl"
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=1,binding=0) uniform sampler2D client;

void main() {
    vec4 front = texture(client, uv) * p.norm;
    if (front.a == 1.0) {
        pixel = front * p.ratio;
        return;
    }

    // Keep the grid and the noise phase in output space, including when
    // painting into a clipped backdrop for another window.
    ivec2 pos = ivec2(gl_FragCoord.xy) + p.dst_origin;
    vec2 grid = (vec2(pos) + 0.5) / float(p.scale);
    ivec2 base = ivec2(floor(grid));
    vec2 weight = fract(grid);
    vec3 topLeft = fetch(base);
    vec3 topRight = fetch(base + ivec2(1, 0));
    vec3 bottomLeft = fetch(base + ivec2(0, 1));
    vec3 bottomRight = fetch(base + ivec2(1, 1));
    vec3 background = mix(mix(topLeft, topRight, weight.x),
                          mix(bottomLeft, bottomRight, weight.x), weight.y);

    // Flat fills retain the exact two-step quantization of BLUR then BLIT.
    // On slopes, quantize only after applying the actual premultiplied
    // surface. A shared RGB threshold keeps neutral fades neutral.
    if (front.a == 0.0 ||
        (topLeft == topRight && topLeft == bottomLeft && topLeft == bottomRight)) {
        background = floor(background * 255.0 + 0.5) / 255.0;
        pixel = vec4(front.rgb + background * (1.0 - front.a), 1.0);
    } else {
        vec3 color = front.rgb + background * (1.0 - front.a);
        pixel = vec4(floor(color * 255.0 + threshold(pos)) / 255.0, 1.0);
    }
    // Fade the completed premultiplied group, including its backdrop.
    pixel *= p.ratio;
}
