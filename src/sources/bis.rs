//! 國際清算銀行（BIS）：各國央行政策利率（WS_CBPOL，月資料）。

use super::ecb::latest_by;
use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{Domain, Indicator, Payload};
use anyhow::{bail, Result};
use async_trait::async_trait;
use chrono::{Datelike, Months, Utc};

pub struct BisPolicyRates;

static META: SourceMeta = SourceMeta {
    id: "bis_policy_rates",
    name: "央行政策利率",
    name_en: "Central bank policy rates",
    provider: "Bank for International Settlements",
    domain: Domain::Economy,
    homepage: "https://data.bis.org",
    interval_secs: 43_200,
    class: "igo",
    requires_env: None,
};

/// BIS 使用 ISO 兩碼，歐元區為 XM。名稱用英文，介面會依語言自行翻譯。
pub const AREAS: [(&str, &str); 20] = [
    ("US", "United States"), ("XM", "Euro area"), ("GB", "United Kingdom"), ("JP", "Japan"), ("CH", "Switzerland"),
    ("CA", "Canada"), ("AU", "Australia"), ("CN", "China"), ("IN", "India"), ("BR", "Brazil"),
    ("KR", "South Korea"), ("MX", "Mexico"), ("TR", "Türkiye"), ("RU", "Russia"), ("ZA", "South Africa"),
    ("SE", "Sweden"), ("NO", "Norway"), ("ID", "Indonesia"), ("SA", "Saudi Arabia"), ("NZ", "New Zealand"),
];

pub fn parse(csv_text: &str) -> Result<Payload> {
    let latest = latest_by(csv_text, "REF_AREA")?;
    if latest.is_empty() {
        bail!("BIS 政策利率回應沒有任何觀測值");
    }
    let indicators = latest
        .into_iter()
        .map(|(area, (period, value))| Indicator {
            id: "bis.policy_rate".into(),
            source: META.id.into(),
            label: "央行政策利率".into(),
            label_en: "Central bank policy rate".into(),
            country_name: AREAS.iter().find(|(c, _)| *c == area).map(|(_, n)| n.to_string()).unwrap_or_else(|| area.clone()),
            country: area,
            value,
            unit: "%".into(),
            period,
        })
        .collect();
    Ok(Payload { indicators, ..Default::default() })
}

#[async_trait]
impl Source for BisPolicyRates {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let start = Utc::now().date_naive().checked_sub_months(Months::new(4)).unwrap_or_default();
        let keys = AREAS.iter().map(|(c, _)| *c).collect::<Vec<_>>().join("+");
        let url = format!(
            "https://stats.bis.org/api/v1/data/WS_CBPOL/M.{keys}?startPeriod={}-{:02}&detail=dataonly&format=csv",
            start.year(),
            start.month()
        );
        parse(&http.get_text(&url, "text/csv").await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_rate_per_area() {
        let csv = "FREQ,REF_AREA,TIME_PERIOD,OBS_VALUE\nM,US,2026-10,3.875\nM,US,2026-11,3.625\nM,XM,2026-11,2.0\nM,JP,2026-11,NaN\n";
        let p = parse(csv).unwrap();
        assert_eq!(p.indicators.len(), 2);
        let us = p.indicators.iter().find(|i| i.country == "US").unwrap();
        assert_eq!((us.period.as_str(), us.value, us.country_name.as_str()), ("2026-11", 3.625, "United States"));
    }
}
