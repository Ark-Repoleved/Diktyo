//! 極簡的 RSS 2.0 / Atom 解析器，只取標題、連結、時間與摘要。

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct FeedEntry {
    pub title: String,
    pub link: String,
    pub time: Option<DateTime<Utc>>,
    pub summary: String,
    pub id: String,
    /// GeoRSS 的 `<georss:point>緯度 經度</georss:point>`
    pub point: Option<(f64, f64)>,
}

pub fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_rfc2822(s))
        .map(|d| d.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            // 有些來源用 "GMT"/"UTC" 以外的時區縮寫或缺秒數，退而求其次
            let cleaned = s.replace(" UTC", " +0000").replace(" UT", " +0000").replace(" Z", " +0000");
            DateTime::parse_from_rfc2822(&cleaned).map(|d| d.with_timezone(&Utc)).ok()
        })
}

pub fn strip_html(s: &str) -> String {
    static TAG: OnceLock<Regex> = OnceLock::new();
    static WS: OnceLock<Regex> = OnceLock::new();
    let tag = TAG.get_or_init(|| Regex::new(r"(?s)<[^>]*>").unwrap());
    let ws = WS.get_or_init(|| Regex::new(r"\s+").unwrap());
    let no_tags = tag.replace_all(s, " ");
    let decoded = decode_entities(&no_tags);
    ws.replace_all(&decoded, " ").trim().to_string()
}

pub fn decode_entities(s: &str) -> String {
    static NUM: OnceLock<Regex> = OnceLock::new();
    let num = NUM.get_or_init(|| Regex::new(r"&#(x?)([0-9a-fA-F]+);").unwrap());
    let s = num.replace_all(s, |c: &regex::Captures| {
        let radix = if c[1].is_empty() { 10 } else { 16 };
        u32::from_str_radix(&c[2], radix)
            .ok()
            .and_then(char::from_u32)
            .map(|ch| ch.to_string())
            .unwrap_or_default()
    });
    s.replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn child_text<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Option<String> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
        .map(|c| c.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn geo_point(node: roxmltree::Node) -> Option<(f64, f64)> {
    let text = child_text(node, "point")?;
    let mut it = text.split_whitespace().filter_map(|t| t.parse::<f64>().ok());
    let (lat, lon) = (it.next()?, it.next()?);
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

pub fn parse_feed(xml: &str) -> Result<Vec<FeedEntry>> {
    // 去掉 BOM 與開頭雜訊
    let xml = xml.trim_start_matches('\u{feff}').trim_start();
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml, opts).map_err(|e| anyhow!("XML 解析失敗：{e}"))?;
    let mut out = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        match node.tag_name().name() {
            "item" => {
                let title = child_text(node, "title").unwrap_or_default();
                let link = child_text(node, "link").unwrap_or_default();
                let time = child_text(node, "pubDate")
                    .or_else(|| child_text(node, "date"))
                    .and_then(|d| parse_date(&d));
                let summary = child_text(node, "description").unwrap_or_default();
                let id = child_text(node, "guid").unwrap_or_else(|| link.clone());
                if !title.is_empty() {
                    out.push(FeedEntry { title: strip_html(&title), link, time, summary: strip_html(&summary), id, point: geo_point(node) });
                }
            }
            "entry" => {
                let title = child_text(node, "title").unwrap_or_default();
                let links: Vec<_> = node
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "link")
                    .collect();
                let link = links
                    .iter()
                    .find(|l| l.attribute("rel").map(|r| r == "alternate").unwrap_or(true))
                    .or(links.first())
                    .and_then(|l| l.attribute("href"))
                    .unwrap_or_default()
                    .to_string();
                let time = child_text(node, "updated")
                    .or_else(|| child_text(node, "published"))
                    .and_then(|d| parse_date(&d));
                let summary = child_text(node, "summary").or_else(|| child_text(node, "content")).unwrap_or_default();
                let id = child_text(node, "id").unwrap_or_else(|| link.clone());
                if !title.is_empty() {
                    out.push(FeedEntry { title: strip_html(&title), link, time, summary: strip_html(&summary), id, point: geo_point(node) });
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rss_and_atom() {
        let rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>t</title>
          <item><title><![CDATA[A &amp; B]]></title><link>https://x.test/a</link>
          <pubDate>Wed, 16 Dec 2026 08:00:00 GMT</pubDate><description>&lt;p&gt;Hi&lt;/p&gt;</description></item>
        </channel></rss>"#;
        let e = parse_feed(rss).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].title, "A & B");
        assert_eq!(e[0].summary, "Hi");
        assert_eq!(e[0].time.unwrap().to_rfc3339(), "2026-12-16T08:00:00+00:00");

        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><id>u:1</id><title>Japan</title>
          <link rel="alternate" href="https://x.test/j"/><updated>2026-12-01T10:00:00Z</updated>
          <summary type="html">Latest update: x</summary></entry></feed>"#;
        let e = parse_feed(atom).unwrap();
        assert_eq!(e[0].link, "https://x.test/j");
        assert_eq!(e[0].id, "u:1");
    }
}
