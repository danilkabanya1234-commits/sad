//! Binary protocol v1 — the shared wire contract with the Android APK
//! (`android/.../protocol/Protocol.kt`, merged PR #2) and
//! `docs/PROTOCOL.md` (repo root) is the human-readable normative copy.
//!
//! All integers are little-endian. Every packet starts with a 4-byte magic
//! (`TSPR`), a protocol version byte and a packet type byte. Decoding never
//! panics: truncated or corrupted input maps to a `DecodeError`.

/// Wire magic: `TSPR` — Tab ScReen, protocol v1 (must match Android).
pub const MAGIC: [u8; 4] = *b"TSPR";
pub const PROTOCOL_VERSION: u8 = 1;

pub const TYPE_HELLO: u8 = 0x01;
pub const TYPE_ANNOUNCE: u8 = 0x02;
pub const TYPE_CONNECT: u8 = 0x03;
pub const TYPE_BYE: u8 = 0x04;
pub const TYPE_VIDEO: u8 = 0x05;
pub const TYPE_PEN: u8 = 0x06;
pub const TYPE_HEARTBEAT: u8 = 0x07;

/// Discovery responder port (UDP broadcast from the tablet).
pub const DISCOVERY_PORT: u16 = 48770;

/// Maximum on-wire packet size. UDP transport target, matches the spec
/// ("фрагменты ~1400 байт").
pub const MAX_PACKET_SIZE: usize = 1400;

/// Fixed part of a VIDEO packet: magic(4) + version(1) + type(1)
/// + frame_id(8) + keyframe(1) + frag_index(2) + frag_count(2).
pub const VIDEO_HEADER_LEN: usize = 19;
/// Largest H.264 payload a single VIDEO fragment can carry.
pub const MAX_VIDEO_PAYLOAD: usize = MAX_PACKET_SIZE - VIDEO_HEADER_LEN;

/// Defensive cap on string fields; Android's u16 length prefix allows more,
/// but PC names and BYE reasons beyond this are treated as hostile.
pub const MAX_NAME_LEN: usize = 1024;
pub const MAX_REASON_LEN: usize = 1024;

// PEN flags (bit positions match Android PenFlags).
pub const PEN_FLAG_CONTACT: u8 = 1 << 0;
pub const PEN_FLAG_BUTTON: u8 = 1 << 1;
pub const PEN_FLAG_ERASER: u8 = 1 << 2;

/// A decoded protocol packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    /// Tablet → broadcast: discovery request.
    Hello { name: String },
    /// PC → tablet: discovery answer.
    Announce {
        name: String,
        screen_w: u16,
        screen_h: u16,
        video_port: u32,
    },
    /// Both directions: session setup (Android always sends an empty
    /// reason; any trailing reason bytes are accepted and ignored).
    Connect { session_key: u64 },
    /// Both directions: session teardown, possibly with a reason.
    Bye { session_key: u64, reason: String },
    /// PC → tablet: one H.264 frame fragment.
    Video {
        frame_id: u64,
        is_keyframe: bool,
        frag_index: u16,
        frag_count: u16,
        payload: Vec<u8>,
    },
    /// Tablet → PC: one stylus sample.
    Pen(PenEvent),
    /// Both directions: liveness counter; two missed beats = session lost.
    Heartbeat { counter: u32 },
}

/// One stylus sample, exactly the PEN packet fields.
///
/// `x`/`y` are normalized over the whole view (0..=65535); `pressure` is the
/// raw digitizer value 0..=1024 passed through untouched; tilts are i8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PenEvent {
    pub x: u16,
    pub y: u16,
    pub pressure: u16,
    pub tilt_x: i8,
    pub tilt_y: i8,
    pub flags: u8,
}

impl PenEvent {
    pub fn is_contact(&self) -> bool {
        self.flags & PEN_FLAG_CONTACT != 0
    }

    pub fn is_button(&self) -> bool {
        self.flags & PEN_FLAG_BUTTON != 0
    }

    pub fn is_eraser(&self) -> bool {
        self.flags & PEN_FLAG_ERASER != 0
    }
}

