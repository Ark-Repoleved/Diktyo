//! GDACS（聯合國與歐盟執委會合辦的全球災害警報協調系統）：橙色與紅色警報。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, MapEvent, Payload};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashSet;

const MAP_URL: &str = "https://www.gdacs.org/gdacsapi/api/events/geteventlist/MAP";
const SEARCH_URL: &str = "https://www.gdacs.org/gdacsapi/api/events/geteventlist/SEARCH";
/// MAP 端點一次只接受一種事件類型；火山與熱帶氣旋要走 SEARCH 端點。
const MAP_TYPES: [&str; 4] = ["EQ", "FL", "DR", "WF"];
const SEARCH_TYPES: [&str; 2] = ["TC", "VO"];
const SEARCH_DAYS: i64 = 30;

pub struct Gdacs;

static META: SourceMeta = SourceMeta {
    id: "gdacs",
    name: "全球災害警報（橙／紅）",
    name_en: "Global disaster alerts (orange/red)",
    provider: "GDACS (UN OCHA / European Commission JRC)",
    domain: Domain::Natural,
    homepage: "https://www.gdacs.org",
    interval_secs: 900,
    class: "igo",
    requires_env: None,
};

fn kind(t: &str) -> &'static str {
    match t {
        "EQ" => "earthquake",
        "TC" => "cyclone",
        "FL" => "flood",
        "VO" => "volcano",
        "DR" => "drought",
        "WF" => "wildfire",
        "TS" => "tsunami",
        _ => "other",
    }
}

fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .ok()
        .or_else(|| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok().map(|n| n.and_utc()))
}

fn truthy(v: &Value) -> bool {
    v.as_bool().unwrap_or_else(|| v.as_str() == Some("true"))
}

/// 解析一個 FeatureCollection，把事件加進 `out`；綠色警報略過。
pub fn parse_into(v: &Value, seen: &mut HashSet<String>, out: &mut Vec<MapEvent>) -> Result<()> {
    let features = v["features"].as_array().ok_or_else(|| anyhow!("GDACS 回應缺少 features"))?;
    for f in features {
        if f["geometry"]["type"].as_str() != Some("Point") {
            continue;
        }
        let p = &f["properties"];
        let etype = p["eventtype"].as_str().unwrap_or_default();
        let eid = match &p["eventid"] {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => continue,
        };
        let key = format!("gdacs-{etype}-{eid}");
        if !seen.insert(key.clone()) {
            continue;
        }
        let severity = match p["alertlevel"].as_str() {
            Some("Red") => 4,
            Some("Orange") => 3,
            _ => continue,
        };
        // 熱帶氣旋只留仍在進行中的
        if etype == "TC" && !truthy(&p["iscurrent"]) {
            continue;
        }
        let c = &f["geometry"]["coordinates"];
        let (Some(lon), Some(lat)) = (c[0].as_f64(), c[1].as_f64()) else { continue };
        let name = p["name"].as_str().or(p["eventname"].as_str()).unwrap_or_default();
        let desc = p["description"].as_str().unwrap_or_default();
        let sev_text = p["severitydata"]["severitytext"].as_str().unwrap_or_default();
        let title = if name.is_empty() { desc } else { name };
        out.push(MapEvent {
            id: key,
            source: META.id.into(),
            domain: Domain::Natural,
            kind: kind(etype).into(),
            title: clip(title, 160),
            description: Some(clip(&[desc, sev_text].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" – "), 300)),
            lat,
            lon,
            time: p["fromdate"].as_str().and_then(parse_time),
            severity,
            url: p["url"]["report"].as_str().map(str::to_string),
            magnitude: p["severitydata"]["severity"].as_f64(),
            extra: json!({
                "alert_level": p["alertlevel"],
                "country": p["country"],
                "is_current": truthy(&p["iscurrent"]),
                "severity_unit": p["severitydata"]["severityunit"],
            }),
        });
    }
    Ok(())
}

#[async_trait]
impl Source for Gdacs {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let now = Utc::now();
        let from = (now - Duration::days(SEARCH_DAYS)).format("%Y-%m-%d");
        let to = now.format("%Y-%m-%d");
        let mut urls: Vec<(String, String)> =
            MAP_TYPES.iter().map(|t| (t.to_string(), format!("{MAP_URL}?eventtype={t}"))).collect();
        for t in SEARCH_TYPES {
            urls.push((
                t.to_string(),
                format!("{SEARCH_URL}?eventlist={t}&alertlevel=Orange;Red&fromDate={from}&toDate={to}&pageSize=100&pageNumber=1"),
            ));
        }
        let results = futures::future::join_all(urls.iter().map(|(_, u)| http.get_text_opt(u, "application/json"))).await;
        let mut seen = HashSet::new();
        let mut events = Vec::new();
        let mut failed = Vec::new();
        let mut ok = 0;
        for ((t, _), r) in urls.iter().zip(results) {
            let parsed = r.and_then(|body| match body {
                // SEARCH 在區間內沒有事件時回 204
                None => Ok(()),
                Some(text) if text.trim().is_empty() => Ok(()),
                Some(text) => parse_into(&serde_json::from_str::<Value>(&text)?, &mut seen, &mut events),
            });
            match parsed {
                Ok(()) => ok += 1,
                Err(e) => failed.push(format!("{t}: {e}")),
            }
        }
        if ok == 0 {
            bail!("GDACS 所有類型都抓取失敗：{}", failed.join("；"));
        }
        if !failed.is_empty() {
            tracing::warn!(source = META.id, "部分類型抓取失敗：{}", failed.join("；"));
        }
        events.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.time.cmp(&a.time)));
        Ok(Payload { events, extra: json!({ "failed_types": failed }), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_orange_and_red_only() {
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/gdacs.json")).unwrap();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        parse_into(&v, &mut seen, &mut out).unwrap();
        // 再解析一次不應重複
        parse_into(&v, &mut seen, &mut out).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, "gdacs-EQ-1500001");
        assert_eq!(out[0].severity, 4);
        assert_eq!(out[0].time.unwrap().to_rfc3339(), "2026-12-14T03:21:00+00:00");
        assert_eq!(out[1].kind, "flood");
        assert_eq!(out[1].severity, 3);
    }
}
