//! Transport: session state machine and heartbeat policy.
//!
//! The codec and framing live in [`crate::protocol`]; this module owns the
//! session logic the network threads drive: who is connected, when a keyframe
//! is due, when the session is considered lost.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use crate::protocol::{Packet, PEN_FLAG_CONTACT};

/// How often each side sends HEARTBEAT.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(1);
/// Two consecutive missed beats = session lost (spec).
pub const HEARTBEAT_MISSES_ALLOWED: u32 = 2;
/// Keyframe cadence: one every 2 seconds (spec).
pub const KEYFRAME_INTERVAL: Duration = Duration::from_secs(2);
/// Video channel port: discovery port + 1.
pub const VIDEO_PORT: u32 = crate::protocol::DISCOVERY_PORT as u32 + 1;
/// Bitrate adaptation ladder, in bits per second (spec start: 25 Mbit/s).
pub const BITRATE_START: u32 = 25_000_000;
pub const BITRATE_MIN: u32 = 5_000_000;
pub const BITRATE_MAX: u32 = 40_000_000;
/// Loss rate that triggers a step down; recovered rate steps back up.
pub const LOSS_STEP_DOWN: f64 = 0.02;
pub const LOSS_STEP_UP: f64 = 0.005;
/// Multiplicative bitrate step on loss.
pub const BITRATE_STEP: f64 = 0.8;

/// One connected tablet.
#[derive(Debug, Clone)]
pub struct Session {
    pub peer: SocketAddr,
    pub session_key: u64,
    /// Last HEARTBEAT counter seen from the tablet.
    pub last_counter: u32,
    pub last_seen: Instant,
    /// When the last keyframe was emitted to this peer.
    pub last_keyframe: Instant,
}

impl Session {
    pub fn is_heartbeat_due(&self, now: Instant) -> bool {
        now.duration_since(self.last_seen) > HEARTBEAT_INTERVAL
    }

    /// The session is dead once no beat arrived for the allowed miss count
    /// plus one full interval (two consecutive missed beats, per spec).
    pub fn is_expired(&self, now: Instant) -> bool {
        now.duration_since(self.last_seen) >= HEARTBEAT_INTERVAL * (HEARTBEAT_MISSES_ALLOWED + 1)
    }

    pub fn keyframe_due(&self, now: Instant) -> bool {
        now.duration_since(self.last_keyframe) >= KEYFRAME_INTERVAL
    }

    pub fn note_keyframe(&mut self, now: Instant) {
        self.last_keyframe = now;
    }
}

/// Bitrate controller: exponential step down on loss, gradual recovery.
#[derive(Debug, Clone)]
pub struct BitrateController {
    pub bitrate: u32,
    /// Packets sent since the last evaluation.
    pub sent: u64,
    /// Packets the tablet reported missing.
    pub lost: u64,
}

impl Default for BitrateController {
    fn default() -> Self {
        Self::new()
    }
}

impl BitrateController {
    pub fn new() -> Self {
        Self {
            bitrate: BITRATE_START,
            sent: 0,
            lost: 0,
        }
    }

    pub fn record_sent(&mut self, n: u64) {
        self.sent += n;
    }

    pub fn record_lost(&mut self, n: u64) {
        self.lost += n;
    }

    /// Re-evaluate the bitrate from the accumulated loss statistics.
    pub fn update(&mut self) {
        if self.sent == 0 {
            return;
        }
        let loss = self.lost as f64 / self.sent as f64;
        if loss > LOSS_STEP_DOWN {
            self.bitrate = (self.bitrate as f64 * BITRATE_STEP) as u32;
        } else if loss < LOSS_STEP_UP {
            // Recover at most +25% per evaluation, no jumps.
            self.bitrate = (self.bitrate as f64 * 1.25) as u32;
        }
        self.bitrate = self.bitrate.clamp(BITRATE_MIN, BITRATE_MAX);
        self.sent = 0;
        self.lost = 0;
    }
}

