//! Negotiates capture and encoder memory without mapping native video buffers.
use anyhow::{ensure, Context, Result};
use gst::prelude::*;
use gst_video::{VideoColorimetry, VideoTransferFunction};

use crate::pipeline::{chain, element, filter, has};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Memory {
    System,
    DmaBuf,
    D3d11,
    D3d12,
    Va,
    Cuda,
    Gl,
}

impl Memory {
    fn feature(self) -> &'static str {
        match self {
            Self::System => "memory:SystemMemory",
            Self::DmaBuf => "memory:DMABuf",
            Self::D3d11 => "memory:D3D11Memory",
            Self::D3d12 => "memory:D3D12Memory",
            Self::Va => "memory:VAMemory",
            Self::Cuda => "memory:CUDAMemory",
            Self::Gl => "memory:GLMemory",
        }
    }

    fn caps(self) -> gst::caps::Builder<gst::caps::HasFeatures> {
        gst::Caps::builder("video/x-raw").features([self.feature()])
    }

    pub fn of(caps: &gst::CapsRef) -> Self {
        let Some(features) = caps.features(0) else {
            return Self::System;
        };
        [Self::DmaBuf, Self::D3d11, Self::D3d12, Self::Va, Self::Cuda, Self::Gl]
            .into_iter()
            .find(|memory| features.contains(memory.feature()))
            .unwrap_or(Self::System)
    }

    fn d3d(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::D3d11 => Some(("d3d11convert", "d3d11download")),
            Self::D3d12 => Some(("d3d12convert", "d3d12download")),
            _ => None,
        }
    }
}

pub(crate) fn capture_caps(source: &gst::Element, portal: bool, native: bool) -> gst::Caps {
    let gpu = native
        .then(|| {
            let name = source.factory().map(|factory| factory.name());
            match name.as_deref() {
                Some("d3d11screencapturesrc") => Some(Memory::D3d11),
                Some("d3d12screencapturesrc") => Some(Memory::D3d12),
                Some("pipewiresrc") if has("vapostproc") || has("glupload") => Some(Memory::DmaBuf),
                _ => None,
            }
        })
        .flatten();
    let mut caps = gst::Caps::new_empty();
    for memory in gpu.into_iter().chain([Memory::System]) {
        let mut builder = memory.caps();
        if portal {
            // Some compositors omit the pixel aspect ratio. Constrain it without stripping
            // the DRM modifier or forcing PipeWire to use a shared-memory buffer.
            builder = builder.field("pixel-aspect-ratio", gst::Fraction::new(1, 1));
        }
        if memory == Memory::DmaBuf {
            builder = builder.field("format", "DMA_DRM");
        } else if source
            .factory()
            .is_some_and(|factory| factory.name() == "d3d12screencapturesrc")
        {
            // The source tone maps HDR to SDR for its 8-bit BGRA output.
            builder = builder.field("format", "BGRA");
        }
        caps.make_mut().append(builder.build());
    }
    caps
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Geometry {
    pub width: i32,
    pub height: i32,
}

impl Geometry {
    pub fn of(caps: &gst::CapsRef) -> Result<Self> {
        let structure = caps.structure(0).context("Missing capture format")?;
        let width = structure.get("width")?;
        let height = structure.get("height")?;
        ensure!(width > 0 && height > 0, "Invalid screen dimensions");
        Ok(Self { width, height })
    }

    pub fn fit(self, max_width: i32, max_height: i32) -> Self {
        let mut width = i64::from(self.width);
        let mut height = i64::from(self.height);
        if width > i64::from(max_width) {
            height = height * i64::from(max_width) / width;
            width = i64::from(max_width);
        }
        if height > i64::from(max_height) {
            width = width * i64::from(max_height) / height;
            height = i64::from(max_height);
        }
        Self {
            width: ((width as i32) & !1).max(2),
            height: ((height as i32) & !1).max(2),
        }
    }
}

pub(crate) fn hdr(caps: &gst::CapsRef) -> bool {
    caps.structure(0)
        .and_then(|s| s.get::<&str>("colorimetry").ok())
        .and_then(|color| color.parse::<VideoColorimetry>().ok())
        .is_some_and(|color| {
            matches!(
                color.transfer(),
                VideoTransferFunction::Smpte2084 | VideoTransferFunction::AribStdB67
            )
        })
}

fn raw(memory: Memory, size: Geometry, format: &str, sdr: bool) -> gst::Caps {
    let caps = memory
        .caps()
        .field("format", format)
        .field("width", size.width)
        .field("height", size.height)
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1));
    let caps = if memory == Memory::Gl {
        caps.field("texture-target", "2D")
    } else {
        caps
    };
    let caps = if sdr { caps.field("colorimetry", "bt709") } else { caps };
    caps.build()
}

