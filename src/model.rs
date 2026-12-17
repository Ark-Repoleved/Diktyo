//! 統一資料模型：所有來源都正規化成事件、指標或條目三種形狀之一。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Domain {
    Natural,
    Security,
    Economy,
    Cyber,
    News,
}

impl Domain {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "natural" => Some(Self::Natural),
            "security" => Some(Self::Security),
            "economy" => Some(Self::Economy),
            "cyber" => Some(Self::Cyber),
            "news" => Some(Self::News),
            _ => None,
        }
    }
}

/// 有座標、可以畫在地圖上的事件。severity 為 0（資訊）到 4（極嚴重）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapEvent {
    pub id: String,
    pub source: String,
    pub domain: Domain,
    pub kind: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub description: Option<String>,
    pub lat: f64,
    pub lon: f64,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub time: Option<DateTime<Utc>>,
    pub severity: u8,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub magnitude: Option<f64>,
    #[serde(skip_serializing_if = "Value::is_null", default)]
    pub extra: Value,
}

/// 國家層級的數值指標（總經、利率、匯率、流離失所人數）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Indicator {
    pub id: String,
    pub source: String,
    pub label: String,
    /// 英文標籤（介面切換英文時使用）
    #[serde(default)]
    pub label_en: String,
    pub country: String,
    pub country_name: String,
    pub value: f64,
    pub unit: String,
    pub period: String,
}

/// 沒有座標的條目（旅遊警示、漏洞、新聞標題）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub source: String,
    pub domain: Domain,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub time: Option<DateTime<Utc>>,
    pub severity: u8,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Value::is_null", default)]
    pub extra: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Payload {
    #[serde(default)]
    pub events: Vec<MapEvent>,
    #[serde(default)]
    pub indicators: Vec<Indicator>,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(skip_serializing_if = "Value::is_null", default)]
    pub extra: Value,
}

impl Payload {
    pub fn record_count(&self) -> usize {
        self.events.len() + self.indicators.len() + self.items.len()
    }
}

/// 把過長的文字截到 max 個字元（以字元而非位元組計）。
pub fn clip(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        return t.to_string();
    }
    let mut out: String = t.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}
