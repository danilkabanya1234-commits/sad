//! Discovery: UDP responder on port 48770 — answers HELLO with ANNOUNCE.
//!
//! Cross-platform at the socket level (std::net), so the responder logic is
//! unit-testable on Linux: the tablet broadcasts HELLO, we answer ANNOUNCE
//! with the PC name, primary-screen resolution and the video port.

use std::net::UdpSocket;

use crate::protocol::{Packet, DISCOVERY_PORT};

/// Information ANNOUNCE carries about this PC.
/// Field types match the wire format (u16 screen dims, u32 port).
pub struct PcIdentity {
    pub name: String,
    pub screen_w: u16,
    pub screen_h: u16,
    pub video_port: u32,
}

/// Errors from the discovery responder.
#[derive(Debug)]
pub enum DiscoveryError {
    SocketBind(std::io::Error),
    /// HELLO came from a packet we could not decode.
    NotHello,
}

impl std::fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiscoveryError::SocketBind(e) => write!(f, "cannot bind discovery port: {e}"),
            DiscoveryError::NotHello => f.write_str("packet is not a HELLO"),
        }
    }
}

impl std::error::Error for DiscoveryError {}

/// What the responder decided to do with one incoming datagram.
pub enum Reply {
    /// Send this packet back to the sender.
    Announce(Packet),
    /// Nothing to send (not a HELLO / wrong version).
    Silent,
}

/// Pure decision function: given a datagram, what do we answer?
pub fn respond_to(datagram: &[u8], pc: &PcIdentity) -> Result<Reply, DiscoveryError> {
    match Packet::decode(datagram) {
        Ok(Packet::Hello { .. }) => Ok(Reply::Announce(Packet::Announce {
            name: pc.name.clone(),
            screen_w: pc.screen_w,
            screen_h: pc.screen_h,
            video_port: pc.video_port,
        })),
        Ok(_) => Err(DiscoveryError::NotHello),
        // Garbage on the wire is ignored, never a panic and never a reply.
        Err(_) => Ok(Reply::Silent),
    }
}

/// Run the responder loop until the process exits. Binds 0.0.0.0:48770.
pub fn run_responder(pc: PcIdentity) -> Result<(), DiscoveryError> {
    let socket =
        UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)).map_err(DiscoveryError::SocketBind)?;
    let mut buf = [0u8; crate::protocol::MAX_PACKET_SIZE];
    loop {
        let (len, src) = match socket.recv_from(&mut buf) {
            Ok(x) => x,
            // Transient socket errors (e.g. ICMP noise on Windows) — keep going.
            Err(_) => continue,
        };
        match respond_to(&buf[..len], &pc) {
            Ok(Reply::Announce(packet)) => {
                let _ = socket.send_to(&packet.encode(), src);
            }
            Ok(Reply::Silent) | Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PROTOCOL_VERSION;

    fn pc() -> PcIdentity {
        PcIdentity {
            name: "DESKTOP-01".into(),
            screen_w: 2560,
            screen_h: 1440,
            video_port: 48771,
        }
    }

    #[test]
    fn hello_gets_announce_with_pc_identity() {
        let hello = Packet::Hello { name: "Tab".into() }.encode();
        match respond_to(&hello, &pc()).expect("ok") {
            Reply::Announce(p) => match p {
                Packet::Announce {
                    name,
                    screen_w,
                    screen_h,
                    video_port,
                } => {
                    assert_eq!(name, "DESKTOP-01");
                    assert_eq!(screen_w, 2560);
                    assert_eq!(screen_h, 1440);
                    assert_eq!(video_port, 48771);
                }
                other => panic!("expected Announce, got {other:?}"),
            },
            Reply::Silent => panic!("HELLO must be answered"),
        }
    }

    #[test]
    fn non_hello_packets_are_not_answered_with_announce() {
        let hb = Packet::Heartbeat { counter: 1 }.encode();
        assert!(matches!(
            respond_to(&hb, &pc()),
            Err(DiscoveryError::NotHello)
        ));

        let video = Packet::Video {
            frame_id: 0,
            is_keyframe: false,
            frag_index: 0,
            frag_count: 1,
            payload: vec![1, 2, 3],
        }
        .encode();
        assert!(matches!(
            respond_to(&video, &pc()),
            Err(DiscoveryError::NotHello)
        ));
    }

    #[test]
    fn garbage_datagrams_are_silently_ignored() {
        let cases: Vec<Vec<u8>> = vec![
            vec![],
            vec![0],
            vec![b'L'],
            vec![b'L', b'T', b'S', b'1'],
            vec![b'L', b'T', b'S', b'1', PROTOCOL_VERSION],
            vec![0xFF; 100],
            {
                let mut b = Packet::Hello { name: "x".into() }.encode();
                b[5] = 0x7F; // unknown type
                b
            },
        ];
        for case in cases {
            match respond_to(&case, &pc()).expect("no panic") {
                Reply::Silent => {}
                Reply::Announce(_) => panic!("garbage must not be answered: {case:?}"),
            }
        }
    }
}
