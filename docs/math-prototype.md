# 数式の構造選択を保つ組版試作

`sudare-math` は GPUI に依存しない実験用クレート。`sudare-gpui::SelectableMath` はその箱を描画する独立したコンポーネントで、通常の `SudaRe` 文書エディタは従来のまま。`math_compare` で両者を比較できる。

## ソースと選択

`parse_range(&Snapshot, SourceRange)` は文書の lexer token の範囲を再利用する。Text token は UTF-8 境界で数式 atom に分割する。独自 parser が分数、根号、添字、書体、括弧を構造化し、命令名・波括弧・空白・コメントは非描画の Syntax leaf に残す。各親の children は親範囲を順序どおりに分割する。全 leaf の source slice を連結すると、元の数式本文に戻る。

箱と描画 primitive の所有ノードは、編集前の元文書の半開 UTF-8 byte range を持つ。展開済み文字列のオフセットや UTF-16 オフセットへの変換はしない。マクロ展開に由来する多対一の位置対応は未実装で、未知命令は従来経路へ戻す。

`BoxNode::hit_test` は最も深い描画ノードへの path を返す。`Selection::grow` は同一範囲の wrapper を飛ばし、直近の異なる範囲を持つ祖先へ広げる。例えば `a → a+b → {a+b} → \\frac{a+b}{c}`。分子・添字の内容だけを選んだ段階でも、式は組版されたままになる。矩形は選んだ箱を囲む一個の矩形。任意の文字列ドラッグ選択や複数の離れた箱の同時選択は範囲外。

`SelectableMath::set_document(source, body_range, cx)` は文書内の絶対範囲を扱う。クリックで選択、Space で親へ拡大、Ctrl-C / Cmd-C で元ソースをコピーする。`request_replacement` は `sudare_core::SourceEdit` を emit し、host が適用する。適用後は host が新しい source と body range を `set_document` に渡す。古い path は毎回破棄する。低水準 `Selection` は作成元の不変な box tree にだけ使う契約。

## 組版とフォールバック

独自 layout は KaTeX の em 単位 metrics を `ratex-font 0.1.16` の `get_char_metrics` / `get_global_metrics` から読む。これは RaTeX と同じ生成済み metric table であり、RaTeX の parser/layout の呼出しではない。既存の `ratex-katex-fonts` から OFL フォントを読み、GPUI adapter が `ttf-parser` で outline を描く。既存のライセンス文書と通知を維持する。

TeX Appendix G を参考にした近似: atom class 間の mu spacing、単項 binary の再分類、math axis、分数の上下 shift と rule clearance、script の 1/0.7/0.5 倍率と上下の最小隙間、italic correction、大演算子と limits。delimiter/radical は Main/Size1–4 と extension piece を使用する。精密な cramped style、全数式用フォントコマンドは未実装。小文字 Greek の roman は通常 math italic、bold は Math-BoldItalic を使用する。

対応: ASCII 文字・数字、Greek、binary/relation と矢印、frac、上下添字、sqrt、left/right、accent、mathrm/mathbf、text 基本、sum/int と limits/nolimits、sin/cos/log/lim、明示間隔、行列と display 環境。添字・引数は group または一個の atom。color、root index、任意のマクロは未対応。入力は数式本文 64 KiB、構文の深さ 64 まで。

未対応・不正構文・glyph metric 不足では式全体を従来の `Formula::new`（RaTeX）へ渡す。RaTeX も失敗したら原文を表示する。その場合は構造選択を付けない。既存の RaTeX 描画を除去・変更しない。

## 再現

```sh
mkdir -p /var/tmp/sudare-math-build/tmp
CARGO_TARGET_DIR=/var/tmp/sudare-math-build/target TMPDIR=/var/tmp/sudare-math-build/tmp \
  RUST_FONTCONFIG_DLOPEN=1 cargo build --locked --offline -j2 -p sudare-demo --bin math_compare
python3 scripts/math-shot.py /var/tmp/sudare-math-build/target/debug/math_compare ../screenshots
CARGO_TARGET_DIR=/var/tmp/sudare-math-build/target TMPDIR=/var/tmp/sudare-math-build/tmp \
  cargo test --locked --offline -j2 --workspace
```

撮影には `Xvfb`、`xdotool`、ImageMagick の `import` が必要。`/tmp/.X11-unix` が書込み不可の Linux 環境でも動くように、pathname Unix listener と TCP を無効化し、abstract Unix socket を使う。ウィンドウが表示されてから focus と実際のクリック・Space 入力を送る。PNG は比較全体、atom、分子内容、波括弧込みの分子 group、分数全体、上付きだけの選択を記録する。

Linux で linker 名が不足する場合は libxcb.so.1、libxkbcommon.so.0、libxkbcommon-x11.so.0 への .so alias を一時ディレクトリに作り、LIBRARY_PATH に渡す。撮影は Xvfb 3840×2160×24 / 96 DPI と Mesa lavapipe。ソケットが使えなければ exit 77。終了後は作成した private target/tmp/link ディレクトリを削除する。

比較画面は固定幅・内容に応じた行高の実験用。初期15例を保った53例を8行ずつ並べ、RaTeX/source fallback も含む。通常エディタへの埋込み、IME、ドラッグ、アクセシビリティ、Windows 実機はこの試作の検証対象外。

