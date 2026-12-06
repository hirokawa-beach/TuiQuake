# データの出典とライセンス

[READMEに戻る](../README.md#ライセンスとデータの出典)

TuiQuakeのオリジナルコードは [GNU General Public License v3.0](../LICENSE)（GPL-3.0-only）です。配布バイナリの依存ライブラリのライセンスは [THIRD_PARTY_NOTICES.txt](../THIRD_PARTY_NOTICES.txt) に記載しています。

## データの出典

| データ | 提供元 | 規約 |
| --- | --- | --- |
| P波・S波の走時表 | 気象庁のJMA2001走時表をTuiQuake用に変換（[走時表の出典](https://www.data.jma.go.jp/eqev/data/bulletin/catalog/appendix/trtime/trt_j.html)） | [気象庁の利用規約](https://www.jma.go.jp/jma/kishou/info/coment.html) |
| 地震・EEW・津波 | Wolfx Project（[WebSocket][wolfx-ws] / [Open API][wolfx-api]） | [利用規約][wolfx-terms] |
| 予備配信 | [P2P地震情報 API][p2p-api] | [二次利用ガイドライン][p2p-terms] |
| 震度観測点・細分区域 | 気象庁（[観測点一覧][jma-stations] / [細分区域のGISデータ][jma-gis]） | [利用規約][jma-terms] |
| 津波予報区 | 気象庁（[予報区の案内][jma-tsunami] / [沿岸線GeoJSON][jma-tsunami-json]） | [利用規約][jma-terms] |
| 湖沼 | 国土交通省（[国土数値情報 W09・平成17年版][mlit-lakes]） | [利用規約][mlit-terms] |
| 周辺陸地 | [Natural Earth 1:50m Land][natural-land] | [利用条件（パブリックドメイン）][natural-terms] |

## 地図データの加工内容

- `data/stations.json` には震度観測点一覧から抽出した名前と座標を収録。位置情報のない観測点は文字詳細に表示。
- `data/regions.json` には地震情報の細分区域の名称・コード・ポリゴンを収録しています。共有境界をまとめて簡略化し、細い隙間を補正しています。ごく小さな島の輪郭は省略。
- `data/tsunami_coasts.json` には津波予報区の区域コードと沿岸線を収録。
- `data/lakes.json` には、面積10 km²以上の湖沼の輪郭を簡略化して収録。
- `data/surroundings.json` には、東経110〜159度・北緯18〜55度の陸地を収録。

元の地図と利用上の注意は公開元のページに記載されています。 [気象庁の予報区等GISデータ一覧][jma-gis]

再生成の手順は、[ビルドと開発](build.md#地図データの再生成)を参照してください。

[wolfx-ws]: https://wolfx.jp/docs/websocket/
[wolfx-api]: https://wolfx.jp/docs/open-api/
[wolfx-terms]: https://wolfx.jp/legal/terms/
[p2p-api]: https://www.p2pquake.net/develop/json_api_v2/
[p2p-terms]: https://www.p2pquake.net/secondary_use/
[jma-stations]: https://www.data.jma.go.jp/eqev/data/bulletin/shindo.html
[jma-gis]: https://www.data.jma.go.jp/developer/gis.html
[jma-terms]: https://www.jma.go.jp/jma/kishou/info/coment.html
[jma-tsunami]: https://www.jma.go.jp/jma/kishou/know/jishin/joho/tsunami-yohoku.html
[jma-tsunami-json]: https://www.jma.go.jp/bosai/common/const/geojson/tsunami.json
[mlit-lakes]: https://nlftp.mlit.go.jp/ksj/gml/datalist/KsjTmplt-W09-v2_2.html
[mlit-terms]: https://nlftp.mlit.go.jp/ksj/other/agreement_02.html
[natural-land]: https://www.naturalearthdata.com/downloads/50m-physical-vectors/50m-land/
[natural-terms]: https://www.naturalearthdata.com/about/terms-of-use/
