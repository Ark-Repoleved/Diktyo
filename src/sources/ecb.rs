//! 歐洲中央銀行（ECB）：歐元參考匯率（每日）。

use super::{Source, SourceMeta};
use crate::http::Http;
use crate::model::{Domain, Indicator, Payload};
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use std::collections::BTreeMap;

const URL: &str = "https://data-api.ecb.europa.eu/service/data/EXR/D.USD+GBP+JPY+CHF+CAD+AUD+CNY+KRW+INR+HKD+SGD.EUR.SP00.A?lastNObservations=2&format=csvdata";

pub struct EcbFx;

static META: SourceMeta = SourceMeta {
    id: "ecb_fx",
    name: "歐元參考匯率",
    name_en: "Euro reference exchange rates",
    provider: "European Central Bank",
    domain: Domain::Economy,
    homepage: "https://data.ecb.europa.eu",
    interval_secs: 21_600,
    class: "igo",
    requires_env: None,
};

/// 讀 SDMX-CSV，回傳每個 `key_col` 最新一期的 (期間, 值)。
pub fn latest_by(csv_text: &str, key_col: &str) -> Result<BTreeMap<String, (String, f64)>> {
    let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(csv_text.as_bytes());
    let headers = rdr.headers().context("CSV 沒有標題列")?.clone();
    let idx = |name: &str| headers.iter().position(|h| h.trim().eq_ignore_ascii_case(name));
    let (Some(k), Some(t), Some(v)) = (idx(key_col), idx("TIME_PERIOD"), idx("OBS_VALUE")) else {
        bail!("CSV 缺少必要欄位（{key_col}、TIME_PERIOD、OBS_VALUE）");
    };
    let mut out: BTreeMap<String, (String, f64)> = BTreeMap::new();
    for rec in rdr.records() {
        let rec = rec?;
        let (Some(key), Some(period), Some(val)) = (rec.get(k), rec.get(t), rec.get(v)) else { continue };
        let Ok(value) = val.trim().parse::<f64>() else { continue };
        if !value.is_finite() {
            continue;
        }
        let newer = out.get(key).map(|(p, _)| period > p.as_str()).unwrap_or(true);
        if newer {
            out.insert(key.to_string(), (period.to_string(), value));
        }
    }
    Ok(out)
}

pub fn parse(csv_text: &str) -> Result<Payload> {
    let latest = latest_by(csv_text, "CURRENCY")?;
    if latest.is_empty() {
        bail!("ECB 匯率回應沒有任何觀測值");
    }
    let indicators = latest
        .into_iter()
        .map(|(ccy, (period, value))| Indicator {
            id: "ecb.fx.eur".into(),
            source: META.id.into(),
            label: "歐元參考匯率".into(),
            label_en: "Euro reference rate".into(),
            country_name: format!("EUR/{ccy}"),
            country: ccy,
            value,
            unit: "per EUR".into(),
            period,
        })
        .collect();
    Ok(Payload { indicators, ..Default::default() })
}

#[async_trait]
impl Source for EcbFx {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        parse(&http.get_text(URL, "text/csv").await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_latest_observation() {
        let csv = "KEY,FREQ,CURRENCY,CURRENCY_DENOM,EXR_TYPE,EXR_SUFFIX,TIME_PERIOD,OBS_VALUE,OBS_STATUS\n\
                   EXR.D.USD.EUR.SP00.A,D,USD,EUR,SP00,A,2026-12-15,1.0812,A\n\
                   EXR.D.USD.EUR.SP00.A,D,USD,EUR,SP00,A,2026-12-16,1.0834,A\n\
                   EXR.D.JPY.EUR.SP00.A,D,JPY,EUR,SP00,A,2026-12-16,161.25,A\n\
                   EXR.D.GBP.EUR.SP00.A,D,GBP,EUR,SP00,A,2026-12-16,,M\n";
        let p = parse(csv).unwrap();
        assert_eq!(p.indicators.len(), 2);
        let usd = p.indicators.iter().find(|i| i.country == "USD").unwrap();
        assert_eq!((usd.period.as_str(), usd.value), ("2026-12-16", 1.0834));
    }
}
