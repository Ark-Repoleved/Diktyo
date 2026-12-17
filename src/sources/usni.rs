//! USNI News「Fleet and Marine Tracker」：美國海軍艦隊每週部署概況。
//! USNI（美國海軍學會）是民間非營利組織，不是政府機關；位置只精確到區域，每週更新一次。

use super::feed::strip_html;
use super::usni_regions::REGIONS;
use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, Item, MapEvent, Payload};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

const URL: &str = "https://news.usni.org/wp-json/wp/v2/posts?categories=4137&per_page=1";

pub struct UsniFleet;

static META: SourceMeta = SourceMeta {
    id: "usni_fleet",
    name: "美國海軍艦隊部署（每週，僅到區域）",
    name_en: "US Navy fleet deployments (weekly, region-level)",
    provider: "USNI News Fleet and Marine Tracker",
    domain: Domain::Security,
    homepage: "https://news.usni.org/category/fleet-tracker",
    interval_secs: 21_600,
    class: "nonprofit",
    requires_env: None,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Vessel {
    pub name: String,
    pub hull: String,
    pub kind: &'static str,
    pub region: String,
    pub coords: Option<(f64, f64)>,
    pub status: &'static str,
    pub group: String,
}

pub fn hull_kind(hull: &str) -> &'static str {
    const MAP: [(&str, &str); 22] = [
        ("CVN", "carrier"), ("CV", "carrier"), ("DDG", "destroyer"), ("CG", "destroyer"),
        ("LHD", "amphibious"), ("LHA", "amphibious"), ("LPD", "amphibious"), ("LSD", "amphibious"), ("LCC", "amphibious"),
        ("SSBN", "submarine"), ("SSGN", "submarine"), ("SSN", "submarine"),
        ("FFG", "frigate"), ("LCS", "frigate"), ("MCM", "patrol"), ("PC", "patrol"),
        ("ESB", "auxiliary"), ("ESD", "auxiliary"), ("AS", "auxiliary"), ("T-AGOS", "research"), ("T-AG", "research"), ("T-", "auxiliary"),
    ];
    let h = hull.trim().to_ascii_uppercase();
    MAP.iter().find(|(p, _)| h.starts_with(p)).map(|(_, k)| *k).unwrap_or("unknown")
}

fn status(text: &str) -> &'static str {
    let l = text.to_lowercase();
    if l.contains("deployed") || l.contains("deployment") {
        "deployed"
    } else if l.contains("underway") || l.contains("transiting") {
        "underway"
    } else if l.contains("homeport") || l.contains("in port") || l.contains("pierside") {
        "in-port"
    } else {
        "unknown"
    }
}

