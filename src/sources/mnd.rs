//! 中華民國國防部：臺海周邊海、空域動態（英文版每日即時軍事動態）。
//! 國防部沒有提供 API，這裡解析公開網頁，版面改動時可能需要調整。

use super::feed::strip_html;
use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, Item, MapEvent, Payload};
use anyhow::{bail, Result};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use regex::Regex;
use serde_json::json;
use std::sync::OnceLock;

const LIST_URL: &str = "https://www.mnd.gov.tw/en/news/plaactlist";
const BASE: &str = "https://www.mnd.gov.tw";
const MAX_REPORTS: usize = 7;
/// 地圖標記放在臺灣海峽中段，僅為示意，並非事件實際位置。
const STRAIT: (f64, f64) = (24.3, 119.6);

pub struct TaiwanMnd;

static META: SourceMeta = SourceMeta {
    id: "taiwan_mnd",
    name: "臺海周邊共軍動態",
    name_en: "PLA activity around Taiwan",
    provider: "Ministry of National Defense, R.O.C. (Taiwan)",
    domain: Domain::Security,
    homepage: "https://www.mnd.gov.tw",
    interval_secs: 3600,
    class: "government",
    requires_env: None,
};

#[derive(Debug, Clone, PartialEq)]
pub struct ListRow {
    pub day: NaiveDate,
    pub url: String,
}