/// Everything that can go wrong while decoding. Never a panic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// First four bytes are not the protocol magic.
    BadMagic,
    /// Magic matches but the version byte is not [`PROTOCOL_VERSION`].
    BadVersion,
    /// Type byte is not a known packet type.
    UnknownType,
    /// Packet ended in the middle of a fixed field or a length-prefixed blob.
    Truncated,
    /// A length-prefixed string is not valid UTF-8.
    InvalidString,
    /// A length-prefixed string exceeds the defensive maximum length.
    StringTooLong,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            DecodeError::BadMagic => "bad magic",
            DecodeError::BadVersion => "unsupported protocol version",
            DecodeError::UnknownType => "unknown packet type",
            DecodeError::Truncated => "packet truncated",
            DecodeError::InvalidString => "string is not valid UTF-8",
            DecodeError::StringTooLong => "string exceeds maximum length",
        };
        f.write_str(text)
    }
}

impl std::error::Error for DecodeError {}

impl Packet {
    /// Encode into a fresh buffer. Layout must match Android's encoder byte
    /// for byte — see the per-field comments and docs/PROTOCOL.md.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(MAX_PACKET_SIZE);
        out.extend_from_slice(&MAGIC);
        out.push(PROTOCOL_VERSION);
        match self {
            Packet::Hello { name } => {
                out.push(TYPE_HELLO);
                push_string(&mut out, name, MAX_NAME_LEN);
            }
            Packet::Announce {
                name,
                screen_w,
                screen_h,
                video_port,
            } => {
                out.push(TYPE_ANNOUNCE);
                push_string(&mut out, name, MAX_NAME_LEN);
                out.extend_from_slice(&screen_w.to_le_bytes());
                out.extend_from_slice(&screen_h.to_le_bytes());
                out.extend_from_slice(&video_port.to_le_bytes());
            }
            Packet::Connect { session_key } => {
                out.push(TYPE_CONNECT);
                out.extend_from_slice(&session_key.to_le_bytes());
                // Android's SessionPacket always carries a u16 reason length
                // (empty for CONNECT) — mirror it.
                out.extend_from_slice(&0u16.to_le_bytes());
            }
            Packet::Bye {
                session_key,
                reason,
            } => {
                out.push(TYPE_BYE);
                out.extend_from_slice(&session_key.to_le_bytes());
                push_string(&mut out, reason, MAX_REASON_LEN);
            }
            Packet::Video {
                frame_id,
                is_keyframe,
                frag_index,
                frag_count,
                payload,
            } => {
                out.push(TYPE_VIDEO);
                out.extend_from_slice(&frame_id.to_le_bytes());
                out.push(u8::from(*is_keyframe));
                out.extend_from_slice(&frag_index.to_le_bytes());
                out.extend_from_slice(&frag_count.to_le_bytes());
                out.extend_from_slice(payload);
            }
            Packet::Pen(ev) => {
                out.push(TYPE_PEN);
                out.extend_from_slice(&ev.x.to_le_bytes());
                out.extend_from_slice(&ev.y.to_le_bytes());
                out.extend_from_slice(&ev.pressure.to_le_bytes());
                out.push(ev.tilt_x as u8);
                out.push(ev.tilt_y as u8);
                out.push(ev.flags);
            }
            Packet::Heartbeat { counter } => {
                out.push(TYPE_HEARTBEAT);
                out.extend_from_slice(&counter.to_le_bytes());
            }
        }
        out
    }

    /// Decode a packet. Corrupted, truncated or hostile input produces an
    /// error, never a panic.
    pub fn decode(buf: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new(buf)?;
        match r.read_type()? {
            TYPE_HELLO => Ok(Packet::Hello {
                name: r.read_string(MAX_NAME_LEN)?,
            }),
            TYPE_ANNOUNCE => Ok(Packet::Announce {
                name: r.read_string(MAX_NAME_LEN)?,
                screen_w: r.read_u16()?,
                screen_h: r.read_u16()?,
                video_port: r.read_u32()?,
            }),
            TYPE_CONNECT => Ok(Packet::Connect {
                session_key: r.read_u64()?,
                // Reason length is present but always empty; ignore it.
            }),
            TYPE_BYE => Ok(Packet::Bye {
                session_key: r.read_u64()?,
                reason: r.read_string(MAX_REASON_LEN)?,
            }),
            TYPE_VIDEO => Ok(Packet::Video {
                frame_id: r.read_u64()?,
                is_keyframe: r.read_u8()? != 0,
                frag_index: r.read_u16()?,
                frag_count: r.read_u16()?,
                payload: r.rest().to_vec(),
            }),
            TYPE_PEN => Ok(Packet::Pen(PenEvent {
                x: r.read_u16()?,
                y: r.read_u16()?,
                pressure: r.read_u16()?,
                tilt_x: r.read_i8()?,
                tilt_y: r.read_i8()?,
                flags: r.read_u8()?,
            })),
            TYPE_HEARTBEAT => Ok(Packet::Heartbeat {
                counter: r.read_u32()?,
            }),
            _ => Err(DecodeError::UnknownType),
        }
    }
}

