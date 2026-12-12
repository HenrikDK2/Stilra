// Static 16×16 blue-noise tile of ENCODE and DISPLAY: the CPU table
// (`stilra_color::BLUE_NOISE`, checked by a unit test).
// Four consecutive ranks per word from low to high byte, four words per row.
const uint BLUE[64] = uint[64](
    0xe88d5602u, 0x86b27a1eu, 0x805a0140u, 0x2a624815u,
    0x4214b9f3u, 0x63f451bcu, 0x32c391dau, 0x99c2e2b5u,
    0x61cb7f3cu, 0x12268adeu, 0xef206ea7u, 0x52780a6bu,
    0x752ea6d6u, 0x4dcaab07u, 0x96cf3afeu, 0x1dfba341u,
    0x9cf70c68u, 0x9a6a38ecu, 0x540982bdu, 0xb68724dcu,
    0x55448fe1u, 0x0fdd7d22u, 0xafe35e2du, 0x3650c972u,
    0xd281be17u, 0x8e46c5b1u, 0x891ba5eau, 0xa0ee0333u,
    0x00e72c5bu, 0x57f81967u, 0xf945ce71u, 0x7bd365bbu,
    0x3e6da9ffu, 0xb43095a4u, 0x537e2905u, 0x4390219du,
    0xd58c1fc7u, 0xe07c4af2u, 0x0de993c1u, 0x0bb33bd9u,
    0x0eba4f76u, 0x5f11c45cu, 0xc866a839u, 0xdf60f674u,
    0x8437f59fu, 0x859ee528u, 0x2f491afdu, 0x2b881898u,
    0xdb975d08u, 0x233fae73u, 0xb0e677d0u, 0xcc4bbf59u,
    0xc016b7e4u, 0x58f1044cu, 0xd78b10b8u, 0x6caaf006u,
    0xfc254783u, 0x6fc69464u, 0x69274e9bu, 0x341c793du,
    0xa270d4adu, 0x3113d835u, 0xfaaccdedu, 0xeb92d1a1u
);

// Dither threshold in (0, 1) of pixel `at`: code = floor(signal * 1023 + threshold).
float threshold(ivec2 at) {
    int index = (at.y & 15) * 16 + (at.x & 15);
    uint rank = bitfieldExtract(BLUE[index >> 2], (index & 3) * 8, 8);
    return (float(rank) + 0.5) / 256.0;
}
