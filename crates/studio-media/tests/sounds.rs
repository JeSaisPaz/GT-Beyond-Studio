use std::io::Cursor;
use studio_media::{decode_audio, encode_ogg, encode_wav, guess_engine_rpm, measure_loop, prepare_engine_set, prepare_sound, repair_loop, Audio, EngineLoad, EngineRecording, Limits, SoundFileFormat, SoundOptions};

fn wav(seconds: f32, hz: f32, rate: u32, amplitude: f32, leading_silence: usize) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let spec = hound::WavSpec { channels: 1, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
    for _ in 0..leading_silence { writer.write_sample(0i16).unwrap(); }
    for i in 0..(seconds * rate as f32) as usize {
        let sample = (i as f32 * hz * std::f32::consts::TAU / rate as f32).sin() * amplitude;
        writer.write_sample((sample * i16::MAX as f32) as i16).unwrap();
    }
    writer.finalize().unwrap();
    bytes.into_inner()
}

#[test]
fn ogg_is_written_and_read_back() {
    let audio = decode_audio(&wav(0.25, 440.0, 44_100, 0.4, 0), Limits::default()).unwrap();
    let ogg = encode_ogg(&audio).unwrap();
    assert_eq!(&ogg[..4], b"OggS");
    let decoded = decode_audio(&ogg, Limits::default()).unwrap();
    assert_eq!(decoded.sample_rate, 44_100);
    assert_eq!(decoded.channels, 1);
    assert!(decoded.frames() > 8_000);
}

#[test]
fn a_short_loop_is_sample_exact_wav() {
    let options = SoundOptions { looped: true, ..SoundOptions::default() };
    let out = prepare_sound(&wav(0.2, 443.0, 44_100, 0.4, 0), &options, Limits::default()).unwrap();
    assert_eq!(out.format, SoundFileFormat::Wav);
    let decoded = decode_audio(&out.bytes, Limits::default()).unwrap();
    assert!(!measure_loop(&decoded, 0, decoded.frames()).unwrap().clicked);
}

#[test]
fn trims_and_evens_volume() {
    let options = SoundOptions { normalize: true, ..SoundOptions::default() };
    let out = prepare_sound(&wav(0.2, 440.0, 44_100, 0.1, 4_410), &options, Limits::default()).unwrap();
    let audio = decode_audio(&out.bytes, Limits::default()).unwrap();
    let peak = audio.samples.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
    assert!((peak - 0.95).abs() < 0.03, "peak was {peak}");
    assert!(audio.frames() < 10_000, "leading silence was not trimmed");
}

#[test]
fn loop_click_is_measured_and_repaired_by_a_short_blend() {
    let rate = 44_100;
    let frames = rate / 4;
    let samples: Vec<f32> = (0..frames).map(|i| {
        (i as f32 * 443.0 * std::f32::consts::TAU / rate as f32).sin() * 0.8
    }).collect();
    let mut audio = Audio { samples, channels: 1, sample_rate: rate };
    let before = repair_loop(&mut audio, 0, frames as u64, 64).unwrap();
    assert!(before.clicked, "seam {} vs step {}", before.seam_jump, before.typical_step);
    let repaired_frames = audio.frames();
    let after = repair_loop(&mut audio, 0, repaired_frames, 64).unwrap();
    assert!(!after.clicked, "seam {} vs step {}", after.seam_jump, after.typical_step);
    assert!(after.seam_jump < before.seam_jump);
    assert_eq!(audio.frames(), frames as u64 - 64);
    let decoded = decode_audio(&encode_wav(&audio).unwrap(), Limits::default()).unwrap();
    assert!(!measure_loop(&decoded, 0, decoded.frames()).unwrap().clicked);
}

#[test]
fn engine_set_keeps_exact_speeds_and_uses_one_shared_gain() {
    let recordings = vec![
        EngineRecording { source_name: "low.wav".into(), bytes: wav(0.2, 100.0, 44_100, 0.1, 0), rpm: None, load: EngineLoad::On, gear: None, cylinders: 4 },
        EngineRecording { source_name: "high.wav".into(), bytes: wav(0.2, 200.0, 44_100, 0.2, 0), rpm: Some(3012), load: EngineLoad::On, gear: None, cylinders: 4 },
    ];
    let outputs = prepare_engine_set(&recordings, Limits::default()).unwrap();
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[1].rpm, 3012);
    assert!((f64::from(outputs[0].rpm) - 3000.0).abs() / 3000.0 < 0.03);
    assert_eq!(outputs[0].gain, outputs[1].gain);
    for output in outputs {
        let decoded = decode_audio(&output.bytes, Limits::default()).unwrap();
        assert_eq!(decoded.channels, 1);
        assert!(!measure_loop(&decoded, 0, decoded.frames()).unwrap().clicked);
    }
}

#[test]
fn pitch_proposal_is_within_three_percent() {
    let rate = 44_100;
    let audio = Audio {
        samples: (0..rate / 2).map(|i| (i as f32 * 100.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5).collect(),
        channels: 1,
        sample_rate: rate,
    };
    let guess = guess_engine_rpm(&audio, 4).unwrap();
    assert!((guess.rpm as f64 - 3000.0).abs() / 3000.0 < 0.03, "guess was {:?}", guess);
    assert!(guess.rpm >= 200 && guess.rpm <= 20_000);
}

#[test]
fn start_and_end_keep_exactly_that_part_and_refuse_outside() {
    let bytes = wav(1.0, 440.0, 44_100, 0.5, 0);
    let options = SoundOptions { start: Some(4_410), end: Some(44_100), trim: false, normalize: false, format: studio_media::SoundFormat::Wav, ..SoundOptions::default() };
    let prepared = prepare_sound(&bytes, &options, Limits::default()).unwrap();
    assert_eq!(prepared.frames, 44_100 - 4_410);
    let bad = SoundOptions { start: Some(44_100), end: Some(44_100), ..SoundOptions::default() };
    assert_eq!(prepare_sound(&bytes, &bad, Limits::default()).unwrap_err().code, "E_AUDIO_TRIM");
    let outside = SoundOptions { start: None, end: Some(44_100 * 3), ..SoundOptions::default() };
    assert_eq!(prepare_sound(&bytes, &outside, Limits::default()).unwrap_err().code, "E_AUDIO_TRIM");
}

#[test]
fn reads_flac_and_mp3_tones() {
    for bytes in [
        &include_bytes!("fixtures/tone.flac")[..],
        &include_bytes!("fixtures/tone.mp3")[..],
    ] {
        let audio = decode_audio(bytes, Limits::default()).unwrap();
        assert_eq!(audio.sample_rate, 44_100);
        assert_eq!(audio.channels, 1);
        assert!(audio.frames() > 8_000);
    }
}

#[test]
fn huge_audio_headers_are_refused_before_decoding() {
    let mut bytes = b"RIFF\xff\xff\xff\xffWAVEfmt ".to_vec();
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&u16::MAX.to_le_bytes());
    bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(decode_audio(&bytes, Limits::default()).unwrap_err().code, "E_AUDIO_LIMIT");
}
