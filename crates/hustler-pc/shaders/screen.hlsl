// What the window shows (src/render/screen.rs): the engine's picture, and its interface over it.
//
//   dxc -T vs_6_6 -E corner -Fo screen_corner.dxil screen.hlsl
//   dxc -T ps_6_6 -E texel -Fo screen_texel.dxil screen.hlsl
//   dxc -T ps_6_6 -E pane -Fo screen_pane.dxil screen.hlsl
//   dxc -T ps_6_6 -E glassy -Fo screen_glassy.dxil screen.hlsl
//   dxc -T ps_6_6 -E shrink -Fo screen_shrink.dxil screen.hlsl
//   dxc -T ps_6_6 -E soften -Fo screen_soften.dxil screen.hlsl
//
// The interface has a size of its own, and its colours are multiplied by how much they cover. On a screen in HDR the engine makes its picture for
// that (PQ, BT.2020), but not its interface: that is brought there, its white as bright as `white` says (nits).
cbuffer C : register(b0) {
    uint under, over, what;
    float white;
    // How large the picture is shown, and where in the window's buffer it begins. Beside it lie black bars.
    float2 size, corner_at;
    // How much of the picture's yellow cast is taken out, nought to one.
    float corrected;
    // How much of its fine detail is brought out, nought to one.
    float sharpened;
};
SamplerState stretch : register(s0);

static const uint COVERED = 1, UNDER_IS_PLAIN = 2, OVER_IS_PLAIN = 4;

float4 corner(uint i : SV_VertexID) : SV_Position {
    return float4(float2(i & 1, i >> 1) * 4.0 - 1.0, 0.0, 1.0);
}

