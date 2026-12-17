//! 少數大型通訊社與公共媒體的頭條（只存標題、連結與時間，不存內文）。
//! 路透與美聯社沒有公開 RSS，沿用原專案的做法，透過 Google News 的 site: 查詢取得。

use super::feed::parse_feed;
use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, Item, Payload};
use anyhow::{bail, Result};
use async_trait::async_trait;
use chrono::{Duration, Utc};
use serde_json::json;
use std::collections::HashSet;

const PER_FEED: usize = 15;
const MAX_AGE_HOURS: i64 = 48;

pub struct Wires;

static META: SourceMeta = SourceMeta {
    id: "news_wires",
    name: "通訊社頭條",
    name_en: "Wire service headlines",
    provider: "Reuters / AP / BBC / DW / France 24 / UN News",
    domain: Domain::News,
    homepage: "",
    interval_secs: 600,
    class: "media",
    requires_env: None,
};

/// (發布者, feed 位址, 是否經由 Google News)
pub const FEEDS: [(&str, &str, bool); 6] = [
    ("Reuters", "https://news.google.com/rss/search?q=site%3Areuters.com%20world%20when%3A1d&hl=en-US&gl=US&ceid=US:en", true),
    ("AP", "https://news.google.com/rss/search?q=site%3Aapnews.com%20%22World%20News%22%20when%3A1d&hl=en-US&gl=US&ceid=US:en", true),
    ("BBC", "https://feeds.bbci.co.uk/news/world/rss.xml", false),
    ("DW", "https://rss.dw.com/xml/rss-en-all", false),
    ("France 24", "https://www.france24.com/en/rss", false),
    ("UN News", "https://news.un.org/feed/subscribe/en/news/all/rss.xml", false),
];

/// Google News 的標題尾端會附上「 - 發布者」，去掉它。
fn clean_title(title: &str, publisher: &str) -> String {
    let t = title.trim();
    for suffix in [format!(" - {publisher}"), " - AP News".to_string(), " - Reuters".to_string()] {
        if let Some(stripped) = t.strip_suffix(&suffix) {
            return stripped.trim().to_string();
        }
    }
    t.to_string()
}

pub fn parse_one(xml: &str, publisher: &str, via_google: bool, now: chrono::DateTime<Utc>) -> Result<Vec<Item>> {
    let cutoff = now - Duration::hours(MAX_AGE_HOURS);
    let mut entries = parse_feed(xml)?;
    entries.sort_by_key(|a| std::cmp::Reverse(a.time));
    Ok(entries
        .into_iter()
        .filter(|e| e.time.map(|t| t >= cutoff).unwrap_or(false) && !e.link.is_empty())
        .take(PER_FEED)
        .map(|e| Item {
            id: format!("news-{publisher}-{}", e.link),
            source: META.id.into(),
            domain: Domain::News,
            title: clip(&clean_title(&e.title, publisher), 200),
            summary: None,
            url: Some(e.link),
            time: e.time,
            severity: 0,
            tags: vec![publisher.to_string()],
            extra: json!({ "publisher": publisher, "via_google_news": via_google }),
        })
        .collect())
}

#[async_trait]
impl Source for Wires {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let accept = "application/rss+xml, application/atom+xml, application/xml, text/xml";
        let results = futures::future::join_all(FEEDS.iter().map(|(_, url, _)| http.get_text(url, accept))).await;
        let now = Utc::now();
        let mut items = Vec::new();
        let mut failed = Vec::new();
        let mut ok = 0;
        for ((publisher, _, via), r) in FEEDS.iter().zip(results) {
            match r.and_then(|xml| parse_one(&xml, publisher, *via, now)) {
                Ok(mut v) => {
                    ok += 1;
                    items.append(&mut v);
                }
                Err(e) => failed.push(format!("{publisher}: {e}")),
            }
        }
        if ok == 0 {
            bail!("所有新聞 feed 都抓取失敗：{}", failed.join("；"));
        }
        let mut seen = HashSet::new();
        items.retain(|i| seen.insert(i.title.to_lowercase()));
        items.sort_by_key(|a| std::cmp::Reverse(a.time));
        Ok(Payload { items, extra: json!({ "failed_feeds": failed }), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    #[test]
    fn filters_old_and_cleans_titles() {
        let xml = r#"<rss><channel>
          <item><title>Leaders meet in Geneva - Reuters</title><link>https://news.google.com/rss/articles/a</link><pubDate>Wed, 16 Dec 2026 20:00:00 GMT</pubDate></item>
          <item><title>Old story - Reuters</title><link>https://news.google.com/rss/articles/b</link><pubDate>Tue, 01 Dec 2026 20:00:00 GMT</pubDate></item>
          <item><title>No date</title><link>https://x.test/c</link></item>
        </channel></rss>"#;
        let now = DateTime::parse_from_rfc3339("2026-12-17T00:00:00Z").unwrap().with_timezone(&Utc);
        let items = parse_one(xml, "Reuters", true, now).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Leaders meet in Geneva");
        assert_eq!(items[0].tags, vec!["Reuters"]);
        assert!(items[0].summary.is_none());
    }
}
