//! Output formats: which file and codecs a recording is saved as.
//!
//! Everything here is written by Media Foundation, part of Windows, so no
//! extra encoder ships with Rekko. Some formats depend on what this PC has
//! (HEVC needs a GPU encoder or the HEVC Video Extensions; WMV, WMA and MP3
//! are missing from Windows "N" editions without the Media Feature Pack), so
//! each one is tried once at launch (`recorder::probe_formats`) and the UI
//! greys out those that fail.

use serde::{Deserialize, Serialize};

/// How much data a second of recording may use (Settings → Recording).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Quality {
    /// Sound in kbps (128, 192, 256, 320); 0 means 192.
    pub audio_kbps: u32,
    pub video: VideoQuality,
    /// Exact video bitrate in kbps; 0 lets `video` decide.
    pub video_kbps: u32,
}

/// Video quality levels, from the bitrate Rekko picks for the size and frame
/// rate (High).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoQuality {
    /// The smallest files: a quarter of High. Text gets soft.
    Lowest,
    /// Small files, fine for slow screens.
    Low,
    /// Smaller files.
    Good,
    #[default]
    High,
    /// Between High and Maximum.
    VeryHigh,
    /// Sharp text and fast motion, large files.
    Max,
}

impl VideoQuality {
    /// How much of the bitrate Rekko picks for the size and frame rate.
    pub fn factor(self) -> f64 {
        match self {
            VideoQuality::Lowest => 0.25,
            VideoQuality::Low => 0.4,
            VideoQuality::Good => 0.6,
            VideoQuality::High => 1.0,
            VideoQuality::VeryHigh => 1.4,
            VideoQuality::Max => 2.0,
        }
    }
}

impl Quality {
    /// Sound bitrate in kbps, within what encoders take.
    pub fn audio_kbps(&self) -> u32 {
        if self.audio_kbps == 0 {
            192
        } else {
            self.audio_kbps.clamp(64, 320)
        }
    }
}

/// The file a video recording is saved as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VideoFormat {
    /// MP4 with H.264 video and AAC sound: plays everywhere (default).
    #[default]
    #[serde(rename = "mp4")]
    Mp4,
    /// MP4 with HEVC (H.265) video: about half the size at the same quality.
    #[serde(rename = "mp4-hevc")]
    Mp4Hevc,
    /// Windows Media Video (WMV 9 with WMA sound).
    #[serde(rename = "wmv")]
    Wmv,
}

/// The file an audio-only recording is saved as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioFormat {
    /// M4A with AAC, 192 kbps (default).
    #[default]
    #[serde(rename = "m4a")]
    M4a,
    /// MP3, 192 kbps.
    #[serde(rename = "mp3")]
    Mp3,
    /// WAV, uncompressed 16-bit PCM.
    #[serde(rename = "wav")]
    Wav,
    /// FLAC, lossless.
    #[serde(rename = "flac")]
    Flac,
    /// Windows Media Audio.
    #[serde(rename = "wma")]
    Wma,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Asf,
    Mp3,
    Wave,
    Flac,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
    Wmv9,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCodec {
    Aac,
    Mp3,
    Pcm,
    Flac,
    Wma,
}

/// How a file is written: its container, codecs and file extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoding {
    pub container: Container,
    /// `None` for audio-only files.
    pub video: Option<VideoCodec>,
    pub audio: AudioCodec,
    pub ext: &'static str,
}

impl Encoding {
    /// MP4 is written as fragmented MP4 while recording (stays playable if
    /// the app stops) and converted to a regular MP4 at the end.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn fragmentable(&self) -> bool {
        self.container == Container::Mp4
    }

    /// Settings for a recording: the video format with sound, or the audio
    /// format alone.
    pub fn for_recording(video: bool, vf: VideoFormat, af: AudioFormat) -> Self {
        if video {
            vf.encoding()
        } else {
            af.encoding()
        }
    }
}

impl VideoFormat {
    pub const ALL: [VideoFormat; 3] = [VideoFormat::Mp4, VideoFormat::Mp4Hevc, VideoFormat::Wmv];

    pub fn encoding(self) -> Encoding {
        match self {
            VideoFormat::Mp4 => Encoding { container: Container::Mp4, video: Some(VideoCodec::H264), audio: AudioCodec::Aac, ext: "mp4" },
            VideoFormat::Mp4Hevc => Encoding { container: Container::Mp4, video: Some(VideoCodec::Hevc), audio: AudioCodec::Aac, ext: "mp4" },
            VideoFormat::Wmv => Encoding { container: Container::Asf, video: Some(VideoCodec::Wmv9), audio: AudioCodec::Wma, ext: "wmv" },
        }
    }

