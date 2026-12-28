// Glass that bends what is behind it, and a clear drop on it that magnifies.
//
// The optics are those of rust-glass 0.5.0 (https://github.com/MasterKPG/rust-glass, MIT or Apache-2.0, see liquid.NOTICE), taken over from
// its `glass.wgsl`, `common.wgsl` and `blur.wgsl` and cut down to one shape and to what its materials REGULAR, BLOB and BLOB_LABELS use.
//
// Coordinates are pixels of the strip, y down. Colours are as they are stored, not linear.

cbuffer Frame : register(b0) {
    float2 size;
    float ppp;          // pixels per unit of the interface
    float white;        // what ordinary white is in the live picture
    float4 drop;        // the selector: centre and half size
    float2 drop_radius;
    float drop_power;
    float magnify;
    float2 light;
    float4 accent;      // the colour of the light along the lower part of the edge
    float lane_high;    // the pills are on several strips below each other, each this high
    float lanes;
    float seen;         // how much of the drop is seen, and of the second one
    float rest_seen;
    float4 rest;        // that one, on the app in use: centre and half size
    float2 rest_radius;
    float rest_power;
    float meld;         // so far apart, in pixels, the two still pull at each other; 0 if there is only one
    float rest_magnify;
    float3 end;
    float4 rims;        // the light along their edges, of the first and of the second: from how far down, 0 the middle and 1 the end, and how wide
};
cbuffer Glass : register(b1) {
    float2 centre; float2 halves;
    float2 radius; float power; float darkness;
    float inner_amount; float inner_height; float outer_amount; float outer_height;
    float dispersion; float across_share; float blur; float opacity;
    float pinch; float pinch_width; float sideways; float light_bend;
    float face_lo; float face_hi; float face_slope; float saturation;
    float rim; float rim_width; float dark_edge; float inner_glow;
    float inner_shadow; float shadow; float shadow_radius; float shadow_y;
    float rim_blur; float feather;   // how much of the blur there is at the edge, and how far in all of it
    float lane;                      // where on the sheet it is drawn, further down
    float glow;                      // how much light there is along its lower edge
};
// The same as `Glass` for the second drop.
cbuffer Rest : register(b2) { float4 other[9]; };
Texture2D<float4> backdrop : register(t0);
Texture2D<float4> second : register(t1);
Texture2D<float4> icons : register(t2);
SamplerState samp : register(s0);

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint i : SV_VertexID) {
    float2 c = float2((i << 1) & 2, i & 2);
    V o;
    o.pos = float4(c * float2(2, -2) + float2(-1, 1), 0, 1);
    o.uv = c;
    return o;
}

float luma(float3 c) { return dot(c, float3(0.299, 0.587, 0.114)); }
float gauss(float x) { return exp(-x * x); }

// Signed distance and outward normal of a rounded rectangle with continuous corners.
float3 sd(float2 p, float2 h, float2 r_in, float n) {
    float2 r = max(min(r_in, h), 0.001);
    float2 s = float2(p.x >= 0 ? 1 : -1, p.y >= 0 ? 1 : -1);
    float2 q = abs(p) - (h - r);
    if (q.x > 0 && q.y > 0) {
        float2 u = q / r;
        float l = pow(pow(u.x, n) + pow(u.y, n), 1 / n);
        float k = pow(l, 1 - n);
        float2 g = float2(pow(u.x, n - 1), pow(u.y, n - 1)) * k / r;
        float gl = max(length(g), 1e-5);
        return float3((l - 1) / gl, s * g / gl);
    }
    float2 e = q - r;
    return e.x > e.y ? float3(e.x, s.x, 0) : float3(e.y, 0, s.y);
}
float edge_aa(float d) { return smoothstep(0.72, -0.72, d); }
// Two drops as one: they flow together where they are near each other. Last is how much of it is the first one.
float4 both(float3 a, float3 b) {
    float h = saturate(0.5 + 0.5 * (b.x - a.x) / meld);
    float2 n = lerp(b.yz, a.yz, h);
    return float4(lerp(b.x, a.x, h) - meld * h * (1 - h), n / max(length(n), 1e-4), h);
}
float4 drops(float2 p) {
    float3 a = sd(p - drop.xy, drop.zw, drop_radius, drop_power);
    return meld > 0 ? both(a, sd(p - rest.xy, rest.zw, rest_radius, rest_power)) : float4(a, 1);
}
// The piece of glass that is drawn.
float4 shape(float2 p) {
    float3 a = sd(p - centre, halves, radius, power);
    return meld > 0 ? both(a, sd(p - rest.xy, rest.zw, rest_radius, rest_power)) : float4(a, 1);
}
float in_drop(float2 p) { return edge_aa(drops(p).x); }
// What of a glass is not the same for the two drops: how much and how far in it bends, how thick it is, and its shadow.
static float Inner, Inwards, Pinch, Thick, Shade;
void made_of(float h) {
    Inner = inner_amount; Inwards = inner_height; Pinch = pinch; Thick = opacity; Shade = shadow;
    if (meld > 0) {
        Inner = lerp(other[2].x, Inner, h); Inwards = lerp(other[2].y, Inwards, h);
        Pinch = lerp(other[4].x, Pinch, h); Thick = lerp(other[3].w, Thick, h); Shade = lerp(other[7].y, Shade, h);
    }
}

