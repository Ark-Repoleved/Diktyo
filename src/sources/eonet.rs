//! NASA EONET v3：進行中的自然事件（野火、風暴、火山、海冰等）。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, MapEvent, Payload};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

const URL: &str = "https://eonet.gsfc.nasa.gov/api/v3/events?status=open&days=30";
/// 野火事件很多，只保留最近幾天仍有更新的。
const WILDFIRE_MAX_AGE_DAYS: i64 = 5;

pub struct Eonet;

static META: SourceMeta = SourceMeta {
    id: "nasa_eonet",
    name: "自然事件（野火、風暴、火山）",
    name_en: "Natural events (wildfires, storms, volcanoes)",
    provider: "NASA Earth Observatory Natural Event Tracker",
    domain: Domain::Natural,
    homepage: "https://eonet.gsfc.nasa.gov",
    interval_secs: 1800,
    class: "government",
    requires_env: None,
};

fn kind(category_id: &str) -> &'static str {
    match category_id {
        "wildfires" => "wildfire",
        "severeStorms" => "storm",
        "volcanoes" => "volcano",
        "seaLakeIce" => "ice",
        "floods" => "flood",
        "drought" => "drought",
        "dustHaze" => "dust",
        "landslides" => "landslide",
        "earthquakes" => "earthquake",
        "tempExtremes" => "temperature",
        "snow" => "snow",
        "waterColor" => "water",
        "manmade" => "manmade",
        _ => "other",
    }
}

pub fn parse(v: &Value, now: DateTime<Utc>) -> Result<Payload> {
    let list = v["events"].as_array().ok_or_else(|| anyhow!("EONET 回應缺少 events"))?;
    let mut events = Vec::new();
    for e in list {
        let cat_id = e["categories"][0]["id"].as_str().unwrap_or("other");
        let k = kind(cat_id);
        // 地震以 USGS 為準，避免重複
        if k == "earthquake" {
            continue;
        }
        let Some(geoms) = e["geometry"].as_array() else { continue };
        let Some(latest) = geoms.last() else { continue };
        if latest["type"].as_str() != Some("Point") {
            continue;
        }
        let (Some(lon), Some(lat)) = (latest["coordinates"][0].as_f64(), latest["coordinates"][1].as_f64()) else {
            continue;
        };
        let time = latest["date"].as_str().and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&Utc));
        if k == "wildfire" {
            if let Some(t) = time {
                if now - t > Duration::days(WILDFIRE_MAX_AGE_DAYS) {
                    continue;
                }
            }
        }
        let id = e["id"].as_str().unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let magnitude = latest["magnitudeValue"].as_f64();
        let severity = match k {
            "volcano" => 2,
            "storm" => match magnitude {
                // EONET 的風暴強度單位是節（kts）
                Some(kts) if kts >= 113.0 => 4,
                Some(kts) if kts >= 64.0 => 3,
                Some(_) => 2,
                None => 1,
            },
            _ => 1,
        };
        events.push(MapEvent {
            id: format!("eonet-{id}"),
            source: META.id.into(),
            domain: Domain::Natural,
            kind: k.into(),
            title: clip(e["title"].as_str().unwrap_or("Untitled event"), 160),
            description: e["description"].as_str().filter(|s| !s.is_empty()).map(|s| clip(s, 300)),
            lat,
            lon,
            time,
            severity,
            url: e["sources"][0]["url"].as_str().or(e["link"].as_str()).map(str::to_string),
            magnitude,
            extra: json!({
                "category": e["categories"][0]["title"],
                "magnitude_unit": latest["magnitudeUnit"],
                "observations": geoms.len(),
            }),
        });
    }
    events.sort_by_key(|a| std::cmp::Reverse(a.time));
    Ok(Payload { events, ..Default::default() })
}

#[async_trait]
impl Source for Eonet {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        parse(&http.get_json(URL).await?, Utc::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_filters() {
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/eonet.json")).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-12-17T00:00:00Z").unwrap().with_timezone(&Utc);
        let p = parse(&v, now).unwrap();
        // 舊野火、地震、多邊形事件都被濾掉
        let ids: Vec<_> = p.events.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["eonet-EONET_2", "eonet-EONET_1"]);
        let storm = &p.events[0];
        assert_eq!(storm.kind, "storm");
        assert_eq!(storm.severity, 3);
        // 取軌跡的最後一個點
        assert!((storm.lat - 18.5).abs() < 1e-9);
    }
}