    /// The name used in settings (same as its JSON form).
    pub fn id(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "mp4",
            VideoFormat::Mp4Hevc => "mp4-hevc",
            VideoFormat::Wmv => "wmv",
        }
    }

    /// Why this format can't be used when its self-test fails.
    pub fn missing(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "No H.264 encoder was found on this PC.",
            VideoFormat::Mp4Hevc => {
                "Needs a GPU with an HEVC encoder, or the HEVC Video Extensions from the Microsoft Store."
            }
            VideoFormat::Wmv => "Needs the Windows Media encoders (on Windows N editions: the Media Feature Pack).",
        }
    }
}

impl AudioFormat {
    pub const ALL: [AudioFormat; 5] = [AudioFormat::M4a, AudioFormat::Mp3, AudioFormat::Wav, AudioFormat::Flac, AudioFormat::Wma];

    pub fn encoding(self) -> Encoding {
        let (container, audio, ext) = match self {
            AudioFormat::M4a => (Container::Mp4, AudioCodec::Aac, "m4a"),
            AudioFormat::Mp3 => (Container::Mp3, AudioCodec::Mp3, "mp3"),
            AudioFormat::Wav => (Container::Wave, AudioCodec::Pcm, "wav"),
            AudioFormat::Flac => (Container::Flac, AudioCodec::Flac, "flac"),
            AudioFormat::Wma => (Container::Asf, AudioCodec::Wma, "wma"),
        };
        Encoding { container, video: None, audio, ext }
    }

    /// The name used in settings (same as its JSON form).
    pub fn id(self) -> &'static str {
        self.encoding().ext
    }

    pub fn missing(self) -> &'static str {
        match self {
            AudioFormat::M4a => "No AAC encoder was found on this PC.",
            AudioFormat::Mp3 => "No MP3 encoder was found on this PC (on Windows N editions: install the Media Feature Pack).",
            AudioFormat::Wav => "Windows couldn't write WAV files on this PC.",
            AudioFormat::Flac => "Needs Windows 10 or newer with its FLAC encoder.",
            AudioFormat::Wma => "Needs the Windows Media encoders (on Windows N editions: the Media Feature Pack).",
        }
    }
}

/// Every file extension Rekko saves, and what kind of file it is.
pub fn kind_of_ext(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "mp4" | "wmv" => Some("video"),
        "m4a" | "mp3" | "wav" | "flac" | "wma" => Some("audio"),
        "png" => Some("screenshot"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_mp4_and_m4a() {
        assert_eq!(VideoFormat::default(), VideoFormat::Mp4);
        assert_eq!(AudioFormat::default(), AudioFormat::M4a);
        let v = VideoFormat::default().encoding();
        assert_eq!((v.container, v.video, v.audio, v.ext), (Container::Mp4, Some(VideoCodec::H264), AudioCodec::Aac, "mp4"));
        assert!(v.fragmentable());
        let a = AudioFormat::default().encoding();
        assert_eq!((a.video, a.audio, a.ext), (None, AudioCodec::Aac, "m4a"));
    }

    #[test]
    fn every_format_has_a_known_extension_of_its_kind() {
        for f in VideoFormat::ALL {
            let e = f.encoding();
            assert!(e.video.is_some());
            assert_eq!(kind_of_ext(e.ext), Some("video"), "{f:?}");
            assert!(!f.missing().is_empty());
        }
        for f in AudioFormat::ALL {
            let e = f.encoding();
            assert!(e.video.is_none());
            assert_eq!(kind_of_ext(e.ext), Some("audio"), "{f:?}");
            assert!(!f.missing().is_empty());
        }
        assert_eq!(kind_of_ext("PNG"), Some("screenshot"));
        let ids: Vec<&str> = VideoFormat::ALL.iter().map(|f| f.id()).chain(AudioFormat::ALL.iter().map(|f| f.id())).collect();
        assert_eq!(ids, ["mp4", "mp4-hevc", "wmv", "m4a", "mp3", "wav", "flac", "wma"]);
        assert_eq!(kind_of_ext("txt"), None);
    }

    #[test]
    fn only_mp4_is_fragmented() {
        assert!(VideoFormat::Mp4Hevc.encoding().fragmentable());
        assert!(!VideoFormat::Wmv.encoding().fragmentable());
        assert!(AudioFormat::M4a.encoding().fragmentable());
        for f in [AudioFormat::Mp3, AudioFormat::Wav, AudioFormat::Flac, AudioFormat::Wma] {
            assert!(!f.encoding().fragmentable(), "{f:?}");
        }
    }

    #[test]
    fn recording_picks_the_format_for_its_mode() {
        assert_eq!(Encoding::for_recording(true, VideoFormat::Wmv, AudioFormat::Flac).ext, "wmv");
        assert_eq!(Encoding::for_recording(false, VideoFormat::Wmv, AudioFormat::Flac).ext, "flac");
    }
}
