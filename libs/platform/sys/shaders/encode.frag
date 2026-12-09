#version 450
// PQ-encodes destination light in cd/m² (from COLOR) into ten-bit codes with a
// static blue-noise dither of ±0.5 LSB: code = floor(signal + threshold), so the
// result stays within one code of rounding and every attachment quantizes
// identically. The 16×16 tile is the CPU table (`stilra_color::BLUE_NOISE`,
// checked by a unit test): the pattern depends on the pixel only, never on time.
// ENCODE writes the ten-bit framebuffer only; an 8 bpc variant exists on the CPU (`Depth::Eight`).
layout(location=0) out vec4 pixel;
layout(set=0,binding=0) uniform sampler2D source;

const float m1 = 2610.0/16384.0, m2 = 2523.0/32.0;
const float c1 = 3424.0/4096.0, c2 = 2413.0/128.0, c3 = 2392.0/128.0;

const uint BLUE[256] = uint[256](
    2u, 86u, 141u, 232u, 30u, 122u, 178u, 134u, 64u, 1u, 90u, 128u, 21u, 72u, 98u, 42u,
    243u, 185u, 20u, 66u, 188u, 81u, 244u, 99u, 218u, 145u, 195u, 50u, 181u, 226u, 194u, 153u,
    60u, 127u, 203u, 97u, 222u, 138u, 38u, 18u, 167u, 110u, 32u, 239u, 107u, 10u, 120u, 82u,
    214u, 166u, 46u, 117u, 7u, 171u, 202u, 77u, 254u, 58u, 207u, 150u, 65u, 163u, 251u, 29u,
    104u, 12u, 247u, 156u, 236u, 56u, 106u, 154u, 189u, 130u, 9u, 84u, 220u, 36u, 135u, 182u,
    225u, 143u, 68u, 85u, 34u, 125u, 221u, 15u, 45u, 94u, 227u, 175u, 114u, 201u, 80u, 54u,
    23u, 190u, 129u, 210u, 177u, 197u, 70u, 142u, 234u, 165u, 27u, 137u, 51u, 3u, 238u, 160u,
    91u, 44u, 231u, 0u, 103u, 25u, 248u, 87u, 113u, 206u, 69u, 249u, 187u, 101u, 211u, 123u,
    255u, 169u, 109u, 62u, 164u, 149u, 48u, 180u, 5u, 41u, 126u, 83u, 157u, 33u, 144u, 67u,
    199u, 31u, 140u, 213u, 242u, 74u, 124u, 224u, 193u, 147u, 233u, 13u, 217u, 59u, 179u, 11u,
    118u, 79u, 186u, 14u, 92u, 196u, 17u, 95u, 57u, 168u, 102u, 200u, 116u, 246u, 96u, 223u,
    159u, 245u, 55u, 132u, 40u, 229u, 158u, 133u, 253u, 26u, 73u, 47u, 152u, 24u, 136u, 43u,
    8u, 93u, 151u, 219u, 115u, 174u, 63u, 35u, 208u, 119u, 230u, 176u, 89u, 191u, 75u, 204u,
    228u, 183u, 22u, 192u, 76u, 4u, 241u, 88u, 184u, 16u, 139u, 215u, 6u, 240u, 170u, 108u,
    131u, 71u, 37u, 252u, 100u, 148u, 198u, 111u, 155u, 78u, 39u, 105u, 61u, 121u, 28u, 52u,
    173u, 212u, 112u, 162u, 53u, 216u, 19u, 49u, 237u, 205u, 172u, 250u, 161u, 209u, 146u, 235u
);

float pqEncode(float nits) {
    if (nits <= 0.0) return 0.0;
    float v = pow(min(nits / 10000.0, 1.0), m1);
    float d = ((c1 - 1.0) + (c2 - c3) * v) / (1.0 + c3 * v);
    // log(1+d) loses precision near white.
    float logRatio = abs(d) < 0.001 ? d * (1.0 - 0.5 * d) : log(1.0 + d);
    return exp(m2 * logRatio);
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    vec3 light = texelFetch(source, at, 0).rgb;
    vec3 signal = clamp(vec3(pqEncode(light.r), pqEncode(light.g), pqEncode(light.b)), 0.0, 1.0);
    float offset = (float(BLUE[(at.y & 15) * 16 + (at.x & 15)]) + 0.5) / 256.0;
    vec3 code = min(floor(signal * 1023.0 + offset), 1023.0);
    pixel = vec4(code / 1023.0, 1.0);
}