/// 從列表頁取出每日報告的連結與發布日（yyyy.mm.dd）。
pub fn parse_list(html: &str) -> Vec<ListRow> {
    static LINK: OnceLock<Regex> = OnceLock::new();
    static DATE: OnceLock<Regex> = OnceLock::new();
    let link = LINK.get_or_init(|| Regex::new(r#"(?i)href\s*=\s*["']([^"']*/News/PLAAct/\d+)["']"#).unwrap());
    let date = DATE.get_or_init(|| Regex::new(r"(\d{4})\.(\d{2})\.(\d{2})").unwrap());
    let matches: Vec<_> = link.captures_iter(html).collect();
    let mut rows: Vec<ListRow> = Vec::new();
    for (i, m) in matches.iter().enumerate() {
        let whole = m.get(0).unwrap();
        // 日期在同一個連結區塊內：往後找到下一個連結為止
        let end = matches.get(i + 1).map(|n| n.get(0).unwrap().start()).unwrap_or(html.len()).min(whole.end() + 1500);
        let Some(d) = date.captures(&html[whole.end()..end]) else { continue };
        let Some(day) = NaiveDate::from_ymd_opt(d[1].parse().unwrap_or(0), d[2].parse().unwrap_or(0), d[3].parse().unwrap_or(0)) else {
            continue;
        };
        let href = &m[1];
        let url = if href.starts_with("http") { href.to_string() } else { format!("{BASE}{href}") };
        if !url.starts_with("https://www.mnd.gov.tw/") || rows.iter().any(|r| r.url == url) {
            continue;
        }
        rows.push(ListRow { day, url });
    }
    rows.sort_by_key(|a| std::cmp::Reverse(a.day));
    rows
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counts {
    pub aircraft_sorties: Option<u32>,
    pub plan_ships: Option<u32>,
    pub official_ships: Option<u32>,
    /// 越過海峽中線或進入防空識別區的架次
    pub crossings: Option<u32>,
}

fn count(text: &str, pattern: &str, zero: &str) -> Option<u32> {
    if let Some(c) = Regex::new(pattern).unwrap().captures(text) {
        return c[1].parse().ok();
    }
    Regex::new(zero).unwrap().is_match(text).then_some(0)
}

/// 從報告內文（可含 HTML）取出國防部公布的數字。找不到的欄位維持 None，不猜測。
pub fn parse_counts(html: &str) -> Counts {
    let text = strip_html(html);
    Counts {
        aircraft_sorties: count(&text, r"(?i)(\d+)\s+sorties?\s+of\s+PLA\s+aircraft", r"(?i)\bno\s+PLA\s+aircraft\b"),
        plan_ships: count(&text, r"(?i)(\d+)\s+PLAN\s+(?:ships?|vessels?)", r"(?i)\bno\s+PLAN\s+(?:ships?|vessels?)\b"),
        official_ships: count(&text, r"(?i)(\d+)\s+official\s+ships?", r"(?i)\bno\s+official\s+ships?\b"),
        crossings: Regex::new(r"(?i)(\d+)\s+out\s+of\s+\d+\s+sorties?").unwrap().captures(&text).and_then(|c| c[1].parse().ok()),
    }
}

fn severity(c: &Counts) -> u8 {
    match c.aircraft_sorties {
        Some(n) if n >= 45 => 3,
        Some(n) if n >= 15 => 2,
        Some(_) => 1,
        None => 0,
    }
}

/// 報告統計至當日上午 6 時（UTC+8）。
fn report_time(day: NaiveDate) -> Option<DateTime<Utc>> {
    let local = day.and_hms_opt(6, 0, 0)?;
    chrono::FixedOffset::east_opt(8 * 3600)?.from_local_datetime(&local).single().map(|d| d.with_timezone(&Utc))
}

fn fmt(n: Option<u32>) -> String {
    n.map(|v| v.to_string()).unwrap_or_else(|| "n/a".into())
}

pub fn build(reports: Vec<(ListRow, Counts)>) -> Payload {
    let mut items = Vec::new();
    let mut events = Vec::new();
    for (i, (row, c)) in reports.iter().enumerate() {
        let title = format!(
            "{}: {} PLA aircraft sorties, {} PLAN vessels, {} official ships",
            row.day.format("%Y-%m-%d"),
            fmt(c.aircraft_sorties),
            fmt(c.plan_ships),
            fmt(c.official_ships)
        );
        let summary = c.crossings.map(|n| format!("{n} sorties crossed the median line or entered the ADIZ"));
        let extra = json!({
            "aircraft_sorties": c.aircraft_sorties, "plan_ships": c.plan_ships,
            "official_ships": c.official_ships, "crossings": c.crossings,
            "day": row.day.format("%Y-%m-%d").to_string(),
        });
        let sev = severity(c);
        if i == 0 {
            events.push(MapEvent {
                id: format!("mnd-{}", row.day),
                source: META.id.into(),
                domain: Domain::Security,
                kind: "military".into(),
                title: clip(&title, 160),
                description: summary.clone(),
                lat: STRAIT.0,
                lon: STRAIT.1,
                time: report_time(row.day),
                severity: sev,
                url: Some(row.url.clone()),
                magnitude: c.aircraft_sorties.map(f64::from),
                extra: extra.clone(),
            });
        }
        items.push(Item {
            id: format!("mnd-{}", row.day),
            source: META.id.into(),
            domain: Domain::Security,
            title,
            summary,
            url: Some(row.url.clone()),
            time: report_time(row.day),
            severity: sev,
            tags: vec!["taiwan-strait".into()],
            extra,
        });
    }
    Payload { events, items, ..Default::default() }
}

#[async_trait]
impl Source for TaiwanMnd {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let rows = parse_list(&http.get_text(LIST_URL, "text/html").await?);
        if rows.is_empty() {
            bail!("國防部列表頁找不到任何報告連結（版面可能已變更）");
        }
        let mut reports = Vec::new();
        for row in rows.into_iter().take(MAX_REPORTS) {
            // 逐一抓取並稍作間隔，避免對機關網站造成負擔
            match http.get_text(&row.url, "text/html").await {
                Ok(html) => {
                    let c = parse_counts(&html);
                    if c != Counts::default() {
                        reports.push((row, c));
                    }
                }
                Err(e) => tracing::warn!("國防部報告 {} 抓取失敗：{e}", row.url),
            }
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        }
        if reports.is_empty() {
            bail!("國防部報告內文解析不到任何數字（版面可能已變更）");
        }
        Ok(build(reports))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_and_counts() {
        let html = r#"<ul><li><a href="/en/News/PLAAct/163001" title="x"><div class="date">2026.12.17</div><h3>PLA activities</h3></a></li>
          <li><a href='https://www.mnd.gov.tw/en/News/PLAAct/163000'><h5 class="date">2026.12.16</h5></a></li>
          <li><a href="/en/News/Other/1"><div class="date">2026.12.15</div></a></li></ul>"#;
        let rows = parse_list(html);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].url, "https://www.mnd.gov.tw/en/News/PLAAct/163001");
        assert_eq!(rows[1].day, NaiveDate::from_ymd_opt(2026, 12, 16).unwrap());

        let body = "<div class='maincontent'><p>12 sorties of PLA aircraft, 7 PLAN vessels and 1 official ship operating around Taiwan were detected up until 6 a.m. (UTC+8) today. 9 out of 12 sorties crossed the median line and entered Taiwan's northern and southwestern ADIZ.</p></div>";
        let c = parse_counts(body);
        assert_eq!(c, Counts { aircraft_sorties: Some(12), plan_ships: Some(7), official_ships: Some(1), crossings: Some(9) });

        let none = parse_counts("No PLA aircraft and 5 PLAN ships operating around Taiwan were detected.");
        assert_eq!(none.aircraft_sorties, Some(0));
        assert_eq!(none.official_ships, None);

        let p = build(vec![(rows[0].clone(), c)]);
        assert_eq!(p.events.len(), 1);
        assert_eq!(p.events[0].time.unwrap().to_rfc3339(), "2026-12-16T22:00:00+00:00");
        assert!(p.items[0].title.contains("12 PLA aircraft sorties"));
        assert_eq!(p.items[0].extra["crossings"], 9);
    }
}
