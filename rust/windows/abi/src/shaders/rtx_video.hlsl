// RTX Video enhancement proxy and matched-sample residual resolve for SDR
// (when scaled below 100%) and native FP16 scRGB HDR (50-100% processing
// scale). Ported from Foundation Sunshine's pre-encode proxy/resolve shader
// (AlkaidLab/foundation-sunshine, GPL-3.0,
// src/platform/windows/image_enhancement/dlss_nr/hdr_filter.cpp):
// - Prepare downsamples with a 4-tap bilinear footprint (or exact Load at 1:1)
//   and normalizes FP16 HDR around 203-nit white into a BGRA8 proxy.
// - Resolve samples both the quantized proxy and model output with identical
//   coordinates so an unchanged model output yields a zero residual,
//   preserving crisp native text, signed scRGB values, and HDR highlights.
Texture2D<float4> original : register(t0);
Texture2D<float4> proxy : register(t1);
Texture2D<float4> enhanced : register(t2);
SamplerState linear_clamp : register(s0);

cbuffer Settings : register(b0) {
  uint source_width;
  uint source_height;
  uint model_width;
  uint model_height;
  uint is_hdr;
  uint3 padding;
};

float3 decode(float3 c) {
  return lerp(c / 12.92, pow(max((c + 0.055) / 1.055, 0), 2.4), step(0.04045, c));
}
float3 encode(float3 c) {
  return lerp(c * 12.92, 1.055 * pow(max(c, 0), 1.0 / 2.4) - 0.055, step(0.0031308, c));
}
// scRGB 1.0 is 80 nits: 2.5375 is 203 nits.
float proxy_scale(float3 c) { return 2.5375 + max(0, max(c.r, max(c.g, c.b))); }

float4 vertex(uint id : SV_VertexID) : SV_Position {
  return float4(id == 2 ? 3 : -1, id == 1 ? 3 : -1, 0, 1);
}

// The BGRA8 proxy the model enhances (at model_width x model_height).
float4 prepare(float4 position : SV_Position) : SV_Target {
  float2 uv = position.xy / float2(model_width, model_height);
  float3 c;
  if (source_width == model_width && source_height == model_height) {
    c = original.Load(int3(uint2(position.xy), 0)).rgb;
  } else {
    // Four bilinear taps cover the low-resolution pixel footprint (50-100%).
    float2 d = 0.25 / float2(model_width, model_height);
    c = (original.SampleLevel(linear_clamp, uv + float2(-d.x, -d.y), 0).rgb
       + original.SampleLevel(linear_clamp, uv + float2(d.x, -d.y), 0).rgb
       + original.SampleLevel(linear_clamp, uv + float2(-d.x, d.y), 0).rgb
       + original.SampleLevel(linear_clamp, uv + d, 0).rgb) * 0.25;
  }
  if (is_hdr) {
    c = float3(
      isfinite(c.r) ? clamp(c.r, 0.0, 65504.0) : 0.0,
      isfinite(c.g) ? clamp(c.g, 0.0, 65504.0) : 0.0,
      isfinite(c.b) ? clamp(c.b, 0.0, 65504.0) : 0.0
    );
  }
  return float4(is_hdr ? saturate(encode(c / proxy_scale(c))) : c, 1);
}

// The native-resolution pixel with the model's matched-sample residual added back.
float4 resolve(float4 position : SV_Position) : SV_Target {
  float4 source = original.Load(int3(uint2(position.xy), 0));
  float2 uv = position.xy / float2(source_width, source_height);
  float3 before = proxy.SampleLevel(linear_clamp, uv, 0).rgb;
  float3 after = enhanced.SampleLevel(linear_clamp, uv, 0).rgb;
  float3 delta = decode(after) - decode(before);
  float3 result = is_hdr
      ? clamp(source.rgb + clamp(delta, -0.25, 0.25) * proxy_scale(source.rgb), -65504, 65504)
      : saturate(encode(max(decode(source.rgb) + delta, 0)));
  return float4(all(isfinite(result)) ? result : source.rgb, source.a);
}
