// 52a86f2c41d1882b, compute: CS_MinMaxGenerateMipMaps_fd2d4348_Wrapped.
// Adapted from Kosko4578/yotikz v4.3 (743854c3, GPL-3.0-or-later).
// Fixes sun shadow reduced min-max mipmap sampling (levels 4..7 from level 3)
// so host nearest-cell sampling hits cell centers (+0.5 / +1.5) instead of
// corners, preventing darkened tiles where the sun reaches.

#include "view_heap_layout.hlsli"

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };

ByteAddressBuffer table_lists : register(t252, space1);
SamplerState nearest_cell : register(s0, space0);

static const uint MAX_BYTE = 2147483584u;

groupshared float4 cells[64];

uint table_entry(uint b) { return table_lists.Load(((ud[1].y + b) >> 5u) << 2u); }

float4 join(float4 a, float4 b) { return float4(min(a.x, b.x), max(a.y, b.y), min(a.z, b.z), max(a.w, b.w)); }

void write_cell(uint first, uint second, uint2 at, float4 v)
{
    RWTexture2D<float4> a = ResourceDescriptorHeap[min(table_entry(first), NULL_SLOT)];
    RWTexture2D<float4> b = ResourceDescriptorHeap[min(table_entry(second), NULL_SLOT)];
    a[at] = v.xyxx;
    b[at] = v.zwzz;
}

float4 square(uint2 tid, uint n)
{
    float4 v = cells[tid.y * 8u + tid.x];
    for (uint i = 1u; i < n * n; ++i)
        v = join(v, cells[(tid.y + i / n) * 8u + tid.x + i % n]);
    return v;
}

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 tid : SV_GroupThreadID)
{
    uint2 at = (group.xy << 3u) + tid.xy;

    uint ce = table_entry(0x140u);
    ByteAddressBuffer constants = ResourceDescriptorHeap[min((ce >> 31u) != 0u ? HEAP_VIEW_SLOT : ce, NULL_SLOT)];
    int2 cascade = int2(asfloat(constants.Load2(min(((ce >> 31u) != 0u ? ce << 4u : 0u) + 336u, MAX_BYTE))));
    float2 cell = 1.0f / float2(int2(cascade.x >> 6, (cascade.y >> 6) << 2));

    // The middles of cells 2 at and 2 at + 1 of level 3.
    float2 low = (float2(at << 1u) + 0.5f) * cell;
    float2 high = (float2(at << 1u) + 1.5f) * cell;
    Texture2D<float4> map = ResourceDescriptorHeap[min(table_entry(0x0u), NULL_SLOT)];
    Texture2D<float4> wide = ResourceDescriptorHeap[min(table_entry(0x20u), NULL_SLOT)];
    float2 corners[4] = { low, float2(high.x, low.y), float2(low.x, high.y), high };
    float4 v = 0.0f;
    [unroll] for (uint i = 0u; i < 4u; ++i)
    {
        float4 read = float4(map.SampleLevel(nearest_cell, corners[i], 3.0f).xy, wide.SampleLevel(nearest_cell, corners[i], 3.0f).xy);
        v = i == 0u ? read : join(v, read);
    }

    cells[tid.y * 8u + tid.x] = v;
    write_cell(0x40u, 0x80u, at, v);
    GroupMemoryBarrierWithGroupSync();

    if (((tid.x | tid.y) & 1u) == 0u)
        write_cell(0x120u, 0xc0u, at >> 1u, square(tid.xy, 2u));
    if (((tid.x | tid.y) & 3u) == 0u)
        write_cell(0x100u, 0xa0u, at >> 2u, square(tid.xy, 4u));
    if ((tid.x | tid.y) == 0u)
        write_cell(0x60u, 0xe0u, at >> 3u, square(tid.xy, 8u));
}
