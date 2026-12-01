//! Lock-free hand-off of captured audio from the capture thread to the analysis thread
//! (CLAUDE.md §4.2).
//!
//! Each packet travels as mono samples in one ring buffer plus a mark (sample count and
//! arrival time) in a second one. A packet is written whole or not at all: if either ring is
//! full, the packet is dropped and the writer never waits (G9: drop rather than block). So
//! every mark always describes exactly the samples written before it, and the reader can
//! give each sample its time.

use rtrb::{Consumer, Producer, RingBuffer};

use viz_dsp::downmix;

/// One packet's place in the sample ring.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mark {
    /// Mono samples the packet wrote.
    samples: u32,
    /// When the packet arrived, in seconds on the caller's clock.
    arrival_s: f64,
}

/// Capture-thread side. Owned by the capture thread; every method is allocation-free.
pub struct PacketWriter {
    samples: Producer<f32>,
    marks: Producer<Mark>,
    /// Downmix buffer, allocated once.
    mono: Vec<f32>,
}

/// Analysis-thread side.
pub struct PacketReader {
    samples: Consumer<f32>,
    marks: Consumer<Mark>,
}

/// Creates a connected writer and reader. `sample_capacity` is in mono samples, and also caps
/// the size of one packet; `packet_capacity` is the number of packets in flight.
pub fn packet_ring(sample_capacity: usize, packet_capacity: usize) -> (PacketWriter, PacketReader) {
    let (sample_tx, sample_rx) = RingBuffer::new(sample_capacity);
    let (mark_tx, mark_rx) = RingBuffer::new(packet_capacity);
    (
        PacketWriter {
            samples: sample_tx,
            marks: mark_tx,
            mono: vec![0.0; sample_capacity],
        },
        PacketReader {
            samples: sample_rx,
            marks: mark_rx,
        },
    )
}

impl PacketWriter {
    /// Downmixes one interleaved packet to mono and queues it with its arrival time.
    /// Returns false, without waiting, when there is no room and the packet was dropped.
    pub fn write(&mut self, interleaved: &[f32], channels: usize, arrival_s: f64) -> bool {
        let frames = downmix(interleaved, channels, &mut self.mono);
        let Ok(count) = u32::try_from(frames) else {
            return false;
        };
        if self.samples.slots() < frames || self.marks.slots() < 1 {
            return false;
        }
        let Ok(chunk) = self.samples.write_chunk_uninit(frames) else {
            return false;
        };
        chunk.fill_from_iter(self.mono[..frames].iter().copied());
        // The mark goes in after its samples; once the reader sees it, the samples are there.
        self.marks
            .push(Mark {
                samples: count,
                arrival_s,
            })
            .is_ok()
    }
}

impl PacketReader {
    /// Hands every queued packet to `on_packet` as up to two slices (the ring may wrap) plus
    /// its arrival time, oldest first. Returns the number of packets read.
    pub fn drain(&mut self, mut on_packet: impl FnMut([&[f32]; 2], f64)) -> usize {
        let mut packets = 0;
        while let Ok(mark) = self.marks.pop() {
            let Ok(chunk) = self.samples.read_chunk(mark.samples as usize) else {
                // Cannot happen: samples are always written before their mark.
                continue;
            };
            let (first, second) = chunk.as_slices();
            on_packet([first, second], mark.arrival_s);
            chunk.commit_all();
            packets += 1;
        }
        packets
    }

    /// The writer has been dropped (the capture thread ended).
    pub fn is_abandoned(&self) -> bool {
        self.marks.is_abandoned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(reader: &mut PacketReader) -> Vec<(Vec<f32>, f64)> {
        let mut out = Vec::new();
        reader.drain(|[a, b], t| out.push(([a, b].concat(), t)));
        out
    }

    #[test]
    fn packets_arrive_downmixed_in_order_with_their_times() {
        let (mut writer, mut reader) = packet_ring(16, 4);
        assert!(writer.write(&[1.0, 0.0, 0.5, 0.5], 2, 0.25));
        assert!(writer.write(&[-1.0, -1.0], 2, 0.5));
        assert_eq!(
            collect(&mut reader),
            vec![(vec![0.5, 0.5], 0.25), (vec![-1.0], 0.5)]
        );
        assert!(collect(&mut reader).is_empty());
    }

    #[test]
    fn a_full_ring_drops_whole_packets_without_blocking() {
        let (mut writer, mut reader) = packet_ring(4, 8);
        assert!(writer.write(&[0.1; 6], 2, 1.0)); // 3 mono samples
        assert!(
            !writer.write(&[0.2; 4], 2, 2.0),
            "2 more samples do not fit in 1 free slot"
        );
        assert!(writer.write(&[0.3; 2], 2, 3.0), "1 sample still fits");
        let got = collect(&mut reader);
        assert_eq!(
            got.len(),
            2,
            "the dropped packet left no partial samples or mark"
        );
        assert_eq!(got[1], (vec![0.3], 3.0));
    }

    #[test]
    fn a_full_mark_ring_drops_packets_too() {
        let (mut writer, mut reader) = packet_ring(64, 1);
        assert!(writer.write(&[0.1; 2], 2, 1.0));
        assert!(!writer.write(&[0.2; 2], 2, 2.0));
        assert_eq!(collect(&mut reader).len(), 1);
        assert!(writer.write(&[0.2; 2], 2, 2.0), "room again after reading");
    }

    #[test]
    fn wrapped_packets_come_back_as_two_slices() {
        let (mut writer, mut reader) = packet_ring(4, 4);
        assert!(writer.write(&[0.0; 6], 2, 0.0));
        collect(&mut reader);
        assert!(writer.write(&[1.0, 1.0, 2.0, 2.0, 3.0, 3.0], 2, 1.0)); // wraps after 1 sample
        let mut pieces = Vec::new();
        reader.drain(|[a, b], _| pieces.push((a.to_vec(), b.to_vec())));
        assert_eq!(pieces, vec![(vec![1.0], vec![2.0, 3.0])]);
    }

    #[test]
    fn notices_when_the_writer_is_gone() {
        let (writer, reader) = packet_ring(4, 4);
        assert!(!reader.is_abandoned());
        drop(writer);
        assert!(reader.is_abandoned());
    }
}
