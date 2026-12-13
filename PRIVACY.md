# QConvoy privacy policy

Effective 2026-12-13. Covers the `qconvoy` command line and the QConvoy Send
and QConvoy Receive programs on every platform.

QConvoy has no account, no telemetry and no crash upload. The developer runs
no server for QConvoy and receives no data from it.

## Network connections

| Connection | When | What is sent |
|---|---|---|
| Transfer | A sender connects to the receiver address the operator configured | Files the operator chose, their names and sizes, message ids and the handshake, encrypted. Nothing goes to any other host |
| Update check | Help > Check for Updates, or at program start when "Check for updates at startup" is on (off by default). The command line makes no update call | One HTTPS GET to the GitHub releases API (`api.github.com`) for the latest QConvoy release. GitHub sees the computer's IP address and the user agent `qconvoy/<version>`. Nothing is downloaded |
| Report an Issue, Open Release Page | The operator chooses the menu item | The default browser opens the GitHub page; QConvoy sends nothing |

GitHub's handling of these requests falls under the
[GitHub Privacy Statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).

## Data stored on the computer

QConvoy writes only to folders on the computers it runs on:

- Settings directory (per user, beside a portable copy, or `--settings`):
  program settings, profiles, the command-line configuration, the outbox of
  message ids not yet confirmed, text waiting to send, and debug log files
  when Debug Log File is on.
- Receiver: the landing folder the operator chose, its staging folder, and
  the records that let a receiver confirm a file once and resume a transfer.
- Key file: the pre-shared key stays in the file the operator names. Profiles
  store the key file path, never the key. Logs show the key's fingerprint,
  never the key.

Logs can hold file names, folder paths and peer addresses.

## Retention and deletion

- Debug log files are removed at program start once older than 7 days.
- Receiver records are pruned once past their retention period.
- Landed files stay until the operator removes them.
- Uninstalling keeps the settings directory; `brew uninstall --zap` removes
  it on macOS. Delete it, and the landing and staging folders, to remove every
  file QConvoy wrote.

## Contact

Questions go to the issue tracker at
<https://github.com/ajdailey/qconvoy/issues>. A change to this policy is
published in this file.
