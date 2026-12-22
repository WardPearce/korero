//! mediasoup exposes ICE, DTLS and RTP separately. Translate its fixed, bundled RTP tracks to
//! the SDP descriptions webrtcbin needs, while leaving ICE checks and SRTP to WebRTC.

use std::fmt::Write;

use anyhow::{ensure, Context, Result};
use gst_webrtc::{WebRTCSDPType, WebRTCSessionDescription};
use serde_json::{json, Value};

use crate::codec::Track;
use crate::signaling::{ConsumerCodec, TransportOptions};

pub(crate) struct Media {
    pub mid: String,
    pub kind: String,
    pub codecs: Vec<ConsumerCodec>,
    pub ssrc: Option<u32>,
}

pub(crate) fn send_media(offer: &WebRTCSessionDescription, tracks: &[Track]) -> Result<Vec<Media>> {
    let sdp = offer.sdp();
    ensure!(sdp.medias_len() as usize == tracks.len(), "Unexpected WebRTC offer");
    tracks
        .iter()
        .zip(sdp.medias())
        .map(|(track, media)| {
            ensure!(media.media() == Some(track.kind), "Unexpected WebRTC media type");
            let pt = track.codec.preferred_payload_type;
            ensure!(
                media.formats().any(|format| format.parse::<u8>() == Ok(pt)),
                "The WebRTC offer omitted the selected codec"
            );
            let mut codec = track.codec.codec.clone();
            if codec.mime_type.eq_ignore_ascii_case("video/h264") {
                let prefix = format!("{pt} ");
                if let Some(profile) = media
                    .attributes()
                    .filter(|attr| attr.key() == "fmtp")
                    .filter_map(|attr| attr.value()?.strip_prefix(&prefix))
                    .flat_map(|parameters| parameters.split(';'))
                    .find_map(|parameter| parameter.trim().strip_prefix("profile-level-id="))
                {
                    ensure!(
                        profile.len() == 6 && profile.bytes().all(|byte| byte.is_ascii_hexdigit()),
                        "Invalid H.264 profile"
                    );
                    codec.parameters.insert("profile-level-id".into(), profile.into());
                }
            }
            Ok(Media {
                mid: media
                    .attribute_val("mid")
                    .context("The WebRTC offer omitted its media identifier")?
                    .to_owned(),
                kind: track.kind.to_owned(),
                codecs: vec![ConsumerCodec {
                    payload_type: pt,
                    codec,
                }],
                ssrc: None,
            })
        })
        .collect()
}

pub(crate) fn producer(track: &Track, media: &Media) -> Value {
    let mut codec = json!(media.codecs[0].codec);
    codec["payloadType"] = json!(track.codec.preferred_payload_type);
    json!({
        "kind": track.kind,
        "rtpParameters": {
            "mid": media.mid,
            "codecs": [codec],
            "encodings": [{ "ssrc": track.ssrc, "maxBitrate": track.bitrate }],
            "rtcp": { "reducedSize": true, "mux": true },
        }
    })
}

pub(crate) fn local_dtls(description: &WebRTCSessionDescription, offer: bool) -> Result<Value> {
    let sdp = description.sdp();
    let media = sdp.media(0).context("WebRTC has no media description")?;
    let fingerprint = media
        .attribute_val("fingerprint")
        .or_else(|| sdp.attribute_val("fingerprint"))
        .context("WebRTC did not produce a DTLS fingerprint")?;
    let (algorithm, value) = fingerprint.split_once(' ').context("Invalid local DTLS fingerprint")?;
    ensure!(
        algorithm == "sha-256" && valid_fingerprint(value),
        "Invalid local DTLS fingerprint"
    );
    let role = if offer {
        // We answer our actpass offer with a passive router. The local endpoint connects.
        "client"
    } else {
        match media.attribute_val("setup").or_else(|| sdp.attribute_val("setup")) {
            Some("active") => "client",
            Some("passive") => "server",
            _ => anyhow::bail!("WebRTC did not choose a DTLS role"),
        }
    };
    Ok(json!({ "role": role, "fingerprints": [{ "algorithm": algorithm, "value": value }] }))
}

