# Command line

Usage, the receive service, `qconvoy send` output and the exit statuses of
`qconvoy`, QConvoy Send and QConvoy Receive. Each option is described in the
user guide's [Options](user-guide.md#options).

## Usage

```text
qconvoy send [options] <file-or-folder>...
qconvoy send [options] --watch <dir>
qconvoy send [options] --save
qconvoy receive [options] --landing <dir>
qconvoy keygen <key-file>
qconvoy fingerprint [--key-file <file>]
qconvoy service install [--port <n>] [--landing <dir>] [--allow <addr[/len]>]... [--key-file <file> | --generate-key | --new-key] [--start]
qconvoy service remove
qconvoy --help | --version
qconvoy-send [--settings <dir>]
qconvoy-receive [--settings <dir>]
```

Options follow the command, in any order with its files, as `--opt value` or
`--opt=value`. `--` ends the options, so a file name starting with `-` follows
it. A command-line error prints a message to standard error.

```text
qconvoy send --peer=receiver.example.test --key-file send.key -- -report.pdf photos/
```

## Receive service

`qconvoy service install` sets up the receiver as a system service that runs
from startup with no one signed in. Run it as `root` (`sudo`) or from an
administrator command prompt; otherwise it exits 1 and says so. With a
service installed, it [changes that service](#change-an-installed-service).
A new service needs one of the three key options, except after an
[interrupted installation](#an-interrupted-command) that left a key.

- It writes the configuration and the key into the service's folder, owned by
  the service account, and a copy of the key for the senders, `sender.key`.
  It prints the key's fingerprint. The key is never an argument.
- `--generate-key` keeps the service's existing `receive.key`, or makes a new
  key when there is none.
- `--new-key` makes a new key and replaces any existing `receive.key`.
- `--key-file` copies the key in that file instead.
- `--allow` limits the senders to the listed IPv4 and IPv6 addresses and
  prefixes; repeat it, or separate entries with commas. The list is written to
  the service's configuration as `allow`. An empty value, or an entry that is
  not an address or a prefix with its first address, such as `192.0.2.0/24`,
  exits 2 and installs nothing.
- Without `--allow`, installing again after `service remove` or an uninstall
  keeps the `allow` list of the service's existing `qconvoy.toml` and prints
  `kept the existing allow list in <file>`. When that file cannot be read, is
  malformed or holds an unknown setting, the command names it, exits 2 and
  installs nothing: correct the file, or give `--allow`.
- `--allow ::/0` accepts any address again.
- If the configuration file later holds an error, such as an `allow` entry
  that is not accepted or a setting with an unknown name, the service does not
  start until the file is corrected.
- When the installed key replaces a different service key, the command prints
  the old fingerprint and the file senders now need.
- `--settings`, `--config`, `--log` and `--debug` exit 2, here and with `service
  remove`: the service uses its [own folders](#folders-and-accounts).
- `--start` starts the service, enables it at boot and watches it for about
  5 seconds. If the service stops or restarts in that time, the command exits
  1 with the service's state and the last error line from its log.

### Change an installed service

With a service installed, `qconvoy service install` changes the options you
give and keeps every other setting in `qconvoy.toml`. For example, this
changes the port only:

```sh
sudo qconvoy service install --port 7700
```

- The command prints each changed value, old and new. When nothing differs, it
  says so, exits 0 and does not restart the service.
- A running service is stopped, changed and started again. A stopped one stays
  stopped unless you give `--start`.
- `--generate-key` keeps a usable key. `--new-key` and `--key-file` replace it
  and print the old fingerprint: copy the new `sender.key` to every sender.
- After a change of landing folder, the old folder and its files stay. A file
  that landed there before lands again when a sender sends it again.
- On Linux without a `.deb` or `.rpm`, the command also updates the service's
  copy of `qconvoy`, `/usr/local/bin/qconvoy`, and its unit file when they
  differ from the `qconvoy` you run, and prints the old and new version. The
  old one is "an unknown version" when a user other than `root` can change that
  copy or a folder above it. Keep your own unit settings in a drop-in, which
  stays.
- If a step fails, or the changed service does not run, the command puts the
  old program, settings, key and firewall rule back, starts the service again if it was
  running, names the step and exits 1.
- On Windows, if the firewall rule `QConvoyReceive` does not allow the port in
  `qconvoy.toml`, the command names both ports and prints the `netsh` command
  that changes the rule. This can happen after you edit the port in the file. The
  service writes the same line to its log each time it starts.
- A value or a `qconvoy.toml` that is not usable exits 2 and changes nothing.
- On Windows, only the `qconvoy.exe` that the service runs can change it. To move
  QConvoy and the service to another folder, run setup. On
  Linux with a `.deb` or `.rpm`, only the package's `qconvoy` can: upgrade the
  package to update it.

### An interrupted command

If `service install` is interrupted, for example by a power loss, run it again.
The service may not start until then. `service remove` cleans up in the same way.

| Interrupted | The next `service install` |
|---|---|
| A change | Puts the old settings back, deletes empty folders that the interrupted command created and the service does not use, then makes the change you give |
| A first installation | Removes the unfinished service, then installs it again. For options you do not give, it uses the key, port, landing folder and allow list that are already in the service's folder |

If the old settings cannot be put back, the message names the folder to delete.

### Folders and accounts

| | Windows | Linux |
|---|---|---|
| Runs as | Service `QConvoyReceive` (QConvoy Receive), account `NT SERVICE\QConvoyReceive` | systemd unit `qconvoy-receive.service`, user `qconvoy` |
| Configuration and key | `C:\ProgramData\QConvoy`, readable by the service and Administrators only; `sender.key` by Administrators only | `/etc/qconvoy`: `qconvoy.toml`, `receive.key` readable by `qconvoy` only, `sender.key` by `root` only |
| Default landing folder | `C:\ProgramData\QConvoy\landing` | `/var/lib/qconvoy/landing` |
| Staging folder | `<landing>.staging` beside the landing folder | `<landing>.staging`; for a landing folder outside `/var/lib/qconvoy`, a hidden `.qconvoy-staging` folder inside it |
| Log | `C:\ProgramData\QConvoy\qconvoy.log` | `/var/log/qconvoy/qconvoy.log` |
| Also installs | An inbound Windows Firewall rule, `QConvoyReceive`, for the port and the service only | Without a `.deb` or `.rpm`: the unit, the `qconvoy` user and `/var/lib/qconvoy`. A `qconvoy` in a folder a user other than `root` can change is first copied to `/usr/local/bin/qconvoy` |
| Refuses | A `qconvoy.exe` outside Program Files: install QConvoy for all users. A landing folder whose path goes through a link or junction: give the path that the message names. As landing folder: a drive root, `C:\ProgramData\QConvoy`, a folder above it, and [some folders in it](#a-landing-folder-in-the-services-folder-on-windows) | A landing folder under `/home` or `/root`, or with spaces, quotes, `\`, `%` or `$` in its path |

On Linux, a landing folder outside `/var/lib/qconvoy` is opened to the
service by `/etc/systemd/system/qconvoy-receive.service.d/landing.conf`. A
program that reads that landing folder must skip `.qconvoy-staging`.

### A landing folder in the service's folder on Windows

You can give a folder in `C:\ProgramData\QConvoy` as landing folder, for example
`C:\ProgramData\QConvoy\invoices`. `service install` refuses:

- A name that the service uses there, and a folder in one: `qconvoy.toml`,
  `receive.key`, `sender.key`, `qconvoy.log`, `service-change` and `landing`, also
  with an ending such as `.new`. `landing` itself is the default landing folder.
- A name that ends in `.staging`.
- A folder that holds a `qconvoy.toml`, `receive.key` or `sender.key` from an
  administrator.

### Remove the service

`qconvoy service remove` stops and removes the service, with its firewall
rule on Windows, or the unit files and the binary copy that `service install`
wrote on Linux. The configuration, key and landing folder stay. Without a
service it says so and exits 0. On Windows it removes only a service that its
own `qconvoy.exe` runs.

### A refused service folder or file on Windows

`service install` exits 1 and changes nothing when it cannot trust
`C:\ProgramData\QConvoy`. The message gives the reason:

| Message | Action |
|---|---|
| `is a link or junction` | Delete the link and run the command again |
| `is not owned by Administrators or SYSTEM` | Move or delete the folder and run the command again |
| `can be changed by accounts other than Administrators and SYSTEM` | Move or delete the folder and run the command again |

Do not copy the old `receive.key` back: another account may know it.
`service remove` still removes the service and leaves the folder as it is.

`service install` exits 2 and changes nothing when an account other than
Administrators and SYSTEM owns or can change the `qconvoy.toml` in that folder.
This happens when an editor replaces the file instead of changing it. To use the
file:

1. Check every setting in it.
2. From an administrator command prompt, limit who can change it.
   `*S-1-5-32-544` stands for the Administrators group in every language:

   ```bat
   icacls C:\ProgramData\QConvoy\qconvoy.toml /setowner *S-1-5-32-544
   icacls C:\ProgramData\QConvoy\qconvoy.toml /inheritance:r /grant:r *S-1-5-32-544:F "NT SERVICE\QConvoyReceive:R"
   ```

3. Run `service install` again.

A new installation with `--allow` replaces the file instead. A `receive.key` that
such an account owns or can change counts as unusable: `--generate-key` makes a
new key.

`service install` exits 1 with `Access is denied` when the folder holds a
subfolder named like one of its temporary files, such as `qconvoy.toml.new`, that
Administrators cannot open. QConvoy makes no such subfolder. To delete it, run
these commands from an administrator command prompt with the path that the message
names, then run `service install` again:

```bat
sc stop QConvoyReceive
takeown /a /f C:\ProgramData\QConvoy\qconvoy.toml.new
icacls C:\ProgramData\QConvoy\qconvoy.toml.new /reset
rd /s /q C:\ProgramData\QConvoy\qconvoy.toml.new
```

A stop from the Windows service manager, or SIGTERM from systemd, finishes
saving the file in progress before the service exits.

## Send output

`qconvoy send` prints one line per file to standard output:

| Line | Meaning |
|---|---|
| `landed <path> as <name>` | Landed; ` (landed earlier)` follows when an earlier run landed it |
| `failed <path>: <reason>` | Refused, unreadable, or out of retry time |
| `unknown <path>: <reason>` | The connection ended before the receiver confirmed the file |
| `canceled <path>` | Stopped before the file was sent |

The reason names the operation that failed, such as `open: Permission
denied`, or the receiver and its refusal:

```text
failed big.iso: 192.0.2.10:7655: refused: the file is larger than the receiver accepts (TOO_LARGE)
```

A refusal gives its reason name in parentheses; match that name in a
script, not the words before it.

A named path that cannot be sent prints `failed <path>: <operation>:
<error>` before the send starts. The operation is `read metadata`, `read
folder`, `read file type`, `resolve link` or `open`; `not a file or folder`
and `name is not UTF-8` replace the operation and error.

`qconvoy receive` prints `receiving on <address>, landing in <folder>` at
start, then `received <name> (<size> bytes) from <address>:<port>` for each
file. A file finished at start, after an interruption, has no `from`.

## Exit status

`qconvoy`:

| Exit status | Meaning |
|---|---|
| `0` | Every file landed, the command completed, or the receiver stopped cleanly |
| `1` | A file was refused or ran out of retry time, or the command failed |
| `2` | The command line or the configuration is not usable |
| `3` | No usable key from `--key-file`, the configuration file, `QCONVOY_KEY` or the prompt |
| `4` | Stopped before every file had an outcome, or an outcome is unknown. The next `send` with the same outbox resolves it |
| `5` | The shutdown did not finish within 10 s, or a second stop request arrived |

After a Windows console close, logoff or shutdown, the status is `0` or
`0xC000013A`, the status Windows sets when it ends the process.

QConvoy Send and QConvoy Receive:

| Exit status | Meaning |
|---|---|
| `0` | A clean quit; on macOS also a Quit from the Dock, a logout or a shutdown |
| `1` | The program did not close within 10 s, or stopped after an internal error. On Linux, GTK is older than 4.12 or failed to start |
| `2` | The command line or the settings folder is not usable |

Before exiting with `2`, the programs write the reason, and for a rejected
option the usage line, to standard error. On Windows they also show the text
in an error box titled with the program's name.
