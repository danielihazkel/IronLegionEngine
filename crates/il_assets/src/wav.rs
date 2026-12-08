//! WAV files: the header, the samples of 16-bit PCM, and the writer of the
//! one format the engine's own generators write (mono, 16-bit PCM).
//!
//! A reader of our own instead of a crate: the sound log needs a sample's
//! length without an audio device (T4-033), the lints need its samples, and
//! both must give the same numbers on every system.

use std::fmt;
use std::path::Path;

/// The `fmt ` chunk's format tag of integer PCM.
pub const FORMAT_PCM: u16 = 1;
/// The format tag of an extensible header (the real tag is in its tail).
const FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// Why a file is not a WAV this reader takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WavError {
    /// The file could not be read.
    Io(String),
    /// Not a RIFF/WAVE container.
    NotWav,
    /// A chunk runs past the end of the file.
    Truncated,
    /// No `fmt ` chunk before the `data` chunk, or one too short.
    NoFormat,
    /// No `data` chunk.
    NoData,
    /// A `fmt ` chunk with zero channels, rate or block size.
    BadFormat,
}

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::NotWav => f.write_str("not a RIFF/WAVE file"),
            Self::Truncated => f.write_str("a chunk runs past the end of the file"),
            Self::NoFormat => f.write_str("no `fmt ` chunk before the samples"),
            Self::NoData => f.write_str("no `data` chunk"),
            Self::BadFormat => {
                f.write_str("the `fmt ` chunk names no channel, rate or sample size")
            }
        }
    }
}

impl std::error::Error for WavError {}

/// A WAV file as read: what its header says and, for 16-bit PCM, its
/// samples.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wav {
    /// The format tag: [`FORMAT_PCM`] for integer PCM, 3 for float.
    pub format: u16,
    pub channels: u16,
    /// Sample frames per second.
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    /// Sample frames in the `data` chunk (one sample of every channel).
    pub frames: u32,
    /// The samples of 16-bit PCM, the channels of a frame averaged into
    /// one; empty for any other format.
    pub pcm: Vec<i16>,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// What a `fmt ` chunk says: (format tag, channels, rate, block size, bits).
type Format = (u16, u16, u32, u16, u16);

/// Walks the chunks of a WAV file to its format and its sample data.
fn scan(bytes: &[u8]) -> Result<(Format, &[u8]), WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::NotWav);
    }
    let mut at = 12usize;
    let mut format: Option<Format> = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32_at(bytes, at + 4) as usize;
        let body = at + 8;
        if id == b"data" {
            let format = format.ok_or(WavError::NoFormat)?;
            // A writer that streamed may have left the length at 0 or
            // past the end: what is there is the data.
            let end = body.saturating_add(len).min(bytes.len());
            return Ok((format, &bytes[body..end]));
        }
        if body.saturating_add(len) > bytes.len() {
            return Err(WavError::Truncated);
        }
        if id == b"fmt " {
            if len < 16 {
                return Err(WavError::NoFormat);
            }
            let mut tag = u16_at(bytes, body);
            let channels = u16_at(bytes, body + 2);
            let sample_rate = u32_at(bytes, body + 4);
            let block = u16_at(bytes, body + 12);
            let bits = u16_at(bytes, body + 14);
            if tag == FORMAT_EXTENSIBLE && len >= 26 {
                tag = u16_at(bytes, body + 24);
            }
            if channels == 0 || sample_rate == 0 || block == 0 {
                return Err(WavError::BadFormat);
            }
            format = Some((tag, channels, sample_rate, block, bits));
        }
        // Chunks are padded to an even length.
        at = body + len + (len & 1);
    }
    Err(if format.is_some() {
        WavError::NoData
    } else {
        WavError::NoFormat
    })
}

/// One sample of integer PCM as 16 bits: 8-bit files are unsigned, the
/// wider ones keep their top 16 bits.
fn sample16(bytes: &[u8]) -> i32 {
    match bytes.len() {
        1 => (i32::from(bytes[0]) - 128) << 8,
        2 => i32::from(i16::from_le_bytes([bytes[0], bytes[1]])),
        3 => i32::from(i16::from_le_bytes([bytes[1], bytes[2]])),
        _ => i32::from(i16::from_le_bytes([bytes[2], bytes[3]])),
    }
}

