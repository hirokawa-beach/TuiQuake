# TuiQuake

<p><img src="docs/media/tuiquake-icon.png" alt="" width="120" align="middle"> <img src="docs/media/tuiquake-logo.svg" alt="TuiQuake" width="440" align="middle"></p>

日本の地震情報、緊急地震速報、津波情報をターミナルエミュレーター(以後ターミナルと呼ぶ)上で確認できます。

[![CI](https://github.com/hirokawa-beach/TuiQuake/actions/workflows/ci.yml/badge.svg)](https://github.com/hirokawa-beach/TuiQuake/actions/workflows/ci.yml)
[![GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-3b769b)](LICENSE)
[![Releases](https://img.shields.io/github/v/release/hirokawa-beach/TuiQuake?display_name=tag)](https://github.com/hirokawa-beach/TuiQuake/releases)

> **非公式の閲覧用アプリです。** 配信や通信による遅延・欠落があります。防災時は気象庁・自治体の公式情報を確認してください。

> [!IMPORTANT]
> Unicode Brailleと文字地図は表示調整中です。地図を見るときは、SixelまたはKittyの画像描画に対応したターミナルでの利用を推奨します。 [画像対応ターミナル](#必要な環境)

## 目次

- [画面例](#画面例)
- [特長](#特長)・[v0.2.0の変更点](#v020の変更点)
- [導入方法](#導入方法)・[必要な環境](#必要な環境)
- [主なキー](#主なキー)
- [トラブルシュート](#トラブルシュート)
- [ドキュメント](#ドキュメント)・[ライセンス](#ライセンスとデータの出典)

## 画面例

<a href="docs/media/earthquakes-regions.png"><img src="docs/media/earthquakes-regions.png" alt="令和8年熊本地震の地域別表示。各区域の最大震度を色と数字で表示。" width="760"></a>

_表示している地震は過去のもの(令和8年熊本地震)です。_

**参考資料**　[気象庁の震度データベース](https://www.data.jma.go.jp/eqdb/data/shindo/index.html#20260728162715) / [令和8年熊本地震ポータル](https://www.jma.go.jp/jma/menu/20260728_kumamoto_jishin.html) / [気象庁の区域一覧](https://www.jma.go.jp/jma/kishou/know/jishin/joho/shindo-name.html)

<details>
<summary>観測点ごとの震度を見る</summary>

<a href="docs/media/earthquakes.png"><img src="docs/media/earthquakes.png" alt="令和8年熊本地震の観測点表示。震度1から7を観測した地点を色で表示。" width="760"></a>

地震タブで `V` を押すと、地域別と観測点別の表示を切り替えられます。

</details>

<details>
<summary>令和8年熊本地震のEEWを再生（第24報まで）</summary>

<a href="docs/media/eew-demo.mp4"><img src="docs/media/eew-demo-preview.png" alt="令和8年熊本地震の緊急地震速報。警報対象地域とP波・S波の推定波面を表示。" width="760"></a>

[EEWの再生動画を開く（MP4・約32秒・音声あり）](docs/media/eew-demo.mp4)

166列×46行の画面で、発表記録を第24報まで再現しています。第1報で予報音、第2報で警報音が鳴ります。

[気象庁の予報記録](https://www.data.jma.go.jp/eew/data/nc/fc_hist/2026/07/20260728162718/index.html) · [気象庁の警報記録](https://www.data.jma.go.jp/eew/data/nc/pub_hist/2026/07/20260728162718/reachtime/reachtime.html)

</details>

## 特長

- **地震履歴を見る。** 履歴から選んだ地震の震源と各地の震度を確認できます。地域ごとの最大震度と観測点ごとの記録を切り替えられます。
- **緊急地震速報（EEW）の更新を追う。** 受信した予報と警報を表示します。地図は警報の対象地域と地域ごとの推定震度を切り替えられます。
- **津波情報を確認する。** 大津波警報、津波警報、注意報、予報を沿岸線の色で示します。地域ごとの波高や第1波の見込みは、地図の横の一覧で確認できます。
- **軽い** TUIをRustで実装し、メモリ/CPU使用量を抑えています。

## v0.2.0の変更点

- EEWの通知に、予報音・警報音と端末ベルを選べるようにしました。予報通知の最低震度は1〜4で設定できます。
- P波とS波の色を見分けやすくしました。
- LinuxではALSAがなくても起動でき、端末ベルでEEWを通知できます。

## 導入方法

OSとCPUに合うファイルを選んでください。 [GitHub Releases](https://github.com/hirokawa-beach/TuiQuake/releases)

### Windows（MSI）

`tuiquake-{version}-windows-x86_64.msi` を開いてインストールします。新しいターミナルで `tuiquake` と入力してください。削除する場合は、Windowsの「インストールされているアプリ」からアンインストールできます。

> [!NOTE]
> Windows向けの `.msi` と `.exe` は未署名です。起動時にMicrosoft Defender SmartScreenの警告が出る場合があります。

### Linux

Ubuntu・Debian向けです。64ビットOSと `libc6 2.34` 以上が必要です。Raspberry Pi OSではBookworm以降の64ビット版を使ってください。

x86-64は `tuiquake_{version}_amd64.deb`、ARM64は `tuiquake_{version}_arm64.deb` をダウンロードします。保存先のフォルダで次を実行してください。コマンドがCPUに合うファイル名を選びます。

```bash
sudo apt install "./tuiquake_{version}_$(dpkg --print-architecture).deb"
tuiquake
```

### macOS（Homebrew）

Intel・Apple Siliconともに同じ手順です。Homebrew 5以前では `brew trust` の行を省いてください。初回はソースからビルドします。

```bash
brew tap hirokawa-beach/tuiquake https://github.com/hirokawa-beach/TuiQuake.git
brew trust --formula hirokawa-beach/tuiquake/tuiquake
brew install hirokawa-beach/tuiquake/tuiquake
tuiquake
```

[macOSの .pkg](docs/install.md#macos用の-pkg-を使う) · [実行ファイルを直接使う](docs/install.md#インストールせずに実行ファイルを使う) · [SHA256で検証する](docs/install.md#ダウンロードしたファイルを検証する) · [更新を確認する](docs/install.md#更新を確認する)

## 必要な環境

ライブ情報を見るにはインターネット接続が必要です。画像地図にはSixelかKittyに対応したターミナルを使い、初回起動時に描画方式を選んでください。 [画像描画対応ターミナル一覧](docs/terminals.md)

## 主なキー

| 操作                                        | キー                                            |
| ------------------------------------------- | ----------------------------------------------- |
| タブ移動                                    | 1 地震 / 2 EEW / 3 津波 / 4 設定 / 5 アプリ情報 |
| 地震履歴を選ぶ / 各地の震度をスクロール     | `↑` `↓` / `←` `→`                               |
| 地図を移動 / 拡大・縮小                     | `W` `A` `S` `D` / `+` `−`                       |
| 地震の震度表示を切り替え（地域別 / 観測点） | `V`                                             |
| 同時に出ているEEWから地図に表示する速報を選ぶ | `↑` `↓`                                        |
| EEWの地図を切り替え（警報対象 / 推定震度）  | `V`                                             |
| 津波の地図を切り替え（全国 / 対象沿岸）     | `Z`                                             |
| 文字で詳細を表示                            | `I`                                             |
| 地震・津波の手動更新 | `R`                                            |
| 今のタブの操作を確認                        | `H`                                             |
| 終了の確認を開く                            | `Q`（`Y` で終了、`N` / `Esc` で戻る）              |

狭い端末では `B` で地震履歴と地図を切り替えられます。`4` で描画方式や通知音などを変更できます。 [初回起動と設定](docs/install.md#初回起動と設定)

## トラブルシュート

- **地図に隙間が出る、文字の桁がずれる**　Windows Terminalでは、まず既定の等幅フォント `Cascadia Mono` を試してください。 [フォントの設定と選択肢](docs/install.md#ターミナルの表示を調整する)
- **画像地図が表示されない**　[ターミナルのSixel・Kitty対応](docs/terminals.md)を確認してください。設定画面か `--map text` で文字地図に切り替えられます。
- **不具合を報告する**　「5 アプリ情報」のバージョン、端末、描画方式と、問題が出たときの操作を添えてください。 [GitHub Issues](https://github.com/hirokawa-beach/TuiQuake/issues)

## ドキュメント

- [導入ガイド](docs/install.md) — 実行ファイルの直接利用、SHA256検証、初回設定
- [仕組みと配信](docs/architecture.md) — 接続方式、配信元、EEW・津波の表示仕様
- [ビルドと開発](docs/build.md) — ソースビルド、CLIコマンド、地図データの再生成
- [データの出典とライセンス](docs/data-sources.md) — 提供元・利用条件・地図データの加工

## English

Download the package for your operating system and CPU from [GitHub Releases](https://github.com/hirokawa-beach/TuiQuake/releases), then follow the [installation guide](#導入方法).

TuiQuake is a Japanese-language terminal app for browsing earthquakes, station-level seismic intensity, earthquake early warnings, and tsunami bulletins. It offers Sixel, Kitty, and text maps.  
It is an unofficial viewer. For safety decisions, consult official information from the JMA or local authorities.

## ライセンスとデータの出典

TuiQuakeのコードは [GPL-3.0-only](LICENSE) です。依存ライブラリのライセンスは [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt) に記載しています。

配信はWolfx ProjectとP2P地震情報を利用しています。地図と走時表には気象庁・国土交通省・Natural Earthのデータを使用しています。 [出典と利用条件の一覧](docs/data-sources.md#データの出典)
