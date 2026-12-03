# Command line

The `qconvoy` program takes the commands and options and returns the exit
statuses below; the [user guide](user-guide.md) covers QConvoy Send and
QConvoy Receive.

## Options

```text
qconvoy send [options] <file-or-folder>...
qconvoy send [options] --watch <dir>
qconvoy send [options] --save
qconvoy receive [options] --landing <dir>
qconvoy keygen <key-file>
qconvoy fingerprint [--key-file <file>]
qconvoy --help | --version
qconvoy-send [--settings <dir>]
qconvoy-receive [--settings <dir>]
```

The options and what each does are in the user guide's
[Command line](user-guide.md#command-line) table.

Options follow the command, in any order with its files: `--opt value` or
`--opt=value`. `--` ends the options. A command-line error prints a message
to stderr.

```text
qconvoy send --peer=receiver.example.test --key-file send.key -- -report.pdf photos/
```

## Exit status

| Exit status | Meaning |
|---|---|
| `0` | Every file landed, the command completed, or the receiver stopped cleanly |
| `1` | A file was refused or ran out of retry time, or the command failed |
| `2` | The command line or the configuration is not usable |
| `3` | No usable key |
| `4` | Stopped before every file had an outcome, or an outcome is unknown; the next `send` with the same outbox resolves it |
| `5` | The shutdown did not finish within 10 s, or a second stop request arrived |

After a Windows console close, logoff or shutdown the status is `0` or
`0xC000013A`, the status Windows sets when it ends the process.

QConvoy Send and QConvoy Receive exit `0` after a clean quit and `2` when the
command line or the settings directory is not usable. They exit `1` when a
thread outlived the 10 s close bound, a worker panicked, more than 10 panics
on the UI thread within 1 s ended the run, or on Linux GTK is older than 4.12
or failed to run. On macOS a Quit from the Dock, a logout or a shutdown exits
`0`.