/// Converts a WAV file to what the engine plays, one channel of 16-bit PCM
/// at `rate` (Agent Interface Spec §8.5): the channels are averaged into
/// one, 8, 24 and 32-bit integer PCM become 16-bit, and a file at twice
/// the rate is halved by averaging pairs. Anything else is refused with
/// the reason: a float or a compressed format, another rate.
pub fn to_mono_pcm16(bytes: &[u8], rate: u32) -> Result<Vec<i16>, String> {
    let ((tag, channels, sample_rate, block, bits), data) =
        scan(bytes).map_err(|e| e.to_string())?;
    if tag != FORMAT_PCM {
        return Err(format!(
            "format tag {tag} is not integer PCM (a float or a compressed file): export it as 16-bit PCM"
        ));
    }
    let width = usize::from(bits / 8);
    if !matches!(bits, 8 | 16 | 24 | 32) || usize::from(block) != usize::from(channels) * width {
        return Err(format!(
            "{bits} bits a sample in blocks of {block} bytes for {channels} channel(s) is not integer PCM this reader takes"
        ));
    }
    let n = i32::from(channels);
    let mono: Vec<i32> = data
        .chunks_exact(usize::from(block))
        .map(|frame| frame.chunks_exact(width).map(sample16).sum::<i32>() / n)
        .collect();
    if sample_rate == rate {
        Ok(mono.iter().map(|s| *s as i16).collect())
    } else if sample_rate == rate * 2 {
        Ok(mono
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| ((pair[0] + pair[1]) / 2) as i16)
            .collect())
    } else {
        Err(format!(
            "{sample_rate} Hz is neither {rate} Hz nor twice it: resample the file in the tool that made it"
        ))
    }
}

impl Wav {
    /// Parses a WAV file's bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, WavError> {
        let ((tag, channels, sample_rate, block, bits), data) = scan(bytes)?;
        let block = usize::from(block);
        let frames = (data.len() / block) as u32;
        let mut pcm = Vec::new();
        if tag == FORMAT_PCM && bits == 16 && block == usize::from(channels) * 2 {
            pcm.reserve(frames as usize);
            let n = i32::from(channels);
            for frame in data.chunks_exact(block) {
                let sum: i32 = frame
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|s| i32::from(i16::from_le_bytes(*s)))
                    .sum();
                pcm.push((sum / n) as i16);
            }
        }
        Ok(Self {
            format: tag,
            channels,
            sample_rate,
            bits_per_sample: bits,
            frames,
            pcm,
        })
    }

    /// Reads and parses a file.
    pub fn read(path: &Path) -> Result<Self, WavError> {
        let bytes = std::fs::read(path).map_err(|e| WavError::Io(e.to_string()))?;
        Self::parse(&bytes)
    }

    /// The sample's length in whole milliseconds, rounded down.
    pub fn length_ms(&self) -> u32 {
        (u64::from(self.frames) * 1000 / u64::from(self.sample_rate.max(1))) as u32
    }

    /// True for the format the engine's generators write and the sample
    /// lints ask for: integer PCM, 16 bits, one channel, at `sample_rate`.
    pub fn is_mono_pcm16_at(&self, sample_rate: u32) -> bool {
        self.format == FORMAT_PCM
            && self.bits_per_sample == 16
            && self.channels == 1
            && self.sample_rate == sample_rate
    }
}

