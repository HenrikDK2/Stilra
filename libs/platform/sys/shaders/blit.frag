#version 450
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform Blit {
    float opacity;
    float signalGain;
} p;
void main() {
    vec4 sampleColor = texture(source, uv);
    if (p.signalGain != 1.0) {
        sampleColor.rgb = min(sampleColor.rgb, vec3(sampleColor.a)) * p.signalGain;
    }
    pixel = sampleColor * p.opacity;
}
