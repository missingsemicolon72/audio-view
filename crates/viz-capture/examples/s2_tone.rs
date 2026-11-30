//! Spike S2 helper: plays a quiet sine tone on the default output device so that loopback
//! capture can be checked against a known signal.
//!
//! Shared mode only. It never changes volume, mute or the device choice (G3), and the level is
//! capped at MAX_AMPLITUDE. Announce before running it (owner's rule: warn one message ahead).
//!
//!   cargo run -p viz-capture --example s2_tone -- --seconds 5

use std::f32::consts::TAU;
use std::process::ExitCode;
use std::time::Duration;

use viz_capture::{CHANNELS, SAMPLE_RATE_HZ, to_dbfs};
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

const USAGE: &str = "\
Usage: s2_tone [options]

  --seconds <n>         Tone length, 1 to 60 (default 5)
  --frequency-hz <f>    20 to 20000 (default 440)
  --amplitude <a>       Linear, 0 to 0.2 (default 0.05, about -26 dBFS)";

const DEFAULT_SECONDS: u32 = 5;
const SECONDS_RANGE: std::ops::RangeInclusive<u32> = 1..=60;
const DEFAULT_FREQUENCY_HZ: f32 = 440.0;
const FREQUENCY_RANGE_HZ: std::ops::RangeInclusive<f32> = 20.0..=20_000.0;
/// About -26 dBFS: clearly measurable, quiet on speakers.
const DEFAULT_AMPLITUDE: f32 = 0.05;
/// Hard cap, about -14 dBFS.
const MAX_AMPLITUDE: f32 = 0.2;
/// Fade in and out over this long to avoid clicks, in seconds.
const FADE_SECONDS: f32 = 0.02;
/// Longest wait for the device to ask for more audio, in milliseconds.
const EVENT_TIMEOUT_MS: u32 = 1000;
const BYTES_PER_SAMPLE: usize = 4;

struct Options {
    seconds: u32,
    frequency_hz: f32,
    amplitude: f32,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        seconds: DEFAULT_SECONDS,
        frequency_hz: DEFAULT_FREQUENCY_HZ,
        amplitude: DEFAULT_AMPLITUDE,
    };
    let mut rest = args.into_iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or(format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--seconds" => {
                let n: u32 = value.parse().map_err(|_| "--seconds: not a number")?;
                if !SECONDS_RANGE.contains(&n) {
                    return Err(format!("--seconds must be in {SECONDS_RANGE:?}"));
                }
                options.seconds = n;
            }
            "--frequency-hz" => {
                let f: f32 = value.parse().map_err(|_| "--frequency-hz: not a number")?;
                if !FREQUENCY_RANGE_HZ.contains(&f) {
                    return Err(format!("--frequency-hz must be in {FREQUENCY_RANGE_HZ:?}"));
                }
                options.frequency_hz = f;
            }
            "--amplitude" => {
                let a: f32 = value.parse().map_err(|_| "--amplitude: not a number")?;
                if !(0.0..=MAX_AMPLITUDE).contains(&a) {
                    return Err(format!("--amplitude must be between 0 and {MAX_AMPLITUDE}"));
                }
                options.amplitude = a;
            }
            other => return Err(format!("unknown option {other:?}")),
        }
    }
    Ok(options)
}

fn play(options: &Options) -> Result<(), Box<dyn std::error::Error>> {
    let com = wasapi::initialize_mta();
    if com.is_err() {
        return Err(format!("could not initialise COM (HRESULT {:#010x})", com.0).into());
    }
    let device = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
    let mut client = device.get_iaudioclient()?;
    let (default_period, _) = client.get_device_period()?;
    let format = WaveFormat::new(
        32,
        32,
        SampleType::Float,
        SAMPLE_RATE_HZ as usize,
        CHANNELS,
        None,
    );
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: default_period,
    };
    client.initialize_client(&format, Direction::Render, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let render = client.get_audiorenderclient()?;
    let buffer_frames = client.get_buffer_size()? as usize;
    let mut bytes = vec![0u8; buffer_frames * CHANNELS * BYTES_PER_SAMPLE];

    println!(
        "playing {} Hz at {:.1} dBFS for {} s on {:?} (shared mode; volume untouched)",
        options.frequency_hz,
        to_dbfs(options.amplitude),
        options.seconds,
        device.get_friendlyname().unwrap_or_default(),
    );

    let total_frames = options.seconds as usize * SAMPLE_RATE_HZ as usize;
    let fade_frames = (FADE_SECONDS * SAMPLE_RATE_HZ as f32) as usize;
    let step = TAU * options.frequency_hz / SAMPLE_RATE_HZ as f32;
    let mut phase = 0.0f32;
    let mut written = 0usize;
    client.start_stream()?;
    while written < total_frames {
        event.wait_for_event(EVENT_TIMEOUT_MS)?;
        let space = client.get_available_space_in_frames()? as usize;
        let frames = space.min(total_frames - written);
        if frames == 0 {
            continue;
        }
        let (samples, _) =
            bytes[..frames * CHANNELS * BYTES_PER_SAMPLE].as_chunks_mut::<BYTES_PER_SAMPLE>();
        let (frame_slices, _) = samples.as_chunks_mut::<CHANNELS>();
        for (i, frame) in frame_slices.iter_mut().enumerate() {
            let n = written + i;
            let fade_in = n as f32 / fade_frames as f32;
            let fade_out = (total_frames - n) as f32 / fade_frames as f32;
            let envelope = fade_in.min(fade_out).min(1.0);
            let value = options.amplitude * envelope * phase.sin();
            phase = (phase + step) % TAU;
            for channel in frame {
                *channel = value.to_le_bytes();
            }
        }
        render.write_to_device(&bytes[..frames * CHANNELS * BYTES_PER_SAMPLE], None)?;
        written += frames;
    }
    // Let the device play out what is still buffered before stopping.
    std::thread::sleep(Duration::from_secs_f64(
        buffer_frames as f64 / f64::from(SAMPLE_RATE_HZ),
    ));
    client.stop_stream()?;
    println!("done");
    Ok(())
}

fn main() -> ExitCode {
    let options = match parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match play(&options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
