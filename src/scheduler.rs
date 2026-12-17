//! 每個來源一個背景工作，依各自的間隔抓取；失敗時指數退避。

use crate::http::Http;
use crate::sources::Source;
use crate::store::Store;
use chrono::Utc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const FETCH_TIMEOUT: Duration = Duration::from_secs(180);
const MAX_BACKOFF_SECS: u64 = 900;

/// 抓取一次並把結果記到 store。回傳是否成功。
pub async fn run_once(source: &Arc<dyn Source>, http: &Http, store: &Store) -> bool {
    let meta = source.meta();
    let started = Instant::now();
    let result = match tokio::time::timeout(FETCH_TIMEOUT, source.fetch(http)).await {
        Ok(r) => r,
        Err(_) => Err(anyhow::anyhow!("抓取逾時（超過 {} 秒）", FETCH_TIMEOUT.as_secs())),
    };
    let ms = started.elapsed().as_millis() as u64;
    match result {
        Ok(payload) => {
            tracing::info!(source = meta.id, records = payload.record_count(), ms, "更新成功");
            store.record_success(meta.id, payload, ms);
            true
        }
        Err(e) => {
            // 攤平成一行，方便放進 /api/health
            let msg = format!("{e:#}").replace('\n', " ");
            tracing::warn!(source = meta.id, ms, "更新失敗：{msg}");
            store.record_failure(meta.id, msg);
            false
        }
    }
}

pub fn spawn(sources: Vec<Arc<dyn Source>>, http: Http, store: Arc<Store>) {
    for (i, source) in sources.into_iter().enumerate() {
        let http = http.clone();
        let store = store.clone();
        tokio::spawn(async move {
            let meta = source.meta();
            let interval = meta.interval_secs.max(60);
            // 磁碟快取還新鮮就等到下一個週期；否則錯開啟動時間，避免同時發出所有請求
            let cached_age = store.get(meta.id).fetched_at.map(|t| (Utc::now() - t).num_seconds().max(0) as u64);
            let first_delay = match cached_age {
                Some(age) if age < interval => interval - age,
                _ => (i as u64) * 700 / 1000 + 1,
            };
            tokio::time::sleep(Duration::from_secs(first_delay)).await;
            loop {
                let ok = run_once(&source, &http, &store).await;
                let wait = if ok {
                    interval
                } else {
                    let failures = store.get(meta.id).failures.min(6);
                    (60u64 << failures.saturating_sub(1)).min(MAX_BACKOFF_SECS).min(interval)
                };
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
        });
    }
}
