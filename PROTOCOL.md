# QConvoy protocol, version 1

This document specifies the QConvoy wire protocol. The key words MUST, MUST
NOT, SHOULD and MAY are used as described in RFC 2119.

Status: implemented by QConvoy since `v0.1.0-rc2`. Release candidate
`v0.1.0-rc1` implements a draft of version 1 with a different `ACK` layout and
no admission block, and does not interoperate with later releases.

## Roles and transport

The **sender** opens a TCP connection to the **receiver** and offers files. The
receiver lands each accepted file into its landing directory. One TCP
connection carries exactly one session; a session ends when its connection
closes. A session carries any number of messages, one at a time.

Both peers SHOULD enable `TCP_NODELAY` and `SO_KEEPALIVE`, with a keepalive
idle time of 30 s, a probe interval of 10 s and 3 probes where the platform
allows setting them. The protocol has no heartbeat frame: keepalive detects a
dead peer during the waits that have no data, and every wait is bounded by a
deadline ([Deadlines](#deadlines)).

All integers are unsigned and big-endian. Strings are UTF-8 with no terminator,
preceded by their length in bytes.

## Pre-shared key

The pre-shared key (PSK) is 32 bytes from a cryptographically secure random
number generator. There is no derivation from a passphrase. The PSK never
appears on the wire.

### Key text

A key file and a pasted key carry the PSK as key text: the ASCII prefix
`qconvoy-key-v1:` followed by 64 hexadecimal digits. A writer emits lowercase
digits followed by exactly one LF. A reader MUST trim surrounding ASCII
whitespace, MUST accept either case for the digits, and MUST reject anything
else without echoing the input.

### Fingerprint

The fingerprint identifies a PSK without revealing it, so operators can compare
both ends. It is the first 8 bytes of BLAKE3 in key-derivation mode with the
context string `qconvoy v1 key fingerprint` and the 32 PSK bytes as key
material, written as 16 uppercase hexadecimal digits in four groups of four
joined by `-`: `1A2B-3C4D-5E6F-7081`.

## Connection setup

### Preamble

The sender's first flight is 40 bytes in one write: the 8-byte sender preamble
followed by the 32-byte admission block ([Admission
block](#admission-block)). The receiver reads all 40 before it replies with the
8-byte receiver preamble. All three are cleartext.

| Offset | Size | Sender preamble | Receiver preamble |
|---|---|---|---|
| 0 | 4 | magic `51 43 56 59` (`QCVY`) | magic `51 43 56 59` |
| 4 | 1 | lowest version supported | selected version, 0 for refused |
| 5 | 1 | highest version supported | reason: 0, `VERSION_UNSUPPORTED`, `AUTH_FAILED` or `CLOCK_SKEW` |
| 6 | 1 | reserved, 0 | receiver's lowest version |
| 7 | 1 | reserved, 0 | receiver's highest version |

- The receiver selects the highest version both ranges contain.
- Without an overlap it sends a receiver preamble with selected version 0 and
  reason `VERSION_UNSUPPORTED`, then closes; the sender reports both ranges.
- A receiver that reads a wrong magic, or a lowest version above the highest,
  closes the connection without a reply.
- The receiver ignores the reserved bytes, which the tag still covers.

This document defines version 1 only.

### Admission block

The admission block proves that the sender holds the PSK before the receiver
spends a handshake slot or a key exchange on the connection. It
filters connections; the handshake still authenticates the session.

| Offset | Size | Field |
|---|---|---|
| 8 | 8 | time: milliseconds since the Unix epoch on the sender's clock |
| 16 | 8 | nonce from a cryptographically secure random number generator, fresh per connection |
| 24 | 16 | tag |

The tag is the first 16 bytes of BLAKE3 in keyed-hash mode under the
admission key, over the 8-byte sender preamble, the time and the nonce, 24
bytes as sent. The admission key is BLAKE3 in key-derivation mode with the
context string `qconvoy v1 admission` and the 32 PSK bytes as key material.
The context separates it from the fingerprint; the handshake takes the PSK
itself.

The receiver checks the first flight in this order and acts on the first
check that fails:

| Check | Fails when | Receiver action |
|---|---|---|
| Preamble | wrong magic, or a lowest version above the highest | close with no reply |
| Version | no version overlap | receiver preamble `VERSION_UNSUPPORTED`, close |
| Tag | the tag differs from the tag the receiver computes over the same 24 bytes; compared in constant time | receiver preamble `AUTH_FAILED`, close |
| Time | the time differs from the receiver's clock by more than 600000 ms (10 minutes), either way | receiver preamble `CLOCK_SKEW`, close |
| Replay | the receiver admitted a block with the same tag and still keeps it | receiver preamble `AUTH_FAILED`, close |

A first flight that passes every check is admitted, and the receiver sends the
receiver preamble that selects the version. The receiver MUST NOT start a
handshake, or count the connection against the session, connection or
handshake limits, before it admits the connection.

The receiver keeps the tag of each admitted block until its clock passes the
block's time plus 10 minutes. It MAY bound the number of tags kept; at the
bound it closes a newly admitted connection with no reply rather than discard
a tag still in its window.

The two clocks MUST agree within 10 minutes. A sender that reads `CLOCK_SKEW`
or `AUTH_FAILED` reports it and does not retry.

Until a connection's 40 bytes arrive the receiver holds it without a thread or
a slot. It closes the connection with no reply at the first-flight deadline
([Deadlines](#deadlines)), and MAY bound the number held, closing the oldest
with no reply when a new connection arrives at the bound.

### Handshake

The handshake is Noise Protocol Framework revision 34 with the protocol name
`Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s`. The sender is the initiator and the
receiver the responder. X25519, ChaCha20-Poly1305 and BLAKE2s run in constant
time in portable software on every target, with no dependence on AES hardware.

```text
-> e
<- e, ee, s, es
-> s, se, psk
```

| Input | Value |
|---|---|
| Prologue | the sender preamble followed by the receiver preamble, 16 bytes; the admission block is not part of it |
| PSK | the 32-byte PSK at position 3 |
| Static key pair | a fresh X25519 key pair per connection on each side |
| Handshake payloads | empty in all three messages |

The prologue binds the version negotiation: a change to either preamble in
transit fails the handshake. Static keys carry no identity in this
version and are not checked against a stored key; the PSK provides
authentication. A static key MUST NOT be derived from the PSK.

The payloads stay empty because the message 1 and message 2 payloads are
encrypted under keys that do not yet depend on the PSK. A peer MUST treat a
non-empty handshake payload as `MALFORMED_FRAME`. With empty payloads the
messages are 48, 96 and 64 bytes; the golden vectors pin them.

The receiver detects a wrong PSK at the admission block ([Admission
block](#admission-block)), and again when it decrypts message 3; there it sends
the cleartext refusal `AUTH_FAILED` and closes. The sender detects a wrong PSK
from either refusal, or when it cannot decrypt `WELCOME`.

### Session start

After message 3 the receiver sends `WELCOME`, or `ERROR` with
`TOO_MANY_SESSIONS` and closes. The sender MUST NOT send any frame after
message 3 until it has decrypted `WELCOME`. A connection test is the handshake,
`WELCOME` and `CLOSE`.

## Framing

After the preamble exchange the byte stream is a sequence of frames. A frame is
a 2-byte length `L` followed by `L` bytes.

| `L` | Contents |
|---|---|
| 0 | Cleartext refusal: one reason byte follows, then the sender of it closes. Valid only from the receiver during the handshake |
| 1 to 65535 | One Noise message: a handshake message, or a transport message of at most 65519 plaintext bytes plus the 16-byte tag |

A transport message decrypts to a plaintext whose first byte is the frame type.
Transport messages use the Noise implicit nonce, so frames MUST be decrypted in
the order received. A frame that fails decryption ends the session with no
reply, since its source is unknown. Rekeying is not used.

A cleartext refusal is unauthenticated. The sender reports it as the
receiver's stated reason and MUST NOT act on it beyond closing.

## Frame types

| Type | Name | Direction | Valid in receiver state |
|---|---|---|---|
| `0x10` | `WELCOME` | receiver -> sender | sent on entering `IDLE` |
| `0x11` | `OFFER` | sender -> receiver | `IDLE` |
| `0x12` | `ACCEPT` | receiver -> sender | reply to `OFFER` |
| `0x13` | `DATA` | sender -> receiver | `RECEIVING` |
| `0x14` | `ABORT` | sender -> receiver | `RECEIVING`, `AWAITING_DIGEST` |
| `0x15` | `ACK` | receiver -> sender | reply to `OFFER`, or end of `LANDING` |
| `0x16` | `NAK` | receiver -> sender | reply to `OFFER`, or end of `LANDING` |
| `0x17` | `CLOSE` | either | `IDLE` |
| `0x18` | `ERROR` | either | any sealed state |
| `0x19` | `DIGEST` | sender -> receiver | `AWAITING_DIGEST` |

- A frame whose type is unknown or not valid in the current state ends the
  session with `ERROR` `UNEXPECTED_FRAME`.
- A frame whose length does not match its layout, or whose fields violate a
  limit stated as `MALFORMED_FRAME` below, ends the session with `ERROR`
  `MALFORMED_FRAME`.
- A peer checks the type against the current state before it decodes the
  layout, so a frame that is both is `UNEXPECTED_FRAME`.

### `WELCOME`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x10` |
| 1 | 8 | maximum file size in bytes, 0 for no limit |
| 9 | 4 | resume retention in seconds |

The sender uses the resume retention to bound how long a retry can resume
rather than restart ([Resume](#resume)). The landed-record retention is fixed
at 7 days and is not advertised ([Duplicate rule](#duplicate-rule)).

### `OFFER`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x11` |
| 1 | 16 | message id |
| 17 | 8 | file size in bytes |
| 25 | 2 | name length `n`, 1 to 255 |
| 27 | `n` | name |
| 27+`n` | 1 | extra field count, 0 to 32 |
| | | extra fields, each: key length (1), key, value length (2), value |

The message id is a UUIDv7 (RFC 9562) minted by the sender. A field that
breaks the layout, a name length outside 1 to 255 or an extra field count above
32 is `MALFORMED_FRAME`. The receiver checks the remaining metadata rules and
answers a violation with `NAK`.

| Rule | `NAK` reason |
|---|---|
| Id has version 7 and variant `10` | `METADATA_INVALID` |
| Id timestamp no more than 7 days old and no more than 24 hours ahead ([Duplicate rule](#duplicate-rule)) | `ID_OUT_OF_WINDOW` |
| Name is valid UTF-8 and a valid name ([Names](#names)) | `NAME_INVALID` |
| Size within the maximum file size | `TOO_LARGE` |
| Extra field key: 1 to 64 bytes of `a-z`, `0-9`, `.`, `_`, `-`, starting with a letter or digit, unique in the offer | `METADATA_INVALID` |
| Extra field value: valid UTF-8, at most 1024 bytes | `METADATA_INVALID` |

Keys starting `qconvoy.` are reserved; version 1 defines none and a sender MUST
NOT send one. A receiver MUST accept a reserved key that passes the key rule.
It MUST NOT act on any extra field, and MAY show the fields in its received log
after escaping them.

`OFFER` carries no content hash. The whole-file hash follows the last chunk in
`DIGEST`, so the sender reads each file once per attempt.

### `ACCEPT`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x12` |
| 1 | 16 | message id, as offered |
| 17 | 8 | first chunk to send |

The first chunk is 0 for a new transfer and the confirmed chunk count for a
resumed one. It equals the chunk count when every chunk is already staged; the
sender then sends only `DIGEST`. A file of size 0 has no chunks and its
transfer is `DIGEST` alone.

### `DATA`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x13` |
| 1 | `c` | chunk bytes |

A file of size `S` has `ceil(S / 32768)` chunks. Chunk `i` holds bytes
`32768 * i` up to the end of the file or 32768 bytes, whichever comes first.
The sender sends chunks in order from the first chunk named by `ACCEPT`, one
chunk per `DATA` frame; the chunk index is implicit. A `DATA` frame whose
length differs from the expected chunk length is `MALFORMED_FRAME`. Each chunk
is authenticated by its frame's AEAD tag; the whole file by the hash in
`DIGEST`.

### `DIGEST`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x19` |
| 1 | 32 | BLAKE3 hash of the whole file |

The sender sends `DIGEST` after the last chunk, or directly after `ACCEPT` when
no chunk remains. The hash covers every byte of the file, including a resumed
prefix the sender did not send in this session ([Resume](#resume)). A length
other than 33 bytes is `MALFORMED_FRAME`.

### `ABORT`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x14` |
| 1 | 16 | message id |
| 17 | 1 | disposition: 0 discard staged data, 1 retain it for resume |

The sender MAY send `ABORT` after `ACCEPT` and before `DIGEST`. After `DIGEST`
it MUST NOT send `ABORT`; to stop it closes the connection and reports the
outcome as unknown. The receiver does not reply to `ABORT` and returns to
`IDLE`. Another disposition value is `MALFORMED_FRAME`; an id other than the
message in flight is `UNEXPECTED_FRAME`.

### `ACK`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x15` |
| 1 | 16 | message id |
| 17 | 1 | 0 landed by this session, 1 landed earlier |
| 18 | 32 | BLAKE3 hash of the landed file |
| 50 | 2 | landed name length `n` |
| 52 | `n` | landed name |

The landed name is the file name in the landing directory, which can differ
from the offered name ([Names](#names)). The hash is the one the receiver
verified at landing step 1, recorded with the id. Another landed value is
`MALFORMED_FRAME`.

Before a sender reports the file landed, or removes its source, it MUST
compare the `ACK` hash with its own BLAKE3 hash of the file: the hash it sent
in `DIGEST`, or for "landed earlier" a hash of the file as it reads it now. On
a difference it reports a conflict, keeps the source and does not offer the id
again.

### `NAK`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x16` |
| 1 | 16 | message id |
| 17 | 1 | reason |
| 18 | 2 | text length `t` |
| 20 | `t` | text |

### `ERROR`

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `0x18` |
| 1 | 1 | reason |
| 2 | 2 | text length `t` |
| 4 | `t` | text |

Text is at most 512 bytes of UTF-8 for an operator and MUST NOT contain key
material. A peer MUST escape non-printable characters in the `NAK` and `ERROR`
text and the `ACK` landed name before writing them to a log or a screen.
Invalid UTF-8 in those fields is not `MALFORMED_FRAME`: the reader keeps the
bytes and escapes the invalid sequences.

### `CLOSE`

One byte, type `0x17`. Either peer MAY send it in `IDLE` and then closes the
connection.

## Session state machine

Receiver states:

| State | Input | Action | Next state |
|---|---|---|---|
| `PREAMBLE` | first flight admitted | send receiver preamble | `HANDSHAKE` |
| `PREAMBLE` | first flight without a version overlap | receiver preamble `VERSION_UNSUPPORTED` | closed |
| `PREAMBLE` | first flight with a wrong or replayed tag | receiver preamble `AUTH_FAILED` | closed |
| `PREAMBLE` | first flight with a time outside the window | receiver preamble `CLOCK_SKEW` | closed |
| `PREAMBLE` | wrong magic or inverted range | none | closed |
| `PREAMBLE` | first-flight deadline expiry, a held-connection or replay bound, or receiver shutting down | none | closed |
| `PREAMBLE` | first flight admitted at a connection or handshake limit | none | closed |
| `HANDSHAKE` | valid message 1 | send message 2 | `HANDSHAKE` |
| `HANDSHAKE` | valid message 3, session slot free | send `WELCOME` | `IDLE` |
| `HANDSHAKE` | valid message 3, no slot free | `ERROR` `TOO_MANY_SESSIONS` | closed |
| `HANDSHAKE` | message 3 fails to decrypt | cleartext `AUTH_FAILED` | closed |
| `HANDSHAKE` | malformed message or non-empty payload | cleartext `MALFORMED_FRAME` | closed |
| `HANDSHAKE` | receiver shutting down | cleartext `SHUTTING_DOWN` | closed |
| `IDLE` | `OFFER`, id landed with the same size | `ACK`, landed earlier | `IDLE` |
| `IDLE` | `OFFER` refused | `NAK` | `IDLE` |
| `IDLE` | `OFFER` accepted, chunks remain | `ACCEPT` | `RECEIVING` |
| `IDLE` | `OFFER` accepted, every chunk staged | `ACCEPT` | `AWAITING_DIGEST` |
| `IDLE` | `CLOSE` | none | closed |
| `RECEIVING` | `DATA`, not the last chunk | stage the chunk | `RECEIVING` |
| `RECEIVING` | `DATA`, the last chunk | stage the chunk | `AWAITING_DIGEST` |
| `RECEIVING` | `DIGEST` | `ERROR` `UNEXPECTED_FRAME`, retain staged data | closed |
| `RECEIVING`, `AWAITING_DIGEST` | `ABORT` | discard or retain staged data | `IDLE` |
| `RECEIVING`, `AWAITING_DIGEST` | same id offered on another session | `ERROR` `DISPLACED`, retain staged data | closed |
| `RECEIVING`, `AWAITING_DIGEST` | writing or syncing the staging file fails | `ERROR` `STAGING_FAILED`, retain the confirmed prefix if intact | closed |
| `AWAITING_DIGEST` | `DIGEST` | verify the hash | `LANDING` |
| `AWAITING_DIGEST` | `DATA` | `ERROR` `UNEXPECTED_FRAME`, retain staged data | closed |
| `LANDING` | landing succeeds | `ACK`, landed by this session | `IDLE` |
| `LANDING` | hash differs, staging sync fails or placement fails | `NAK` | `IDLE` |
| sealed state | `ERROR` received | none | closed |
| sealed state | frame fails to decrypt | none | closed |
| sealed state | receiver shutting down | `ERROR` `SHUTTING_DOWN` | closed |

Deadline expiries are in [Deadlines](#deadlines).

- A frame received in `LANDING` is `UNEXPECTED_FRAME`.
- A landing in progress completes and records the id even when its session
  ends.
- When a session leaves `RECEIVING` or `AWAITING_DIGEST` for any reason except
  `ABORT` with disposition 0, the receiver retains the staged data for resume.
- After a staging failure it retains the confirmed prefix only, and only when
  the staging file and resume record still read back; otherwise it discards
  both.

Sender actions on each reply:

| Reply | Sender action |
|---|---|
| `ACCEPT` | send chunks from the first chunk named, then `DIGEST`, then wait for the outcome |
| `ACK` | compare the `ACK` hash ([`ACK`](#ack)); report landed under the landed name, or a conflict; the message is finished |
| `NAK`, retryable reason | retry the same id later, on this session or a new one |
| `NAK`, other reason | report failed; the message is finished |
| retryable `ERROR`, `STAGING_FAILED` included, or connection loss, before `DIGEST` | reconnect and offer the same id; the transfer resumes from the receiver's confirmed count |
| retryable `ERROR` or connection loss, after `DIGEST` | report outcome unknown until a re-offer of the same id is answered |
| other `ERROR` | report failed; after `DIGEST`, report outcome unknown |

Message ids and retries:

- A sender MUST reuse a message id for every attempt to deliver the same file,
  including after a reconnect and after a restart of the sender, until it
  receives `ACK` or a non-retryable `NAK`.
- It MUST NOT reuse an id for a different file.
- A file whose content changes between attempts MAY keep its id: the `DIGEST`
  hash and the `ACK` hash detect the change ([Resume](#resume),
  [`ACK`](#ack)).
- A retrying sender SHOULD wait 1 s before the first reconnect and double the
  wait on each failure up to 60 s.

## Refusal reasons

The list is closed. A peer that receives a reason it does not recognize treats
it as non-retryable; in `ERROR` it ends the session.

| Code | Name | Carried in | Ends session | Sender retries | Staged data |
|---|---|---|---|---|---|
| `0x01` | `VERSION_UNSUPPORTED` | receiver preamble | yes | no | - |
| `0x02` | `AUTH_FAILED` | receiver preamble, cleartext refusal | yes | no | - |
| `0x03` | `CLOCK_SKEW` | receiver preamble | yes | no | - |
| `0x10` | `MALFORMED_FRAME` | cleartext refusal, `ERROR` | yes | no | retained |
| `0x11` | `UNEXPECTED_FRAME` | `ERROR` | yes | no | retained |
| `0x12` | `TIMEOUT` | cleartext refusal, `ERROR` | yes | yes | retained |
| `0x13` | `TOO_MANY_SESSIONS` | `ERROR` | yes | yes | - |
| `0x14` | `SHUTTING_DOWN` | cleartext refusal, `ERROR` | yes | yes | retained |
| `0x15` | `DISPLACED` | `ERROR` | yes | no | retained |
| `0x20` | `NAME_INVALID` | `NAK` | no | no | - |
| `0x21` | `METADATA_INVALID` | `NAK` | no | no | - |
| `0x22` | `TOO_LARGE` | `NAK` | no | no | - |
| `0x23` | `INSUFFICIENT_SPACE` | `NAK` | no | yes | retained |
| `0x24` | `ID_CONFLICT` | `NAK` | no | no | - |
| `0x25` | `ID_OUT_OF_WINDOW` | `NAK` | no | no | - |
| `0x26` | `IN_PROGRESS` | `NAK` | no | yes | - |
| `0x27` | `HASH_MISMATCH` | `NAK` | no | after a resume, from chunk 0 | discarded |
| `0x28` | `STAGING_FAILED` | `ERROR`, `NAK` | `ERROR`: yes; `NAK`: no | yes | confirmed prefix retained if intact |
| `0x29` | `LANDING_FAILED` | `NAK` | no | yes | retained |
| `0x2a` | `LANDED_RECORDS_FULL` | `NAK` | no | yes | retained |

- `DISPLACED` is not retried because a newer session for the same id exists.
- `MALFORMED_FRAME` and `UNEXPECTED_FRAME` mean the peers disagree about the
  protocol; a sender reports them rather than retrying in a loop.
- A sender retries `HASH_MISMATCH` only when the failed transfer resumed a
  staged prefix, since the file can have changed between attempts. On a
  transfer from chunk 0 the sender's hash covers exactly the bytes it sent, so
  a mismatch is a receiver fault and the sender reports failed.

| Reason | Raised when |
|---|---|
| `AUTH_FAILED` | the admission tag does not verify or repeats a kept tag, or message 3 fails to decrypt |
| `CLOCK_SKEW` | the admission tag verifies and its time is more than 10 minutes from the receiver's clock |
| `INSUFFICIENT_SPACE` | the staging or landing file system cannot hold the remaining bytes of this transfer and of the transfers already accepted together with the receiver's records of them, checked at `OFFER` |
| `ID_CONFLICT` | the id is landed with a different size |
| `IN_PROGRESS` | the id is in `LANDING` on another session, or its landing is placed and not yet recorded ([Landing and acknowledgement](#landing-and-acknowledgement)) |
| `HASH_MISMATCH` | the staged bytes do not hash to the hash in `DIGEST` |
| `STAGING_FAILED` | in `ERROR`: writing or syncing the staging file failed in `RECEIVING` or `AWAITING_DIGEST`; in `NAK`: a staging failure detected after `DIGEST`, including the sync in landing step 2 |
| `LANDING_FAILED` | placing the file in the landing directory failed, or the staging file changed after its hash verified |
| `LANDED_RECORDS_FULL` | the id is not landed and the receiver holds as many landed records as it keeps ([Duplicate rule](#duplicate-rule)) |

## Landing and acknowledgement

The receiver sends `ACK` only after the file is durable under its final name
and the id is durably recorded as landed. After `DIGEST` the receiver:

1. verifies that the staged bytes hash to the hash in `DIGEST`, or answers
   `NAK` `HASH_MISMATCH` and discards the staged data and the resume record;
2. syncs the staging file to stable storage, or answers `NAK`
   `STAGING_FAILED`;
3. places the file under its landed name with a create-only operation that
   fails rather than replace an existing file;
4. makes the new directory entry durable (on POSIX, `fsync` of the landing
   directory);
5. records the id as landed, durably, with the file size, landed name and
   hash;
6. sends `ACK`.

A receiver MUST be able to tell after a crash at any point in steps 3 to 5
whether placement completed, and MUST NOT land the id twice. It records the
id, the staging file and the chosen landed name durably before step 3. When
the placement removes the staging name in the same step as it creates the
landed name, a missing staging file means placement completed, whether or not
the landed file is still in the landing directory: a consumer can have taken
it.

Until the id is recorded as landed, the receiver answers an offer of an id
whose placement began with `NAK` `IN_PROGRESS`, also after a failed step 4 or
5 answered `NAK` `LANDING_FAILED`. It completes steps 4 and 5 later, while
running or at its next start, and never places the file a second time.

- The work after `DIGEST` MUST NOT be proportional to the file size, so the
  outcome arrives within the sender's reply deadline.
- The receiver MUST start a sync of the staging file at least every 2048
  chunks (64 MiB), and a sync waits for the one before it; the confirmed count
  covers only chunks a completed sync made durable.
- The receiver MUST hash chunks as they arrive and hash a resumed prefix after
  `ACCEPT`, so no hashing remains after `DIGEST`.

## Names

The offered name is a single path component. The receiver answers `NAK`
`NAME_INVALID` for a name that is empty, is `.` or `..`, or contains `/`, `\`
or U+0000. Otherwise it maps the name to a landed name that is valid on every
supported platform, applying the same mapping on every platform:

| Input | Mapping |
|---|---|
| U+0001 to U+001F, U+007F, `<` `>` `:` `"` `\|` `?` `*` | replaced by `_` |
| Unicode format characters (general category Cf) | replaced by `_` |
| trailing spaces and periods | removed |
| Windows device stem (`CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `COM0`-`COM9`, `LPT0`-`LPT9`, and `COM` or `LPT` followed by a superscript 1, 2 or 3 (U+00B9, U+00B2, U+00B3), any case, with or without an extension) | prefixed with `_` |
| name empty after mapping | `NAK` `NAME_INVALID` |

The character set follows the Windows file naming rules, which are the
strictest of the three platforms. When the landed name exists, the receiver
tries `<stem> (1)<ext>`, `<stem> (2)<ext>` and so on, where `<ext>` is the text
from the last `.` that is not the first character and `<stem>` is the text
before it, `_` prefix included. It never replaces an existing file.

A landed name is at most 255 bytes:

- When the `_` prefix or a ` (n)` suffix would make it longer, the receiver
  shortens `<stem>` at its end, on a UTF-8 character boundary, to the longest
  that fits; the prefix, the suffix and `<ext>` are kept, and the file lands.
- When `<ext>` and the suffix leave no room for the first character of
  `<stem>`, the whole name is the stem with no extension: the receiver
  shortens it at its end and appends the suffix. A name of 255 bytes ending in
  an extension of 254 bytes lands as its first 251 bytes followed by ` (1)`.

## Resume

An interrupted transfer continues on a new connection and session from the last
confirmed chunk. The sender offers the same id with the same size; the receiver
answers `ACCEPT` with its confirmed chunk count `k`. The `DIGEST` hash covers
the whole file as the sender reads it during this attempt, chunks 0 to `k`-1
included. The sender MAY hash on a second read of the file while it sends
chunks `k` onward, and sends `DIGEST` when both are done.

The receiver keeps a resume record per staged id: id, size, offered name,
staging file and confirmed chunk count. A chunk counts as confirmed only after
it and every earlier chunk are synced to stable storage and the count is
recorded durably. The confirmed count MUST NOT exceed that durable prefix.

| Situation at `OFFER` | Receiver answer |
|---|---|
| no record for the id | `ACCEPT` from chunk 0 |
| record with the same size | `ACCEPT` from the confirmed count |
| record with a different size | staged data and record discarded; `ACCEPT` from chunk 0 |
| record whose confirmed count exceeds the chunk count of the offered size | staged data and record discarded; `ACCEPT` from chunk 0 |
| id in `RECEIVING` or `AWAITING_DIGEST` on another session | that session ends with `DISPLACED`; this one gets `ACCEPT` from the confirmed count |
| id in `LANDING` on another session | `NAK` `IN_PROGRESS` |

Displacement lets a sender resume at once after a connection that is half-open
on the receiver side. The receiver MUST stop writing the displaced session's
data before it sends `ACCEPT` on the new one.

A resume binds the id and size only. A file whose size changed between
attempts restarts from chunk 0 at `OFFER`. A file whose content changed at the
same size fails at `DIGEST` with `NAK` `HASH_MISMATCH`; the receiver discards
the staged data and the record, and the sender offers the same id again and
sends from chunk 0.

- The receiver keeps a resume record for at least the resume retention it
  advertises, counted from the most recent chunk received, and SHOULD
  advertise 24 hours.
- It MAY discard a record earlier when the staging file system runs short of
  space; a later offer of that id then starts from chunk 0.
- The receiver MUST answer an offer within the sender's reply deadline, so
  work on the staged prefix happens after `ACCEPT`.

## Duplicate rule

Duplicate detection compares the message id only. The receiver keeps a landed
record per landed id: id, size, landed name, hash and landing time. An offer
of a landed id with the same size is answered `ACK` with "landed earlier", the
recorded hash and the recorded landed name; nothing is landed again. A
different size is `NAK` `ID_CONFLICT`, since an `ACK` would report as
delivered a file that never landed. The receiver does not compare content; the
sender compares the `ACK` hash with its own ([`ACK`](#ack)). A deliberate
resend of the same file carries a new id and lands under a unique name
([Names](#names)).

The landed-record retention is 7 days:

- A record is kept until both its landing time and its id timestamp are more
  than 7 days old.
- The receiver answers `NAK` `ID_OUT_OF_WINDOW` to an offer whose id timestamp
  is more than 7 days old or more than 24 hours ahead of its own clock.
- The window does not exceed the retention, so an offer either finds the id's
  landed record or is refused, and no id lands twice while the receiver keeps
  its landed records and its clock is not set back past a pruned record.
- A receiver that loses its records lands a re-offered id again.
- A transfer still unfinished when its id leaves the window is refused at its
  next offer, and its staged data expires with the resume record.
- An id whose outcome is unknown and that is re-offered after it leaves the
  window is refused `ID_OUT_OF_WINDOW` whether or not it landed.

Duplicate detection covers placement in the landing directory. A consumer of
the landing directory that needs to process each file once keeps its own
record.

A receiver MAY cap the number of landed records it keeps. At the cap it answers
an offer of an id that is not landed with `NAK` `LANDED_RECORDS_FULL`, and it
MUST NOT drop a record before its retention ends to make room. Pruning of
expired records frees space under the cap, so the sender retries.

## Limits

| Limit | Value | Past the limit |
|---|---|---|
| Noise message | 65535 bytes | `MALFORMED_FRAME` |
| Transport plaintext | 65519 bytes | `MALFORMED_FRAME` |
| Chunk | 32768 bytes | `MALFORMED_FRAME` |
| Name | 255 bytes | `MALFORMED_FRAME` |
| Extra fields | 32 fields; key 64 bytes; value 1024 bytes | count: `MALFORMED_FRAME`; key or value: `METADATA_INVALID` |
| Text in `NAK` or `ERROR` | 512 bytes | `MALFORMED_FRAME` |
| File size | receiver setting, advertised in `WELCOME` | `TOO_LARGE` |
| Landed records | receiver setting, optional | `NAK` `LANDED_RECORDS_FULL` for an id not landed |
| Sessions | receiver setting, SHOULD default to 16 | `ERROR` `TOO_MANY_SESSIONS` after the handshake |
| Connections | sessions plus 8 | closed at admission with no reply |
| Connections awaiting the first flight | receiver setting, optional | the oldest closed with no reply |
| Admission tags kept | receiver setting, optional | closed at admission with no reply |

The connection limit counts every admitted connection, including those still
in the handshake. A receiver MAY also cap the admitted connections still in the
handshake, in total and per source address, and closes a connection past such
a cap at admission with no reply.

Receiver behavior outside the protocol: the QConvoy receiver closes a
connection from an address outside its operator-configured allow list at
accept, before the first flight, with no reply.

## Deadlines

| Deadline | Kept by | Value | On expiry |
|---|---|---|---|
| Accept to the whole first flight | receiver | 2 s | close with no reply |
| Accept to message 3 | receiver | 10 s | cleartext `TIMEOUT`, close |
| Connect to `WELCOME` | sender | 15 s | close, retry |
| Idle in `IDLE` | receiver | 300 s | `ERROR` `TIMEOUT`, close |
| `ACCEPT` to the first `DATA` | receiver | 60 s | `ERROR` `TIMEOUT`, close, staged data retained |
| Gap between `DATA` frames | receiver | 60 s | `ERROR` `TIMEOUT`, close, staged data retained |
| Last `DATA`, or `ACCEPT` when no chunk remains, to `DIGEST` | receiver | 60 s plus `floor(k / 128)` s for `k` confirmed chunks | `ERROR` `TIMEOUT`, close, staged data retained |
| `OFFER` to reply | sender | 60 s | close, retry |
| `DIGEST` to `ACK` or `NAK` | sender | 120 s | close, outcome unknown, re-offer |
| A blocked write | both | 60 s | close |

- The deadlines are fixed in version 1, not settings.
- The `DIGEST` deadline grows with the confirmed prefix because the sender
  hashes that prefix, which it did not send in this session; the allowance is
  a read rate of 4 MiB/s.
- Before the receiver preamble no framing exists, so an expiry or a shutdown
  in `PREAMBLE` closes with no reply.
- A sender with nothing to send closes its session with `CLOSE` rather than
  holding it past the idle deadline.

## Close and abort

`CLOSE` ends a session with no message in flight. `ABORT` ends one message and
keeps the session. `ERROR` ends the session at any point. A connection that
closes without `CLOSE` or `ERROR` ends the session as `ERROR` `TIMEOUT` would,
with no reply.

A peer that sends `ERROR` or a cleartext refusal MUST NOT send another frame.
It SHOULD shut down its write side and read until end of stream or 1 s before
closing, so the frame is not lost to a TCP reset.

## Protection

| Data | Protection |
|---|---|
| Preambles | cleartext; bound by the prologue |
| Admission block | cleartext; the tag proves the PSK without revealing it |
| Message 1 | ephemeral key in clear; empty payload |
| Message 2 | receiver's static key encrypted, not authenticated by the PSK until message 3 |
| Message 3 | sender's static key encrypted; PSK proof |
| Cleartext refusal | cleartext, unauthenticated |
| Frame length prefixes | cleartext; tampering fails decryption |
| Transport frames | encrypted and authenticated with keys that depend on both ephemeral keys and the PSK |

An observer sees the preambles, the sender's clock time, frame lengths,
timing and so the approximate file sizes. File names, metadata and content are
encrypted and authenticated. The static keys reveal nothing, because each is
fresh per connection.

A peer without the PSK cannot pass admission, so it holds no handshake slot
and costs the receiver no key exchange. An on-path observer can replay a
captured first flight to another receiver with the same PSK within 10 minutes;
each replay takes one handshake slot there until its handshake deadline.

The handshake proves that the peer holds the PSK, not which host it is. Every
holder of the PSK can act as a sender or a receiver for every other holder:
offer any id, fill the landed-record cap, or accept a sender's files when it
can take the receiver's address.

The `psk` token mixes the PSK into the chaining key, and `Split` derives both
transport keys from it, so the transport keys depend on the PSK as well as on
the X25519 exchanges. Against an attacker able to break X25519, such as a
quantum computer, confidentiality and authentication hold while the PSK stays
secret. Version 1 has no post-quantum forward secrecy: recorded traffic, a
later PSK compromise and a broken X25519 together expose past sessions.

## Golden vectors

`vectors/v1.json` pins this specification byte for byte. It contains:

| Group | Contents |
|---|---|
| Keys | a fixed PSK, its key text, the key text as a writer emits it, and its fingerprint; key-text inputs that parse and that are rejected |
| Fixed handshake inputs | sender and receiver static and ephemeral private keys |
| Files | the generated source file the `DATA` frames and transcripts name, a copy with one byte changed and a copy one byte longer, each with its size and BLAKE3 hash |
| Preambles | sender and receiver preambles, accepted and `VERSION_UNSUPPORTED`; the prologue |
| Admission | the admission key, a first flight at the receiver clock with its tag, and cases in order against one receiver: admitted at both window edges, `CLOCK_SKEW` 1 ms outside each, `AUTH_FAILED` for a wrong PSK, a flipped tag bit and a replay |
| Handshake | messages 1 to 3 as framed bytes and the handshake hash |
| Transport frames | for each frame type: the plaintext fields, the nonce and the framed ciphertext in each direction; `DATA` for a full and a short last chunk of a generated file, and the `DIGEST` carrying its BLAKE3 hash |
| Negative cases | message 3 under a wrong PSK, a tampered tag, a truncated frame, a cleartext refusal, a wrong magic, an inverted version range, a non-empty handshake payload |
| Names | offered names with their landed names or `NAME_INVALID`; collision candidates, including names shortened to 255 bytes |
| Transcripts | frame sequences with the expected receiver replies: a whole transfer, a zero-byte file, a duplicate offer, an abort, a resume across two sessions, a resume of a changed file ending in `HASH_MISMATCH`, a size change restarting from chunk 0, a displacement, a staging failure mid-transfer resumed on a new session, and an offer refused `LANDED_RECORDS_FULL` at the landed-record cap |

The generator fixes ephemeral keys through `snow`'s
`Builder::fixed_ephemeral_key_for_testing_only`, which a shipped build MUST NOT
call. A change that moves a vector is a protocol change.