fn sink_accepts(encoder: &gst::Element, caps: &gst::Caps) -> bool {
    encoder
        .static_pad("sink")
        .is_some_and(|pad| pad.pad_template_caps().can_intersect(caps))
}

fn va_processor(encoder: Option<&gst::Element>) -> String {
    // The VA plugin registers device-specific encoders and processors with the same
    // render-node prefix. Using the pair avoids uploading to a different adapter.
    encoder
        .and_then(|encoder| encoder.factory())
        .map(|factory| factory.name())
        .and_then(|name| {
            let rest = name.strip_prefix("varenderD")?;
            let len = rest.bytes().take_while(u8::is_ascii_digit).count();
            (len > 0).then(|| format!("varenderD{}postproc", &rest[..len]))
        })
        .unwrap_or_else(|| "vapostproc".into())
}

#[derive(Clone, Debug)]
pub(crate) enum Path {
    Direct,
    D3d { memory: Memory, output: Memory },
    Va { processor: String, download: bool },
    Cuda,
    Gl { download: bool },
    Cpu,
}

impl Path {
    pub fn uses_gpu(&self) -> bool {
        !matches!(self, Self::Cpu)
    }

    pub fn native_output(&self) -> bool {
        matches!(
            self,
            Self::Direct | Self::Cuda | Self::Va { download: false, .. } | Self::Gl { download: false }
        ) || matches!(self, Self::D3d { output, .. } if *output != Memory::System)
    }
}