/// A mono 16-bit PCM WAV file of `samples` at `sample_rate`: a 44-byte
/// header and the samples, little-endian.
pub fn write_mono_pcm16(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&FORMAT_PCM.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        let samples: Vec<i16> = (0..2205).map(|i| (i * 13 % 2000 - 1000) as i16).collect();
        let bytes = write_mono_pcm16(&samples, 22_050);
        assert_eq!(bytes.len(), 44 + samples.len() * 2);
        let wav = Wav::parse(&bytes).expect("our own file parses");
        assert!(wav.is_mono_pcm16_at(22_050));
        assert_eq!(wav.frames, 2205);
        assert_eq!(wav.length_ms(), 100);
        assert_eq!(wav.pcm, samples);
    }

    /// A header by hand: `channels` of `bits` at 44,100 Hz, with a `LIST`
    /// chunk of odd length before the format.
    fn file(channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let block = channels * (bits / 8);
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"LIST");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&[1, 2, 3, 0]); // three bytes and the pad
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&FORMAT_PCM.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&44_100u32.to_le_bytes());
        out.extend_from_slice(&(44_100 * u32::from(block)).to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn stereo_is_averaged_and_other_chunks_are_skipped() {
        let mut data = Vec::new();
        for (l, r) in [(100i16, 300i16), (-200, 0), (32_767, 32_767)] {
            data.extend_from_slice(&l.to_le_bytes());
            data.extend_from_slice(&r.to_le_bytes());
        }
        let wav = Wav::parse(&file(2, 16, &data)).expect("parses");
        assert_eq!((wav.channels, wav.sample_rate, wav.frames), (2, 44_100, 3));
        assert_eq!(wav.pcm, [200, -100, 32_767]);
        assert!(!wav.is_mono_pcm16_at(44_100), "two channels");
    }

    #[test]
    fn another_sample_size_has_a_length_and_no_samples() {
        let wav = Wav::parse(&file(1, 8, &[128; 4410])).expect("parses");
        assert_eq!(wav.bits_per_sample, 8);
        assert_eq!(wav.length_ms(), 100);
        assert!(wav.pcm.is_empty());
    }

    #[test]
    fn what_is_not_a_wav_says_why() {
        assert_eq!(Wav::parse(b"OggS\0\0\0\0\0\0\0\0\0"), Err(WavError::NotWav));
        assert_eq!(Wav::parse(b"RIFF\0\0\0\0WAVE"), Err(WavError::NoFormat));
        let mut no_data = file(1, 16, &[]);
        no_data.truncate(no_data.len() - 8);
        assert_eq!(Wav::parse(&no_data), Err(WavError::NoData));
        let mut cut = file(1, 16, &[]);
        // The LIST chunk claims more than the file holds.
        cut[16..20].copy_from_slice(&9999u32.to_le_bytes());
        assert_eq!(Wav::parse(&cut), Err(WavError::Truncated));
        let missing = Wav::read(Path::new("no/such/file.wav"));
        assert!(matches!(missing, Err(WavError::Io(_))));
    }

    /// A WAV file with any format, for the conversion's tests.
    fn wav_of(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let block = channels * (bits / 8);
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn what_can_be_converted_is() {
        // The engine's own format comes back as it is.
        let own = write_mono_pcm16(&[1, -2, 300], 22_050);
        assert_eq!(to_mono_pcm16(&own, 22_050).unwrap(), [1, -2, 300]);
        // Stereo 16-bit: the two channels averaged.
        let stereo: Vec<u8> = [100i16, 300, -50, -150]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        assert_eq!(
            to_mono_pcm16(&wav_of(1, 2, 22_050, 16, &stereo), 22_050).unwrap(),
            [200, -100]
        );
        // 8-bit is unsigned around 128; 24 and 32 bits keep their top 16.
        assert_eq!(
            to_mono_pcm16(&wav_of(1, 1, 22_050, 8, &[128, 255, 0]), 22_050).unwrap(),
            [0, 32_512, -32_768]
        );
        assert_eq!(
            to_mono_pcm16(&wav_of(1, 1, 22_050, 24, &[0xFF, 0x34, 0x12]), 22_050).unwrap(),
            [0x1234]
        );
        assert_eq!(
            to_mono_pcm16(&wav_of(1, 1, 22_050, 32, &[0, 0, 0xCC, 0xFF]), 22_050).unwrap(),
            [-52]
        );
        // 44,100 Hz: pairs averaged, an odd sample at the end dropped.
        let fast: Vec<u8> = [10i16, 30, -100, -300, 7]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        assert_eq!(
            to_mono_pcm16(&wav_of(1, 1, 44_100, 16, &fast), 22_050).unwrap(),
            [20, -200]
        );
    }

    #[test]
    fn what_cannot_be_converted_says_why() {
        let float = wav_of(3, 1, 22_050, 32, &[0; 8]);
        assert!(
            to_mono_pcm16(&float, 22_050)
                .unwrap_err()
                .contains("not integer PCM")
        );
        let rate = wav_of(1, 1, 48_000, 16, &[0; 8]);
        assert!(
            to_mono_pcm16(&rate, 22_050)
                .unwrap_err()
                .contains("48000 Hz")
        );
        assert!(to_mono_pcm16(b"not a wav", 22_050).is_err());
    }
}
