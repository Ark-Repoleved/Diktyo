//! 史密森尼學會全球火山計畫（與美國地質調查所合編）：每週火山活動報告。

use super::feed::parse_feed;
use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, Item, MapEvent, Payload};
use anyhow::{bail, Result};
use async_trait::async_trait;
use serde_json::json;

const URL: &str = "https://volcano.si.edu/news/WeeklyVolcanoRSS.xml";

pub struct Gvp;

static META: SourceMeta = SourceMeta {
    id: "smithsonian_gvp",
    name: "每週火山活動報告",
    name_en: "Weekly volcanic activity report",
    provider: "Smithsonian Institution Global Volcanism Program / USGS",
    domain: Domain::Natural,
    homepage: "https://volcano.si.edu/reports_weekly.cfm",
    interval_secs: 21_600,
    class: "government",
    requires_env: None,
};

pub fn parse(xml: &str) -> Result<Payload> {
    let entries = parse_feed(xml)?;
    if entries.is_empty() {
        bail!("火山週報 feed 沒有任何項目");
    }
    let mut events = Vec::new();
    let mut items = Vec::new();
    for e in entries {
        // 週報把火山分成「新活動／騷動」與「持續活動」兩類
        let is_new = e.title.to_lowercase().contains("new");
        let name = e.title.split(" - ").next().unwrap_or(&e.title).trim().to_string();
        let severity = if is_new { 2 } else { 1 };
        let id = format!("gvp-{}", if e.id.is_empty() { name.clone() } else { e.id.clone() });
        let url = (!e.link.is_empty()).then(|| e.link.clone());
        let tag = if is_new { "volcano:new" } else { "volcano:ongoing" };
        match e.point {
            Some((lat, lon)) => events.push(MapEvent {
                id,
                source: META.id.into(),
                domain: Domain::Natural,
                kind: "volcano".into(),
                title: clip(&e.title, 160),
                description: (!e.summary.is_empty()).then(|| clip(&e.summary, 300)),
                lat,
                lon,
                time: e.time,
                severity,
                url,
                magnitude: None,
                extra: json!({ "volcano": name, "status": tag }),
            }),
            // feed 沒附座標的項目只列在清單
            None => items.push(Item {
                id,
                source: META.id.into(),
                domain: Domain::Natural,
                title: clip(&e.title, 160),
                summary: (!e.summary.is_empty()).then(|| clip(&e.summary, 300)),
                url,
                time: e.time,
                severity,
                tags: vec![tag.to_string()],
                extra: json!({ "volcano": name }),
            }),
        }
    }
    events.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.title.cmp(&b.title)));
    Ok(Payload { events, items, ..Default::default() })
}

#[async_trait]
impl Source for Gvp {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        parse(&http.get_text(URL, "application/rss+xml, application/xml, text/xml").await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_georss_point() {
        let xml = r#"<?xml version="1.0"?><rss version="2.0" xmlns:georss="http://www.georss.org/georss"><channel>
          <item><title>Etna (Italy) - Report for 9 December-15 December 2026 - Ongoing Activity</title>
            <link>https://volcano.si.edu/volcano.cfm?vn=211060</link><pubDate>Wed, 16 Dec 2026 20:00:00 GMT</pubDate>
            <description><![CDATA[<p>INGV reported continuing activity.</p>]]></description><georss:point>37.748 14.999</georss:point></item>
          <item><title>Kanlaon (Philippines) - Report for 9 December-15 December 2026 - New Activity/Unrest</title>
            <link>https://volcano.si.edu/volcano.cfm?vn=272020</link><georss:point>10.412 123.132</georss:point></item>
          <item><title>Unknown (Nowhere) - Report - Ongoing Activity</title><link>https://volcano.si.edu/x</link></item>
        </channel></rss>"#;
        let p = parse(xml).unwrap();
        assert_eq!(p.events.len(), 2);
        assert_eq!(p.events[0].extra["volcano"], "Kanlaon (Philippines)");
        assert_eq!(p.events[0].severity, 2);
        assert!((p.events[1].lat - 37.748).abs() < 1e-9 && (p.events[1].lon - 14.999).abs() < 1e-9);
        assert_eq!(p.items.len(), 1);
    }
}
