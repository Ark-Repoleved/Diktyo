//! 世界銀行 Open Data：各國最新一期的總經與能源指標。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{Domain, Indicator, Payload};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct WorldBank;

static META: SourceMeta = SourceMeta {
    id: "worldbank",
    name: "各國總經與能源指標",
    name_en: "Macroeconomic and energy indicators",
    provider: "World Bank Open Data",
    domain: Domain::Economy,
    homepage: "https://data.worldbank.org",
    interval_secs: 86_400,
    class: "igo",
    requires_env: None,
};

/// (世銀指標代碼, 中文名稱, 英文名稱, 單位)
pub const INDICATORS: [(&str, &str, &str, &str); 5] = [
    ("NY.GDP.MKTP.KD.ZG", "實質 GDP 成長率", "Real GDP growth", "%"),
    ("FP.CPI.TOTL.ZG", "消費者物價年增率", "Consumer price inflation", "%"),
    ("SL.UEM.TOTL.ZS", "失業率", "Unemployment rate", "%"),
    ("EG.IMP.CONS.ZS", "能源淨進口占能源使用比重", "Net energy imports (% of energy use)", "%"),
    ("EG.ELC.RNEW.ZS", "再生能源發電占比", "Renewable electricity output", "%"),
];

/// 世銀把區域與所得分組也當成「國家」回傳，這些不是單一經濟體。
const AGGREGATES: &[&str] = &[
    "AFE", "AFW", "ARB", "CEB", "CSS", "EAP", "EAR", "EAS", "ECA", "ECS", "EMU", "EUU", "FCS", "HIC", "HPC", "IBD",
    "IBT", "IDA", "IDB", "IDX", "INX", "LAC", "LCN", "LDC", "LIC", "LMC", "LMY", "LTE", "MEA", "MIC", "MNA", "NAC",
    "OED", "OSS", "PRE", "PSS", "PST", "SAS", "SSA", "SSF", "SST", "TEA", "TEC", "TLA", "TMN", "TSA", "TSS", "UMC",
];

pub fn parse(v: &Value, code: &str, label: &str, label_en: &str, unit: &str) -> Result<Vec<Indicator>> {
    let arr = v.as_array().ok_or_else(|| anyhow!("世銀回應不是陣列"))?;
    if let Some(msg) = arr.first().and_then(|m| m["message"].as_array()) {
        bail!("世銀 API 錯誤：{}", msg.first().map(|m| m["value"].to_string()).unwrap_or_default());
    }
    let rows = arr.get(1).and_then(|r| r.as_array()).ok_or_else(|| anyhow!("世銀回應缺少資料列"))?;
    let mut out = Vec::new();
    for r in rows {
        let Some(value) = r["value"].as_f64() else { continue };
        let iso3 = r["countryiso3code"].as_str().unwrap_or_default();
        if iso3.len() != 3 || AGGREGATES.contains(&iso3) {
            continue;
        }
        out.push(Indicator {
            id: format!("wb.{code}"),
            source: META.id.into(),
            label: label.into(),
            label_en: label_en.into(),
            country: iso3.into(),
            country_name: r["country"]["value"].as_str().unwrap_or(iso3).into(),
            value,
            unit: unit.into(),
            period: r["date"].as_str().unwrap_or_default().into(),
        });
    }
    Ok(out)
}

#[async_trait]
impl Source for WorldBank {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let mut indicators = Vec::new();
        let mut failed = Vec::new();
        for (code, label, label_en, unit) in INDICATORS {
            // mrnev=1：每個國家只取最近一期有值的觀測
            let url = format!("https://api.worldbank.org/v2/country/all/indicator/{code}?format=json&mrnev=1&per_page=400");
            match http.get_json(&url).await.and_then(|v| parse(&v, code, label, label_en, unit)) {
                Ok(mut v) => indicators.append(&mut v),
                Err(e) => failed.push(format!("{code}: {e}")),
            }
        }
        if indicators.is_empty() {
            bail!("世銀所有指標都抓取失敗：{}", failed.join("；"));
        }
        Ok(Payload { indicators, extra: json!({ "failed_indicators": failed }), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_aggregates_and_nulls() {
        let v: Value = serde_json::from_str(
            r#"[{"page":1,"pages":1,"per_page":400,"total":4},
               [{"indicator":{"id":"NY.GDP.MKTP.KD.ZG","value":"GDP growth (annual %)"},"country":{"id":"JP","value":"Japan"},"countryiso3code":"JPN","date":"2025","value":1.1},
                {"indicator":{"id":"NY.GDP.MKTP.KD.ZG","value":"x"},"country":{"id":"ZH","value":"Africa Eastern and Southern"},"countryiso3code":"AFE","date":"2025","value":3.0},
                {"indicator":{"id":"NY.GDP.MKTP.KD.ZG","value":"x"},"country":{"id":"1W","value":"World"},"countryiso3code":"WLD","date":"2025","value":2.7},
                {"indicator":{"id":"NY.GDP.MKTP.KD.ZG","value":"x"},"country":{"id":"ER","value":"Eritrea"},"countryiso3code":"ERI","date":"2011","value":null}]]"#,
        )
        .unwrap();
        let out = parse(&v, "NY.GDP.MKTP.KD.ZG", "實質 GDP 成長率", "Real GDP growth", "%").unwrap();
        let codes: Vec<_> = out.iter().map(|i| i.country.as_str()).collect();
        assert_eq!(codes, vec!["JPN", "WLD"]);
        assert_eq!(out[0].period, "2025");
    }

    #[test]
    fn surfaces_api_error() {
        let v: Value = serde_json::from_str(r#"[{"message":[{"id":"120","key":"Invalid value","value":"bad"}]}]"#).unwrap();
        assert!(parse(&v, "X", "x", "x", "%").is_err());
    }
}
