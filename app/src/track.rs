//! Music files as people have them, taken apart so that `music.rs` can play any part of one: MP3, AAC, FLAC, Vorbis,
//! Opus, WAV and AIFF. Rune's decoders know how to turn a packet into sound, but not where the packets are.

use crate::music::Packets;
use rune_audio::{AacDecoder, AdtsFrameIter, DecodeLimits, FlacStreamInfo, Mp3Decoder, Mp3Limits, Mp4AudioReader, Mp4Codec, OggPacketReader, aiff, flac, mp3, opus::OpusDecoder, vorbis::VorbisDecoder, wav};
use std::{ops::Range, sync::Arc};

/// Frames of plain sound that are read at once.
const PLAIN: usize = 4096;
/// Opus needs 80 ms before a place to sound right there.
const OPUS: i64 = 3840;

/// No packet is longer than this, in seconds. A page of Ogg counts as one.
const LONG: i64 = 30;

/// A whole file in memory.
pub struct Track {
    data: Vec<u8>,
    pub rate: u32,
    /// Samples before the music, and the length of the music.
    pub lead: i64,
    pub len: u64,
    packets: Vec<Packet>,
    decoder: Decoder,
    run_up: i64,
}

/// Bytes that are decoded in one go, in one or more parts, and the sample they start with.
struct Packet { from: i64, parts: Vec<Range<usize>> }

#[derive(Clone)]
enum Decoder {
    Mp3(Box<Mp3Decoder>, usize),
    Aac(Box<AacDecoder>),
    Flac(FlacStreamInfo, Vec<i64>),
    Vorbis(Box<VorbisDecoder>),
    Opus(Box<OpusDecoder>),
    Plain(Plain),
}

/// Sound that isn't packed. Each stretch of it gets a small file of its own around it, so Rune reads every kind there is.
#[derive(Clone)]
struct Plain { aiff: bool, format: Vec<u8>, channels: usize, frame: usize }

/// What the packets add up to.
struct Cut { rate: u32, channels: usize, lead: i64, end: i64, packets: Vec<Packet>, decoder: Decoder, run_up: i64 }

impl Track {
    /// `None` if this isn't a kind of file we can decode.
    pub fn read(data: Vec<u8>) -> Option<Track> {
        let start = after_tags(&data);
        let (data, cut) = match data.get(start..start + 12)? {
            [b'f', b'L', b'a', b'C', ..] => cut_flac(&data, start).map(|cut| (data, cut)),
            [b'O', b'g', b'g', b'S', ..] => cut_ogg(&data[start..]),
            [_, _, _, _, b'f', b't', b'y', b'p', ..] => cut_mp4(&data).map(|cut| (data, cut)),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E'] => cut_plain(&data, start, false).map(|cut| (data, cut)),
            [b'F', b'O', b'R', b'M', _, _, _, _, b'A', b'I', b'F', _] => cut_plain(&data, start, true).map(|cut| (data, cut)),
            // An MP3 has the same first bits, but for the two that say which layer it is.
            [0xff, b, ..] if b & 0xf6 == 0xf0 => cut_adts(&data).map(|cut| (data, cut)),
            _ => cut_mp3(&data, start).map(|cut| (data, cut)),
        }?;
        let Cut { rate, channels, lead, end, packets, decoder, run_up } = cut;
        // More channels would have to be mixed down, and other rates are none that Rune can play.
        if !(8000..=192_000).contains(&rate) || !(1..=2).contains(&channels) || end <= lead || packets.is_empty() { return None }
        // A damaged file can say that a packet lasts for days, and there has to be room for all of it.
        let ends = packets.iter().skip(1).map(|p| p.from).chain([end]);
        if packets.iter().zip(ends).any(|(p, end)| end - p.from > LONG * i64::from(rate)) { return None }
        Some(Track { data, rate, lead, len: (end - lead) as u64, packets, decoder, run_up })
    }

    pub fn packets(self: &Arc<Track>) -> impl Packets + use<> { Reading { track: self.clone(), decoder: self.decoder.clone() } }
}

struct Reading { track: Arc<Track>, decoder: Decoder }

