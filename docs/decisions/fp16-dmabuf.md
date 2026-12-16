# FP16 dma-bufs (AB4H, XB4H)

Status: not implemented. Design recorded after reading the dma-buf path.

## Why not yet

Every CPU reader assumes 4-byte pixels: the import validation (`width * 4` rows), the copier host copy, `Surface::pixels`, `normalize_channels`, the CPU HDR mirror, direct-present leases and capture. Clients offering FP16 also need a description: scRGB is linear, BT.709 primaries, white at 80 nits, values beyond 1.0.

## Design

1. Offer AB4H/XB4H only while the Vulkan renderer composes, and withdraw them in feedback when it is lost or replaced.
2. Import as `VK_FORMAT_R16G16B16A16_SFLOAT` (planes: one 8-byte plane). Sample in place as `Sampling::Convert`; SHADOW and COLOR already take linear sources (`Transfer::Linear`, `src.x` as white).
3. Treat an undescribed FP16 buffer as scRGB, 80 nits, extended range.
4. Readers that need pixels (capture, lease, software fallback) get a GPU render of the buffer into an AR30 copy, then the existing 4-byte path. No 8-byte CPU reader.
5. Never direct-scan out FP16.

## Tests to add

A texture-upload test like `vk_hdr_frame::abgr_ten_bit_matches_argb_ten_bit`: half-float words of known light must give the PQ codes `pq_encode` predicts, and values above 1.0 must roll off as the transform says.

## Reconsider when

A player or toolkit is observed to export FP16 where AB30 would do.
