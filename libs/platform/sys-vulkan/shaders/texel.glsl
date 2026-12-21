// The source texel of COLOR, COLOR_PQ and SHADOW. Include after color.glsl and `source`.
// With a target width in rows[0].w the whole image is shown scaled without filtering, and
// each pixel takes the texel that wm-output's `scale::resample` picks: whole-number steps
// from pixel centers, because the sampler decides otherwise halfway between texels.
// rows[1].w is the target height, rows[2].w and dst.w its corner in the attachment.
vec4 sourceTexel(vec2 uv) {
    ivec2 target = ivec2(p.rows[0].w, p.rows[1].w);
    if (target.x <= 0) return texture(source, uv);
    ivec2 size = textureSize(source, 0);
    ivec2 at = ivec2(gl_FragCoord.xy) - ivec2(p.rows[2].w, p.dst.w);
    ivec2 texel = ((2 * at + 1) * size) / (2 * target);
    return texelFetch(source, clamp(texel, ivec2(0), size - 1), 0);
}
