//! UCDP（瑞典烏普薩拉大學衝突資料計畫）：每月發布的 GED Candidate 武裝衝突事件。
//! 需要向 UCDP 申請免費的存取權杖，放在環境變數 UCDP_ACCESS_TOKEN。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, MapEvent, Payload};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, Utc};
use serde_json::{json, Value};

const BASE: &str = "https://ucdpapi.pcr.uu.se/api/gedevents";
pub const ENV: &str = "UCDP_ACCESS_TOKEN";
const PAGE_SIZE: usize = 1000;
const MAX_PAGES: u64 = 12;
const MAX_EVENTS: usize = 1500;

pub struct Ucdp;

static META: SourceMeta = SourceMeta {
    id: "ucdp_events",
    name: "武裝衝突事件（最新月度候選版）",
    name_en: "Armed conflict events (latest monthly release)",
    provider: "Uppsala Conflict Data Program",
    domain: Domain::Security,
    homepage: "https://ucdp.uu.se",
    interval_secs: 86_400,
    class: "academic",
    requires_env: Some(ENV),
};

/// 月度候選版的版本號為「年末兩碼.0.月」，例如 26.0.11。由新到舊列出要試的版本。
pub fn candidate_versions(today: NaiveDate) -> Vec<String> {
    (-1..=4)
        .map(|back: i32| {
            let months = today.year() * 12 + today.month0() as i32 - back;
            format!("{}.0.{}", months.div_euclid(12) - 2000, months.rem_euclid(12) + 1)
        })
        .collect()
}

fn num(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0)
}

fn ts(v: &Value) -> Option<DateTime<Utc>> {
    let s = v.as_str()?;
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .ok()
        .or_else(|| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok().map(|n| n.and_utc()))
        .or_else(|| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()?.and_hms_opt(0, 0, 0).map(|n| n.and_utc()))
}

pub fn severity(deaths: f64) -> u8 {
    if deaths >= 100.0 {
        4
    } else if deaths >= 25.0 {
        3
    } else if deaths >= 5.0 {
        2
    } else {
        1
    }
}

