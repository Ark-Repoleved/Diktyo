//! 國際貨幣基金（IMF）：《世界經濟展望》（WEO）當年與次年的預測值。
//!
//! 走 IMF Data Portal 的官方 SDMX 3.0 API（api.imf.org），WEO 資料集不需要金鑰。
//! 舊的 DataMapper API（www.imf.org/external/datamapper）會對程式請求回 403，已不使用。
//!
//! WEO 的維度順序是 COUNTRY.INDICATOR.FREQUENCY；版本欄用 `~` 代表最新一期。
//! 回應要求 CSV（`Accept: text/csv`），依欄名解析，不依賴欄位順序。

use super::{Source, SourceMeta};
use crate::http::{Http, BULK_MAX_BYTES};
use crate::model::{Domain, Indicator, Payload};
use anyhow::{anyhow, bail, Context, Result};
use async_trait::async_trait;
use chrono::{Datelike, Utc};
use serde_json::json;

const BASE: &str = "https://api.imf.org/external/sdmx/3.0/data/dataflow/IMF.RES/WEO/~";

pub struct Imf;

static META: SourceMeta = SourceMeta {
    id: "imf_weo",
    name: "IMF 世界經濟展望預測",
    name_en: "IMF World Economic Outlook forecasts",
    provider: "International Monetary Fund (IMF Data Portal, SDMX 3.0)",
    domain: Domain::Economy,
    homepage: "https://data.imf.org/en/datasets/IMF.RES:WEO",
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

/// 只留真正的國家：三個大寫英文字母。IMF 的區域與分組代碼（例如 G001）會被略過。
fn is_country(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())
}

/// 解析 SDMX CSV，只留 `years` 內、`INDICATORS` 裡的國家資料。
pub fn parse_csv(text: &str, years: &[i32]) -> Result<Vec<Indicator>> {
    let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let headers = rdr.headers().context("IMF CSV 沒有標頭列")?.clone();
    let col = |name: &str| headers.iter().position(|h| h.trim() == name).ok_or_else(|| anyhow!("IMF CSV 缺少 {name} 欄"));
    let (c_country, c_ind, c_time, c_val) = (col("COUNTRY")?, col("INDICATOR")?, col("TIME_PERIOD")?, col("OBS_VALUE")?);
    let c_freq = col("FREQUENCY").ok();
    let mut out = Vec::new();
    for rec in rdr.records() {
        let rec = rec.context("IMF CSV 格式錯誤")?;
        let get = |i: usize| rec.get(i).unwrap_or("").trim();
        if c_freq.is_some_and(|i| !matches!(get(i), "" | "A")) {
            continue;
        }
        let country = get(c_country);
        if !is_country(country) {
            continue;
        }
        let Some(&(code, label, label_en, unit)) = INDICATORS.iter().find(|(c, ..)| *c == get(c_ind)) else { continue };
        // 年度資料的 TIME_PERIOD 是 "2026"，保險起見也接受 "2026-A1" 這類寫法
        let period = get(c_time);
        let Some(year) = period.get(..4).and_then(|y| y.parse::<i32>().ok()) else { continue };
        if !years.contains(&year) {
            continue;
        }
        let Ok(value) = get(c_val).parse::<f64>() else { continue };
        if !value.is_finite() {
            continue;
        }
        out.push(Indicator {
            id: format!("imf.{code}"),
            source: META.id.into(),
            label: label.into(),
            label_en: label_en.into(),
            country: country.into(),
            // 新 API 的 CSV 不附國名；前端會依 ISO3 代碼顯示在地化國名
            country_name: country.into(),
            value,
            unit: unit.into(),
            period: year.to_string(),
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id).then(a.country.cmp(&b.country)).then(a.period.cmp(&b.period)));
    out.dedup_by(|a, b| a.id == b.id && a.country == b.country && a.period == b.period);
    Ok(out)
}

#[async_trait]
impl Source for Imf {
    fn meta(&self) -> &SourceMeta {
        &META
    }
    async fn fetch(&self, http: &Http) -> Result<Payload> {
        let year = Utc::now().year();
        let years = [year, year + 1];
        let codes = INDICATORS.iter().map(|(c, ..)| *c).collect::<Vec<_>>().join("+");
        // 先只要這四個指標；若伺服器不接受這種鍵，改用文件範例裡驗證過的寫法（全部指標＋時間篩選）再自己過濾
        let narrow = format!("{BASE}/*.{codes}.A");
        let broad = format!("{BASE}/*?c[TIME_PERIOD]=ge:{year}-01");
        let mut errors = Vec::new();
        for url in [narrow, broad] {
            let text = match http.get_with(&url, "text/csv", &[], BULK_MAX_BYTES).await {
                Ok(Some(t)) => t,
                Ok(None) => {
                    errors.push("回應沒有內容".to_string());
                    continue;
                }
                Err(e) => {
                    errors.push(e.to_string());
                    continue;
                }
            };
            match parse_csv(&text, &years) {
                Ok(indicators) if !indicators.is_empty() => {
                    let missing: Vec<&str> =
                        INDICATORS.iter().map(|(c, ..)| *c).filter(|c| !indicators.iter().any(|i| i.id == format!("imf.{c}"))).collect();
                    return Ok(Payload { indicators, extra: json!({ "missing_indicators": missing }), ..Default::default() });
                }
                Ok(_) => errors.push(format!("{year}–{} 年沒有資料", year + 1)),
                Err(e) => errors.push(e.to_string()),
            }
        }
        bail!("IMF WEO 抓取失敗：{}", errors.join("；"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_countries_and_requested_years() {
        let csv = "\u{feff}STRUCTURE,STRUCTURE_ID,ACTION,COUNTRY,INDICATOR,FREQUENCY,TIME_PERIOD,OBS_VALUE\n\
            dataflow,IMF.RES:WEO(9.0.0),I,TWN,NGDP_RPCH,A,2026,3.2\n\
            dataflow,IMF.RES:WEO(9.0.0),I,TWN,NGDP_RPCH,A,2027,2.5\n\
            dataflow,IMF.RES:WEO(9.0.0),I,TWN,NGDP_RPCH,A,2025,4.1\n\
            dataflow,IMF.RES:WEO(9.0.0),I,G001,NGDP_RPCH,A,2026,3.1\n\
            dataflow,IMF.RES:WEO(9.0.0),I,USA,NGDP_RPCH,A,2026,\n\
            dataflow,IMF.RES:WEO(9.0.0),I,USA,NGDP_R,A,2026,123\n\
            dataflow,IMF.RES:WEO(9.0.0),I,USA,PCPIPCH,A,2026-A1,2.4\n";
        let out = parse_csv(csv, &[2026, 2027]).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!((out[0].id.as_str(), out[0].country.as_str(), out[0].period.as_str(), out[0].value), ("imf.NGDP_RPCH", "TWN", "2026", 3.2));
        assert_eq!((out[2].id.as_str(), out[2].country.as_str(), out[2].period.as_str()), ("imf.PCPIPCH", "USA", "2026"));
    }

    #[test]
    fn missing_column_is_an_error() {
        assert!(parse_csv("COUNTRY,TIME_PERIOD,OBS_VALUE\nTWN,2026,1\n", &[2026]).is_err());
    }
}
