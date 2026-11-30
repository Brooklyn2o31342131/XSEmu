//! FSR 1 for the host window (`XCL_PRESENT_UPSCALER=fsr1`).
//!
//! The host display copies each composed frame into a swap chain of the frame's own size, and
//! DXGI stretches that to the window with a bilinear filter. With FSR 1 on, the swap chain is the
//! window's client size instead, and the frame reaches it through AMD FidelityFX FSR 1's two
//! passes: EASU (edge-adaptive upscaling) into an intermediate image of the window's size, then
//! RCAS (contrast-adaptive sharpening) into the back buffer. Only a frame smaller than the window
//! is upscaled; any other frame is copied as before.
//!
//! The shaders are a port of `ffx_fsr1.h` (FidelityFX FSR 1.0, MIT licence, Copyright (c) 2021
//! Advanced Micro Devices, Inc.): the 32-bit float paths of `FsrEasuF` and `FsrRcasF`, with the
//! approximate reciprocals kept as AMD wrote them. `XCL_FSR_SHARPNESS` is RCAS's sharpness in
//! stops: 0 is the sharpest, each step halves it (default 0.25).

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// `XCL_PRESENT_UPSCALER=fsr1`, read once.
pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let raw = std::env::var("XCL_PRESENT_UPSCALER").unwrap_or_default();
        match raw.trim().to_ascii_lowercase().as_str() {
            "fsr1" | "fsr" => {
                crate::xlog_info!("present: upscaler FSR 1 (XCL_PRESENT_UPSCALER=fsr1), sharpness {} stops", sharpness());
                true
            }
            "" | "bilinear" | "off" => false,
            other => {
                crate::xlog_warn!("present: XCL_PRESENT_UPSCALER={other} is neither fsr1 nor bilinear; bilinear");
                false
            }
        }
    })
}

/// `XCL_FSR_SHARPNESS`: RCAS sharpness in stops, 0 (sharpest) to 2; default 0.25.
fn sharpness() -> f32 {
    static S: OnceLock<f32> = OnceLock::new();
    *S.get_or_init(|| std::env::var("XCL_FSR_SHARPNESS").ok().and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.25).clamp(0.0, 2.0))
}

const VS: &str = "float4 main(uint id : SV_VertexID) : SV_Position { float2 t = float2((id << 1) & 2, id & 2); return float4(t * float2(2, -2) + float2(-1, 1), 0, 1); }\n";

/// FsrEasuF (ffx_fsr1.h), float path. con0..con3 as FsrEasuCon writes them.
const EASU_PS: &str = r#"
cbuffer C : register(b0) { uint4 con0; uint4 con1; uint4 con2; uint4 con3; };
Texture2D<float4> tex : register(t0);
SamplerState samp : register(s0);

float RcpLo(float a) { return asfloat(0x7ef07ebbu - asuint(a)); }
float RsqLo(float a) { return asfloat(0x5f347d74u - (asuint(a) >> 1)); }
float3 Min3(float3 a, float3 b, float3 c) { return min(a, min(b, c)); }
float3 Max3(float3 a, float3 b, float3 c) { return max(a, max(b, c)); }

void Tap(inout float3 aC, inout float aW, float2 off, float2 dir, float2 len, float lob, float clp, float3 c) {
    float2 v;
    v.x = off.x * dir.x + off.y * dir.y;
    v.y = off.x * (-dir.y) + off.y * dir.x;
    v *= len;
    float d2 = min(v.x * v.x + v.y * v.y, clp);
    float wB = (2.0 / 5.0) * d2 - 1.0;
    float wA = lob * d2 - 1.0;
    wB *= wB;
    wA *= wA;
    wB = (25.0 / 16.0) * wB - (25.0 / 16.0 - 1.0);
    float w = wB * wA;
    aC += c * w;
    aW += w;
}

