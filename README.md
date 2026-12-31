<p align="center">
  <img src="resources/png/devknx-128.png" width="104" height="104" alt="devknx app icon">
</p>

<h1 align="center">devknx</h1>

<p align="center">
  A KNX monitor and control application written in Rust.
  <br>
  One connection-independent daemon for the terminal, desktop, REST, and MCP.
</p>

<p align="center">
  <a href="https://github.com/metaneutrons/devknx/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/metaneutrons/devknx/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/metaneutrons/devknx/releases/latest"><img alt="GitHub release" src="https://img.shields.io/github/v/release/metaneutrons/devknx"></a>
  <a href="LICENSE"><img alt="GPL-3.0-only" src="https://img.shields.io/badge/license-GPL--3.0--only-blue.svg"></a>
  <a href="https://github.com/metaneutrons/devknx/issues"><img alt="GitHub issues" src="https://img.shields.io/github/issues/metaneutrons/devknx"></a>
</p>

> [!IMPORTANT]
> **Status.** The daemon can run without a KNX connection. GUI and TUI connect only when requested. Group writes can affect a live installation; qualify them on an isolated test network first. Live receive has been hardware-tested; typed read/write operations have loopback tests, not production hardware qualification.

## What devknx does

devknx combines the KNX protocol implementation in the
[`knx-rs` crate family](https://github.com/metaneutrons/knx-rs) with a
persistent local capture service. A single typed operation model serves
every interface, so a DPT validation rule cannot silently differ between a
desktop button and an API call.

| Capability | Current state |
| --- | --- |
| KNXnet/IP gateway discovery | CLI, TUI, and native GUI available |
| KNXnet/IP tunneling and routing capture | Daemon-owned sessions shared by CLI, TUI, GUI, REST, and MCP, with bounded reconnect and endpoint-specific SQLite persistence |
| Independent capture process | One per-user daemon with explicit endpoint sessions, current-user control IPC, and endpoint-scoped capture streams |
| Durable telegram history | Experimental SQLite history with ID cursor and retention cap; interactive views filter the loaded window and search or export all retained history |
| ETS group-address CSV and XML import | CLI import and preview-confirmed TUI/GUI import; all surfaces use active ETS labels and DPT declarations |
| DPT-validated read, write preview, and write | Experimental CLI/TUI/GUI operations through the single capture owner; loopback-qualified, not yet hardware-qualified |
| Terminal UI and native desktop UI | Connection settings, full-height capture table, DPT details, ETS import, read/write previews, and export; local macOS visual checks and automated UI tests, not full cross-platform visual qualification |
| Local REST and MCP interfaces | Experimental daemon-controlled REST listener and structured MCP stdio tools; both use the same DPT-validated operation path |

ETS group-address metadata is stored in separate revisions without changing
raw captured telegrams. A typed write requires an unambiguous DPT (from ETS or
explicitly supplied), and its preview is the exact frame sent by the capture
owner. A read reports transmission separately from a matching response or
timeout; transmission alone does not establish an actuator state change.

devknx targets KNXnet/IP. The older
[`KnxMonitor`](https://github.com/metaneutrons/KnxMonitor) also supports KNX-USB;
**USB is not supported by devknx yet**. Keep KnxMonitor if you need
KNX-USB; devknx is not yet a replacement for that connection type.

## Installation

Download the appropriate archive from [GitHub Releases](https://github.com/metaneutrons/devknx/releases/latest),
or use a package channel below. The standalone CLI and macOS app can be installed
side by side.

### Homebrew

For the CLI on macOS ARM64 or Linux x86_64/ARM64:

```sh
brew tap metaneutrons/tap
brew install devknx
```

For the signed and notarized macOS ARM64 app (macOS 12 or newer):

```sh
brew install --cask metaneutrons/tap/devknx-app
```

The formula puts `devknx` on `PATH`; the cask installs `devknx.app` in
`/Applications`. Sparkle updates only the app, never the standalone CLI.

### Linux: APT and AUR

For Debian 12 or newer and Ubuntu 24.04 or newer, follow the fingerprint-checked setup instructions on
[`deb.metaneutrons.cc`](https://deb.metaneutrons.cc/index.html) to add the shared,
signed archive, then install:

```sh
sudo apt-get update
sudo apt-get install devknx
```

For Arch Linux, use [`devknx-bin`](https://aur.archlinux.org/packages/devknx-bin)
for prebuilt binaries or [`devknx`](https://aur.archlinux.org/packages/devknx)
to build from source. Linux musl archives are headless; GNU/glibc packages
include the GUI.

APT, AUR and Homebrew install the GUI's runtime libraries automatically.
The GNU/glibc tar archives do not install system dependencies; prefer a package
manager for desktop use. Use a musl archive for a standalone headless CLI.

### Windows

Extract the x86_64 or ARM64 ZIP from [GitHub Releases](https://github.com/metaneutrons/devknx/releases/latest).
Open PowerShell in the extracted version-and-target folder containing
`devknx.exe`, then start the desktop or terminal UI:

```powershell
.\devknx.exe gui
.\devknx.exe tui --endpoint tunnel://YOUR_GATEWAY:3671
```

Add the executable's directory to `PATH` if you want to use `devknx` from any
terminal without the current-directory prefix.

Windows binaries are not Authenticode-signed. SmartScreen may warn on first
launch; verify the release's checksum, cosign bundle, and provenance before
running a downloaded binary.

## Try the development build

Install [Rust via rustup](https://rustup.rs/), then run:

```sh
git clone https://github.com/metaneutrons/devknx.git
cd devknx
cargo build --locked
cargo run --locked -- gui
# Alternatively, start the terminal UI with your gateway address:
cargo run --locked -- tui --endpoint tunnel://192.0.2.1:3671
```

The addresses in this README are examples; substitute your own network addresses.
For CLI examples below, use `./target/debug/devknx` or install the development
binary with `cargo install --locked --path .`.

## GUI and TUI

### Apple platforms

SwiftUI is the default on macOS 12 and later. iPhone and iPad use the
same SwiftUI views with an iOS 18 deployment target. Linux and Windows
use egui. The [Apple build guide](apple/README.md) covers Xcode,
localization and the boundary between the native UI and Rust.

On macOS, use **Find gateways**, enter an IP address, or open a saved
capture. Use the actions menu for ETS import, CSV export and bus operations.
Writes require a frame preview and confirmation. The SSH viewer is read-only.
On iPhone and iPad, enter the gateway IPv4 address and UDP port under
**KNX bus**. The app opens a direct KNXnet/IP tunnel. **Remote** connects
to an existing HTTPS session and starts read-only. Bus commands require
explicit permission for that session and server support. The interactive demo
uses an isolated Rust model. Use the sidebar to select a group address.

On Mac, use the Connection menu for diagnostics and reconnection. Use the
telegram and project menus to read values, preview writes and manage ETS
addresses. Find with Command-F, move to the next match with Command-G and
pause with Shift-Command-P. Use Older history to page through stored traffic.
Before deleting recorded telegrams, check the range and the archive option.
Closing the monitor leaves the capture owner running.


### egui desktop controls

The detailed desktop shortcuts and menus below describe the egui frontend.
On macOS the compatibility UI remains available with `DEVKNX_EGUI=1 devknx gui`.

**Explore the demo home** simulates lights, blinds and a temperature sensor.
Start directly with `devknx gui --demo` for an isolated in-memory session.
Only the demo controls affect its values. They encode telegrams locally and
never send them to a gateway. Leaving a demo started from the regular GUI
returns to that window. Existing daemon sessions keep running independently.

**Find a gateway** lists each endpoint once with its KNX individual address.
Select a result to review its IP and port. If discovery is blocked, enter the
IP directly. During a gateway outage the monitor shows the next retry and
the last problem. If the capture service itself stops, use **Reconnect**.
Check the timeline after recovery. Prepare a fresh preview to send a write.

**Activity** shows the group name and value first. **Table** keeps the compact
technical view. Select a row for raw data. **Capture** groups file actions,
display preferences, the demo and the remote monitor. The desktop uses SF
and SF Mono from macOS, and bundled Inter and Inter Mono on Linux and Windows.

**Remote monitor over SSH** follows an existing session on another computer.
Enter a known SSH alias or `user@host` and the session URL, for example
`tunnel://192.0.2.1:3671`. The client runs `devknx follow --endpoint URL`
through OpenSSH. Configure the host key, username and key-based login in
advance, and ensure devknx is in the remote shell's PATH. The viewer shows
the last 5,000 incoming live records. It does not import the remote database,
open a gateway, or send writes. **Back** closes only this viewer.
After an established stream drops, the viewer attempts to reconnect after
2, 4 and 8 seconds. **Stop retrying** cancels the next attempt. Verify host
identity and login errors manually. The viewer keeps the rows already seen
and flags possible gaps because the live feed has no replay.

The [iPhone and iPad monitor](ios/README.md) supports direct tunnelling,
remote HTTPS monitoring and a local demo.

Launch the GUI and select a connection, or start the TUI with an explicit
`--endpoint`. Neither creates an unassigned global capture database.
Choose **Find a gateway** to discover KNXnet/IP devices, or **Enter connection
details…** to select Tunneling or Routing and enter the gateway IP or multicast
group and UDP port. Select **Connect** to start recording.
Settings… uses the same connection form. Gateway discovery is optional for a
manually entered tunnel address. Discovery sends KNXnet/IP multicast on the
local network; network equipment and firewall rules can affect the result.
In the TUI,
press `s` to change the endpoint, then `c` to connect or disconnect. A running
capture service remains active when an interactive window closes; use
Disconnect or `c` to stop it. An explicit `--database` fixes the capture path
instead of deriving it from the endpoint.
The GUI opens its own capture history automatically. Use **Open…** (or
**File > Open Capture…** on macOS) to choose another saved SQLite capture in
the system file dialog; **Live capture** returns to the active history. A
pre-connection `captures.sqlite` is offered as a previous capture, not
automatically attributed to a gateway.
`Cmd+F` (View > Filter Captures on macOS, `Ctrl+F` on Windows and Linux) puts the
cursor in the filter field and selects its text, so typing replaces it.
**Clear…** in the GUI and `X` in the terminal monitor delete the stored capture,
after asking. The question shows how many telegrams and loss reports would go
and proposes a copy in the `archive` folder of the data directory (on by
default, named after the capture and the moment). In the window Cancel has the
focus, so Enter deletes nothing; in the terminal `a` copies and clears, `d`
clears without a copy, `Esc` keeps it, and every other key does nothing. The
daemon does the deleting, in the session that records the capture, so it works
while the gateway is down, and only for a capture that is being recorded. The
imported group addresses and the log of what was sent from here stay.

To delete only part of a capture, right-click a row in the GUI (**Delete
Telegrams Above…** and **Delete Telegrams Below…**) or select a row in the
terminal monitor and press `[` for the telegrams above it or `]` for those
below. The telegram itself stays. The question is the same, with the count and
the copy of the capture first (on by default), and a deletion below a telegram
stops at the newest telegram the screen had seen, so telegrams that arrived in
the meantime are not taken. Loss reports follow the time of the telegram: those
observed before it go with a deletion above, those after it with a deletion
below. The log of what was sent from here stays, so a telegram sent from here
that is deleted leaves its entry in that log. Only a capture the daemon records
can be changed, and there is a notice, not a marker line, saying what went.

The capture table includes source and destination addresses, service, value,
DPT, and ETS group name. A value is decoded only when a supported, unambiguous
DPT is known. Otherwise, group-write and response payloads appear as `0x…`:
these are the group-value bytes, not the entire raw cEMI frame. A read request
has no value payload. Missing or unsupported DPTs are never guessed from byte
length; multiple declarations are marked as ambiguous. Select a row for raw
cEMI and complete DPT details.

| Action | GUI | TUI |
| --- | --- | --- |
| Connect or disconnect | Connection toolbar | `c` |
| Connection settings | Settings… | `s` |
| REST listener settings | REST status in the bottom bar | `a` (confirmed loopback toggle) |
| Filter loaded captures | Filter field | `/` |
| Search retained history | Search all… | `?`, Enter, then `n` for older matches and Esc to return |
| Review successful typed writes | Sent… | CLI audit |
| Read / preview a typed write | Read… / Write… | `r` / `w` |
| Import ETS group addresses | Import ETS…; `Cmd-I` on macOS | `i` |
| Export retained history | Export… | `e` |
| Reload / load older history | Reload history / Older history | `h` / `PgUp` |
| Toggle capture colors | Color checkbox; View → Color on macOS | `F8` |

The TUI also offers `d` for gateway discovery, `j`/`k` for scrolling, and `q`
to quit. The macOS app has native application, File, Edit, View, Operation,
Window, and Help menus. Typed writes require a preview followed by a separate
send action in both interfaces.

On attach, the interactive views load the latest 1,000 rows and can page
backward into older retained history. They keep up to 5,000 rows in memory;
the text filter narrows that window. **Search all…** scans saved history in
the background and returns up to 200 matches per page, newest first. Search
includes ETS names, values, addresses, DPTs and raw frames. **Sent…** searches
the audit for successfully transmitted typed writes. Choose **Edit and preview…**
to load a value, then prepare and confirm it separately. The value comes from
the transmitted frame and can reflect wire rounding. CSV export covers
the complete retained history. Expert raw sending, backup, and durable audit
inspection of all operation attempts remain CLI commands; the [capability registry](src/capabilities.rs)
records these explicit differences.

### Import ETS group addresses

First select the target capture by saving its connection settings or opening
a saved capture. Choose **Import ETS…** in the GUI toolbar or **File → Import
ETS Group Addresses…** on macOS (`Cmd-I`). Pick a CSV or XML export, select
the format and CSV encoding, then choose **Preview import**. The preview shows
the target capture, address/DPT counts, and sample entries. **Replace ETS
catalogue** is a separate confirmation; canceling changes nothing.

In the TUI, press `i`, enter the export path, choose `c` for CSV or `x` for XML,
and choose `u` for UTF-8 or `l` for legacy Latin-1 CSV. Review the preview, then
press `y` to confirm or `Esc` to cancel. XML must be UTF-8.

Disconnect the selected capture session before confirming. The GUI's
**Disconnect session** action or `c` in the TUI preview stops only that session;
the daemon and REST listener remain running. A successful import creates a new
metadata revision without changing raw history. Loaded telegrams immediately
gain the new names, DPT declarations, and decodable values while retaining the
current filter and selection.

Standard four-column ETS CSV contains names and addresses, **but no DPTs**.
Importing it improves labels, not typed decoding. GA Export 01 XML and the
extended nine-column KnxMonitor CSV can supply DPT declarations. Full `.knxproj`
projects are not supported. For CLI import, supported typed DPTs, and validation
limits, see the [ETS import guide](docs/ets-import.md).

### Restrained, optional colors

Capture colors are enabled by default; GUI and TUI remember their display
preference independently of the selected database. Human-readable CLI output
uses `--color auto|always|never` or `--no-color`; `auto` is on for terminals and
off for pipes. `NO_COLOR` disables automatic coloring; explicit `--color always`
overrides it. A command-line color override locks the interactive switch for
that process.

Sent telegrams use one restrained accent, router losses are red, and local
subscriber lag is amber. Textual labels remain present without color. JSON
lines, CSV, SQLite, REST, and MCP payloads are never colorized.

## Daemon, CLI, REST, and MCP

For headless use, `daemon` runs without connecting to KNX until a session is
requested. `connect` and endpoint-selected live operations start it on demand.
Run `daemon` in the foreground under a service manager if desired. Sessions
remain active after a CLI monitor, TUI, or GUI closes, until explicitly
disconnected or the daemon stops. Select a connection's default database with
`--endpoint`, or an existing capture with `--database`:

```sh
devknx daemon --status
devknx daemon --restart
devknx connect tunnel://192.0.2.1:3671
devknx sessions
devknx status --endpoint tunnel://192.0.2.1:3671
devknx history --endpoint tunnel://192.0.2.1:3671 --after 0 --limit 100
devknx follow --endpoint tunnel://192.0.2.1:3671
devknx rest --enable --endpoint tunnel://192.0.2.1:3671
devknx rest --status
devknx mcp --endpoint tunnel://192.0.2.1:3671
devknx write-preview --endpoint tunnel://192.0.2.1:3671 --dpt 1.001 1/2/3 true
devknx read --endpoint tunnel://192.0.2.1:3671 1/2/3
devknx write --endpoint tunnel://192.0.2.1:3671 --dpt 1.001 1/2/3 true
devknx rest --disable
devknx disconnect tunnel://192.0.2.1:3671
devknx daemon --stop
```

The read and write lines are examples, not a script to run against an unknown
installation. `follow` and `mcp` remain attached until stopped. `read` and
`write` with `--endpoint` start the daemon and connect that specific endpoint
if needed; `--database` alone never guesses an endpoint or starts a session.
`history`, `export`, `write-preview`, and `daemon --status` do not connect.
`write-preview` does not transmit. The CLI never uses the GUI's remembered
connection as a write target.
The explicit `--dpt 1.001` is an example, not a type inferred for the address;
use the actual device's DPT. It may be omitted when ETS supplies an unambiguous,
supported declaration.

The daemon owns one opt-in REST listener, bound to `127.0.0.1:8765` by
default. It can start before any KNX session. `GET`, `POST`, and `DELETE` on
`/v1/sessions` list, connect, and disconnect explicit endpoints. Data and
operations require an endpoint unless a listener default was selected. The GUI
controls the listener in its own REST API dialog, opened from the live status
in the bottom bar.
The TUI's `a` key toggles a loopback listener after confirmation. The CLI
also exposes the bind address, bearer token and remote-write policy. See the
[REST API guide](docs/rest.md) for versioned routes,
SSE resume, authentication and remote-write policy.
The MCP adapter is a separate local stdio process with explicit session list,
connect, and selected-database disconnect tools. It hides typed writes by
default. See the [MCP guide](docs/mcp.md) for tool names, structured results,
bounded search and exact-address write opt-in.

`history --after ... --limit ... --filter ...` filters one bounded CLI page.

### When the daemon stops by itself

The daemon stops once it has been idle for its idle period, 15 minutes unless
set otherwise. Idle means no KNX session is configured, no request arrived,
and no long-lived client is attached. A configured session holds the daemon
until it is disconnected, whether or not the gateway currently answers. The
window, the terminal monitor, an MCP server, `monitor` and `follow` hold it
while they run, by renewing a lease every minute; a client that ends without
saying so stops holding it after three minutes. A REST listener alone does not
hold it. The next command that needs the daemon starts it again.

```sh
devknx daemon --status                  # running? which build, idle period, what holds it
devknx daemon --idle-timeout 2h         # run in the foreground with another period
devknx daemon --set-idle-timeout 30m    # change it on the running daemon until it stops
devknx daemon --idle-timeout 0          # never stop by itself
```

The period can also be set for every daemon start in `settings.json` in the
data directory (`~/Library/Application Support/devknx` on macOS,
`$XDG_DATA_HOME/devknx` or `~/.local/share/devknx` on Linux,
`%LOCALAPPDATA%\devknx` on Windows):

```json
{ "idle_timeout": "1h" }
```

`--idle-timeout` takes precedence over the file. A request that reaches a
daemon while it stops is answered with "stopping" rather than acted on, and
the client starts a new daemon and sends it again.

Quitting the window (closing it, or `Cmd+Q` and Quit in the Dock on macOS) or
the terminal monitor (`q`, `Ctrl+C`) asks whether the daemon should stop too,
and names what that would end: the KNX sessions that stop capturing, other
attached clients, and a REST listener. The answer can be remembered; it is
kept as `on_quit` in `settings.json`, as `ask`, `stop` or `keep`, and with
`stop` or `keep` nobody is asked. Logging out or shutting down the computer
quits without asking.

### When the daemon is another build

Every client talks to whatever daemon answers, and that can be another build:
a daemon started from a development build keeps running after you go back to
the installed release, and both may report the same version number. Each build
therefore knows its commit and whether it was built from a modified tree, and a
client compares itself with the daemon. `daemon --status` reports the daemon's
build. When they differ, a CLI command that uses the daemon prints one line on
stderr, so stdout stays clean JSON. The window marks it in the bottom bar, the
terminal monitor in its title bar, and the MCP server adds the warning to its
next tool result, where the AI tool can pass it on. A daemon too old to
identify itself counts as another build. A build without git, as from a source
archive, has no commit; client and daemon are then the same build when they
share the version and the moment they were built, and a daemon of the same
version built at another moment is reported as one it cannot tell from this
build.

Nothing restarts the daemon on its own, because a restart interrupts the
captures. `devknx daemon --restart` stops it, starts one from the calling
binary, and connects its KNX sessions again with their databases and retention
limits. A REST listener is not restored, because the daemon does not keep its
bearer token. The restart says so, and `rest --enable` starts it again. Set
`DEVKNX_NO_VERSION_WARNING=1` to silence the warning while you run another
build as the daemon on purpose.

### Capture and loss diagnostics

`monitor` attaches to a managed session and prints one line per cEMI frame, including a millisecond
timestamp, endpoint, source and destination addresses, group-value service,
and the exact raw frame in hexadecimal. Connection changes are printed to
standard error. Failed connection attempts and unexpected closes are retried
with a bounded 1–30 second delay; press Ctrl-C to detach while capture
continues. The session also captures its own sent operation frames. A router's KNXnet/IP
`RoutingLostMessage` diagnostic is stored and streamed separately from cEMI
frames. It includes the reporting router, device state, and count of routing
frames the router says it lost. A slow local subscriber is reported separately
as application-event lag; a connection interruption has no inferred loss count.
None is a general KNX bus-loss total.
Passive receive, restart, local IPC, and SQLite backup have been exercised
against a real KNXnet/IP tunnel on macOS ARM64 and a physical multicast router
on Linux x86_64. The observed bus traffic contained group writes, not reads or
responses. No real router loss report has been observed in the qualification
window; parser and integration tests exercise the diagnostic path. See the
[M2 evidence and limits](https://github.com/metaneutrons/devknx/issues/5).

### The agent skill

AI coding tools work better with devknx when they know it is there and how to
use it safely. devknx ships an [Agent Skill](https://agentskills.io/specification)
for that: when to reach for devknx, how to find gateways, follow captures and
look up group addresses, and that every write needs the user's explicit
agreement after a preview. Its references list every command, MCP tool and REST
route, generated from the binary that installs it.

```sh
devknx skill                  # where it is, and what devknx would do
devknx skill --install        # install where it is missing, after asking
devknx skill --decline        # stop offering it
devknx skill --remove         # take out the copies devknx installed
```

It goes only into the skills folders of AI tools found on the machine, such as
`~/.claude/skills` for Claude Code and `~/.agents/skills`, which Codex, Gemini
CLI and GitHub Copilot read. The GUI and the TUI ask once when they start and
find such a place nobody decided on: install, not here, or ask next time. A
place you declined is not offered again, while a tool installed later is asked
about on its own. A copy devknx installed and nobody changed is brought up to
the running version whenever the GUI, the TUI, the daemon or the MCP server
starts; one you edited is left alone.

## Storage and operation safety

`connect` and `monitor` create a versioned SQLite capture store for the selected
endpoint. Selecting a connection in the GUI or TUI also prepares its store;
preparing storage does not connect to KNX. By default, the private per-user path
in the operating system's application-data directory encodes the canonical
mode, IP address, and port; `--database` overrides it. Each committed telegram
receives a monotonic ID; the default retention limit is
100,000 frames and can be changed with `--max-events`. `history` reads an
existing store using an exclusive `--after` ID and a bounded page size.
`export` streams CSV up to the highest ID present when export begins. `backup`
creates a consistent SQLite snapshot, including committed WAL transactions
while a session is running; it never overwrites an existing destination. All
three commands fail rather than create an empty database if the source path is
wrong.
`router-losses` reads a separate, bounded diagnostic history with its own
monotonic ID cursor; it does not mix router reports with cEMI history or CSV.
Opening a version-one or version-two database for writing migrates it transactionally to
schema version five; read-only history remains available during migration.
New managed sessions bind their database to one canonical endpoint, including
when a custom path is used. A different endpoint cannot silently reuse it;
the check runs before any retention pruning.
Existing databases with an unsupported schema are not rewritten. The daemon
owns independent capture services and live event buses for each selected
endpoint. Each service has one database writer and continues capture when a
monitor subscriber exits or falls behind. A service manager may keep the
daemon alive; it does not choose which KNX endpoints connect.
`status`, `follow`, `read`, and `write` connect to the running owner over current-user local IPC;
`follow` emits development-version-three JSON lines with connection states, committed captures,
router reports, and explicit per-stream application-subscriber lag counts. The
GUI, TUI and CLI use a separate current-user control endpoint to connect or
disconnect sessions without stopping the daemon. One writable owner
per database is enforced by a sidecar `.writer.lock` file, which is retained
across restarts and must not be deleted while capture runs. On Unix, a writable
capture directory must not be group- or world-writable. The Unix IPC socket
normally lives under a private directory beside the database, with a short
private `/tmp` fallback for Unix socket path limits; the Windows named pipe
uses a current-user access-control list. The GUI and TUI attach to this stream
and reconnect after an owner restart.
The [local IPC protocol](docs/local-ipc.md) is documented for development
clients; it is not yet a stable external API.

ETS imports are bounded, validated, and all-or-nothing. Previous metadata
revisions remain intact, and all declared DPTs are retained rather than selecting
the first. Disconnect the selected session before an import: its single-writer
lease also protects metadata updates. See the [ETS import and safety
rules](docs/ets-import.md).

`write-preview` performs no network action. `write` resolves ETS declarations
again inside the capture owner before sending; an absent or ambiguous DPT needs
`--dpt`, and an explicit DPT cannot contradict the imported declaration.
Unsupported DPT identifiers and unparseable values fail before sending; the
currently supported typed identifiers are listed in [ETS import and safety
rules](docs/ets-import.md). `write-raw` is a
separate expert command with an explicit `--inline` or `--bytes` payload. Every
accepted attempt receives a durable `audit` record before transmission,
identifying `typed_write`, `raw_write`, or `read`; an interrupted attempt remains
`started` rather than appearing successful. `read` reports a matching
group-value response or `no_response` after a bounded timeout. These paths
have loopback tests only; no production write qualification has been performed.

Run `daemon` under a service manager if desired. Starting the daemon alone
does not touch KNX. `monitor` may attach to an already active session without
competing for its database writer. `disconnect` ends only the named session;
`daemon --stop` ends every session and the daemon.

Capture files can reveal activity in a building. Newly created SQLite files
are private to the current user on Unix; choose a protected directory and
apply suitable access controls for existing files and on Windows.

For a headless CLI build:

```sh
cargo build --locked --no-default-features
```

On macOS ARM64, `scripts/build-macos-app.sh` (requires `jq`) assembles an **unsigned local**
`dist/devknx.app`. Published release bundles are signed and notarized;
local unsigned builds are not equivalent to those downloads. The app requires
macOS 12 or newer and provides a native **Check for
Updates…** menu item. Sparkle uses a separately signed update archive and the
feed at [`updates.metaneutrons.cc/devknx/appcast.xml`](https://updates.metaneutrons.cc/devknx/appcast.xml);
the CLI package remains a separate Homebrew formula. The
[update and signing procedure](docs/sparkle-updates.md)
documents the release boundary.

Open [devknx.icon](resources/devknx.icon) in Icon Composer to edit the macOS
icon. The app build uses Xcode 26 or later to compile the layered asset and
its legacy `.icns` fallback. Keep the foreground in sync with
[icon.svg](resources/icon.svg). Run `bash scripts/build-icons.sh` with Rust
and librsvg to regenerate the PNGs and Windows `.ico`.

Embedded font licences are
listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## Platforms and release artifacts

The release provides the following platform-specific artifacts. The non-publishing
[release-candidate build](docs/release-preparation.md) produces temporary CI
artifacts for packaging tests; it is not a release.

| Platform | Architectures | Deliverables |
| --- | --- | --- |
| macOS | ARM64 only | CLI archive, notarized `.app.zip`, Homebrew `devknx` CLI formula and separate `devknx-app` cask |
| Linux | x86_64 and ARM64 | GNU and musl CLI archives, Debian packages, Homebrew formula, AUR packages |
| Windows | x86_64 and ARM64 | CLI archives with the icon embedded in each executable |

Release artifacts carry SHA-256 checksums, keyless cosign bundles, GitHub
provenance, and SPDX SBOMs. Package definitions are also signed and attested.
Packages are published through GitHub Releases, the
[`metaneutrons` Homebrew tap](https://github.com/metaneutrons/homebrew-tap),
the AUR, and the shared [`deb.metaneutrons.cc`](https://deb.metaneutrons.cc/index.html)
archive. The macOS Intel target is intentionally excluded. Linux musl archives
are headless; native GUI qualification is for GNU/glibc Linux.

The [versioned initiative plan](docs/plans/devknx.md) defines the architecture,
milestones, acceptance evidence, and the later KnxMonitor handoff. An
[M2 real-hardware qualification procedure](docs/qualification/m2-hardware.md)
defines the live method; measured results and limits are recorded in the
[M2 issue](https://github.com/metaneutrons/devknx/issues/5). The project will appear on
[metaneutrons.cc](https://metaneutrons.cc), the overview of
Fabian's repositories; it does not require a separate project website.
The [capability registry](src/capabilities.rs) records which current operations
exist in the CLI, TUI and GUI and why their coverage differs during development.
The [M4 qualification record](https://github.com/metaneutrons/devknx/issues/7)
links the native GUI live/reconnect CI run and the TUI 5,000-row test. Local
macOS visual checks cover the connection workflow, capture layout, and ETS
import; automated tests do not establish full cross-platform visual qualification.

## Development and security

The repository pins its Rust toolchain and commits `Cargo.lock`. Before a pull
request, run:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo nextest run --all-features --locked
cargo deny check
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the commit convention and local hooks.
Report vulnerabilities through [private vulnerability reporting](https://github.com/metaneutrons/devknx/security/advisories/new), not a public issue.

devknx is licensed under [GPL-3.0-only](LICENSE). Contributions are licensed
under Apache-2.0 through the [Contribution Licence](CONTRIBUTION-LICENSE.md).
See the [contribution guide](CONTRIBUTING.md) for the acceptance process.
