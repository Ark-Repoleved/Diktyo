//! REST API 與內嵌的網頁儀表板。

use crate::model::{Domain, Indicator, Item, MapEvent};
use crate::sources::SourceMeta;
use crate::store::{Status, Store};
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use tower_http::compression::CompressionLayer;

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    pub sources: Arc<Vec<SourceMeta>>,
    pub started: chrono::DateTime<Utc>,
    /// 因缺少權杖而停用的來源 id → 原因
    pub disabled: Arc<std::collections::HashMap<&'static str, String>>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/{name}", get(asset))
        .route("/api/health", get(health))
        .route("/api/events", get(events))
        .route("/api/events.geojson", get(events_geojson))
        .route("/api/indicators", get(indicators))
        .route("/api/items", get(items))
        .route("/api/source/{id}", get(source))
        .layer(CompressionLayer::new())
        .with_state(state)
}

/// 內嵌的靜態檔：Leaflet（BSD-2-Clause）、Sofia Sans 字型（OFL-1.1）、
/// Natural Earth 國界（公有領域，world-atlas 轉成 TopoJSON，ISC），讓執行檔不依賴任何 CDN。
const ASSETS: &[(&str, &str, &[u8])] = &[
    ("leaflet.js", "text/javascript; charset=utf-8", include_bytes!("../web/vendor/leaflet.js")),
    ("leaflet.css", "text/css; charset=utf-8", include_bytes!("../web/vendor/leaflet.css")),
    ("countries-50m.json", "application/json", include_bytes!("../web/vendor/countries-50m.json")),
    ("sofia-sans-400.woff2", "font/woff2", include_bytes!("../web/vendor/fonts/sofia-sans-latin-400-normal.woff2")),
    ("sofia-sans-600.woff2", "font/woff2", include_bytes!("../web/vendor/fonts/sofia-sans-latin-600-normal.woff2")),
    ("sofia-sans-xc-600.woff2", "font/woff2", include_bytes!("../web/vendor/fonts/sofia-sans-extra-condensed-latin-600-normal.woff2")),
    ("sofia-sans-xc-greek-700.woff2", "font/woff2", include_bytes!("../web/vendor/fonts/sofia-sans-extra-condensed-greek-700-normal.woff2")),
];

async fn asset(Path(name): Path<String>) -> Response {
    match ASSETS.iter().find(|(n, _, _)| *n == name) {
        Some((_, content_type, body)) => {
            ([(header::CONTENT_TYPE, *content_type), (header::CACHE_CONTROL, "public, max-age=86400")], *body).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn index() -> Html<&'static str> {
    Html(include_str!("../web/index.html"))
}

#[derive(Deserialize, Default)]
pub struct Filter {
    domain: Option<String>,
    source: Option<String>,
    min_severity: Option<u8>,
    limit: Option<usize>,
    since_hours: Option<i64>,
    id: Option<String>,
    country: Option<String>,
}

impl Filter {
    /// 依 domain / source 篩出要讀取的來源。domain 寫錯時回 400，而不是默默回空陣列。
    fn pick<'a>(&self, sources: &'a [SourceMeta]) -> Result<Vec<&'a SourceMeta>, Response> {
        let domain = match self.domain.as_deref().filter(|d| !d.is_empty()) {
            Some(d) => Some(Domain::parse(d).ok_or_else(|| {
                bad_request("domain must be one of natural, security, economy, cyber, news")
            })?),
            None => None,
        };
        Ok(sources
            .iter()
            .filter(|m| domain.map(|d| m.domain == d).unwrap_or(true))
            .filter(|m| self.source.as_deref().filter(|s| !s.is_empty()).map(|s| s == m.id).unwrap_or(true))
            .collect())
    }
}

fn bad_request(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
}

