//! The Noise `XXpsk3` handshake and transport over `snow`.
//!
//! Each connection uses a fresh static key pair and empty handshake payloads.
//! Every builder takes [`Resolver`], which zeroizes the keys it holds.
//! Writes return wire bytes with the 2-byte length; reads take the message
//! that followed the length.

use std::fmt;

use snow::params::NoiseParams;
use snow::{Builder, HandshakeState, Keypair, TransportState};
use zeroize::Zeroizing;

use crate::framing::frame;
use crate::key::Psk;
use crate::limits::{MAX_NOISE_MESSAGE, MAX_PLAINTEXT, TAG_LEN};
use crate::reason::Reason;
use crate::resolver::Resolver;

/// The Noise protocol name.
pub const PROTOCOL_NAME: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";

/// Lengths of handshake messages 1 to 3 with empty payloads.
pub const MESSAGE_LENS: [usize; 3] = [48, 96, 64];

/// Which side of the handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The initiator.
    Sender,
    /// The responder.
    Receiver,
}

/// A local failure inside `snow`: parameter setup, key generation, or a call
/// out of turn. Carries the step name, never key material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoiseError(pub &'static str);

impl fmt::Display for NoiseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "noise: {}", self.0)
    }
}

impl std::error::Error for NoiseError {}

/// A handshake in progress.
pub struct Handshake {
    state: HandshakeState,
    next: usize,
}

impl Handshake {
    /// A handshake for `role` with a fresh static key pair. The private key
    /// `snow` returns is zeroized once the handshake holds its copy.
    pub fn new(role: Role, psk: &Psk, prologue: &[u8; 16]) -> Result<Handshake, NoiseError> {
        let builder = builder()?;
        let Keypair { private, .. } = builder
            .generate_keypair()
            .map_err(|_| NoiseError("generate static key pair"))?;
        let private = Zeroizing::new(private);
        build(role, builder, psk, prologue, &private)
    }

    /// A handshake with fixed static and ephemeral private keys, for the golden vectors.
    #[cfg(test)]
    pub(crate) fn with_fixed_keys(
        role: Role,
        psk: &Psk,
        prologue: &[u8; 16],
        static_private: &[u8; 32],
        ephemeral_private: &[u8; 32],
    ) -> Result<Handshake, NoiseError> {
        #[allow(clippy::disallowed_methods)]
        let builder = builder()?.fixed_ephemeral_key_for_testing_only(ephemeral_private);
        build(role, builder, psk, prologue, static_private)
    }

    /// Writes the next handshake message with an empty payload.
    pub fn write_message(&mut self) -> Result<Vec<u8>, NoiseError> {
        self.write_with_payload(&[])
    }

    pub(crate) fn write_with_payload(&mut self, payload: &[u8]) -> Result<Vec<u8>, NoiseError> {
        let mut buf = vec![0u8; MAX_NOISE_MESSAGE];
        let len = self
            .state
            .write_message(payload, &mut buf)
            .map_err(|_| NoiseError("write handshake message"))?;
        self.next = self.next.saturating_add(1);
        frame(buf.get(..len).unwrap_or_default())
            .map_err(|_| NoiseError("handshake message length"))
    }

    /// Reads the next handshake message.
    ///
    /// A failure to decrypt message 3 is `AUTH_FAILED`. A short message, any
    /// other failure, or a non-empty payload is `MALFORMED_FRAME`.
    pub fn read_message(&mut self, message: &[u8]) -> Result<(), Reason> {
        let index = self.next;
        self.next = self.next.saturating_add(1);
        let min = MESSAGE_LENS.get(index).ok_or(Reason::MalformedFrame)?;
        if message.len() < *min {
            return Err(Reason::MalformedFrame);
        }
        let mut payload = vec![0u8; MAX_NOISE_MESSAGE];
        match self.state.read_message(message, &mut payload) {
            Ok(0) => Ok(()),
            Ok(_) => Err(Reason::MalformedFrame),
            Err(snow::Error::Decrypt) if index == 2 => Err(Reason::AuthFailed),
            Err(_) => Err(Reason::MalformedFrame),
        }
    }

    /// True once all three messages are written or read.
    pub fn is_finished(&self) -> bool {
        self.state.is_handshake_finished()
    }

    /// The handshake hash, available once finished.
    pub fn handshake_hash(&self) -> Vec<u8> {
        self.state.get_handshake_hash().to_vec()
    }

    /// Switches a finished handshake to transport mode.
    pub fn into_transport(self) -> Result<Transport, NoiseError> {
        self.state
            .into_transport_mode()
            .map(|state| Transport { state })
            .map_err(|_| NoiseError("handshake not finished"))
    }
}

