//! ΔΙΚΤΥΟ（diktyo）：以官方與大型穩定來源為主的情勢儀表板，基於 World Monitor 精簡重寫。
//! 只保留政府、國際組織與大型穩定來源；單一執行檔，內含抓取、快取、REST API 與網頁地圖。

mod api;
mod dotenv;
mod http;
mod model;
mod scheduler;
mod sources;
mod store;

use anyhow::{Context, Result};
use std::path::PathBuf;
use std::sync::Arc;

const DEFAULT_UA: &str = concat!("diktyo/", env!("CARGO_PKG_VERSION"), " (self-hosted; set DIKTYO_USER_AGENT to include a contact email)");

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn print_help() {
    println!(
        "ΔΙΚΤΥΟ (diktyo) {}\n\n用法：\n  diktyo            啟動服務（抓取 + API + 網頁）\n  diktyo --once     每個來源各抓一次，印出結果後結束\n  diktyo --list     列出所有來源\n\n環境變數：\n  DIKTYO_BIND        監聽位址（預設 127.0.0.1:8080）\n  DIKTYO_DATA_DIR    快取目錄（預設 ./data；設為 none 則不落地）\n  DIKTYO_USER_AGENT  對外請求的 User-Agent，建議附上聯絡信箱（NOAA 要求）\n  DIKTYO_DISABLE     要停用的來源 id，以逗號分隔\n  DIKTYO_NO_FETCH    設為 1 時不對外抓取，只提供磁碟快取\n  UCDP_ACCESS_TOKEN  UCDP 存取權杖；沒設定時 ucdp_events 停用\n\n以上變數也可以寫在執行檔旁（或目前目錄）的 .env 檔，一行一個 KEY=VALUE；\n系統裡已經設定的變數優先。",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() -> Result<()> {
    // 先讀 .env，再啟動 tokio：設定環境變數必須在其他執行緒出現之前完成
    let dotenv = dotenv::load();
    tokio::runtime::Builder::new_multi_thread().enable_all().build().context("無法建立 tokio 執行環境")?.block_on(run(dotenv))
}

async fn run(dotenv: Vec<dotenv::Loaded>) -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    for d in &dotenv {
        // 只記變數數量，不記名稱與值，避免權杖出現在日誌裡
        tracing::info!("已讀取 {}：設定 {} 個變數，{} 個已在系統中設定而略過", d.path.display(), d.set, d.skipped_existing);
        if !d.bad_lines.is_empty() {
            tracing::warn!("{} 有格式不對的行，已略過：第 {:?} 行", d.path.display(), d.bad_lines);
        }
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return Ok(());
    }

    let disabled: Vec<String> = env("DIKTYO_DISABLE").map(|v| v.split(',').map(|s| s.trim().to_string()).collect()).unwrap_or_default();
    let sources: Vec<_> = sources::registry().into_iter().filter(|s| !disabled.iter().any(|d| d == s.meta().id)).collect();

    // 需要權杖但沒設定的來源：保留在清單中顯示為停用，但不排程
    let missing: std::collections::HashMap<&'static str, String> = sources
        .iter()
        .filter_map(|s| {
            let m = s.meta();
            m.requires_env.filter(|k| env(k).is_none()).map(|k| (m.id, format!("{k} is not set")))
        })
        .collect();

    if args.iter().any(|a| a == "--list") {
        for s in &sources {
            let m = s.meta();
            println!("{:<20} {:<9} {:<11} 每 {:>5} 秒  {}（{}）{}", m.id, format!("{:?}", m.domain).to_lowercase(), m.class, m.interval_secs, m.name, m.provider, m.requires_env.map(|k| format!("［需要 {k}］")).unwrap_or_default());
        }
        return Ok(());
    }

    let http = http::Http::new(&env("DIKTYO_USER_AGENT").unwrap_or_else(|| DEFAULT_UA.to_string()))?;
    let data_dir = match env("DIKTYO_DATA_DIR").as_deref() {
        Some("none") => None,
        Some(p) => Some(PathBuf::from(p)),
        None => Some(PathBuf::from("data")),
    };
    if let Some(dir) = &data_dir {
        std::fs::create_dir_all(dir).with_context(|| format!("無法建立快取目錄 {}", dir.display()))?;
    }
    let store = Arc::new(store::Store::new(data_dir));

    if args.iter().any(|a| a == "--once") {
        let active: Vec<_> = sources.iter().filter(|s| !missing.contains_key(s.meta().id)).collect();
        let results = futures::future::join_all(active.iter().map(|s| scheduler::run_once(s, &http, &store))).await;
        println!("\n{:<20} {:<6} {:>7}  說明", "來源", "結果", "筆數");
        for s in &sources {
            let m = s.meta();
            let snap = store.get(m.id);
            if let Some(reason) = missing.get(m.id) {
                println!("{:<20} {:<6} {:>7}  {reason}", m.id, "略過", "-");
                continue;
            }
            let ok = snap.last_error.is_none();
            println!("{:<20} {:<6} {:>7}  {}", m.id, if ok { "成功" } else { "失敗" }, snap.payload.record_count(), snap.last_error.unwrap_or_default());
        }
        let ok = results.iter().filter(|r| **r).count();
        println!("\n{ok}/{} 個來源成功", results.len());
        std::process::exit(if ok == 0 { 1 } else { 0 });
    }

    let mut restored = 0;
    for s in &sources {
        if store.load(s.meta().id) {
            restored += 1;
        }
    }
    tracing::info!("已載入 {} 個來源（其中 {restored} 個有磁碟快取）", sources.len());

    let metas: Vec<sources::SourceMeta> = sources.iter().map(|s| s.meta().clone()).collect();
    if env("DIKTYO_NO_FETCH").as_deref() == Some("1") {
        tracing::warn!("DIKTYO_NO_FETCH=1：不對外抓取，只提供磁碟快取");
    } else {
        let active = sources.into_iter().filter(|s| !missing.contains_key(s.meta().id)).collect();
        scheduler::spawn(active, http, store.clone());
    }

    let bind = env("DIKTYO_BIND").unwrap_or_else(|| "127.0.0.1:8080".to_string());
    let app = api::router(api::AppState { store, sources: Arc::new(metas), started: chrono::Utc::now(), disabled: Arc::new(missing) });
    let listener = tokio::net::TcpListener::bind(&bind).await.with_context(|| format!("無法監聽 {bind}"))?;
    tracing::info!("儀表板：http://{bind}/   健康狀態：http://{bind}/api/health");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c().await.ok();
        })
        .await?;
    Ok(())
}
