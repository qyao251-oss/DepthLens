# DepthLens Desktop | Windows x64 test build

This test build derives from [Flowdepth](https://github.com/Niketion/flowdepth) at af06eb90944d9e5ea94ff8b2f158d439dc901db7. The original GPL-3.0-or-later license, notices, upstream README and package names are preserved. Upstream release links point to upstream software only.

AI-assisted changes on 2026-12-31 include the title, partial Chinese localization, symbol search and Windows launchers. This iteration fixes perpetual search for delimited OKX symbols, waits for each subscription confirmation, publishes the initial order book immediately and checks every incremental predecessor. It recognizes empty keepalives and maintenance sequence resets, drops unsynchronized cache state on reconnect and retains numeric public trade IDs. The global REST address follows the [OKX API guide](https://www.okx.com/docs-v5/en/). Regional endpoint requirements still apply.

## If the menu opens but the chart does not

1. Extract the whole ZIP to a new local folder. Double-click **DepthLens.exe** beside the **bin** folder. This opens the same ETH-USDT chart as menu choices 2 and 1 without invoking a command script. It uses the US profile and honors an explicit instrument override.
   Check for **bin\flowsurface.exe** (charts) and **bin\okx_probe.exe** (network checks). The nested source ZIP and the GitHub source download contain no compiled executables. A missing probe does not stop the chart.
2. Keep the console open. It reports missing files, creation of the chart process, and detection of a visible top-level window. It warns after 15 seconds without a visible window. A window alone cannot verify chart rendering or live data. Check Alt+Tab before opening another instance.
3. If the first attempt fails, close that instance and try **Charts-Compat.cmd**. This requests OpenGL for one run and keeps the same live service. The graphics driver must support it. **Charts-Offline.cmd** tests the standard graphics path with a labeled synthetic sample and no network. For offline OpenGL, use **DepthLens.exe --offline --gl**.
4. If a window opens but no market data appears, run **Check-OKX-US.cmd**.

The launcher overwrites **launch.log** in the US profile for each run. Inspect the last status or error code before restarting. The app normally writes **logs\flowsurface-current.log** in that profile. An early failure can occur before the app creates a log. Share only relevant error lines, with personal paths removed. No log is automatically sent. Use **DepthLens.exe --no-pause** for unattended checks.

## US spot checks

Run `Start-US.cmd` from the extracted package to select a public spot pair and open the heatmap, trade bubbles and footprint together. The other menu options run a short probe or a two-minute continuity check. Instrument metadata determines the tick size and quantity units. An unsupported pair stops the check. The menu changes only the selected process and never saves a layout.

The launcher sets `DEPTHLENS_OKX_SPOT` for the isolated US chart and probe. It accepts a base symbol and one of USD, USDC or USDT separated by a hyphen. The existing US shortcuts default to ETH-USDT. A CLI instrument passed to `okx_probe` takes precedence. The full desktop keeps its own instrument selection.

To test from a Windows command prompt, run the following in the package directory.

```bat
set "DEPTHLENS_OKX_SPOT=BTC-USDT"
Check-OKX-US.cmd --soak
Charts-US.cmd
```

The extended probe waits up to 35 seconds for initial alignment. It requires 120 seconds on both the local monotonic clock and the order book clock, with a 35-second allowance to finish on an aligned event. It rejects any disconnect, a backward book timestamp, a gap over ten seconds between advancing updates or an intervening minute without alignment. The final line reports the total sample, including startup. `max_exchange_book_gap_ms` measures spacing between exchange timestamps, not network latency. A quiet instrument can fail. The short test retains normal retries. Both commands overwrite the profile's previous `okx-check.log`.

## OKX connection settings

Leave both settings unset on ordinary networks. The default desktop continues to use its configured network. The isolated probe and chart do not read saved desktop settings. On a managed network, only use details supplied by the network administrator and authorized for the selected region.

| Optional process setting | Behavior |
| --- | --- |
| `DEPTHLENS_OKX_PROXY` | A credential-free proxy URL for OKX REST and WebSocket connections. Supported schemes are HTTP, HTTPS, SOCKS5 and SOCKS5H. An explicit URL takes precedence over the saved desktop proxy for OKX only. Invalid settings fail the OKX connection. |
| `DEPTHLENS_OKX_CA_PEM` | Path to a trusted public CA certificate bundle in PEM format. The OKX clients add these roots to the built-in roots and keep certificate and hostname validation enabled. Never use an unverified certificate or a private key. |

The settings do not change the region, system trust store, account settings or other venues. A TCP/tunnel error occurs before the target TLS handshake. An unknown issuer requires checking the local certificate chain with the network administrator. A successful TLS connection still needs subscription confirmations and fresh data. Neither the proxy address nor the certificate file is bundled with this build.

## US validation build, 2027-01-01

These AI-assisted changes are local to DepthLens. The default launcher and global profile remain available. Use only services and market data authorized for your jurisdiction.

- Run-US.cmd opens the full workstation with the US OKX endpoint pair and a separate %LOCALAPPDATA%\DepthLensDesktop-US profile. This switch only affects OKX. Other venue integrations remain available in the full workstation.
- Check-OKX-US.cmd checks the public ETH-USDT spot book, one-minute history, metadata and streams. It saves okx-check.log in the US profile. Inspect the instrument and exchange timestamps before assessing a result. The US sample does not establish availability of any perpetual contract.
- Charts-US.cmd opens the native GPU heatmap, execution bubbles and one-minute footprint side by side. It uses only the US OKX adapters and ten minimum price ticks per row. It starts with an empty history. The counters track received book frames, public executions and candle updates. A synchronized label requires all three streams, at least ten advancing book timestamps over at least three seconds and a recent execution in the current one-minute bar. The probe and UI use the same criterion. At a minute boundary they wait for new book, trade and bar evidence. If any stream disconnects, the sample is cleared. A quiet symbol can fail the freshness thresholds. This short diagnostic view is independent of the user's normal chart layout.
- Charts-Offline.cmd opens the same chart components with a clearly marked fixed synthetic sample (480 book snapshots, 320 executions and four candles). It does not use an exchange, write market data to the dashboard or start automatically on network failure.

The US launchers set DEPTHLENS_OKX_US=1 for this process only. The official US [API reference](https://app.okx.com/docs-v5/zh/) lists us.okx.com for REST and wsus.okx.com for public and business WebSockets. There is no cross-region fallback. No login, API key or order placement is needed.

Pre-confirmation frames are held in arrival order for the requested instrument and channel only, up to 256 messages or 1 MiB of encoded input per subscription. A timeout, queue overflow, rejection or broken predecessor chain requires a new subscription. Every connection needs its own acknowledgment and fresh snapshot. Bounded queues now wait for capacity. Slow consumers may see increased latency. The optional unbounded event channel is still available. The socket reader has a separate 1,024-frame queue and ends with its session. The last 4,096 numeric execution IDs per instrument survive automatic retries within one adapter. Missing IDs, older duplicates and process restarts are outside that window. Trade IDs are not a gap-free sequence. Both heatmap renderers use execution timestamps for bubble buckets.

See [the verification notes](RELEASE_NOTES.md) for the test scope. A synthetic test or an open window does not establish that a live connection was made. This package does not configure a mainland China feed.

## Run

Extract the entire Windows package. Run-Windows.cmd launches the local desktop application. It uses %LOCALAPPDATA%\DepthLensDesktop for its data. The optional DEPTHLENS_TEST_DATA environment variable selects an isolated temporary test directory. No prior layout or browser relay is required. Check-OKX.cmd runs the included read-only diagnostic for ETH-USDT-SWAP and writes okx-check.log to the same directory. The diagnostic accepts the optional process settings above and does not read GUI preferences or account credentials. It has no trading functions.

For another supported instrument, run bin\okx_probe.exe BTC-USDT or bin\okx_probe.exe SOL-USDT-SWAP from the package directory. The diagnostic covers spot and linear perpetuals. Wait for PASS or INCOMPLETE. Missing instrument metadata suppresses quantity calculations. No synthetic feed replaces live data. The diagnostic uses a short sample and cannot certify GUI rendering or historical coverage. Public trades can be aggregated by the venue. Per-price totals cover only received trades in each time bucket. They do not represent individual resting orders.

## Build and verify

Use the pinned Rust 1.95.0 toolchain. On Windows x64 use MSVC with the Visual Studio C++ workload and Windows SDK, or the Windows GNU toolchain with matching MinGW-w64 GCC and binutils. The test binary was built with the latter. The source archive excludes personal screenshots, caches and build dependencies. A clean build needs the locked crates and Git sources.

Run these commands from the source root.

```text
cargo test --workspace --locked
Build-Windows.cmd --no-pause
Check-OKX-US.cmd --no-pause
Charts-Offline.cmd
Charts-US.cmd
Run-US.cmd
```

A clean connection needs a successful TCP and TLS handshake, public instrument metadata, an accepted subscription and a synchronized snapshot. The app allows 12 seconds for acknowledgments and 15 seconds from the matching acknowledgment for the first book. A 75-second book watchdog accommodates the exchange's roughly one-minute no-change updates. Transport heartbeats alone do not certify book freshness. A gap ends the session and discards the affected book. Historical order-book changes missed during an outage may not be recoverable. No existing layout format, cache format or lockfile changes are required.

The workspace opens after at most six seconds of startup loading, even if some venues are unavailable. This does not mark unconfirmed streams as online. A gray indicator means no streams are subscribed. Reconnect information and failed venues appear in a nonblocking banner. New and older profiles do not automatically look up a QuantWheel session. Only signing in to that optional service in this profile enables the optional restore flag. The cookie remains excluded from saved JSON.

## Packaging and review

Run `python scripts/package-depthlens.py` from a clean Windows x64 checkout immediately after building the desktop, launcher and probe. It uses the tracked source tree for the source archive and assets. The resulting ZIP and SHA-256 file are under `target/release`. The desktop revision is checked before packaging. Always rebuild the diagnostic from the same checkout, since it lacks the embedded desktop revision.

The optional Windows draft in GitHub Actions runs on a manual dispatch from the default branch. It attaches the source-inclusive ZIP, checksum and [change notes](RELEASE_NOTES.md). A push only runs checks. Review the draft and verify the US transport, public subscriptions, aligned streams, visible chart values and resynchronization after an interruption before describing live operation as verified. Record the actual revision and limitations.
