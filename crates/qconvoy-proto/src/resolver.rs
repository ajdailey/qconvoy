//! The `snow` crypto resolver for `Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s`:
//! X25519 over `curve25519-dalek`, ChaChaPoly over `chacha20poly1305` and
//! BLAKE2s over `blake2`, the crates `snow`'s default resolver uses. Each
//! implementation zeroizes the key material it holds on drop and when it is
//! replaced. Every other choice resolves to `None`, so `snow` refuses any other
//! protocol name.

use blake2::{Blake2s256, Digest};
use chacha20poly1305::aead::AeadInOut;
use chacha20poly1305::aead::inout::InOutBuf;
use chacha20poly1305::{ChaCha20Poly1305, Key, KeyInit, Nonce, Tag};
use curve25519_dalek::montgomery::MontgomeryPoint;
use snow::Error;
use snow::params::{CipherChoice, DHChoice, HashChoice};
use snow::resolvers::CryptoResolver;
use snow::types::{Cipher, Dh, Hash, Random};
use zeroize::{Zeroize, Zeroizing};

const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16;
const BLOCK_LEN: usize = 64;
const HASH_LEN: usize = 32;

/// Resolves the cipher suite of [`crate::noise::PROTOCOL_NAME`] and the OS
/// random source.
pub(crate) struct Resolver;

impl CryptoResolver for Resolver {
    fn resolve_rng(&self) -> Option<Box<dyn Random>> {
        Some(Box::new(OsRandom))
    }

    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        matches!(choice, DHChoice::Curve25519).then(|| Box::new(X25519::default()) as Box<dyn Dh>)
    }

    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        matches!(choice, HashChoice::Blake2s).then(|| Box::new(Blake2s::default()) as Box<dyn Hash>)
    }

    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        matches!(choice, CipherChoice::ChaChaPoly)
            .then(|| Box::new(ChaChaPoly::default()) as Box<dyn Cipher>)
    }
}

struct OsRandom;

impl Random for OsRandom {
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Error> {
        getrandom::fill(dest).map_err(|_| Error::Rng)
    }
}

/// An X25519 key pair; the private key is zeroized on drop and overwritten in
/// place by `set` and `generate`.
#[derive(Default)]
struct X25519 {
    private: Zeroizing<[u8; KEY_LEN]>,
    public: [u8; KEY_LEN],
}

impl X25519 {
    fn derive_public(&mut self) {
        self.public = MontgomeryPoint::mul_base_clamped(*self.private).to_bytes();
    }
}

impl Dh for X25519 {
    fn name(&self) -> &'static str {
        "25519"
    }

    fn pub_len(&self) -> usize {
        KEY_LEN
    }

    fn priv_len(&self) -> usize {
        KEY_LEN
    }

    // `snow` does not check the length: a short key is zero-padded, never
    // mixed with the key it replaces.
    fn set(&mut self, privkey: &[u8]) {
        self.private.zeroize();
        self.private
            .iter_mut()
            .zip(privkey)
            .for_each(|(d, s)| *d = *s);
        self.derive_public();
    }

    fn generate(&mut self, rng: &mut dyn Random) -> Result<(), Error> {
        rng.try_fill_bytes(&mut *self.private)?;
        self.derive_public();
        Ok(())
    }

    fn pubkey(&self) -> &[u8] {
        &self.public
    }

    fn privkey(&self) -> &[u8] {
        &*self.private
    }

    fn dh(&self, pubkey: &[u8], out: &mut [u8]) -> Result<(), Error> {
        let peer: [u8; KEY_LEN] = pubkey
            .get(..KEY_LEN)
            .and_then(|p| p.try_into().ok())
            .ok_or(Error::Dh)?;
        let out = out.get_mut(..KEY_LEN).ok_or(Error::Dh)?;
        let mut shared = MontgomeryPoint(peer).mul_clamped(*self.private);
        out.copy_from_slice(shared.as_bytes());
        shared.zeroize();
        Ok(())
    }
}

/// ChaCha20-Poly1305 with the Noise nonce layout. `ChaCha20Poly1305` zeroizes
/// its key on drop, so `set` wipes the key it replaces.
struct ChaChaPoly {
    aead: ChaCha20Poly1305,
}

impl Default for ChaChaPoly {
    fn default() -> ChaChaPoly {
        ChaChaPoly {
            aead: ChaCha20Poly1305::new(&Key::default()),
        }
    }
}

/// 32 zero bits, then the counter little-endian.
fn nonce(n: u64) -> Nonce {
    let mut bytes = [0u8; 12];
    bytes
        .iter_mut()
        .skip(4)
        .zip(n.to_le_bytes())
        .for_each(|(d, s)| *d = s);
    Nonce::from(bytes)
}

