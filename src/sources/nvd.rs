//! 美國 NIST 國家漏洞資料庫（NVD）：近 7 日發布的 CRITICAL 等級 CVE。
//! 未帶 API 金鑰時速率上限為每 30 秒 5 次請求，這裡每 2 小時只發一次。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{clip, Domain, Item, Payload};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use serde_json::{json, Value};

const WINDOW_DAYS: i64 = 7;

pub struct Nvd;

static META: SourceMeta = SourceMeta {
    id: "nist_nvd",
    name: "重大漏洞（CVSS Critical，近 7 日）",
    name_en: "Critical vulnerabilities (CVSS critical, past 7 days)",
    provider: "NIST National Vulnerability Database",
    domain: Domain::Cyber,
    homepage: "https://nvd.nist.gov",
    interval_secs: 7200,
    class: "government",
    requires_env: None,
};

fn ts(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .ok()
        // NVD 的時間戳通常不帶時區，依文件視為 UTC
        .or_else(|| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok().map(|n| n.and_utc()))
}

fn base_score(metrics: &Value) -> Option<f64> {
    ["cvssMetricV40", "cvssMetricV31", "cvssMetricV30"]
        .iter()
        .find_map(|k| metrics[k][0]["cvssData"]["baseScore"].as_f64())
}

pub fn parse(v: &Value) -> Result<Payload> {
    let list = v["vulnerabilities"].as_array().ok_or_else(|| anyhow!("NVD 回應缺少 vulnerabilities"))?;
    let mut items: Vec<Item> = list
        .iter()
        .filter_map(|x| {
            let cve = &x["cve"];
            let id = cve["id"].as_str()?;
            // 已被退回的 CVE 不列
            if cve["vulnStatus"].as_str() == Some("Rejected") {
                return None;
            }
            let desc = cve["descriptions"]
                .as_array()
                .and_then(|d| d.iter().find(|e| e["lang"].as_str() == Some("en")))
                .and_then(|e| e["value"].as_str())
                .unwrap_or("");
            let score = base_score(&cve["metrics"]);
            Some(Item {
                id: format!("nvd-{id}"),
                source: META.id.into(),
                domain: Domain::Cyber,
                title: match score {
                    Some(s) => format!("{id} · CVSS {s:.1}"),
                    None => id.to_string(),
                },
                summary: Some(clip(desc, 280)),
                url: Some(format!("https://nvd.nist.gov/vuln/detail/{id}")),
                time: cve["published"].as_str().and_then(ts),
                // 每週都有數十個 CVSS 重大等級的新漏洞，尚未確認遭利用前只列為注意或警戒
                severity: match score {
                    Some(s) if s >= 9.8 => 2,
                    _ => 1,
                },
                tags: vec!["CRITICAL".into()],
                extra: json!({ "cve": id, "cvss": score, "status": cve["vulnStatus"] }),
            })
        })
        .collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.time));
    Ok(Payload { items, extra: json!({ "total_results": v["totalResults"] }), ..Default::default() })
}

#[async_trait]
impl Source for Nvd {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let end = Utc::now();
        let start = end - Duration::days(WINDOW_DAYS);
        let f = "%Y-%m-%dT%H:%M:%S%.3fZ";
        let url = format!(
            "https://services.nvd.nist.gov/rest/json/cves/2.0?cvssV3Severity=CRITICAL&pubStartDate={}&pubEndDate={}&resultsPerPage=200",
            start.format(f),
            end.format(f)
        );
        parse(&http.get_json(&url).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cves() {
        let v: Value = serde_json::from_str(
            r#"{"resultsPerPage":2,"startIndex":0,"totalResults":2,"vulnerabilities":[
              {"cve":{"id":"CVE-2026-11111","published":"2026-12-15T10:15:07.123","vulnStatus":"Analyzed",
                "descriptions":[{"lang":"es","value":"hola"},{"lang":"en","value":"Remote code execution in X."}],
                "metrics":{"cvssMetricV31":[{"cvssData":{"baseScore":9.8,"baseSeverity":"CRITICAL"}}]}}},
              {"cve":{"id":"CVE-2026-22222","published":"2026-12-16T01:00:00.000","vulnStatus":"Rejected","descriptions":[],"metrics":{}}}]}"#,
        )
        .unwrap();
        let p = parse(&v).unwrap();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].title, "CVE-2026-11111 · CVSS 9.8");
        assert_eq!(p.items[0].severity, 2);
        assert_eq!(p.items[0].summary.as_deref(), Some("Remote code execution in X."));
        assert_eq!(p.items[0].time.unwrap().to_rfc3339(), "2026-12-15T10:15:07.123+00:00");
    }
}
