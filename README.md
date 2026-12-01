# sudare

LaTeX を近似表示し、選択と編集ができる GPUI の部品。

仕様は [docs/spec.md](docs/spec.md) を参照。仕様内のファイルと行は、特記がない限り fuzukue リポジトリ（コミット fa3e05a 前後）を指す。

## デモ

Windows では Rust と MSVC ビルドツールを準備し、リポジトリのルートから起動する。Linux では GPUI の X11 または Wayland の実行環境が必要。

```sh
cargo run --manifest-path crates/sudare-demo/Cargo.toml --locked
```

依存取得後は `--offline` を加えられる。数式や見出しをクリックすると、その範囲の LaTeX を編集できる。矢印またはクリックで離れると組版に戻る。`Show full source` で全文ソースに切り替えられる。`Dark theme` と `Light theme` で配色を切り替えられる。画面下の件数と標準エラー出力で、編集イベントとデモ側のバッファの一致を確認できる。

`sudare-gpui` の `SudaRe` は `SourceEdit { range, replacement }` を送る。`range` は編集前の UTF-8 バイト範囲。ホストは同じ初期ソースにイベントを発生順に適用する。通常の入力と貼り付け、削除、undo／redo がこのイベントを使う。

IME の変換途中の文字列は、開いた数式や見出しのソースでも、キャレット位置または選択範囲に下線付きで表示する。確定してソースが変わると、ホストには置換イベントが一件届き、undo 一回で合成の開始前のソースに戻る。変換中の undo は合成を取り消し、元の選択範囲と選択方向を復元する。取り消した合成から編集イベントと履歴は生じない。

OS の IME を使わずに合成表示を確認するには、デモの起動コマンドの末尾に `-- --ime-sample` を付ける。見出しの一部を仮の変換文字列に置き換え、編集件数は 0 のまま表示する。

混在表示で数式のソースを編集中は、組版できる式の小さなプレビューを画面下部に表示する。`-- --ime-formula-sample` で、数式の一部を合成文字列に置き換えたときのプレビューを確認できる。

## ホストの配色

`SudaRe::new` の既定は `Theme::light()`。ホストは `Theme::dark()` や独自の `Theme` を組み立て、`editor.update(cx, |view, cx| view.set_theme(theme, cx))` で配色を適用できる。切り替えてもソース、選択、合成中の入力は維持される。

### fuzukue の配色に合わせる例

fuzukue の `appearance.rs` は外観パレットとエディタのハイライトテーマを組み立て、`source.rs` はソースエディタの言語を指定する。次の例では、ホスト側で外観とハイライトテーマから SudaRe 用の色を取り出す。本文のキャレットにはホストの `caret`、数式ソースと見出しソースには、それぞれハイライトの `function` と `keyword` の色を使う。ハイライトに色指定がない場合と全文ソース表示では `caret` を使う。

```rust
use gpui_kit::{Rgba, component::Theme as HostTheme};
use sudare_gpui::{CursorColors, Theme};

fn sudare_theme(host: &HostTheme) -> Theme {
    let highlight = &host.highlight_theme.style;
    let source_background = host.background.blend(
        highlight.editor_background.unwrap_or_else(|| host.input_background()),
    );
    let syntax_color = |name: &str| {
        highlight.syntax.style(name).and_then(|style| style.color).map(Rgba::from)
    };

    Theme {
        background: host.background.into(),
        text: host.foreground.into(),
        muted_text: host.muted_foreground.into(),
        heading: host.link.into(),
        formula_ink: host.foreground.into(),
        source_background: source_background.into(),
        source_text: highlight.editor_foreground.unwrap_or(host.foreground).into(),
        selection: host.selection.into(),
        cursor: host.caret.into(),
        cursor_colors: CursorColors {
            prose: Some(host.caret.into()),
            formula_source: syntax_color("function"),
            heading_source: syntax_color("keyword"),
        },
        ime_underline: host.caret.into(),
        preview_background: host.popover.into(),
        preview_text: host.popover_foreground.into(),
        border: host.border.into(),
    }
}
```

組み込みテーマでは、本文、見出し、ソース、数式とそのプレビューを描く色が、それぞれの背景に対して最低 4.5:1 のコントラスト比を満たすことをテストする。独自の色を指定する場合は、選択背景に重なるソース色と数式の描画色も確認する。

## ライセンス

SudaRe 自体は [MIT](LICENSE-MIT) または [Apache-2.0](LICENSE-APACHE) を選べる。取り込んだ描画コードと依存ライブラリ、内蔵フォントの出典は [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) に記載。
