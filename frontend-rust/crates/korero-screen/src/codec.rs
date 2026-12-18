use anyhow::{ensure, Context, Result};
use gst::prelude::*;
use serde::Serialize;

use crate::pipeline::{chain, element, filter, has, queue};
use crate::signaling::{Capabilities, CodecCapability, Feedback};
use crate::surface::{self, Geometry, Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    H264,
    Vp8,
    Vp9,
    Av1,
}

impl Codec {
    pub const ALL: [Self; 4] = [Self::H264, Self::Vp8, Self::Vp9, Self::Av1];

    fn payloader(self) -> Option<&'static str> {
        let plugins: &[_] = match self {
            Self::H264 => &["rtph264pay"],
            Self::Vp8 => &["rtpvp8pay"],
            Self::Vp9 => &["rtpvp9pay"],
            Self::Av1 => &["rtpav1pay", "rtpav1pay2"],
        };
        plugins.iter().copied().find(|name| has(name))
    }

    fn encoder_plugins(self) -> &'static [(&'static str, bool)] {
        match self {
            Self::H264 => &[
                ("vtenc_h264_hw", true),
                ("vth264enc_hw", true),
                ("d3d12h264enc", true),
                ("nvautogpuh264enc", true),
                ("nvd3d11h264enc", true),
                ("nvh264enc", true),
                ("qsvh264enc", true),
                ("amfh264enc", true),
                ("mfh264enc", true),
                ("vah264enc", true),
                ("vah264lpenc", true),
                ("vaapih264enc", true),
                ("x264enc", false),
                ("openh264enc", false),
                ("vtenc_h264", false),
                ("vth264enc", false),
            ],
            Self::Vp8 => &[("vavp8enc", true), ("vaapivp8enc", true), ("vp8enc", false)],
            Self::Vp9 => &[("vavp9enc", true), ("qsvvp9enc", true), ("vp9enc", false)],
            Self::Av1 => &[
                ("d3d12av1enc", true),
                ("nvautogpuav1enc", true),
                ("nvav1enc", true),
                ("qsvav1enc", true),
                ("vaav1enc", true),
                ("svtav1enc", false),
                ("av1enc", false),
            ],
        }
    }

    pub fn can_encode(self) -> bool {
        self.has_rtp_output() && !registered_encoders(self).is_empty()
    }

    pub fn can_decode(self) -> bool {
        RtpCodecName::of(self.mime()).is_some_and(|codec| can_decode(&codec))
    }

    fn has_rtp_output(self) -> bool {
        self.payloader().is_some()
            && match self {
                Self::H264 => has("h264parse"),
                Self::Av1 => has("av1parse"),
                Self::Vp8 | Self::Vp9 => true,
            }
    }

    fn mime(self) -> &'static str {
        match self {
            Self::H264 => "video/H264",
            Self::Vp8 => "video/VP8",
            Self::Vp9 => "video/VP9",
            Self::Av1 => "video/AV1",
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
    /// Limit for the output height. None uses the source resolution up to 8K.
    pub height: Option<u32>,
    pub fps: u32,
    /// Target in bits per second.
    pub bitrate: u32,
    /// Optional preference for callers that need a specific negotiated codec.
    pub codec: Option<Codec>,
    pub audio: Option<AudioOptions>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            height: Some(1080),
            fps: 30,
            bitrate: 6_000_000,
            codec: None,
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
    pub name: String,
    pub preset: &'static str,
    pub codec: Codec,
    pub capability: &'a CodecCapability,
    pub hardware: bool,
}

pub(crate) fn encoders(caps: &Capabilities) -> Vec<Encoder<'_>> {
    let mut selected = Vec::new();
    for codec in Codec::ALL {
        if !codec.has_rtp_output() {
            continue;
        }
        let Some(capability) = caps.codecs.iter().find(|entry| {
            entry.codec.mime_type.eq_ignore_ascii_case(codec.mime())
                && (codec != Codec::H264
                    || entry
                        .codec
                        .parameters
                        .get("packetization-mode")
                        .is_some_and(|mode| mode == 1))
                && (codec != Codec::Vp9
                    || entry
                        .codec
                        .parameters
                        .get("profile-id")
                        .is_none_or(|profile| profile == 0 || profile == "0"))
        }) else {
            continue;
        };
        selected.extend(
            registered_encoders(codec)
                .into_iter()
                .map(|(name, preset, hardware)| Encoder {
                    name,
                    preset,
                    codec,
                    capability,
                    hardware,
                }),
        );
    }
    selected
}

