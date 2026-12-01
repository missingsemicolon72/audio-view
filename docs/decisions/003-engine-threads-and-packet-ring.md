# 003. Engine threads: rtrb packet ring, explicit-clock pipeline, silent fill-in frames

- Status: accepted
- Date: 2026-12-01

## Context

§4.2 asks for a capture thread that never blocks, allocates, locks or logs (G9), a lock-free SPSC ring to an analysis thread, and FeatureFrames at about 60 Hz that drop rather than queue. Spike S2 found that system-mix loopback sends **no packets at all** while nothing plays, so a renderer fed only by audio would freeze. Frames must carry capture timestamps (§4.4), and the DSP must stay deterministic and testable without audio hardware (G13).

`rtrb` and `ringbuf` were both pre-checked (MIT OR Apache-2.0).

## Decision

- **Ring:** `rtrb`. Each packet is downmixed to mono on the capture thread and written as a whole into a sample ring, then a mark (sample count, arrival time) goes into a second small ring. If either ring is full the packet is dropped and counted; the writer never waits. `rtrb` was chosen for its chunk API, which writes or reads a whole packet in one step without allocating.
- **Timestamps:** the capture thread stamps each packet with a monotonic clock (`Instant`) when it arrives. A frame's `t` is the stamp of its newest sample (packet arrival minus the samples after it).
- **Pipeline:** the analysis side is a plain struct that takes arrival and `now` times as arguments, so tests drive it with a synthetic clock. It decimates the ~94 analysis frames/s to 60/s on a fixed grid and keeps `t` strictly increasing.
- **Silence:** after 50 ms with no packet, the pipeline emits silent frames on the same 60 Hz grid.
- **Output:** a bounded `std::sync::mpsc::sync_channel` with `try_send`; a full channel drops the frame and counts it.
- **Device changes:** a default-render-device watcher sets a restart flag, and capture reopens on the new device. Any capture error waits 1 s (cut short by a device change) and reopens.

## Consequences

- The capture callback does one clock read, a downmix into a preallocated buffer, a ring write and an atomic add. The packet path is covered by an allocation-counting test.
- Measured latency covers arrival to frame output. It does not include WASAPI's own buffering before a packet arrives (about one 10 ms period) or the 43 ms analysis window itself.
- Arrival-time stamps carry the scheduling jitter of the capture thread. If that shows up as uneven frame times, switch to the WASAPI QPC position of each packet (needs a small `viz-capture` change, not a new ADR).
- After a pause, the analysis window still holds the last 43 ms from before it, so the first frame after audio resumes mixes old and new audio. Parked in `docs/ideas.md`; not visible at 60 fps in practice (unverified).
- Per-app capture is not restarted on device changes: process loopback is not tied to an output device.

## Verification (2026-12-01, `engine_monitor`, 75 s, system mix, music playing)

- Speakers → Bluetooth earphones: one restart, about 13 silent fill-in frames (about 0.2 s), then the earphones' level (about 20 dB louder, hardware volume; S2 finding 4).
- Back to speakers: the old device was invalidated (`0x88890004`, `AUDCLNT_E_DEVICE_INVALIDATED`), giving one error and one restart. Recovered within the same second, about 15 fill-in frames.
- No dropped packets or frames. Packet-arrival-to-frame latency: p50 7.0 ms, p95 12.3 ms, max 13.8 ms.
