# sudare

LaTeX を近似表示し、選択と編集ができる GPUI の部品。

仕様は [docs/spec.md](docs/spec.md) を参照。仕様内のファイルと行は、特記がない限り fuzukue リポジトリ（コミット fa3e05a 前後）を指す。

## デモ

Windows では Rust と MSVC ビルドツールを準備し、リポジトリのルートから起動する。Linux では GPUI の X11 または Wayland の実行環境が必要。

```sh
cargo run --manifest-path crates/sudare-demo/Cargo.toml --locked
```

依存取得後は `--offline` を加えられる。数式や見出しをクリックすると、その範囲の LaTeX を編集できる。矢印またはクリックで離れると組版に戻る。`Show full source` で全文ソースに切り替えられる。画面下の件数と標準エラー出力で、編集イベントとデモ側のバッファの一致を確認できる。

`sudare-gpui` の `SudaRe` は `SourceEdit { range, replacement }` を送る。`range` は編集前の UTF-8 バイト範囲。ホストは同じ初期ソースにイベントを発生順に適用する。通常の入力と貼り付け、削除、undo／redo がこのイベントを使う。日本語 IME の合成表示と取消は次の実装段階に含む。

## ライセンス

SudaRe 自体は [MIT](LICENSE-MIT) または [Apache-2.0](LICENSE-APACHE) を選べる。取り込んだ描画コードと依存ライブラリ、内蔵フォントの出典は [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) に記載。