fn normalize_region(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)^(in the|in|the)\s+").unwrap());
    re.replace(s.trim(), "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 標題對不到已知區域時回傳 None；呼叫端不會替它編一個位置。
pub fn region_coords(region: &str) -> Option<(f64, f64)> {
    let lower = region.to_lowercase();
    if let Some((_, lat, lon)) = REGIONS.iter().find(|(k, _, _)| k.to_lowercase() == lower) {
        return Some((*lat, *lon));
    }
    let longest = |hay: &str| {
        REGIONS.iter().filter(|(k, _, _)| hay.contains(&k.to_lowercase())).max_by_key(|(k, _, _)| k.len()).map(|(k, lat, lon)| (*k, *lat, *lon))
    };
    let whole = longest(&lower);
    if let Some((k, lat, lon)) = whole {
        if k.contains(',') {
            return Some((lat, lon));
        }
    }
    // 「城市, 國家」這類標題以第一個認得的片段為準
    let segments: Vec<&str> = lower.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if segments.len() > 1 {
        for seg in segments {
            if let Some((_, lat, lon)) = longest(seg) {
                return Some((lat, lon));
            }
        }
    }
    whole.map(|(_, lat, lon)| (lat, lon))
}

/// 依 <h2> 區域、<h3> 打擊群切開文章，取出「USS 艦名 (舷號)」。
pub fn parse_article(html: &str) -> (Vec<Vessel>, Vec<String>) {
    static H2: OnceLock<Regex> = OnceLock::new();
    static H3: OnceLock<Regex> = OnceLock::new();
    static SHIP: OnceLock<Regex> = OnceLock::new();
    let h2 = H2.get_or_init(|| Regex::new(r"(?i)<h2[^>]*>").unwrap());
    let h3 = H3.get_or_init(|| Regex::new(r"(?i)<h3[^>]*>").unwrap());
    let ship = SHIP.get_or_init(|| Regex::new(r"(?i)\b(USS|USNS)\s+(?:<[^>]+>)?([^<(]+?)(?:</[^>]+>)?\s*\(([^)]+)\)").unwrap());
    let mut vessels: Vec<Vessel> = Vec::new();
    let mut unknown_regions = Vec::new();
    let mut seen = HashSet::new();
    for part in h2.split(html).skip(1) {
        let Some(end) = part.to_lowercase().find("</h2>") else { continue };
        let region = normalize_region(&strip_html(&part[..end]));
        if region.is_empty() {
            continue;
        }
        let coords = region_coords(&region);
        if coords.is_none() {
            unknown_regions.push(region.clone());
        }
        let mut group = String::new();
        for (j, section) in h3.split(&part[end + 5..]).enumerate() {
            if j > 0 {
                if let Some(e) = section.to_lowercase().find("</h3>") {
                    group = strip_html(&section[..e]);
                }
            }
            let st = status(&strip_html(section));
            for c in ship.captures_iter(section) {
                let hull = c[3].trim().to_string();
                if hull.len() > 14 || !seen.insert(format!("{region}|{}", hull.to_uppercase())) {
                    continue;
                }
                vessels.push(Vessel {
                    name: format!("{} {}", c[1].to_uppercase(), strip_html(&c[2])),
                    kind: hull_kind(&hull),
                    hull,
                    region: region.clone(),
                    coords,
                    status: st,
                    group: group.clone(),
                });
            }
        }
    }
    (vessels, unknown_regions)
}

fn post_time(post: &Value) -> Option<DateTime<Utc>> {
    post["date_gmt"].as_str().and_then(|s| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok()).map(|n| n.and_utc())
}

pub fn build(vessels: Vec<Vessel>, unknown_regions: Vec<String>, url: &str, title: &str, time: Option<DateTime<Utc>>) -> Payload {
    let mut events = Vec::new();
    let mut items = Vec::new();
    let mut regions: Vec<String> = Vec::new();
    for v in &vessels {
        if !regions.contains(&v.region) {
            regions.push(v.region.clone());
        }
    }
    for region in &regions {
        let here: Vec<&Vessel> = vessels.iter().filter(|v| &v.region == region).collect();
        let capitals: Vec<&&Vessel> = here.iter().filter(|v| v.kind == "carrier" || v.kind == "amphibious").collect();
        let has_carrier = here.iter().any(|v| v.kind == "carrier");
        if let Some((lat, lon)) = here[0].coords {
            let lead = capitals.first().map(|v| **v).unwrap_or(here[0]);
            events.push(MapEvent {
                id: format!("usni-{region}"),
                source: META.id.into(),
                domain: Domain::Security,
                kind: "naval".into(),
                title: clip(&format!("{region}: {} ({}){}", lead.name, lead.hull, if here.len() > 1 { format!(" +{} more", here.len() - 1) } else { String::new() }), 160),
                description: Some("USNI weekly report; marker is the region centre, not the ships' actual position".into()),
                lat,
                lon,
                time,
                severity: if has_carrier { 2 } else { 1 },
                url: Some(url.to_string()),
                magnitude: Some(here.len() as f64),
                extra: json!({
                    "region": region, "lead": lead.name, "lead_hull": lead.hull, "count": here.len(), "has_carrier": has_carrier,
                    "ships": here.iter().map(|v| format!("{} ({})", v.name, v.hull)).collect::<Vec<_>>(),
                }),
            });
        }
    }
    // 清單只列航空母艦與兩棲攻擊艦等主力艦
    for v in vessels.iter().filter(|v| v.kind == "carrier" || v.kind == "amphibious") {
        items.push(Item {
            id: format!("usni-{}-{}", v.region, v.hull),
            source: META.id.into(),
            domain: Domain::Security,
            title: format!("{} ({}) — {}", v.name, v.hull, v.region),
            summary: (!v.group.is_empty()).then(|| v.group.clone()),
            url: Some(url.to_string()),
            time,
            severity: if v.kind == "carrier" { 2 } else { 1 },
            tags: vec![format!("kind:{}", v.kind), format!("status:{}", v.status)],
            extra: json!({ "name": v.name, "hull": v.hull, "kind": v.kind, "region": v.region, "status": v.status, "group": v.group }),
        });
    }
    items.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.title.cmp(&b.title)));
    Payload {
        events,
        items,
        extra: json!({ "article_title": title, "article_url": url, "vessel_count": vessels.len(), "unmapped_regions": unknown_regions }),
        ..Default::default()
    }
}