impl Packets for Reading {
    fn has(&mut self, _: i64) -> bool { true }
    fn at(&self, sample: i64) -> usize { self.track.packets.partition_point(|p| p.from <= sample).saturating_sub(1) }
    fn start(&self, packet: usize) -> i64 { self.track.packets.get(packet).map_or(self.track.lead + self.track.len as i64, |p| p.from) }
    fn run_up(&self) -> i64 { self.track.run_up }

    fn reset(&mut self) {
        match &mut self.decoder {
            Decoder::Mp3(d, _) => d.reset(),
            Decoder::Aac(d) => d.reset(),
            Decoder::Vorbis(d) => d.reset(),
            Decoder::Opus(d) => d.reset(),
            Decoder::Flac(..) | Decoder::Plain(_) => {}
        }
    }

    fn decode(&mut self, packet: usize, to: &mut Vec<f32>) -> usize {
        let parts = self.track.packets.get(packet).map_or(&[][..], |p| &p.parts);
        for part in parts {
            let part = &self.track.data[part.clone()];
            // One that is broken is a short silence.
            match &mut self.decoder {
                Decoder::Mp3(d, _) => { d.decode_frame(part, to).ok(); }
                Decoder::Aac(d) => { d.decode_frame(part, to).ok(); }
                Decoder::Vorbis(d) => { d.decode_packet(part, to).ok(); }
                Decoder::Opus(d) => { d.decode_packet(part, to).ok(); }
                Decoder::Flac(info, scratch) => { flac::decode_flac_frame(part, info, &DecodeLimits::default(), scratch, to).ok(); }
                Decoder::Plain(plain) => plain.decode(part, to),
            }
        }
        match &self.decoder {
            Decoder::Mp3(_, channels) => *channels,
            Decoder::Aac(d) => d.channels().into(),
            Decoder::Vorbis(d) => d.channels().into(),
            Decoder::Opus(d) => d.channels().into(),
            Decoder::Flac(info, _) => info.channels.into(),
            Decoder::Plain(plain) => plain.channels,
        }
    }
}

fn long(bytes: &[u8], at: usize) -> Option<usize> { Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize) }

/// Where the file begins behind the tags that some programs put in front of it.
fn after_tags(data: &[u8]) -> usize {
    let mut at = 0;
    while let Some([b'I', b'D', b'3', _, _, flags, size @ ..]) = data.get(at..at + 10) {
        // Seven bits of a byte count.
        at += 10 + size.iter().fold(0, |sum, b| sum << 7 | usize::from(b & 0x7f)) + if flags & 0x10 != 0 { 10 } else { 0 };
    }
    at
}

