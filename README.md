# MineServerCraft

友達間で Minecraft サーバー（Mod 入り対応）を持ち回りホストするための、GitHub Releases + Hamachi ベースのデスクトップランチャー（Tauri: Rust + React）。

※このリポジトリには **アプリのソースコードのみ** が含まれています（サーバーデータやトークンは含まれません）。

## 主な機能
- **複数サーバー対応**：プロファイル切替で複数のワールド／Mod サーバーを1つのアプリで管理
- **Git / gh / 7-Zip / Java インストール不要**：Java 17 (Adoptium Temurin JRE) を初回起動時に自動取得
- **排他ロック＆IP自動共有**：GitHub `state` ブランチの `status.json` による同時起動防止＋Hamachi IP (`25.x.x.x`) 自動取得＆ワンクリックコピー
- **2GB制限対応の自動分割＆世代バックアップ**：GitHub Releases API を使い、指定サイズ（デフォルト 1.5GB）ごとに自動分割アップロード・自動結合展開・直近N世代を自動保持
- **安全終了保護**：ウィンドウの `×` ボタン押下をフックし、`stop` コマンド送信 → ワールド保存 → アップロード → ロック解除まで完走

## クローンして使う手順
```powershell
git clone https://github.com/megamiel/mine-server-craft.git
cd mine-server-craft
npm install

# 開発モードで起動
npm run tauri dev

# 配布用 Windows インストーラー (.exe) をビルド
npm run tauri build
```
ビルドされたインストーラーは `src-tauri/target/release/bundle/nsis/` に出力されます。

## サーバーデータ置き場の準備（管理者のみ・1回だけ）
1. GitHub でデータ保存用の **プライベートリポジトリ** を作成（空でOK）
2. GitHub の **Settings > Developer settings > Personal access tokens > Fine-grained tokens** からトークンを発行
   - Repository access: 作成したプライベートリポジトリのみ選択
   - Repository permissions: **Contents: Read and write**
3. アプリの設定画面にオーナー名・リポジトリ名・トークンを入力して保存
4. 設定画面下部の **「初回アップロード（管理者向け）」** から既存のサーバーフォルダを選択してアップロード