async fn health(State(st): State<AppState>) -> Json<Value> {
    let now = Utc::now();
    let (mut ok, mut active) = (0, 0);
    let list: Vec<Value> = st
        .sources
        .iter()
        .map(|m| {
            let s = st.store.get(m.id);
            // 缺權杖而停用的來源不算進正常／總數
            let (status, error) = match st.disabled.get(m.id) {
                Some(reason) => (json!("disabled"), Some(reason.clone())),
                None => {
                    active += 1;
                    let status = s.status(m, now);
                    if status == Status::Ok {
                        ok += 1;
                    }
                    (json!(status), s.last_error.clone())
                }
            };
            json!({
                "id": m.id, "name": m.name, "name_en": m.name_en, "provider": m.provider, "domain": m.domain,
                "class": m.class, "homepage": m.homepage, "interval_secs": m.interval_secs,
                "status": status, "fetched_at": s.fetched_at, "last_attempt": s.last_attempt,
                "error": error, "records": s.payload.record_count(), "duration_ms": s.duration_ms,
                "requires_env": m.requires_env,
            })
        })
        .collect();
    let overall = if ok == active {
        "ok"
    } else if ok == 0 {
        "down"
    } else {
        "degraded"
    };
    Json(json!({ "status": overall, "now": now, "started": st.started, "ok_sources": ok, "total_sources": active, "sources": list }))
}

fn collect_events(st: &AppState, f: &Filter) -> Result<Vec<MapEvent>, Response> {
    let min = f.min_severity.unwrap_or(0);
    let cutoff = f.since_hours.filter(|h| *h > 0).map(|h| Utc::now() - Duration::hours(h));
    let mut out: Vec<MapEvent> = Vec::new();
    for m in f.pick(&st.sources)? {
        let snap = st.store.get(m.id);
        out.extend(
            snap.payload
                .events
                .iter()
                .filter(|e| e.severity >= min)
                .filter(|e| cutoff.map(|c| e.time.map(|t| t >= c).unwrap_or(false)).unwrap_or(true))
                .cloned(),
        );
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.time));
    out.truncate(f.limit.unwrap_or(2000).min(5000));
    Ok(out)
}

async fn events(State(st): State<AppState>, Query(f): Query<Filter>) -> Response {
    match collect_events(&st, &f) {
        Ok(v) => Json(json!({ "count": v.len(), "events": v })).into_response(),
        Err(r) => r,
    }
}

async fn events_geojson(State(st): State<AppState>, Query(f): Query<Filter>) -> Response {
    let list = match collect_events(&st, &f) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let features: Vec<Value> = list
        .into_iter()
        .map(|e| {
            json!({
                "type": "Feature", "id": e.id,
                "geometry": { "type": "Point", "coordinates": [e.lon, e.lat] },
                "properties": {
                    "source": e.source, "domain": e.domain, "kind": e.kind, "title": e.title,
                    "time": e.time, "severity": e.severity, "url": e.url, "magnitude": e.magnitude,
                },
            })
        })
        .collect();
    (
        [(header::CONTENT_TYPE, "application/geo+json")],
        Json(json!({ "type": "FeatureCollection", "features": features })),
    )
        .into_response()
}

async fn indicators(State(st): State<AppState>, Query(f): Query<Filter>) -> Response {
    let picked = match f.pick(&st.sources) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let country = f.country.as_deref().filter(|c| !c.is_empty()).map(str::to_ascii_uppercase);
    let mut out: Vec<Indicator> = Vec::new();
    for m in picked {
        let snap = st.store.get(m.id);
        out.extend(
            snap.payload
                .indicators
                .iter()
                .filter(|i| f.id.as_deref().filter(|x| !x.is_empty()).map(|x| x == i.id).unwrap_or(true))
                .filter(|i| country.as_deref().map(|c| c == i.country).unwrap_or(true))
                .cloned(),
        );
    }
    Json(json!({ "count": out.len(), "indicators": out })).into_response()
}

async fn items(State(st): State<AppState>, Query(f): Query<Filter>) -> Response {
    let picked = match f.pick(&st.sources) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let min = f.min_severity.unwrap_or(0);
    let mut out: Vec<Item> = Vec::new();
    for m in picked {
        let snap = st.store.get(m.id);
        out.extend(snap.payload.items.iter().filter(|i| i.severity >= min).cloned());
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.time));
    out.truncate(f.limit.unwrap_or(500).min(5000));
    Json(json!({ "count": out.len(), "items": out })).into_response()
}

async fn source(State(st): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(meta) = st.sources.iter().find(|m| m.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "unknown source", "known": st.sources.iter().map(|m| m.id).collect::<Vec<_>>() })))
            .into_response();
    };
    let snap = st.store.get(meta.id);
    Json(json!({
        "meta": meta, "status": snap.status(meta, Utc::now()), "fetched_at": snap.fetched_at,
        "error": snap.last_error, "payload": &*snap.payload,
    }))
    .into_response()
}