/// The size of an MP3 frame, its samples, and what stays the same all through a file: version, rate, and mono or not.
fn mp3_frame(data: &[u8], at: usize) -> Option<(usize, i64, u32)> {
    const V1: [usize; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
    const V2: [usize; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
    let word = long(data, at)?;
    let field = |shift: usize, mask: usize| word >> shift & mask;
    // Layer 3, and no reserved version.
    if field(21, 0x7ff) != 0x7ff || field(17, 3) != 1 || field(19, 3) == 1 { return None }
    let first = field(19, 3) == 3;
    let rate = [44100, 48000, 32000].get(field(10, 3))? >> match field(19, 3) { 3 => 0, 2 => 1, _ => 2 };
    let kilobits = if first { V1 } else { V2 }[field(12, 15)];
    if kilobits == 0 { return None }
    let size = if first { 144_000 } else { 72_000 } * kilobits / rate + field(9, 1);
    Some((size, if first { 1152 } else { 576 }, (word & 0x18_0c00 | usize::from(field(6, 3) == 3)) as u32))
}

fn cut_mp3(data: &[u8], start: usize) -> Option<Cut> {
    let info = mp3::probe_mp3(data).ok()?;
    let next_fits = |at: usize| mp3_frame(data, at).is_some_and(|(size, _, kind)| {
        at + size == data.len() || mp3_frame(data, at + size).is_some_and(|(_, _, next)| next == kind)
    });
    let mut at = (start..data.len()).find(|at| data[*at] == 0xff && next_fits(*at))?;
    let (size, _, kind) = mp3_frame(data, at)?;
    // The first frame may only say how long the song is. A decoder that is new gives nothing for that one.
    if Mp3Decoder::new().decode_frame(data.get(at..at + size)?, &mut vec![]) == Ok(0) { at += size }
    let (mut packets, mut end) = (vec![], 0);
    while at < data.len() {
        match mp3_frame(data, at) {
            Some((size, samples, this)) if this == kind && at + size <= data.len() => {
                packets.push(Packet { from: end, parts: vec![at..at + size] });
                end += samples;
                at += size;
            }
            // Something else is in between, or a tag at the end.
            _ => match (at + 1..data.len()).find(|at| data[*at] == 0xff && next_fits(*at)) { Some(next) => at = next, None => break },
        }
    }
    let gaps = info.gapless;
    let (lead, tail) = if gaps.encoder_delay > 0 { (gaps.effective_delay(), gaps.effective_padding()) } else { (0, 0) };
    let decoder = Mp3Decoder::with_limits(Mp3Limits { max_frames: u64::MAX, ..Default::default() });
    Some(Cut {
        rate: info.sample_rate, channels: info.channels.into(), lead: lead.into(), end: end - i64::from(tail), packets,
        // A frame can use bytes of the nine before it.
        decoder: Decoder::Mp3(Box::new(decoder), info.channels.into()), run_up: 10 * 1152,
    })
}

fn cut_adts(data: &[u8]) -> Option<Cut> {
    let start = after_tags(data);
    let (mut packets, mut end, mut decoder) = (vec![], 0, AacDecoder::new_adts());
    for frame in AdtsFrameIter::new(&data[start..]) {
        let at = start + frame.offset;
        let part = at..at + usize::from(frame.header.frame_len);
        // It learns from the first one how many channels there are.
        if packets.is_empty() { decoder.decode_frame(&data[part.clone()], &mut vec![]).ok()?; }
        packets.push(Packet { from: end, parts: vec![part] });
        end += i64::from(frame.header.raw_data_blocks) * 1024;
    }
    Some(Cut { rate: decoder.sample_rate(), channels: decoder.channels().into(), lead: 0, end, packets, decoder: Decoder::Aac(Box::new(decoder)), run_up: 0 })
}

fn cut_mp4(data: &[u8]) -> Option<Cut> {
    let file = Mp4AudioReader::new(data).ok()?;
    let info = *file.info();
    let (decoder, rate, channels, run_up) = match info.codec {
        Mp4Codec::Aac { asc } => {
            let d = AacDecoder::from_asc(asc).ok()?;
            let (rate, channels) = (d.sample_rate(), d.channels());
            (Decoder::Aac(Box::new(d)), rate, channels.into(), 0)
        }
        Mp4Codec::Opus { dops } => {
            let d = OpusDecoder::from_dops(dops).ok()?;
            let channels = d.channels();
            (Decoder::Opus(Box::new(d)), 48000, channels.into(), OPUS)
        }
        Mp4Codec::Flac { dfla } => {
            let info = flac::parse_stream_info(dfla.get(4..38)?).ok()?;
            (Decoder::Flac(info, vec![]), info.sample_rate, info.channels.into(), 0)
        }
        _ => return None,
    };
    // High-efficiency AAC counts at twice the rate of what this decoder makes, which would lack all high notes.
    if info.media_timescale != rate { return None }
    let (mut packets, mut end) = (vec![], 0);
    for sample in file {
        let sample = sample.ok()?;
        let at = sample.data.as_ptr() as usize - data.as_ptr() as usize;
        packets.push(Packet { from: sample.pts as i64, parts: vec![at..at + sample.data.len()] });
        end = (sample.pts + u64::from(sample.duration)) as i64;
    }
    let trim = info.trim;
    let (lead, len) = if trim.has_itunsmpb() {
        (trim.encoder_delay as i64, trim.total_samples.map_or(end - trim.encoder_delay as i64 - trim.encoder_padding as i64, |all| all as i64))
    } else {
        let len = trim.elst_segment_duration.filter(|len| *len > 0 && info.movie_timescale > 0)
            .map(|len| (u128::from(len) * u128::from(rate) / u128::from(info.movie_timescale)) as i64);
        (trim.elst_media_time.unwrap_or(0).max(0), len.unwrap_or(i64::MAX / 2))
    };
    Some(Cut { rate, channels, lead, end: end.min(lead + len), packets, decoder, run_up })
}

/// The number and the samples of the FLAC frame that begins here. The number is that of its first sample when frames
/// differ in length.
fn flac_frame(data: &[u8], first: u8) -> Option<(u64, i64)> {
    if data.len() < 6 || data[0] != 0xff || data[1] != first { return None }
    // Like a letter in UTF-8, but it may be longer.
    let more = match data[4].leading_ones() as usize { 0 => 0, n @ 2..=7 => n - 1, _ => return None };
    let mut number = u64::from(data[4]) & if more == 0 { 0x7f } else { 0x3f >> more };
    for b in data.get(5..5 + more)? { number = number << 6 | u64::from(b & 0x3f) }
    let mut at = 5 + more;
    let code = data[2] >> 4;
    let samples = match code {
        1 => 192,
        2..=5 => 576 << (code - 2),
        6 => { at += 1; i64::from(*data.get(at - 1)?) + 1 }
        7 => { at += 2; i64::from(u16::from_be_bytes(data.get(at - 2..at)?.try_into().ok()?)) + 1 }
        8.. => 256 << (code - 8),
        _ => return None,
    };
    at += match data[2] & 15 { 12 => 1, 13 | 14 => 2, _ => 0 };
    let sum = data.get(..at)?.iter().fold(0u8, |sum, b| (0..8).fold(sum ^ b, |s, _| s << 1 ^ if s & 0x80 != 0 { 7 } else { 0 }));
    (sum == *data.get(at)?).then_some((number, samples))
}

fn cut_flac(data: &[u8], start: usize) -> Option<Cut> {
    let info = flac::probe_flac(&data[start..]).ok()?;
    let mut at = start + 4;
    loop {
        let head = long(data, at)?;
        at += 4 + (head & 0xff_ffff);
        if head >> 31 == 1 { break }
    }
    let kind = *data.get(at + 1)?;
    let (mut packets, mut end): (Vec<Packet>, i64) = (vec![], 0);
    while at < data.len() {
        // Sound can look like the start of a frame, but not with the right number too.
        let wanted = if kind & 1 == 1 { end as u64 } else { packets.len() as u64 };
        let next = (at..data.len()).find_map(|at| flac_frame(&data[at..], kind).filter(|(number, _)| *number == wanted).map(|(_, samples)| (at, samples)));
        let Some((next, samples)) = next else { break };
        if let Some(last) = packets.last_mut() { last.parts[0].end = next }
        packets.push(Packet { from: end, parts: vec![next..data.len()] });
        end += samples;
        at = next + 1;
    }
    // Some of it is broken, and the system's player may know a way.
    if info.total_samples > 0 && end != info.total_samples as i64 { return None }
    Some(Cut { rate: info.sample_rate, channels: info.channels.into(), lead: 0, end, packets, decoder: Decoder::Flac(info, vec![]), run_up: 0 })
}

/// Its packets can be in pieces, so they are put together in new data.
fn cut_ogg(file: &[u8]) -> Option<(Vec<u8>, Cut)> {
    let mut reader = OggPacketReader::new(file);
    let mut next = move || reader.next_packet().ok().flatten();
    let first = next()?;
    let mut header = || loop { let p = next()?; if p.serial == first.serial { break Some(p.data) } };
    let (decoder, rate, channels, lead, run_up) = if first.data.starts_with(b"OpusHead") {
        let d = OpusDecoder::from_opus_head(&first.data).ok()?;
        header()?;
        let (channels, lead) = (d.channels(), d.pre_skip());
        (Decoder::Opus(Box::new(d)), 48000, channels, lead.into(), OPUS)
    } else {
        let d = VorbisDecoder::from_headers(&first.data, &header()?, &header()?).ok()?;
        let (rate, channels) = (d.sample_rate(), d.channels());
        (Decoder::Vorbis(Box::new(d)), rate, channels, 0, 0)
    };
    let (mut data, mut packets, mut parts, mut end) = (vec![], vec![], vec![], 0);
    while let Some(packet) = next() {
        if packet.serial != first.serial { continue }
        parts.push(data.len()..data.len() + packet.data.len());
        data.extend(packet.data);
        // Only the end of a page says where in the music it is.
        if let Some(to) = packet.granule_position.map(|to| to as i64).filter(|to| *to > end) {
            packets.push(Packet { from: end, parts: std::mem::take(&mut parts) });
            end = to;
        }
    }
    Some((data, Cut { rate, channels: channels.into(), lead, end, packets, decoder, run_up }))
}

fn cut_plain(data: &[u8], start: usize, aiff: bool) -> Option<Cut> {
    let (mut at, mut format, mut sound) = (start + 12, None, None);
    while format.is_none() || sound.is_none() {
        let size = data.get(at + 4..at + 8)?.try_into().ok()?;
        let size = if aiff { u32::from_be_bytes(size) } else { u32::from_le_bytes(size) } as usize;
        // One that was recorded without an end doesn't know its size.
        let all = at + 8..(at + 8 + size).min(data.len());
        match &data[at..at + 4] {
            b"fmt " | b"COMM" => format = Some(data[all].to_vec()),
            b"data" => sound = Some(all),
            b"SSND" => sound = Some(all.start + 8 + long(data, all.start)?..all.end),
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    let (format, sound) = (format?, sound?);
    let mut plain = Plain { aiff, format, channels: 0, frame: 0 };
    let empty = plain.file(&[], 0)?;
    let (rate, channels, bits) = if aiff { let i = aiff::probe_aiff(&empty).ok()?; (i.sample_rate, i.channels, i.bits_per_sample) }
        else { let i = wav::probe_wav(&empty).ok()?; (i.sample_rate, i.channels, i.bits_per_sample) };
    let frame = usize::from(channels) * usize::from(bits / 8);
    (plain.channels, plain.frame) = (channels.into(), frame);
    let packets: Vec<Packet> = sound.clone().step_by((PLAIN * frame).max(1)).enumerate()
        .map(|(i, at)| Packet { from: (i * PLAIN) as i64, parts: vec![at..(at + PLAIN * frame).min(sound.end)] }).collect();
    let end = (sound.len().checked_div(frame)?) as i64;
    Some(Cut { rate, channels: channels.into(), lead: 0, end, packets, decoder: Decoder::Plain(plain), run_up: 0 })
}

impl Plain {
    /// A file with only this sound, which is this many frames.
    fn file(&self, sound: &[u8], frames: usize) -> Option<Vec<u8>> {
        let mut format = self.format.clone();
        let size = |n: usize| if self.aiff { (n as u32).to_be_bytes() } else { (n as u32).to_le_bytes() };
        if self.aiff { format.get_mut(2..6)?.copy_from_slice(&size(frames)) }
        if format.len() % 2 == 1 { format.push(0) }
        let gap = if self.aiff { 8 } else { 0 };
        let mut file = Vec::with_capacity(28 + format.len() + gap + sound.len());
        file.extend(if self.aiff { b"FORM" } else { b"RIFF" });
        file.extend(size(20 + format.len() + gap + sound.len()));
        // An AIFF may be of the older kind, whose format says less.
        file.extend(if !self.aiff { b"WAVE" } else if format.len() > 18 { b"AIFC" } else { b"AIFF" });
        file.extend(if self.aiff { b"COMM" } else { b"fmt " });
        file.extend(size(format.len()));
        file.extend(format);
        file.extend(if self.aiff { b"SSND" } else { b"data" });
        file.extend(size(gap + sound.len()));
        file.resize(file.len() + gap, 0);
        file.extend(sound);
        Some(file)
    }

    fn decode(&self, sound: &[u8], to: &mut Vec<f32>) {
        let Some(file) = self.file(sound, sound.len() / self.frame.max(1)) else { return };
        if self.aiff { aiff::decode_aiff_into(&file, &DecodeLimits::default(), to).ok(); }
        else { wav::decode_wav_into(&file, &DecodeLimits::default(), to).ok(); }
    }
}

#[cfg(test)]
mod tests;