/// Split one encoded H.264 frame into VIDEO packets no larger than
/// [`MAX_PACKET_SIZE`]. An empty frame produces no packets — Android's
/// decoder rejects zero-payload fragments, and a real encoder never
/// produces one.
pub fn fragment_frame(frame_id: u64, is_keyframe: bool, data: &[u8]) -> Vec<Vec<u8>> {
    let payload_per_frag = MAX_VIDEO_PAYLOAD;
    let frag_count = data.len().div_ceil(payload_per_frag).max(1);
    let mut packets = Vec::with_capacity(frag_count);
    for (frag_index, chunk) in data.chunks(payload_per_frag).enumerate() {
        let packet = Packet::Video {
            frame_id,
            is_keyframe,
            frag_index: frag_index as u16,
            frag_count: frag_count as u16,
            payload: chunk.to_vec(),
        }
        .encode();
        debug_assert!(packet.len() <= MAX_PACKET_SIZE);
        packets.push(packet);
    }
    packets
}

/// Reassembles VIDEO fragments of a single frame. Fragments may arrive out
/// of order; duplicates are ignored; a frame is complete once all
/// `frag_count` distinct fragments are present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameAssembler {
    frame_id: u64,
    frag_count: u16,
    parts: Vec<Option<Vec<u8>>>,
    received: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssembleError {
    /// frag_index >= frag_count declared in the packet.
    BadFragmentIndex,
    /// Two fragments of the same frame disagree in frag_count.
    FragCountMismatch,
}

impl FrameAssembler {
    pub fn new(frame_id: u64, frag_count: u16) -> Self {
        Self {
            frame_id,
            frag_count,
            parts: vec![None; frag_count as usize],
            received: 0,
        }
    }

    pub fn frame_id(&self) -> u64 {
        self.frame_id
    }

    /// Accept one fragment; returns the full frame once the last slot lands.
    pub fn push(
        &mut self,
        frag_index: u16,
        frag_count: u16,
        payload: &[u8],
    ) -> Result<Option<Vec<u8>>, AssembleError> {
        if frag_count != self.frag_count {
            return Err(AssembleError::FragCountMismatch);
        }
        if frag_index >= self.frag_count {
            return Err(AssembleError::BadFragmentIndex);
        }
        let slot = &mut self.parts[frag_index as usize];
        if slot.is_none() {
            *slot = Some(payload.to_vec());
            self.received += 1;
        }
        if self.received == self.frag_count {
            let full: Vec<u8> = self
                .parts
                .iter()
                .flatten()
                .flat_map(|p| p.iter().copied())
                .collect();
            return Ok(Some(full));
        }
        Ok(None)
    }
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Result<Self, DecodeError> {
        if buf.len() < 6 {
            return Err(DecodeError::Truncated);
        }
        if buf[0..4] != MAGIC {
            return Err(DecodeError::BadMagic);
        }
        if buf[4] != PROTOCOL_VERSION {
            return Err(DecodeError::BadVersion);
        }
        Ok(Self { buf, pos: 5 })
    }