// The live picture is linear, and may be brighter than white. What is brighter keeps its colour.
float4 scene(V i) : SV_Target {
    float3 c = max(backdrop.Load(int3(i.pos.xy, 0)).rgb, 0) / white;
    c /= max(1, max(c.r, max(c.g, c.b)));
    c = c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1 / 2.4) - 0.055;
    return float4(c, 1);
}
// The same with our own glass on it, for what lies on that. That is a picture of its own: it is as it is stored, whatever white is here.
float4 scene_on(V i) : SV_Target {
    float4 on = second.Load(int3(i.pos.xy, 0));
    return float4(scene(i).rgb * (1 - on.a) + on.rgb, 1);
}
// One level of the blurred copies from the one before.
float4 half_size(V i) : SV_Target {
    float2 d;
    backdrop.GetDimensions(d.x, d.y);
    float2 px = 1 / d;
    float4 c = backdrop.SampleLevel(samp, i.uv, 0) * 4;
    c += backdrop.SampleLevel(samp, i.uv + px * float2(-1, -1), 0);
    c += backdrop.SampleLevel(samp, i.uv + px * float2(1, -1), 0);
    c += backdrop.SampleLevel(samp, i.uv + px * float2(-1, 1), 0);
    c += backdrop.SampleLevel(samp, i.uv + px * float2(1, 1), 0);
    return c / 8;
}

float bevel(float t) { float u = 1 - saturate(t); return 1 - sqrt(max(1 - u * u, 0)); }
// How far a ray is moved along the normal, `depth` pixels in from the edge.
float bend(float depth, float side) {
    float d = outer_amount * bevel(depth / max(outer_height, 0.5)) - Inner * lerp(1, side, sideways) * bevel(depth / max(Inwards, 0.5));
    if (Pinch > 0) {
        float t = saturate(depth / max(pinch_width, 1));
        float h = sin(3.14159265 * t);
        d += Pinch * lerp(1, 1 - side, sideways) * h * (t < 0.5 ? 1 : h);
    }
    return d;
}
float3 bicubic(float2 uv, float lod) {
    float2 dim; float levels;
    backdrop.GetDimensions((uint)lod, dim.x, dim.y, levels);
    float2 x = uv * dim - 0.5;
    float2 f = frac(x), i = floor(x);
    float2 w0 = (1 - f) * (1 - f) * (1 - f) / 6;
    float2 w1 = (4 - 6 * f * f + 3 * f * f * f) / 6;
    float2 w3 = f * f * f / 6;
    float2 w2 = 1 - w0 - w1 - w3;
    float2 g0 = w0 + w1, g1 = w2 + w3;
    float2 h0 = (i - 0.5 + w1 / g0) / dim, h1 = (i + 1.5 + w3 / g1) / dim;
    float3 a = backdrop.SampleLevel(samp, float2(h0.x, h0.y), lod).rgb;
    float3 b = backdrop.SampleLevel(samp, float2(h1.x, h0.y), lod).rgb;
    float3 c = backdrop.SampleLevel(samp, float2(h0.x, h1.y), lod).rgb;
    float3 d = backdrop.SampleLevel(samp, float2(h1.x, h1.y), lod).rgb;
    return lerp(lerp(d, c, g0.x), lerp(b, a, g0.x), g0.y);
}
float3 behind(float2 p, float r) {
    float2 uv = clamp(p, 0.5, size - 0.5) / size;
    if (r < 0.35) return backdrop.SampleLevel(samp, uv, 0).rgb;
    float w, h, copies;
    backdrop.GetDimensions(0, w, h, copies);
    float last = copies - 1;
    float lod = clamp(log2(1 + r * 0.75), 0, last);
    float l0 = floor(lod);
    float3 a = bicubic(uv, l0);
    if (lod - l0 < 0.02) return a;
    float3 first = l0 < 0.5 ? backdrop.SampleLevel(samp, uv, 0).rgb : a;
    return lerp(first, bicubic(uv, min(l0 + 1, last)), lod - l0);
}
float tone(float l) {
    float range = max(face_hi - face_lo, 0.001);
    if (face_slope < range) return face_lo + face_slope * l + (range - face_slope) * l * l;
    float r = face_slope / range;
    return face_lo + face_slope * l / pow(1 + (r * r * r - 1) * l * l * l, 1.0 / 3);
}

