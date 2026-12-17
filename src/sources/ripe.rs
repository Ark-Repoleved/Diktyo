//! RIPE NCC RIPEstat：觀察名單內各國在全球路由表中可見的 IPv4 前綴數。
//! 前綴數相對近期基準明顯下降，通常代表該國對外連線中斷，可與 IODA 互相印證。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{Domain, Item, Payload};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use chrono::{Duration, Utc};
use serde_json::{json, Value};

const BASE: &str = "https://stat.ripe.net/data/country-routing-stats/data.json";
const WINDOW_DAYS: i64 = 7;
/// 低於基準這個比例才列出
const FLAG_BELOW: f64 = 0.95;
const MIN_POINTS: usize = 6;

pub struct RipeRouting;

static META: SourceMeta = SourceMeta {
    id: "ripe_routing",
    name: "各國路由可見度（近 7 日）",
    name_en: "Routing visibility by country (past 7 days)",
    provider: "RIPE NCC (RIPEstat)",
    domain: Domain::Cyber,
    homepage: "https://stat.ripe.net",
    interval_secs: 3600,
    class: "nonprofit",
    requires_env: None,
};

/// 衝突、易斷網或地緣風險較高的國家，另加臺灣。名稱用英文，介面會依語言自行翻譯。
pub const WATCHLIST: [(&str, &str); 36] = [
    ("AF", "Afghanistan"), ("AM", "Armenia"), ("AZ", "Azerbaijan"), ("BD", "Bangladesh"), ("BY", "Belarus"), ("CD", "DR Congo"),
    ("CU", "Cuba"), ("EG", "Egypt"), ("ET", "Ethiopia"), ("HT", "Haiti"), ("IL", "Israel"), ("IQ", "Iraq"),
    ("IR", "Iran"), ("KZ", "Kazakhstan"), ("LB", "Lebanon"), ("LY", "Libya"), ("ML", "Mali"), ("MM", "Myanmar"),
    ("NE", "Niger"), ("NG", "Nigeria"), ("PK", "Pakistan"), ("PS", "Palestine"), ("RU", "Russia"), ("SD", "Sudan"),
    ("SO", "Somalia"), ("SS", "South Sudan"), ("SY", "Syria"), ("TD", "Chad"), ("TJ", "Tajikistan"), ("TM", "Turkmenistan"),
    ("TR", "Türkiye"), ("TW", "Taiwan"), ("UA", "Ukraine"), ("VE", "Venezuela"), ("YE", "Yemen"), ("ZW", "Zimbabwe"),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub latest: f64,
    pub baseline: f64,
    pub points: usize,
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// 取時間序列中 `v4_prefixes_ris`（RIS 路由收集器看到的前綴數）的最新值與其餘各點的中位數。
pub fn parse(v: &Value) -> Result<Reading> {
    let stats = v["data"]["stats"].as_array().ok_or_else(|| anyhow!("RIPEstat 回應缺少 data.stats"))?;
    let mut series: Vec<(String, f64)> = stats
        .iter()
        .filter_map(|s| {
            let n = s["v4_prefixes_ris"].as_f64()?;
            let t = s["timeline"][0]["starttime"].as_str().or(s["stats_date"].as_str()).unwrap_or("").to_string();
            Some((t, n))
        })
        .collect();
    if series.len() < MIN_POINTS {
        bail!("資料點不足（{} 個）", series.len());
    }
    series.sort_by(|a, b| a.0.cmp(&b.0));
    let latest = series.last().unwrap().1;
    let mut rest: Vec<f64> = series[..series.len() - 1].iter().map(|p| p.1).collect();
    let baseline = median(&mut rest);
    if baseline <= 0.0 {
        bail!("基準為零，無法比較");
    }
    Ok(Reading { latest, baseline, points: series.len() })
}

pub fn to_item(code: &str, name: &str, r: &Reading, now: chrono::DateTime<Utc>) -> Option<Item> {
    let ratio = r.latest / r.baseline;
    if ratio >= FLAG_BELOW {
        return None;
    }
    let drop = (1.0 - ratio) * 100.0;
    Some(Item {
        id: format!("ripe-{code}"),
        source: META.id.into(),
        domain: Domain::Cyber,
        title: format!("{name}: visible IPv4 prefixes {drop:.0}% below baseline"),
        summary: Some(format!("{:.0} now vs {:.0} median over the past {WINDOW_DAYS} days", r.latest, r.baseline)),
        url: Some(format!("https://stat.ripe.net/app/launchpad/S1_{code}")),
        time: Some(now),
        severity: if drop >= 50.0 { 4 } else if drop >= 20.0 { 3 } else if drop >= 10.0 { 2 } else { 1 },
        tags: vec![code.to_string()],
        extra: json!({ "country": code, "latest": r.latest, "baseline": r.baseline, "ratio": ratio, "drop_pct": (drop * 10.0).round() / 10.0 }),
    })
}

#[async_trait]
impl Source for RipeRouting {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let now = Utc::now();
        let start = (now - Duration::days(WINDOW_DAYS)).format("%Y-%m-%dT%H:00").to_string();
        // RIPEstat 要求附上 sourceapp，並限制同時連線數；這裡一次最多 4 個
        let mut results: Vec<(&str, &str, Result<Reading>)> = Vec::new();
        for chunk in WATCHLIST.chunks(4) {
            let urls: Vec<String> =
                chunk.iter().map(|(code, _)| format!("{BASE}?resource={code}&starttime={start}&sourceapp=diktyo")).collect();
            let fetched = futures::future::join_all(urls.iter().map(|u| http.get_json(u))).await;
            for ((code, name), r) in chunk.iter().zip(fetched) {
                results.push((*code, *name, r.and_then(|v| parse(&v))));
            }
        }
        let mut items = Vec::new();
        let mut table = Vec::new();
        let mut failed = Vec::new();
        for (code, name, r) in results {
            match r {
                Ok(reading) => {
                    table.push(json!({ "country": code, "name": name, "latest": reading.latest, "baseline": reading.baseline }));
                    items.extend(to_item(code, name, &reading, now));
                }
                Err(e) => failed.push(format!("{code}: {e}")),
            }
        }
        if table.is_empty() {
            bail!("RIPEstat 所有國家都抓取失敗：{}", failed.into_iter().take(3).collect::<Vec<_>>().join("；"));
        }
        items.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.id.cmp(&b.id)));
        Ok(Payload { items, extra: json!({ "checked": table, "failed": failed }), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(values: &[f64]) -> Value {
        let stats: Vec<Value> = values
            .iter()
            .enumerate()
            .map(|(i, n)| json!({ "v4_prefixes_ris": n, "asns_ris": 10, "timeline": [{ "starttime": format!("2026-12-{:02}T00:00:00", i + 1) }] }))
            .collect();
        json!({ "data": { "stats": stats, "resource": "IR" }, "status": "ok" })
    }

    #[test]
    fn flags_drop_against_median() {
        let r = parse(&sample(&[1000.0, 1010.0, 990.0, 1000.0, 1005.0, 995.0, 400.0])).unwrap();
        assert_eq!((r.latest, r.baseline), (400.0, 1000.0));
        let item = to_item("IR", "Iran", &r, Utc::now()).unwrap();
        assert_eq!(item.severity, 4);
        assert_eq!(item.title, "Iran: visible IPv4 prefixes 60% below baseline");
        assert_eq!(item.extra["drop_pct"], 60.0);
    }

    #[test]
    fn normal_is_not_flagged_and_short_series_errors() {
        let r = parse(&sample(&[1000.0, 1010.0, 990.0, 1000.0, 1005.0, 995.0, 998.0])).unwrap();
        assert!(to_item("TW", "Taiwan", &r, Utc::now()).is_none());
        assert!(parse(&sample(&[1.0, 2.0])).is_err());
    }
}