fn builder() -> Result<Builder<'static>, NoiseError> {
    let params: NoiseParams = PROTOCOL_NAME
        .parse()
        .map_err(|_| NoiseError("protocol name"))?;
    Ok(Builder::with_resolver(params, Box::new(Resolver)))
}

fn build(
    role: Role,
    builder: Builder<'_>,
    psk: &Psk,
    prologue: &[u8; 16],
    static_private: &[u8],
) -> Result<Handshake, NoiseError> {
    let builder = builder
        .local_private_key(static_private)
        .and_then(|b| b.psk(3, psk.as_bytes()))
        .and_then(|b| b.prologue(prologue))
        .map_err(|_| NoiseError("handshake parameters"))?;
    let state = match role {
        Role::Sender => builder.build_initiator(),
        Role::Receiver => builder.build_responder(),
    }
    .map_err(|_| NoiseError("build handshake"))?;
    Ok(Handshake { state, next: 0 })
}

/// A transport message that failed to decrypt. The session ends with no reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecryptFailed;

/// Transport mode after the handshake: implicit nonces, no rekeying.
pub struct Transport {
    state: TransportState,
}

impl Transport {
    /// Encrypts a plaintext of at most 65519 bytes and returns its wire bytes.
    pub fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, NoiseError> {
        let mut wire = Vec::new();
        self.seal_into(plaintext, &mut wire)?;
        Ok(wire)
    }