// How strong the coloured light is at this height: nothing in the upper half, and then more and more, as in `glass::rim`.
float low_down(float y, float2 at, float from) { return pow(saturate(((y - at.x) / max(at.y, 1) - from) / (1 - from)), 1.3); }
float lower(float2 p, float h) {
    float l = glow * low_down(p.y, float2(centre.y, halves.y), rims.x);
    return meld > 0 ? lerp(other[8].w * low_down(p.y, float2(rest.y, rest.w), rims.z), l, h) : l;
}
// The glass, premultiplied.
float4 shade(float2 p) {
    float4 f = shape(p);
    float d = f.x;
    float2 n = f.yz;
    made_of(f.w);
    float lit = lower(p, f.w);
    float haze = 2.6 * ppp * (meld > 0 ? lerp(rims.w, rims.y, f.w) : rims.y);
    float cov = edge_aa(d);
    float4 under = 0;
    if (cov < 1 && Shade > 0.001) {
        float ds = shape(p - float2(0, shadow_y)).x;
        under = float4(0, 0, 0, saturate(Shade / (1 + exp(ds / (shadow_radius * 0.38)))));
    }
    // A thin dark line just outside, strongest at the left and right.
    if (cov < 1 && dark_edge > 0) {
        float l = exp(-pow(max(d, 0) / max(0.55 * ppp, 1), 2.6));
        float sides = lerp(0.35 * (1 - darkness), 1, n.x * n.x);
        float amount = dark_edge * lerp(0.50, 0.19, darkness) * sides * l * Thick;
        if (amount > 0.002) {
            float k = min(amount / max(luma(behind(p - n * (max(d, 0) + 2 * ppp), 2)), 0.02), 0.95);
            under = float4(under.rgb * (1 - k), 1 - (1 - under.a) * (1 - k));
        }
    }
    if (cov < 1 && lit > 0.001) {
        float l = 0.42 * lit * exp(-0.5 * pow(max(d, 0) / haze, 2));
        under = float4(accent.rgb * l, l) + under * (1 - l);
    }
    if (cov <= 0) return under;

    float depth = max(-d, 0);
    float cb = cos(light_bend), sb = sin(light_bend);
    float2 to = float2(light.x * cb - light.y * sb, light.x * sb + light.y * cb);
    float away = max(-dot(n, to), 0);
    // Colours part the other way round where the light leaves.
    float part = dispersion * lerp(1, -0.55, smoothstep(0, 0.5, away)) * (1 - across_share);
    float side = n.x * n.x * n.x * n.x;
    float shift = bend(depth, side);
    float strip = Pinch > 0 ? lerp(1, 1 - side, sideways) * (1 - smoothstep(0.5, 0.8, depth / max(pinch_width, 1))) : 0;
    float2 across = float2(-n.y, n.x) * dispersion * across_share * max(abs(shift), Pinch * strip);
    float apart = abs(across.x) + abs(across.y);
    // How many pixels behind one of the glass covers: near the edge that is many, so more of them are looked at.
    float foot = abs(1 - bend(depth + 0.5, side) + bend(max(depth - 0.5, 0), side));
    float soft = blur * lerp(rim_blur, 1, smoothstep(0, max(feather, 1), depth));
    float spread = abs(shift * part) + apart;
    float3 c;
    if (soft < 3 && (spread > 0.35 || foot > 1.3)) {
        float3 sum = 0, all = 0;
        float rr = max(soft < 1.2 ? 0 : soft, min(foot * 0.09, 2));
        int steps = 8;
        float wide = (abs(shift * part) + apart) * 1.34;
        [loop] while (steps < wide && steps < 64) steps *= 2;
        [loop] for (int i = 0; i < steps; i++) {
            float t = (i + 0.5) / steps;
            float sub = ((uint)(i * 5 + 2) % (uint)steps + 0.5) / steps - 0.5;
            float3 w = max(1 - abs(t - float3(0, 0.5, 1)) * 1.9, 0);
            float hue = 1 - 2 * t;
            float k = bend(max(depth + sub, 0), side) * (1 + part * hue) - sub;
            sum += behind(p + n * k + across * hue, rr) * w;
            all += w;
        }
        c = sum / all;
    } else {
        soft = max(soft, min((foot - 1) * 0.4, 6));
        if (spread > 0.35) {
            c.r = behind(p + n * shift * (1 + part) + across, soft).r;
            c.g = behind(p + n * shift, soft).g;
            c.b = behind(p + n * shift * (1 - part) - across, soft).b;
        } else {
            c = behind(p + n * shift, soft);
        }
    }
    // Only the brightness is changed, so that colours pass at full strength.
    float lum = luma(c);
    c = lerp(c, saturate(tone(lum) + (c - lum) * saturation), Thick);
    if (inner_shadow > 0.001) {
        float ds = shape(p - float2(0, 7.2 * ppp)).x;
        float x = (ds / ppp + 3) / 5.2;
        c *= 1 - inner_shadow * exp(-0.5 * x * x) * Thick;
    }
    // Light along the upper and the lower edge.
    float level = n.y * n.y * (gauss(depth / max(rim_width, 0.9)) + inner_glow * exp(-depth / max(2.7 * ppp, 1)));
    c = saturate(c + rim * level * lerp(0.33, 0.72, darkness) * Thick);
    if (lit > 0.001) {
        c = lerp(c, accent.rgb, lit * max(0.62 * gauss(depth / max(0.62 * ppp, 0.9)), 0.36 * exp(-0.5 * pow(depth / haze, 2))));
    }
    float a = cov * smoothstep(0, 0.25, Thick);
    return float4(saturate(c) * a, a) + under * (1 - a);
}
float how_seen(float2 p) { return lerp(rest_seen, seen, drops(p).w); }
float4 glass(V i) : SV_Target {
    float2 p = i.pos.xy - float2(0, lane);
    return shade(p) * (meld > 0 ? how_seen(p) : seen);
}

