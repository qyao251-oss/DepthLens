// Synthetic fixtures exercise the real adapters without a network or account.
use super::*;
use crate::adapter::Exchange;
use serde_json::json;

const SYMBOL: &str = "ETH-USDT-SWAP";
const ACK: &[u8] = br#"{"event":"subscribe","arg":{"channel":"books","instId":"ETH-USDT-SWAP"}}"#;
const SNAPSHOT: &[u8] = br#"{"arg":{"channel":"books","instId":"ETH-USDT-SWAP"},"action":"snapshot","data":[{"ts":"1000","seqId":10,"prevSeqId":-1,"bids":[["100","10","0","1"],["99","5","0","1"]],"asks":[["101","2","0","1"]]}]}"#;

fn info() -> TickerInfo {
    TickerInfo::new(
        Ticker::new(SYMBOL, Exchange::OkexLinear),
        0.01,
        0.01,
        Some(0.1),
    )
}

async fn connect() -> DepthAdapter {
    let mut a = depth_adapter(
        info(),
        StreamTicksize::Client,
        PushFrequency::ServerDefault,
        OkxTransport::default(),
    );
    a.on_connected().await;
    assert!(!a.is_ready());
    assert_eq!(a.subscription.message["args"][0]["instId"], SYMBOL);
    a
}

fn update(prev: i64, seq: u64, bids: Value) -> Vec<u8> {
    json!({"arg":{"channel":"books","instId":SYMBOL},"action":"update",
        "data":[{"prevSeqId":prev,"seqId":seq,"ts":"1100","bids":bids,"asks":[]}]})
    .to_string()
    .into_bytes()
}