fn registered_encoders(codec: Codec) -> Vec<(String, &'static str, bool)> {
    let plugins = codec.encoder_plugins();
    let mut encoders: Vec<_> = plugins
        .iter()
        .filter(|(name, _)| has(name))
        .map(|&(name, hardware)| (name.to_owned(), name, hardware))
        .collect();
    // Secondary adapters may use names such as varenderD129h264enc or
    // mfh264device1enc. Treat them like the corresponding default factory.
    for factory in gst::ElementFactory::factories_with_type(
        gst::ElementFactoryType::VIDEO_ENCODER | gst::ElementFactoryType::MEDIA_VIDEO,
        gst::Rank::NONE,
    ) {
        let name = factory.name();
        if plugins.iter().any(|(base, _)| *base == name) {
            continue;
        }
        for &(base, hardware) in plugins.iter().filter(|(_, hardware)| *hardware) {
            let alternate_va = name.strip_prefix("varenderD").is_some_and(|rest| {
                let codec = rest.trim_start_matches(|ch: char| ch.is_ascii_digit());
                base.strip_prefix("va") == Some(codec) && rest.len() > codec.len()
            });
            let alternate_device = name
                .strip_suffix("enc")
                .and_then(|stem| stem.rsplit_once("device"))
                .is_some_and(|(stem, index)| {
                    base.strip_suffix("enc") == Some(stem)
                        && !index.is_empty()
                        && index.bytes().all(|byte| byte.is_ascii_digit())
                });
            if alternate_va || alternate_device {
                encoders.push((name.to_string(), base, hardware));
                break;
            }
        }
    }
    encoders
}

