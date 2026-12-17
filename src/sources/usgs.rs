//! 美國地質調查所（USGS）：過去一週規模 4.5 以上地震。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{Domain, MapEvent, Payload};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};

const URL: &str = "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/4.5_week.geojson";

pub struct Usgs;

static META: SourceMeta = SourceMeta {
    id: "usgs_earthquakes",
    name: "地震（規模 4.5 以上，近 7 日）",
    name_en: "Earthquakes M4.5+ (past 7 days)",
    provider: "U.S. Geological Survey",
    domain: Domain::Natural,
    homepage: "https://earthquake.usgs.gov",
    interval_secs: 300,
    class: "government",
    requires_env: None,
};

pub fn severity(mag: f64, alert: Option<&str>) -> u8 {
    let by_mag = if mag >= 7.0 {
        4
    } else if mag >= 6.0 {
        3
    } else if mag >= 5.5 {
        2
    } else if mag >= 5.0 {
        1
    } else {
        0
    };
    // PAGER 警示色代表預估衝擊，取兩者較高者
    let by_alert = match alert {
        Some("red") => 4,
        Some("orange") => 3,
        Some("yellow") => 2,
        _ => 0,
    };
    by_mag.max(by_alert)
}

pub fn parse(v: &Value) -> Result<Payload> {
    let features = v["features"].as_array().ok_or_else(|| anyhow!("USGS 回應缺少 features"))?;
    let mut events = Vec::with_capacity(features.len());
    for f in features {
        let p = &f["properties"];
        let c = &f["geometry"]["coordinates"];
        let (Some(lon), Some(lat)) = (c[0].as_f64(), c[1].as_f64()) else { continue };
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            continue;
        }
        let mag = p["mag"].as_f64().unwrap_or(0.0);
        let place = p["place"].as_str().unwrap_or("Unknown location");
        let id = f["id"].as_str().unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        events.push(MapEvent {
            id: format!("usgs-{id}"),
            source: META.id.into(),
            domain: Domain::Natural,
            kind: "earthquake".into(),
            title: format!("M{mag:.1} – {place}"),
            description: None,
            lat,
            lon,
            time: p["time"].as_i64().and_then(|ms| Utc.timestamp_millis_opt(ms).single()),
            severity: severity(mag, p["alert"].as_str()),
            url: p["url"].as_str().map(str::to_string),
            magnitude: Some(mag),
            extra: json!({
                "depth_km": c[2].as_f64(),
                "tsunami": p["tsunami"].as_i64().unwrap_or(0) == 1,
                "pager_alert": p["alert"],
                "felt": p["felt"],
            }),
        });
    }
    events.sort_by_key(|a| std::cmp::Reverse(a.time));
    Ok(Payload { events, ..Default::default() })
}

#[async_trait]
impl Source for Usgs {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        parse(&http.get_json(URL).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_feature_collection() {
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/usgs.json")).unwrap();
        let p = parse(&v).unwrap();
        assert_eq!(p.events.len(), 2);
        let e = &p.events[0];
        assert_eq!(e.id, "usgs-us7000abcd");
        assert_eq!(e.severity, 3);
        assert!((e.lat - 23.9).abs() < 1e-9 && (e.lon - 121.6).abs() < 1e-9);
        assert_eq!(e.extra["depth_km"], 15.5);
        assert_eq!(p.events[1].severity, 0);
    }

    #[test]
    fn pager_alert_raises_severity() {
        assert_eq!(severity(5.2, Some("red")), 4);
        assert_eq!(severity(7.1, None), 4);
        assert_eq!(severity(4.6, None), 0);
    }
}