    fn read_type(&mut self) -> Result<u8, DecodeError> {
        self.read_u8()
    }

    fn read_u8(&mut self) -> Result<u8, DecodeError> {
        let b = *self.buf.get(self.pos).ok_or(DecodeError::Truncated)?;
        self.pos += 1;
        Ok(b)
    }

    fn read_i8(&mut self) -> Result<i8, DecodeError> {
        self.read_u8().map(|b| b as i8)
    }

    fn read_u16(&mut self) -> Result<u16, DecodeError> {
        let b = self.slice(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, DecodeError> {
        let b = self.slice(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u64(&mut self) -> Result<u64, DecodeError> {
        let b = self.slice(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    /// u16 length prefix + UTF-8 bytes (Android's string encoding).
    fn read_string(&mut self, max_len: usize) -> Result<String, DecodeError> {
        let len = self.read_u16()? as usize;
        if len > max_len {
            return Err(DecodeError::StringTooLong);
        }
        let bytes = self.slice(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| DecodeError::InvalidString)
    }

    fn rest(&self) -> &'a [u8] {
        &self.buf[self.pos.min(self.buf.len())..]
    }

    fn slice(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(n).ok_or(DecodeError::Truncated)?;
        if end > self.buf.len() {
            return Err(DecodeError::Truncated);
        }
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }
}

/// Push a u16-length-prefixed UTF-8 string (Android's encoding), truncating
/// to at most `max_len` bytes on a character boundary if needed.
fn push_string(out: &mut Vec<u8>, s: &str, max_len: usize) {
    let mut end = 0usize;
    for (i, ch) in s.char_indices() {
        let next = i + ch.len_utf8();
        if next > max_len {
            break;
        }
        end = next;
    }
    let bytes = &s.as_bytes()[..end];
    out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(p: Packet) -> Packet {
        Packet::decode(&p.encode()).expect("decode of a valid encoding must succeed")
    }

    #[test]
    fn roundtrip_hello() {
        let p = Packet::Hello {
            name: "Lenovo Tab 11".into(),
        };
        assert_eq!(roundtrip(p.clone()), p);
    }

    #[test]
    fn roundtrip_announce() {
        let p = Packet::Announce {
            name: "DESKTOP-01".into(),
            screen_w: 2560,
            screen_h: 1440,
            video_port: 48771,
        };
        assert_eq!(roundtrip(p.clone()), p);
    }

    #[test]
    fn roundtrip_connect() {
        let p = Packet::Connect {
            session_key: 0xDEAD_BEEF_1234_5678,
        };
        assert_eq!(roundtrip(p.clone()), p);
    }

    #[test]
    fn roundtrip_bye() {
        let p = Packet::Bye {
            session_key: 42,
            reason: "занят другой сессией".into(),
        };
        assert_eq!(roundtrip(p.clone()), p);
    }

    #[test]
    fn roundtrip_video() {
        let p = Packet::Video {
            frame_id: 777,
            is_keyframe: true,
            frag_index: 3,
            frag_count: 9,
            payload: vec![0xAB; 1300],
        };
        assert_eq!(roundtrip(p.clone()), p);
    }

    #[test]
    fn roundtrip_pen() {
        let p = Packet::Pen(PenEvent {
            x: 12_345,
            y: 65_535,
            pressure: 1024,
            tilt_x: -90,
            tilt_y: 90,
            flags: PEN_FLAG_CONTACT | PEN_FLAG_ERASER,
        });
        assert_eq!(roundtrip(p.clone()), p);
    }

    #[test]
    fn roundtrip_heartbeat() {
        let p = Packet::Heartbeat { counter: 1000 };
        assert_eq!(roundtrip(p.clone()), p);
    }

    /// Cross-check against the merged Android encoder: a PEN packet built by
    /// Protocol.kt (header TSPR/1/0x06 + u16 fields) must decode identically.
    #[test]
    fn decodes_android_encoded_pen() {
        // Byte-for-byte what Android's PenPacket.encode() produces.
        let android_bytes: Vec<u8> = vec![
            b'T', b'S', b'P', b'R', 1, 0x06, // header
            0x39, 0x30, // x = 12345
            0xFF, 0xFF, // y = 65535
            0x00, 0x04, // pressure = 1024
            0xA6, // tiltX = -90
            0x5A, // tiltY = 90
            0x05, // flags = CONTACT | ERASER
        ];
        match Packet::decode(&android_bytes).expect("must decode") {
            Packet::Pen(ev) => {
                assert_eq!(ev.x, 12_345);
                assert_eq!(ev.y, 65_535);
                assert_eq!(ev.pressure, 1024);
                assert_eq!(ev.tilt_x, -90);
                assert_eq!(ev.tilt_y, 90);
                assert!(ev.is_contact() && ev.is_eraser() && !ev.is_button());
            }
            other => panic!("expected Pen, got {other:?}"),
        }
    }

    /// Cross-check against Android's HelloPacket.encode(): u16 length
    /// prefix, no terminator.
    #[test]
    fn decodes_android_encoded_hello() {
        let mut bytes = vec![b'T', b'S', b'P', b'R', 1, 0x01, 5, 0];
        bytes.extend_from_slice(b"Tab11");
        match Packet::decode(&bytes).expect("must decode") {
            Packet::Hello { name } => assert_eq!(name, "Tab11"),
            other => panic!("expected Hello, got {other:?}"),
        }
    }

    /// Cross-check against Android's VideoPacket.encode(): u64 frame id,
    /// u16 fragment fields.
    #[test]
    fn decodes_android_encoded_video_fragment() {
        let mut bytes = vec![
            b'T', b'S', b'P', b'R', 1, 0x05, // header
            7, 0, 0, 0, 0, 0, 0, 0, // frameId = 7 (u64)
            1, // keyframe
            0, 0, // fragmentIndex = 0
            2, 0, // fragmentCount = 2
        ];
        bytes.extend_from_slice(&[0x67, 0x64, 0x6C]); // payload
        match Packet::decode(&bytes).expect("must decode") {
            Packet::Video {
                frame_id,
                is_keyframe,
                frag_index,
                frag_count,
                payload,
            } => {
                assert_eq!(frame_id, 7);
                assert!(is_keyframe);
                assert_eq!(frag_index, 0);
                assert_eq!(frag_count, 2);
                assert_eq!(payload, vec![0x67, 0x64, 0x6C]);
            }
            other => panic!("expected Video, got {other:?}"),
        }
    }

    #[test]
    fn pen_flags_decode() {
        let ev = PenEvent {
            x: 0,
            y: 0,
            pressure: 512,
            tilt_x: 0,
            tilt_y: 0,
            flags: PEN_FLAG_CONTACT | PEN_FLAG_BUTTON,
        };
        match roundtrip(Packet::Pen(ev)) {
            Packet::Pen(decoded) => {
                assert!(decoded.is_contact());
                assert!(decoded.is_button());
                assert!(!decoded.is_eraser());
            }
            other => panic!("expected Pen, got {other:?}"),
        }
    }

    /// Fuzz-ish: no byte sequence may make the decoder panic.
    #[test]
    fn decode_never_panics_on_arbitrary_bytes() {
        let mut seed = 0x1234_5678_u32;
        for len in 0..=80usize {
            for _ in 0..200 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let mut s = seed;
                let buf: Vec<u8> = (0..len)
                    .map(|_| {
                        s ^= s << 13;
                        s ^= s >> 17;
                        s ^= s << 5;
                        s as u8
                    })
                    .collect();
                let _ = Packet::decode(&buf);
            }
        }
    }

    #[test]
    fn decode_truncated_variants() {
        // Every prefix of a valid packet must decode to Err, never panic.
        let valid = Packet::Announce {
            name: "pc".into(),
            screen_w: 1920,
            screen_h: 1080,
            video_port: 48771,
        }
        .encode();
        for cut in 0..valid.len() {
            let res = Packet::decode(&valid[..cut]);
            assert!(res.is_err(), "prefix of len {cut} decoded unexpectedly");
        }
        // And the full packet decodes.
        assert!(Packet::decode(&valid).is_ok());
    }

    #[test]
    fn decode_bad_magic_and_version() {
        let mut buf = Packet::Heartbeat { counter: 1 }.encode();
        buf[0] = b'X';
        assert_eq!(Packet::decode(&buf), Err(DecodeError::BadMagic));

        let mut buf = Packet::Heartbeat { counter: 1 }.encode();
        buf[4] = 99;
        assert_eq!(Packet::decode(&buf), Err(DecodeError::BadVersion));
    }

    #[test]
    fn decode_unknown_type() {
        let mut buf = Packet::Heartbeat { counter: 1 }.encode();
        buf[5] = 0xFF;
        assert_eq!(Packet::decode(&buf), Err(DecodeError::UnknownType));
    }

    #[test]
    fn decode_rejects_oversized_and_non_utf8_strings() {
        // Name length prefix claims more than the defensive cap.
        let mut buf = vec![b'T', b'S', b'P', b'R', 1, TYPE_HELLO, 0xFF, 0xFF];
        buf.extend_from_slice(&[b'a'; 100]);
        assert_eq!(Packet::decode(&buf), Err(DecodeError::StringTooLong));

        // Valid length but invalid UTF-8 (lone surrogate half).
        let mut buf = vec![b'T', b'S', b'P', b'R', 1, TYPE_HELLO, 2, 0];
        buf.extend_from_slice(&[0xD8, 0x00]);
        assert_eq!(Packet::decode(&buf), Err(DecodeError::InvalidString));
    }

    #[test]
    fn encode_truncates_long_names_safely() {
        let long = "ё".repeat(2000); // would exceed the 1024-byte cap
        let p = Packet::Hello { name: long };
        match Packet::decode(&p.encode()).expect("must stay decodable") {
            Packet::Hello { name } => {
                assert!(name.len() <= MAX_NAME_LEN);
                assert!(name.ends_with('ё'));
            }
            other => panic!("expected Hello, got {other:?}"),
        }
    }

    #[test]
    fn fragments_are_within_mtu_and_reassemble() {
        let data: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let packets = fragment_frame(7, true, &data);
        assert!(packets.len() > 1);
        let mut asm = match Packet::decode(&packets[0]).expect("frag 0 decodes") {
            Packet::Video {
                frame_id,
                frag_count,
                ..
            } => FrameAssembler::new(frame_id, frag_count),
            other => panic!("expected Video, got {other:?}"),
        };
        for p in &packets {
            match Packet::decode(p).expect("fragment decodes") {
                Packet::Video {
                    frag_index,
                    frag_count,
                    payload,
                    ..
                } => {
                    assert!(p.len() <= MAX_PACKET_SIZE);
                    if let Some(full) = asm.push(frag_index, frag_count, &payload).expect("ok") {
                        assert_eq!(full, data);
                        return;
                    }
                }
                other => panic!("expected Video, got {other:?}"),
            }
        }
        panic!("frame never completed");
    }

    #[test]
    fn assembler_rejects_truncated_and_inconsistent_fragments() {
        let mut asm = FrameAssembler::new(1, 3);
        assert_eq!(
            asm.push(3, 3, &[1, 2, 3]),
            Err(AssembleError::BadFragmentIndex)
        );
        assert_eq!(asm.push(0, 4, &[1]), Err(AssembleError::FragCountMismatch));
        // Duplicate pushes are idempotent.
        assert_eq!(asm.push(0, 3, &[1]), Ok(None));
        assert_eq!(asm.push(0, 3, &[1]), Ok(None));
    }

    /// Android rejects zero-payload VIDEO fragments; an empty frame must
    /// therefore produce no packets at all rather than one empty fragment.
    #[test]
    fn empty_frame_yields_no_packets() {
        let packets = fragment_frame(1, false, &[]);
        assert!(packets.is_empty());
    }
}
