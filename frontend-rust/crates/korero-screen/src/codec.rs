use anyhow::{ensure, Context, Result};
use gst::prelude::*;

use crate::pipeline::{chain, element, filter, has, queue};
use crate::signaling::{Capabilities, CodecCapability, Feedback};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Vp8,
}

impl Codec {
    fn mime(self) -> &'static str {
        match self {
            Self::H264 => "video/H264",
            Self::Vp8 => "video/VP8",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AudioOptions {
    pub bitrate: u32,
    pub volume: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Limit for the output height. None uses the source resolution.
    pub height: Option<u32>,
    pub fps: u32,
    /// Target in bits per second.
    pub bitrate: u32,
    pub codec: Codec,
    pub audio: Option<AudioOptions>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            height: Some(1080),
            fps: 30,
            bitrate: 6_000_000,
            codec: Codec::H264,
            audio: None,
        }
    }
}

impl Options {
    pub(crate) fn validate(self) -> Result<()> {
        ensure!(
            self.height.is_none_or(|height| (2..=4320).contains(&height)),
            "Invalid screen-share resolution"
        );
        ensure!((1..=60).contains(&self.fps), "Frame rate must be between 1 and 60 FPS");
        ensure!(
            (500_000..=12_000_000).contains(&self.bitrate),
            "Video bitrate must be between 500 and 12000 kbps"
        );
        if let Some(audio) = self.audio {
            ensure!(
                (64_000..=320_000).contains(&audio.bitrate) && audio.volume <= 100,
                "Invalid screen-share audio settings"
            );
        }
        Ok(())
    }
}

pub(crate) struct Encoder<'a> {
    pub name: &'static str,
    pub codec: Codec,
    pub capability: &'a CodecCapability,
    pub hardware: bool,
}

pub(crate) fn encoders(caps: &Capabilities, preferred: Codec) -> Vec<Encoder<'_>> {
    let h264 = [
        ("vth264enc_hw", true),
        ("nvh264enc", true),
        ("qsvh264enc", true),
        ("amfh264enc", true),
        ("mfh264enc", true),
        ("vah264enc", true),
        ("vah264lpenc", true),
        ("vaapih264enc", true),
        ("x264enc", false),
        ("openh264enc", false),
        ("vth264enc", false),
    ];
    let vp8 = [("vavp8enc", true), ("vaapivp8enc", true), ("vp8enc", false)];
    let other = if preferred == Codec::H264 {
        Codec::Vp8
    } else {
        Codec::H264
    };
    let mut selected = Vec::new();
    for codec in [preferred, other] {
        let Some(capability) = caps.codecs.iter().find(|entry| {
            entry.codec.mime_type.eq_ignore_ascii_case(codec.mime())
                && (codec != Codec::H264
                    || entry
                        .codec
                        .parameters
                        .get("packetization-mode")
                        .is_some_and(|mode| mode == 1))
        }) else {
            continue;
        };
        let candidates: &[_] = if codec == Codec::H264 { &h264 } else { &vp8 };
        selected.extend(
            candidates
                .iter()
                .filter(|(name, _)| has(name))
                .map(|&(name, hardware)| Encoder {
                    name,
                    codec,
                    capability,
                    hardware,
                }),
        );
    }
    selected
}

pub(crate) struct Track {
    pub kind: &'static str,
    pub codec: CodecCapability,
    pub ssrc: u32,
    pub bitrate: u32,
    pub output: gst::Element,
}

fn ssrc() -> u32 {
    loop {
        let value = uuid::Uuid::new_v4().as_u128() as u32;
        if value != 0 && value != u32::MAX {
            return value;
        }
    }
}

pub(crate) fn video(
    bin: &gst::Pipeline,
    source: &gst_app::AppSrc,
    encoder: &Encoder<'_>,
    options: Options,
    info: &gst_video::VideoInfo,
) -> Result<Track> {
    let (width, height) = dimensions(info.width(), info.height(), options.height);
    let rate = gst::ElementFactory::make("videorate")
        .property("drop-only", true)
        .property("max-rate", options.fps as i32)
        .build()?;
    let caps = gst::Caps::builder("video/x-raw")
        .field("width", width as i32)
        .field("height", height as i32)
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .field(
            "framerate",
            gst::FractionRange::new(gst::Fraction::new(0, 1), gst::Fraction::new(options.fps as i32, 1)),
        )
        .build();
    let size = filter(&caps)?;
    let encoder_element = element(encoder.name)?;
    configure(&encoder_element, encoder.name, options)?;
    let ssrc = ssrc();
    let mut codec = encoder.capability.clone();
    codec.codec.rtcp_feedback = vec![Feedback {
        kind: "nack".into(),
        parameter: "pli".into(),
    }];
    let output = match encoder.codec {
        Codec::H264 => gst::ElementFactory::make("rtph264pay").property("config-interval", -1_i32),
        Codec::Vp8 => gst::ElementFactory::make("rtpvp8pay").property_from_str("picture-id-mode", "15-bit"),
    }
    .property("pt", u32::from(codec.preferred_payload_type))
    .property("ssrc", ssrc)
    .build()?;
    let convert = element("videoconvertscale")?;
    chain(bin, &[source.upcast_ref(), &rate, &convert, &size, &encoder_element])?;
    match encoder.codec {
        Codec::Vp8 => {
            bin.add(&output)?;
            encoder_element.link(&output)?;
        }
        Codec::H264 => {
            let parser = element("h264parse")?;
            let h264 = filter(
                &gst::Caps::builder("video/x-h264")
                    .field("profile", "constrained-baseline")
                    .field("alignment", "au")
                    .build(),
            )?;
            chain(bin, &[&parser, &h264, &output])?;
            encoder_element.link(&parser)?;
        }
    }
    Ok(Track {
        kind: "video",
        codec,
        ssrc,
        bitrate: options.bitrate,
        output,
    })
}