## 第2段階: 伸張 delimiter と根号

\`left/right\` は内容の軸からの最大距離を使い、delimiterfactor=901、
delimitershortfall=5pt で必要高を決める。現在の小字サイズから本文サイズ、
Size1–4 を順に試し、それ以上は KaTeX の top/middle/bottom/repeat glyph を
組み立てる。brace は middle の上下を同数反復する。根号も Size4 を越えると
U+E001 / U+E000 / U+23B7 を組み立て、余剰高を本文上の clearance に配分する。
継ぎ目は 0.008em 重ねる。各 piece の描画所有者は元の delimiter/root ノードで、
新しいソース範囲は捏造しない。省略 delimiter の \`\\left.\` も範囲を保持する。

設計参照: [KaTeX delimiter](https://github.com/KaTeX/KaTeX/blob/main/src/delimiter.ts)
のサイズ列と factor/shortfall、
[旧 glyph radical recipe](https://github.com/KaTeX/KaTeX/blob/v0.6.0/src/delimiter.js)。
RaTeX の parser/layout は独自経路から呼び出さない。
比較デモは \`MATH_START=0,8,16,...\` で8行ずつ撮影できる。

## 第2段階: accent

`hat/bar/vec/dot/ddot/tilde/widehat/widetilde/overline/underline` を
元の引数を子に持つ accent ノードとして保持する。単一文字の nucleus は
同じ font metric の skew を使い、複数字の body は中央に配置する。
通常 accent の高さは body と x-height から決める。wide accent は
Size1–4 の幅を順に選び、最大幅を越える場合だけ glyph outline を横に伸ばす。
これは極端に長い wide accent に対する近似で、厳密な TeX のサイズ上限とは異なる。
overline/underline は本文との間に rule thickness の3倍の空きを置く。
選択は本文 → group → accent の元ソース範囲へ広がる。

## 第2段階: 記号・operator・text・間隔

矢印・集合・微分・量化記号・三点リーダーを追加した。notin は in と slash の合成。
sin/cos/log/lim は立体 operator として Op の字間を持ち、lim は display で
下限を中央に置く。limits/nolimits にも対応する。
text は braces の中の文字と空白、入れ子 braces、基本的な escaped 記号に対応する。
未対応 command や glyph は式全体を fallback へ戻す。
thin/medium/thick/negative thin space、quad/qquad/enspace と escaped space を
元の byte range を持つ非描画 box とする。明示 glue を挟んでも Bin の再分類は維持する。

## 第2段階: 行列

matrix/pmatrix/bmatrix/vmatrix/cases/aligned を環境ノードとして扱う。
& と行区切りは非描画 Syntax として残し、各 cell と row が元ソースを分割する。
cell → row → 環境全体へ選択が広がり、begin/end も最後の範囲に含む。
列幅は全行で共有し、matrix は中央、cases は左、aligned は右/左を交互に揃える。
matrix の本文は text style、aligned は display style。行 strut は
0.84em/0.36em、cases は1.2倍、aligned は行間0.3emを加える。
任意 array preamble、optional row skip、multicolumn は fallback。
列は非連続のソース範囲になるため、既存の単一 SourceRange の選択では
列全体の同時選択は提供しない。セルと行の構造選択、および各列の位置での
hit test を検証する。

## 第2段階: widget の高さ

canvas は組版済み Formula の実高に上下24pxを加えた高さ（最小84px）を使い、
選択状態ラベル24pxを別に確保する。デモ行も固定高を廃止した。
描画時の baseline 原点をクリック変換と共有し、4行の行列の8セルに対して
画面座標から元 byte range への hit をテストする。RaTeX fallback も同じ高さ計算を使う。

## 第2段階: 文書内 display block

`parse_document_node(snapshot, block)` は sudare-core の既存 Node を受け取る。
`Math(Brackets/DisplayDollar)` の `math_spans()` を使い、本文を cell/row、
開閉記号を含む全体を Equation 環境ノードにする。環境は core が既にまとめた
`Opaque(UnknownEnvironment)` の範囲を使う。文書の境界スキャナは追加しない。
`SelectableMath::set_document` は本文 range に加えて完全な display block range
も受け付ける。比較デモの41行目以降は日本語の前後文を持つ文書内の絶対範囲を渡す。

対応環境: equation / equation*、align / align*、gather / gather*、
multline / multline*、split、aligned、alignedat（必須の列ペア数1〜32のみ）。
display は display style の分数・sum を使う。align/aligned/split は
右/左を交互に揃える。gather は中央、multline は最初を左・最後を右・中間を中央に
置く。ただし版面の幅は API にないため、multline と tag の右端は環境の自然幅。
tag は括弧付きの基本 text として表示し、nonumber/notag/label は非描画の範囲に残す。
自動式番号・label の参照解決は未実装。optional placement、任意 row skip、
tag*、intertext、複数 tag、複雑な tag の中身は fallback。
core の通常文書エディタへの自動埋込みは行わず、独立コンポーネントの opt-in を維持する。

53例の比較と文書 byte range の選択を `scripts/math-shot.py` で取得する。
`MATH_START=40` と `48` は追加 display 例。RaTeX が source fallback に戻る行では
右列を組版品質の比較基準にできない。自動式番号を出す RaTeX との番号の差も仕様差。
