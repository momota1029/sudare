# sudare

LaTeX を近似表示し、選択と編集ができる GPUI の部品。

仕様は [docs/spec.md](docs/spec.md) を参照。仕様内のファイルと行は、特記がない限り fuzukue リポジトリ（コミット fa3e05a 前後）を指す。

## デモ

Windows では Rust と MSVC ビルドツールを準備し、リポジトリのルートから起動する。Linux では GPUI の X11 または Wayland の実行環境が必要。

```sh
cargo run --manifest-path crates/sudare-demo/Cargo.toml --locked
```

依存取得後は `--offline` を加えられる。数式や見出しをクリックすると、その範囲の LaTeX を編集できる。矢印またはクリックで離れると組版に戻る。`Show full source` で全文ソースに切り替えられる。画面下の件数と標準エラー出力で、編集イベントとデモ側のバッファの一致を確認できる。

`sudare-gpui` の `SudaRe` は `SourceEdit { range, replacement }` を送る。`range` は編集前の UTF-8 バイト範囲。ホストは同じ初期ソースにイベントを発生順に適用する。通常の入力と貼り付け、削除、undo／redo がこのイベントを使う。

IME の変換途中の文字列は、開いた数式や見出しのソースでも、キャレット位置または選択範囲に下線付きで表示する。確定してソースが変わると、ホストには置換イベントが一件届き、undo 一回で合成の開始前のソースに戻る。変換中の undo は合成を取り消し、元の選択範囲と選択方向を復元する。取り消した合成から編集イベントと履歴は生じない。

OS の IME を使わずに合成表示を確認するには、デモの起動コマンドの末尾に `-- --ime-sample` を付ける。見出しの一部を仮の変換文字列に置き換え、編集件数は 0 のまま表示する。

混在表示で数式のソースを編集中は、組版できる式の小さなプレビューを画面下部に表示する。`-- --ime-formula-sample` で、数式の一部を合成文字列に置き換えたときのプレビューを確認できる。

## ライセンス

SudaRe 自体は [MIT](LICENSE-MIT) または [Apache-2.0](LICENSE-APACHE) を選べる。取り込んだ描画コードと依存ライブラリ、内蔵フォントの出典は [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) に記載。
