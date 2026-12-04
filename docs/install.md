# 導入ガイド

[READMEに戻る](../README.md#導入方法)

OS別の基本手順はREADMEにあります。 [Windows（MSI）](../README.md#windowsmsi) · [Linux（.deb）](../README.md#linux) · [macOS（Homebrew）](../README.md#macoshomebrew)

## Linuxの補足

通常の `apt install` では、EEW通知音の再生に使うALSAライブラリも推奨パッケージとして入ります。アンインストールは `sudo apt remove tuiquake` で行えます。

## macOS用の .pkg を使う

Intel Macは `tuiquake-{version}-macos-x86_64.pkg`、Apple Silicon Macは `tuiquake-{version}-macos-aarch64.pkg` を開きます。インストール後はターミナルで `tuiquake` と入力してください。

`.pkg` は未署名・未公証です。

## インストールせずに実行ファイルを使う

ダウンロードしたファイルの保存先で起動します。Linux・macOSでは実行権限を付けてから起動します。
LinuxではALSAがなくても起動でき、EEWの通知に端末ベルを選べます。組み込み音の再生には `libasound.so.2` を使います。組み込み音を選択済みでALSAが見つからない場合や音声出力を開けない場合は、端末ベルに切り替わります。

- **Windows x86-64（PowerShell）** — `.\tuiquake-{version}-windows-x86_64.exe`
- **Linux x86-64・ARM64** — `chmod +x ./tuiquake-{version}-linux-$(uname -m) && ./tuiquake-{version}-linux-$(uname -m)`
- **macOS Intel** — `chmod +x ./tuiquake-{version}-macos-x86_64 && ./tuiquake-{version}-macos-x86_64`
- **macOS Apple Silicon** — `chmod +x ./tuiquake-{version}-macos-aarch64 && ./tuiquake-{version}-macos-aarch64`

## ダウンロードしたファイルを検証する

配布ファイルと同じリリースの `SHA256SUMS.txt` を、同じフォルダに保存します。

- **Windows（PowerShell）** — MSIなら `Get-FileHash -Algorithm SHA256 .\tuiquake-0.2.0-windows-x86_64.msi`、EXEなら `Get-FileHash -Algorithm SHA256 .\tuiquake-0.2.0-windows-x86_64.exe` を実行します。表示された値を `SHA256SUMS.txt` の同じファイル名の行と照合します。ハッシュの英字は大文字・小文字を区別しません。
- **Linux** — `sha256sum --ignore-missing -c SHA256SUMS.txt`
- **macOS** — `shasum -a 256 -c --ignore-missing SHA256SUMS.txt`

Linux・macOSでは、一致したファイルの横に `OK` と表示されます。

## 更新を確認する

起動時にGitHub Releasesで新版を1回確認します。新版があると「5 アプリ情報」に `↑更新` のステータスが付きます。タブを開いて Enter を押すと、ブラウザーでリリースページが開かれますので、アップデートしてください。

## 初回起動と設定

ライブ情報の取得にはインターネット接続が必要です。起動画面で地図の描画方式を選んでください。画像地図にはSixelかKittyに対応したターミナルが必要です。 [画像描画対応ターミナル一覧](terminals.md)

画像描画を含めて動作を確認したのは、WindowsのWindows Terminalと、Raspberry Pi OSのfoot・Rio Terminalです。作者によるmacOS実機での確認は残っています。 [Windows Terminal](https://learn.microsoft.com/ja-jp/windows/terminal/) · [foot](https://codeberg.org/dnkl/foot) · [Rio Terminal](https://rioterm.com/)

`4` で設定を開き、`↑` `↓` で項目を選びます。`←` `→` または `Space` で値を変更すると、アプリが自動で保存します。

- 描画方式を「自動」にすると、次の起動時に選択画面が開きます。方式を指定するとその場で切り替わります。起動時に地図をどの範囲で開くかも設定できます。
- 震度は初期設定で観測点を震度別に表示します。都道府県別にまとめたり、地域別の表示に切り替えたりできます。
- 地震履歴の初期値は10行です。5 / 10 / 20 / 30行、または端末の高さに合わせる「自動」を選べます。
- 通知音に対応したバージョンの初回起動時は、アップデートした場合も通知音を選べます。初期選択は「オフ」です。「警報のみ」と「予報と警報」は、それぞれ組み込み音と端末ベルから選べます。
- 「予報と警報」を選ぶと、初回画面の `←` / `→` で予報通知の最低震度を1〜4から選べます。初期値は1です。通知音の種類と最低震度はあとから設定で変更できます。
- 予報の通知は、同じ地震の推定最大震度が設定値に初めて達した報で鳴ります。警報の通知は最初に警報を受信したときに鳴り、予報通知の最低震度に左右されません。
- 組み込み音は初回画面の `F` または設定の通知音の行の `Enter` で予報音、`T` で警報音を試聴できます。端末ベルを選択中は `T` で試聴できます。ベルが鳴るかどうかは端末の設定によります。

## ターミナルの表示を調整する

### 地図に隙間が出る、文字の桁がずれる

Windows Terminalでは、「設定 → 使用中のプロファイル → 外観 → フォント フェイス」を開き、まず既定の `Cascadia Mono` を選んでください。日本語の字形はターミナルが別のフォントで補います。 [Windows Terminalの外観設定](https://learn.microsoft.com/ja-jp/windows/terminal/customize-settings/profile-appearance)

日本語を含む等幅フォントも選べます。

- **BIZ UDGothic** — Windowsでインストール済みなら、そのまま選べます。 [BIZ UDGothicの情報](https://learn.microsoft.com/ja-jp/typography/font-list/biz-udgothic)
- **HackGen Console** — Windows Terminalで日本語と罫線を揃えたいときの候補です。半角と全角が1:2になる、名前に `35` が付かない版を選んでください。 [HackGenの公式配布](https://github.com/yuru7/HackGen/releases/latest)
- **Noto Sans Mono CJK JP** — footで動作を確認しています。Windows Terminalでは「非等幅フォント」と表示され、表示が崩れます。 [Noto CJKの公式配布](https://github.com/notofonts/noto-cjk)

### 地図が「画像で」表示されない

ターミナルが Sixel または Kitty に対応しているか確認してください。設定画面の地図表示方法、もしくは`--map text` で文字地図を選べます。文字地図と Unicode Braille は現状非推奨(調整中)です。この2方式では観測点の震度は一覧に表示されます。
