//! 聯合國難民署（UNHCR）Population API：依來源國與收容國彙總的流離失所人數（年度）。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{Domain, Indicator, Payload};
use anyhow::{bail, Result};
use async_trait::async_trait;
use chrono::{Datelike, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

const PAGE_LIMIT: usize = 10_000;
const MAX_PAGES: usize = 25;
const TOP_N: usize = 80;

pub struct Unhcr;

static META: SourceMeta = SourceMeta {
    id: "unhcr_displacement",
    name: "難民與流離失所人數（年度）",
    name_en: "Refugees and displaced people (annual)",
    provider: "UNHCR",
    domain: Domain::Security,
    homepage: "https://www.unhcr.org/refugee-statistics",
    interval_secs: 86_400,
    class: "igo",
    requires_env: None,
};

fn num(v: &Value) -> f64 {
    // API 有時回數字、有時回字串，缺值以 "-" 表示
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0)
}

#[derive(Default)]
struct Agg {
    name: String,
    total: f64,
}

pub fn aggregate(rows: &[Value], year: i32) -> Payload {
    let mut origin: HashMap<String, Agg> = HashMap::new();
    let mut host: HashMap<String, Agg> = HashMap::new();
    let (mut refugees, mut asylum, mut idps) = (0.0, 0.0, 0.0);
    for r in rows {
        let (rf, asy, idp, stl) = (num(&r["refugees"]), num(&r["asylum_seekers"]), num(&r["idps"]), num(&r["stateless"]));
        refugees += rf;
        asylum += asy;
        idps += idp;
        if let Some(code) = r["coo_iso"].as_str().filter(|c| c.len() == 3) {
            let a = origin.entry(code.to_string()).or_default();
            a.name = r["coo_name"].as_str().unwrap_or(code).to_string();
            a.total += rf + asy + idp + stl;
        }
        if let Some(code) = r["coa_iso"].as_str().filter(|c| c.len() == 3) {
            let a = host.entry(code.to_string()).or_default();
            a.name = r["coa_name"].as_str().unwrap_or(code).to_string();
            a.total += rf + asy;
        }
    }
    let mut indicators = Vec::new();
    for (map, id, label, label_en) in [
        (origin, "unhcr.displaced_from", "來自該國的流離失所者", "Displaced people originating from country"),
        (host, "unhcr.hosted", "該國收容的難民與尋求庇護者", "Refugees and asylum seekers hosted"),
    ] {
        let mut v: Vec<_> = map.into_iter().filter(|(_, a)| a.total > 0.0).collect();
        v.sort_by(|a, b| b.1.total.total_cmp(&a.1.total));
        for (code, a) in v.into_iter().take(TOP_N) {
            indicators.push(Indicator {
                id: id.into(),
                source: META.id.into(),
                label: label.into(),
                label_en: label_en.into(),
                country: code,
                country_name: a.name,
                value: a.total,
                unit: "people".into(),
                period: year.to_string(),
            });
        }
    }
    Payload {
        indicators,
        extra: json!({ "year": year, "total_refugees": refugees, "total_asylum_seekers": asylum, "total_idps": idps }),
        ..Default::default()
    }
}

async fn fetch_year(http: &Http, year: i32) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for page in 1..=MAX_PAGES {
        let url = format!(
            "https://api.unhcr.org/population/v1/population/?year={year}&limit={PAGE_LIMIT}&page={page}&coo_all=true&coa_all=true"
        );
        let v = http.get_json(&url).await?;
        let items = v["items"].as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            break;
        }
        let n = items.len();
        rows.extend(items);
        match v["maxPages"].as_u64() {
            Some(max) if max > 0 => {
                if page as u64 >= max {
                    break;
                }
            }
            _ => {
                if n < PAGE_LIMIT {
                    break;
                }
            }
        }
    }
    Ok(rows)
}

#[async_trait]
impl Source for Unhcr {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let this_year = Utc::now().year();
        let mut last_err = None;
        // 當年度資料通常尚未發布，往回找最近有資料的一年
        for year in (this_year - 2..=this_year).rev() {
            match fetch_year(http, year).await {
                Ok(rows) if !rows.is_empty() => return Ok(aggregate(&rows, year)),
                Ok(_) => {}
                Err(e) => last_err = Some(e),
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => bail!("UNHCR 近三年都沒有資料"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_by_origin_and_host() {
        let rows: Vec<Value> = serde_json::from_str(
            r#"[{"year":2025,"coo_iso":"SYR","coo_name":"Syrian Arab Rep.","coa_iso":"TUR","coa_name":"Türkiye","refugees":3000000,"asylum_seekers":"1000","idps":0,"stateless":"-"},
                {"year":2025,"coo_iso":"SYR","coo_name":"Syrian Arab Rep.","coa_iso":"SYR","coa_name":"Syrian Arab Rep.","refugees":0,"asylum_seekers":0,"idps":7000000,"stateless":0},
                {"year":2025,"coo_iso":"-","coa_iso":"DEU","coa_name":"Germany","refugees":10,"asylum_seekers":5,"idps":0,"stateless":0}]"#,
        )
        .unwrap();
        let p = aggregate(&rows, 2025);
        let from_syr = p.indicators.iter().find(|i| i.id == "unhcr.displaced_from" && i.country == "SYR").unwrap();
        assert_eq!(from_syr.value, 10_001_000.0);
        let tur = p.indicators.iter().find(|i| i.id == "unhcr.hosted" && i.country == "TUR").unwrap();
        assert_eq!(tur.value, 3_001_000.0);
        assert!(p.indicators.iter().all(|i| i.country != "-"));
        assert_eq!(p.extra["total_idps"], 7_000_000.0);
    }
}