// What the drop looks at: the pills over what is behind them, with what is on them beside the drop. Those in it are put there later, larger.
float4 below(V i) : SV_Target {
    int3 at = int3(i.pos.xy, 0);
    float4 pic = icons.Load(at);
    float out_of = 1 - in_drop(i.pos.xy);
    float3 c = backdrop.Load(at).rgb;
    [loop] for (int l = 0; l < (int)lanes; l++) {
        float4 pill = second.Load(at + int3(0, l * (int)lane_high, 0));
        c = c * (1 - pill.a) + pill.rgb;
    }
    return float4(c * (1 - pic.a * out_of) + pic.rgb * out_of, 1);
}
float4 copy(V i) : SV_Target { return float4(backdrop.Load(int3(i.pos.xy, 0)).rgb, 1); }
float4 larger(V i) : SV_Target {
    float4 f = drops(i.pos.xy);
    float4 c = icons.SampleLevel(samp, (drop.xy + (i.pos.xy - drop.xy) / magnify) / size, 0);
    if (f.w < 1) c = lerp(icons.SampleLevel(samp, (rest.xy + (i.pos.xy - rest.xy) / rest_magnify) / size, 0), c, f.w);
    return c * edge_aa(f.x);
}
float4 cut(V i) : SV_Target { return float4(backdrop.Load(int3(i.pos.xy, 0)).rgb, 1) * in_drop(i.pos.xy) * how_seen(i.pos.xy); }
