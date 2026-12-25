// 68029c67dca01425, compute: CS_GenerateDiffusionMask_9c2d450c_Wrapped.
// Adapted from Kosko4578/yotikz v4.3 (743854c3, GPL-3.0-or-later).
// Scales distance haze blur amount for upscaled render resolutions so the blur
// width matches a reference 1920px image (controlled via larp-gpu haze.rs).

#include "view_heap_layout.hlsli"

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
ByteAddressBuffer lists : register(t252, space1);
ByteAddressBuffer shifts : register(t253, space1);
SamplerState smooth : register(s0, space0);

static const uint LAST = NULL_SLOT;
static const uint HEAP_VIEW = HEAP_VIEW_SLOT;
static const uint LOW24 = 0xffffffu;

uint word(uint table, uint at) { return lists.Load(((table + at) >> 5u) << 2u); }
uint slot(uint table, uint at) { return min(word(table, at), LAST); }
Texture2D<float4> tex2(uint i) { Texture2D<float4> r = ResourceDescriptorHeap[i]; return r; }

struct Bytes
{
    uint slot, from;
    uint4 at(uint b) { ByteAddressBuffer r = ResourceDescriptorHeap[slot]; return r.Load4(from + b); }
};
Bytes constants(uint word)
{
    Bytes b; bool in_heap = (word >> 31u) != 0u;
    b.slot = in_heap ? HEAP_VIEW : min(word, LAST); b.from = in_heap ? word << 4u : 0u; return b;
}
Bytes buffer(uint word)
{
    Bytes b = constants(word);
    if ((word >> 31u) == 0u) b.from = shifts.Load(min(word, 2097151u) << 2u);
    return b;
}

uint2 random(uint2 pixel, uint frame)
{
    uint3 v = (uint3(pixel, frame) & LOW24) * 12616645u + 1013904223u;
    v.x += (v.y & LOW24) * (v.z & LOW24); v.y += (v.x & LOW24) * (v.z & LOW24); v.z += (v.x & LOW24) * (v.y & LOW24);
    v ^= v >> 12u;
    v.x += (v.y & LOW24) * (v.z & LOW24); v.y += (v.x & LOW24) * (v.z & LOW24);
    return v.xy & LOW24;
}

static const uint ASKED = 2000001u;
static const float WIDE = 16.0f;
float narrower(float amount, float middle, float width)
{
    float asked = asfloat(shifts.Load(ASKED << 2u));
    if (asked == 0.0f) return amount;
    if (asked < 0.0f) return 0.0f;
    float s = min(1.0f, width / asked), part = s * s;
    if (!(middle > 0.0f && middle < 1.0f)) return part * amount;
    float spread = part * (amount <= middle ? amount / middle : 1.0f + (WIDE - 1.0f) * (amount - middle) / (1.0f - middle));
    return spread <= 1.0f ? middle * spread : middle + (1.0f - middle) * (spread - 1.0f) / (WIDE - 1.0f);
}

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 tid : SV_GroupThreadID)
{
    uint2 pixel = group.xy * 8u + tid.xy;
    uint A = ud[1].x, B = ud[1].y;
    Bytes frame = buffer(word(A, 0x120u)), view = buffer(word(B, 0x0u)), K = constants(word(A, 0xca0u));

    int2 last = int2(frame.at(900u).xy) - 1;
    uint flags = asuint(tex2(slot(A, 0x8e0u)).Load(int3(min(last, int2(pixel.x, pixel.y >> 4u)), 0)).x);
    bool water = (flags & (1u << (pixel.y & 15u))) != 0u;

    float2 to_depth = asfloat(view.at(8u).xy);
    float4 size = asfloat(view.at(68u));
    float depth = to_depth.x * (1.0f / (to_depth.y + 1.0f - tex2(slot(A, 0x780u)).Load(int3(pixel, 0)).x));
    if (water)
        depth = min(depth, to_depth.x * (1.0f / (to_depth.y + 1.0f - tex2(slot(B, 0x20u)).Load(int3(pixel, 0)).x)));

    float amount;
    if (water && (K.at(1840u).w & 1u) != 0u)
    {
        Buffer<float4> absorbed = ResourceDescriptorHeap[slot(A, 0x80u)];
        float3 a = absorbed[0].xyz;
        amount = 1.0f - exp2(asfloat(K.at(1936u).z) * (-1.44269502f * depth) * max(max(a.x, a.y), a.z));
    }
    else
    {
        float2 uv = size.zw * (0.5f + float2(pixel));
        float2 aside = mad(5.96046448e-08f, float2(random(uint2(size.xy * uv), frame.at(1520u).x)), -0.5f);
        float2 cell = (1.0f / float2(K.at(2896u).xy)) * 4.0f;
        float2 slices = asfloat(buffer(word(A, 0x100u)).at(592u).xy);
        float far = saturate(depth * (1.0f / asfloat(K.at(1040u).w)));
        Texture3D<float4> haze = ResourceDescriptorHeap[slot(A, 0x380u)];
        amount = haze.SampleLevel(smooth, float3(mad(aside, cell, uv), slices.x * log2(mad(slices.y, far, 1.0f))), 0.0f).x;
        amount = narrower(amount, asfloat(K.at(2848u).z), size.x);
    }
    RWTexture2D<float4> to = ResourceDescriptorHeap[slot(B, 0x40u)];
    to[pixel] = amount;
}