#[tokio::test(flavor = "current_thread")]
async fn snapshot_publishes_immediately_and_deletions_do_not_mutate_it() {
    let mut a = connect().await;
    assert!(a.on_text(ACK).await.unwrap().is_empty());
    assert!(!a.is_ready());
    let events = a.on_text(SNAPSHOT).await.unwrap();
    let [Event::DepthReceived(_, ts, depth)] = events.as_slice() else {
        panic!("missing snapshot")
    };
    assert!(a.is_ready());
    assert_eq!(ts.as_u64(), 1000);
    assert_eq!((depth.bids.len(), depth.asks.len()), (2, 1));
    a.on_text(&update(10, 15, json!([["100", "0"]])))
        .await
        .unwrap();
    assert_eq!(a.orderbook.depth.bids.len(), 1);
    assert_eq!(depth.bids.len(), 2);
    a.on_text(SNAPSHOT).await.unwrap();
    assert_eq!(a.orderbook.depth.bids.len(), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn sequence_gap_requires_resubscription_and_a_new_snapshot() {
    let mut a = connect().await;
    a.on_text(ACK).await.unwrap();
    assert!(a.on_text(&update(0, 1, json!([]))).await.is_err());
    a.on_text(SNAPSHOT).await.unwrap();
    let reason = a
        .on_text(&update(11, 12, json!([["99", "0"]])))
        .await
        .unwrap_err();
    assert!(reason.contains("sequence gap"));
    assert_eq!(a.orderbook.depth.bids.len(), 2);
    a.on_disconnected(&reason).await;
    assert!(!a.is_ready());
    assert!(a.orderbook.depth.bids.is_empty());
    a.on_connected().await;
    assert!(!a.is_ready());
    a.on_text(ACK).await.unwrap();
    assert!(a.on_text(&update(10, 12, json!([]))).await.is_err());
    assert_eq!(a.on_text(SNAPSHOT).await.unwrap().len(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn no_change_and_maintenance_reset_are_not_lost_packets() {
    let mut a = connect().await;
    a.on_text(ACK).await.unwrap();
    a.on_text(SNAPSHOT).await.unwrap();
    a.on_text(&update(10, 10, json!([]))).await.unwrap();
    a.on_text(&update(10, 1, json!([["99", "0"]])))
        .await
        .unwrap();
    assert_eq!(a.orderbook.depth.asks.len(), 1);
    assert_eq!(a.orderbook.depth.bids.len(), 1);
    a.on_text(&update(1, 4, json!([["99", "4"]])))
        .await
        .unwrap();
    assert_eq!(a.orderbook.last_update_id, 4);
}

#[tokio::test(flavor = "current_thread")]
async fn malformed_and_foreign_books_never_replace_valid_data() {
    let mut a = connect().await;
    a.on_text(ACK).await.unwrap();
    a.on_text(SNAPSHOT).await.unwrap();
    for bad in [
        json!([["NaN", "2"]]),
        json!([["100", "-2"]]),
        json!([["99", "NaN"]]),
        Value::Null,
    ] {
        assert!(a.on_text(&update(10, 11, bad)).await.is_err());
    }
    let mut f: Value = serde_json::from_slice(SNAPSHOT).unwrap();
    f["arg"]["instId"] = json!("ETH-USDT");
    assert!(a.on_text(f.to_string().as_bytes()).await.is_err());
    f["arg"]["instId"] = json!(SYMBOL);
    f["data"][0]["seqId"] = Value::Null;
    assert!(a.on_text(f.to_string().as_bytes()).await.is_err());
    assert_eq!(a.orderbook.last_update_id, 10);
}

#[tokio::test(flavor = "current_thread")]
async fn distinguish_ack_snapshot_and_stale_book_timeouts() {
    let mut a = connect().await;
    a.on_text(br#"{"event":"subscribe","arg":{"channel":"trades","instId":"ETH-USDT-SWAP"}}"#)
        .await
        .unwrap();
    a.subscription.started -= ACK_TIMEOUT;
    assert!(a.check_health().unwrap_err().contains("confirmation"));
    assert!(a.on_text(ACK).await.is_err());
    a.on_connected().await;
    a.on_text(ACK).await.unwrap();
    a.subscription.confirmed = Some(Instant::now() - SNAPSHOT_TIMEOUT);
    assert!(a.check_health().unwrap_err().contains("snapshot"));
    a.on_text(SNAPSHOT).await.unwrap();
    assert!(a.check_health().is_ok());
    a.last_book = Some(Instant::now() - BOOK_TIMEOUT);
    a.on_text(b"pong").await.unwrap();
    assert!(a.check_health().unwrap_err().contains("stale"));
}

#[tokio::test(flavor = "current_thread")]
async fn explicit_rejection_surfaces_the_exchange_error() {
    let mut a = connect().await;
    let err = a
        .on_text(br#"{"event":"error","code":"60018","msg":"invalid channel"}"#)
        .await
        .unwrap_err();
    assert!(err.contains("60018") && err.contains("invalid channel"));
    assert!(!a.is_ready());
}

#[tokio::test(flavor = "current_thread")]
async fn aggressive_side_volume_and_trade_ids_survive_batching() {
    let mut a = trade_adapter(&[info()], MarketKind::LinearPerps, OkxTransport::default());
    a.on_connected().await;
    a.on_text(br#"{"event":"subscribe","arg":{"channel":"trades","instId":"ETH-USDT-SWAP"}}"#)
        .await
        .unwrap();
    assert!(a.is_ready());
    a.on_text(
        br#"{"arg":{"channel":"trades","instId":"ETH-USDT-SWAP"},"data":[
        {"px":"100","sz":"10","side":"buy","ts":"1000","tradeId":"30"},
        {"px":"100","sz":"20","side":"sell","ts":"1001","tradeId":"31"},
        {"px":"100","sz":"5","side":"buy","ts":"1002","tradeId":"32"}
    ]}"#,
    )
    .await
    .unwrap();
    let events = a.on_tick().await;
    let [Event::TradesReceived(_, _, trades)] = events.as_slice() else {
        panic!("missing trades")
    };
    assert_eq!(trades.len(), 3);
    assert_eq!(trades[0].id, Some(30));
    let mut volume = [0.0; 2];
    for t in trades {
        assert_eq!(t.price.to_f64(), 100.0);
        volume[t.is_sell as usize] += t.qty.to_f64();
    }
    let scale = if volume_size_unit() == SizeUnit::Quote {
        100.0
    } else {
        1.0
    };
    assert!((volume[0] / scale - 1.5).abs() < 1e-5);
    assert!((volume[1] / scale - 2.0).abs() < 1e-5);
    assert!(a.on_tick().await.is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn early_book_is_delivered_in_order_only_after_matching_ack() {
    let mut a = connect().await;
    assert!(a.on_text(SNAPSHOT).await.unwrap().is_empty());
    assert!(
        a.on_text(&update(10, 11, json!([["100", "0"]])))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        a.on_text(br#"{"event":"subscribe","arg":{"channel":"books","instId":"ETH-USDT"}}"#)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!a.is_ready());
    assert!(a.orderbook.depth.bids.is_empty());
    let events = a.on_text(ACK).await.unwrap();
    let [
        Event::DepthReceived(_, t1, d1),
        Event::DepthReceived(_, t2, d2),
    ] = events.as_slice()
    else {
        panic!("missing ordered depth frames")
    };
    assert_eq!((t1.as_u64(), t2.as_u64()), (1000, 1100));
    assert_eq!((d1.bids.len(), d2.bids.len()), (2, 1));
    assert!(a.is_ready());
    assert!(a.on_text(ACK).await.unwrap().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn reconnect_discards_unconfirmed_and_broken_chains() {
    let mut a = connect().await;
    a.on_text(SNAPSHOT).await.unwrap();
    a.on_text(&update(11, 12, json!([]))).await.unwrap();
    let err = a.on_text(ACK).await.unwrap_err();
    assert!(err.contains("sequence gap"));
    a.on_disconnected(&err).await;
    assert!(a.orderbook.depth.bids.is_empty());
    a.on_connected().await;
    a.on_text(SNAPSHOT).await.unwrap();
    a.on_disconnected("lost").await;
    a.on_connected().await;
    assert!(a.on_text(ACK).await.unwrap().is_empty());
    assert!(!a.is_ready());
    assert!(a.on_text(&update(10, 11, json!([]))).await.is_err());
    assert_eq!(a.on_text(SNAPSHOT).await.unwrap().len(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn pre_ack_queue_is_bounded_and_scoped() {
    let mut a = connect().await;
    assert!(
        a.on_text(br#"{"arg":{"channel":"books","instId":"BTC-USD"},"data":[]}"#)
            .await
            .is_err()
    );
    for _ in 0..EARLY_FRAMES {
        a.on_text(SNAPSHOT).await.unwrap();
    }
    assert!(
        a.on_text(SNAPSHOT)
            .await
            .unwrap_err()
            .contains("queue full")
    );
    a.on_connected().await;
    let mut oversized = SNAPSHOT.to_vec();
    oversized.resize(EARLY_BYTES + 1, b' ');
    assert!(
        a.on_text(&oversized)
            .await
            .unwrap_err()
            .contains("queue full")
    );
    assert!(a.on_text(ACK).await.unwrap().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn multiple_acks_gate_all_trades_including_already_confirmed_symbols() {
    let second = TickerInfo::new(
        Ticker::new("BTC-USDT-SWAP", Exchange::OkexLinear),
        0.1,
        0.01,
        Some(0.01),
    );
    let mut a = trade_adapter(
        &[info(), second],
        MarketKind::LinearPerps,
        OkxTransport::default(),
    );
    a.on_connected().await;
    let ack = br#"{"event":"subscribe","arg":{"channel":"trades","instId":"ETH-USDT-SWAP"}}"#;
    a.on_text(ack).await.unwrap();
    a.on_text(br#"{"arg":{"channel":"trades","instId":"ETH-USDT-SWAP"},"data":[{"px":"100","sz":"10","ts":"1000","side":"buy","tradeId":"30"}]}"#).await.unwrap();
    a.on_text(ack).await.unwrap();
    assert!(!a.is_ready());
    assert!(a.on_tick().await.is_empty());
    a.on_text(br#"{"event":"subscribe","arg":{"channel":"trades","instId":"BTC-USDT-SWAP"}}"#)
        .await
        .unwrap();
    assert!(a.is_ready());
    assert_eq!(a.on_tick().await.len(), 1);
    assert!(a.on_tick().await.is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn candles_before_confirmation_survive_in_arrival_order() {
    let mut a = KlineAdapter {
        subscription: Subscription::new(
            json!({"op":"subscribe","args":[{"channel":"candle1m","instId":SYMBOL}]}),
        ),
        transport: OkxTransport::default(),
        lookup: Arc::new(HashMap::from([(
            ("candle1m".into(), SYMBOL.into()),
            (info(), Timeframe::M1),
        )])),
        size_in_quote_ccy: false,
        market_type: MarketKind::LinearPerps,
    };
    a.on_connected().await;
    for ts in ["60000", "120000"] {
        let data = json!({"arg":{"channel":"candle1m","instId":SYMBOL},"data":[[ts,"100","102","99","101","5"]]});
        assert!(
            a.on_text(data.to_string().as_bytes())
                .await
                .unwrap()
                .is_empty()
        );
    }
    let frames = a
        .on_text(br#"{"event":"subscribe","arg":{"channel":"candle1m","instId":"ETH-USDT-SWAP"}}"#)
        .await
        .unwrap();
    for row in [
        json!(["1", "100", "101", "90", "102", "1"]),
        json!(["1", "100", "101", "90", "100", "NaN"]),
        json!(["1", "100"]),
    ] {
        let invalid = json!({"arg":{"channel":"candle1m","instId":SYMBOL},"data":[row]});
        assert!(
            a.on_text(invalid.to_string().as_bytes())
                .await
                .unwrap_err()
                .contains("invalid candle")
        );
    }
    let [Event::KlineReceived(_, a), Event::KlineReceived(_, b)] = frames.as_slice() else {
        panic!("lost early candles")
    };
    assert_eq!((a.time.as_u64(), b.time.as_u64()), (60000, 120000));
}

// Only the connection factory is scripted. Every payload passes through the
// production reader, session queues, OKX adapter and retry/backoff loop.
struct ScriptedDepth {
    inner: DepthAdapter,
    scripts: std::collections::VecDeque<Vec<Vec<u8>>>,
}

impl WsAdapter for ScriptedDepth {
    fn heartbeat_policy(&self) -> HeartbeatPolicy {
        self.inner.heartbeat_policy()
    }
    async fn connect(&mut self) -> Result<WsTransport, String> {
        let script = self.scripts.pop_front().ok_or("unexpected extra retry")?;
        Ok(WsTransport::scripted(script).await)
    }
    fn is_ready(&self) -> bool {
        self.inner.is_ready()
    }
    fn check_health(&self) -> Result<(), String> {
        self.inner.check_health()
    }
    async fn on_connected(&mut self) -> Vec<Event> {
        self.inner.on_connected().await
    }
    async fn on_text(&mut self, payload: &[u8]) -> Result<Vec<Event>, String> {
        self.inner.on_text(payload).await
    }
    async fn on_disconnected(&mut self, reason: &str) -> Vec<Event> {
        self.inner.on_disconnected(reason).await
    }
}

#[tokio::test(flavor = "current_thread")]
async fn websocket_pressure_gap_and_automatic_resubscription() {
    use futures::StreamExt;
    tokio::time::timeout(Duration::from_secs(12), async {
        let inner = connect().await;
        let stream = inner.stream;
        let mut frames = vec![SNAPSHOT.to_vec(), ACK.to_vec()];
        for seq in 11..=2058 {
            let mut row: Value =
                serde_json::from_slice(&update(seq - 1, seq as u64, json!([]))).unwrap();
            row["data"][0]["ts"] = json!((seq + 990).to_string());
            frames.push(row.to_string().into_bytes());
        }
        frames.push(update(2059, 2060, json!([["100", "0"]])));
        let scripts = [
            frames,
            vec![ACK.to_vec(), update(2058, 2059, json!([]))],
            vec![
                ACK.to_vec(),
                SNAPSHOT.to_vec(),
                update(10, 11, json!([["100", "0"]])),
            ],
            vec![SNAPSHOT.to_vec(), ACK.to_vec()],
        ]
        .into();
        let mut events = WsSession::new(Arc::from([stream])).run(ScriptedDepth { inner, scripts });
        // Leave the consumer idle until the 512-event output queue fills.
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert!(matches!(events.next().await, Some(Event::Connected(_))));
        for expected in 1000..=3048 {
            let Some(Event::DepthReceived(_, ts, book)) = events.next().await else {
                panic!("lost event at {expected}")
            };
            assert_eq!(ts.as_u64(), expected);
            assert_eq!(book.bids.len(), 2);
        }
        // A gap, then a diff with no fresh snapshot. Neither may be published.
        for _ in 0..2 {
            let Some(Event::Disconnected(_, why)) = events.next().await else {
                panic!("expected resubscription")
            };
            assert!(why.contains("sequence gap"), "{why}");
        }
        assert!(matches!(events.next().await, Some(Event::Connected(_))));
        for expected_bids in [2, 1] {
            let Some(Event::DepthReceived(_, _, book)) = events.next().await else {
                panic!("resync failed")
            };
            assert_eq!(book.bids.len(), expected_bids);
        }
        // EOF from the peer triggers a third retry with a new snapshot.
        assert!(matches!(events.next().await, Some(Event::Disconnected(..))));
        assert!(matches!(events.next().await, Some(Event::Connected(_))));
        let Some(Event::DepthReceived(_, _, book)) = events.next().await else {
            panic!("second resync failed")
        };
        assert_eq!(book.bids.len(), 2);
    })
    .await
    .expect("session stalled");
}

#[tokio::test(flavor = "current_thread")]
async fn replayed_ids_do_not_double_count_but_late_trades_survive() {
    let mut a = trade_adapter(&[info()], MarketKind::LinearPerps, OkxTransport::default());
    for (id, expected) in [(31, 1), (31, 0), (30, 1)] {
        a.on_connected().await;
        a.on_text(br#"{"event":"subscribe","arg":{"channel":"trades","instId":"ETH-USDT-SWAP"}}"#)
            .await
            .unwrap();
        let data = json!({"arg":{"channel":"trades","instId":SYMBOL},"data":[{"px":"100","sz":"10","ts":"1000","side":"buy","tradeId":id.to_string()}]});
        a.on_text(data.to_string().as_bytes()).await.unwrap();
        assert_eq!(a.on_disconnected("network").await.len(), expected);
        assert!(!a.is_ready());
    }
}
