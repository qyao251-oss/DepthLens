//! Application-level connectivity tracking for market-data streams.

use exchange::adapter::StreamKind;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Avoids flashing the blocking overlay for very short network hiccups while
/// still making a real disconnection visible quickly.
const OFFLINE_GRACE: Duration = Duration::from_millis(1_500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectivityPhase {
    Connecting,
    Online,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectivityTransition {
    None,
    WentOffline,
    Restored,
}

/// Aggregates all independently managed WebSocket subscriptions into one
/// application-level connection state.
///
/// FlowSurface commonly has multiple connections (depth, trades and klines,
/// potentially across several venues). A single `Connected` event must not
/// hide the offline overlay while the other required streams are still down.
#[derive(Debug)]
pub struct MarketConnectivity {
    expected: HashSet<StreamKind>,
    connected: HashSet<StreamKind>,
    phase: ConnectivityPhase,
    incomplete_since: Option<Instant>,
    last_reason: Option<String>,
    had_online_disconnect: bool,
}

impl MarketConnectivity {
    pub fn new() -> Self {
        Self {
            expected: HashSet::new(),
            connected: HashSet::new(),
            phase: ConnectivityPhase::Connecting,
            incomplete_since: None,
            last_reason: None,
            had_online_disconnect: false,
        }
    }

    /// Keeps the tracker aligned with the streams required by the active
    /// dashboard. Removed streams cannot keep the whole application offline.
    pub fn sync_expected(
        &mut self,
        streams: &[StreamKind],
        now: Instant,
    ) -> ConnectivityTransition {
        self.expected = streams.iter().copied().collect();
        self.connected
            .retain(|stream| self.expected.contains(stream));
        self.evaluate(now)
    }

    pub fn record_connected(
        &mut self,
        streams: &[StreamKind],
        now: Instant,
    ) -> ConnectivityTransition {
        // Events can arrive before the next dashboard/tick synchronization.
        // Preserve those streams as expected so startup state remains useful.
        self.expected.extend(streams.iter().copied());
        self.connected.extend(streams.iter().copied());
        self.evaluate(now)
    }

    pub fn record_disconnected(
        &mut self,
        streams: &[StreamKind],
        reason: String,
        now: Instant,
    ) -> ConnectivityTransition {
        if self.phase == ConnectivityPhase::Online {
            self.had_online_disconnect = true;
        }
        self.expected.extend(streams.iter().copied());
        for stream in streams {
            self.connected.remove(stream);
        }
        self.last_reason = Some(reason);
        self.evaluate(now)
    }

    /// Advances the grace timer even when no new WS event is received.
    pub fn tick(&mut self, now: Instant) -> ConnectivityTransition {
        self.evaluate(now)
    }

    pub fn is_online(&self) -> bool {
        self.phase == ConnectivityPhase::Online
    }

    pub fn phase(&self) -> ConnectivityPhase {
        self.phase
    }

    pub fn overlay_visible(&self) -> bool {
        self.phase == ConnectivityPhase::Offline
    }

    pub fn connected_count(&self) -> usize {
        self.connected
            .iter()
            .filter(|stream| self.expected.contains(stream))
            .count()
    }

    pub fn expected_count(&self) -> usize {
        self.expected.len()
    }

    pub fn last_reason(&self) -> Option<&str> {
        self.last_reason.as_deref()
    }

    // Keep raw transport errors (which can contain URLs) out of the overlay.
    pub fn status_hint(&self) -> &'static str {
        let reason = self.last_reason().unwrap_or_default();
        if reason.starts_with("OKX ") {
            if reason.contains("confirmation timed out") {
                return "欧易没有确认订阅，暂时无法判断盘口是否有效。";
            }
            if reason.contains("snapshot timed out") {
                return "欧易已确认订阅，仍未收到首张完整盘口。";
            }
            if reason.contains("sequence gap") {
                return "欧易盘口更新不连续，已丢弃旧盘口，正在请求新快照。";
            }
            if reason.contains("stale order book") {
                return "欧易盘口长时间没有更新，正在重新同步。";
            }
            if reason.contains("subscription failed") {
                return "欧易拒绝或取消了订阅，请检查标的是否仍在交易。";
            }
            return "欧易行情数据异常，正在重新订阅。";
        }
        if reason.contains("10013") {
            return "当前环境拒绝了行情连接请求，请检查应用联网权限。";
        }
        if reason.contains("10054") || reason.contains("Connection reset") {
            return "行情连接被重置，请检查当前网络是否能访问交易所。";
        }
        if reason.contains("certificate") {
            return "证书验证失败，请检查电脑时间和网络环境。";
        }
        "正在等待行情连接和数据同步。"
    }

    fn evaluate(&mut self, now: Instant) -> ConnectivityTransition {
        let complete = self.expected.is_empty() || self.expected.is_subset(&self.connected);

        if complete {
            self.incomplete_since = None;
            let restored = self.phase == ConnectivityPhase::Offline || self.had_online_disconnect;
            self.phase = ConnectivityPhase::Online;
            if restored {
                self.had_online_disconnect = false;
                self.last_reason = None;
                ConnectivityTransition::Restored
            } else {
                ConnectivityTransition::None
            }
        } else {
            let since = *self.incomplete_since.get_or_insert(now);
            let grace_elapsed = now
                .checked_duration_since(since)
                .is_some_and(|elapsed| elapsed >= OFFLINE_GRACE);

            if self.phase != ConnectivityPhase::Offline && grace_elapsed {
                self.phase = ConnectivityPhase::Offline;
                ConnectivityTransition::WentOffline
            } else {
                if self.phase != ConnectivityPhase::Offline {
                    self.phase = ConnectivityPhase::Connecting;
                }
                ConnectivityTransition::None
            }
        }
    }
}

impl Default for MarketConnectivity {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod hint_tests {
    use super::*;

    #[test]
    fn distinguishes_missing_ack_from_missing_snapshot_and_hides_raw_errors() {
        let mut status = MarketConnectivity::new();
        status.last_reason = Some("OKX subscription confirmation timed out: private-url".into());
        assert!(status.status_hint().contains("没有确认"));
        assert!(!status.status_hint().contains("private-url"));
        status.last_reason = Some("OKX ETH-USDT-SWAP initial books snapshot timed out".into());
        assert!(status.status_hint().contains("已确认"));
        status.last_reason = Some("Failed to connect: os error 10013".into());
        assert!(status.status_hint().contains("权限"));
        status.last_reason = Some("Failed to connect: os error 10054".into());
        assert!(status.status_hint().contains("重置"));
    }
}
