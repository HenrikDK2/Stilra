// Bilinear sampling shared by BLIT and ROUNDED.
vec4 sampleCropped(vec2 coord) {
    vec2 size = vec2(textureSize(source, 0));
    vec2 position = vec2(p.cropOrigin) + coord * vec2(p.cropSize) - 0.5;
    vec2 corner = floor(position);
    vec2 weight = floor(fract(position) * 256.0) / 256.0;
    vec2 first = (corner + 0.5) / size;
    vec2 second = first + 1.0 / size;
    vec4 top = mix(texture(source, first), texture(source, vec2(second.x, first.y)), weight.x);
    vec4 bottom = mix(texture(source, vec2(first.x, second.y)), texture(source, second), weight.x);
    return floor(mix(top, bottom, weight.y) * 255.0 + 0.5) / 255.0;
}
