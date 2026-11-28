# qconvoy-proto

`qconvoy-proto` implements QConvoy protocol version 1: frame layouts, the
preamble exchange, the Noise `XXpsk3` session over `snow`, key text and
fingerprints, name mapping, and the sender and listener state machines.
`PROTOCOL.md` at the repository root is the specification.

The crate performs no I/O. It opens no socket or file, reads no clock and
starts no thread; `qconvoy-core` supplies all of that.

## Modules

| Module | Responsibility |
|---|---|
| `frame` | Encode and decode of every transport frame; layout limits return `MALFORMED_FRAME`, an unknown type `UNEXPECTED_FRAME` |
| `offer` | The `OFFER` metadata rules answered with `NAK`, checked in the order of the specification's table |
| `preamble` | Preamble build and parse, version selection, the 16-byte prologue |
| `framing` | The 2-byte length header and the 3-byte cleartext refusal |
| `noise` | `Handshake` and `Transport` over `snow`: fresh static keys, empty payloads, reason mapping for handshake failures |
| `key` | `Psk`, key text parse and format, `Fingerprint` |
| `names` | Landed-name mapping and the `name (n).ext` collision candidates |
| `id` | `MessageId`: UUIDv7 minting from caller-supplied time and randomness, version and window checks |
| `listener` | `ListenerMachine` (sealed phase) and `ListenerSession` (preamble, handshake, encryption) |
| `sender` | `SenderMachine` and `SenderSession`, the same split |
| `deadline`, `limits`, `reason` | Fixed values: deadlines, limits, the closed reason list with its retry rules |

## Driving a session

`ListenerSession` and `SenderSession` take the bytes the caller read and return
outputs: wire bytes to write and actions to carry out. The caller reads the
2-byte header with `framing::header`, then calls `on_refusal` with the reason
byte or `on_message` with the message bytes. Outputs must be carried out in the
order returned.

The listener machine asks the caller for three decisions and waits for each:

| Output | Caller work | Answer |
|---|---|---|
| `ListenerOutput::Authenticated` | Reserve a session slot | `admit(slot_free)` |
| `Action::LookUp` | Read the id's landed record, resume record and other-session state; measure free space | `resolve_offer(&OfferRecords)` |
| `Action::Land` | Compare the incremental BLAKE3 hash with the `DIGEST` hash, sync, place, record the id | `landing_finished(Ok(name))` or a `LandingFailure` |

Caller requirements:

- `Action::Displace` precedes the `ACCEPT` it allows. The caller must call
  `displaced()` on the other session and stop its staging writes before it
  writes that `ACCEPT`; otherwise both sessions write the same staging file.
- `Action::Release` retains the staged data for resume; `Action::Discard`
  deletes the staged data and the resume record.
- A landing continues after its session ends. `landing_finished` then returns
  nothing, and the caller records the outcome itself.
- Read `deadline()` after every input and re-arm the timer from it; call
  `deadline_expired()` on expiry. The listener handshake deadline runs from
  accept and the sender `WELCOME` deadline from connect; neither is re-armed.
- After `SenderAction::Accepted`, the sender calls `data` for each chunk that
  `next_chunk()` names, then `digest` with the BLAKE3 hash of the whole file,
  resumed prefix included. A chunk of the wrong length is a `UsageError`.

## Behavior PROTOCOL.md does not fix

| Situation | Behavior |
|---|---|
| A frame type not valid in the state that is also malformed | `UNEXPECTED_FRAME`; the type is checked before the layout |
| `ABORT` naming an id other than the message in flight | `UNEXPECTED_FRAME` |
| `ACK` landed flag other than 0 or 1 | `MALFORMED_FRAME`, as for the `ABORT` disposition |
| Deadline expiry or shutdown in `PREAMBLE` | Close with no reply; no framing exists before the listener preamble |
| `DIGEST` deadline | 60 s plus whole seconds of confirmed chunks / 128, rounded down |
| A resume record whose confirmed count exceeds the chunk count | Discarded; the transfer restarts from chunk 0 |
| Peer text in `NAK`, `ERROR` and `ACK` names | Kept as bytes; invalid UTF-8 is not `MALFORMED_FRAME` |

## Test-only ephemeral keys

`Handshake::with_fixed_keys` is `#[cfg(test)]`, so no build of the crate
outside its own unit tests contains a call to `snow`'s
`Builder::fixed_ephemeral_key_for_testing_only`. The workspace `clippy.toml`
disallows that method; its one call carries
`#[allow(clippy::disallowed_methods)]`, and the gate fails any other call in
any crate.

## Dependencies

`snow` is built without default features, with the ChaChaPoly, BLAKE2s and
25519 resolvers only. Its `std` feature is left off because it enables `ring`
and `sha2`, which the cipher suite does not use.

## Golden vectors

`vectors/v1.json` at the repository root is produced by the `#[cfg(test)]`
module `src/vectors/` from fixed keys and inputs. Two tests check it:

- `the_committed_vectors_match_the_generator` regenerates the file and compares
  it byte for byte.
- `the_committed_vectors_replay_from_their_inputs` reads only the file: it runs
  the listener handshake from the fixed keys, checks every transport frame's
  nonce, ciphertext and fields, and every name mapping.

Regenerate with:

```sh
cargo test -p qconvoy-proto -- --ignored regenerate_vectors
```

A vector that moves is a protocol change: edit `PROTOCOL.md` first. Transcript
steps name a `DATA` frame by source file and chunk index; the files are defined
in the `files` group, so the transcripts carry no chunk bytes.
