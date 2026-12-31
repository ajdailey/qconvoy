# qconvoy-proto

`qconvoy-proto` implements QConvoy protocol version 1: frame layouts, the
preamble exchange and admission block, the Noise `XXpsk3` session over
`snow`, key text and fingerprints, name mapping, and the sender and receiver
state machines.
`PROTOCOL.md` at the repository root is the specification.

The crate performs no I/O. It opens no socket or file, reads no clock and
starts no thread; `qconvoy-core` supplies all of that.

---

## Map

| Module | Responsibility |
|---|---|
| `frame` | Encode and decode of every transport frame; layout limits return `MALFORMED_FRAME`, an unknown type `UNEXPECTED_FRAME` |
| `offer` | The `OFFER` metadata rules answered with `NAK`, checked in the order of the specification's table |
| `preamble` | Preamble build and parse, version selection, the refusing receiver preamble, the 16-byte prologue |
| `admission` | `AdmissionKey`: the admission key, the 40-byte first flight, and `check` in the specification's order (preamble, version, tag in constant time, time window); the replay check is the caller's |
| `framing` | The 2-byte length header and the 3-byte cleartext refusal |
| `noise` | `Handshake` and `Transport` over `snow`: fresh static keys, empty payloads, reason mapping for handshake failures |
| `resolver` | The `snow` crypto resolver: X25519, ChaChaPoly and BLAKE2s that zeroize their keys |
| `key` | `Psk`, key text parse and format, `Fingerprint`; `Psk` and key text are zeroized on drop |
| `names` | Landed-name mapping and the `name (n).ext` collision candidates, each at most 255 bytes |
| `id` | `MessageId`: UUIDv7 minting from caller-supplied time and randomness, version and window checks |
| `receiver` | `ReceiverMachine` (sealed phase) and `ReceiverSession` (preamble, handshake, encryption) |
| `sender` | `SenderMachine` and `SenderSession`, the same split |
| `deadline`, `limits`, `reason` | Fixed values: deadlines, limits, the closed reason list with its retry rules |
| `fuzzing` | Fuzz target bodies for frames, preambles, the admission check, key text and names; test and fuzz builds only |

## Driving a session

`ReceiverSession` and `SenderSession` take the bytes the caller read and return
outputs: wire bytes to write and actions to carry out. The caller reads the
2-byte header with `framing::header`, then calls `on_refusal` with the reason
byte or `on_message` with the message bytes. Outputs must be carried out in the
order returned.

Three receiver outputs need a caller decision, returned through the method in
the Answer column:

| Output | Caller work | Answer |
|---|---|---|
| `ReceiverOutput::Authenticated` | Reserve a session slot | `admit(slot_free)` |
| `Action::LookUp` | Read the id's landed record, resume record and other-session state; measure free space, less the bytes other accepted transfers still have to write | `resolve_offer(&OfferRecords)` |
| `Action::Land` | Compare the incremental BLAKE3 hash with the `DIGEST` hash, sync, place, record the id | `landing_finished(Ok(name))` or a `LandingFailure` |

Caller requirements:

- The records of one id can change between `Action::LookUp` and
  `Action::Begin` when sessions share ids: another session's landing can
  start or end. When `offer_remaining(&records)` is `Some`, claim the id, read
  the records again under the claim and resolve with those; otherwise an offer
  resolved from the first read displaces a landing or lands the id twice.
- `offer_remaining` returns the bytes the transfer still has to write. Reserve
  them in one step with the free-space check before resolving; otherwise two
  offers at once both take the last space.
- `Action::Displace` precedes the `ACCEPT` it allows. The caller must call
  `displaced()` on the other session and stop its staging writes before it
  writes that `ACCEPT`; otherwise both sessions write the same staging file.
- `Action::Release` retains the staged data for resume; `Action::Discard`
  deletes the staged data and the resume record.
- A failed `Action::Stage` write or sync is reported with `staging_failed()`,
  which ends the session with `ERROR` `STAGING_FAILED`. Once `Action::Land` is
  issued, a staging failure is a `LandingFailure::StagingFailed` instead.
- A landing continues after its session ends. `landing_finished` then returns
  nothing, and the caller records the outcome itself.
- `OfferRecords::landed` carries the recorded hash, which `ACK` "landed
  earlier" sends. Report `Elsewhere::Landing` also for an id whose placement
  began and is not yet recorded, so the offer is answered `IN_PROGRESS`.
- `Outcome::Landed` carries the receiver's hash. The sender compares it with
  the `DIGEST` hash, or for "landed earlier" with its own hash of the file,
  before it reports the file landed or removes it.
- Read `deadline()` after every input and re-arm the timer from it; call
  `deadline_expired()` on expiry. The receiver handshake deadline runs from
  accept and the sender `WELCOME` deadline from connect; neither is re-armed.
- After `SenderAction::Accepted`, the sender calls `data` for each chunk that
  `next_chunk()` names, then `digest` with the BLAKE3 hash of the whole file,
  resumed prefix included. A chunk of the wrong length is a `UsageError`.

## Test-only ephemeral keys

Only `#[cfg(test)]` code may call `snow`'s
`Builder::fixed_ephemeral_key_for_testing_only`. The workspace `clippy.toml`
disallows the method, so the gate fails any call without an
`#[allow(clippy::disallowed_methods)]`; two unit test helpers carry one.

## Key zeroization

Every `snow::Builder` takes `resolver::Resolver`, which wraps
`curve25519-dalek`, `chacha20poly1305` and `blake2`; the RNG is `getrandom`.
`snow` is built without its default resolver, so every session uses this one.

| Type | Holds | Zeroized |
|---|---|---|
| `X25519` | a static or ephemeral private key, the DH output | on drop, and when `set` or `generate` replaces the key; the DH output once `snow` has it |
| `ChaChaPoly` | a handshake or transport key | on drop, and when `set` replaces it; the per-message states on drop |
| `Blake2s` | HMAC and HKDF keys | the pads, inner hash and PRK on return; the hasher after each HMAC and on drop |

`Handshake::new` holds the generated static private key in a `Zeroizing`
buffer until `snow` has its copy.

`curve25519-dalek`, `chacha20poly1305`, `poly1305` and `blake2` zeroize only
with their `zeroize` feature on. The crate's tests fail to compile without the
features, except `poly1305`'s: keep that one when changing dependencies.

Not zeroized, all owned by `snow` or its dependencies:

- the chaining key and HKDF outputs in `snow`'s symmetric state;
- `snow`'s copy of the PSK in the handshake state;
- the key arrays `snow` passes to `set`;
- stack temporaries inside `snow` and `curve25519-dalek`, including copies
  left by moves.

## Dependencies

`snow` is built without default features. The cipher suite's crates are direct
dependencies with exact pins. The older copies of them in `Cargo.lock` come
from the `clatter` dev-dependency and never reach a shipped binary.

## Testing

The `#[cfg(test)]` module `src/vectors/` produces the golden vectors,
`vectors/v1.json` at the repository root, from fixed keys and inputs. One test
regenerates the file and compares it byte for byte; another replays it from its
own inputs.

Regenerate with:

```sh
cargo test -p qconvoy-proto -- --ignored regenerate_vectors
```

A vector that moves is a protocol change: edit `PROTOCOL.md` first.

Two cross-checks run the cipher suite against implementations other than
`snow`:

- `src/vectors/cacophony.rs` runs the public cacophony vector for the protocol
  name through `snow` and the resolver.
- `tests/clatter_vectors.rs` regenerates the handshake and the first `WELCOME`
  of `vectors/v1.json` through clatter.

`fuzzing` replays every input under `fuzz/regressions/` for its targets.
