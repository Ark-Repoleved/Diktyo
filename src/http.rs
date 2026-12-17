//! 對外 HTTP：統一的 User-Agent、逾時、大小上限與一次重試。

use anyhow::{anyhow, Context, Result};
use reqwest::{header, Client, StatusCode};
use std::time::Duration;

const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
/// 整批下載的資料檔（例如 Ember 的全球月度 CSV）用的上限。
pub const BULK_MAX_BYTES: usize = 400 * 1024 * 1024;

#[derive(Clone)]
pub struct Http {
    client: Client,
}

impl Http {
    pub fn new(user_agent: &str) -> Result<Self> {
        let client = Client::builder()
            .user_agent(user_agent)
            .timeout(Duration::from_secs(45))
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .context("建立 HTTP client 失敗")?;
        Ok(Self { client })
    }

    /// GET 並回傳文字。回傳 None 表示 204 No Content。
    pub async fn get_text_opt(&self, url: &str, accept: &str) -> Result<Option<String>> {
        self.get_with(url, accept, &[], MAX_BODY_BYTES).await
    }

    /// 可附加請求標頭（例如權杖）並指定大小上限的版本。
    pub async fn get_with(&self, url: &str, accept: &str, headers: &[(&str, &str)], max_bytes: usize) -> Result<Option<String>> {
        let mut last_err = None;
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            match self.try_get(url, accept, headers, max_bytes).await {
                Ok(v) => return Ok(v),
                Err((retryable, e)) => {
                    last_err = Some(e);
                    if !retryable {
                        break;
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("未知的 HTTP 錯誤")))
    }

    pub async fn get_text(&self, url: &str, accept: &str) -> Result<String> {
        self.get_text_opt(url, accept)
            .await?
            .ok_or_else(|| anyhow!("{} 回應 204（沒有內容）", short(url)))
    }

    pub async fn get_json(&self, url: &str) -> Result<serde_json::Value> {
        let text = self.get_text(url, "application/json").await?;
        serde_json::from_str(&text).with_context(|| format!("{} 回應不是合法 JSON", short(url)))
    }

    async fn try_get(&self, url: &str, accept: &str, headers: &[(&str, &str)], max_bytes: usize) -> Result<Option<String>, (bool, anyhow::Error)> {
        let mut req = self.client.get(url).header(header::ACCEPT, accept);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| (true, anyhow!("連線 {} 失敗：{}", short(url), e.without_url())))?;
        let status = resp.status();
        if status == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if !status.is_success() {
            let retryable = status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS;
            return Err((retryable, anyhow!("{} 回應 HTTP {}", short(url), status.as_u16())));
        }
        if resp.content_length().map(|n| n as usize > max_bytes).unwrap_or(false) {
            return Err((false, anyhow!("{} 回應超過大小上限", short(url))));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| (true, anyhow!("讀取 {} 回應失敗：{}", short(url), e.without_url())))?;
        if bytes.len() > max_bytes {
            return Err((false, anyhow!("{} 回應超過大小上限", short(url))));
        }
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }
}

/// 錯誤訊息裡只留主機與路徑，查詢字串太長且沒有診斷價值。
fn short(url: &str) -> &str {
    let u = url.split('?').next().unwrap_or(url);
    u.strip_prefix("https://").unwrap_or(u)
}
