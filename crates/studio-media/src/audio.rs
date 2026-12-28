use crate::{Limits, Problem};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::num::{NonZeroU8, NonZeroU32};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Audio {
    /// Interleaved floating-point samples, normally in -1..1.
    pub samples: Vec<f32>,
    pub channels: u16,
    pub sample_rate: u32,
}

impl Audio {
    pub fn frames(&self) -> u64 {
        if self.channels == 0 { 0 } else { (self.samples.len() / usize::from(self.channels)) as u64 }
    }

    pub fn seconds(&self) -> f64 {
        if self.sample_rate == 0 { 0.0 } else { self.frames() as f64 / f64::from(self.sample_rate) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundFormat { Auto, Ogg, Wav }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundFileFormat { Ogg, Wav }

impl SoundFileFormat {
    pub fn extension(self) -> &'static str {
        match self { Self::Ogg => "ogg", Self::Wav => "wav" }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundOptions {
    pub trim: bool,
    pub normalize: bool,
    pub looped: bool,
    /// Optional region of the source kept as the whole output sound, in frames. `None` = from the start / to the end.
    #[serde(default)]
    pub start: Option<u64>,
    #[serde(default)]
    pub end: Option<u64>,
    /// Optional loop region in frames. The region becomes the whole output file, because the game reads no loop metadata.
    pub loop_start: Option<u64>,
    pub loop_end: Option<u64>,
    pub format: SoundFormat,
}

impl Default for SoundOptions {
    fn default() -> Self {
        Self { trim: true, normalize: true, looped: false, start: None, end: None, loop_start: None, loop_end: None, format: SoundFormat::Auto }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreparedSound {
    pub bytes: Vec<u8>,
    pub format: SoundFileFormat,
    pub frames: u64,
    pub sample_rate: u32,
    pub channels: u16,
    pub click_repaired: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClickReport {
    pub seam_jump: f32,
    pub typical_step: f32,
    pub clicked: bool,
    pub repaired: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PitchGuess {
    pub frequency_hz: f64,
    /// Proposed recording speed, not a rounded target speed.
    pub rpm: u32,
    pub cylinders: u8,
    pub confidence: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineLoad { On, Off }

impl EngineLoad {
    pub fn as_str(self) -> &'static str { match self { Self::On => "on", Self::Off => "off" } }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineRecording {
    pub source_name: String,
    pub bytes: Vec<u8>,
    /// None proposes a speed from the recording's pitch.
    pub rpm: Option<u32>,
    pub load: EngineLoad,
    pub gear: Option<u8>,
    pub cylinders: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreparedEngine {
    pub rpm: u32,
    pub load: EngineLoad,
    pub gear: Option<u8>,
    pub bytes: Vec<u8>,
    pub frames: u64,
    pub sample_rate: u32,
    pub guessed_frequency_hz: Option<f64>,
    /// The one gain shared by every recording in this set.
    pub gain: f32,
}

fn audio_limit(message: impl Into<String>) -> Problem {
    Problem::new("E_AUDIO_LIMIT", message)
}

fn decode_error() -> Problem {
    Problem::new("E_AUDIO_DECODE", "This sound could not be read. Use a valid WAV, OGG, FLAC, or MP3 file.")
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn check_format(channels: u16, rate: u32, frames: u64, limits: Limits) -> Result<(), Problem> {
    if channels == 0 || channels > limits.max_channels || rate == 0 || rate > limits.max_sample_rate
        || frames > limits.max_audio_frames
    {
        return Err(audio_limit("This sound's channel count, sample rate, or length is too large to open safely."));
    }
    Ok(())
}

fn check_wav(bytes: &[u8], limits: Limits) -> Result<(), Problem> {
    if bytes.len() < 12 || bytes.get(0..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(decode_error());
    }
    let riff_size = le_u32(bytes, 4).ok_or_else(decode_error)? as usize;
    if riff_size > limits.max_input_bytes { return Err(audio_limit("This WAV header is too large.")); }
    let mut at = 12usize;
    let mut format = None;
    let mut data_bytes = None;
    while at + 8 <= bytes.len() {
        let size = le_u32(bytes, at + 4).ok_or_else(decode_error)? as usize;
        let start = at + 8;
        let end = start.checked_add(size).ok_or_else(|| audio_limit("This WAV chunk is too large."))?;
        if size > limits.max_input_bytes { return Err(audio_limit("This WAV chunk is too large.")); }
        if end > bytes.len() { return Err(decode_error()); }
        match bytes.get(at..at + 4) {
            Some(b"fmt ") => {
                if size < 16 { return Err(decode_error()); }
                format = Some((le_u16(bytes, start + 2).ok_or_else(decode_error)?,
                    le_u32(bytes, start + 4).ok_or_else(decode_error)?,
                    le_u16(bytes, start + 14).ok_or_else(decode_error)?));
            }
            Some(b"data") => data_bytes = Some(size),
            _ => {}
        }
        at = end + (size & 1);
    }
    let (channels, rate, bits) = format.ok_or_else(decode_error)?;
    if bits == 0 || bits % 8 != 0 { return Err(decode_error()); }
    let frame_bytes = u64::from(channels) * u64::from(bits / 8);
    if frame_bytes == 0 { return Err(decode_error()); }
    let frames = data_bytes.ok_or_else(decode_error)? as u64 / frame_bytes;
    check_format(channels, rate, frames, limits)
}

fn check_flac(bytes: &[u8], limits: Limits) -> Result<(), Problem> {
    if bytes.len() < 42 || bytes.get(0..4) != Some(b"fLaC") { return Err(decode_error()); }
    let mut at = 4usize;
    let mut stream = None;
    loop {
        if at + 4 > bytes.len() { return Err(decode_error()); }
        let header = bytes[at];
        let size = (usize::from(bytes[at + 1]) << 16) | (usize::from(bytes[at + 2]) << 8) | usize::from(bytes[at + 3]);
        let start = at + 4;
        let end = start.checked_add(size).ok_or_else(|| audio_limit("This FLAC header is too large."))?;
        if size > limits.max_input_bytes { return Err(audio_limit("This FLAC header is too large.")); }
        if end > bytes.len() { return Err(decode_error()); }
        if header & 0x7f == 0 {
            if size < 34 { return Err(decode_error()); }
            let packed = u64::from(be_u32(bytes, start + 10).ok_or_else(decode_error)?) << 32
                | u64::from(be_u32(bytes, start + 14).ok_or_else(decode_error)?);
            let rate = (packed >> 44) as u32;
            let channels = ((packed >> 41) & 7) as u16 + 1;
            let frames = packed & 0x0f_ffff_ffff;
            stream = Some((channels, rate, frames));
        }
        at = end;
        if header & 0x80 != 0 { break; }
    }
    let (channels, rate, frames) = stream.ok_or_else(decode_error)?;
    check_format(channels, rate, frames, limits)
}

fn check_ogg(bytes: &[u8], limits: Limits) -> Result<(), Problem> {
    if bytes.len() < 30 || bytes.get(0..4) != Some(b"OggS") { return Err(decode_error()); }
    let search_end = bytes.len().min(65_536);
    let at = bytes[..search_end].windows(7).position(|w| w == b"\x01vorbis").ok_or_else(decode_error)?;
    let channels = u16::from(*bytes.get(at + 7 + 4).ok_or_else(decode_error)?);
    let rate = le_u32(bytes, at + 7 + 5).ok_or_else(decode_error)?;
    // The total is checked again while decoding; the identification header has no trustworthy total.
    check_format(channels, rate, 0, limits)
}

fn check_mp3(bytes: &[u8], limits: Limits) -> Result<(), Problem> {
    let tag = nanomp3::id3v2_len(bytes);
    if tag > bytes.len() || tag > limits.max_input_bytes { return Err(audio_limit("This MP3 tag is too large.")); }
    let mut frames = 0u64;
    let mut format = None;
    for frame in nanomp3::frames(bytes) {
        let channels = match frame.channels { nanomp3::Channels::Mono => 1, nanomp3::Channels::Stereo => 2 };
        format = Some((channels, frame.sample_rate));
        frames = frames.saturating_add(frame.samples as u64);
        if frames > limits.max_audio_frames { return Err(audio_limit("This MP3 is too long to open safely.")); }
    }
    let (channels, rate) = format.ok_or_else(decode_error)?;
    check_format(channels, rate, frames, limits)
}

fn push_sample(samples: &mut Vec<f32>, sample: f32, channels: u16, limits: Limits) -> Result<(), Problem> {
    if samples.len() as u64 >= limits.max_audio_frames.saturating_mul(u64::from(channels)) {
        return Err(audio_limit("This sound is too long to open safely."));
    }
    samples.push(if sample.is_finite() { sample } else { 0.0 });
    Ok(())
}

fn decode_mp3(bytes: &[u8], limits: Limits) -> Result<Audio, Problem> {
    let mut reader = nanomp3::SliceReader::<f32>::with_options(bytes, nanomp3::Options::default().skip_scan(true));
    let channels = match reader.channels().ok_or_else(decode_error)? {
        nanomp3::Channels::Mono => 1,
        nanomp3::Channels::Stereo => 2,
    };
    let sample_rate = reader.sample_rate();
    check_format(channels, sample_rate, 0, limits)?;
    let mut samples = Vec::new();
    while let Some(frame) = reader.read_frame().map_err(|_| decode_error())? {
        for &sample in frame { push_sample(&mut samples, sample, channels, limits)?; }
    }
    if samples.is_empty() { return Err(decode_error()); }
    Ok(Audio { samples, channels, sample_rate })
}

/// Read WAV, OGG Vorbis, FLAC, or MP3 without trusting header sizes.
pub fn decode_audio(bytes: &[u8], limits: Limits) -> Result<Audio, Problem> {
    decode(bytes, limits, false)
}

/// `stereo`: more than two channels are mixed down while reading, so they never take their memory.
fn decode(bytes: &[u8], limits: Limits, stereo: bool) -> Result<Audio, Problem> {
    if bytes.len() > limits.max_input_bytes { return Err(audio_limit("This sound is too large to open safely.")); }
    if bytes.starts_with(b"RIFF") {
        check_wav(bytes, limits)?;
    } else if bytes.starts_with(b"fLaC") {
        check_flac(bytes, limits)?;
    } else if bytes.starts_with(b"OggS") {
        check_ogg(bytes, limits)?;
    } else {
        check_mp3(bytes, limits)?;
        return decode_mp3(bytes, limits);
    }

    let mut reader = audrey::Reader::new(Cursor::new(bytes)).map_err(|_| decode_error())?;
    let description = reader.description();
    let channels = description.channel_count() as u16;
    let sample_rate = description.sample_rate();
    check_format(channels, sample_rate, 0, limits)?;
    let mix = stereo && channels > 2;
    let out_channels = if mix { 2 } else { channels };
    let mut samples = Vec::new();
    let mut frame = Vec::with_capacity(usize::from(channels));
    for sample in reader.samples::<f32>() {
        let sample = sample.map_err(|_| decode_error())?;
        if !mix {
            push_sample(&mut samples, sample, channels, limits)?;
            continue;
        }
        frame.push(if sample.is_finite() { sample } else { 0.0 });
        if frame.len() == usize::from(channels) {
            for sample in mix_down(&frame) {
                push_sample(&mut samples, sample, out_channels, limits)?;
            }
            frame.clear();
        }
    }
    if samples.is_empty() || !frame.is_empty() || samples.len() % usize::from(out_channels) != 0 {
        return Err(decode_error());
    }
    Ok(Audio { samples, channels: out_channels, sample_rate })
}

/// The first two channels stay left and right; the others (centre, rear ...) go to both.
fn mix_down(frame: &[f32]) -> [f32; 2] {
    const SHARE: f32 = 0.707;
    let others: f32 = frame[2..].iter().sum::<f32>() * SHARE;
    let weight = 1.0 + SHARE * (frame.len() - 2) as f32;
    [(frame[0] + others) / weight, (frame[1] + others) / weight]
}

/// To another sample rate: between two samples when it rises, their mean over each step when it falls.
fn resample(audio: &mut Audio, rate: u32) {
    let channels = usize::from(audio.channels);
    let frames = audio.frames() as usize;
    let step = f64::from(audio.sample_rate) / f64::from(rate);
    let count = ((frames as f64 / step).round() as usize).max(1);
    let mut samples = Vec::with_capacity(count * channels);
    for i in 0..count {
        let from = i as f64 * step;
        let to = (from + step.max(1.0)).min(frames as f64);
        for channel in 0..channels {
            let at = |frame: usize| f64::from(audio.samples[frame.min(frames - 1) * channels + channel]);
            let value = if step > 1.0 {
                let (mut sum, mut position) = (0.0, from);
                while position < to - 1e-9 {
                    let next = (position.floor() + 1.0).min(to);
                    sum += at(position as usize) * (next - position);
                    position = next;
                }
                sum / (to - from).max(1e-9)
            } else {
                let (left, part) = (from as usize, from.fract());
                at(left) * (1.0 - part) + at(left + 1) * part
            };
            samples.push(value as f32);
        }
    }
    audio.samples = samples;
    audio.sample_rate = rate;
}

fn validate_audio(audio: &Audio, limits: Limits) -> Result<(), Problem> {
    check_format(audio.channels, audio.sample_rate, audio.frames(), limits)?;
    if audio.samples.len() % usize::from(audio.channels) != 0 || audio.samples.is_empty() {
        return Err(Problem::new("E_AUDIO_DECODE", "The sound has an invalid sample buffer."));
    }
    Ok(())
}

fn trim(audio: &mut Audio) -> Result<(), Problem> {
    let channels = usize::from(audio.channels);
    let frames = audio.frames() as usize;
    let audible = |frame: usize| audio.samples[frame * channels..(frame + 1) * channels]
        .iter().any(|s| s.abs() > 0.001);
    let Some(first) = (0..frames).find(|&i| audible(i)) else {
        return Err(Problem::new("E_AUDIO_SILENCE", "This sound is silent."));
    };
    let last = (0..frames).rev().find(|&i| audible(i)).unwrap_or(first);
    let padding = (audio.sample_rate / 200) as usize; // keep 5 ms around the sound
    let start = first.saturating_sub(padding);
    let end = (last + 1 + padding).min(frames);
    cut(audio, start, end);
    Ok(())
}

/// Keeps the frames from `start` to `end`, without a second copy of the sound.
fn cut(audio: &mut Audio, start: usize, end: usize) {
    let channels = usize::from(audio.channels);
    audio.samples.truncate(end * channels);
    audio.samples.drain(..start * channels);
}

fn peak(audio: &Audio) -> f32 {
    audio.samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()))
}

fn gain(audio: &mut Audio, gain: f32) {
    if gain.is_finite() && gain > 0.0 {
        for sample in &mut audio.samples { *sample = (*sample * gain).clamp(-1.0, 1.0); }
    }
}

pub fn measure_loop(audio: &Audio, start: u64, end: u64) -> Result<ClickReport, Problem> {
    validate_audio(audio, Limits::default())?;
    let channels = usize::from(audio.channels);
    if start >= end || end > audio.frames() || end - start < 2 {
        return Err(Problem::new("E_AUDIO_LOOP", "The loop must contain at least two frames inside the sound."));
    }
    let first = start as usize * channels;
    let last = end as usize * channels - channels;
    let seam_jump = audio.samples[first..first + channels].iter().zip(&audio.samples[last..last + channels])
        .map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    let mut steps = Vec::new();
    let radius = 256u64.min((end - start) / 2);
    for frame in start..start + radius {
        let at = frame as usize * channels;
        steps.push(audio.samples[at..at + channels].iter().zip(&audio.samples[at + channels..at + 2 * channels])
            .map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max));
    }
    for frame in end - radius..end - 1 {
        let at = frame as usize * channels;
        steps.push(audio.samples[at..at + channels].iter().zip(&audio.samples[at + channels..at + 2 * channels])
            .map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max));
    }
    let typical_step = if steps.is_empty() { 0.0 } else { steps.iter().sum::<f32>() / steps.len() as f32 };
    let clicked = seam_jump > typical_step * 4.0 + 0.01;
    Ok(ClickReport { seam_jump, typical_step, clicked, repaired: false })
}

/// Repair a seam by overlaying its tail on its head with a short linear blend.
/// The loop becomes `blend_frames` shorter; both joins then use adjacent original samples.
pub fn repair_loop(audio: &mut Audio, start: u64, end: u64, blend_frames: u64) -> Result<ClickReport, Problem> {
    let report = measure_loop(audio, start, end)?;
    if !report.clicked { return Ok(report); }
    let channels = usize::from(audio.channels);
    let length = (end - start) as usize;
    let blend = (blend_frames as usize).clamp(1, length / 2);
    if blend < 2 { return Ok(report); }
    let loop_start = start as usize * channels;
    let loop_end = end as usize * channels;
    let original = audio.samples[loop_start..loop_end].to_vec();
    let mut replacement = Vec::with_capacity((length - blend) * channels);
    for i in 0..blend {
        let t = i as f32 / (blend - 1) as f32;
        for channel in 0..channels {
            let head = original[i * channels + channel];
            let tail = original[(length - blend + i) * channels + channel];
            replacement.push(tail * (1.0 - t) + head * t);
        }
    }
    replacement.extend_from_slice(&original[blend * channels..(length - blend) * channels]);
    let mut samples = Vec::with_capacity(audio.samples.len() - blend * channels);
    samples.extend_from_slice(&audio.samples[..loop_start]);
    samples.extend_from_slice(&replacement);
    samples.extend_from_slice(&audio.samples[loop_end..]);
    audio.samples = samples;
    Ok(ClickReport { repaired: true, ..report })
}

/// Trim, level, and encode a sound. Looped sounds become the exact whole-file loop the game repeats.
pub fn prepare_sound(bytes: &[u8], options: &SoundOptions, limits: Limits) -> Result<PreparedSound, Problem> {
    let mut audio = decode(bytes, limits, true)?;
    let source_frames = audio.frames();
    let start = options.start.unwrap_or(0).min(source_frames);
    let end = options.end.unwrap_or(source_frames).min(source_frames);
    if start >= end || options.start.is_some_and(|s| s > source_frames) || options.end.is_some_and(|e| e > source_frames) {
        return Err(Problem::new("E_AUDIO_TRIM", "The chosen start and end lie outside the sound."));
    }
    cut(&mut audio, start as usize, end as usize);
    if options.trim && options.start.is_none() && options.end.is_none() { trim(&mut audio)?; }
    let mut click_repaired = false;
    if options.looped {
        let start = options.loop_start.unwrap_or(0);
        let end = options.loop_end.unwrap_or(audio.frames());
        if start >= end || end > audio.frames() {
            return Err(Problem::new("E_AUDIO_LOOP", "The loop points are outside the sound."));
        }
        cut(&mut audio, start as usize, end as usize);
    }
    // Every finished sound is one the game plays well: after the cuts, which count the file's own frames.
    if !(8000..=GAME_RATE).contains(&audio.sample_rate) {
        resample(&mut audio, GAME_RATE);
    }
    if options.looped {
        let blend = u64::from(audio.sample_rate / 100).max(1);
        let frames = audio.frames();
        click_repaired = repair_loop(&mut audio, 0, frames, blend)?.repaired;
    }
    if options.normalize {
        let peak = peak(&audio);
        if peak > 0.0 { gain(&mut audio, 0.95 / peak); }
    }
    validate_audio(&audio, limits)?;
    let format = match options.format {
        SoundFormat::Ogg => SoundFileFormat::Ogg,
        SoundFormat::Wav => SoundFileFormat::Wav,
        SoundFormat::Auto if options.looped && audio.seconds() <= 10.0 => SoundFileFormat::Wav,
        SoundFormat::Auto => SoundFileFormat::Ogg,
    };
    let bytes = match format { SoundFileFormat::Ogg => encode_ogg(&audio)?, SoundFileFormat::Wav => encode_wav(&audio)? };
    if bytes.len() > GAME_BYTES {
        return Err(audio_limit("This sound is longer than the game takes (16 MiB). Shorten it, or save it as OGG."));
    }
    Ok(PreparedSound {
        bytes, format, frames: audio.frames(), sample_rate: audio.sample_rate,
        channels: audio.channels, click_repaired,
    })
}

/// The game's own sounds play at this rate at most, and it takes no file larger than this.
const GAME_RATE: u32 = 48_000;
const GAME_BYTES: usize = 16 << 20;

pub fn encode_wav(audio: &Audio) -> Result<Vec<u8>, Problem> {
    validate_audio(audio, Limits::default())?;
    let mut cursor = Cursor::new(Vec::new());
    {
        let spec = hound::WavSpec {
            channels: audio.channels, sample_rate: audio.sample_rate,
            bits_per_sample: 16, sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(&mut cursor, spec)
            .map_err(|_| Problem::new("E_AUDIO_ENCODE", "This sound could not be written as WAV."))?;
        for &sample in &audio.samples {
            let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            writer.write_sample(value).map_err(|_| Problem::new("E_AUDIO_ENCODE", "This sound could not be written as WAV."))?;
        }
        writer.finalize().map_err(|_| Problem::new("E_AUDIO_ENCODE", "This sound could not be written as WAV."))?;
    }
    Ok(cursor.into_inner())
}

pub fn encode_ogg(audio: &Audio) -> Result<Vec<u8>, Problem> {
    validate_audio(audio, Limits::default())?;
    let rate = NonZeroU32::new(audio.sample_rate)
        .ok_or_else(|| Problem::new("E_AUDIO_ENCODE", "The sound has no valid sample rate."))?;
    let channels = NonZeroU8::new(audio.channels as u8)
        .ok_or_else(|| Problem::new("E_AUDIO_ENCODE", "The sound has no valid channel count."))?;
    let mut encoder = vorbis_enc::EncoderBuilder::new(rate, channels, Vec::new())
        .bitrate_management_strategy(vorbis_enc::BitrateManagementStrategy::QualityVbr { target_quality: 0.5 })
        .build().map_err(|_| Problem::new("E_AUDIO_ENCODE", "This sample rate or channel count cannot be written as OGG Vorbis."))?;
    let channel_count = usize::from(audio.channels);
    let mut planes: Vec<Vec<f32>> = vec![Vec::new(); channel_count];
    // In blocks, so that the sound is not held twice.
    for block in audio.samples.chunks(channel_count * 4096) {
        for (channel, plane) in planes.iter_mut().enumerate() {
            plane.clear();
            plane.extend(block.chunks_exact(channel_count).map(|frame| {
                let sample = frame[channel];
                if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 }
            }));
        }
        encoder.encode_audio_block(planes.iter().map(Vec::as_slice))
            .map_err(|_| Problem::new("E_AUDIO_ENCODE", "This sound could not be written as OGG Vorbis."))?;
    }
    encoder.finish().map_err(|_| Problem::new("E_AUDIO_ENCODE", "This sound could not be written as OGG Vorbis."))
}

/// Propose the recording's true engine speed from its fundamental pitch (four-stroke firing frequency).
pub fn guess_engine_rpm(audio: &Audio, cylinders: u8) -> Result<PitchGuess, Problem> {
    validate_audio(audio, Limits::default())?;
    if cylinders == 0 { return Err(Problem::new("E_ENGINE_SPEED", "The engine must have at least one cylinder.")); }
    let channels = usize::from(audio.channels);
    let count = (audio.frames() as usize).min(16_384);
    if count < 64 { return Err(Problem::new("E_ENGINE_SPEED", "The recording is too short to guess its engine speed.")); }
    let mut mono: Vec<f32> = audio.samples[..count * channels].chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32).collect();
    let mean = mono.iter().sum::<f32>() / mono.len() as f32;
    for sample in &mut mono { *sample -= mean; }
    let min_lag = (audio.sample_rate / 500).max(2) as usize;
    let max_lag = ((audio.sample_rate / 40) as usize).min(count / 2);
    if min_lag >= max_lag { return Err(Problem::new("E_ENGINE_SPEED", "The recording is too short to guess its engine speed.")); }
    let mut correlations = vec![0.0f32; max_lag + 1];
    for lag in min_lag..=max_lag {
        let mut product = 0.0f64;
        let mut left = 0.0f64;
        let mut right = 0.0f64;
        for i in 0..count - lag {
            let a = f64::from(mono[i]);
            let b = f64::from(mono[i + lag]);
            product += a * b;
            left += a * a;
            right += b * b;
        }
        correlations[lag] = if left > 0.0 && right > 0.0 { (product / (left * right).sqrt()) as f32 } else { 0.0 };
    }
    let best = (min_lag..=max_lag).fold(0.0f32, |best, lag| best.max(correlations[lag]));
    if best < 0.35 { return Err(Problem::new("E_ENGINE_SPEED", "The engine pitch is not clear enough to guess.")); }
    let mut chosen = min_lag;
    for lag in min_lag + 1..max_lag {
        if correlations[lag] >= correlations[lag - 1] && correlations[lag] >= correlations[lag + 1]
            && correlations[lag] >= best * 0.90
        { chosen = lag; break; }
    }
    if chosen == min_lag {
        chosen = (min_lag..=max_lag).max_by(|a, b| correlations[*a].total_cmp(&correlations[*b])).unwrap_or(min_lag);
    }
    let mut refined = chosen as f64;
    if chosen > min_lag && chosen < max_lag {
        let left = correlations[chosen - 1];
        let middle = correlations[chosen];
        let right = correlations[chosen + 1];
        let denominator = left - 2.0 * middle + right;
        if denominator.abs() > f32::EPSILON {
            refined += (0.5 * (left - right) / denominator).clamp(-0.5, 0.5) as f64;
        }
    }
    let frequency = f64::from(audio.sample_rate) / refined;
    let exact_rpm = frequency * 120.0 / f64::from(cylinders);
    if !exact_rpm.is_finite() || exact_rpm < 200.0 || exact_rpm > 20_000.0 {
        return Err(Problem::new("E_ENGINE_SPEED", "The guessed engine speed is outside 200 to 20000 RPM."));
    }
    Ok(PitchGuess { frequency_hz: frequency, rpm: exact_rpm.round() as u32, cylinders, confidence: best })
}

fn mono(audio: &Audio) -> Audio {
    if audio.channels == 1 { return audio.clone(); }
    let channels = usize::from(audio.channels);
    Audio {
        samples: audio.samples.chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32).collect(),
        channels: 1,
        sample_rate: audio.sample_rate,
    }
}

/// Prepare one engine set with exact per-file speeds and one shared gain, never one gain per file.
pub fn prepare_engine_set(recordings: &[EngineRecording], limits: Limits) -> Result<Vec<PreparedEngine>, Problem> {
    if recordings.is_empty() || recordings.len() > 16 {
        return Err(Problem::new("E_ENGINE_SET", "One engine speed set needs between 1 and 16 recordings."));
    }
    let mut prepared = Vec::with_capacity(recordings.len());
    let mut audios = Vec::with_capacity(recordings.len());
    for recording in recordings {
        let audio = mono(&decode(&recording.bytes, limits, true)?);
        if !(8000..=96_000).contains(&audio.sample_rate) {
            return Err(audio_limit("Engine recordings must use a sample rate from 8000 to 96000 Hz."));
        }
        if !(0.1..=10.0).contains(&audio.seconds()) {
            return Err(Problem::new("E_ENGINE_LENGTH", "Each engine recording must be between 0.1 and 10 seconds long."));
        }
        let guess = if recording.rpm.is_none() { Some(guess_engine_rpm(&audio, recording.cylinders)?) } else { None };
        let rpm = recording.rpm.unwrap_or_else(|| guess.as_ref().map_or(0, |g| g.rpm));
        if !(200..=20_000).contains(&rpm) {
            return Err(Problem::new("E_ENGINE_SPEED", "Engine speed must be a whole number from 200 to 20000 RPM."));
        }
        if prepared.iter().any(|p: &PreparedEngine| p.rpm == rpm && p.load == recording.load && p.gear == recording.gear) {
            return Err(Problem::new("E_MEDIA_EXISTS", "Two recordings in this set have the same speed, load, and gear."));
        }
        let guessed_frequency_hz = guess.as_ref().map(|g| g.frequency_hz);
        audios.push(audio);
        prepared.push(PreparedEngine {
            rpm, load: recording.load, gear: recording.gear, bytes: Vec::new(), frames: 0,
            sample_rate: 0, guessed_frequency_hz, gain: 1.0,
        });
    }
    for audio in &mut audios {
        trim(audio)?;
        if !(0.1..=10.0).contains(&audio.seconds()) {
            return Err(Problem::new("E_ENGINE_LENGTH", "The trimmed engine loop must be between 0.1 and 10 seconds long."));
        }
        let blend = u64::from(audio.sample_rate / 100).max(1);
        let frames = audio.frames();
        repair_loop(audio, 0, frames, blend)?;
    }
    let set_peak = audios.iter().fold(0.0f32, |current, audio| current.max(peak(audio)));
    let shared_gain = if set_peak > 0.0 { 0.95 / set_peak } else { 1.0 };
    for (audio, output) in audios.iter_mut().zip(&mut prepared) {
        gain(audio, shared_gain);
        output.frames = audio.frames();
        output.sample_rate = audio.sample_rate;
        output.gain = shared_gain;
        output.bytes = encode_wav(audio)?;
        if output.bytes.len() > 4 * 1024 * 1024 {
            return Err(audio_limit("An engine recording is larger than the game's 4 MiB limit."));
        }
    }
    Ok(prepared)
}
