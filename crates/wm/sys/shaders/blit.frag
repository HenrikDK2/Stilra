#version 450
layout(location=0) in vec2 uv;
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform Blit { float opacity; } p;
void main() {
    pixel = texture(source, uv) * p.opacity;
}