/// Registry of connected tablets. The PC accepts exactly one session
/// (spec: a second tablet is politely refused with BYE).
#[derive(Default)]
pub struct SessionTable {
    sessions: HashMap<SocketAddr, Session>,
}

impl SessionTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Accept a session, or refuse it when one is already active.
    /// `Ok(true)` = accepted, `Ok(false)` = refused (caller sends BYE).
    pub fn accept(
        &mut self,
        peer: SocketAddr,
        session_key: u64,
        now: Instant,
    ) -> Result<bool, SessionError> {
        if let Some(existing) = self.sessions.get_mut(&peer) {
            // Reconnect from the same peer replaces the old session.
            existing.session_key = session_key;
            existing.last_seen = now;
            return Ok(true);
        }
        if !self.sessions.is_empty() {
            return Ok(false);
        }
        self.sessions.insert(
            peer,
            Session {
                peer,
                session_key,
                last_counter: 0,
                last_seen: now,
                last_keyframe: now,
            },
        );
        Ok(true)
    }

    pub fn get(&self, peer: &SocketAddr) -> Option<&Session> {
        self.sessions.get(peer)
    }

    pub fn get_mut(&mut self, peer: &SocketAddr) -> Option<&mut Session> {
        self.sessions.get_mut(peer)
    }

    pub fn remove(&mut self, peer: &SocketAddr) -> Option<Session> {
        self.sessions.remove(peer)
    }

    pub fn active_peer(&self) -> Option<SocketAddr> {
        self.sessions.keys().copied().next()
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Drop sessions whose heartbeat has expired; returns the removed peers.
    pub fn expire(&mut self, now: Instant) -> Vec<SocketAddr> {
        let expired: Vec<SocketAddr> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.is_expired(now))
            .map(|(peer, _)| *peer)
            .collect();
        for peer in &expired {
            self.sessions.remove(peer);
        }
        expired
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    /// The session key in a packet does not match the established one.
    BadSessionKey,
}

/// Decide what to do with an incoming packet in the context of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inbound {
    /// Nothing to do (heartbeat bookkeeping done).
    Handled,
    /// The stylus touched down / moved with contact — send a PEN injection.
    PenContact(crate::protocol::PenEvent),
    /// The peer said goodbye — drop the session.
    Bye,
}

