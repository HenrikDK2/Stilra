// Static 16×16 blue-noise tile of ENCODE and DISPLAY: the CPU table
// (`stilra_color::BLUE_NOISE`, checked by a unit test).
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

// Dither threshold in (0, 1) of pixel `at`: code = floor(signal * 1023 + threshold).
float threshold(ivec2 at) {
    return (float(BLUE[(at.y & 15) * 16 + (at.x & 15)]) + 0.5) / 256.0;
}