float3 pq(float3 nits) {
    float3 p = pow(saturate(nits / 10000.0), 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}

float4 brought(float4 c, float white) {
    float covers = saturate(c.a);
    float3 l = pow(saturate(c.rgb / max(covers, 1e-4)), 2.2);
    float3 wide = float3(
        dot(l, float3(0.6274039, 0.3292830, 0.0433131)),
        dot(l, float3(0.0690973, 0.9195404, 0.0113623)),
        dot(l, float3(0.0163914, 0.0880133, 0.8955953)));
    return float4(pq(wide * white) * covers, covers);
}

float3 light_of(float3 c) {
    float3 p = pow(saturate(c), 1.0 / 78.84375);
    return 10000.0 * pow(max(p - 0.8359375, 0.0) / max(18.8515625 - 18.6875 * p, 1e-6), 1.0 / 0.1593017578125);
}

// The older program's colour filter (larp-gpu/src/planes.rs, `correct_scene`). Only what red and green have in common over blue is taken back, by lifting blue
// by at most 30% of its light, so that a strong yellow stays yellow; and as much light as that adds is taken from all three.
float3 less_yellow(float3 c, bool bright) {
    float3 low = c / 12.92, high = pow((c + 0.055) / 1.055, 2.4);
    float3 l = bright ? light_of(c) : lerp(low, high, step(0.04045, c));
    float lift = corrected * clamp(min(l.r, l.g) - l.b, 0.0, 0.30 * l.b);
    if (lift <= 0.0)
        return c;
    l += lift * (float3(0.0, 0.0, 1.0) - (bright ? 0.0593 : 0.0722));
    if (bright)
        return pq(l);
    l = saturate(l);
    return lerp(l * 12.92, 1.055 * pow(max(l, 1e-8), 1.0 / 2.4) - 0.055, step(0.0031308, l));
}

// AMD's RCAS (FidelityFX, MIT), as the older program has it (larp-gpu/src/sharpen.rs): each texel moves away from its four neighbours, as far as none of them is
// passed, and less where a single one stands out, which is noise.
float3 clearer(Texture2D<float4> picture, float2 at, float3 e) {
    #define NEAR(x, y) saturate(picture.SampleLevel(stretch, (at + float2(x, y)) / size, 0.0).rgb)
    float3 b = NEAR(0, -1), d = NEAR(-1, 0), f = NEAR(1, 0), h = NEAR(0, 1);
    #undef NEAR
    const float3 weights = float3(0.25, 0.5, 0.25);
    float bl = dot(b, weights), dl = dot(d, weights), el = dot(e, weights), fl = dot(f, weights), hl = dot(h, weights);
    float most = max(max(max(bl, dl), max(fl, hl)), el), least = min(min(min(bl, dl), min(fl, hl)), el);
    float noise = 1.0 - 0.5 * saturate(abs(0.25 * (bl + dl + fl + hl) - el) / max(most - least, 1e-5));
    float3 low = min(min(b, d), min(f, h)), high = max(max(b, d), max(f, h));
    float3 down = min(low, e) / max(4.0 * high, 1e-5);
    float3 up = (1.0 - max(high, e)) / min(4.0 * low - 4.0, -1e-5);
    float3 lobes = max(-down, up);
    // (The strength in stops, as AMD's: one is all of it, nought is a quarter of it. Below that it fades out.)
    float strength = exp2(-2.0 * (1.0 - sharpened)) * saturate(sharpened * 10.0);
    float lobe = max(-0.1875, min(max(lobes.r, max(lobes.g, lobes.b)), 0.0)) * strength * noise;
    return saturate((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0));
}

float4 texel(float4 at : SV_Position) : SV_Target {
    at.xy -= corner_at;
    if (any(at.xy < 0.0) || any(at.xy >= size))
        return float4(0.0, 0.0, 0.0, 1.0);
    Texture2D<float4> picture = ResourceDescriptorHeap[under];
    // (Shown as large as it is, that is each texel by itself.)
    float4 c = float4(picture.SampleLevel(stretch, at.xy / size, 0.0).rgb, 1.0);
    if (sharpened > 0.0)
        c.rgb = clearer(picture, at.xy, saturate(c.rgb));
    if (corrected > 0.0)
        c.rgb = less_yellow(saturate(c.rgb), white > 0.0 && !(what & UNDER_IS_PLAIN));
    if (what & UNDER_IS_PLAIN)
        c = brought(c, white);
    if (what & COVERED) {
        Texture2D<float4> laid = ResourceDescriptorHeap[over];
        float4 i = laid.SampleLevel(stretch, at.xy / size, 0.0);
        if (what & OVER_IS_PLAIN)
            i = brought(i, white);
        c.rgb = c.rgb * (1.0 - i.a) + i.rgb;
    }
    return float4(c.rgb, 1.0);
}

// A panel of ours over it, texel for texel: from where it begins on, row by row, blue in the lowest byte.
//
// This runs for pixels beside the panel as well: they are drawn four at a time, and at its edge some of the four lie outside. Nobody sees what
// comes of them, but they read too, and the card does not know how long the buffer is.
cbuffer P : register(b0) {
    uint2 begins, extent;
    float nits;
    // For a panel of glass: what lies behind it, blurred; where in the window that begins; what a pixel of the window is on it, and its last place.
    uint behind;
    float2 behind_from, behind_pixel, behind_most;
    // How round the panel's corners are and how wide its bent edge is, in pixels. `light`: it lies under dark text.
    float round_by, bend;
    uint light;
};
ByteAddressBuffer sheet : register(t0);

float4 painted(float2 at) {
    uint2 p = min(uint2(at) - begins, extent - 1);
    uint c = sheet.Load(4 * (p.y * extent.x + p.x));
    return float4(c >> 16 & 255, c >> 8 & 255, c & 255, c >> 24) / 255.0;
}

float4 pane(float4 at : SV_Position) : SV_Target {
    float4 t = painted(at.xy);
    return nits > 0.0 ? brought(t, nits) : t;
}

// The same for a panel of glass (src/render/viceh_glass.rs). Its colours lie over what is behind it as always, only that this is blurred, bent at the
// edge, stronger in colour, and held within bounds in which the panel's text stays readable.
float4 glassy(float4 at : SV_Position) : SV_Target {
    float4 t = painted(at.xy);
    float2 middle = extent * 0.5, p = at.xy - begins - middle, q = abs(p) - middle + round_by;
    float2 outside = max(q, 0.0);
    float beyond = length(outside);
    float deep = round_by - beyond - min(max(q.x, q.y), 0.0);
    // (Away from the middle, square to the nearest edge.)
    float2 away = beyond > 0.0 ? outside / beyond * sign(p) : q.x > q.y ? float2(sign(p.x), 0.0) : float2(0.0, sign(p.y));
    float turned = bend > 0.0 ? saturate(1.0 - max(deep, 0.0) / bend) : 0.0;
    float2 seen = at.xy - away * (turned * turned * bend * (33.0 / 36.0));
    Texture2D<float4> blurred = ResourceDescriptorHeap[behind];
    float3 c = blurred.SampleLevel(stretch, clamp((seen - behind_from) * behind_pixel, 0.0, behind_most), 0.0).rgb;
    if (nits > 0.0) {
        // (On a screen in HDR as an ordinary one would show it: that is how the panel is made.)
        float3 l = light_of(c) / nits;
        c = pow(saturate(float3(dot(l, float3(1.6604910, -0.5876411, -0.0728499)), dot(l, float3(-0.1245505, 1.1328999, -0.0083494)),
                                dot(l, float3(-0.0181508, -0.1005789, 1.1187297)))), 1.0 / 2.2);
    }
    c = saturate(lerp(dot(c, float3(0.213, 0.715, 0.072)).xxx, c, light ? 1.5 : 1.7));
    c = light ? saturate(((c - 0.5) * 0.4 + 0.5) * 1.4) : c * 0.5;
    float covers = saturate(deep + 0.5);
    float4 all = float4(c * max(covers - t.a, 0.0) + t.rgb, max(covers, t.a));
    return nits > 0.0 ? brought(all, nits) : all;
}

// The two steps before that. `source`: what is drawn from; `pixel`: one of its pixels, `most`: the last place on it that has something.
cbuffer S : register(b0) {
    uint source;
    float sigma;
    float2 pixel, most, along;
};

// Four times smaller: each pixel is the mean of sixteen.
float4 shrink(float4 at : SV_Position) : SV_Target {
    Texture2D<float4> t = ResourceDescriptorHeap[source];
    float2 middle = at.xy * 4.0;
    float3 sum = 0.0;
    for (uint i = 0; i < 4; ++i)
        sum += t.SampleLevel(stretch, min((middle + float2(i & 1, i >> 1) * 2.0 - 1.0) * pixel, most), 0.0).rgb;
    return float4(sum / 4.0, 1.0);
}

// Gauss' curve in one direction, two pixels with each look.
float4 soften(float4 at : SV_Position) : SV_Target {
    Texture2D<float4> t = ResourceDescriptorHeap[source];
    float by = -0.5 / max(sigma * sigma, 1e-4), whole = 1.0;
    float3 sum = t.SampleLevel(stretch, at.xy * pixel, 0.0).rgb;
    int reach = min(int(ceil(sigma * 3.0)), 32);
    for (int i = 1; i <= reach; i += 2) {
        float a = exp(by * i * i), b = exp(by * (i + 1) * (i + 1)), both = a + b;
        float2 aside = along * (i + b / max(both, 1e-8));
        sum += both * t.SampleLevel(stretch, min((at.xy + aside) * pixel, most), 0.0).rgb;
        sum += both * t.SampleLevel(stretch, (at.xy - aside) * pixel, 0.0).rgb;
        whole += 2.0 * both;
    }
    return float4(sum / whole, 1.0);
}