pub(crate) fn remote(
    transport: &TransportOptions,
    version: u32,
    media: &[Media],
    offer: bool,
) -> Result<WebRTCSessionDescription> {
    let ice = &transport.ice_parameters;
    let fingerprint = transport
        .dtls_parameters
        .fingerprints
        .iter()
        .find(|fingerprint| fingerprint.algorithm == "sha-256" && valid_fingerprint(&fingerprint.value))
        .context("The media server did not supply a valid SHA-256 DTLS fingerprint")?;
    ensure!(
        token(&ice.username_fragment) && token(&ice.password),
        "Invalid ICE credentials"
    );
    ensure!(
        !media.is_empty() && media.iter().all(|entry| token(&entry.mid)),
        "Invalid media identifiers"
    );
    let mids = media
        .iter()
        .map(|media| media.mid.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let setup = if offer { "actpass" } else { "passive" };
    let mut sdp = format!(
        "v=0\r\no=- 1 {version} IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\na=group:BUNDLE {mids}\r\na=msid-semantic: WMS *\r\n"
    );
    if ice.ice_lite {
        sdp.push_str("a=ice-lite\r\n");
    }
    ensure!(
        !transport.ice_candidates.is_empty(),
        "The media server did not supply any ICE candidates"
    );
    for (index, media) in media.iter().enumerate() {
        ensure!(
            matches!(media.kind.as_str(), "video" | "audio") && !media.codecs.is_empty(),
            "Invalid RTP media"
        );
        write!(sdp, "m={} 7 UDP/TLS/RTP/SAVPF", media.kind)?;
        for codec in &media.codecs {
            write!(sdp, " {}", codec.payload_type)?;
        }
        write!(sdp,
            "\r\nc=IN IP4 0.0.0.0\r\na=mid:{}\r\na=ice-ufrag:{}\r\na=ice-pwd:{}\r\na=ice-options:trickle\r\na=fingerprint:sha-256 {}\r\na=setup:{setup}\r\na=rtcp-mux\r\na=rtcp-rsize\r\n",
            media.mid, ice.username_fragment, ice.password, fingerprint.value,
        )?;
        if index == 0 {
            for candidate in &transport.ice_candidates {
                let address = candidate
                    .address
                    .as_deref()
                    .or(candidate.ip.as_deref())
                    .context("Missing ICE candidate address")?;
                ensure!(
                    token(&candidate.foundation)
                        && token(address)
                        && matches!(candidate.protocol.as_str(), "udp" | "tcp")
                        && matches!(candidate.kind.as_str(), "host" | "srflx" | "prflx" | "relay")
                        && candidate.port > 0,
                    "Invalid ICE candidate"
                );
                write!(
                    sdp,
                    "a=candidate:{} 1 {} {} {} {} typ {}",
                    candidate.foundation,
                    candidate.protocol,
                    candidate.priority,
                    address,
                    candidate.port,
                    candidate.kind
                )?;
                if candidate.protocol == "tcp" {
                    let tcp_type = candidate
                        .tcp_type
                        .as_deref()
                        .context("Missing ICE TCP candidate type")?;
                    ensure!(
                        matches!(tcp_type, "active" | "passive" | "so"),
                        "Invalid ICE TCP candidate type"
                    );
                    write!(sdp, " tcptype {tcp_type}")?;
                }
                sdp.push_str("\r\n");
            }
            sdp.push_str("a=end-of-candidates\r\n");
        }
        match (offer, media.ssrc) {
            (true, Some(ssrc)) => write!(
                sdp,
                "a=sendonly\r\na=msid:screen {}\r\na=ssrc:{ssrc} cname:screen\r\na=ssrc:{ssrc} msid:screen {}\r\n",
                media.mid, media.mid
            )?,
            (true, None) => sdp.push_str("a=inactive\r\n"),
            (false, _) => sdp.push_str("a=recvonly\r\n"),
        }
        for codec in &media.codecs {
            rtp(&mut sdp, codec, &media.kind)?;
        }
    }
    let kind = if offer {
        WebRTCSDPType::Offer
    } else {
        WebRTCSDPType::Answer
    };
    Ok(WebRTCSessionDescription::new(
        kind,
        gst_sdp::SDPMessage::parse_buffer(sdp.as_bytes())?,
    ))
}

fn rtp(sdp: &mut String, entry: &ConsumerCodec, kind: &str) -> Result<()> {
    let codec = &entry.codec;
    let pt = entry.payload_type;
    let (codec_kind, encoding) = codec.mime_type.split_once('/').context("Missing RTP codec name")?;
    ensure!(
        codec_kind.eq_ignore_ascii_case(kind) && token(encoding) && pt < 128,
        "Invalid RTP codec"
    );
    write!(sdp, "a=rtpmap:{pt} {encoding}/{}", codec.clock_rate)?;
    if let Some(channels) = codec.channels {
        write!(sdp, "/{channels}")?;
    }
    sdp.push_str("\r\n");
    let parameters = codec
        .parameters
        .iter()
        .filter_map(|(key, value)| {
            let value = match value {
                Value::Number(value) => value.to_string(),
                Value::String(value) => value.clone(),
                _ => return None,
            };
            (token(key) && token(&value)).then(|| format!("{key}={value}"))
        })
        .collect::<Vec<_>>();
    if !parameters.is_empty() {
        write!(sdp, "a=fmtp:{pt} {}\r\n", parameters.join(";"))?;
    }
    for feedback in &codec.rtcp_feedback {
        if feedback.kind == "nack" && feedback.parameter == "pli" {
            write!(sdp, "a=rtcp-fb:{pt} nack pli\r\n")?;
        }
    }
    Ok(())
}

fn token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_+/=.:,".contains(&byte))
}

fn valid_fingerprint(value: &str) -> bool {
    value.len() == 95
        && value
            .split(':')
            .all(|pair| pair.len() == 2 && pair.bytes().all(|byte| byte.is_ascii_hexdigit()))
}
