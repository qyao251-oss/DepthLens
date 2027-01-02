# DepthLens Desktop
## Desktop RC2

The unsigned per-user installer creates a desktop shortcut and starts the full workspace. See [Chinese setup instructions](QUICKSTART-CN.md). The toolbar adds a tool gallery, linked order-flow panels, metadata diagnostics and a separate synthetic demo.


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

Extract the entire ZIP and double-click **DepthLens.exe**. It opens the full
Flowdepth-derived desktop, not the isolated chart diagnostic. A new profile
starts with linked BTC-USDT heatmap, candles, footprint and time-and-sales
panels. Existing saved layouts are preserved. See [中文使用说明](QUICKSTART-CN.md).

The default launcher uses the documented OKX global public endpoints. Availability
depends on the user's location and OKX's regional rules; mainland China network
access has not been verified. No automatic cross-region failover or simulated
fallback is used. Other upstream venues and panels remain available.

- `DepthLens.exe --gl` opens the full desktop with the OpenGL backend.
- `Charts-Offline.cmd` opens an explicitly synthetic, isolated renderer check.
- `Charts-US.cmd` and `Check-OKX-US.cmd` are separate US diagnostics, not the
  default desktop. Use only where authorized.
- `Run-Windows.cmd` remains an alternate full-desktop entry point.

Public market data needs no API key. The app does not place orders.

## Build from source

Install the pinned Rust 1.95.0 toolchain and Windows C++ build tools or compatible MinGW-w64 tools. Run `Build-Windows.cmd` from the source root. See [build and verification instructions](DEPTHLENS.md) for troubleshooting and [contributor checks](CONTRIBUTING.md) for development. Rust packages and the Windows binary keep the compatibility name `flowsurface`.

## Attribution and license

Distributed under [GPL-3.0-or-later](LICENSE). See the [upstream credits and revision history](docs/PROVENANCE.md) for authors and the exact base revision. The [original Flowdepth README](README.flowdepth.md) describes the upstream project, including its own downloads and credits. DepthLens is maintained separately. AI assistance was used for development, testing and documentation. See the [dated changes](RELEASE_NOTES.md).

### Cross-package RC2

On Linux with Rust, the Windows GNU target, MinGW-w64 and Python 3 installed,
run from a clean commit using the default Cargo target directory.

```sh
cargo build --locked --release --target x86_64-pc-windows-gnu -p flowsurface -p flowsurface-exchange --bin flowsurface --example okx_probe --example depthlens
mkdir -p target/release/examples
cp target/x86_64-pc-windows-gnu/release/flowsurface.exe target/release/
cp target/x86_64-pc-windows-gnu/release/examples/{okx_probe,depthlens}.exe target/release/examples/
python3 packaging/build.py target/dist
```
