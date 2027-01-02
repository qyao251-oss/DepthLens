# Full desktop launcher candidate
## Network recovery

RC2 retries unavailable catalogs with bounded backoff and can query BTC-USDT separately on transient OKX catalog failures. Public adapters honor simple static Windows loopback proxies without credentials or custom exclusions when no app proxy is configured. The original profile is retained. Blocked BTC-USDT panels can show labeled, static OKX public market snapshots from 2027-01-02 UTC+8. These are never used for live indicators or alerts. The depth profile is cumulative, not a historical heatmap.


RC2 includes per-user setup, a linked order-flow layout, classic heatmap access, venue status and a separate synthetic demo. The Linux global ETH-USDT probe received depth, trades and candle updates via the test network proxy. This does not establish regional availability or Windows GUI behavior.

- The default Windows entry opens the complete upstream desktop instead of the
  isolated US chart check. The first-run workspace contains linked heatmap,
  candlestick, footprint and time-and-sales panels; saved layouts are unchanged.
- The default uses documented global OKX public endpoints, without automatic
  region switching. Mainland China connectivity and native Windows rendering
  require validation on the target machine.
- Offline and US checks remain explicit, separate launchers. No trading or
  credential handling was added.

# DepthLens Desktop · Windows x64 test build

**2027-01-02 · Experimental · Native Windows live verification pending**

## Windows chart startup

If the menu closes or stalls after choosing a pair and the chart view, use **DepthLens.exe** in the extracted folder. It launches the chart directly, reports whether a visible window was detected, and records startup errors in **launch.log**. The menu checks for both executables. Missing diagnostics no longer require guessing whether the chart executable is also missing. The chart now persists runtime failures before exiting. The command scripts retain nonzero Windows crash codes on screen and use Windows line endings. **Charts-Compat.cmd** offers a separate OpenGL path. [Startup guide](DEPTHLENS.md#if-the-menu-opens-but-the-chart-does-not).

These AI-assisted changes preserve the existing saved layouts, data formats, default graphics backend and US market selection. A startup warning does not identify the cause of a particular user's failure. Native chart rendering remains to be checked.

## US public spot checks

The OKX desktop adapter, chart check and command-line probe now share explicit network settings for managed networks. Certificate and hostname checks remain enabled. The launcher `Start-US.cmd` selects a spot pair and starts the charts or diagnostics. Add `--soak` to the command-line probe for the extended check. See [setup](DEPTHLENS.md#us-spot-checks).

The following live samples used the Rust probe on Linux with a network-provided proxy and trust bundle. Times are UTC on 2027-01-01. Each run checked public metadata, a REST snapshot, three previous one-minute candles and the books, trades and candle1m streams. Trade counts refer to received public trade records, which can aggregate executions.

| Instrument | Observation | Result |
| --- | --- | --- |
| ETH-USDT | 16:41:28–16:43:31 | Passed 120 seconds after initial alignment. The full sample contained 955 book frames, 39 trade records and 36 candle updates. Three consecutive minute buckets aligned, with no retries. The largest gap between advancing book timestamps was 700 ms. |
| BTC-USDT | 16:42:35–16:42:43 | After the first snapshot a local test relay closed the three test sockets once. The client resubscribed, received a fresh 400-by-400 snapshot about 4.4 seconds after the interruption and aligned again about 7.3 seconds after it. |
| SOL-USDT | 16:42:50–16:42:58 | The short check aligned with 35 book frames, one trade record and two candle updates. |

These samples do not measure frame rate, prove uninterrupted delivery, or verify Windows network access. The test relay is separate from the application. There are no credentials, relay endpoints or custom roots in the package. The new launcher, native chart values and live recovery on Windows still need a Windows run. The adapter changes, tests and documentation were developed with AI assistance.

## Previous Windows test build · 2027-01-01

DepthLens extends [Niketion/flowdepth at af06eb9](https://github.com/Niketion/flowdepth/tree/af06eb90944d9e5ea94ff8b2f158d439dc901db7), itself derived from [Flowsurface](https://github.com/flowsurface-rs/flowsurface). The upstream authors created the heatmap, execution bubbles, footprint charts, multi-venue dashboard, indicators, cache and reconnect framework. These features remain available. The changes below were made in DepthLens on 2026-12-31 and 2027-01-01.

### Improvements over the base version

- **OKX startup.** Each requested channel and instrument must be acknowledged. Matching data that arrives early is queued in order within bounded limits. The first valid book snapshot reaches the chart immediately. A rejected request, timeout or overflow triggers a fresh subscription.
- **Book integrity and recovery.** Check each update against the last sequence, handle idle updates and valid sequence resets, discard stale state after a gap or disconnect, and wait for a fresh snapshot. Bound the socket reader queue and wait for slow consumers to catch up.
- **Trade processing.** Remember up to 4,096 recent numeric execution IDs per instrument across automatic retries. Bucket bubbles by execution timestamp in both heatmap renderers. Public trade batches may combine executions.
- **Windows workflow.** Add an isolated US OKX profile, partial Chinese localization, improved search for delimited symbols, read-only connection diagnostics and clearer degraded startup states. Optional session restoration requires a prior sign-in in that profile.
- **Chart checks.** Compare the GPU heatmap, bubbles and one-minute footprint in one window. Both live checks require advancing book timestamps, a matching trade and the current minute bar. The separate offline fixture is clearly labeled.

### Validation and limitations

- The Windows x64 test package was built at local revision `6af8ae373cd6`. The public repository adds documentation and the original repository introduction. The source package includes its own matching revision.
- All 560 tests selected by the standard workspace gate passed. Of 11 tests skipped by default, two GPU checks and two 10,000-bar stress tests passed when run separately. The remaining seven require network or local profile fixtures. Both indicator suites passed, covering 36 sources.
- The scripted WebSocket regression passed ten further runs, each checking 2,049 consecutive book events followed by a gap, a missing snapshot and a closed transport. These are local simulations.
- Compiled and opened the Windows x64 desktop and examined the three chart elements with a deterministic sample. The offline check uses 480 book snapshots, 320 simulated executions and four bars.
- The public US ETH-USDT check stopped at transport. Windows returned 10013 for WebSocket TCP and 10053 or 10054 for HTTPS. Subscription acceptance, live chart accuracy, sustained operation and recovery against the real US service remain unverified. The test does not establish the cause outside the test environment.
- No mainland China feed has been enabled. There is no automatic regional fallback. Use authorized endpoints only.
- Gaps trigger a resynchronization. Lost historical order-book events may be unrecoverable. Deduplication is bounded and cannot guarantee complete trade coverage. No performance or zero-loss claim is made.
- The default dashboard and upstream integrations are retained. They have not all been independently retested. Saved layout and cache formats and the dependency lockfile are unchanged. The US launcher uses its own data directory.

## Source and credits

The test package includes matching source and the GPL-3.0-or-later license. The Rust package version remains 0.8.10 for compatibility. Identify builds by their DepthLens Git commit. This is an independent project. AI assistance was used for adapter changes, Windows integration, regression tests and documentation.
