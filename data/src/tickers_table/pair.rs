// DepthLens modification, 2026-12-31. Keep instrument IDs untouched.
pub(super) fn compact(input: &str) -> String {
    input
        .chars()
        .filter(|c| !matches!(c, '-' | '/' | '_' | ' '))
        .collect()
}

// Only strip delimited derivatives suffixes from perpetual symbols.
// The instrument sent to the venue is never changed.
pub(super) fn candidate(input: &str, is_perp: bool) -> String {
    let upper = input.to_uppercase();
    if is_perp && let Some(base) = derivative_base(&upper) {
        return compact(base);
    }
    compact(&upper)
}

fn derivative_base(text: &str) -> Option<&str> {
    ["SWAP", "PERP"].iter().find_map(|suffix| {
        text.strip_suffix(suffix)?
            .strip_suffix(['-', '_', '/', ' '])
    })
}

pub(super) fn query(input: &str) -> String {
    let upper = input.trim().to_uppercase();
    let text = upper
        .replace("比特币", "BTC")
        .replace("以太坊", "ETH")
        .replace("以太币", "ETH")
        .replace("泰达币", "USDT");
    if let Some(base) = derivative_base(&text)
        .or_else(|| text.strip_suffix("永续合约"))
        .or_else(|| text.strip_suffix("永续"))
    {
        return format!("{}P", compact(base));
    }
    let result = compact(&text);
    if result.is_empty() { upper } else { result }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pair_formats() {
        for s in ["eth/usdt", "ETH-USDT", "eth_usdt", "以太坊 泰达币"] {
            assert_eq!(query(s), "ETHUSDT");
        }
    }
    #[test]
    fn perpetual() {
        for s in ["ETH-USDT-SWAP", "以太坊/USDT永续", "ethusdt-perp"] {
            assert_eq!(query(s), "ETHUSDTP");
        }
    }
    #[test]
    fn spot_and_perp_are_distinct() {
        assert_ne!(query("BTC/USDT"), query("比特币USDT永续"));
    }
    #[test]
    fn okx_wire_id_matches_aliases() {
        let key = candidate("ETH-USDT-SWAP", true) + "P";
        for term in [
            "eth-usdt-swap",
            "ETH/USDT/PERP",
            "ETH_USDT_SWAP",
            "以太坊 泰达币 永续合约",
        ] {
            assert_eq!(query(term), key);
        }
    }
    #[test]
    fn names_containing_swap_are_preserved() {
        assert_eq!(candidate("SWAP-USDT-SWAP", true), "SWAPUSDT");
        assert_eq!(candidate("BTC-SWAP", false), "BTCSWAP");
        assert_eq!(candidate("1INCH-USDT-SWAP", true), "1INCHUSDT");
        assert_eq!(query("QUICKSWAP"), "QUICKSWAP");
    }
    #[test]
    fn keep_numbers() {
        assert_eq!(query("1000pepe-usdt"), "1000PEPEUSDT");
    }
    #[test]
    fn blank() {
        assert_eq!(query("  "), "");
        assert_eq!(query("-"), "-");
    }
}
