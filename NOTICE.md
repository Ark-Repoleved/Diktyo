# 授權與出處

- ΔΙΚΤΥΟ 是 [World Monitor](https://github.com/koala73/worldmonitor)（AGPL-3.0）的非官方精簡重寫，
  來源端點與部分正規化規則參考自原專案，因此同樣以 **AGPL-3.0-only** 釋出（見 `LICENSE`）。
  若你把它架成對外的網路服務，必須向使用者提供對應的原始碼。
- `web/vendor/leaflet.*` 來自 Leaflet 1.9.4，BSD-2-Clause，授權全文見 `web/vendor/LICENSE-leaflet.txt`。
- `web/vendor/countries-50m.json` 是 Natural Earth 1:50m 國界（公有領域），由 world-atlas 2.0.2 轉為 TopoJSON（ISC，見 `web/vendor/LICENSE-world-atlas.txt`）。
- `web/vendor/fonts/` 是 Sofia Sans 與 Sofia Sans Extra Condensed（SIL Open Font License 1.1，見 `web/vendor/fonts/LICENSE-Sofia-Sans-OFL.txt`），取自 Fontsource 5.3.1。
- 介面中的 ISO 3166 三碼轉兩碼對照表取自 i18n-iso-countries 7.14.0（MIT）。
- 地圖、字型與所有前端資源都內嵌在執行檔裡，瀏覽器不會向任何第三方網站發出請求。
- 各資料來源的著作權與使用條款屬於各發布機關，再利用時請依各機關規定標示出處。
- 「World Monitor」名稱、`worldmonitor.app` 網域與相關標誌屬原作者所有，AGPL 授權不包含這些權利。
  本專案依原專案的商標政策，只以「Based on World Monitor」的方式說明出處，不代表與原專案有任何隸屬或背書關係。
