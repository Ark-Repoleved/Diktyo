//! 各國外交部旅遊警示：美國國務院、英國 FCDO、澳洲 Smartraveller。
//! 等級統一為 4 請勿前往／3 重新考慮／2 提高警覺／1 一般／0 無等級資訊。

use super::feed::{parse_feed, FeedEntry};
use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, Item, Payload};
use anyhow::{bail, Result};
use async_trait::async_trait;
use regex::Regex;
use serde_json::json;
use std::sync::OnceLock;

const FEED_ACCEPT: &str = "application/rss+xml, application/atom+xml, application/xml, text/xml";

pub fn us_level(title: &str) -> u8 {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)Level\s*([1-4])").unwrap())
        .captures(title)
        .and_then(|c| c[1].parse().ok())
        .unwrap_or(0)
}

pub fn au_level(text: &str) -> u8 {
    let l = text.to_ascii_lowercase();
    if l.contains("do not travel") {
        4
    } else if l.contains("reconsider") {
        3
    } else if l.contains("high degree of caution") {
        2
    } else if l.contains("normal safety precautions") {
        1
    } else {
        0
    }
}

/// 從「Country - Level 3: Reconsider Travel」「Country Travel Advisory」這類標題取出國名。
pub fn country_from_title(title: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)\s*(?:[-–—]\s*Level\s*[1-4].*|Travel Advisory.*|travel advice.*)$").unwrap());
    re.replace(title, "").trim().to_string()
}

fn to_items(source: &'static str, issuer: &str, entries: Vec<FeedEntry>, level: impl Fn(&FeedEntry) -> u8, max: usize) -> Payload {
    let mut items: Vec<Item> = entries
        .into_iter()
        .map(|e| {
            let lv = level(&e);
            let country = country_from_title(&e.title);
            Item {
                id: format!("{source}-{}", if e.id.is_empty() { e.title.clone() } else { e.id.clone() }),
                source: source.into(),
                domain: Domain::Security,
                title: e.title.clone(),
                summary: (!e.summary.is_empty()).then(|| clip(&e.summary, 280)),
                url: (!e.link.is_empty()).then(|| e.link.clone()),
                time: e.time,
                severity: lv,
                tags: vec![issuer.to_string(), format!("level:{lv}")],
                extra: json!({ "country": country, "issuer": issuer, "level": lv }),
            }
        })
        .collect();
    items.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.time.cmp(&a.time)));
    items.truncate(max);
    Payload { items, ..Default::default() }
}

pub fn parse_us(xml: &str) -> Result<Payload> {
    let entries = parse_feed(xml)?;
    if entries.is_empty() {
        bail!("美國國務院旅遊警示 feed 沒有任何項目");
    }
    Ok(to_items(US_META.id, "US", entries, |e| us_level(&e.title), 300))
}

pub fn parse_uk(xml: &str) -> Result<Payload> {
    let entries = parse_feed(xml)?;
    if entries.is_empty() {
        bail!("英國 FCDO feed 沒有任何項目");
    }
    // Atom feed 只有「最近更新」，沒有等級欄位
    Ok(to_items(UK_META.id, "UK", entries, |_| 0, 80))
}

pub fn parse_au(xml: &str) -> Result<Payload> {
    let entries = parse_feed(xml)?;
    if entries.is_empty() {
        bail!("澳洲 Smartraveller feed 沒有任何項目");
    }
    Ok(to_items(AU_META.id, "AU", entries, |e| au_level(&format!("{} {}", e.title, e.summary)), 300))
}

pub struct UsState;
static US_META: SourceMeta = SourceMeta {
    id: "advisories_us",
    name: "美國國務院旅遊警示",
    name_en: "US State Department travel advisories",
    provider: "U.S. Department of State",
    domain: Domain::Security,
    homepage: "https://travel.state.gov",
    interval_secs: 3600,
    class: "government",
    requires_env: None,
};
#[async_trait]
impl Source for UsState {
    fn meta(&self) -> &SourceMeta {
        &US_META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        parse_us(&http.get_text("https://travel.state.gov/_res/rss/TAsTWs.xml", FEED_ACCEPT).await?)
    }
}

pub struct UkFcdo;
static UK_META: SourceMeta = SourceMeta {
    id: "advisories_uk",
    name: "英國外交部旅遊建議（最近更新）",
    name_en: "UK FCDO travel advice (recent updates)",
    provider: "UK Foreign, Commonwealth & Development Office",
    domain: Domain::Security,
    homepage: "https://www.gov.uk/foreign-travel-advice",
    interval_secs: 3600,
    class: "government",
    requires_env: None,
};
#[async_trait]
impl Source for UkFcdo {
    fn meta(&self) -> &SourceMeta {
        &UK_META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        parse_uk(&http.get_text("https://www.gov.uk/foreign-travel-advice.atom", FEED_ACCEPT).await?)
    }
}

pub struct AuSmartraveller;
static AU_META: SourceMeta = SourceMeta {
    id: "advisories_au",
    name: "澳洲外交貿易部旅遊警示",
    name_en: "Australian Smartraveller advisories",
    provider: "Australian Department of Foreign Affairs and Trade (Smartraveller)",
    domain: Domain::Security,
    homepage: "https://www.smartraveller.gov.au",
    interval_secs: 3600,
    class: "government",
    requires_env: None,
};
#[async_trait]
impl Source for AuSmartraveller {
    fn meta(&self) -> &SourceMeta {
        &AU_META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        parse_au(&http.get_text("https://www.smartraveller.gov.au/countries/documents/index.rss", FEED_ACCEPT).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn us_levels_and_sorting() {
        let xml = r#"<rss version="2.0"><channel>
          <item><title>Japan - Level 1: Exercise Normal Precautions</title><link>https://travel.state.gov/jp</link><pubDate>Mon, 14 Dec 2026 00:00:00 GMT</pubDate><guid>jp</guid></item>
          <item><title>Yemen - Level 4: Do Not Travel</title><link>https://travel.state.gov/ye</link><pubDate>Tue, 01 Dec 2026 00:00:00 GMT</pubDate><guid>ye</guid></item>
        </channel></rss>"#;
        let p = parse_us(xml).unwrap();
        assert_eq!(p.items[0].severity, 4);
        assert_eq!(p.items[0].extra["country"], "Yemen");
        assert_eq!(p.items[1].severity, 1);
        assert_eq!(p.items[0].tags, vec!["US", "level:4"]);
    }

    #[test]
    fn au_levels() {
        assert_eq!(au_level("We advise: Do not travel to X"), 4);
        assert_eq!(au_level("Reconsider your need to travel"), 3);
        assert_eq!(au_level("Exercise a high degree of caution"), 2);
        assert_eq!(au_level("Exercise normal safety precautions"), 1);
        assert_eq!(au_level("Updated"), 0);
    }
}
