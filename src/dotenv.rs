//! 讀取 `.env` 檔：在 tokio 執行緒啟動前，把檔案裡的 `KEY=VALUE` 設成環境變數。
//!
//! 依序找執行檔所在資料夾與目前工作目錄的 `.env`。系統裡已經設定的變數優先，不會被檔案覆蓋；
//! 兩個位置都有同一個變數時，以執行檔旁那份為準。
//!
//! 格式：一行一個 `KEY=VALUE`；空行與 `#` 開頭的行略過；可以加 `export ` 前綴；
//! 值兩側成對的單引號或雙引號會去掉。不支援變數展開與跨行的值。

use std::path::{Path, PathBuf};

/// 解析 `.env` 內容，回傳 (變數名, 值)。格式不對的行會略過，並記下行號。
pub fn parse(text: &str) -> (Vec<(String, String)>, Vec<usize>) {
    let mut vars = Vec::new();
    let mut bad = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim_start).unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            bad.push(i + 1);
            continue;
        };
        let k = k.trim();
        if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || k.starts_with(|c: char| c.is_ascii_digit()) {
            bad.push(i + 1);
            continue;
        }
        let mut v = v.trim();
        let quoted = v.len() >= 2 && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')));
        if quoted {
            v = &v[1..v.len() - 1];
        } else if let Some(pos) = v.find(" #") {
            // 沒加引號時，空白後的 # 視為註解
            v = v[..pos].trim_end();
        }
        vars.push((k.to_string(), v.to_string()));
    }
    (vars, bad)
}

/// 載入結果：讀到的檔案、設了幾個變數、略過的行號。啟動後再寫進日誌（此時日誌還沒初始化）。
pub struct Loaded {
    pub path: PathBuf,
    pub set: usize,
    pub skipped_existing: usize,
    pub bad_lines: Vec<usize>,
}

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        out.push(dir.join(".env"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join(".env");
        if !out.iter().any(|q| same_file(q, &p)) {
            out.push(p);
        }
    }
    out
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// 必須在建立 tokio 執行環境之前呼叫：設定環境變數在多執行緒下並不安全。
pub fn load() -> Vec<Loaded> {
    let mut out = Vec::new();
    for path in candidates() {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let (vars, bad_lines) = parse(&text);
        let (mut set, mut skipped_existing) = (0, 0);
        for (k, v) in vars {
            if std::env::var_os(&k).is_some() {
                skipped_existing += 1;
            } else {
                std::env::set_var(&k, v);
                set += 1;
            }
        }
        out.push(Loaded { path, set, skipped_existing, bad_lines });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_forms() {
        let text = "\u{feff}# 註解\n\nUCDP_ACCESS_TOKEN=abc123\nexport DIKTYO_BIND = 0.0.0.0:9000\nA=\"quoted # not comment\"\nB='single'\nC=value # trailing\nD=\nnot a line\n1BAD=x\nE=a=b\n";
        let (vars, bad) = parse(text);
        let get = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("UCDP_ACCESS_TOKEN"), Some("abc123"));
        assert_eq!(get("DIKTYO_BIND"), Some("0.0.0.0:9000"));
        assert_eq!(get("A"), Some("quoted # not comment"));
        assert_eq!(get("B"), Some("single"));
        assert_eq!(get("C"), Some("value"));
        assert_eq!(get("D"), Some(""));
        assert_eq!(get("E"), Some("a=b"));
        assert_eq!(bad, vec![9, 10]);
    }
}
