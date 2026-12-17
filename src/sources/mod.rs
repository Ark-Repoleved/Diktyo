//! 來源登錄表。每個來源各自一個模組，提供純函式的解析器（方便測試）
//! 與負責抓取的 `Source` 實作。

use crate::http::Http;
use crate::model::{Domain, Payload};
use anyhow::Result;
use async_trait::async_trait;
use serde::Serialize;
use std::sync::Arc;

pub mod advisories;
pub mod bis;
pub mod ecb;
pub mod ember;
pub mod eonet;
pub mod feed;
pub mod gdacs;
pub mod gvp;
pub mod imf;
pub mod ioda;
pub mod kev;
pub mod mnd;
pub mod news;
pub mod nvd;
pub mod nws;
pub mod ripe;
pub mod ucdp;
pub mod unhcr;
pub mod usgs;
pub mod usni;
pub mod usni_regions;
pub mod worldbank;

#[derive(Debug, Clone, Serialize)]
pub struct SourceMeta {
    pub id: &'static str,
    /// 顯示名稱（繁體中文）
    pub name: &'static str,
    /// 顯示名稱（英文）
    pub name_en: &'static str,
    /// 發布機關
    pub provider: &'static str,
    pub domain: Domain,
    /// 機關首頁，供標示出處
    pub homepage: &'static str,
    /// 更新間隔（秒）
    pub interval_secs: u64,
    /// 來源類型：government、igo（國際組織）、academic、nonprofit、media
    pub class: &'static str,
    /// 需要的環境變數（權杖）；沒設定時該來源停用
    pub requires_env: Option<&'static str>,
}

#[async_trait]
pub trait Source: Send + Sync {
    fn meta(&self) -> &SourceMeta;
    async fn fetch(&self, http: &Http) -> Result<Payload>;
}

pub fn registry() -> Vec<Arc<dyn Source>> {
    vec![
        // 天災與環境
        Arc::new(usgs::Usgs),
        Arc::new(gdacs::Gdacs),
        Arc::new(eonet::Eonet),
        Arc::new(nws::Nws),
        Arc::new(gvp::Gvp),
        // 衝突、人道與安全
        Arc::new(advisories::UsState),
        Arc::new(advisories::UkFcdo),
        Arc::new(advisories::AuSmartraveller),
        Arc::new(mnd::TaiwanMnd),
        Arc::new(unhcr::Unhcr),
        Arc::new(usni::UsniFleet),
        Arc::new(ucdp::Ucdp),
        // 總體經濟與能源
        Arc::new(worldbank::WorldBank),
        Arc::new(imf::Imf),
        Arc::new(ecb::EcbFx),
        Arc::new(bis::BisPolicyRates),
        Arc::new(ember::Ember),
        // 資安與基礎設施
        Arc::new(kev::CisaKev),
        Arc::new(nvd::Nvd),
        Arc::new(ioda::Ioda),
        Arc::new(ripe::RipeRouting),
        // 通訊社新聞
        Arc::new(news::Wires),
    ]
}