    /// [`Self::seal`] into `wire`, replacing its content, so a caller that
    /// reuses one buffer allocates once per connection rather than per frame.
    pub fn seal_into(&mut self, plaintext: &[u8], wire: &mut Vec<u8>) -> Result<(), NoiseError> {
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(NoiseError("plaintext over 65519 bytes"));
        }
        let body_len = plaintext.len().saturating_add(TAG_LEN);
        wire.clear();
        wire.resize(body_len.saturating_add(2), 0);
        let len = match wire.get_mut(2..) {
            Some(body) => self
                .state
                .write_message(plaintext, body)
                .map_err(|_| NoiseError("encrypt transport message"))?,
            None => return Err(NoiseError("transport message length")),
        };
        let header = u16::try_from(len).map_err(|_| NoiseError("transport message length"))?;
        wire.truncate(len.saturating_add(2));
        if let Some(head) = wire.get_mut(..2) {
            head.copy_from_slice(&header.to_be_bytes());
        }
        Ok(())
    }

    /// Decrypts the next transport message received.
    pub fn open(&mut self, message: &[u8]) -> Result<Vec<u8>, DecryptFailed> {
        let mut plaintext = Vec::new();
        self.open_into(message, &mut plaintext)?;
        Ok(plaintext)
    }

    /// [`Self::open`] into `plaintext`, replacing its content. On failure
    /// `plaintext` is left empty.
    pub fn open_into(
        &mut self,
        message: &[u8],
        plaintext: &mut Vec<u8>,
    ) -> Result<(), DecryptFailed> {
        plaintext.clear();
        plaintext.resize(message.len().min(MAX_NOISE_MESSAGE), 0);
        match self.state.read_message(message, plaintext) {
            Ok(len) => {
                plaintext.truncate(len);
                Ok(())
            }
            Err(_) => {
                plaintext.clear();
                Err(DecryptFailed)
            }
        }
    }

    /// Nonce of the next message sealed.
    pub fn sending_nonce(&self) -> u64 {
        self.state.sending_nonce()
    }

    /// Nonce of the next message opened.
    pub fn receiving_nonce(&self) -> u64 {
        self.state.receiving_nonce()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preamble::{SUPPORTED, prologue, receiver_preamble, sender_preamble};

    fn pair(sender_psk: &Psk, receiver_psk: &Psk) -> (Handshake, Handshake) {
        let s = sender_preamble(SUPPORTED);
        let (l, _) = receiver_preamble(SUPPORTED, SUPPORTED);
        let p = prologue(&s, &l);
        (
            Handshake::new(Role::Sender, sender_psk, &p).unwrap(),
            Handshake::new(Role::Receiver, receiver_psk, &p).unwrap(),
        )
    }

    fn body(wire: &[u8]) -> &[u8] {
        &wire[2..]
    }

    #[test]
    fn handshake_messages_are_48_96_and_64_bytes() {
        let psk = Psk::from_bytes([3; 32]);
        let (mut s, mut l) = pair(&psk, &psk);
        let m1 = s.write_message().unwrap();
        l.read_message(body(&m1)).unwrap();
        let m2 = l.write_message().unwrap();
        s.read_message(body(&m2)).unwrap();
        let m3 = s.write_message().unwrap();
        l.read_message(body(&m3)).unwrap();
        let lens = [m1.len() - 2, m2.len() - 2, m3.len() - 2];
        assert_eq!(lens, MESSAGE_LENS);
        assert!(s.is_finished() && l.is_finished());
        assert_eq!(s.handshake_hash(), l.handshake_hash());
        let mut st = s.into_transport().unwrap();
        let mut lt = l.into_transport().unwrap();
        let wire = lt.seal(&[0x17]).unwrap();
        assert_eq!(wire.len(), 2 + 1 + 16);
        assert_eq!(st.open(body(&wire)), Ok(vec![0x17]));
        assert_eq!(st.receiving_nonce(), 1);
    }

    #[test]
    fn a_wrong_psk_fails_message_3_as_auth_failed() {
        let (mut s, mut l) = pair(&Psk::from_bytes([1; 32]), &Psk::from_bytes([2; 32]));
        let m1 = s.write_message().unwrap();
        l.read_message(body(&m1)).unwrap();
        let m2 = l.write_message().unwrap();
        s.read_message(body(&m2)).unwrap();
        let m3 = s.write_message().unwrap();
        assert_eq!(l.read_message(body(&m3)), Err(Reason::AuthFailed));
    }

    #[test]
    fn a_non_empty_or_short_message_is_malformed() {
        let psk = Psk::from_bytes([3; 32]);
        let (mut s, mut l) = pair(&psk, &psk);
        let m1 = s.write_with_payload(b"x").unwrap();
        assert_eq!(l.read_message(body(&m1)), Err(Reason::MalformedFrame));
        let (mut s, mut l) = pair(&psk, &psk);
        let m1 = s.write_message().unwrap();
        assert_eq!(
            l.read_message(&body(&m1)[..47]),
            Err(Reason::MalformedFrame)
        );
        let (mut s, mut l) = pair(&psk, &psk);
        let mut m1 = s.write_message().unwrap();
        m1[40] ^= 1;
        assert_eq!(l.read_message(body(&m1)), Err(Reason::MalformedFrame));
    }

    #[test]
    fn reused_buffers_seal_and_open_frames_of_any_length_in_order() {
        let psk = Psk::from_bytes([3; 32]);
        let (mut s, mut l) = pair(&psk, &psk);
        let m1 = s.write_message().unwrap();
        l.read_message(body(&m1)).unwrap();
        let m2 = l.write_message().unwrap();
        s.read_message(body(&m2)).unwrap();
        let m3 = s.write_message().unwrap();
        l.read_message(body(&m3)).unwrap();
        let mut st = s.into_transport().unwrap();
        let mut lt = l.into_transport().unwrap();
        let (mut wire, mut plain) = (Vec::new(), Vec::new());
        for len in [MAX_PLAINTEXT, 1, 32_769, 0, 7] {
            let sent: Vec<u8> = (0..len).map(|i| (i % 253) as u8).collect();
            st.seal_into(&sent, &mut wire).unwrap();
            assert_eq!(wire.len(), 2 + len + TAG_LEN);
            assert_eq!(
                usize::from(u16::from_be_bytes([wire[0], wire[1]])),
                len + TAG_LEN
            );
            lt.open_into(body(&wire), &mut plain).unwrap();
            assert_eq!(plain, sent);
        }
        assert!(
            st.seal_into(&vec![0; MAX_PLAINTEXT + 1], &mut wire)
                .is_err()
        );
        st.seal_into(&[0x17], &mut wire).unwrap();
        let last = wire.len() - 1;
        wire[last] ^= 1;
        assert_eq!(lt.open_into(body(&wire), &mut plain), Err(DecryptFailed));
        assert!(plain.is_empty());
    }

    #[test]
    fn a_tampered_transport_frame_fails_to_decrypt() {
        let psk = Psk::from_bytes([3; 32]);
        let (mut s, mut l) = pair(&psk, &psk);
        let m1 = s.write_message().unwrap();
        l.read_message(body(&m1)).unwrap();
        let m2 = l.write_message().unwrap();
        s.read_message(body(&m2)).unwrap();
        let m3 = s.write_message().unwrap();
        l.read_message(body(&m3)).unwrap();
        let mut st = s.into_transport().unwrap();
        let mut lt = l.into_transport().unwrap();
        let mut wire = st.seal(&[0x17]).unwrap();
        let last = wire.len() - 1;
        wire[last] ^= 0x80;
        assert_eq!(lt.open(body(&wire)), Err(DecryptFailed));
    }
}
