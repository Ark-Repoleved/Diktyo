//! Ember（能源智庫）：各國月度發電結構。使用官網公開的整批 CSV，不需要金鑰。

use super::{Source, SourceMeta};
use crate::http::{Http, BULK_MAX_BYTES};
use crate::model::{Domain, Indicator, Payload};
use anyhow::{anyhow, bail, Context, Result};
use async_trait::async_trait;
use std::collections::HashMap;

const URL: &str = "https://files.ember-energy.org/public-downloads/generation/outputs/release_generation_monthly_global.csv";
const MIN_COUNTRIES: usize = 30;

pub struct Ember;

static META: SourceMeta = SourceMeta {
    id: "ember_electricity",
    name: "各國月度發電結構",
    name_en: "Monthly electricity generation mix",
    provider: "Ember",
    domain: Domain::Economy,
    homepage: "https://ember-energy.org/data/",
    interval_secs: 86_400,
    class: "nonprofit",
    requires_env: None,
};

/// (CSV 裡的電力來源名稱, 指標 id, 顯示名稱)
const SHARES: [(&str, &str, &str, &str); 5] = [
    ("Fossil", "ember.fossil_share", "化石燃料發電占比（月）", "Fossil share of electricity (monthly)"),
    ("Renewables", "ember.renew_share", "再生能源發電占比（月）", "Renewable share of electricity (monthly)"),
    ("Nuclear", "ember.nuclear_share", "核能發電占比（月）", "Nuclear share of electricity (monthly)"),
    ("Coal", "ember.coal_share", "燃煤發電占比（月）", "Coal share of electricity (monthly)"),
    ("Gas", "ember.gas_share", "燃氣發電占比（月）", "Gas share of electricity (monthly)"),
];

#[derive(Default)]
struct Country {
    name: String,
    /// 月份（YYYY-MM）→ 來源 → TWh
    months: HashMap<String, HashMap<String, f64>>,
}

pub fn parse(csv_text: &str) -> Result<Payload> {
    let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(csv_text.trim_start_matches('\u{feff}').as_bytes());
    let headers = rdr.headers().context("Ember CSV 沒有標題列")?.clone();
    let idx = |name: &str| headers.iter().position(|h| h.trim().eq_ignore_ascii_case(name));
    let (Some(c_iso), Some(c_series), Some(c_val), Some(c_date)) =
        (idx("ISO 3 code"), idx("Electricity source"), idx("Generation (TWh)"), idx("Date"))
    else {
        bail!("Ember CSV 欄位已變更（需要 ISO 3 code、Electricity source、Generation (TWh)、Date）");
    };
    let c_area = idx("Area").or_else(|| idx("Country"));
    let mut by_iso: HashMap<String, Country> = HashMap::new();
    for rec in rdr.records() {
        let rec = rec?;
        let iso = rec.get(c_iso).unwrap_or("").trim();
        // 沒有 ISO 代碼的列是區域彙總（World、EU 等）
        if iso.len() != 3 {
            continue;
        }
        let Ok(value) = rec.get(c_val).unwrap_or("").trim().parse::<f64>() else { continue };
        let series = rec.get(c_series).unwrap_or("").trim();
        let date = rec.get(c_date).unwrap_or("").trim();
        if series.is_empty() || date.len() < 7 || !value.is_finite() {
            continue;
        }
        let c = by_iso.entry(iso.to_string()).or_default();
        if c.name.is_empty() {
            c.name = c_area.and_then(|i| rec.get(i)).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(iso).to_string();
        }
        c.months.entry(date[..7].to_string()).or_default().insert(series.to_string(), value);
    }
    let mut indicators = Vec::new();
    for (iso, c) in &by_iso {
        // 取有「總發電量」且大於零的最新月份
        let Some((month, series)) = c
            .months
            .iter()
            .filter(|(_, s)| s.get("Total generation").map(|t| *t > 0.0).unwrap_or(false))
            .max_by(|a, b| a.0.cmp(b.0))
        else {
            continue;
        };
        let total = series["Total generation"];
        let mut push = |id: &str, label: &str, label_en: &str, value: f64, unit: &str| {
            indicators.push(Indicator {
                id: id.into(),
                source: META.id.into(),
                label: label.into(),
                label_en: label_en.into(),
                country: iso.clone(),
                country_name: c.name.clone(),
                value,
                unit: unit.into(),
                period: month.clone(),
            })
        };
        push("ember.total_twh", "總發電量（月）", "Total generation (monthly)", total, "TWh");
        for (name, id, label, label_en) in SHARES {
            if let Some(v) = series.get(name) {
                push(id, label, label_en, (v / total * 1000.0).round() / 10.0, "%");
            }
        }
    }
    let countries = indicators.iter().filter(|i| i.id == "ember.total_twh").count();
    if countries < MIN_COUNTRIES {
        return Err(anyhow!("Ember CSV 只解析出 {countries} 個國家，疑似格式變更或下載不完整"));
    }
    indicators.sort_by(|a, b| a.id.cmp(&b.id).then(a.country.cmp(&b.country)));
    Ok(Payload { indicators, ..Default::default() })
}

#[async_trait]
impl Source for Ember {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let text = http.get_with(URL, "text/csv", &[], BULK_MAX_BYTES).await?.ok_or_else(|| anyhow!("Ember 回應沒有內容"))?;
        parse(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_month_shares() {
        let mut csv = String::from("Area,ISO 3 code,Date,Area type,Electricity source,Generation (TWh),Share of generation (%)\n");
        // 30 個假國家湊滿最低門檻，另加一個要檢查的 TWN 與一列區域彙總
        for i in 0..30 {
            csv.push_str(&format!("C{i},X{i:02},2026-09-01,Country,Total generation,10,100\n"));
        }
        csv.push_str("Taiwan,TWN,2026-08-01,Country,Total generation,25,100\nTaiwan,TWN,2026-08-01,Country,Fossil,20,80\n");
        csv.push_str("Taiwan,TWN,2026-09-01,Country,Total generation,24,100\nTaiwan,TWN,2026-09-01,Country,Fossil,18,75\n");
        csv.push_str("Taiwan,TWN,2026-09-01,Country,Renewables,3,12.5\nTaiwan,TWN,2026-10-01,Country,Fossil,5,\n");
        csv.push_str("World,,2026-09-01,Region,Total generation,2500,100\n");
        let p = parse(&csv).unwrap();
        let get = |id: &str| p.indicators.iter().find(|i| i.id == id && i.country == "TWN").unwrap();
        // 10 月沒有總發電量，所以用 9 月
        assert_eq!((get("ember.total_twh").period.as_str(), get("ember.total_twh").value), ("2026-09", 24.0));
        assert_eq!(get("ember.fossil_share").value, 75.0);
        assert_eq!(get("ember.renew_share").value, 12.5);
        assert_eq!(get("ember.fossil_share").country_name, "Taiwan");
        assert!(p.indicators.iter().all(|i| i.country.len() == 3));
    }

    #[test]
    fn rejects_changed_schema() {
        assert!(parse("a,b\n1,2\n").is_err());
    }
}