void Set(inout float2 dir, inout float len, float2 pp, bool biS, bool biT, bool biU, bool biV,
         float lA, float lB, float lC, float lD, float lE) {
    float w = 0.0;
    if (biS) w = (1.0 - pp.x) * (1.0 - pp.y);
    if (biT) w = pp.x * (1.0 - pp.y);
    if (biU) w = (1.0 - pp.x) * pp.y;
    if (biV) w = pp.x * pp.y;
    float dc = lD - lC;
    float cb = lC - lB;
    float lenX = RcpLo(max(abs(dc), abs(cb)));
    float dirX = lD - lB;
    dir.x += dirX * w;
    lenX = saturate(abs(dirX) * lenX);
    lenX *= lenX;
    len += lenX * w;
    float ec = lE - lC;
    float ca = lC - lA;
    float lenY = RcpLo(max(abs(ec), abs(ca)));
    float dirY = lE - lA;
    dir.y += dirY * w;
    lenY = saturate(abs(dirY) * lenY);
    lenY *= lenY;
    len += lenY * w;
}

float4 main(float4 pos : SV_Position) : SV_Target {
    uint2 ip = uint2(pos.xy);
    float2 pp = float2(ip) * asfloat(con0.xy) + asfloat(con0.zw);
    float2 fp = floor(pp);
    pp -= fp;
    float2 p0 = fp * asfloat(con1.xy) + asfloat(con1.zw);
    float2 p1 = p0 + asfloat(con2.xy);
    float2 p2 = p0 + asfloat(con2.zw);
    float2 p3 = p0 + asfloat(con3.xy);
    float4 bczzR = tex.GatherRed(samp, p0), bczzG = tex.GatherGreen(samp, p0), bczzB = tex.GatherBlue(samp, p0);
    float4 ijfeR = tex.GatherRed(samp, p1), ijfeG = tex.GatherGreen(samp, p1), ijfeB = tex.GatherBlue(samp, p1);
    float4 klhgR = tex.GatherRed(samp, p2), klhgG = tex.GatherGreen(samp, p2), klhgB = tex.GatherBlue(samp, p2);
    float4 zzonR = tex.GatherRed(samp, p3), zzonG = tex.GatherGreen(samp, p3), zzonB = tex.GatherBlue(samp, p3);
    float4 bczzL = bczzB * 0.5 + (bczzR * 0.5 + bczzG);
    float4 ijfeL = ijfeB * 0.5 + (ijfeR * 0.5 + ijfeG);
    float4 klhgL = klhgB * 0.5 + (klhgR * 0.5 + klhgG);
    float4 zzonL = zzonB * 0.5 + (zzonR * 0.5 + zzonG);
    float bL = bczzL.x, cL = bczzL.y;
    float iL = ijfeL.x, jL = ijfeL.y, fL = ijfeL.z, eL = ijfeL.w;
    float kL = klhgL.x, lL = klhgL.y, hL = klhgL.z, gL = klhgL.w;
    float oL = zzonL.z, nL = zzonL.w;
    float2 dir = 0;
    float len = 0;
    Set(dir, len, pp, true, false, false, false, bL, eL, fL, gL, jL);
    Set(dir, len, pp, false, true, false, false, cL, fL, gL, hL, kL);
    Set(dir, len, pp, false, false, true, false, fL, iL, jL, kL, nL);
    Set(dir, len, pp, false, false, false, true, gL, jL, kL, lL, oL);
    float2 dir2 = dir * dir;
    float dirR = dir2.x + dir2.y;
    bool zro = dirR < (1.0 / 32768.0);
    dirR = RsqLo(dirR);
    dirR = zro ? 1.0 : dirR;
    dir.x = zro ? 1.0 : dir.x;
    dir *= dirR;
    len = len * 0.5;
    len *= len;
    float stretch = (dir.x * dir.x + dir.y * dir.y) * RcpLo(max(abs(dir.x), abs(dir.y)));
    float2 len2 = float2(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    float lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
    float clp = RcpLo(lob);
    float3 f3 = float3(ijfeR.z, ijfeG.z, ijfeB.z), g3 = float3(klhgR.w, klhgG.w, klhgB.w);
    float3 j3 = float3(ijfeR.y, ijfeG.y, ijfeB.y), k3 = float3(klhgR.x, klhgG.x, klhgB.x);
    float3 min4 = min(Min3(f3, g3, j3), k3);
    float3 max4 = max(Max3(f3, g3, j3), k3);
    float3 aC = 0;
    float aW = 0;
    Tap(aC, aW, float2( 0.0, -1.0) - pp, dir, len2, lob, clp, float3(bczzR.x, bczzG.x, bczzB.x));
    Tap(aC, aW, float2( 1.0, -1.0) - pp, dir, len2, lob, clp, float3(bczzR.y, bczzG.y, bczzB.y));
    Tap(aC, aW, float2(-1.0,  1.0) - pp, dir, len2, lob, clp, float3(ijfeR.x, ijfeG.x, ijfeB.x));
    Tap(aC, aW, float2( 0.0,  1.0) - pp, dir, len2, lob, clp, j3);
    Tap(aC, aW, float2( 0.0,  0.0) - pp, dir, len2, lob, clp, f3);
    Tap(aC, aW, float2(-1.0,  0.0) - pp, dir, len2, lob, clp, float3(ijfeR.w, ijfeG.w, ijfeB.w));
    Tap(aC, aW, float2( 1.0,  1.0) - pp, dir, len2, lob, clp, k3);
    Tap(aC, aW, float2( 2.0,  1.0) - pp, dir, len2, lob, clp, float3(klhgR.y, klhgG.y, klhgB.y));
    Tap(aC, aW, float2( 2.0,  0.0) - pp, dir, len2, lob, clp, float3(klhgR.z, klhgG.z, klhgB.z));
    Tap(aC, aW, float2( 1.0,  0.0) - pp, dir, len2, lob, clp, g3);
    Tap(aC, aW, float2( 1.0,  2.0) - pp, dir, len2, lob, clp, float3(zzonR.z, zzonG.z, zzonB.z));
    Tap(aC, aW, float2( 0.0,  2.0) - pp, dir, len2, lob, clp, float3(zzonR.w, zzonG.w, zzonB.w));
    return float4(min(max4, max(min4, aC * rcp(aW))), 1.0);
}
"#;

/// FsrRcasF (ffx_fsr1.h), float path, without the optional denoise. con0.x: exp2(-sharpness).
const RCAS_PS: &str = r#"
cbuffer C : register(b0) { uint4 con0; uint4 con1; uint4 con2; uint4 con3; };
Texture2D<float4> tex : register(t0);

#define FSR_RCAS_LIMIT (0.25 - (1.0 / 16.0))
float RcpMed(float a) { float b = asfloat(0x7ef19fffu - asuint(a)); return b * (-b * a + 2.0); }
float3 Min3(float3 a, float3 b, float3 c) { return min(a, min(b, c)); }
float3 Max3(float3 a, float3 b, float3 c) { return max(a, max(b, c)); }

float4 main(float4 pos : SV_Position) : SV_Target {
    int2 sp = int2(pos.xy);
    float3 b = tex.Load(int3(sp + int2( 0, -1), 0)).rgb;
    float3 d = tex.Load(int3(sp + int2(-1,  0), 0)).rgb;
    float3 e = tex.Load(int3(sp, 0)).rgb;
    float3 f = tex.Load(int3(sp + int2( 1,  0), 0)).rgb;
    float3 h = tex.Load(int3(sp + int2( 0,  1), 0)).rgb;
    float3 mn4 = min(Min3(b, d, f), h);
    float3 mx4 = max(Max3(b, d, f), h);
    float2 peakC = float2(1.0, -4.0);
    float3 hitMin = min(mn4, e) / (4.0 * mx4 + 1.0e-5);
    float3 hitMax = (peakC.x - max(mx4, e)) / min(4.0 * mn4 + peakC.y, -1.0e-5);
    float3 lobeRGB = max(-hitMin, hitMax);
    float lobe = max(-FSR_RCAS_LIMIT, min(max(lobeRGB.r, max(lobeRGB.g, lobeRGB.b)), 0.0)) * asfloat(con0.x);
    float rcpL = RcpMed(4.0 * lobe + 1.0);
    return float4((lobe * b + lobe * d + lobe * h + lobe * f + e) * rcpL, 1.0);
}
"#;

/// FsrEasuCon: the whole input image scaled over the whole output.
fn easu_constants(in_w: u32, in_h: u32, out_w: u32, out_h: u32) -> [u32; 16] {
    let (iw, ih, ow, oh) = (in_w as f32, in_h as f32, out_w as f32, out_h as f32);
    let b = |f: f32| f.to_bits();
    [
        b(iw / ow), b(ih / oh), b(0.5 * iw / ow - 0.5), b(0.5 * ih / oh - 0.5),
        b(1.0 / iw), b(1.0 / ih), b(1.0 / iw), b(-1.0 / ih),
        b(-1.0 / iw), b(2.0 / ih), b(1.0 / iw), b(2.0 / ih),
        b(0.0), b(4.0 / ih), 0, 0,
    ]
}

/// FsrRcasCon: the sharpness in stops as a linear factor.
fn rcas_constants(stops: f32) -> [u32; 16] {
    let mut c = [0u32; 16];
    c[0] = (-stops).exp2().to_bits();
    c
}

pub(super) struct Fsr1 {
    fmt: DXGI_FORMAT,
    rs: ID3D12RootSignature,
    easu: ID3D12PipelineState,
    rcas: ID3D12PipelineState,
    srvs: ID3D12DescriptorHeap,
    rtvs: ID3D12DescriptorHeap,
    /// the EASU output at the window's size, between passes in PIXEL_SHADER_RESOURCE
    mid: Option<(ID3D12Resource, u32, u32)>,
}

impl Fsr1 {
    pub(super) unsafe fn new(dev: &ID3D12Device, fmt: DXGI_FORMAT) -> Option<Self> {
        let vs = super::real::compile(VS, "vs_5_0");
        let (easu, rcas) = (super::real::compile(EASU_PS, "ps_5_0"), super::real::compile(RCAS_PS, "ps_5_0"));
        if vs.is_empty() || easu.is_empty() || rcas.is_empty() {
            crate::xlog_error!("present: the FSR 1 shaders did not compile; bilinear");
            return None;
        }
        let range = D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV, NumDescriptors: 1, ..Default::default() };
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 16 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: params.len() as u32, pParameters: params.as_ptr(), NumStaticSamplers: 1, pStaticSamplers: &sampler, Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE };
        let mut blob = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).ok()?;
        let blob = blob?;
        let rs: ID3D12RootSignature = dev.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())).ok()?;
        let pso = |ps: &[u8]| -> Option<ID3D12PipelineState> {
            let mut d = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&rs),
                VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs.as_ptr() as _, BytecodeLength: vs.len() },
                PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps.as_ptr() as _, BytecodeLength: ps.len() },
                SampleMask: u32::MAX,
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            d.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
            d.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
            d.RasterizerState.DepthClipEnable = true.into();
            d.RTVFormats[0] = fmt;
            d.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
            dev.CreateGraphicsPipelineState(&d).map_err(|e| crate::xlog_error!("present: FSR 1 pipeline: {e}")).ok()
        };
        let (easu, rcas) = (pso(&easu)?, pso(&rcas)?);
        let srvs = dev
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, NumDescriptors: 2, Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, NodeMask: 0 })
            .ok()?;
        let rtvs = dev.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 2, ..Default::default() }).ok()?;
        crate::xlog_info!("present: FSR 1 ready ({:?})", fmt);
        Some(Self { fmt, rs, easu, rcas, srvs, rtvs, mid: None })
    }

    pub(super) fn format(&self) -> DXGI_FORMAT {
        self.fmt
    }

    /// The intermediate image at (w, h), made again when the window's size changed. A new one
    /// starts in PIXEL_SHADER_RESOURCE, the state the previous one was left in.
    unsafe fn mid(&mut self, dev: &ID3D12Device, w: u32, h: u32) -> Option<ID3D12Resource> {
        if let Some((r, mw, mh)) = &self.mid {
            if (*mw, *mh) == (w, h) {
                return Some(r.clone());
            }
        }
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: w as u64,
            Height: h,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: self.fmt,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let mut r: Option<ID3D12Resource> = None;
        let made = super::title_textures::own_work(|| {
            dev.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                None,
                &mut r,
            )
        });
        if let Err(e) = made {
            crate::xlog_error!("present: FSR 1 intermediate image {w}x{h}: {e}");
            return None;
        }
        let r = r?;
        self.mid = Some((r.clone(), w, h));
        Some(r)
    }

    /// Records both passes on `list`: `src` (in COMMON, `in_w`x`in_h`) upscaled into `bb` (in
    /// PRESENT, `out_w`x`out_h`). Both are left in the state they came in. False: nothing recorded
    /// (no intermediate image), and the caller copies as before.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn record(&mut self, dev: &ID3D12Device, list: &ID3D12GraphicsCommandList, src: &ID3D12Resource, in_w: u32, in_h: u32, bb: &ID3D12Resource, out_w: u32, out_h: u32) -> bool {
        let Some(mid) = self.mid(dev, out_w, out_h) else { return false };
        let step = dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let rstep = dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
        let (cpu, gpu) = (self.srvs.GetCPUDescriptorHandleForHeapStart(), self.srvs.GetGPUDescriptorHandleForHeapStart());
        let srv = |r: &ID3D12Resource, k: usize| {
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: self.fmt,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
            };
            dev.CreateShaderResourceView(r, Some(&view), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu.ptr + k * step });
        };
        srv(src, 0);
        srv(&mid, 1);
        let rtv0 = self.rtvs.GetCPUDescriptorHandleForHeapStart();
        let rtv1 = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: rtv0.ptr + rstep };
        dev.CreateRenderTargetView(&mid, None, rtv0);
        dev.CreateRenderTargetView(bb, None, rtv1);
        // (the RTV hook keeps a reference to what a handle names: none on our own images)
        super::present::note_rtv(rtv0.ptr, std::ptr::null_mut());
        super::present::note_rtv(rtv1.ptr, std::ptr::null_mut());

        let t = |r: &ID3D12Resource, a, b| super::present::barrier(r, a, b);
        list.SetGraphicsRootSignature(&self.rs);
        list.SetDescriptorHeaps(&[Some(self.srvs.clone())]);
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list.RSSetViewports(&[D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: out_w as f32, Height: out_h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]);
        list.RSSetScissorRects(&[windows::Win32::Foundation::RECT { left: 0, top: 0, right: out_w as i32, bottom: out_h as i32 }]);

        // EASU: src -> mid
        list.ResourceBarrier(&[
            t(src, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
            t(&mid, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET),
        ]);
        list.OMSetRenderTargets(1, Some(&rtv0), false, None);
        list.SetPipelineState(&self.easu);
        let easu = easu_constants(in_w, in_h, out_w, out_h);
        list.SetGraphicsRoot32BitConstants(0, 16, easu.as_ptr() as *const c_void, 0);
        list.SetGraphicsRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu.ptr });
        list.DrawInstanced(3, 1, 0, 0);

        // RCAS: mid -> back buffer
        list.ResourceBarrier(&[
            t(&mid, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
            t(bb, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET),
        ]);
        list.OMSetRenderTargets(1, Some(&rtv1), false, None);
        list.SetPipelineState(&self.rcas);
        let rcas = rcas_constants(sharpness());
        list.SetGraphicsRoot32BitConstants(0, 16, rcas.as_ptr() as *const c_void, 0);
        list.SetGraphicsRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu.ptr + step as u64 });
        list.DrawInstanced(3, 1, 0, 0);

        list.ResourceBarrier(&[
            t(bb, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT),
            t(src, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COMMON),
        ]);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easu_constants_match_fsr_easu_con() {
        // 1280x720 into 2560x1440: half a source pixel per output pixel
        let c = easu_constants(1280, 720, 2560, 1440);
        let f = |i: usize| f32::from_bits(c[i]);
        assert_eq!(f(0), 0.5);
        assert_eq!(f(1), 0.5);
        assert_eq!(f(2), -0.25);
        assert_eq!(f(3), -0.25);
        assert_eq!(f(4), 1.0 / 1280.0);
        assert_eq!(f(7), -1.0 / 720.0);
        assert_eq!(f(8), -1.0 / 1280.0);
        assert_eq!(f(9), 2.0 / 720.0);
        assert_eq!(f(13), 4.0 / 720.0);
        assert_eq!((c[14], c[15]), (0, 0));
    }

    #[test]
    fn shaders_compile() {
        assert!(!super::super::real::compile(VS, "vs_5_0").is_empty(), "vertex shader");
        assert!(!super::super::real::compile(EASU_PS, "ps_5_0").is_empty(), "EASU");
        assert!(!super::super::real::compile(RCAS_PS, "ps_5_0").is_empty(), "RCAS");
    }

    /// Both passes on the GPU with the debug layer: a 64x36 image (left half black, right half
    /// (64,128,192)) upscaled to 128x72. The debug layer must report no error, and the output must
    /// keep both colours away from the edge between them.
    #[test]
    fn gpu_upscale_keeps_flat_colours() {
        use windows::core::Interface;
        unsafe {
            let mut debug: Option<ID3D12Debug> = None;
            if D3D12GetDebugInterface(&mut debug).is_ok() {
                if let Some(d) = &debug {
                    d.EnableDebugLayer();
                }
            }
            let mut dev: Option<ID3D12Device> = None;
            if let Err(e) = D3D12CreateDevice(None, windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0, &mut dev) {
                println!("SKIPPED gpu_upscale_keeps_flat_colours: no D3D12 device ({e})");
                return;
            }
            let dev = dev.unwrap();
            let fmt = DXGI_FORMAT_R8G8B8A8_UNORM;
            let (iw, ih, ow, oh) = (64u32, 36u32, 128u32, 72u32);
            let tex = |w: u32, h: u32, flags| D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D, Width: w as u64, Height: h, DepthOrArraySize: 1, MipLevels: 1,
                Format: fmt, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN, Flags: flags, ..Default::default()
            };
            let buf = |size: u64| D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER, Width: size, Height: 1, DepthOrArraySize: 1, MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ..Default::default()
            };
            let make = |heap, desc: &D3D12_RESOURCE_DESC, state| {
                let mut r: Option<ID3D12Resource> = None;
                dev.CreateCommittedResource(&D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() }, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut r).unwrap();
                r.unwrap()
            };
            let src = make(D3D12_HEAP_TYPE_DEFAULT, &tex(iw, ih, D3D12_RESOURCE_FLAG_NONE), D3D12_RESOURCE_STATE_COMMON);
            let bb = make(D3D12_HEAP_TYPE_DEFAULT, &tex(ow, oh, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET), D3D12_RESOURCE_STATE_COMMON);
            let (in_pitch, out_pitch) = (256u32, 512u32); // 64*4 and 128*4, both 256-aligned
            let upload = make(D3D12_HEAP_TYPE_UPLOAD, &buf((in_pitch * ih) as u64), D3D12_RESOURCE_STATE_GENERIC_READ);
            let readback = make(D3D12_HEAP_TYPE_READBACK, &buf((out_pitch * oh) as u64), D3D12_RESOURCE_STATE_COPY_DEST);
            let mut p = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut p)).unwrap();
            let px = std::slice::from_raw_parts_mut(p as *mut u8, (in_pitch * ih) as usize);
            for y in 0..ih as usize {
                for x in 0..iw as usize {
                    let o = y * in_pitch as usize + x * 4;
                    let c: [u8; 4] = if x < iw as usize / 2 { [0, 0, 0, 255] } else { [64, 128, 192, 255] };
                    px[o..o + 4].copy_from_slice(&c);
                }
            }
            upload.Unmap(0, None);

            let queue: ID3D12CommandQueue = dev.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).unwrap();
            let alloc: ID3D12CommandAllocator = dev.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList = dev.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None).unwrap();
            let footprint = |r: &ID3D12Resource, w: u32, h: u32, pitch: u32| D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(r),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: 0, Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: fmt, Width: w, Height: h, Depth: 1, RowPitch: pitch } } },
            };
            let sub = |r: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(r),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let t = |r: &ID3D12Resource, a, b| super::super::present::barrier(r, a, b);
            list.ResourceBarrier(&[t(&src, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST)]);
            list.CopyTextureRegion(&sub(&src), 0, 0, 0, &footprint(&upload, iw, ih, in_pitch), None);
            list.ResourceBarrier(&[t(&src, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON)]);

            let mut fsr = Fsr1::new(&dev, fmt).expect("FSR 1 pipelines");
            assert!(fsr.record(&dev, &list, &src, iw, ih, &bb, ow, oh), "record");

            list.ResourceBarrier(&[t(&bb, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.CopyTextureRegion(&footprint(&readback, ow, oh, out_pitch), 0, 0, 0, &sub(&bb), None);
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            let fence: ID3D12Fence = dev.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            let start = std::time::Instant::now();
            while fence.GetCompletedValue() < 1 {
                assert!(start.elapsed().as_secs() < 10, "the GPU did not finish (device removed: {:?})", dev.GetDeviceRemovedReason());
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            dev.GetDeviceRemovedReason().expect("device removed");

            if let Ok(info) = dev.cast::<ID3D12InfoQueue>() {
                let mut errors = Vec::new();
                for i in 0..info.GetNumStoredMessages() {
                    let mut len = 0usize;
                    let _ = info.GetMessage(i, None, &mut len);
                    let mut bytes = vec![0u8; len];
                    let m = bytes.as_mut_ptr() as *mut D3D12_MESSAGE;
                    if info.GetMessage(i, Some(m), &mut len).is_ok() && (*m).Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0 {
                        errors.push(std::ffi::CStr::from_ptr((*m).pDescription as *const _).to_string_lossy().into_owned());
                    }
                }
                assert!(errors.is_empty(), "debug layer errors:\n{}", errors.join("\n"));
            } else {
                println!("(no debug layer here: only the pixels are checked)");
            }

            let mut p = std::ptr::null_mut();
            readback.Map(0, None, Some(&mut p)).unwrap();
            let out = std::slice::from_raw_parts(p as *const u8, (out_pitch * oh) as usize);
            let at = |x: usize, y: usize| { let o = y * out_pitch as usize + x * 4; [out[o], out[o + 1], out[o + 2]] };
            let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(&x, y)| (x as i32 - y as i32).abs() <= 3);
            for y in [2usize, 36, 69] {
                for x in [2usize, 20, 50] {
                    assert!(near(at(x, y), [0, 0, 0]), "left at ({x},{y}) is {:?}", at(x, y));
                }
                for x in [77usize, 100, 125] {
                    assert!(near(at(x, y), [64, 128, 192]), "right at ({x},{y}) is {:?}", at(x, y));
                }
            }
            readback.Unmap(0, None);
        }
    }

    #[test]
    fn rcas_sharpness_is_in_stops() {
        assert_eq!(f32::from_bits(rcas_constants(0.0)[0]), 1.0);
        assert_eq!(f32::from_bits(rcas_constants(1.0)[0]), 0.5);
        assert_eq!(f32::from_bits(rcas_constants(2.0)[0]), 0.25);
    }
}