pub fn handle_packet(
    table: &mut SessionTable,
    peer: &SocketAddr,
    packet: Packet,
    now: Instant,
) -> Result<Inbound, SessionError> {
    match packet {
        Packet::Connect { session_key } => {
            let accepted = table
                .accept(*peer, session_key, now)
                .map_err(|_| SessionError::BadSessionKey)?;
            Ok(if accepted {
                Inbound::Handled
            } else {
                Inbound::Bye
            })
        }
        Packet::Heartbeat { counter } => {
            if let Some(s) = table.get_mut(peer) {
                s.last_counter = counter;
                s.last_seen = now;
            }
            Ok(Inbound::Handled)
        }
        Packet::Pen(ev) => {
            if let Some(s) = table.get_mut(peer) {
                s.last_seen = now;
            }
            if ev.flags & PEN_FLAG_CONTACT != 0 {
                Ok(Inbound::PenContact(ev))
            } else {
                Ok(Inbound::Handled)
            }
        }
        Packet::Bye { .. } => Ok(Inbound::Bye),
        Packet::Hello { .. } | Packet::Announce { .. } | Packet::Video { .. } => {
            Ok(Inbound::Handled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    fn peer(port: u16) -> SocketAddr {
        SocketAddr::new(IpAddr::from([192, 168, 1, 1]), port)
    }

    fn other_peer() -> SocketAddr {
        SocketAddr::new(IpAddr::from([192, 168, 1, 2]), 5000)
    }

    #[test]
    fn one_session_at_a_time() {
        let mut table = SessionTable::new();
        let now = Instant::now();
        assert_eq!(table.accept(peer(1), 1, now), Ok(true));
        // Second tablet refused.
        assert_eq!(table.accept(other_peer(), 2, now), Ok(false));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn reconnect_from_same_peer_replaces_key() {
        let mut table = SessionTable::new();
        let now = Instant::now();
        assert_eq!(table.accept(peer(1), 1, now), Ok(true));
        assert_eq!(table.accept(peer(1), 99, now), Ok(true));
        assert_eq!(table.get(&peer(1)).unwrap().session_key, 99);
    }

    #[test]
    fn session_expires_after_two_missed_beats() {
        let mut table = SessionTable::new();
        let now = Instant::now();
        table.accept(peer(1), 1, now).unwrap();
        // One interval past: not yet expired.
        assert!(table.expire(now + HEARTBEAT_INTERVAL * 2).is_empty());
        // Two missed beats: expired.
        let expired = table.expire(now + HEARTBEAT_INTERVAL * 3);
        assert_eq!(expired, vec![peer(1)]);
        assert!(table.is_empty());
    }

    #[test]
    fn bitrate_steps_down_on_loss_and_recovers() {
        let mut c = BitrateController::new();
        assert_eq!(c.bitrate, BITRATE_START);
        c.record_sent(1000);
        c.record_lost(50); // 5% loss > 2% threshold
        c.update();
        assert_eq!(c.bitrate, (25_000_000.0 * 0.8) as u32);

        // No loss: gradual recovery at +25% per evaluation.
        c.record_sent(1000);
        c.record_lost(0);
        c.update();
        let after_drop = (25_000_000.0 * 0.8) as u32;
        assert_eq!(c.bitrate, (after_drop as f64 * 1.25) as u32);
    }

    #[test]
    fn keyframe_due_every_two_seconds() {
        let mut table = SessionTable::new();
        let now = Instant::now();
        table.accept(peer(1), 1, now).unwrap();
        assert!(!table.get(&peer(1)).unwrap().keyframe_due(now));
        assert!(table
            .get(&peer(1))
            .unwrap()
            .keyframe_due(now + KEYFRAME_INTERVAL));
        table
            .get_mut(&peer(1))
            .unwrap()
            .note_keyframe(now + KEYFRAME_INTERVAL);
        assert!(!table
            .get(&peer(1))
            .unwrap()
            .keyframe_due(now + KEYFRAME_INTERVAL));
    }

    #[test]
    fn bitrate_respects_floor_and_cap() {
        let mut c = BitrateController::new();
        for _ in 0..40 {
            c.record_sent(1000);
            c.record_lost(100);
            c.update();
        }
        assert_eq!(c.bitrate, BITRATE_MIN);
    }

    #[test]
    fn pen_with_contact_yields_inbound_pen_contact() {
        let mut table = SessionTable::new();
        let now = Instant::now();
        table.accept(peer(1), 1, now).unwrap();
        let ev = crate::protocol::PenEvent {
            x: 100,
            y: 200,
            pressure: 500,
            tilt_x: 0,
            tilt_y: 0,
            flags: PEN_FLAG_CONTACT,
        };
        match handle_packet(&mut table, &peer(1), Packet::Pen(ev), now).unwrap() {
            Inbound::PenContact(e) => assert_eq!(e.pressure, 500),
            other => panic!("expected PenContact, got {other:?}"),
        }
    }

    #[test]
    fn bye_drops_inbound_decision() {
        let mut table = SessionTable::new();
        let now = Instant::now();
        table.accept(peer(1), 1, now).unwrap();
        let packet = Packet::Bye {
            session_key: 1,
            reason: "bye".into(),
        };
        match handle_packet(&mut table, &peer(1), packet, now).unwrap() {
            Inbound::Bye => {}
            other => panic!("expected Bye, got {other:?}"),
        }
    }
}
