//! 美國 CISA「已知遭利用漏洞」目錄（KEV）：最近新增的項目。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, Item, Payload};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{NaiveDate, Utc};
use serde_json::{json, Value};

const URL: &str = "https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json";
const MAX_ITEMS: usize = 100;

pub struct CisaKev;

static META: SourceMeta = SourceMeta {
    id: "cisa_kev",
    name: "已知遭利用漏洞（KEV）",
    name_en: "Known exploited vulnerabilities (KEV)",
    provider: "U.S. Cybersecurity and Infrastructure Security Agency",
    domain: Domain::Cyber,
    homepage: "https://www.cisa.gov/known-exploited-vulnerabilities-catalog",
    interval_secs: 3600,
    class: "government",
    requires_env: None,
};

pub fn parse(v: &Value) -> Result<Payload> {
    let list = v["vulnerabilities"].as_array().ok_or_else(|| anyhow!("KEV 回應缺少 vulnerabilities"))?;
    let mut items: Vec<Item> = list
        .iter()
        .filter_map(|x| {
            let cve = x["cveID"].as_str()?;
            let ransomware = x["knownRansomwareCampaignUse"].as_str() == Some("Known");
            let time = x["dateAdded"]
                .as_str()
                .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|n| n.and_utc());
            let mut tags = vec![x["vendorProject"].as_str().unwrap_or("").to_string()];
            if ransomware {
                tags.push("ransomware".into());
            }
            tags.retain(|t| !t.is_empty());
            Some(Item {
                id: format!("kev-{cve}"),
                source: META.id.into(),
                domain: Domain::Cyber,
                title: format!("{cve} — {}", x["vulnerabilityName"].as_str().unwrap_or("")),
                summary: x["shortDescription"].as_str().map(|s| clip(s, 280)),
                url: Some(format!("https://nvd.nist.gov/vuln/detail/{cve}")),
                time,
                // 已遭利用的漏洞列為警戒；已知被勒索軟體利用的列為嚴重
                severity: if ransomware { 3 } else { 2 },
                tags,
                extra: json!({ "product": x["product"], "vendor": x["vendorProject"], "name": x["vulnerabilityName"], "due_date": x["dueDate"], "cve": cve }),
            })
        })
        .collect();
    let total = items.len();
    items.sort_by(|a, b| b.time.cmp(&a.time).then(b.id.cmp(&a.id)));
    items.truncate(MAX_ITEMS);
    Ok(Payload {
        items,
        extra: json!({ "catalog_version": v["catalogVersion"], "catalog_total": total, "fetched": Utc::now() }),
        ..Default::default()
    })
}

#[async_trait]
impl Source for CisaKev {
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
    fn newest_first_and_ransomware_flag() {
        let v: Value = serde_json::from_str(
            r#"{"catalogVersion":"2026.12.16","count":2,"vulnerabilities":[
              {"cveID":"CVE-2025-0001","vendorProject":"Acme","product":"Router","vulnerabilityName":"Acme Router RCE","dateAdded":"2026-11-01","shortDescription":"d","dueDate":"2026-11-22","knownRansomwareCampaignUse":"Unknown"},
              {"cveID":"CVE-2026-0002","vendorProject":"Foo","product":"VPN","vulnerabilityName":"Foo VPN Auth Bypass","dateAdded":"2026-12-15","shortDescription":"d","dueDate":"2027-01-05","knownRansomwareCampaignUse":"Known"}]}"#,
        )
        .unwrap();
        let p = parse(&v).unwrap();
        assert_eq!(p.items[0].id, "kev-CVE-2026-0002");
        assert_eq!(p.items[0].severity, 3);
        assert_eq!(p.items[0].tags, vec!["Foo", "ransomware"]);
        assert_eq!(p.items[1].severity, 2);
        assert_eq!(p.extra["catalog_total"], 2);
    }
}