pub fn parse_events(rows: &[Value], version: &str) -> Vec<MapEvent> {
    let mut out: Vec<MapEvent> = rows
        .iter()
        .filter_map(|e| {
            let id = match &e["id"] {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.clone(),
                _ => return None,
            };
            let (lat, lon) = (num(&e["latitude"]), num(&e["longitude"]));
            // 沒有座標的事件（0,0）無法上地圖
            if (lat == 0.0 && lon == 0.0) || !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                return None;
            }
            let deaths = num(&e["best"]);
            let violence = e["type_of_violence"].as_i64().or_else(|| e["type_of_violence"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
            let kind_label = match violence {
                1 => "State-based conflict",
                2 => "Non-state conflict",
                3 => "One-sided violence",
                _ => "Unclassified",
            };
            let (a, b) = (e["side_a"].as_str().unwrap_or("?"), e["side_b"].as_str().unwrap_or("?"));
            let country = e["country"].as_str().unwrap_or("");
            Some(MapEvent {
                id: format!("ucdp-{id}"),
                source: META.id.into(),
                domain: Domain::Security,
                kind: "conflict".into(),
                title: clip(&format!("{country}: {a} vs {b} ({deaths:.0} deaths, best estimate)"), 180),
                description: Some(clip(&format!("{kind_label} — {}", e["where_coordinates"].as_str().unwrap_or("")), 240)),
                lat,
                lon,
                time: ts(&e["date_start"]),
                severity: severity(deaths),
                url: Some("https://ucdp.uu.se/".into()),
                magnitude: Some(deaths),
                extra: json!({
                    "country": country, "side_a": a, "side_b": b, "violence": violence, "deaths": deaths,
                    "place": e["where_coordinates"], "deaths_low": e["low"], "deaths_high": e["high"],
                    "date_end": e["date_end"], "release": version,
                }),
            })
        })
        .collect();
    out.sort_by_key(|x| std::cmp::Reverse(x.time));
    out.truncate(MAX_EVENTS);
    out
}

async fn page(http: &Http, token: &str, version: &str, page: u64) -> Result<Value> {
    let url = format!("{BASE}/{version}?pagesize={PAGE_SIZE}&page={page}");
    let text = http
        .get_with(&url, "application/json", &[("x-ucdp-access-token", token)], 64 * 1024 * 1024)
        .await?
        .ok_or_else(|| anyhow!("UCDP 回應沒有內容"))?;
    Ok(serde_json::from_str(&text)?)
}

#[async_trait]
impl Source for Ucdp {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let token = std::env::var(ENV).map(|t| t.trim().to_string()).unwrap_or_default();
        if token.is_empty() {
            bail!("未設定 {ENV}");
        }
        let mut last_err = None;
        // 尚未發布的月份會回 400/404 或空結果，往前一個月再試
        for version in candidate_versions(Utc::now().date_naive()) {
            let first = match page(http, &token, &version, 0).await {
                Ok(v) => v,
                Err(e) => {
                    let msg = e.to_string();
                    // 權杖無效時不必再試其他月份
                    if msg.contains("HTTP 401") || msg.contains("HTTP 403") {
                        bail!("UCDP 拒絕存取（{msg}）：請確認 {ENV} 是否正確");
                    }
                    last_err = Some(e);
                    continue;
                }
            };
            let mut rows = first["Result"].as_array().cloned().unwrap_or_default();
            if rows.is_empty() {
                continue;
            }
            let total_pages = first["TotalPages"].as_u64().unwrap_or(1).min(MAX_PAGES);
            for p in 1..total_pages {
                match page(http, &token, &version, p).await {
                    Ok(v) => rows.extend(v["Result"].as_array().cloned().unwrap_or_default()),
                    Err(e) => tracing::warn!("UCDP {version} 第 {p} 頁失敗：{e}"),
                }
            }
            let total = rows.len();
            let events = parse_events(&rows, &version);
            return Ok(Payload { events, extra: json!({ "release": version, "rows_in_release": total }), ..Default::default() });
        }
        Err(last_err.unwrap_or_else(|| anyhow!("近六個月都找不到已發布的 UCDP 月度候選版")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_roll_over_year_boundaries() {
        let v = candidate_versions(NaiveDate::from_ymd_opt(2026, 12, 17).unwrap());
        assert_eq!(v, vec!["27.0.1", "26.0.12", "26.0.11", "26.0.10", "26.0.9", "26.0.8"]);
        let v = candidate_versions(NaiveDate::from_ymd_opt(2027, 2, 1).unwrap());
        assert_eq!(v, vec!["27.0.3", "27.0.2", "27.0.1", "26.0.12", "26.0.11", "26.0.10"]);
    }

    #[test]
    fn maps_events() {
        let rows: Vec<Value> = serde_json::from_str(
            r#"[{"id":501,"type_of_violence":1,"side_a":"Government of X","side_b":"Group Y","country":"X","where_coordinates":"Town Z","latitude":12.5,"longitude":44.1,"date_start":"2026-11-03T00:00:00","date_end":"2026-11-03T00:00:00","best":30,"low":20,"high":45},
                {"id":"502","type_of_violence":"3","side_a":"A","side_b":"Civilians","country":"Q","latitude":"1.5","longitude":"2.5","date_start":"2026-11-20","best":"2"},
                {"id":503,"latitude":0,"longitude":0,"best":9}]"#,
        )
        .unwrap();
        let ev = parse_events(&rows, "26.0.11");
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].id, "ucdp-502");
        assert_eq!(ev[0].severity, 1);
        assert_eq!(ev[1].severity, 3);
        assert_eq!(ev[1].title, "X: Government of X vs Group Y (30 deaths, best estimate)");
        assert_eq!(ev[1].extra["violence"], 1);
        assert_eq!(ev[0].extra["violence"], 3);
        assert_eq!(ev[1].time.unwrap().to_rfc3339(), "2026-11-03T00:00:00+00:00");
    }
}