#[async_trait]
impl Source for UsniFleet {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let v = http.get_json(URL).await?;
        let post = v.as_array().and_then(|a| a.first()).ok_or_else(|| anyhow!("USNI 沒有回傳任何艦隊週報"))?;
        let html = post["content"]["rendered"].as_str().unwrap_or_default();
        let (vessels, unknown) = parse_article(html);
        if vessels.is_empty() {
            bail!("USNI 週報內文解析不到任何艦艇（版面可能已變更）");
        }
        let url = post["link"].as_str().unwrap_or("https://news.usni.org/category/fleet-tracker");
        Ok(build(vessels, unknown, url, &strip_html(post["title"]["rendered"].as_str().unwrap_or("USNI Fleet Tracker")), post_time(post)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: &str = r#"<p>intro</p><table><tr><th>Battle Force</th></tr><tr><td>292</td></tr></table>
      <h2>In the Philippine Sea</h2><h3>Carrier Strike Group 5</h3>
      <p>The George Washington Carrier Strike Group is underway. Carrier: USS <em>George Washington</em> (CVN-73), homeported in Yokosuka, Japan.</p>
      <p>USS <em>Milius</em> (DDG-69) and USS George Washington (CVN-73)</p>
      <h2>In Sasebo, Japan</h2><p>USS <em>Tripoli</em> (LHA-7) is in port.</p>
      <h2>In the Sea of Nowhere</h2><p>USNS <em>Yukon</em> (T-AO-202) is deployed.</p>"#;

    #[test]
    fn parses_regions_groups_and_ships() {
        let (v, unknown) = parse_article(HTML);
        assert_eq!(v.len(), 4);
        assert_eq!((v[0].name.as_str(), v[0].hull.as_str(), v[0].kind), ("USS George Washington", "CVN-73", "carrier"));
        assert_eq!((v[0].region.as_str(), v[0].group.as_str(), v[0].status), ("Philippine Sea", "Carrier Strike Group 5", "underway"));
        assert_eq!(v[0].coords, Some((18.0, 130.0)));
        assert_eq!(v[2].coords, Some((33.16, 129.72)));
        assert_eq!(v[3].kind, "auxiliary");
        assert_eq!(unknown, vec!["Sea of Nowhere"]);

        let p = build(v, unknown, "https://news.usni.org/x", "t", None);
        // 對不到座標的區域不上地圖
        assert_eq!(p.events.len(), 2);
        assert_eq!(p.events[0].severity, 2);
        assert!(p.events[0].title.starts_with("Philippine Sea: USS George Washington (CVN-73) +1 more"));
        assert_eq!(p.events[0].extra["count"], 2);
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[0].tags, vec!["kind:carrier", "status:underway"]);
    }

    #[test]
    fn region_lookup() {
        assert_eq!(region_coords("Eastern Mediterranean Sea"), Some((34.5, 33.0)));
        assert_eq!(region_coords("Kure, Japan"), Some((34.24, 132.56)));
        assert_eq!(region_coords("Mars"), None);
    }
}
