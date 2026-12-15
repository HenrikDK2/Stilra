layout(set=0,binding=0) uniform sampler2D source;
layout(push_constant) uniform Blur {
    ivec2 dst_origin;
    ivec2 src_origin;
    ivec2 src_size;
    int scale;
    float ratio;
    int reach;
    int pass;
    int frost;
    float norm;
    ivec2 src_offset;
} p;

vec3 fetch(ivec2 pos) {
    ivec2 index = clamp(pos - p.src_origin, ivec2(0), p.src_size - 1);
    return texelFetch(source, index, 0).rgb;
}
