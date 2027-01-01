use mofid_core::SymbolInfo;
use reqwest::{header, Client};
use serde_json::Value;
use std::time::Duration;

const CDN_BASE: &str = "https://cdn.tsetmc.com";
const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub struct TsetmcClient {
    client: Client,
}

impl Default for TsetmcClient {
    fn default() -> Self {
        Self::new()
    }
}

impl TsetmcClient {
    pub fn new() -> Self {
        let client = Client::builder()
            .user_agent(UA)
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(8))
            .build()
            .expect("tsetmc http client");
        Self { client }
    }

    async fn get_json(&self, url: &str) -> Option<Value> {
        let resp = self
            .client
            .get(url)
            .header(header::ACCEPT, "application/json, text/plain, */*")
            .header(header::REFERER, "https://cdn.tsetmc.com/")
            .header(header::ORIGIN, "https://cdn.tsetmc.com")
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json::<Value>().await.ok()
    }

    /// Fetches the complete Iranian TSE/IFB market watch (~1,000+ symbols with live prices & limits).
    pub async fn fetch_market_watch(&self) -> Vec<SymbolInfo> {
        let url = format!(
            "{CDN_BASE}/api/ClosingPrice/GetMarketWatch?market=0&industrialGroup=&paperTypes%5B0%5D=1&paperTypes%5B1%5D=2&paperTypes%5B2%5D=3&paperTypes%5B3%5D=4&paperTypes%5B4%5D=5&paperTypes%5B5%5D=6&paperTypes%5B6%5D=7&paperTypes%5B7%5D=8&paperTypes%5B8%5D=9&showTraded=false&withBestLimits=false&hEven=0&RefID=0"
        );
        let Some(val) = self.get_json(&url).await else {
            return Vec::new();
        };
        let Some(arr) = val.get("marketwatch").and_then(Value::as_array) else {
            return Vec::new();
        };
        arr.iter()
            .filter_map(|it| {
                let name = normalize_fa(&str_any(it, &["lva", "lVal18AFC"])?);
                if name.is_empty() {
                    return None;
                }
                let ins_code = str_any(it, &["insCode"]).filter(|s| s != "0");
                let isin = str_any(it, &["insID", "instrumentID", "cIsin"])
                    .or_else(|| ins_code.clone())?;
                let title = str_any(it, &["lvc", "lVal30"])
                    .map(|s| normalize_fa(&s))
                    .unwrap_or_else(|| name.clone());
                let last = i64_any(it, &["pdv", "pDrCotVal", "pcl", "pClosing"]);
                let high = i64_any(it, &["pmx", "psGelStaMax", "priceMax"]);
                let low = i64_any(it, &["pmn", "psGelStaMin", "priceMin"]);
                Some(SymbolInfo {
                    isin,
                    ins_code,
                    name,
                    title,
                    low_allowed_price: low,
                    high_allowed_price: high,
                    last_price: last,
                    min_buy_volume: 1,
                    max_buy_volume: i64_any(it, &["qTitMax"]).max(100_000),
                    state_code: "مجاز".into(),
                    source: "tsetmc_live".into(),
                })
            })
            .collect()
    }

    /// Searches all Iranian symbols live via TSETMC `GetInstrumentSearch`.
    pub async fn search_symbols(&self, query: &str) -> Vec<SymbolInfo> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let url = format!(
            "{CDN_BASE}/api/Instrument/GetInstrumentSearch/{}",
            percent_encode(q)
        );
        let Some(val) = self.get_json(&url).await else {
            return Vec::new();
        };
        let Some(arr) = val.get("instrumentSearch").and_then(Value::as_array) else {
            return Vec::new();
        };
        arr.iter()
            .take(40)
            .filter_map(|it| {
                let name = normalize_fa(&str_any(it, &["lva", "lVal18AFC"])?);
                if name.is_empty() {
                    return None;
                }
                let ins_code = str_any(it, &["insCode"]).filter(|s| s != "0");
                let isin = str_any(it, &["insID", "instrumentID", "cIsin"])
                    .or_else(|| ins_code.clone())?;
                let title = str_any(it, &["lvc", "lVal30"])
                    .map(|s| normalize_fa(&s))
                    .unwrap_or_else(|| name.clone());
                Some(SymbolInfo {
                    isin,
                    ins_code,
                    name,
                    title,
                    low_allowed_price: 0,
                    high_allowed_price: 0,
                    last_price: 0,
                    min_buy_volume: 1,
                    max_buy_volume: 100_000,
                    state_code: "مجاز".into(),
                    source: "tsetmc_live".into(),
                })
            })
            .collect()
    }

    /// Fetches exact live price, static threshold (floor/ceiling), max order volume, and state from TSETMC.
    pub async fn fetch_live_detail(
        &self,
        ins_code: &str,
        fallback_isin: &str,
        fallback_name: &str,
    ) -> Option<SymbolInfo> {
        let info_url = format!("{CDN_BASE}/api/Instrument/GetInstrumentInfo/{ins_code}");
        let close_url = format!("{CDN_BASE}/api/ClosingPrice/GetClosingPriceInfo/{ins_code}");
        let (info_opt, close_opt) = tokio::join!(self.get_json(&info_url), self.get_json(&close_url));

        let inst = info_opt
            .as_ref()
            .and_then(|v| v.get("instrumentInfo"))
            .filter(|v| v.is_object());
        let close = close_opt
            .as_ref()
            .and_then(|v| v.get("closingPriceInfo"))
            .filter(|v| v.is_object());

        if inst.is_none() && close.is_none() {
            return None;
        }

        let isin = inst
            .and_then(|i| str_any(i, &["instrumentID", "cIsin", "insID"]))
            .unwrap_or_else(|| fallback_isin.to_string());
        let name = inst
            .and_then(|i| str_any(i, &["lVal18AFC", "lva"]))
            .map(|s| normalize_fa(&s))
            .unwrap_or_else(|| fallback_name.to_string());
        let title = inst
            .and_then(|i| str_any(i, &["lVal30", "lvc"]))
            .map(|s| normalize_fa(&s))
            .unwrap_or_else(|| name.clone());

        let thresh = inst.and_then(|i| i.get("staticThreshold"));
        let high = thresh
            .map(|t| i64_any(t, &["psGelStaMax"]))
            .filter(|&v| v > 0)
            .or_else(|| close.map(|c| i64_any(c, &["priceMax"])).filter(|&v| v > 0))
            .unwrap_or(0);
        let low = thresh
            .map(|t| i64_any(t, &["psGelStaMin"]))
            .filter(|&v| v > 0)
            .or_else(|| close.map(|c| i64_any(c, &["priceMin"])).filter(|&v| v > 0))
            .unwrap_or(0);
        let last = close
            .map(|c| i64_any(c, &["pDrCotVal", "pClosing", "priceYesterday"]))
            .filter(|&v| v > 0)
            .unwrap_or(high);

        let max_vol = inst
            .map(|i| i64_any(i, &["qTitMax", "maxOrderVolume"]))
            .filter(|&v| v > 0)
            .unwrap_or(100_000);
        let min_vol = inst
            .map(|i| i64_any(i, &["qTitMin"]))
            .filter(|&v| v > 0)
            .unwrap_or(1);

        let state_code = inst
            .and_then(|i| i.get("instrumentState"))
            .and_then(|s| str_any(s, &["cEtavalTitle", "cEtaval"]))
            .or_else(|| close.and_then(|c| str_any(c, &["instrumentState"])))
            .unwrap_or_else(|| "مجاز".into());

        Some(SymbolInfo {
            isin,
            ins_code: Some(ins_code.to_string()),
            name,
            title,
            low_allowed_price: low,
            high_allowed_price: high,
            last_price: last,
            min_buy_volume: min_vol,
            max_buy_volume: max_vol,
            state_code,
            source: "tsetmc_live".into(),
        })
    }
}

fn str_any(obj: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(s) = v.as_str() {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            } else if let Some(n) = v.as_i64() {
                return Some(n.to_string());
            } else if let Some(u) = v.as_u64() {
                return Some(u.to_string());
            }
        }
    }
    None
}

fn i64_any(obj: &Value, keys: &[&str]) -> i64 {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(n) = v.as_i64() {
                return n;
            }
            if let Some(f) = v.as_f64() {
                if f.is_finite() {
                    return f.round() as i64;
                }
            }
            if let Some(s) = v.as_str() {
                if let Ok(f) = s.trim().parse::<f64>() {
                    if f.is_finite() {
                        return f.round() as i64;
                    }
                }
            }
        }
    }
    0
}

pub fn normalize_fa(s: &str) -> String {
    s.replace('ي', "ی")
        .replace('ك', "ک")
        .replace('\u{200c}', " ")
        .trim()
        .to_string()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::new();
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