impl Cipher for ChaChaPoly {
    fn name(&self) -> &'static str {
        "ChaChaPoly"
    }

    fn set(&mut self, key: &[u8; KEY_LEN]) {
        self.aead = ChaCha20Poly1305::new(<&Key>::from(key));
    }

    // `snow` sizes `out` and caps a message at 65535 bytes, so neither failure
    // below is reachable. Each writes zeros instead of panicking, and the peer
    // rejects the message.
    fn encrypt(&self, nonce_n: u64, authtext: &[u8], plaintext: &[u8], out: &mut [u8]) -> usize {
        let len = plaintext.len().saturating_add(TAG_LEN);
        let Some((body, tag)) = out
            .get_mut(..len)
            .and_then(|o| o.split_at_mut_checked(plaintext.len()))
        else {
            out.fill(0);
            return out.len();
        };
        let sealed = InOutBuf::new(plaintext, body)
            .map_err(|_| chacha20poly1305::Error)
            .and_then(|buf| {
                self.aead
                    .encrypt_inout_detached(&nonce(nonce_n), authtext, buf)
            });
        match sealed {
            Ok(t) => tag.copy_from_slice(&t),
            Err(_) => {
                body.fill(0);
                tag.fill(0);
            }
        }
        len
    }

    fn decrypt(
        &self,
        nonce_n: u64,
        authtext: &[u8],
        ciphertext: &[u8],
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let len = ciphertext
            .len()
            .checked_sub(TAG_LEN)
            .ok_or(Error::Decrypt)?;
        let (body, tag) = ciphertext.split_at_checked(len).ok_or(Error::Decrypt)?;
        let tag = <&Tag>::try_from(tag).map_err(|_| Error::Decrypt)?;
        let out = out.get_mut(..len).ok_or(Error::Decrypt)?;
        let buf = InOutBuf::new(body, out).map_err(|_| Error::Decrypt)?;
        self.aead
            .decrypt_inout_detached(&nonce(nonce_n), authtext, buf, tag)
            .map_err(|_| Error::Decrypt)?;
        Ok(len)
    }
}

/// BLAKE2s with HMAC and HKDF whose intermediate keys are zeroized. `blake2`'s
/// `zeroize` feature wipes the hasher state on drop; `scrub` overwrites it
/// after every HMAC, because `snow` keeps one hasher for the whole session.
#[derive(Default)]
struct Blake2s {
    hasher: Blake2s256,
}

impl Blake2s {
    /// Hashes one zero block: the block buffer, which holds the last block
    /// hashed, then holds zeros, and the chaining value is reset.
    fn scrub(&mut self) {
        self.hasher.update([0u8; BLOCK_LEN]);
        self.hasher.finalize_reset().as_mut_slice().zeroize();
    }
}

/// `prev` followed by the counter byte `n`, the HKDF input of outputs 2 and 3.
fn counter_input(prev: &[u8], n: u8) -> Zeroizing<[u8; HASH_LEN + 1]> {
    let mut input = Zeroizing::new([n; HASH_LEN + 1]);
    input
        .iter_mut()
        .zip(prev.iter().take(HASH_LEN))
        .for_each(|(d, s)| *d = *s);
    input
}

