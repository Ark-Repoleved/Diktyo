# ΔΙΚΤΥΟ（diktyo）

[English](README.md) | 繁體中文

名稱取自希臘文 ΔΙΚΤΥΟΝ ΟΥΡΑΝΟΥ（天網）的縮寫 ΔΙΚΤΥΟ（網）。

以官方與大型穩定來源為主的情勢儀表板，基於 [World Monitor](https://github.com/koala73/worldmonitor) 以 Rust 精簡重寫。
**這是非官方專案，與 World Monitor 及其作者沒有隸屬關係**；「World Monitor」名稱屬原作者，本專案只用於說明出處。
只保留**政府機關、國際組織與大型穩定來源**，除 UCDP 外都不需要 API 金鑰，編譯成單一執行檔：
定時抓取 → 正規化 → 記憶體與磁碟快取 → REST API ＋ 內嵌的網頁地圖。

原專案約 200 萬行 TypeScript、1,430 個來源主機；這個版本約 4,000 行 Rust、21 個來源。

## 介面

- **總覽列**：天災、安全、資安、經濟各一格。前三格顯示嚴重以上事件數（資安是近 7 日新增的遭利用漏洞數）、
  各嚴重度的分布，以及目前最重要的一則；經濟格顯示 EUR/USD 與美國、歐元區政策利率。點一下會切換地圖圖層與右側分頁。
- **地圖**：國界來自內嵌的 Natural Earth 資料，不需要連到任何圖磚服務。實心圓點是天災，空心圓圈是安全事件，
  方形是網路中斷與路由異常（IODA、RIPE NCC），放在該國中心；顏色與大小都代表嚴重度。美國旅遊警示第 3、4 級的國家會整國上色。介面本身不用彩色，所以畫面上有顏色的地方一定是資料。
- **即時提示，每一項都對應資料**：陰影是此刻的夜間區域，晨昏線每分鐘重算；6 小時內的事件會有擴散圈；
  開著頁面時新出現的項目會標「新」15 分鐘；頁首顯示 UTC、本地時間，以及距離上次同步幾秒。
- **國家頁**：點地圖上的國家，右側會顯示該國的美英旅遊警示、國界內的天災與安全事件、網路中斷、
  經濟與人道指標，以及標題提到該國的新聞。新聞是用英文國名比對，可能有遺漏或誤判。
- **地圖上的篩選**：圖層（天災、安全、網路、旅遊警示）、最低等級、時間範圍（24 小時、7 天、30 天、全部）。時間範圍也會套用到總覽數字與清單。
- **選取事件**：點圓點或清單列會開啟詳情，附座標與 UTC 時間；被選取的圓點會有框線標示。地圖角落顯示游標所在的座標。
- **重點**：把各來源警戒以上的項目合在一起，同一等級內輪流列出各來源，每個來源最多 3 則。
- **語言**：右上角切換繁體中文與英文，預設依瀏覽器語言，也可以用 `?lang=zh` 或 `?lang=en` 指定。
  來源原文（例如 USGS 的地名、新聞標題）維持原文；程式產生的文字、國名、貨幣名稱會跟著語言切換。
- **夜間與日間主題**：預設為深色，右上角可切換成淺色（也可以用 `?theme=light` 或 `?theme=dark` 指定），選擇會記在瀏覽器裡。
- **字型**：內文用 Sofia Sans，品牌字和大數字用 Sofia Sans Extra Condensed。

嚴重度分五級（資訊、注意、警戒、嚴重、危急），由各來源自己的等級換算而來，是為了篩選與排序方便，不同來源之間只能粗略比較。
為了讓總覽反映全球情勢，美國氣象警報與資安來源的等級刻意調低一級（例如 CVSS 重大漏洞在確認遭利用前只算「警戒」）。

## 下載

到 GitHub 的 Releases 頁面下載對應平台的檔案：

| 平台 | 檔案 |
|---|---|
| Linux x64 | `diktyo-<版本>-linux-x64.tar.gz` |
| Linux arm64 | `diktyo-<版本>-linux-arm64.tar.gz` |
| Windows x64 | `diktyo-<版本>-windows-x64.zip` |

三個都是單一執行檔，不需要安裝其他套件。Linux 版是靜態連結的，任何發行版都能直接執行。

**Linux**

```bash
tar xzf diktyo-0.1.0-linux-arm64.tar.gz
cd diktyo-0.1.0-linux-arm64
./diktyo --once
./diktyo
```

**Windows**（在 PowerShell 或「命令提示字元」裡執行，不要直接雙擊）

```powershell
Expand-Archive diktyo-0.1.0-windows-x64.zip
cd diktyo-0.1.0-windows-x64\diktyo-0.1.0-windows-x64
.\diktyo.exe --once
$env:DIKTYO_USER_AGENT = "diktyo/0.1 (you@example.com)"
.\diktyo.exe
```

啟動後用瀏覽器開 <http://127.0.0.1:8080/>，按 Ctrl+C 結束。

Windows 版沒有程式碼簽章，第一次執行時 SmartScreen 可能會跳出「Windows 已保護您的電腦」，
確認檔案來自你自己的 GitHub Release、且 SHA-256 與 `.sha256` 檔相符後，選「其他資訊」→「仍要執行」。
預設只監聽本機（127.0.0.1），不會觸發防火牆詢問；若把 `DIKTYO_BIND` 改成 `0.0.0.0:8080`，Windows 防火牆會詢問是否允許。

## 從原始碼建置

```bash
cargo build --release
DIKTYO_USER_AGENT="diktyo/0.1 (you@example.com)" ./target/release/diktyo
# 開啟 http://127.0.0.1:8080/
```

先檢查每個來源在你的網路環境下能不能抓到：

```bash
./target/release/diktyo --once   # 每個來源抓一次並列出結果
./target/release/diktyo --list   # 列出來源
cargo test                       # 解析器單元測試
```

| 環境變數 | 預設 | 說明 |
|---|---|---|
| `DIKTYO_BIND` | `127.0.0.1:8080` | 監聽位址。要對外服務請自行加上反向代理與存取控制 |
| `DIKTYO_DATA_DIR` | `./data` | 磁碟快取目錄；設為 `none` 則只放記憶體 |
| `DIKTYO_USER_AGENT` | 內建字串 | 對外請求的 User-Agent。NOAA 要求附聯絡方式 |
| `DIKTYO_DISABLE` | 空 | 要停用的來源 id，逗號分隔 |
| `DIKTYO_NO_FETCH` | 空 | 設為 `1` 時不對外抓取，只提供磁碟快取 |
| `UCDP_ACCESS_TOKEN` | 空 | UCDP 存取權杖。沒設定時 `ucdp_events` 顯示為「未設定金鑰」，不影響其他來源 |

這些變數也可以寫在執行檔旁或目前目錄的 `.env` 檔，一行一個 `KEY=VALUE`，`#` 開頭的行是註解。
系統裡已經設定的變數優先於檔案。日誌只會記下讀了哪個檔、設了幾個變數，不會印出值。
`.env` 已列在 `.gitignore`，權杖放在裡面不會被誤 commit。

```
UCDP_ACCESS_TOKEN=你的權杖
DIKTYO_BIND=127.0.0.1:8080
```

## 資料來源

| id | 領域 | 發布機關 | 內容 | 更新間隔 |
|---|---|---|---|---|
| `usgs_earthquakes` | 天災 | 美國地質調查所 | 近 7 日規模 4.5 以上地震 | 5 分 |
| `gdacs` | 天災 | GDACS（聯合國／歐盟執委會） | 橙色與紅色災害警報 | 15 分 |
| `nasa_eonet` | 天災 | NASA EONET | 野火、風暴、火山等進行中事件 | 30 分 |
| `noaa_nws_alerts` | 天災 | 美國國家氣象局 | 嚴重與極端氣象警報 | 10 分 |
| `smithsonian_gvp` | 天災 | 史密森尼學會全球火山計畫／USGS | 每週火山活動報告 | 6 時 |
| `advisories_us` | 安全 | 美國國務院 | 旅遊警示（1–4 級） | 1 時 |
| `advisories_uk` | 安全 | 英國外交部 | 旅遊建議最近更新（無等級） | 1 時 |
| `taiwan_mnd` | 安全 | 中華民國國防部 | 臺海周邊共機、共艦每日統計 | 1 時 |
| `unhcr_displacement` | 安全 | 聯合國難民署 | 各國流離失所與收容人數（年度） | 1 日 |
| `usni_fleet` | 安全 | USNI News（民間） | 美國海軍主力艦每週部署，位置只到區域 | 6 時 |
| `ucdp_events` | 安全 | 烏普薩拉大學 UCDP | 最新月度候選版的武裝衝突事件（需權杖） | 1 日 |
| `worldbank` | 經濟 | 世界銀行 | GDP 成長、通膨、失業、能源進口依存、再生能源占比 | 1 日 |
| `imf_weo` | 經濟 | 國際貨幣基金 | 當年與次年的成長、通膨、債務、經常帳預測 | 1 日 |
| `ecb_fx` | 經濟 | 歐洲中央銀行 | 歐元參考匯率 | 6 時 |
| `bis_policy_rates` | 經濟 | 國際清算銀行 | 20 個經濟體的央行政策利率 | 12 時 |
| `ember_electricity` | 經濟 | Ember（能源智庫） | 各國最新月份的發電結構（整批 CSV） | 1 日 |
| `cisa_kev` | 資安 | 美國 CISA | 已知遭利用漏洞目錄最近新增 | 1 時 |
| `nist_nvd` | 資安 | 美國 NIST | 近 7 日 CVSS Critical 漏洞 | 2 時 |
| `ioda_outages` | 資安 | 喬治亞理工學院 IODA | 近 24 小時各國網路中斷 | 30 分 |
| `ripe_routing` | 資安 | RIPE NCC | 36 國可見 IPv4 前綴數相對 7 日基準的下降 | 1 時 |
| `news_wires` | 新聞 | Reuters、AP、BBC、DW、France 24、UN News | 頭條標題與連結（不存內文） | 10 分 |

說明：

- 不是政府或國際組織的來源：`ioda_outages`、`ucdp_events`（學術）、`usni_fleet`、`ember_electricity`、`ripe_routing`（民間非營利）、`news_wires`（媒體）。
  不想要的可用 `DIKTYO_DISABLE=id1,id2` 關掉。
- `usni_fleet` 解析 USNI 每週的艦隊追蹤文章。美國海軍不公布艦艇即時位置，這份週報只寫到海域或港口，
  地圖標記是該區域的中心點。對不到已知區域的標題不會上地圖，會記在該來源的 `unmapped_regions`。
- `ucdp_events` 的權杖要寫信向 UCDP 申請（免費），說明見 <https://ucdp.uu.se/apidocs/>，信件草稿在 `docs/ucdp-token-request.md`。
- `ember_electricity` 一次下載整份全球 CSV（檔案較大），所以一天只抓一次。Ember 的 API 需要註冊金鑰，這裡沒有使用。
- Reuters 與 AP 沒有公開 RSS，沿用原專案的做法經由 Google News 的 `site:` 查詢取得，連結會先導向 Google News。
- `taiwan_mnd` 是解析國防部公開網頁（沒有 API），版面改動時需要調整 `src/sources/mnd.rs`。
  地圖上的標記固定放在海峽中段，只是示意，不是事件位置。

### 這一版沒有納入的官方來源

| 來源 | 原因 |
|---|---|
| FRED、美國 EIA、GIE AGSI+ 天然氣庫存、NASA FIRMS | 需要免費註冊的 API 金鑰 |
| Cloudflare Radar 網路中斷 | 需要 API 權杖 |
| 澳洲 Smartraveller 旅遊警示 | 網站不回應程式發出的請求，只有瀏覽器打得開 |
| 原專案的新聞 RSS（約 990 個）、Telegram、X、直播、預測市場、AIS／ADS-B | 不屬於官方或大型穩定來源 |
| 國家不穩定指數（CII）、AI 摘要、帳號與付費功能、MCP、桌面版 | 不在這次重寫的範圍 |

## API

| 路徑 | 說明 |
|---|---|
| `GET /api/health` | 每個來源的狀態（`ok`／`stale`／`error`／`pending`／`disabled`）、最後更新時間、錯誤訊息 |
| `GET /api/events` | 地圖事件。參數：`domain`、`source`、`min_severity`（0–4）、`since_hours`、`limit` |
| `GET /api/events.geojson` | 同上，GeoJSON FeatureCollection |
| `GET /api/indicators` | 國家層級指標。參數：`source`、`id`、`country` |
| `GET /api/items` | 沒有座標的條目（警示、漏洞、新聞）。參數：`domain`、`source`、`min_severity`、`limit` |
| `GET /api/source/{id}` | 單一來源的完整快取內容 |

`domain` 為 `natural`、`security`、`economy`、`cyber`、`news`。
嚴重度是各來源自己的等級換算成 0–4，方便篩選，不同來源之間不能直接比較。
伺服器產生的標題是英文，對應的結構化欄位放在每筆資料的 `extra` 物件裡；指標同時有 `label`（中文）與 `label_en`。

## 運作方式

- 每個來源一個背景工作，依自己的間隔抓取；失敗時指數退避（最長 15 分鐘）。
- 抓取失敗時**保留上一次成功的資料**並標示為 `stale`，不會用空結果覆蓋。
- 每次成功都會寫入 `DIKTYO_DATA_DIR`，重啟後立即有資料可用。
- 一個來源壞掉不影響其他來源；狀態都在 `/api/health` 與儀表板的「來源」分頁。

## 新增來源

1. 在 `src/sources/` 新增模組：一個純函式 `parse(...) -> Result<Payload>`（附單元測試）加上 `impl Source`。
2. 在 `src/sources/mod.rs` 的 `registry()` 註冊。
3. 若要在兩種語言下都好讀，在 `web/index.html` 補上它的簡稱與標題組字方式。

需要金鑰的來源可以在 `SourceMeta` 的 `requires_env` 宣告環境變數。沒設定時該來源顯示為「未設定金鑰」，也不會被排程。

## 驗證狀態

- 解析器有 29 個單元測試，使用依各機關公開格式手寫的樣本資料。
- 開發環境無法連上這些機關的主機，所以**還沒有對真實端點做過端對端測試**。
  第一次執行請先跑 `--once`，若有來源失敗，錯誤訊息會指出是連線、HTTP 狀態還是格式問題。
- 把握度較低的：`ioda_outages`、`ripe_routing`（回應欄位依記憶撰寫）、`smithsonian_gvp`（feed 位址與座標欄位依記憶撰寫）、
  `imf_weo`（改用 IMF SDMX 3.0 API，查詢格式參考第三方說明）、`taiwan_mnd` 與 `usni_fleet`（網頁解析）。
- `usni_fleet`、`ember_electricity`、`ucdp_events` 的端點與欄位是照原專案現行程式碼移植的，把握度較高。

授權與出處見 [`NOTICE.md`](NOTICE.md)。

## 建置與發布（GitHub Actions）

`.github/workflows/build.yml` 只在手動啟動時執行：到 Actions 分頁選 **build**，按 **Run workflow**，輸入版本號（例如 `v0.1.0`）。它會：

1. 執行單元測試與 clippy 檢查；
2. 在 GitHub 的原生執行器上分別建置三個版本：
   - Linux x64（`ubuntu-24.04`）與 arm64（`ubuntu-24.04-arm`）：musl 靜態執行檔；
   - Windows x64（`windows-2025`）：靜態連結 C 執行階段，使用者不用另外裝 Visual C++ 可轉散發套件；
3. 確認執行檔能啟動（Linux 另外確認是靜態連結），打包成 `.tar.gz`（Linux）或 `.zip`（Windows），附 SHA-256 校驗檔，上傳為 workflow artifact。

4. 以你輸入的版本號，在這次執行的 commit 上建立 GitHub Release，附上三個平台的檔案。

版本號請與 `Cargo.toml` 的 `version` 保持一致。
