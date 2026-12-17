//! IODA（喬治亞理工學院 Internet Outage Detection and Analysis）：近 24 小時各國網路中斷摘要。
//! 這是學術機構而非政府來源，但長期穩定且不需金鑰；Cloudflare Radar 需要權杖，故未採用。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{Domain, Item, Payload};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

const BASE: &str = "https://api.ioda.inetintel.cc.gatech.edu/v2";
const MAX_ITEMS: usize = 40;

pub struct Ioda;

static META: SourceMeta = SourceMeta {
    id: "ioda_outages",
    name: "各國網路中斷（近 24 小時）",
    name_en: "Internet outages by country (past 24 hours)",
    provider: "IODA, Georgia Institute of Technology",
    domain: Domain::Cyber,
    homepage: "https://ioda.inetintel.cc.gatech.edu",
    interval_secs: 1800,
    class: "academic",
    requires_env: None,
};

pub fn parse(v: &Value, now: DateTime<Utc>) -> Result<Payload> {
    let list = v["data"].as_array().ok_or_else(|| anyhow!("IODA 回應缺少 data"))?;
    let mut rows: Vec<(f64, Item)> = list
        .iter()
        .filter_map(|x| {
            let code = x["entity"]["code"].as_str()?;
            let name = x["entity"]["name"].as_str().unwrap_or(code);
            let score = x["scores"]["overall"].as_f64().unwrap_or(0.0);
            if score <= 0.0 {
                return None;
            }
            let events = x["event_cnt"].as_u64().unwrap_or(0);
            Some((
                score,
                Item {
                    id: format!("ioda-{code}"),
                    source: META.id.into(),
                    domain: Domain::Cyber,
                    title: format!("{name}: {events} connectivity anomalies detected"),
                    summary: Some(format!("IODA outage score {score:.0} (higher means further below normal)")),
                    url: Some(format!("https://ioda.inetintel.cc.gatech.edu/country/{code}")),
                    time: Some(now),
                    severity: 1,
                    tags: vec![code.to_string()],
                    extra: json!({ "country": code, "name": name, "score": score, "event_count": events, "scores": x["scores"] }),
                },
            ))
        })
        .collect();
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    // 分數沒有固定量尺，嚴重度依當期排名給：前 3 名警戒、其餘注意
    let items = rows
        .into_iter()
        .take(MAX_ITEMS)
        .enumerate()
        .map(|(i, (_, mut it))| {
            it.severity = if i < 3 { 2 } else { 1 };
            it
        })
        .collect();
    Ok(Payload { items, ..Default::default() })
}

#[async_trait]
impl Source for Ioda {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let now = Utc::now();
        let url = format!(
            "{BASE}/outages/summary?from={}&until={}&entityType=country&limit=100",
            (now - Duration::hours(24)).timestamp(),
            now.timestamp()
        );
        parse(&http.get_json(&url).await?, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_by_score() {
        let v: Value = serde_json::from_str(
            r#"{"type":"outages.summary","data":[
              {"scores":{"overall":1200.5,"bgp":200.0},"entity":{"code":"IQ","name":"Iraq","type":"country"},"event_cnt":3},
              {"scores":{"overall":98000.0},"entity":{"code":"IR","name":"Iran","type":"country"},"event_cnt":7},
              {"scores":{"overall":0},"entity":{"code":"XX","name":"None","type":"country"},"event_cnt":0}]}"#,
        )
        .unwrap();
        let p = parse(&v, Utc::now()).unwrap();
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[0].id, "ioda-IR");
        assert_eq!(p.items[0].severity, 2);
        assert!(p.items[0].title.contains("7 connectivity anomalies"));
        assert_eq!(p.items[0].extra["event_count"], 7);
    }
}
