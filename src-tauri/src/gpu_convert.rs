//! Colour conversion on the graphics card ("Convert on the graphics card"
//! in Settings): the captured BGRA picture is scaled and turned into NV12
//! by the GPU's video processor, so the processor only copies 1.5 bytes a
//! pixel out of video memory instead of 4 and does no conversion. That
//! leaves it free on slow PCs, where the conversion can cost frames.
//!
//! Anything that fails here makes `mf_writer::FrameReader` go back to the
//! usual conversion on the processor for the rest of the recording.

use windows::core::Interface;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor,
    ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_TEX2D_VPIV,
    D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_OPTIMAL_QUALITY, D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC};

use crate::nv12::Matrix;

/// The video processor and its pictures for one input and output size.
pub struct GpuConvert {
    sizes: (u32, u32, u32, u32),
    device: ID3D11Device,
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    processor: ID3D11VideoProcessor,
    input: ID3D11Texture2D,
    input_view: ID3D11VideoProcessorInputView,
    output: ID3D11Texture2D,
    output_view: ID3D11VideoProcessorOutputView,
    staging: ID3D11Texture2D,
}

unsafe impl Send for GpuConvert {}

fn texture(device: &ID3D11Device, w: u32, h: u32, format: DXGI_FORMAT, staging: bool, bind: u32) -> windows::core::Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: if staging { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
        BindFlags: if staging { 0 } else { bind },
        CPUAccessFlags: if staging { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
        MiscFlags: 0,
    };
    let mut tex = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex))? };
    tex.ok_or_else(windows::core::Error::empty)
}

/// The colour space bits: bit 1 RGB range (0 full), bit 2 BT.709, bits 4-5
/// nominal range (1: 16-235).
fn colour_space(bt709: bool, limited: bool) -> D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: ((bt709 as u32) << 2) | (if limited { 1 << 4 } else { 0 }) }
}

impl GpuConvert {
    /// For BGRA pictures of `in_w × in_h` made into `out_w × out_h` NV12.
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext, in_w: u32, in_h: u32, out_w: u32, out_h: u32) -> Result<Self, String> {
        let r = (|| -> windows::core::Result<Self> {
            let video: ID3D11VideoDevice = device.cast()?;
            let vctx: ID3D11VideoContext = context.cast()?;
            let rate = DXGI_RATIONAL { Numerator: 0, Denominator: 0 };
            let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: in_w,
                InputHeight: in_h,
                OutputFrameRate: rate,
                OutputWidth: out_w,
                OutputHeight: out_h,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
            };
            let enumerator: ID3D11VideoProcessorEnumerator = unsafe { video.CreateVideoProcessorEnumerator(&desc)? };
            let processor = unsafe { video.CreateVideoProcessor(&enumerator, 0)? };
            let bind = (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32;
            let input = texture(device, in_w, in_h, DXGI_FORMAT_B8G8R8A8_UNORM, false, bind)?;
            let output = texture(device, out_w, out_h, DXGI_FORMAT_NV12, false, D3D11_BIND_RENDER_TARGET.0 as u32)?;
            let staging = texture(device, out_w, out_h, DXGI_FORMAT_NV12, true, 0)?;
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
            };
            let mut input_view = None;
            unsafe { video.CreateVideoProcessorInputView(&input, &enumerator, &in_desc, Some(&mut input_view))? };
            let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
            };
            let mut output_view = None;
            unsafe { video.CreateVideoProcessorOutputView(&output, &enumerator, &out_desc, Some(&mut output_view))? };
            let bt709 = matches!(Matrix::for_height(out_h), Matrix::Bt709);
            unsafe {
                vctx.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
                vctx.VideoProcessorSetStreamColorSpace(&processor, 0, &colour_space(false, false));
                vctx.VideoProcessorSetOutputColorSpace(&processor, &colour_space(bt709, true));
                let src = RECT { left: 0, top: 0, right: in_w as i32, bottom: in_h as i32 };
                let dst = RECT { left: 0, top: 0, right: out_w as i32, bottom: out_h as i32 };
                vctx.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&src));
                vctx.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&dst));
                vctx.VideoProcessorSetOutputTargetRect(&processor, true, Some(&dst));
            }
            Ok(GpuConvert {
                sizes: (in_w, in_h, out_w, out_h),
                device: device.clone(),
                video,
                context: vctx,
                processor,
                input,
                input_view: input_view.ok_or_else(windows::core::Error::empty)?,
                output,
                output_view: output_view.ok_or_else(windows::core::Error::empty)?,
                staging,
            })
        })();
        r.map_err(|e| e.to_string())
    }

    /// True if made for these sizes on this device.
    pub fn fits(&self, device: &ID3D11Device, sizes: (u32, u32, u32, u32)) -> bool {
        self.sizes == sizes && self.device.as_raw() == device.as_raw()
    }

    /// Converts the part `copy` of `texture` into NV12 written to `dst`
    /// (`out_w × out_h`, luma then interleaved chroma).
    pub fn convert(&self, context: &ID3D11DeviceContext, texture: &ID3D11Texture2D, copy: D3D11_BOX, dst: &mut [u8]) -> Result<(), String> {
        let (_, _, w, h) = self.sizes;
        let (w, h) = (w as usize, h as usize);
        if dst.len() < w * h * 3 / 2 {
            return Err("frame buffer too small".into());
        }
        let _ = &self.video;
        unsafe {
            context.CopySubresourceRegion(&self.input, 0, 0, 0, 0, texture, 0, Some(&copy));
            let stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(self.input_view.clone())),
                ..Default::default()
            };
            let mut streams = [stream];
            let blt = self.context.VideoProcessorBlt(&self.processor, &self.output_view, 0, &streams);
            // The stream held a reference to the input view: let it go.
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
            blt.map_err(|e| format!("video processor: {e}"))?;
            context.CopyResource(&self.staging, &self.output);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(|e| format!("read back: {e}"))?;
            let pitch = mapped.RowPitch as usize;
            let src = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * h + pitch * h / 2);
            let (dy, duv) = dst.split_at_mut(w * h);
            for y in 0..h {
                dy[y * w..(y + 1) * w].copy_from_slice(&src[y * pitch..y * pitch + w]);
            }
            let uv = &src[pitch * h..];
            for y in 0..h / 2 {
                duv[y * w..(y + 1) * w].copy_from_slice(&uv[y * pitch..y * pitch + w]);
            }
            context.Unmap(&self.staging, 0);
        }
        Ok(())
    }
}