impl Hash for Blake2s {
    fn name(&self) -> &'static str {
        "BLAKE2s"
    }

    fn block_len(&self) -> usize {
        BLOCK_LEN
    }

    fn hash_len(&self) -> usize {
        HASH_LEN
    }

    fn reset(&mut self) {
        Digest::reset(&mut self.hasher);
    }

    fn input(&mut self, data: &[u8]) {
        self.hasher.update(data);
    }

    fn result(&mut self, out: &mut [u8]) {
        let mut hash = self.hasher.finalize_reset();
        out.iter_mut().zip(hash.iter()).for_each(|(d, s)| *d = *s);
        hash.as_mut_slice().zeroize();
    }

    // `snow` passes keys of at most `HASH_LEN` bytes; HMAC zero-pads them to
    // the block.
    fn hmac(&mut self, key: &[u8], data: &[u8], out: &mut [u8]) {
        let mut ipad = Zeroizing::new([0x36u8; BLOCK_LEN]);
        let mut opad = Zeroizing::new([0x5cu8; BLOCK_LEN]);
        for ((i, o), k) in ipad.iter_mut().zip(opad.iter_mut()).zip(key) {
            *i ^= k;
            *o ^= k;
        }
        let mut inner = Zeroizing::new([0u8; HASH_LEN]);
        self.reset();
        self.input(&*ipad);
        self.input(data);
        self.result(&mut *inner);
        self.input(&*opad);
        self.input(&*inner);
        self.result(out);
        self.scrub();
    }

    fn hkdf(
        &mut self,
        chaining_key: &[u8],
        input_key_material: &[u8],
        outputs: usize,
        out1: &mut [u8],
        out2: &mut [u8],
        out3: &mut [u8],
    ) {
        let mut prk = Zeroizing::new([0u8; HASH_LEN]);
        self.hmac(chaining_key, input_key_material, &mut *prk);
        self.hmac(&*prk, &[1], out1);
        if outputs == 1 {
            return;
        }
        self.hmac(&*prk, &*counter_input(out1, 2), out2);
        if outputs == 2 {
            return;
        }
        self.hmac(&*prk, &*counter_input(out2, 3), out3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blake2::Blake2sVarCore;
    use blake2::digest::block_api::{Buffer, CtOutWrapper};
    use blake2::digest::consts::U32;

    #[test]
    fn only_the_v1_suite_resolves() {
        let r = Resolver;
        assert!(r.resolve_dh(&DHChoice::Curve448).is_none());
        assert!(r.resolve_hash(&HashChoice::SHA256).is_none());
        assert!(r.resolve_hash(&HashChoice::Blake2b).is_none());
        assert!(r.resolve_cipher(&CipherChoice::AESGCM).is_none());
        assert!(r.resolve_dh(&DHChoice::Curve25519).is_some());
        assert!(r.resolve_rng().is_some());
    }

    #[test]
    fn blake2s_hkdf_matches_hmac_from_its_definition() {
        // HMAC-BLAKE2s from its definition, with a fresh hasher per step.
        fn reference(key: &[u8], data: &[u8]) -> [u8; HASH_LEN] {
            let mut ipad = [0x36u8; BLOCK_LEN];
            let mut opad = [0x5cu8; BLOCK_LEN];
            for (i, k) in key.iter().enumerate() {
                ipad[i] ^= k;
                opad[i] ^= k;
            }
            let inner = Blake2s256::new()
                .chain_update(ipad)
                .chain_update(data)
                .finalize();
            Blake2s256::new()
                .chain_update(opad)
                .chain_update(inner)
                .finalize()
                .into()
        }
        let mut h = Blake2s::default();
        let ck = [7u8; HASH_LEN];
        let ikm = [9u8; 32];
        let (mut o1, mut o2, mut o3) = ([0u8; 64], [0u8; 64], [0u8; 64]);
        h.hkdf(&ck, &ikm, 3, &mut o1, &mut o2, &mut o3);
        let prk = reference(&ck, &ikm);
        let r1 = reference(&prk, &[1]);
        let mut in2 = r1.to_vec();
        in2.push(2);
        let r2 = reference(&prk, &in2);
        let mut in3 = r2.to_vec();
        in3.push(3);
        assert_eq!(o1[..32], r1);
        assert_eq!(o2[..32], r2);
        assert_eq!(o3[..32], reference(&prk, &in3));
        // The scrub leaves the hasher at its initial state.
        h.input(b"abc");
        let mut out = [0u8; 32];
        h.result(&mut out);
        assert_eq!(out[..], Blake2s256::digest(b"abc")[..]);
    }

    #[test]
    fn a_short_ciphertext_or_output_fails_to_decrypt() {
        let mut c = ChaChaPoly::default();
        c.set(&[1; KEY_LEN]);
        let mut out = [0u8; 64];
        assert!(matches!(
            c.decrypt(0, &[], &[0; 15], &mut out),
            Err(Error::Decrypt)
        ));
        let mut sealed = [0u8; 20];
        assert_eq!(c.encrypt(0, &[], &[5; 4], &mut sealed), 20);
        assert!(matches!(
            c.decrypt(0, &[], &sealed, &mut [0u8; 3]),
            Err(Error::Decrypt)
        ));
        assert_eq!(c.decrypt(0, &[], &sealed, &mut out).ok(), Some(4));
        assert_eq!(out[..4], [5; 4]);
    }

    #[test]
    fn the_cipher_and_hasher_zeroize_on_drop() {
        fn zeroized_on_drop<T: zeroize::ZeroizeOnDrop>() {}
        zeroized_on_drop::<ChaCha20Poly1305>();
        // `Blake2s256` has no marker of its own; its two fields carry it.
        zeroized_on_drop::<CtOutWrapper<Blake2sVarCore, U32>>();
        zeroized_on_drop::<Buffer<Blake2sVarCore>>();
    }

    #[test]
    fn a_short_peer_key_is_a_dh_error() {
        let mut x = X25519::default();
        x.set(&[3; KEY_LEN]);
        let mut out = [0u8; 32];
        assert!(matches!(x.dh(&[9; 31], &mut out), Err(Error::Dh)));
        assert!(x.dh(&[9; 32], &mut out).is_ok());
    }
}
