#version 450
layout(location=0) out vec4 pixel;
layout(push_constant) uniform Fill { vec4 rgba; } p;
void main() {
    pixel = p.rgba;
}