pub(crate) struct Track {
    pub kind: &'static str,
    pub codec: CodecCapability,
    pub ssrc: u32,
    pub bitrate: u32,
    pub output: gst::Element,
    pub encoder: gst::Element,
    pub gain: Option<gst::Element>,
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
    caps: &gst::Caps,
    size: Geometry,
    path: &Path,
) -> Result<Track> {
    let encoder_element = element(&encoder.name)?;
    configure(&encoder_element, encoder.preset, options)?;
    let format = surface::encoder_format(path, &encoder_element, size, surface::hdr(caps));
    bin.add(source)?;
    let prepared = surface::prepare(bin, source.upcast_ref(), path, caps, size, format)?;
    bin.add(&encoder_element)?;
    prepared.link(&encoder_element)?;
    let ssrc = ssrc();
    let mut codec = encoder.capability.clone();
    codec.codec.rtcp_feedback = vec![Feedback {
        kind: "nack".into(),
        parameter: "pli".into(),
    }];
    let output = gst::ElementFactory::make(encoder.codec.payloader().context("Missing RTP video payloader")?);
    let output = match encoder.codec {
        Codec::H264 => output.property("config-interval", -1_i32),
        Codec::Vp8 | Codec::Vp9 => output.property_from_str("picture-id-mode", "15-bit"),
        Codec::Av1 => output,
    }
    .property("pt", u32::from(codec.preferred_payload_type))
    .property("ssrc", ssrc)
    .build()?;
    match encoder.codec {
        Codec::Vp8 | Codec::Vp9 => {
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
        Codec::Av1 => {
            let parser = element("av1parse")?;
            chain(bin, &[&parser, &output])?;
            encoder_element.link(&parser)?;
        }
    }
    Ok(Track {
        kind: "video",
        codec,
        ssrc,
        bitrate: options.bitrate,
        output,
        encoder: encoder_element,
        gain: None,
    })
}

fn configure(encoder: &gst::Element, name: &str, options: Options) -> Result<()> {
    let kbps = (options.bitrate / 1000).to_string();
    let bps = options.bitrate.to_string();
    let gop = options.fps.to_string();
    let properties: &[(&str, &str)] = match name {
        "vp8enc" | "vp9enc" => &[
            ("deadline", "1"),
            ("cpu-used", "8"),
            ("lag-in-frames", "0"),
            ("end-usage", "cbr"),
            ("target-bitrate", &bps),
            ("keyframe-max-dist", &gop),
            ("threads", "4"),
        ],
        "svtav1enc" => &[
            ("preset", "12"),
            ("target-bitrate", &kbps),
            ("maximum-buffer-size", "200"),
        ],
        "av1enc" => &[
            ("cpu-used", "8"),
            ("lag-in-frames", "0"),
            ("target-bitrate", &kbps),
            ("usage-profile", "realtime"),
        ],
        "vavp9enc" | "qsvvp9enc" | "vaav1enc" | "qsvav1enc" => &[
            ("bitrate", &kbps),
            ("key-int-max", &gop),
            ("gop-size", &gop),
            ("low-latency", "true"),
        ],
        "x264enc" => &[
            ("tune", "zerolatency"),
            ("speed-preset", "ultrafast"),
            // libx264's automatic thread count can compete with the game on many-core hosts.
            ("threads", "4"),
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
        "vtenc_h264" | "vtenc_h264_hw" | "vth264enc" | "vth264enc_hw" => &[
            ("bitrate", &kbps),
            ("realtime", "true"),
            ("allow-frame-reordering", "false"),
            ("max-keyframe-interval", &gop),
        ],
        "nvh264enc" | "nvautogpuh264enc" | "nvd3d11h264enc" | "nvautogpuav1enc" | "nvav1enc" => &[
            ("bitrate", &kbps),
            ("gop-size", &gop),
            ("bframes", "0"),
            ("rc-lookahead", "0"),
            ("zerolatency", "true"),
        ],
        "d3d12h264enc" | "d3d12av1enc" => &[
            ("bitrate", &kbps),
            ("gop-size", &gop),
            ("rate-control", "cbr"),
            ("low-latency", "true"),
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
        encoder: opus,
        gain: Some(volume),
    })
}

pub(crate) fn can_decode(codec: &RtpCodecName) -> bool {
    match codec {
        RtpCodecName::Opus => has("rtpopusdepay") && has("opusdec"),
        RtpCodecName::Vp8 => has("rtpvp8depay") && has("vp8dec"),
        RtpCodecName::Vp9 => has("rtpvp9depay") && has("vp9dec"),
        RtpCodecName::Av1 => {
            av1_depayloader().is_some()
                && has("av1parse")
                && [
                    "av1dec",
                    "avdec_av1",
                    "dav1ddec",
                    "vaav1dec",
                    "nvav1dec",
                    "d3d11av1dec",
                    "d3d12av1dec",
                ]
                .into_iter()
                .any(has)
        }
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

pub(crate) fn av1_depayloader() -> Option<&'static str> {
    ["rtpav1depay", "rtpav1depay2"].into_iter().find(|name| has(name))
}

pub(crate) enum RtpCodecName {
    Vp8,
    Vp9,
    Av1,
    H264,
    Opus,
}

impl RtpCodecName {
    pub fn of(mime: &str) -> Option<Self> {
        match mime.to_ascii_lowercase().as_str() {
            "video/vp8" => Some(Self::Vp8),
            "video/vp9" => Some(Self::Vp9),
            "video/av1" => Some(Self::Av1),
            "video/h264" => Some(Self::H264),
            "audio/opus" => Some(Self::Opus),
            _ => None,
        }
    }
}

/// Some hardware encoders only accept bitrate changes before starting.
pub(crate) fn adapt_bitrate(encoder: &gst::Element, name: &str, bitrate: u32) -> bool {
    let (property, value) = match name {
        "vp8enc" | "vp9enc" => ("target-bitrate", bitrate),
        "openh264enc" => ("bitrate", bitrate),
        "av1enc" | "svtav1enc" => ("target-bitrate", bitrate / 1000),
        _ => ("bitrate", bitrate / 1000),
    };
    let Some(spec) = encoder.find_property(property) else {
        return false;
    };
    if !spec.flags().contains(gst::PARAM_FLAG_MUTABLE_PLAYING) && !matches!(name, "vp8enc" | "vp9enc") {
        return false;
    }
    let Ok(value) = gst::glib::Value::deserialize_with_pspec(&value.to_string(), &spec) else {
        return false;
    };
    encoder.set_property_from_value(property, &value);
    true
}
