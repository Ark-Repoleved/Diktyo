//! 美國國家氣象局（NOAA NWS）：生效中的嚴重與極端氣象警報。
//! api.weather.gov 要求 User-Agent 帶聯絡方式，請設定 DIKTYO_USER_AGENT。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, Item, MapEvent, Payload};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

const URL: &str = "https://api.weather.gov/alerts/active?status=actual&message_type=alert&severity=Extreme,Severe";
const MAX_RECORDS: usize = 400;

pub struct Nws;

static META: SourceMeta = SourceMeta {
    id: "noaa_nws_alerts",
    name: "美國嚴重氣象警報",
    name_en: "US severe weather alerts",
    provider: "NOAA National Weather Service",
    domain: Domain::Natural,
    homepage: "https://www.weather.gov",
    interval_secs: 600,
    class: "government",
    requires_env: None,
};

/// 多邊形（或多重多邊形）外環頂點的平均，足夠拿來放地圖標記。
fn centroid(geom: &Value) -> Option<(f64, f64)> {
    let ring = match geom["type"].as_str()? {
        "Point" => {
            let c = &geom["coordinates"];
            return Some((c[1].as_f64()?, c[0].as_f64()?));
        }
        "Polygon" => geom["coordinates"][0].as_array()?,
        "MultiPolygon" => geom["coordinates"][0][0].as_array()?,
        _ => return None,
    };
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for pt in ring {
        if let (Some(x), Some(y)) = (pt[0].as_f64(), pt[1].as_f64()) {
            sx += x;
            sy += y;
            n += 1.0;
        }
    }
    (n > 0.0).then(|| (sy / n, sx / n))
}

fn ts(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Utc))
}

pub fn parse(v: &Value) -> Result<Payload> {
    let features = v["features"].as_array().ok_or_else(|| anyhow!("NWS 回應缺少 features"))?;
    let mut events = Vec::new();
    let mut items = Vec::new();
    for f in features {
        let p = &f["properties"];
        let Some(id) = p["id"].as_str() else { continue };
        // 地方性的美國氣象警報在全球總覽裡各降一級，避免單一國家的雷雨警報蓋過其他地區的重大事件
        let severity = match p["severity"].as_str() {
            Some("Extreme") => 3,
            Some("Severe") => 2,
            _ => 1,
        };
        let event = p["event"].as_str().unwrap_or("Weather alert");
        let area = p["areaDesc"].as_str().unwrap_or_default();
        let title = clip(&format!("{event} – {area}"), 180);
        let summary = p["headline"].as_str().map(|s| clip(s, 300));
        let time = ts(&p["sent"]).or_else(|| ts(&p["effective"]));
        let url = Some(format!("https://api.weather.gov/alerts/{id}"));
        let extra = json!({
            "urgency": p["urgency"], "certainty": p["certainty"],
            "expires": p["expires"], "sender": p["senderName"],
        });
        match centroid(&f["geometry"]) {
            Some((lat, lon)) => events.push(MapEvent {
                id: format!("nws-{id}"),
                source: META.id.into(),
                domain: Domain::Natural,
                kind: "weather".into(),
                title,
                description: summary,
                lat,
                lon,
                time,
                severity,
                url,
                magnitude: None,
                extra,
            }),
            // 以預報區（zone）發布的警報沒有幾何，只列在清單
            None => items.push(Item {
                id: format!("nws-{id}"),
                source: META.id.into(),
                domain: Domain::Natural,
                title,
                summary,
                url,
                time,
                severity,
                tags: vec![event.to_string()],
                extra,
            }),
        }
    }
    events.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.time.cmp(&a.time)));
    items.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.time.cmp(&a.time)));
    let total = events.len() + items.len();
    events.truncate(MAX_RECORDS);
    items.truncate(MAX_RECORDS);
    Ok(Payload { events, items, extra: json!({ "total_active": total }), ..Default::default() })
}

#[async_trait]
impl Source for Nws {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let text = http.get_text(URL, "application/geo+json").await?;
        parse(&serde_json::from_str(&text)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_by_geometry() {
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/nws.json")).unwrap();
        let p = parse(&v).unwrap();
        assert_eq!(p.events.len(), 1);
        assert_eq!(p.items.len(), 1);
        let e = &p.events[0];
        assert_eq!(e.severity, 3);
        assert!((e.lat - 35.5).abs() < 1e-9 && (e.lon + 97.5).abs() < 1e-9);
        assert_eq!(p.items[0].tags, vec!["Winter Storm Warning"]);
    }
}
