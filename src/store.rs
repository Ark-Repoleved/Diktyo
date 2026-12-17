//! 記憶體快取，並把每個來源最後一次成功的結果寫到磁碟，重啟後可立即提供資料。
//! 抓取失敗時保留上一次成功的資料（標示為 stale），不會用空結果覆蓋。

use crate::model::Payload;
use crate::sources::SourceMeta;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct Snapshot {
    pub payload: Arc<Payload>,
    pub fetched_at: Option<DateTime<Utc>>,
    pub last_attempt: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub failures: u32,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pending,
    Ok,
    Stale,
    Error,
}

impl Snapshot {
    pub fn status(&self, meta: &SourceMeta, now: DateTime<Utc>) -> Status {
        match (self.fetched_at, &self.last_error) {
            (None, None) => Status::Pending,
            (None, Some(_)) => Status::Error,
            (Some(_), Some(_)) => Status::Stale,
            (Some(t), None) => {
                // 超過三個更新週期沒有新資料就視為過期
                if (now - t).num_seconds() > (meta.interval_secs as i64) * 3 + 120 {
                    Status::Stale
                } else {
                    Status::Ok
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Persisted {
    fetched_at: DateTime<Utc>,
    payload: Payload,
}

pub struct Store {
    inner: RwLock<HashMap<&'static str, Snapshot>>,
    data_dir: Option<PathBuf>,
}

impl Store {
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        Self { inner: RwLock::new(HashMap::new()), data_dir }
    }

    pub fn get(&self, id: &str) -> Snapshot {
        self.inner.read().unwrap().get(id).cloned().unwrap_or_default()
    }

    /// 啟動時讀回磁碟上的快取。
    pub fn load(&self, id: &'static str) -> bool {
        let Some(dir) = &self.data_dir else { return false };
        let path = dir.join(format!("{id}.json"));
        let Ok(text) = std::fs::read_to_string(&path) else { return false };
        match serde_json::from_str::<Persisted>(&text) {
            Ok(p) => {
                self.inner.write().unwrap().insert(
                    id,
                    Snapshot { payload: Arc::new(p.payload), fetched_at: Some(p.fetched_at), ..Default::default() },
                );
                true
            }
            Err(e) => {
                tracing::warn!("快取檔 {} 無法讀取，略過：{e}", path.display());
                false
            }
        }
    }

    pub fn record_success(&self, id: &'static str, payload: Payload, duration_ms: u64) {
        let now = Utc::now();
        if let Some(dir) = &self.data_dir {
            let persisted = Persisted { fetched_at: now, payload: payload.clone() };
            let path = dir.join(format!("{id}.json"));
            let tmp = dir.join(format!("{id}.json.tmp"));
            // 先寫暫存檔再改名，避免寫到一半當機留下壞檔
            let res = serde_json::to_vec(&persisted)
                .map_err(std::io::Error::other)
                .and_then(|b| std::fs::write(&tmp, b))
                .and_then(|_| std::fs::rename(&tmp, &path));
            if let Err(e) = res {
                tracing::warn!("寫入快取 {} 失敗：{e}", path.display());
            }
        }
        self.inner.write().unwrap().insert(
            id,
            Snapshot {
                payload: Arc::new(payload),
                fetched_at: Some(now),
                last_attempt: Some(now),
                last_error: None,
                failures: 0,
                duration_ms: Some(duration_ms),
            },
        );
    }

    /// 回傳連續失敗次數。
    pub fn record_failure(&self, id: &'static str, error: String) -> u32 {
        let mut map = self.inner.write().unwrap();
        let snap = map.entry(id).or_default();
        snap.last_attempt = Some(Utc::now());
        snap.last_error = Some(error);
        snap.failures += 1;
        snap.failures
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Domain;

    static META: SourceMeta = SourceMeta {
        id: "t", name: "t", name_en: "t", provider: "t", domain: Domain::Natural, homepage: "", interval_secs: 60, class: "government",
    requires_env: None,
    };

    #[test]
    fn failure_keeps_last_good_data_and_persists() {
        let dir = std::env::temp_dir().join(format!("diktyo-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::new(Some(dir.clone()));
        assert_eq!(store.get("t").status(&META, Utc::now()), Status::Pending);

        assert_eq!(store.record_failure("t", "boom".into()), 1);
        assert_eq!(store.get("t").status(&META, Utc::now()), Status::Error);

        let mut p = Payload::default();
        p.extra = serde_json::json!({ "n": 1 });
        store.record_success("t", p, 5);
        assert_eq!(store.get("t").status(&META, Utc::now()), Status::Ok);

        store.record_failure("t", "boom again".into());
        let snap = store.get("t");
        assert_eq!(snap.status(&META, Utc::now()), Status::Stale);
        assert_eq!(snap.payload.extra["n"], 1);

        // 重啟後從磁碟讀回
        let reopened = Store::new(Some(dir.clone()));
        assert!(reopened.load("t"));
        assert_eq!(reopened.get("t").payload.extra["n"], 1);
        std::fs::remove_dir_all(dir).ok();
    }
}
