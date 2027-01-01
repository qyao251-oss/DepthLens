# DepthLens Desktop

基于 Flowdepth 二次开发的 Windows 订单流可视化工具，支持盘口热力图、足迹图和成交气泡。改进了 OKX 订阅时序、断线重连、盘口漏包检测和成交去重，新增中文界面与行情诊断工具。当前为测试版。

A Windows x64 workstation for inspecting public order flow. This is an independent derivative of [Flowdepth at af06eb9](https://github.com/Niketion/flowdepth/tree/af06eb90944d9e5ea94ff8b2f158d439dc901db7), which builds on [Flowsurface](https://github.com/flowsurface-rs/flowsurface).

**Windows test build.** The Rust adapter received live OKX US spot data for BTC, ETH and SOL on Linux. This included a two-minute ETH sample and a forced BTC reconnect. Windows live rendering still needs a native check. No mainland China feed is configured. See the [test results and limitations](RELEASE_NOTES.md).

![Native Windows offline check with a synthetic TEST-USD order book, execution bubbles and four footprint bars](docs/depthlens-offline.png)

*Offline renderer check only. The fixture supplies 480 book frames, 320 simulated executions and four one-minute candles. A network error never activates this fixture.*

## What changed from Flowdepth

Flowdepth already provides the heatmap, adaptive execution bubbles, footprint, chart layouts, analytics, multiple venues, caching and automatic reconnect. DepthLens keeps those components and changes how OKX data reaches them.

| Area | DepthLens changes |
| --- | --- |
| First connection | Match acknowledgments to the instrument and channel. Hold early data in order and display the initial snapshot immediately. |
| Disconnects | Check the predecessor of each depth update, discard a broken book and require a new snapshot. Wait for queue capacity and filter recently repeated execution IDs. |
| Charts | Use execution time for bubble buckets. Compare a 500 ms heatmap with a one-minute footprint in an isolated diagnostic window. |
| Windows | Add partial Chinese UI, better symbol matching, an offline renderer check, public US feed checks and separate local profiles. |

## Run on Windows

Extract the whole test package. Double-click **DepthLens.exe** for the default ETH-USDT chart. For another pair, open **Start-US.cmd**. Select **1** for charts, **2** for a short check or **3** for a two-minute continuity test. The diagnostics use public market data and never place orders.

| Launcher | Purpose |
| --- | --- |
| `DepthLens.exe` | Open the US spot chart directly and monitor startup. [Troubleshoot a missing window](DEPTHLENS.md#if-the-menu-opens-but-the-chart-does-not). |
| `Charts-Compat.cmd` | Try the OpenGL backend with the same live data source for this run. |
| `Start-US.cmd` | Select BTC-USDT, ETH-USDT, SOL-USDT or another supported OKX US spot pair. |
| `Charts-Offline.cmd` | Inspect the synthetic chart sample without a connection. |
| `Check-OKX-US.cmd` | Test US public ETH-USDT spot metadata, REST history, depth, trades and candles. Inspect `%LOCALAPPDATA%\DepthLensDesktop-US\okx-check.log`. |
| `Charts-US.cmd` | Watch live chart diagnostics. Wait for all three streams to align and check the numbers against the public feed. |
| `Run-US.cmd` | Open the full desktop with a US OKX profile. Other venue integrations are still present. |
| `Run-Windows.cmd` and `Check-OKX.cmd` | Open the default desktop or its separate global diagnostic where authorized. |

For an authorized managed network, see [OKX connection settings](DEPTHLENS.md#okx-connection-settings). Use only data sources available and authorized in your location. The OKX profile stays fixed for the process. The diagnostics require no account, API key or order permission.

## Build from source

Install the pinned Rust 1.95.0 toolchain and Windows C++ build tools or compatible MinGW-w64 tools. Run `Build-Windows.cmd` from the source root. See [build and verification instructions](DEPTHLENS.md) for troubleshooting and [contributor checks](CONTRIBUTING.md) for development. Rust packages and the Windows binary keep the compatibility name `flowsurface`.

## Attribution and license

Distributed under [GPL-3.0-or-later](LICENSE). See the [upstream credits and revision history](docs/PROVENANCE.md) for authors and the exact base revision. The [original Flowdepth README](README.flowdepth.md) describes the upstream project, including its own downloads and credits. DepthLens is maintained separately. AI assistance was used for development, testing and documentation. See the [dated changes](RELEASE_NOTES.md).
