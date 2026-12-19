# QConvoy privacy policy

Effective 2026-12-13. Covers the `qconvoy` command line and the QConvoy Send
and QConvoy Receive programs on every platform.

QConvoy has no account, no telemetry and no crash upload. The developer runs
no server for QConvoy and receives no data from it.

## Network connections

| Connection | When | What is sent |
|---|---|---|
| Transfer | A sender connects to the receiver address the operator configured | The files the operator chose, their names and sizes, and the data that proves both sides hold the key, encrypted. Nothing goes to any other host |
| Update check | **Help > Check for Updates...** in QConvoy Send or QConvoy Receive, or at program start when **Check for updates at startup** is on (off by default). The command line makes no update check | One HTTPS request to the GitHub releases API (`api.github.com`) for the newest QConvoy release. GitHub sees the computer's IP address and the user agent `qconvoy/<version>`. Nothing is downloaded |
| Report an Issue, Open Release Page | The operator selects the item | The default browser opens the GitHub page; QConvoy sends nothing |

GitHub's handling of these requests is described in the
[GitHub Privacy Statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).

## Data stored on the computer

QConvoy writes only to folders on the computers it runs on:

- Settings folder (per user, beside a portable copy, or `--settings`):
  program settings, profiles, the command-line configuration, the outbox of
  files not yet confirmed, text waiting to send, and debug log files while
  **Debug Log File** is on.
- Receiver: the landing folder the operator chose, and its staging folder
  with partial files and the records of landed files.
- Key file: the key stays in the file the operator names. Profiles store the
  key file's path, never the key. Logs show the key's fingerprint, never the
  key.

Logs can hold file names, folder paths and peer addresses.

## Retention and deletion

- Debug log files are deleted at program start once older than 7 days.
- The receiver deletes the record of a landed file after 7 days, and a
  partial file 24 hours after its last data arrived.
- Landed files stay until the operator removes them.
- Uninstalling keeps the settings folder; `brew uninstall --zap` deletes it
  on macOS. Delete it, and the landing and staging folders, to remove every
  file QConvoy wrote.

## Contact

Send questions to the issue tracker at
<https://github.com/ajdailey/qconvoy/issues>. A change to this policy is
published in this file.
