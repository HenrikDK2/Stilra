#version 450
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(constant_id=0) const bool simple = false;
layout(push_constant) uniform Blit {
    float opacity;
    float signalGain;
    ivec2 cropOrigin;
    ivec2 cropSize;
} p;
vec4 sampleCropped() {
    vec2 size = vec2(textureSize(source, 0));
    vec2 position = vec2(p.cropOrigin) + uv * vec2(p.cropSize) - 0.5;
    vec2 corner = floor(position);
    vec2 weight = floor(fract(position) * 256.0) / 256.0;
    vec2 first = (corner + 0.5) / size;
    vec2 second = first + 1.0 / size;
    vec4 top = mix(texture(source, first), texture(source, vec2(second.x, first.y)), weight.x);
    vec4 bottom = mix(texture(source, vec2(first.x, second.y)), texture(source, second), weight.x);
    return floor(mix(top, bottom, weight.y) * 255.0 + 0.5) / 255.0;
}
void main() {
    // A unit opacity multiplier leaves the sampled alpha intact for blending.
    if (simple || (p.opacity == 1.0 && p.signalGain == 1.0 && p.cropSize.x == 0)) {
        pixel = texture(source, uv);
        return;
    }
    vec4 sampleColor = p.cropSize.x > 0 ? sampleCropped() : texture(source, uv);
    if (p.signalGain != 1.0) {
        sampleColor.rgb = min(sampleColor.rgb, vec3(sampleColor.a)) * p.signalGain;
    }
    pixel = sampleColor * p.opacity;
}
