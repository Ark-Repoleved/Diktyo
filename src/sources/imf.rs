//! 國際貨幣基金（IMF）DataMapper：《世界經濟展望》當年與次年的預測值。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{Domain, Indicator, Payload};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use chrono::{Datelike, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

const BASE: &str = "https://www.imf.org/external/datamapper/api/v1";

pub struct Imf;

static META: SourceMeta = SourceMeta {
    id: "imf_weo",
    name: "IMF 世界經濟展望預測",
    name_en: "IMF World Economic Outlook forecasts",
    provider: "International Monetary Fund",
    domain: Domain::Economy,
    homepage: "https://www.imf.org/external/datamapper",
    interval_secs: 86_400,
    class: "igo",
    requires_env: None,
};

pub const INDICATORS: [(&str, &str, &str, &str); 4] = [
    ("NGDP_RPCH", "實質 GDP 成長率（IMF 預測）", "Real GDP growth (IMF forecast)", "%"),
    ("PCPIPCH", "通膨率（IMF 預測）", "Inflation (IMF forecast)", "%"),
    ("GGXWDG_NGDP", "政府債務占 GDP 比重", "Government debt (% of GDP)", "% GDP"),
    ("BCA_NGDPD", "經常帳餘額占 GDP 比重", "Current account balance (% of GDP)", "% GDP"),
];

pub fn parse_countries(v: &Value) -> HashMap<String, String> {
    v["countries"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, c)| c["label"].as_str().map(|l| (k.clone(), l.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// `names` 只含真正的國家；IMF 的區域與分組代碼（如 WEOWORLD）不在其中，會被略過。
pub fn parse_values(v: &Value, code: &str, label: &str, label_en: &str, unit: &str, names: &HashMap<String, String>) -> Result<Vec<Indicator>> {
    let by_country = v["values"][code].as_object().ok_or_else(|| anyhow!("IMF 回應缺少 values.{code}"))?;
    let mut out = Vec::new();
    for (iso3, periods) in by_country {
        let Some(name) = names.get(iso3) else { continue };
        let Some(periods) = periods.as_object() else { continue };
        for (period, val) in periods {
            if let Some(value) = val.as_f64() {
                out.push(Indicator {
                    id: format!("imf.{code}"),
                    source: META.id.into(),
                    label: label.into(),
                    label_en: label_en.into(),
                    country: iso3.clone(),
                    country_name: name.clone(),
                    value,
                    unit: unit.into(),
                    period: period.clone(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.country.cmp(&b.country).then(a.period.cmp(&b.period)));
    Ok(out)
}

#[async_trait]
impl Source for Imf {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let names = parse_countries(&http.get_json(&format!("{BASE}/countries")).await?);
        if names.is_empty() {
            bail!("IMF 國家清單是空的");
        }
        let year = Utc::now().year();
        let mut indicators = Vec::new();
        let mut failed = Vec::new();
        for (code, label, label_en, unit) in INDICATORS {
            let url = format!("{BASE}/{code}?periods={year},{}", year + 1);
            match http.get_json(&url).await.and_then(|v| parse_values(&v, code, label, label_en, unit, &names)) {
                Ok(mut v) => indicators.append(&mut v),
                Err(e) => failed.push(format!("{code}: {e}")),
            }
        }
        if indicators.is_empty() {
            bail!("IMF 所有指標都抓取失敗：{}", failed.join("；"));
        }
        Ok(Payload { indicators, extra: json!({ "failed_indicators": failed }), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_countries_only() {
        let names = parse_countries(&serde_json::from_str(r#"{"countries":{"TWN":{"label":"Taiwan Province of China"},"USA":{"label":"United States"}}}"#).unwrap());
        let v: Value = serde_json::from_str(
            r#"{"values":{"NGDP_RPCH":{"TWN":{"2026":3.2,"2027":2.5},"WEOWORLD":{"2026":3.1},"USA":{"2026":null}}},"api":{"version":"1"}}"#,
        )
        .unwrap();
        let out = parse_values(&v, "NGDP_RPCH", "x", "x", "%", &names).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].country.as_str(), out[0].period.as_str(), out[0].value), ("TWN", "2026", 3.2));
    }
}