fn dimensions(width: u32, height: u32, limit: Option<u32>) -> (u32, u32) {
    let target = height.min(limit.unwrap_or(height));
    let scaled = u64::from(width) * u64::from(target) / u64::from(height);
    ((scaled as u32 & !1).max(2), (target & !1).max(2))
}

fn configure(encoder: &gst::Element, name: &str, options: Options) -> Result<()> {
    let kbps = (options.bitrate / 1000).to_string();
    let bps = options.bitrate.to_string();
    let gop = options.fps.to_string();
    let properties: &[(&str, &str)] = match name {
        "vp8enc" => &[
            ("deadline", "1"),
            ("cpu-used", "8"),
            ("lag-in-frames", "0"),
            ("end-usage", "cbr"),
            ("target-bitrate", &bps),
            ("keyframe-max-dist", &gop),
            ("threads", "4"),
        ],
        "x264enc" => &[
            ("tune", "zerolatency"),
            ("speed-preset", "ultrafast"),
            ("key-int-max", &gop),
            ("bitrate", &kbps),
            ("vbv-buf-capacity", "150"),
        ],
        "openh264enc" => &[
            ("bitrate", &bps),
            ("max-bitrate", &bps),
            ("rate-control", "bitrate"),
            ("gop-size", &gop),
        ],
        "vth264enc" | "vth264enc_hw" => &[
            ("bitrate", &kbps),
            ("realtime", "true"),
            ("allow-frame-reordering", "false"),
            ("max-keyframe-interval", &gop),
        ],
        "nvh264enc" => &[
            ("bitrate", &kbps),
            ("gop-size", &gop),
            ("bframes", "0"),
            ("rc-lookahead", "0"),
            ("zerolatency", "true"),
        ],
        "vah264enc" | "vah264lpenc" | "vavp8enc" => &[("bitrate", &kbps), ("key-int-max", &gop), ("b-frames", "0")],
        "vaapih264enc" | "vaapivp8enc" => &[("bitrate", &kbps), ("keyframe-period", &gop), ("max-bframes", "0")],
        "qsvh264enc" | "mfh264enc" => &[
            ("bitrate", &kbps),
            ("gop-size", &gop),
            ("bframes", "0"),
            ("low-latency", "true"),
        ],
        "amfh264enc" => &[
            ("bitrate", &kbps),
            ("gop-size", &gop),
            ("b-frames", "0"),
            ("usage", "ultra-low-latency"),
        ],
        _ => &[],
    };
    for &(property, value) in properties {
        if let Some(spec) = encoder.find_property(property) {
            let value = gst::glib::Value::deserialize_with_pspec(value, &spec)
                .with_context(|| format!("Configuring {name} property {property}"))?;
            encoder.set_property_from_value(property, &value);
        }
    }
    Ok(())
}

pub(crate) fn audio(
    bin: &gst::Pipeline,
    input: &gst::Element,
    caps: &Capabilities,
    options: AudioOptions,
) -> Result<Track> {
    let mut codec = caps
        .codecs
        .iter()
        .find(|entry| entry.codec.mime_type.eq_ignore_ascii_case("audio/opus"))
        .cloned()
        .context("The server does not offer Opus audio")?;
    codec.codec.channels = Some(2);
    codec.codec.parameters.insert("stereo".into(), 1.into());
    codec.codec.parameters.insert("sprop-stereo".into(), 1.into());
    codec.codec.rtcp_feedback.clear();
    let ssrc = ssrc();
    let volume = element("volume")?;
    volume.set_property("volume", f64::from(options.volume) / 100.);
    let output = gst::ElementFactory::make("rtpopuspay")
        .property("pt", u32::from(codec.preferred_payload_type))
        .property("ssrc", ssrc)
        .build()?;
    let raw = filter(
        &gst::Caps::builder("audio/x-raw")
            .field("rate", 48_000_i32)
            .field("channels", 2_i32)
            .build(),
    )?;
    let opus = gst::ElementFactory::make("opusenc")
        .property("bitrate", options.bitrate as i32)
        .build()?;
    chain(
        bin,
        &[
            input,
            &queue()?,
            &element("audioconvert")?,
            &element("audioresample")?,
            &raw,
            &volume,
            &opus,
            &output,
        ],
    )?;
    Ok(Track {
        kind: "audio",
        codec,
        ssrc,
        bitrate: options.bitrate,
        output,
    })
}

pub(crate) fn can_decode(codec: &RtpCodecName) -> bool {
    match codec {
        RtpCodecName::Opus => has("rtpopusdepay") && has("opusdec"),
        RtpCodecName::Vp8 => has("rtpvp8depay") && has("vp8dec"),
        RtpCodecName::H264 => {
            has("rtph264depay")
                && has("h264parse")
                && [
                    "vtdec",
                    "d3d11h264dec",
                    "d3d12h264dec",
                    "nvh264dec",
                    "qsvh264dec",
                    "vah264dec",
                    "vaapih264dec",
                    "avdec_h264",
                    "openh264dec",
                ]
                .into_iter()
                .any(has)
        }
    }
}

pub(crate) enum RtpCodecName {
    Vp8,
    H264,
    Opus,
}

impl RtpCodecName {
    pub fn of(mime: &str) -> Option<Self> {
        match mime.to_ascii_lowercase().as_str() {
            "video/vp8" => Some(Self::Vp8),
            "video/h264" => Some(Self::H264),
            "audio/opus" => Some(Self::Opus),
            _ => None,
        }
    }
}