/// Tries actual sink templates and runs a frame through the graph before publishing a producer.
/// A factory being installed does not imply that its driver can import the selected source.
pub(crate) fn paths(input: &gst::Caps, encoder: &gst::Element, size: Geometry) -> Vec<Path> {
    let memory = Memory::of(input);
    let hdr = hdr(input);
    let accepts = |memory, format| sink_accepts(encoder, &raw(memory, size, format, hdr));
    let mut result = Vec::new();
    if let Some((convert, download)) = memory.d3d() {
        if has(convert) {
            if accepts(memory, "NV12") {
                result.push(Path::D3d { memory, output: memory });
            }
            let (peer, transfer) = if memory == Memory::D3d12 {
                (Memory::D3d11, "d3d12download")
            } else {
                (Memory::D3d12, "d3d12upload")
            };
            if has(transfer) && accepts(peer, "NV12") {
                result.push(Path::D3d { memory, output: peer });
            }
            if has(download) && (accepts(Memory::System, "NV12") || accepts(Memory::System, "I420")) {
                result.push(Path::D3d {
                    memory,
                    output: Memory::System,
                });
            }
        }
        return result;
    }

    if matches!(memory, Memory::System | Memory::DmaBuf) {
        if memory == Memory::System
            && cfg!(target_os = "macos")
            && !hdr
            && encoder
                .factory()
                .is_some_and(|factory| factory.name().starts_with("vtenc") || factory.name().starts_with("vth264enc"))
            && Geometry::of(input).is_ok_and(|source| source.width == size.width && source.height == size.height)
            && input.structure(0).and_then(|s| s.get::<&str>("format").ok()) == Some("NV12")
            && sink_accepts(encoder, input)
        {
            result.push(Path::Direct);
        }
        let processor = va_processor(Some(encoder));
        if has(&processor) {
            if accepts(Memory::Va, "NV12") {
                result.push(Path::Va {
                    processor: processor.clone(),
                    download: false,
                });
            }
            if memory == Memory::DmaBuf && accepts(Memory::System, "NV12") {
                result.push(Path::Va {
                    processor,
                    download: true,
                });
            }
        }
        if !hdr && ["glupload", "glcolorconvert", "glcolorscale"].into_iter().all(has) && memory == Memory::DmaBuf {
            if accepts(Memory::Gl, "RGBA") {
                result.push(Path::Gl { download: false });
            }
            if has("gldownload") && (accepts(Memory::System, "I420") || accepts(Memory::System, "NV12")) {
                result.push(Path::Gl { download: true });
            }
        }
        if memory == Memory::System {
            if !hdr && accepts(Memory::Cuda, "NV12") && ["cudaupload", "cudaconvertscale"].into_iter().all(has) {
                result.push(Path::Cuda);
            }
            if accepts(Memory::System, "I420") || accepts(Memory::System, "NV12") {
                result.push(Path::Cpu);
            }
        }
    }
    result
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn preview_paths(input: &gst::Caps) -> Vec<Path> {
    let memory = Memory::of(input);
    if memory == Memory::System {
        return vec![Path::Cpu];
    }
    if memory.d3d().is_some() {
        return vec![Path::D3d {
            memory,
            output: Memory::System,
        }];
    }
    if memory != Memory::DmaBuf {
        return Vec::new();
    }
    let mut paths = Vec::new();
    if has("vapostproc") {
        paths.push(Path::Va {
            processor: "vapostproc".into(),
            download: true,
        });
    }
    if !hdr(input)
        && ["glupload", "glcolorconvert", "glcolorscale", "gldownload"]
            .into_iter()
            .all(has)
    {
        paths.push(Path::Gl { download: true });
    }
    paths
}

pub(crate) fn prepare(
    bin: &impl IsA<gst::Bin>,
    upstream: &gst::Element,
    path: &Path,
    input: &gst::Caps,
    size: Geometry,
    output: &str,
) -> Result<gst::Element> {
    let hdr = hdr(input);
    let mut elements = Vec::new();
    match path {
        Path::Direct => return Ok(upstream.clone()),
        Path::D3d {
            memory,
            output: destination,
        } => {
            let (convert, readback) = memory.d3d().context("Invalid Direct3D capture memory")?;
            let scale = element(convert)?;
            if hdr {
                scale.set_property_from_str("gamma-mode", "remap");
                scale.set_property_from_str("primaries-mode", "fast");
            }
            // Scale before the staging download so a preview never transfers a desktop-size frame.
            let gpu_format = if output == "I420" { "NV12" } else { output };
            elements.extend([scale, filter(&raw(*memory, size, gpu_format, hdr))?]);
            if memory != destination {
                let transfer = if *destination == Memory::D3d12 {
                    "d3d12upload"
                } else {
                    readback
                };
                elements.extend([element(transfer)?, filter(&raw(*destination, size, gpu_format, hdr))?]);
                if gpu_format != output {
                    elements.extend([element("videoconvert")?, filter(&raw(*destination, size, output, hdr))?]);
                }
            }
        }
        Path::Va { processor, download } => {
            let scale = element(processor)?;
            if hdr {
                ensure!(
                    scale.find_property("hdr-tone-mapping").is_some(),
                    "The VA driver has no HDR conversion"
                );
                scale.set_property("hdr-tone-mapping", true);
            }
            let memory = if *download { Memory::System } else { Memory::Va };
            elements.extend([scale, filter(&raw(memory, size, output, hdr))?]);
        }
        Path::Cuda => {
            elements.extend([
                element("cudaupload")?,
                element("cudaconvertscale")?,
                filter(&raw(Memory::Cuda, size, output, false))?,
            ]);
        }
        Path::Gl { download } => {
            elements.extend([
                element("glupload")?,
                element("glcolorconvert")?,
                element("glcolorscale")?,
                filter(&raw(Memory::Gl, size, "RGBA", false))?,
            ]);
            if *download {
                elements.extend([
                    element("gldownload")?,
                    filter(&raw(Memory::System, size, "RGBA", false))?,
                ]);
                if output != "RGBA" {
                    elements.extend([
                        element("videoconvert")?,
                        filter(&raw(Memory::System, size, output, false))?,
                    ]);
                }
            }
        }
        Path::Cpu => {
            let scale = element("videoconvertscale")?;
            if hdr {
                scale.set_property_from_str("gamma-mode", "remap");
                scale.set_property_from_str("primaries-mode", "fast");
            }
            elements.extend([scale, filter(&raw(Memory::System, size, output, hdr))?]);
        }
    }
    let chain_elements: Vec<_> = elements.iter().collect();
    chain(bin, &chain_elements)?;
    upstream.link(&elements[0])?;
    Ok(elements.pop().expect("at least one filter"))
}

pub(crate) fn encoder_format(path: &Path, encoder: &gst::Element, size: Geometry, hdr: bool) -> &'static str {
    match path {
        Path::Gl { download: false } => "RGBA",
        Path::Direct | Path::Cuda | Path::Va { .. } => "NV12",
        Path::D3d { output, .. } if *output != Memory::System => "NV12",
        _ if sink_accepts(encoder, &raw(Memory::System, size, "NV12", hdr)) => "NV12",
        _ => "I420",
    }
}
