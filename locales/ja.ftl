## Ibis の日本語版は機械翻訳による草稿で、日本語に堪能な人による
## レビューはまだ行われていません（決定 0080）。
## ここにないメッセージは英語で表示されます。ja.from.json には、
## 各メッセージの翻訳元の英語が記録されています。
## その後に英語が変更されたメッセージは、`node scripts/translations.mjs stale ja` で確認できます。

-library-formats = BibTeX、BibLaTeX、CSL-JSON、RIS、CSV、EndNote XMLのいずれか
# The list of every command (Cmd+K or Ctrl+K, and >): one name wherever it is mentioned.
-commands-name = コマンド

## Engine errors: what went wrong, by code.

error-usage = 無効なコマンドです。
error-bad-input = 入力が無効です。
error-not-found = 一致する項目が見つかりませんでした。
error-source-unavailable = ライブラリを読み込めませんでした。
    .app = もう一度お試しください。
error-resource-limit = リクエストまたはその結果が大きすぎます。
error-newer-format = このデータは新しいバージョンのIbisで作成されました。Ibisをアップデートしてください。
error-internal = Ibisは操作を完了できませんでした。
    .app = もう一度お試しください。
error-cancelled = リクエストはキャンセルされました。

## Why, when the code alone cannot say.

reason-unknown-style = その名前のスタイルはありません。
reason-unknown-output = その IDの出力形式はありません。
reason-unknown-locale = その言語での引用には対応していません。
reason-duplicate-key = 同じ引用キーを持つ項目がライブラリに複数あるため、Ibisはすべてスキップします。項目ごとに異なるキーを付けてください。
reason-damaged-entry = この引用キーを持つ項目を読み込めなかったため、Ibisはその項目をスキップします。
    .app = ライブラリ内の項目を修正してください。
reason-ambiguous-key = 同じ引用キーを持つ参考文献が複数あります。
    .app = ライブラリ内の各参考文献に異なる引用キーを付けてください。
reason-missing-key = この参考文献には引用キーがありません。
    .app = 引用スタイルを選択してください。
reason-missing-file = ライブラリファイルが移動されたか、名前が変更されたか、削除されました。
    .app = ライブラリファイルの現在の場所を指定してください。
reason-file-read-timeout = ライブラリファイルの読み込みがタイムアウトしました。
reason-online-only-file = ライブラリファイルはオンラインでのみ利用できます。
    .app = このコンピュータにダウンロードしてから、もう一度お試しください。
reason-file-changing = ライブラリファイルを保存中です。
    .app = 保存が終わってから、もう一度お試しください。
reason-file-permission = Ibisにはライブラリファイルを開く権限がありません。
    .app = ファイルの権限を確認してから、もう一度お試しください。
reason-app-missing = Ibisアプリが見つかりませんでした。
reason-not-ibis = Ibisアプリとして指定されたプログラムはIbisではありません。
reason-no-answer = Ibisアプリは起動しましたが、応答がありませんでした。
reason-online-actions-off = オンライン操作はオフです。「設定」＞「プライバシーと権限」で「オンライン操作」をオンにしてください。
reason-online-service-off = 必要なオンラインサービスがオフです。「設定」＞「オンライン操作」＞「オンラインサービス」でオンにしてください。
reason-unpaywall-email-missing = Unpaywallにはメールアドレスが必要です。「設定」＞「オンライン操作」＞「オンラインサービス」で追加してください。
reason-online-service = オンラインサービスから応答がありませんでした。あとでお試しください。
reason-online-offline = Ibisはインターネットに接続できませんでした。接続を確認してから、もう一度お試しください。
reason-online-limited = オンラインサービスからリクエストの頻度を下げるよう求められました。1分待ってから、もう一度お試しください。
reason-online-not-found = 照会に一致する参考文献が見つかりませんでした。
reason-online-input = 公開 URL、対応する識別子や法律文献の引用、タイトル、検索語、またはBibTeX、RIS、CSL-JSONのいずれかの参考文献データを1件入力してください。
reason-online-pdf = IbisはこのローカルPDFを読み取れませんでした。ダウンロードされており、開くことができるか確認してください。
reason-online-zotero = Zoteroで参考文献を保存できませんでした。Zoteroを開いて、もう一度お試しください。
reason-ai-adding-disabled = このAIアプリからの参考文献の追加はIbisの設定でオフになっています。
reason-addition-duplicate = 同じ参考文献がすでにライブラリにあるか、確認待ちです。
reason-addition-changed = Ibisの処理中に参考文献またはライブラリが変更されました。
reason-zotero-add-authorization = Zotero 10を開き、「設定」＞「AIアプリ」でIbisを許可してください。追加を有効にするには、Zoteroで「常に許可」を選びます。
reason-online-bib = BibTeXファイルを変更できませんでした。書き込み可能な .bibファイルを選び、項目が変更されていないことを確認してください。
reason-settings-read-timeout = Ibisアプリのライブラリ設定の読み込みがタイムアウトしました。
reason-no-library-chosen = このコンピュータのIbisでライブラリが選択されていません。
    .app = ライブラリを選択してください。
reason-zotero-sharing-off = Zoteroは開いていますが、ほかのアプリとのライブラリ共有がオフになっています。
reason-zotero-profile-needed = Zoteroは閉じています。Ibisで読み込むプロファイルを指定してください。
    .app = Zoteroを開くか、プロファイルを選択してください。
reason-zotero-needs-opening = Zoteroが閉じている間はライブラリを読み込めません。
reason-zotero-not-found = このコンピュータにZoteroライブラリが見つかりませんでした。
reason-zotero-no-space = Zoteroを閉じたまま読み込むには、空き容量が足りません。
    .app = 空き容量を増やすか、Zoteroを開いてください。
reason-zotero-reference-needed = Zoteroライブラリから参考文献を選んでください。
reason-zotero-pdf-missing = この参考文献のPDFが見つかりませんでした。
reason-zotero-pdf-choice-needed = この参考文献には複数のPDFがあります。添付ファイルのキーで選んでください。
reason-csv-template = CSVファイルの先頭行がIbisのテンプレートに合いません。種類とタイトルの列が必要です。テンプレートにない列は使えません。
    .app = Ibisの互換性ガイドにあるCSVテンプレートに合わせて、先頭行の列名を変更してください。
reason-library-cut-short = 読み込んだ範囲にこのキーの参考文献はありません。ライブラリが大きく、Ibisは200,000件で読み込みを止めたため、未読み込みの範囲にキーがある可能性があります。
    .app = ライブラリを複数の小さなファイルに分割してください。
reason-unknown-format = Ibisはこのファイル形式を読み込めません。対応形式は { -library-formats } です。
    .app = 別のファイルを選択してください。
reason-duplicate-record = リクエストの2つのレコードに同じ IDがあるため、Ibisはどちらを使うか判断できません。1と "1" は同じ IDとして扱います。
reason-rejected-record = リクエストに無効なCSL-JSONレコードが含まれています。Ibisは一部のレコードだけを省くことはせず、引用の作成を中止しました。
reason-no-attachment-text = 添付ファイルのテキストを読み込めません。Zoteroで索引が作成されていない、添付がリンクである、またはファイルがない、破損している、対応形式でない可能性があります。
reason-no-pdf-text = このPDFに検索できるテキストがありません。スキャン画像の場合は OCRが必要です。
reason-pdf-indexing = IbisはこのPDFのテキストを準備中です。PDFの索引の状態を確認し、添付ファイルを開き直してください。
reason-import-format = BibTeX、RIS、EndNote XMLのファイルを選んでください。
reason-no-such-pages = 指定ページのテキストがないか、ページの開始位置が不明です。
reason-quote-not-found = PDFの同じページ内に、この語句と完全に一致する箇所がありませんでした。語句を確認するか、語句を短くしてPDFを検索してください。
reason-quote-needs-pdf = 引用元にするPDFの添付ファイルを選んでください。
reason-quote-multiple-pages = この語句はPDF内の複数のページにあります。PDFのページを選ぶか、引用する語句を長くしてください。
reason-page-images-unavailable = ここではページ画像を利用できません。PDFのページを画像として表示できるのは、IbisアプリがインストールされたMac上だけです。
reason-destination-exists = 同じ名前の項目がすでにあります。Ibisは既存の項目を置き換えません。別の名前または場所を選択してください。
reason-destination-unwritable = 指定の場所に書き込めませんでした。ディスクに空き容量があり、書き込み権限のある既存のフォルダを選択してください。
reason-document-citations = 一部の引用キーを読み取れなかったか、対応する参考文献を特定できませんでした。詳しくは、原稿を対象に ibis checkを実行してください。
reason-no-document-citations = Ibisはキー付きの引用マーカーを検出できませんでした。Markdownまたは Quartoに [@key, p. 12] のような引用を追加するか、共有するキーを指定してください。
reason-source-not-found = この名前のソースアダプタを起動できませんでした。
reason-source-manager-closed = このソースのライブラリを読み込むには、文献管理アプリを開いておく必要があります。
reason-source-library-needed = 文献管理アプリで複数のライブラリが開いています。Ibisで読み込むライブラリを指定してください。
reason-source-library-not-found = 文献管理アプリで開いているライブラリに、その名前のものはありません。
reason-source-permission = Ibisには文献管理アプリにライブラリを要求するシステム権限がありません。
reason-source-failed = ソースアダプタでライブラリを読み込めませんでした。読み込みエラー、処理の停止、タイムアウト、未対応の応答形式などが考えられます。

## The reading list page in a pack of references (#1953).
app-share-page-title = 文献リスト
app-share-page-import = References.bibをZotero、EndNoteなどの文献管理ツールに読み込めます。
app-share-page-ris = References.risを RIS対応の文献管理ツールに読み込めます。

## What a citation could not say in full.

warning-source-field = { $reference }のフィールドは完全に変換できませんでした。ライブラリで確認してください。
warning-sentence-case-expected = APAでは「{ $reference }」のタイトルを文頭などだけ大文字にします。保存されている大文字・小文字をそのまま使っているため、書類で表記を確認してください。
loss-locator = ページまたは場所
loss-prefix = 引用の前に付くテキスト
loss-suffix = 引用の後に付くテキスト
loss-author-suppression = 著者名の省略
loss-rich-text = テキストの書式
loss-order = 参考文献の順序
notice-needs-document-context = このスタイルでは文献番号や注の位置が書類全体に応じて決まります。Ibisからは書類全体を確認できないため、書類で結果を確認してください。
notice-reference-entry = 参考文献の項目を完全な形式で表示しています。
notice-full-first-note = 最初の注にはこの完全な形式を使います。同じ文献を再び引用する注は通常、短い形式になります。
notice-year-suffix-withheld = 著者と出版年が同じ文献が2件あります。年の後に付ける文字（2026a、2026bなど）は文献リスト全体で決まるため、書類で追加してください。
notice-input-language-unsupported = Ibisはこの言語の引用箇所の表記に対応していません。「p. 12」のように英語で入力してください。

## Citation forms, by their one name.

form-normal = 著者名を括弧内に表示
form-narrative = 著者名を文中に表示
form-author-only = 著者名のみ
form-year-only = 年のみ
form-full = 参考文献の詳細
form-bibliography-only = 文献リスト

## Why a library skipped a record or asks for a field to be checked. `.field`
## is used when the source names the field.

cause-not-closed = 項目が閉じられていません。
cause-no-key = 引用キーがありません。
cause-missing-value = フィールドに値がありません。
    .field = { $field }に値がありません。
cause-unbalanced = フィールドの括弧または引用符が対応していません。
    .field = { $field }の括弧または引用符が対応していません。
cause-unexpected-text = フィールドがあるはずの場所にテキストがあります。
    .field = { $field }に余分なテキストがあり、読み込めません。
cause-unknown-type = Ibisが認識できない種類です。
cause-conflicting = フィールド値が重複しているか矛盾しています。
    .field = { $field }に複数の値が指定されています。
cause-wrong-cells = 最初の行と列数が一致しません。
cause-missing-field = 必須フィールドが空です。
    .field = { $field }が空です。
cause-no-start = TY行より前にフィールドがあります。
cause-string-definition = @stringの定義を読み込めません。
cause-unreadable = 読み込めません。
cause-abbreviation = フィールドに、定義されていないか展開できない略語があります。
    .field = { $field }に、定義されていないか展開できない略語があります。
cause-date = 日付を最後まで読み取れません。
    .field = { $field }を完全な日付として読み取れません。
cause-names = 名前の一覧を読み取れません。
    .field = { $field }の名前を読み取れません。
cause-role = この役割に対応するCSLの項目がないため、名前を寄稿者として扱います。
    .field = { $field }に対応するCSLの項目がないため、名前を寄稿者として扱います。
cause-link = 非公開のリンクかウェブアドレス以外のリンクのため、省略しました。
    .field = { $field }は非公開のリンクかウェブアドレス以外のリンクのため、省略しました。
cause-inheritance = 相互参照の参照先が見つからないか、参照が循環しています。
    .field = { $field }の参照先が見つからないか、参照が循環しています。
cause-inheritance-limit = 参照先の項目を読み込める上限に達しました。
    .field = { $field }の参照先をたどって読み込める上限に達しました。
cause-too-large = フィールドが大きすぎて読み込めません。
    .field = { $field }が大きすぎて読み込めません。
cause-identifier = 識別子が無効です。
    .field = { $field }は無効な識別子です。
cause-language = Ibisが認識できない言語です。
    .field = { $field }にIbisが認識できない言語が指定されています。
cause-tex-command = Ibisが認識できないTeXコマンドがあるため、そのまま残しています。
cause-unknown-field = この形式にないフィールドのため、省略しました。
    .field = { $field }はこの形式にないフィールドのため、省略しました。
cause-value = 記載された値を読み取れません。
cause-keys-not-moved = Better BibTeXのキーはまだZoteroに移行されていません。移行を完了するには、Zoteroを一度開いてください。
    .field = { $field }の記載内容を読み取れません。

## The command line’s own sentences about a refusal.

app-file-dialog-title = ライブラリを選択
app-file-dialog-formats = { -library-formats }

## The app’s native windows and dialogs, and its words about other apps.

app-window-picker = Ibisピッカー
app-window-settings = Ibisの設定
picker-native-settings-libraries = ライブラリ
picker-native-settings-paste-access = ペーストの許可
picker-native-settings-give-back = ペースト後にクリップボードを復元
picker-native-settings-give-back-description = macOSで確認を求めずにクリップボードを読み込める場合、Ibisはペーストの1秒後に元の内容を戻します。パスワード、アプリが非公開にした内容、Ibis内でコピーしたテキストは復元しません。読み込みに時間がかかるアプリでは、以前コピーした内容がペーストされることがあります。
picker-native-settings-give-back-words = クリップボード 復元 履歴 管理
picker-native-settings-library-description = Ibisで検索するライブラリを選択します。
picker-native-settings-picker = ピッカー
picker-native-edit-menu = 編集
picker-native-redo = やり直す
picker-native-cut = カット
picker-native-copy = コピー
picker-native-paste = ペースト
picker-native-select-all = すべてを選択
picker-native-login-item-remove = ログイン項目を削除
picker-native-window-menu = ウインドウ
picker-native-close-window = ウインドウを閉じる
picker-native-help-menu = ヘルプ
picker-native-paste-step-return = 書類に戻ってIbisを開き直してください。Returnキーを押すと再試行できます。
picker-native-shortcut-needs-modifier =
    { $platform ->
        [windows] Ctrl キーか Alt キーを含めてください。Shift キーだけでは使えません。
       *[other] Control キー、Option キー、Command キーのいずれかを含めてください。Shift キーだけでは使えません。
    }
picker-native-copy-diagnostics = 診断情報をコピー
picker-native-diagnostics-copied = 診断情報をコピーしました。タイトル、キー、ファイルパスは含まれていません。
# Read by screen readers; never the citation.
app-window-notice = Ibisからのお知らせ
app-open-link-title = リンクを開く
app-open-link-copied = ブラウザを開けませんでした。リンクをコピーしたので、ブラウザにペーストしてください。
# The link follows on its own line.
app-open-link-failed = ブラウザを開けませんでした。以下のリンクをブラウザで開いてください。
# The list in System Settings › Privacy & Security that holds the switch, as macOS names it.
app-paste-list-before-27 = アクセシビリティ
app-paste-list-since-27 = デバイスの制御とデータへのアクセス
# A change an AI app proposes for the library. $title and $label name the reference.
# Why an addition was refused. $field names a field. $count and $kib are numbers.
-proposal-ask-again = 変更を提案したアプリに、もう一度提案を依頼してください。
-proposal-choose-library = `additions`で開いている書き込み可能なライブラリを確認するか、ユーザにライブラリを開くよう依頼してください。
-proposal-edit-input = 提案を改訂して、もう一度試してください。
refusal-unknown-proposal = このIDを持つ提案はありません。
    .app = リストを更新するには、「設定」で「AIで追加」を開いてください。
refusal-proposal-unreadable = この提案のファイルは読み取れません。
    .app = { -proposal-ask-again }
refusal-store-unreadable = 提案フォルダを読み込めませんでした。Ibisに読み込み権限があることを確認してから、もう一度お試しください。
refusal-not-saved = Ibisの設定ファイルと同じフォルダに提案を保存できませんでした。Ibisに書き込み権限があることを確認してから、もう一度お試しください。
refusal-too-many = すでに{ $count }件の提案が確認待ちです。
    .app = 確認待ちの追加を承認するか却下して、提案数を減らしてください。
refusal-too-large = 提案のサイズは{ $kib } KiBまでです。
refusal-decided = この提案はすでに適用されたか、却下されました。
refusal-cancelled = { home-cancelled }
refusal-invalid = この提案ではフィールドを使用できません。
refusal-invalid-field = `{ $field }`は提案には使用できません。
refusal-no-target = 追加先のライブラリを選択してください。
refusal-unknown-library = 指定されたライブラリは開いていません。
refusal-unknown-reference = 開いているライブラリにその参考文献がありません。もう一度検索してください。
refusal-library-kind = 参考文献を追加するには、BibTeXまたはZoteroのライブラリを選択してください。
    .app = 新しい参考文献の追加先として、BibTeXまたはZoteroのライブラリを選択してください。
refusal-already-in-library = { reason-addition-duplicate }
refusal-not-open = ライブラリはIbisに開いていません。
    .app = 提案のライブラリをIbisで開き、もう一度お試しください。
refusal-changed = { reason-addition-changed }
    .app = { -proposal-ask-again }
refusal-folder-changed = IbisでPDFを登録している間に、PDFのフォルダまたはその文献リストが変更されました。コマンドをもう一度実行してください。
refusal-key-taken = 別の項目がこの引用キーを使用しています。書き込みは行われませんでした。
    .app = { -proposal-ask-again }
refusal-no-free-key = このライブラリでは、候補の引用キーがすべて使用されています。
refusal-damaged = ファイル内に読み込めない項目があるため、ファイルは変更されませんでした。
    .app = ライブラリ内に形式が正しくない項目がないか確認してください。
refusal-string-conflict = 同じ @stringが2つのファイルで異なる内容として定義されています。Ibisはファイルを結合しませんでした。
    .app = 2つの定義を一致させてから、もう一度結合してください。
refusal-repeated = ファイルにはこの引用キーを持つ2つの項目があります。
    .app = ライブラリファイル内の各項目に異なる引用キーを付けてください。
refusal-unreadable = ライブラリファイルはテキストとして読み取れません。
    .app = ライブラリファイルが元の場所にあり、読み込めることを確認してください。
refusal-backup-failed = ファイルのバックアップを書き込めませんでした。何も変更されませんでした。
    .app = Ibisが設定フォルダに書き込めるか、空きディスク容量があるか確認してから、もう一度お試しください。
refusal-not-written = ファイルに書き込めませんでした。何も変更されませんでした。
    .app = ライブラリファイルが書き込み可能で、ディスクの空き容量があることを確認してから、もう一度お試しください。
refusal-not-downloaded = 無料のPDFを1件もダウンロードできませんでした。何も変更されませんでした。
    .app = サイトによってはWebページ上でしかPDFを表示しません。文献のリンクを開いて自分で保存してください。
refusal-adding-disabled = { reason-ai-adding-disabled }
refusal-zotero-authorization = { reason-zotero-add-authorization }
refusal-zotero-write = { reason-online-zotero }
refusal-lookup-off = オンライン操作はオフになっているため、Ibisはこの識別子を検索できません。
    .app = 「設定」＞「プライバシーと権限」で「オンライン操作」をオンにするか、タイトルを指定してください。
refusal-lookup-not-found = この識別子に一致するカタログのレコードがありません。
refusal-lookup-unavailable = { reason-online-service }
refusal-zotero-read-only = このZoteroグループは読み取り専用です。「マイライブラリ」または編集権限のあるグループを選択してください。
refusal-kept-by-better-bibtex = このファイルはBetter BibTeXがZoteroから書き出して更新するため、Ibisでは変更しません。
    .app = Zoteroで変更するか、Ibisだけが更新する .bib ファイルを選択してください。

# The updater's dialogs. $version and $current are version numbers.
app-update-question-title = 自動的にアップデートを確認しますか？
app-update-question = Ibisは1日に数回、GitHubで新しいバージョンを確認できます。その際、GitHubに小さなファイルを1つ要求するため、IPアドレスとIbisのバージョンがGitHubに伝わります。ライブラリの内容は送信されません。アップデートは同意した場合にのみインストールされます。
app-update-check-automatically = 自動的に確認
app-update-not-now = 今はしない
app-update-offer-title = アップデートが利用可能です
app-update-offer = Ibis { $version }を入手できます。現在お使いのバージョンは{ $current }です。
app-update-offer-steps = Ibisはアップデートをダウンロードし、署名を確認してからインストールし、再起動します。
app-update-offer-question = このアップデートをインストールして、Ibisを再起動しますか？
app-update-later = あとで
app-update-install = インストールして再起動
app-update-cancel = キャンセル
app-update-install-failed = アップデートをインストールできませんでした。あとでもう一度お試しください。Ibisが開かなくなった場合は、GitHubから最新版をダウンロードして再インストールしてください。
app-updates-title = アップデート

## The app’s own sentence about a citation.

app-loss = この出力では{ $what }を完全に表示できません。
    .named = この出力では、{ $reference }に対して{ $what }を完全に表示できません。
app-project-warning =
    { $state ->
        [missing] { $name }に{ $key }がありません。
        [repeated] { $name }に{ $key }が複数あります。
        [may-name-another] { $name }の{ $key }は、別の参考文献を指している可能性があります。
       *[could-not-check] { $name }で{ $key }を確認できませんでした。
    }
app-tray-open = Ibisを開く
app-tray-open-shortcut = Ibisを開く（{ $shortcut }）
# The Mac's modifier keys by name, where a menu cannot draw its symbols.
app-key-control = Control
app-key-option = Option
app-key-shift = Shift
app-key-command = Command
app-tray-choose = ファイルを選択…
app-tray-zotero = Zotero
app-tray-retry = 再試行
app-tray-settings = 設定…
app-tray-update = アップデートを確認…
app-tray-help = ヘルプ
app-tray-quit = { $name }を終了
app-tray-shortcuts = キーボードショートカット
app-tray-whats-new = 新機能
app-tray-problem = 問題を報告…
app-tray-idea = アイデアを提案…
app-tray-reset = ウインドウの位置をリセット
app-tray-fix-library = Ibisで修正…
app-tray-open-file = { $name }を開く
app-service-needs-passage = 参考文献の検索に使う短い文章を選択してください。
app-service-needs-doi = 照会するDOIを1件選択してください。
app-tray-library = ライブラリ
app-tray-no-library = ライブラリが未選択
app-tray-opening = { $name }を開いています…
app-tray-reading = { $name }を読み込んでいます…
app-tray-count = { $name } · 参考文献{ $count }件
app-tray-count-one = { $name } · 参考文献1件
app-tray-zotero-newer = このZoteroには新しいバージョンのIbisが必要です
app-tray-file-missing = { $name }は移動されたか、利用できなくなりました
app-tray-file-unreadable = { $name }は読み取れませんでした
app-tray-file-format = { $name }は未対応のライブラリ形式です
app-tray-file-csv = { $name }にはIbisのCSVテンプレートが必要です
app-tray-file-too-large = { $name }は64 MiBを超えています
app-tray-file-invalid = { $name }には有効な参考文献がありません
app-tray-zotero-sharing = Zoteroのライブラリ共有がオフです
app-tray-zotero-profile = 読み取るZoteroプロファイルを選択してください
app-tray-zotero-missing = Zoteroのライブラリは見つかりませんでした
app-tray-zotero-closed = ライブラリを読み込むにはZoteroを開いてください
app-tray-zotero-no-space = 空き容量を増やすか、Zoteroを開いてライブラリを読み込んでください
app-tray-zotero-group-missing = 選択したZoteroグループライブラリが見つかりませんでした
app-tray-zotero-work-limit = Zoteroの読み込みがタイムアウトしました
app-tray-not-updated = { $name }は更新できませんでした
app-tray-not-opened = { $name }を開けませんでした
app-tray-version-copy-failed = バージョンをコピーできませんでした。もう一度お試しください。
app-tray-fix-problem = 1件の問題を修正…
app-tray-fix-problems = { $count }件の問題を修正…
app-tray-fix-failed = 編集用にライブラリを開けませんでした。ピッカーから開いて、もう一度お試しください。
app-tray-spoken-reading = Ibis、{ $name }を読み込み中
app-tray-spoken-problem = Ibis, { $problem }
app-tray-spoken-empty = Ibis、ライブラリが未選択
app-tray-spoken-ready = Ibis、準備完了
app-saved-title = 起動後に引用した参考文献を保存
app-saved-file = 起動後の引用
app-saved-page = 起動後に引用した参考文献

## What macOS shows from the app's Info.plist in each language: why Ibis asks
## for a permission, and its items in the Services menu. Keep each English
## text the same as native/macos/Info.plist.
macos-usage-apple-events = IbisはZoteroと同じように、Word書類に更新可能なフィールドとして引用を挿入します。
macos-usage-screen-capture = Ibisは指定した範囲のテキストを読み取り、このデバイス上のライブラリを検索します。
macos-service-cite = Ibisで引用
macos-service-doi = Ibisで DOIを照会

## What macOS shows for Ibis outside its windows: Shortcuts, Spotlight, Siri
## and the Control Center control. macOS reads these from the app's strings
## files, which `node scripts/gen.mjs` writes. A message with variables is
## keyed by its English text, as macOS keys phrases and summaries; keep each
## variable, and `{ $applicationName }` in every phrase.
intent-open-ibis = Ibisを開く
intent-open-picker = Ibisピッカーを開く
intent-open-picker-summary = 「{ $query }」を検索した状態でIbisを開く
intent-control-about = ライブラリを検索して参考文献を引用します。
intent-search-references = 参考文献を検索
intent-search-references-summary = 「{ $query }」で参考文献を検索
intent-cite = 参考文献を引用
intent-cite-summary = { $references } を { $format } で引用
intent-cite-rich-text = 参考文献をリッチテキストで引用
intent-cite-rich-text-short = リッチテキストで引用
intent-cite-rich-text-summary = { $references } を { $format } のリッチテキストで引用
intent-bibliography = 参考文献から文献リストを作成
intent-bibliography-summary = { $references }の文献リストを{ $style }で作成
intent-document-bibliography = 書類の文献リストを作成
intent-document-bibliography-summary = { $document }の文献リストを{ $style }で作成
intent-look-up = DOI、arXiv ID、ISBNを照会
intent-look-up-short = 識別子を照会
intent-look-up-summary = { $identifier } を照会
intent-add-to-library = ライブラリに追加
intent-add-to-library-about = BibTeXの項目または識別子を1件指定し、追加する前にIbisで確認します。
intent-add-to-library-summary = { $reference } をライブラリに追加
intent-check-document = 書類を確認
intent-check-document-summary = { $document } の引用を確認
intent-check-citations = 引用を確認
intent-check-citations-summary = { $text } の引用を確認
intent-copy-mcp-setup = MCPの設定をコピー
intent-copy-mcp-setup-summary = { $app } の MCP 設定をコピー
intent-search = 検索
intent-references = 参考文献
intent-format = 形式
intent-style = スタイル
intent-document = 書類
intent-identifier = 識別子
intent-entry-or-identifier = BibTeX項目または識別子
intent-text = テキスト
intent-ai-app = AIアプリ
intent-reference = 参考文献
intent-title = タイトル
intent-authors = 著者
intent-year = 年
intent-citation-format = 引用形式
intent-bibliography-style = 文献リストのスタイル
intent-phrase-open = { $applicationName } のピッカーを開く
intent-phrase-search = { $applicationName } で参考文献を探す
intent-phrase-cite = { $applicationName } で参考文献を引用する
intent-phrase-cite-rich-text = { $applicationName } でリッチテキストの引用を作る
intent-phrase-bibliography = { $applicationName } で文献リストを作る
intent-phrase-document-bibliography = { $applicationName } で書類の文献リストを作る
intent-phrase-look-up = { $applicationName } で識別子を調べる
intent-phrase-add = { $applicationName } に参考文献を追加する
intent-phrase-check = { $applicationName } で書類を確認する
intent-phrase-mcp = { $applicationName } の MCP 設定をコピーする

## The app’s own words when a library cannot be read or a command fails.
# Most are joined into a longer line, so they start in lower case.

app-library-file-unavailable = ライブラリファイルを読み込めませんでした。
app-library-file-online-only = ライブラリファイルはオンラインでのみ利用できます。先にこのコンピュータにダウンロードしてください。
app-library-file-changing = ライブラリファイルを保存しています。保存が終わってから、もう一度お試しください。
app-library-file-permission = Ibisにはライブラリファイルを開く権限がありません。ファイルの権限を確認してください。
app-library-file-moved = ライブラリファイルが移動されたか、名前が変更されたか、削除されました。
app-library-file-timed-out = ライブラリファイルの読み込みがタイムアウトしました。
app-library-file-invalid = ライブラリファイルに有効な参考文献データがありません。
app-library-file-too-large = ライブラリファイルが64 MiBを超えています。小さなファイルに分割するか、Zoteroでライブラリを管理してください。
app-library-file-unfinished = ライブラリファイルに記述が途中で途切れた項目があります。
app-library-work-limit = ライブラリの読み込みに必要な処理量が上限を超えました。ファイルを分割するか、Zoteroでライブラリを管理してください。
app-library-file-not-utf8 = ライブラリファイルがUTF-8でエンコードされていません。UTF-8で保存してください。
app-library-zotero-sharing-off = Zoteroは開いていますが、ほかのアプリとのライブラリ共有がオフになっています。
app-library-zotero-profile-needed = 読み取るZoteroプロファイルを選択してください
app-library-zotero-closed = Zoteroを閉じている間はライブラリを読み込めません。
app-library-zotero-not-found = このコンピュータにZoteroライブラリが見つかりませんでした。
app-library-zotero-no-space = Zoteroを閉じたまま読み込むには空き容量が足りません。空き容量を増やすか、Zoteroを開いてください。
app-library-zotero-cancelled = Zoteroの読み込みがキャンセルされました。
app-library-zotero-work-limit = Zoteroの読み込みに必要な処理量が上限を超えました。
app-library-zotero-newer = このZoteroデータベースを読み込むには、新しいバージョンのIbisが必要です。
app-library-zotero-group-not-found = 選択したZoteroグループライブラリが見つかりませんでした。グループに引き続き参加しているか確認してください。
app-library-zotero-try-again = Zoteroを読み込めませんでした。もう一度お試しください。
app-library-not-local = 選択されたファイルはこのコンピュータにありません。
app-library-stopped = ライブラリの読み込みが予期せず停止しました。
# $error is one of the sentences above.
app-library-kept = { $error } 最後に読み込んだ参考文献を引き続き使用します。
# $name is the library’s name; $error is one of the sentences above.
app-library-retained-not-updated = ライブラリ「{ $name }」を更新できませんでした。{ $error }
app-library-not-refreshed = ライブラリを更新できませんでした。最後に読み込んだ参考文献を引き続き使用します。
app-library-retained-not-refreshed = 現在開いているライブラリを更新できませんでした。最後に読み込んだ参考文献を引き続き使用します。
app-library-not-saved = ライブラリを開きましたが、次回も開くための設定を保存できませんでした。{ $error }
app-command-snapshot-changed = ライブラリが変更されました。もう一度検索してください。
app-command-library-loading = ライブラリを読み込み中
app-command-cancelled = キャンセル済み
app-command-shared-citation-key = 引用キー「{ $key }」を使用している参考文献が複数あります。
app-command-citation-too-large = この引用にはテキストが多すぎます。フィールドを短くするか、参考文献を削除してください。
app-command-not-prepared = 引用を準備できませんでした。もう一度お試しください。
app-command-source-not-opened = ソースを開くことができませんでした。もう一度お試しください。

## The app’s interface.

# Citation language and text direction have separate owners.
# Settings interface copy; native guidance and key notation keep their owners.
settings-pages = 設定ページ
settings-general = 一般
settings-shortcuts = ショートカット
settings-shortcuts-line = ピッカーのコマンドに使うキーを変更します。
settings-startup = スタートアップ
settings-shortcut-line = どのアプリからでも、このショートカットでIbisを開けます。
settings-picker-keys = ピッカー内
settings-key-line = ピッカーを開いている間に使えます。
settings-key-help = 新しいキーの組み合わせを押すと変更できます。デフォルトに戻すこともできます。システムやIbisがすでに使っている組み合わせは設定できません。
settings-key-words = ショートカット キー キーボード ホットキー アクセラレータ キー割り当て
settings-key-notice-action = 通知のアクション
settings-key-deliver = 引用をペーストまたはコピー
settings-key-unreadable = そのキーは使えません。文字キー、数字キー、ファンクションキーのいずれかと修飾キーを組み合わせてください。
settings-key-needs-modifier =
    { $platform ->
        [macos] 検索フィールドで文字を入力できるよう、Control キー、Option キー、Command キーのいずれかを追加してください。
       *[other] 検索フィールドで文字を入力できるよう、Control キーか Alt キーを追加してください。
    }
settings-key-system = そのキーの組み合わせは、システムまたはテキスト編集の操作ですでに使われています。
settings-key-taken-open = そのキーの組み合わせは、Ibisを開くショートカットですでに使われています。
settings-key-taken = { $command }はすでにその組み合わせを使用しています。
settings-shortcut-edge-line = Ctrl+Shift+Yは Edgeの「コレクション」も開きます。使っている場合は、ここでショートカットを変更してください。
settings-shortcut-edge = Ctrl+Shift+Yは Microsoft Edgeの「コレクション」も開きます。Ibisが起動中はこのショートカットを使用します。「コレクション」を使う場合は、ここで変更してください。
settings-library-ready =
    { $count ->
       *[other] 準備完了 · 参考文献 { $count } 件
    }
settings-library-missing = このファイルが見つかりません
settings-library-unreadable = ライブラリを読み込めません
settings-library-sharing-off = Zoteroの共有がオフ
settings-library-not-opened = ピッカーを開くと読み込まれます
settings-online-actions = オンライン操作
settings-projects = プロジェクト
settings-projects-line = プロジェクトごとに引用形式を選び、必要に応じて文献リストも指定します。
settings-project-add = プロジェクトを作成
settings-project-name = プロジェクト名
settings-project-format = 引用形式
settings-project-bibliography = 文献リスト
settings-project-append-bibliography = 引用した参考文献を文献リストに追加
settings-project-choose-bibliography = BibTeXファイルを選択…
settings-project-clear-bibliography = 文献リストを解除
settings-project-remove = プロジェクトを削除
settings-project-save = プロジェクトを保存
settings-project-none = プロジェクトなし
settings-online-actions-help = オンライン操作を実行すると、識別子、リンク、または検索語を送信します。
settings-online-actions-words = プライバシー インターネット ネットワーク PubMed Crossref OpenAlex Wayback 撤回 照会 リンク 確認 アーカイブ
settings-online-services = オンラインサービス
settings-online-services-line = サービスをオンにしない限り、サービスには何も送信されません。
settings-online-services-words = プライバシー インターネット ネットワーク サービス Crossref DataCite PubMed arXiv Open Library OpenAlex Wayback アーカイブ Unpaywall ORCID メール オープンアクセス
settings-online-service-crossref = Crossrefと DataCite
settings-online-service-crossref-line = 参考文献の照会や確認、撤回情報の確認のため、DOIまたはタイトルと出版年をdoi.org、Crossref、DataCiteに送信します。
settings-online-service-pubmed = PubMed
settings-online-service-pubmed-line = 照会する PubMed IDを NCBIに送信します。
settings-online-service-arxiv = arXiv
settings-online-service-arxiv-line = 照会する arXiv IDを arXivに送信します。
settings-online-service-open-library = Open Library
settings-online-service-open-library-line = 照会する ISBNを Open Libraryに送信します。
settings-online-service-openalex = OpenAlex
settings-online-service-openalex-line = 検索するタイトルや語句を OpenAlexに送信します。
settings-online-service-wayback = Internet Archive
settings-online-service-wayback-line = スナップショットを探すため、リンクを Wayback Machineに送信します。公開スナップショットは、保存を指定したときだけ作成します。
settings-online-service-websites = リンク先のウェブサイト
settings-online-service-websites-line = リンク先のウェブサイトに、参考文献のリンクが有効か確認します。
settings-online-service-unpaywall = Unpaywall
settings-online-service-unpaywall-line = 無料で読める版を探すため、DOIとメールアドレスを Unpaywallに送信します。
settings-online-service-orcid = ORCID
settings-online-service-orcid-line = 著者が登録した氏名を調べるため、DOIを ORCIDに送信します。
settings-online-service-needs-email = メールアドレスが必要です
settings-unpaywall-email = Unpaywall用のメールアドレス
settings-unpaywall-email-line = Unpaywallの照会にはメールアドレスが必要です。照会時に Unpaywallにだけ送信します。
settings-unpaywall-email-placeholder = you@example.org
settings-permissions = プライバシーと権限
settings-permission-words = 権限 アクセシビリティ プライバシー セキュリティ 許可 アクセス
settings-ai = AIと連携
settings-word-title = Microsoft Word
settings-word-fields = Wordで編集できる引用
settings-word-fields-line = Enterキーで、Zoteroと同じように更新できる引用を挿入します。オフの場合はプレーンテキストをペーストします。
settings-word-fields-words = Word Microsoft Office フィールド 更新可能 編集 プレーンテキスト Zotero docx
settings-word = WordのIbis作業ウインドウ
settings-word-line = 必要に応じて、書類の横に引用の一覧を表示できます。
settings-word-help = Ibisはこのコンピュータ専用の証明書を作成し、信頼するか確認してから、WordにIbis作業ウインドウを追加します。引用はZoteroの形式で保存されるため、Zoteroでも更新できます。
settings-word-words = Word Microsoft Office アドイン 作業ウインドウ プラグイン 文献リスト フィールド Zotero docx
settings-word-ready = 準備完了 · Wordの「ホーム」タブでIbisをクリック
settings-word-needed = 未設定
settings-word-working = 設定中 · セキュリティの確認画面で許可してください。このウインドウの背後に表示されている場合があります。
settings-word-removing = 削除中 · セキュリティの確認画面で許可してください。このウインドウの背後に表示されている場合があります。
settings-word-missing = このコンピュータにWordがありません
settings-word-set-up = Wordアドインを設定…
settings-word-remove = 削除
settings-word-stopped = 停止中 · WordのIbis作業ウインドウからIbisに接続できません
settings-word-restart = 再起動
settings-word-port-busy = Ibis作業ウインドウに必要なポート 37477を別のプログラムが使っています。終了してから、もう一度お試しください。
settings-word-try-again = 再試行
settings-word-expired = 作業ウインドウの証明書がまもなく期限切れになります。更新して、セキュリティの確認画面で許可してください。
settings-word-renew = 更新…
settings-word-outdated = Wordに古いIbis作業ウインドウがあります
settings-word-update = アップデート
settings-updates = アップデート
settings-updates-words = アップデート 更新 バージョン リリース Nightly
settings-updates-check = アップデートを確認
settings-updates-check-description = Ibisは1日に数回GitHubで新しいバージョンを探します。
# $value is a time the app shows, such as 10:14.
settings-updates-checked = 最終確認：{ $value }
settings-updates-never = 未確認
settings-updates-checking = 確認中…
# $value is the new version, such as 0.5.
settings-updates-available = Ibis { $value } を利用できます
# $value is the new version, such as 0.5.
settings-updates-downloading = Ibis { $value } をダウンロード中…
settings-updates-failed = 確認できませんでした。あとで自動的に再試行します。
# $value is the new version, such as 0.5.
settings-updates-ready =
    { $platform ->
       *[other] Ibis { $value } の準備ができました
    }
settings-updates-check-now = 今すぐ確認
settings-updates-restart =
    { $platform ->
       *[other] 再起動してアップデート
    }
settings-updates-install =
    { $platform ->
       *[other] インストールして開き直す
    }
settings-updates-automatic =
    { $platform ->
       *[other] Ibisを最新の状態に保つ
    }
settings-updates-automatic-line =
    { $platform ->
       *[other] Ibisを使っていないときに新しいバージョンをインストールします。
    }
settings-updates-automatic-description =
    { $platform ->
       *[other] Ibisを使っていないときに新しいバージョンをインストールします。オフの場合は、「再起動してアップデート」を選ぶまでインストールしません。
    }
settings-paste-access-line =
    { $platform ->
        [macos] 元のアプリで Ibis が ⌘V を押せるようにします。
       *[other] 元のアプリで Ibis が Ctrl+V を押せるようにします。
    }
picker-native-settings-give-back-line = ペーストの1秒後にクリップボードの内容を戻します。
look-text-size-line = ピッカーと「設定」の文字サイズです。
settings-text-size-words = 文字 サイズ フォント 拡大 縮小 ズーム
settings-row-authors = 著者を表示
settings-row-authors-line = 各結果のタイトルの下に著者名を表示します。
settings-row-year = 年を表示
settings-row-year-line = 各結果の行末に日付を表示します。
settings-row-venue = 掲載誌やサイトを表示
settings-row-venue-line = 各結果に、掲載誌やウェブサイトなどの掲載先を表示します。
settings-doi-words = デジタルオブジェクト識別子 DOI
settings-tags-words = キーワード タグ 行 詳細
settings-row-details-words = 行 詳細 著者名 年 日付 掲載誌 掲載先 ウェブサイト 表示 非表示
settings-preview-panel = ピッカーの横にプレビューを表示
settings-preview-panel-line = 検索中に、選択した参考文献の引用と文献リストの項目を表示します。
settings-preview-panel-words = プレビュー パネル 引用 文献リスト クイックルック
settings-file = 設定ファイル
settings-file-line = すべての設定は、編集できる1つのテキストファイルに保存されています。
settings-file-open = 設定ファイルを開く
settings-file-unreadable = Ibisがこのファイルを使うには修正が必要です。{ $reason }
settings-file-unknown = Ibisが使用しない設定（{ $names }）はそのまま保持します。
settings-file-words = 設定 ファイル JSON テキスト 編集 エディタ 構成 詳細
settings-reset-all = すべての設定をリセット
settings-reset-all-line = ライブラリ以外の設定をデフォルトに戻します。
settings-reset-all-button = すべての設定をリセット
settings-reset-all-confirm = すべての設定をリセットしますか？
settings-reset-all-confirm-line = 設定がデフォルトに戻ります。8秒以内なら取り消せます。
settings-reset-all-confirm-button = リセット
settings-reset-all-done = すべての設定をリセットしました。
settings-reset-all-words = リセット デフォルト 復元 消去 やり直し
settings-density-words = 行 間隔 コンパクト ゆったり リスト サイズ
settings-about = Ibisについて
settings-about-description = Ibisのバージョン、アップデート、開発元の情報を表示します。

settings-sidebar-using = Ibisの使い方
settings-sidebar-connections = 接続
settings-sidebar-control = 操作
settings-citing = 引用
settings-integrations = 連携
settings-online = オンライン
settings-more = その他のオプション
settings-library-source = ソース
settings-library-reload = ライブラリを再読み込み
settings-reload = 再読み込み
settings-library-reload-line = ライブラリから最新の参考文献を読み込みます。
settings-zotero-profile = Zoteroプロファイル
settings-zotero-profile-line = Zoteroが閉じているときにIbisが読み込むライブラリを選択します。
settings-zotero-profile-default = 必要なときに確認
settings-zotero-groups = Zoteroライブラリとグループ
settings-zotero-groups-line = どのZoteroライブラリを検索するかを選択します。
settings-zotero-personal = マイライブラリ
settings-zotero-group = グループ
settings-zotero-groups-unavailable = 利用できるグループを確認するには、Zoteroを開いてください。
settings-zotero-better-bibtex = Better BibTeXのキーを使用
settings-zotero-better-bibtex-line = Zoteroに独自のキーがない場合はBetter BibTeXのキーを使用します。この選択を変更した後、ライブラリを再読み込みしてください。
settings-zotero-auto-export = .bibを最新に保つ
settings-zotero-auto-export-how = 設定方法
settings-zotero-auto-export-missing = Better BibTeXはインストールされていません
settings-zotero-auto-export-missing-line = LaTeX、Pandoc、Overleafで使う .bibファイルは、Zoteroの Better BibTeXプラグインで最新の状態に保てます。Zoteroの「ツール」＞「プラグイン」からインストールしてください。
settings-zotero-auto-export-none = 自動書き出しは未設定
settings-zotero-auto-export-none-line = Zoteroで、ライブラリやコレクションを Better BibLaTeXまたは Better BibTeX形式で書き出し、「更新を続ける」をオンにします。
settings-zotero-auto-export-on = Better BibTeXで自動更新中
settings-zotero-auto-export-on-line = Better BibTeXがZoteroから { $files } を更新します。Ibisは読み込むだけで、変更しません。
settings-library-kept = Better BibTeXで管理
settings-library-kept-line = Better BibTeXがZoteroからこのファイルを書き換えます。Ibisは読み込むだけで、変更しません。参考文献を追加するにはZoteroを使ってください。
settings-citing-formats = 形式
settings-default-format = 引用と文献リストのデフォルト形式
settings-default-format-line = 書類の引用と文献リストに使う通常のスタイルを設定します。
settings-format-default = おすすめの形式
settings-app-formats = アプリごとの形式
settings-app-formats-line = アプリやサイトごとに記憶した形式を管理します。
settings-edit-app-formats = 形式を管理
settings-app-formats-empty = アプリやサイトごとの形式はまだ保存されていません。
settings-citation-locale = 引用の言語
settings-citation-locale-line = 書式付き引用の用語、日付、句読点にこの言語を使います。
settings-citation-style-default = スタイルの言語を使用
settings-picker-appearance = 外観
settings-picker-row-fields = 結果の詳細
settings-picker-behaviour = 動作
settings-double-click = ダブルクリックで引用をペーストまたはコピー
settings-double-click-line = 選択した参考文献をダブルクリックすると、Returnキーと同じ操作ができます。
settings-double-click-words = マウス クリック ペースト コピー 引用
settings-commands-in-search = >でコマンドを開く
settings-commands-in-search-line = 検索フィールドの先頭に > を入力すると、ピッカーのコマンドを検索できます。
settings-commands-in-search-words = コマンド パレット アクション 大なり記号
settings-item-type = 文献の種類を表示
settings-item-type-line = タイトルの横に参考文献の種類を示すアイコンを表示します。
settings-item-type-words = アイコン 書籍 論文 種類 行 フィールド
settings-picker-size = ピッカーのサイズ
settings-picker-size-line = 画面上でのピッカーの大きさを選びます。
settings-picker-size-words = ウインドウ 幅 高さ コンパクト 大きさ
settings-picker-compact = コンパクト
settings-picker-standard = 標準
settings-picker-large = 大
settings-search-icon = 検索アイコン
settings-search-icon-line = ピッカーの検索フィールドの横に表示するアイコンを選びます。
settings-search-icon-words = 鳥 虫眼鏡 ロゴ なし ヘッダー
settings-search-icon-bird = Ibisの鳥
settings-search-icon-magnifier = 虫眼鏡
settings-search-icon-none = なし
settings-remember-search = 前回の検索を記憶
settings-remember-search-line = Ibisを終了するまで、最後に使った検索語を再利用します。
settings-remember-search-words = 再表示 前回 検索語 履歴
settings-editor-title = エディタ
settings-keys-opening = Ibisを開く
settings-keys-citing = 引用
settings-keys-navigation = ナビゲーション
settings-keys-library = ライブラリ
settings-keys-view = 表示
settings-keys-help = ヘルプとコマンド
settings-reset-picker-keys = ピッカーの全ショートカットをリセット
settings-reset-picker-keys-line = このコンピュータでピッカーのすべてのショートカットをデフォルトに戻します。
settings-reset-keys-button = ピッカーのショートカットをリセット
settings-permission-portal = グローバルショートカット
settings-permission-portal-line = デスクトップのショートカットで、どのアプリからでもIbisを開けるようにします。
settings-permission-portal-ready = ショートカットを登録済み
settings-permission-portal-needed = デスクトップでの承認が必要
settings-permission-shortcuts = ショートカットを確認
settings-permission-ai-line = 接続したAIアプリが、このコンピュータ上のIbisにリクエストを送れるようにします。
settings-permission-ai-ready = AIアプリが接続されています
settings-permission-ai-needed = 接続済みのAIアプリなし
settings-permission-connections = 接続の管理
settings-permission-online-line = 指定したオンライン照会で、識別子や検索語を送信できるようにします。
settings-permission-online = オンライン設定を確認
settings-permission-editor-line = このコンピュータのエディタからIbisに引用をリクエストできるようにします。
settings-permission-editor-ready = ローカルリクエストの受信中
settings-permission-editor-unavailable = 有効 · リクエストを受信できません
settings-permission-citing = ペーストの許可を確認
settings-permission-on = 許可済み
settings-permission-off = オフ
settings-reset-page = このページをリセット
settings-reset-page-line = このページの設定をデフォルトに戻します。
settings-page-reset-done = このページの設定をリセットしました。
settings-reset-row = デフォルトに戻す
settings-library-switched = ライブラリが切り替えられました。
settings-changed = デフォルトから変更済み
settings-settings-files = 設定ファイル
settings-troubleshooting = トラブルシューティング
settings-import = 設定を読み込む
settings-import-line = Ibisの設定バックアップから、ほかのコンピュータでも使える設定を読み込みます。
settings-import-button = 読み込む…
settings-import-confirm = 設定を読み込みますか？
settings-import-confirm-line = 選択したバックアップの設定がIbisに適用されます。
settings-import-done = 設定を読み込みました。
settings-export = 設定を書き出す
settings-export-line = ほかのコンピュータでも使える設定のバックアップを保存します。
settings-export-button = 書き出す…
settings-export-done = 設定を書き出しました。
settings-diagnostics = 診断情報
settings-diagnostics-line = 問題を報告する際に共有できる診断レポートをオフラインで作成し、コピーします。
settings-choose = 選択…
settings-about-title = 情報
settings-about-app-name = Ibis
settings-about-creator = 開発者：Diyanko Bhowmik
settings-about-licence = Ibisライセンス
settings-about-licence-line = GNU Affero一般公衆利用許諾書（バージョン3以降）を表示します。
settings-view-licence = ライセンスを表示
settings-about-open-source = オープンソースライセンス
settings-about-open-source-line = このビルドに含まれるパッケージとそのライセンスを確認できます。
settings-view-licences = オープンソースライセンスを表示
settings-licences-search = ライセンスを検索
settings-licences-empty = 一致するライセンスはありません。
settings-about-links-line = プロジェクト情報を確認したり、問題を報告したりできます。
settings-about-links-button = リンクを表示
settings-about-changelog = 変更ログ
settings-about-privacy = プライバシー
settings-about-trademarks = 商標
settings-about-stable = 安定版
settings-about-nightly = Nightly
settings-about-development = 開発版
settings-about-version-line = バージョン{ $version }・{ $channel }
settings-about-build = ビルド{ $build }
settings-about-commit = コミット{ $commit }
settings-welcome-file = ライブラリファイルを開く…
settings-welcome-change = 変更…
settings-welcome-optional = オプションの設定
settings-welcome-done = 完了
settings-welcome-setup = ライブラリを選択
settings-welcome-start = 起動用のショートカット
settings-welcome-shortcut-card-done = ショートカットカードが表示されています
settings-practice-done = 練習完了

general-login-label =
    { $platform ->
        [macos] ログイン時に開く
        [windows] サインイン時に Ibis を起動
       *[linux] ログイン時に起動
    }
general-login-description = 再起動後もショートカットですぐにIbisを開けます。
general-login-place =
    { $platform ->
        [macos] 「システム設定」＞「一般」＞「ログイン項目と機能拡張」
        [windows] ［設定］＞［アプリ］＞［スタートアップ］
       *[linux] デスクトップの自動起動アプリ設定
    }
general-login-when =
    { $platform ->
        [windows] サインインする
       *[other] ログインする
    }
general-login-unsupported = このシステムでは、{ general-login-when }ときに { $name } を自動で起動できません。{ general-login-place }で追加できます。
general-login-needs-approval = macOSで許可が必要です。{ general-login-place }で { $name } をオンにしてください。
general-login-refused = システムにより、{ $name } はこの設定を変更できませんでした。{ general-login-place }で変更できます。
general-login-unreadable = { general-login-when }ときに起動するかどうかを { $name } で確認できませんでした。{ general-login-place }で確認してください。

general-menu-bar-label = メニューバーに表示
general-placement = Ibisを開く位置
general-placement-description = 作業中のディスプレイにIbisが開きます。そのディスプレイでIbisを移動したことがある場合は、前回の位置に開きます。
general-placement-words = 位置 画面 ディスプレイ 角 中央 起動
general-placement-centre = 中央
general-placement-top-left = 左上
general-placement-top-right = 右上
general-placement-bottom-left = 左下
general-placement-bottom-right = 右下
general-menu-bar-description = 非表示にした場合は、「アプリケーション」フォルダからIbisを開くと、この設定に戻れます。
general-paste-title = ペースト
general-behavior-title = 動作
general-paste-label = 元のアプリにペースト
general-paste-key =
    { $platform ->
        [macos] ⌘V
       *[other] Ctrl+V
    }
general-paste-description = オフの場合はIbisがコピーします。{ general-paste-key } でペーストしてください。
# $list is the system’s permission-list name, not an interface message code.
general-paste-allowed = 「プライバシーとセキュリティ」＞「{ $list }」で許可済み
general-paste-allowed-note = Ibisを開く前に使っていたアプリでだけ、Ibisが ⌘Vを1回押します。
general-paste-guide-title = Ibisにペーストを許可
general-paste-guide-why =
    { $platform ->
        [macos] 安全にペーストするには、キーボード入力先のウインドウを確認するためのアクセシビリティへのアクセスと、⌘V を押す許可が必要です。入力した内容は読み取りません。
       *[other] Ibis はキーボードの入力先を確認し、Ctrl+V を押してペーストします。入力した内容は読み取りません。
    }
general-paste-step-open = 「システム設定を開く」をクリックしてください。
general-paste-step-allow = 「プライバシーとセキュリティ」＞「{ $list }」で { $name } をオンにしてください。
general-paste-step-return = 書類に戻ってIbisを開き直してください。Enterキーを押すと再試行できます。
general-paste-pane = 「プライバシーとセキュリティ」＞「{ $list }」
general-paste-open = システム設定を開く
general-paste-drag = { $name } を「{ $list }」にドラッグ
general-paste-drag-keyboard = 押すとシステム設定が開きます。
general-paste-drag-fallback = リストにIbisがない場合は、ドラッグして追加してください。
general-paste-drag-failed = このIbisをドラッグできませんでした。システム設定の「＋」ボタンで追加してください。
general-paste-waiting = 許可を待っています…
general-paste-unreadable = Ibisはペーストの許可を確認できませんでした。確認できるまで、自動ペーストはオフになります。
general-paste-granted = ペーストがオンになりました。
general-paste-return-failed = 引用に戻ることができませんでした。続行するにはショートカットでIbisを開いてください。
general-paste-stale = オンにしても待機中のままの場合は、システム設定のリストから { $name } を削除し、このIbisを追加し直してオンにしてください。

general-rows = 行
general-rows-description = 「ゆったり」では参考文献1件を2行で表示します。「コンパクト」では1行で表示するため、一度に多くの結果が表示されます。
general-density-compact = コンパクト
general-density-comfortable = ゆったり

shortcuts-open = Ibisを開く
shortcuts-description = ショートカットをクリックして、新しいキーを入力します。Escキーでキャンセルできます。
shortcuts-record = ショートカットを入力…
shortcuts-use-default = デフォルトを使用
shortcuts-change = 変更…
shortcuts-not-assigned = 未割り当て
shortcuts-awaiting-approval = デスクトップに表示されたウインドウでショートカットを承認してください。
shortcuts-open-from-launcher = ショートカットを設定するには、アプリケーションランチャーからIbisを開いてください。
shortcuts-parent-unavailable = デスクトップのショートカット設定ウインドウを開けませんでした。
shortcuts-configure-failed = デスクトップのショートカット設定を開くことができませんでした。もう一度お試しください。
shortcuts-failed = ショートカットを変更できませんでした。もう一度お試しください。
shortcuts-read-failed = ショートカットを確認できませんでした。「設定」を開き直してください。
shortcuts-refusal-invalid = そのキーの組み合わせは使えません。別のショートカットをお試しください。
shortcuts-refusal-needs-modifier = Controlキー、Altキー、Commandキーのいずれかを含めてください。Shiftキーだけでは使えません。
shortcuts-refusal-app-shortcut = そのショートカットはアプリのコマンドで使われています。別の修飾キーを追加してください。
shortcuts-refusal-alt-gr = Windowsでは、Ctrl+Altと文字入力用のキーの組み合わせはAltGrとして使われます。別のショートカットをお試しください。
shortcuts-refusal-in-use = 別のアプリやシステムがそのショートカットを使用している可能性があります。別のショートカットを試してみてください。
shortcuts-refusal-unavailable =
    { $platform ->
        [windows] 別のアプリがこのショートカットを使用している可能性があります。［スタート］メニューから Ibis を開いてください。
       *[linux] このデスクトップではグローバルショートカットを利用できません。アプリケーションランチャーからIbisを開いてください。
    }
shortcuts-refusal-not-saved = ショートカットは現在使えますが、次回の起動に備えて保存できませんでした。もう一度お試しください。
shortcuts-command-format = 形式を変更
shortcuts-command-pin = ウインドウを開いたままにする
shortcuts-command-keys = キーボードショートカット
shortcuts-command-more = その他
shortcuts-command-change-last = 最後の引用を変更
shortcuts-command-source = ソースを開く
shortcuts-command-settings = 設定
shortcuts-command-quit = Ibisを終了
shortcuts-picker-conflict = そのショートカットは{ $command }に使用されます。別のショートカットをお試しください。
shortcuts-region-search = 検索中
shortcuts-region-library = ライブラリ
shortcuts-region-picker = Ibis内のどこでも
shortcuts-region-menu = メニュー内
shortcuts-region-system = Ibisを開く
shortcuts-region-citation = 引用の編集中
shortcuts-action-change-last = 直前にペーストした引用を編集
shortcuts-action-source = ソースを開く
shortcuts-action-choose-source = ライブラリを選択
shortcuts-action-reveal-source = ソースのあるフォルダを表示
shortcuts-action-open = どのアプリからも
shortcuts-action-copy = 引用をペーストまたはコピー
shortcuts-action-paste = 引用をペースト
shortcuts-action-copy-only = 引用をコピー
shortcuts-action-add = 別の参考文献を追加
shortcuts-action-move = 検索結果内を移動
shortcuts-action-pick = 番号で結果を選び、ペーストまたはコピー
shortcuts-action-peek = 選択中の参考文献をプレビュー
shortcuts-action-escape = 前に戻るか非表示にする
shortcuts-action-format = 形式を変更
shortcuts-action-more = その他のアクション
shortcuts-action-pin = ウインドウを開いたままにする
shortcuts-action-keys = キーボードショートカットを表示
shortcuts-action-settings = 設定を開く
shortcuts-action-quit = Ibisを終了
shortcuts-action-undo = 取り消す
shortcuts-action-text-size = テキストを大きくまたは小さくする
shortcuts-action-citation-move = 参考文献の間を移動
shortcuts-action-citation-remove = 参考文献を削除
shortcuts-action-citation-reorder = 参考文献の順序を変更
shortcuts-action-citation-open = 詳細を表示
shortcuts-action-citation-focus = 引用に移動
shortcuts-action-inspector = 引用の詳細を表示
shortcuts-action-send = エディタに送信
shortcuts-action-menu-move = メニュー内を移動
shortcuts-action-menu-ends = 最初または最後の項目に移動
shortcuts-action-menu-choose = 項目を選択
shortcuts-action-menu-leave = メニューを閉じて検索に戻る
shortcuts-or = または
# Keys named by a word, as the system's own menus and keyboards write them.
key-enter = Enter
key-escape = Esc
key-home = Home
key-end = End
key-tab = Tab
key-space = スペース
key-backspace = Backspace
key-delete = Delete
key-plus = プラス
key-minus = マイナス
key-ctrl = Ctrl
key-alt = Alt
key-shift = Shift
key-super = Super
key-click = クリック
# After the keys held while clicking: ⌘-click, Ctrl+click.
key-click-held = クリック

about-automatic = 自動的にアップデートを確認
about-automatic-description = GitHubから小さなアップデートファイルを1日数回読みます。
about-check = アップデートを確認
about-check-label = アップデートを確認
about-check-description = 新しいIbisがインストール可能かどうかを確認します。
settings-advanced-title = 詳細
settings-reset-words = リセット デフォルト 復元 デフォルトを使用
about-checking = 確認中…
about-check-failed = Ibisはアップデートを確認できませんでした。もう一度お試しください。
about-check-newest = 最新バージョンをお使いです。
about-check-busy = アップデートを確認中か、アップデートの実行を確認する画面が表示されています。
about-copied = コピー済み
about-copy-version = バージョンをコピー
about-version-copied = バージョンをコピーしました。
about-copy-failed = バージョンをコピーできませんでした。
about-version = バージョン { $version }
about-mission = 1つのショートカットで、どのアプリからでもライブラリの参考文献を引用できます。
about-fact-thoth = 古代エジプトでは、トキは書記の神トートを表していました。
about-fact-scarlet = ショウジョウトキの鮮やかな赤色は、餌のエビやカニに由来します。
about-fact-bill = トキは長く曲がったくちばしを泥に差し込み、手触りで餌を探します。
about-fact-flight = トキはV字隊列で飛び、交代で先頭を務めます。
about-fact-label = トキの豆知識
about-updates = アップデート
about-links = リンク
about-website = ウェブサイト
about-source = ソースコード
about-problem = 問題を報告する
about-licences = ライセンス
about-free = AGPL 3.0で提供されるフリーソフトウェア
about-unavailable = この版のIbisは自動でアップデートされません。Microsoft Storeなど、インストール元からアップデートしてください。


# Settings window pages and visual choices.
settings-look = 外観
settings-citations = 引用
attachment-text-title = 添付ファイルのテキスト
attachment-text-label = AIアプリによる添付ファイルのテキストの読み取りを許可
attachment-text-words = 添付ファイル 全文 PDF
attachment-text-empty = ライブラリは開いていません。
attachment-text-loading = ライブラリの候補を読み込み中…
settings-list-search = 検索
settings-search = 設定を検索
settings-no-results = 「{ $query }」に一致する設定はありません。
settings-results = 検索結果
settings-results-count = { $count ->
   *[other] { $count } 件
    }
settings-read-failed = Ibisは設定を読み取れませんでした。再度設定を開いてお試しください。
settings-forget-failed = アプリに記憶した形式を解除できませんでした。保存済みの形式を表示しています。
settings-open-failed = Ibisの設定ファイルを開けませんでした。
settings-choice-failed = この設定を保存できませんでした。保存済みの値を表示しています。
settings-startup-words = 起動 開く 再起動 ログイン
settings-windows-startup-disabled-by-user = WindowsでIbisが無効になっています。［設定］＞［アプリ］＞［スタートアップ］でオンにしてください。
settings-windows-startup-disabled-by-policy = Windowsのポリシーにより、サインイン時にIbisを起動できません。
settings-windows-startup-enabled-by-policy = Windowsのポリシーにより、サインイン時にIbisが起動します。
settings-windows-startup-read-failed = Windowsのスタートアップ設定を読み込めませんでした。
settings-windows-startup-change-failed = Windowsでサインイン時のIbisの起動設定を変更できませんでした。
settings-paste-words = ペースト コピー クリップボード Enter
settings-app-delivery = アプリごとの引用の挿入方法
settings-app-delivery-line = Enterキーを押したときの動作をアプリごとに設定します。
settings-app-delivery-help = Enterキーを押したときの動作をアプリごとに設定します。「設定を解除」で、そのアプリ用に保存した設定を削除します。
settings-app-delivery-copy-only = コピーのみ
settings-app-delivery-forget = 設定を解除
settings-app-delivery-empty = 引用を挿入すると、挿入先のアプリがここに表示されます。
settings-app-delivery-unknown = 不明なアプリ
settings-appearance-words = ダークモード ライト テーマ システム
look-appearance = 外観
look-appearance-description = システムの外観に合わせるか、Ibisの外観を「ライト」または「ダーク」に設定します。
look-system = システム
look-light = ライト
look-dark = ダーク
look-accent = アクセントカラー
look-accent-description = 選択範囲やボタンに、MacのアクセントカラーまたはIbisの朱色を使います。
look-accent-system =
    { $platform ->
        [macos] Macの設定に合わせる
       *[other] システムの設定に合わせる
    }
look-accent-ibis = Ibisの朱色
look-accent-words = カラー 色 朱色 赤
look-window-size = ウインドウサイズ
look-window-size-description = ピッカーを開いたときのウインドウサイズです。
look-window-small = 小
look-window-medium = 中
look-window-large = 大
look-window-custom = カスタム
look-window-custom-note = ピッカーの端をドラッグしてサイズを調整できます。サイズはディスプレイごとに記憶されます。
look-text-size = テキストサイズ
look-text-size-description =
    { $platform ->
        [macos] Ibisと「設定」の文字サイズです。Mac全体の文字サイズとは別に設定できます。
       *[other] Ibisと「設定」の文字サイズです。システム全体の文字サイズとは別に設定できます。
    }
look-text-smaller = 小さく
look-default-text = デフォルト
look-larger-text = 大きく
citations-default = デフォルトの形式

citations-default-description = アプリごとに形式を記憶していない場合に、ワープロ、メール、ブラウザで使用する形式です。
citations-recent = 最近の引用
citations-recent-description = アプリごとに最近引用した参考文献を表示します。オフにすると履歴が消去されます。
citations-recent-words = 履歴 最近 ここで引用 消去 プライバシー
citations-editor = エディタから引用
citations-editor-line = 設定済みのエディタからIbisを開き、選択した引用を受け取れるようにします。
citations-editor-description = Better BibTeXの「Cite as You Write」を通じて、このコンピュータのエディタからピッカーを開き、選択した引用を受け取れます。ウェブページからは利用できず、データがこのコンピュータの外に送信されることもありません。
citations-editor-words = CAYW Cite as You Write VS Code VSCode Better BibTeX Zotero エンドポイント ポート URL エディタ
citations-editor-address = エディタ用のアドレス
citations-editor-address-description = エディタの「Cite as You Write」のURL設定にペーストしてください。このアドレスを知っている人は誰でも、このコンピュータのピッカーを開けます。オフにしてからオンにすると、新しいアドレスが作成されます。
citations-editor-copy = アドレスをコピー
citations-editor-copied = コピー済み
citations-editor-port-in-use = エディタ用のポートを開けなかったため、この機能はオフになっています。
citations-editor-bad-setting = 保存されたエンドポイントは使用できません。新しいアドレスを作成するには、オフにしてからオンにしてください。
citations-editor-unavailable = エディタのアドレスが利用できません。Ibisを再度開いてみてください。
citations-editor-not-saved = エンドポイントを変更できませんでした。もう一度お試しください。

settings-shortcut-restored = デフォルトのショートカットに戻しました


settings-newer-title = 新しいバージョンのIbisの設定
settings-newer-description = このバージョンのIbisでは、この設定は読み取り専用です。
settings-read-only = 設定ファイルは読み取り専用です。保存された値が表示されます。

citations-key-formats = 引用キー
citations-style-formats = 引用スタイル
# Output names and descriptions that are words, not proper names; English repeats the engine's own.
output-name-pandoc-bare = Pandoc（括弧なし）
output-name-keys = キーのみ
output-name-doi-links = DOIリンク
output-name-scannable-cite = Zotero RTF/ODF Scan
output-name-chicago-author-date = Chicago（著者・年）
output-name-chicago-notes-bibliography = Chicago（注）
output-name-gb-numeric = GB/T 7714（番号）
output-name-gb-author-date = GB/T 7714（著者・年）
output-name-gb-note = GB/T 7714（注）
output-description-apa = APA（第7版）
output-description-chicago-notes-bibliography = Chicago（注・文献リスト）
output-description-mla = MLA（第9版）
output-description-gb-numeric = GB/T 7714-2025（番号）
output-description-gb-author-date = GB/T 7714-2025（著者・年）
output-description-gb-note = GB/T 7714-2025（注）
citations-filter-formats = 形式を絞り込む

# Quiet feedback, counted on this device only.
delight-ibis = Ibis
delight-tip = { $keys }を使うと、引用を挿入したあともIbisを開いたままにできます。
delight-library100 = 100件の参考文献。良いスタートです。
delight-library1000 = 参考文献1,000件。ライブラリが充実してきました。
delight-library10000 = 1万件の参考文献。素晴らしいライブラリです。
delight-empty = ペーストする参考文献を選択してください。
delight-loading = ライブラリを開いています。
delight-no-library = 参考文献をペーストするには、ライブラリを開いてください。
delight-zoom = { $percent }%
delight-citation = { $count ->
    [1] 最初の引用
   *[other] { $count } 件目の引用
    }
delight-anniversary = Ibisを使い始めて、今日で1年です。
delight-about-words = Ibis バージョン 情報 トート
canvas-hovered = ホバーした
canvas-pressed = 押された
canvas-focused = キーボードのフォーカス

general-small-surprises-label = 小さなサプライズ
general-small-surprises-description = 引用数などの節目に短いお知らせを表示します。
settings-surprises-words = サプライズ イースターエッグ 楽しみ
general-show-tips-label = ヒントを表示
general-show-tips-description = ピッカーに「知っていましたか？」のヒントを1日1件表示します。
settings-tips-words = 豆知識 ヒント ヘルプ 学習
general-show-copy-receipt-label = コピーの確認を表示
general-show-copy-receipt-description = 引用をコピーするたびに、短い確認メッセージを表示します。
general-show-copied-text-label = コピーしたテキストを表示
general-show-copied-text-description = コピーの確認メッセージに、コピーした引用を表示します。
settings-copied-text-words = 通知 コピー クリップボード 確認
delight-name = アプリ名の由来は、古代エジプトで文字と記録をつかさどる神トートの象徴とされたトキです。
delight-fact-touch = シロトキはくちばしを泥に差し込み、感触を頼りに餌を探します。
delight-fact-scarlet = ショウジョウトキの赤い羽は、餌とする甲殻類などの色素に由来します。
delight-fact-mummies = 古代エジプトでは、トキをミイラにして神トートにささげていました。
delight-fact-national = ショウジョウトキはトリニダード・トバゴの国鳥の1つです。
delight-fact-flight = ホオアカトキはV字隊列で飛び、交代で先頭を務めます。
undo-action = { $action }を取り消す
undo-remove = { $reference }を削除
undo-reset-window = ウインドウの位置をリセット
undo-shortcut = デフォルトのショートカットに戻す

undo-removed = { $reference }を削除しました。

choice-use-zotero = Zoteroを使用
choice-zotero-help = Zoteroを開いていても、閉じていてもライブラリを利用できます
choice-library-file = ライブラリファイルを選択…
choice-library-file-help = { -library-formats }
choice-drop-file = { -library-formats }のファイルをこのウインドウにドラッグすることもできます。
keys-title = キーボードショートカット
keys-close = 戻る
keys-action = アクション
keys-shortcut = ショートカット
shortcuts-filter = ショートカットを絞り込む
shortcuts-empty = 一致するアクションはありません

choice-use-file = { $name }を使用
choice-back = 別のソースを選択

backup-words = バックアップ 復元 書き出し 読み込み 移動 移行 新しいコンピュータ 同期 iCloud OneDrive
backup-label = 設定をバックアップ
backup-description =
    { $platform ->
        [linux] 別のコンピュータで設定を復元するためのファイルを保存します。ウインドウの位置はこのコンピュータに保持されます。
       *[other] 別のコンピュータで設定を復元するためのファイルを保存します。Ibisにペーストを許可したアプリの情報とウインドウの位置は、このコンピュータに保持されます。
    }
backup-button = バックアップ…
backup-saved = { $file }に保存しました。
restore-label = 設定を復元
restore-description = バックアップから設定を復元します。Ibisは変更内容を先に表示し、現在の設定を settings.json.bak に保存します。
restore-button = 復元…
restore-from = { $system }でIbis { $version }が作成したバックアップ
restore-same = このコンピュータにはすでにこれらの設定があります。
restore-confirm = 復元して再起動
restore-cancel = キャンセル
restore-restarting = 復元された設定でIbisを再起動しています…
backup-change = { $setting }: { $from } → { $to }
backup-note-library = バックアップに記録されている文献リストは、このコンピュータにありません。設定は保持され、ファイルを配置するとIbisで利用できます。
backup-note-shortcut = バックアップにこのシステム用の起動ショートカットがないため、このコンピュータの設定を保持します。
backup-note-repairs = このコンピュータの設定ファイルは破損しているか、見つかりません。復元すると設定ファイルが作成され、破損したファイルがあれば同じフォルダに保存されます。
backup-setting-library = ライブラリ
backup-setting-shortcut = { $system }でIbisを開くショートカット
backup-value-default = デフォルト
backup-value-on = オン
backup-value-off = オフ
backup-value-zotero = Zoteroの「マイライブラリ」
backup-value-zotero-many = Zoteroライブラリ{ $count }件
backup-value-zotero-group = Zoteroグループ { $id }
backup-problem-not-downloaded = バックアップはまだこのコンピュータにダウンロードされていません。クラウドフォルダからダウンロードしてから、もう一度お試しください。
backup-problem-unreadable = Ibisはそのファイルを読み取れませんでした。何も変わりませんでした。
backup-problem-not-a-backup = そのファイルはIbis設定のバックアップではありません。何も変更されていません。
backup-problem-settings-file = 指定されたファイルはIbisの設定ファイルです。バックアップファイルを選択してください。
backup-problem-newer = このバックアップは新しいバージョンのIbisで作成されました。Ibisをアップデートしてから、もう一度お試しください。
backup-problem-invalid = そのバックアップは破損しています。何も変わりませんでした。
backup-problem-settings-unusable = Ibisは設定ファイルをそのまま使用できません。何も変わりませんでした。
backup-problem-busy = 別のIbisが設定を保存しています。保存が終わってから、もう一度お試しください。設定は変更されていません。
backup-problem-changed = バックアップが表示された後、設定が変更されました。もう一度選択してください。
backup-problem-not-saved = 設定を保存できませんでした。設定は変更されていません。

## The picker, setup, menus, notices and receipts.

reader-show = PDFを表示
reader-hide = PDFを非表示
reader-cite = このページを引用
reader-page-in-view = 表示中のページ
reader-thumbnails = ページ
reader-pages = PDFのページ
reader-region = { $title }のページ
reader-unknown = PDF { $index }／{ $count }ページ · 印刷ページ番号なし
reader-ask = PDFの{ $index }ページ目に印刷されているページ番号を入力してください。
reader-use-nearby = 前後のページにも適用
# The PDF reader beside the picker. $index and $count are numbers.
reader-page-of = PDF { $index }／{ $count }ページ
reader-find = PDF内を検索
reader-find-tip = PDF内を検索（⌘F）
reader-quick-look = クイックルック
reader-printed-page = 印刷ページ番号
reader-printed = 印刷ページ
reader-printed-tip = ページに印刷されている番号を入力
reader-quote = 出典付きの引用文
reader-quote-tip = 選択したテキストを出典付きでコピー
reader-quote-needs = ページ番号が印刷されたページでテキストを選択
reader-quote-copied = 引用文を出典付きでコピーしました。
reader-quote-failed = 引用文をコピーできませんでした。
reader-no-matches = 一致はありません
reader-match = { $index }／{ $count }件
reader-previous-match = 前の一致箇所
reader-next-match = 次の一致箇所
reader-close-find = 検索を閉じる
reader-close-find-tip = 検索を閉じる（Esc）
reader-page-thumbnails = ページのサムネール
reader-recently-cited = 最近の引用先
reader-open-in-zotero = Zoteroで開く
reader-open-in-zotero-tip = このページをZoteroで開く
peek-label = { $title }の詳細
peek-container = 掲載先
peek-year = 年
peek-type = 種類
peek-key = 引用キー
key-source-bibtex = BibTeXファイル
key-source-csl-json = CSL-JSONファイル
key-source-zotero = Zoteroの引用キーフィールド
key-source-zotero-extra = Zoteroの「その他」フィールド
key-source-better-bibtex = Better BibTeX
picker-key-origin = { $key } · { $sources }
locator-act = 幕
locator-appendix = 付録
locator-article-locator = 条
locator-book = 編
locator-canon = 戒律
locator-chapter = 章
locator-column = 段
locator-elocation = 位置
locator-equation = 式
locator-figure = 図
locator-folio = 葉
locator-issue = 号
locator-line = 行
locator-note = 注
locator-opus = 作品番号
locator-page = ページ
locator-paragraph = 段落
locator-part = 部
locator-rule = 規則
locator-scene = 場
locator-section = 節
locator-sub-verbo = 見出し語
locator-supplement = 補遺
locator-table = 表
locator-timestamp = 時刻
locator-title-locator = タイトル
locator-verse = 節
locator-version = 版
locator-volume = 巻
citation-details-locator-type = 引用箇所の種類
locator-short-page = ページ
locator-short-chapter = 章
locator-short-section = 節
locator-short-paragraph = 段落
locator-short-line = 行
locator-short-verse = 節
locator-short-volume = 巻
locator-short-book = 編
locator-short-part = 部
locator-short-figure = 図
locator-short-table = 表
locator-short-note = 注
locator-short-appendix = 付録
locator-short-article-locator = 条
locator-short-canon = 戒律
locator-short-column = 段
locator-short-elocation = 位置
locator-short-equation = 式
locator-short-folio = 葉
locator-short-issue = 号
locator-short-opus = 作品
locator-short-rule = 規則
locator-short-scene = 場
locator-short-sub-verbo = 見出し語
locator-short-supplement = 補遺
locator-short-timestamp = 時刻
locator-short-title-locator = 表題
locator-short-version = 版
locator-short-act = 幕
citation-details-add-prefix = 前に付けるテキスト
citation-details-add-suffix = 後ろに付けるテキスト
citation-token-remove = { $reference }を削除
citation-details-locator-filter = 種類を検索
citation-details-locator-placeholder = 値を追加
key-move-left = 左に移動
key-move-right = 右に移動
key-edit-citation = 引用の詳細を表示
key-go-to-citation = 引用に移動
picker-order-kept = 指定した順序を保持
picker-your-order = 指定した順序
citation-details-prefix = 前に付けるテキスト
citation-details-suffix = 後ろに付けるテキスト
citation-details-none = なし
citation-details-page-placeholder = ページを追加
citation-details-page-hint = 文献に記載されたとおりのページ番号、範囲、または複数のページを指定できます。
citation-details-form = 表示
citation-details-examples-unavailable = 例は利用できません。
# Why a citation form is left out of the Show as menu.
citation-details-unavailable-entries = 文献リストの項目では、著者名の表示方法を変更できません。別のスタイルを選択してください。
citation-details-unavailable-keys-only = 「キーのみ」では、著者名の表示方法を変更できません。別の出力形式を選択してください。
citation-details-unavailable-textcite = \textcite では使用不可
citation-details-unavailable-cited-alone = 単独で引用する場合のみ
citation-details-unavailable-output = この出力形式では使用不可
citation-details-edit = { $reference }を編集
citation-details-details = { $reference }の引用の詳細
operation-failures-recent-history = 最近の引用履歴を消去できませんでした。もう一度お試しください。
operation-failures-project = 照合に使用する .bib ファイルを変更できませんでした。もう一度お試しください。
operation-failures-row-context = 行のメニューを開けませんでした。Enterキーでコピー、Shift+Enterキーで追加できます。
operation-failures-status = ライブラリを確認できませんでした。ファイルを選び直してください。
operation-failures-shortcut = ショートカットを確認できませんでした。メニューバーまたはトレイからIbisを開いてください。
operation-failures-choose = ファイル選択ダイアログを開けませんでした。もう一度お試しください。
operation-failures-drop-refused = { -library-formats }のファイルを1件ずつドロップしてください。
operation-failures-zotero = IbisはZoteroの読み込みを開始できませんでした。もう一度お試しください。
operation-failures-samples = Ibisではサンプルライブラリを変更できませんでした。もう一度お試しください。
operation-failures-zotero-groups = Zoteroグループの一覧を取得できませんでした。Zoteroが開いていることを確認してから、もう一度お試しください。
operation-failures-reload = Ibisはライブラリを再読み込みできませんでした。ファイルをもう一度選択してください。
operation-failures-hide = このウインドウを非表示にできませんでした。もう一度お試しください。
operation-failures-pin = ウインドウを開いたままにする設定を変更できませんでした。もう一度お試しください。
operation-failures-preferences = 設定を保存できませんでした。再起動するまでは、この設定が適用されます。
operation-failures-window-size = Ibisはウインドウサイズを保存できませんでした。終了するまで保持されます。
operation-failures-quit = Ibisは終了できませんでした。もう一度お試しください。
operation-failures-update-events = アップデートの進行状況を取得できません。
operation-failures-picker-events = 検索フィールドにフォーカスを移動できませんでした。Ibisを再起動してから、もう一度お試しください。
operation-failures-library-events = ライブラリが自動で更新されない場合があります。「再読み込み」を選択するか、Ibisを再起動してください。
operation-failures-find-sources = このコンピュータでライブラリを検索できませんでした。ファイルを直接選択してください。
operation-failures-open-found = そのファイルを開くことができませんでした。新しいリストからもう一度選択してください。
operation-failures-settings = 設定を開けませんでした。もう一度お試しください。
operation-failures-app-choices = アプリごとの設定が破損しています。「ペースト」または「コピーのみ」を選び直してください。
operation-failures-app-read = アプリを特定できませんでした。デフォルトの設定が適用されます。
operation-failures-app-choice = このアプリの設定を保存できませんでした。もう一度お試しください。
operation-failures-app-delivery = 形式は保存しましたが、「ペースト」と「コピーのみ」の選択は保存できませんでした。挿入方法を選び直してください。
setup-sources-title = 参考文献はどこにありますか？
setup-sources-line =
    { $platform ->
        [linux] Ibisで参考文献を探して、引用をコピーできます。入力中の場所にペーストしてください。ライブラリは読み込むだけで、変更しません。
       *[other] Ibis が参考文献を探して、入力中の場所に引用をペーストします。ライブラリは読み込むだけで、変更しません。
    }
setup-return-hint = 設定が済んだら、{ $shortcut }でどのアプリからでもIbisを開けます。
setup-shortcut-unavailable = ショートカットを利用できません。メニューバーまたはシステムトレイからIbisを開いてください。
setup-no-shortcut = ショートカットは設定されていません。
setup-open-without-shortcut = メニューバーまたはシステムトレイからIbisを開いてください。
setup-opening-line = ライブラリを読み込んでいます。Zoteroを開く必要はありません。
setup-samples = サンプル参考文献を試す
setup-sample-label = サンプル
setup-sample-title = サンプル参考文献
# The Welcome window on first run and in the Help menu. $value is the step's number and $count how many there are.
onboarding-title = Ibisへようこそ
onboarding-progress = ステップ { $value }／{ $count }
onboarding-back = 戻る
onboarding-next = 続ける
onboarding-done = 完了
onboarding-paste-title =
    { $platform ->
        [macos] Ibis にペーストを許可
        [windows] Ibis がペースト
        [linux] Ibis にペーストを許可
       *[other] Ctrl+V でペースト
    }
onboarding-paste-line =
    { $platform ->
        [macos] 初回は macOS で許可を求められます。許可するまで、またはペーストがオフの場合は、Ibis が引用をコピーするので ⌘V を押してください。
        [windows] Enterキーで元のアプリに引用をペーストします。Alt+Enterキーでコピーできます。
        [linux] Wayland では初回にデスクトップで許可を求められます。許可するまで、またはペーストがオフの場合は、Ibis が引用をコピーするので Ctrl+V を押してください。
       *[other] Ibis が引用をコピーします。入力中の場所で Ctrl+V を押してください。
    }
onboarding-shortcut-title = どのアプリでもIbisを開く
onboarding-shortcut-line =
    { $platform ->
        [linux] 書いている場所でショートカットを押してください。システムの設定で変更できます。
       *[other] 書いている場所でショートカットを押してください。ほかのアプリですでに使われている場合は、別のキーを選んでください。
    }
onboarding-try-title =
    { $platform ->
        [macos] 書いている場所で試す
       *[other] 試してみる
    }
onboarding-try-shortcut = 任意のアプリで { $value } を押してください。
onboarding-try-line =
    { $platform ->
        [macos] 書くときに使うアプリに切り替えてください。そのアプリで Ibis を開くキーがカードに表示されます。
       *[other] タイトルの一部か著者名を入力し、Enter キーを押してください。
    }
onboarding-try-label = ライブラリを検索
onboarding-try-help = ピッカーを開いて、検索を試せます。
onboarding-practice-label = サンプルの参考文献で練習
onboarding-practice-help = Ibis内で検索と引用を試せます。
onboarding-practice-button = 試す
onboarding-show-keys = キーを表示
onboarding-show-keys-label = ショートカットを試す
onboarding-show-keys-line = 別のアプリに切り替えると、画面にカードが表示されます。
onboarding-card-title = { $value } で Ibis を開く
onboarding-card-line = このカードはIbisが開くと閉じます。
onboarding-card-taken = 別のアプリが{ $value }を使用しています。
onboarding-card-change = ショートカットを変更
onboarding-card-close = 閉じる
# The Demo window: the real picker over sample references, pasting into a pretend document.
# Nothing in it changes the person's own library, settings or apps.
demo-title = Ibisデモ
demo-line = サンプルの参考文献でIbisを試せます。ここでの操作は、お使いのライブラリや設定には反映されません。
# Present mode's slides: each scene opens on one, before the live window.
# Each tab's starting text; the citation goes in where the cursor is.
# $value is how many steps are done and $count how many there are.
setup-own-library = 自分のライブラリを使う
setup-own-library-help = Zoteroまたはライブラリファイルを選択
setup-empty-line = 参考文献を追加するか、別のライブラリを選んでください。
setup-zotero = Zotero
setup-find-libraries = このコンピュータで探す
setup-found-in = { $folder } で検出
setup-choose-found = 見つかったライブラリを選択
setup-found-title = このコンピュータで見つかったライブラリ
setup-find-help = Zoteroと .bibファイルを探す
setup-look-again = もう一度探す
setup-looking = Zoteroと .bibファイルを検索中…
setup-cut-short = 一部のフォルダが大きすぎて検索しきれませんでした。目的のファイルが一覧にない場合は、直接選んでください。
setup-nothing-found = Zoteroや .bibファイルが見つかりませんでした。ファイルを直接選んでください。
setup-missing-title = { $name } が見つかりません
setup-missing-line = ファイルが移動されたか、ドライブが接続されていない可能性があります。
setup-find = { $name } を探す
setup-find-file-help = 現在の場所を選択
setup-unreadable-title = { $name } を読み込めません
setup-zotero-closed-title = Zoteroを開いてライブラリを読み込む
setup-zotero-closed-line = 通常はZoteroを閉じたままライブラリを読み込めます。今回はZoteroを開いてください。
setup-zotero-missing-title = Zoteroライブラリが見つかりません
setup-zotero-missing-line = Zoteroが未インストールの場合は、インストールして一度開いてください。Ibisが自動で再開します。
setup-zotero-access-off-title = Zoteroのライブラリ共有がオフです
setup-zotero-access-off-waiting = オンにするとIbisが自動で再開します。
setup-open-zotero-help = Zoteroを開くとIbisが自動で再開します
setup-open-file-help = 対応するアプリでファイルを表示
setup-add-references-help = そのアプリで参考文献を追加
setup-zotero-profiles-title = Zoteroプロファイルを選択
setup-zotero-profiles-line = Zoteroは閉じています。読み込むプロファイルを選んでください。
setup-zotero-profiles-failed = Zoteroのプロファイルを取得できませんでした。Zoteroを開くとIbisが自動で再開します。
setup-zotero-saved-copy = 保存済みの個人ライブラリを検索するには、プロファイルを選択してください。
setup-other-title = { $name } を開けません
setup-the-library = ライブラリ
setup-try-again = 再試行
setup-try-again-help = ライブラリを読み込み直す
setup-another = 別のライブラリを使う
setup-another-help = Zoteroまたは別のライブラリファイル
session-menu = 起動後の引用…
session-title = 起動後の引用
session-about = Ibisを起動したあと、またはリストをリセットしたあとに、各アプリ用にコピーした引用の一覧です。Ibisは書類の中身を確認できないため、実際に挿入した引用は書類で確認してください。
session-empty = まだ引用がありません。コピーした引用の参考文献がここに表示されます。
session-close = 戻る
session-remove = 削除
session-reset = リストをリセット
session-undo-reset = リストのリセットを取り消す
session-full = リストが上限に達したため、それ以降の参考文献は追加されていません。
session-copy = 文献リストをコピー
session-save = 保存…
session-copied = 文献リストをコピーしました。
session-changed = リストが変更されました。内容を確認して、もう一度お試しください。
session-not-read = 参考文献を読み込めませんでした。もう一度お試しください。
session-not-formatted = これらの参考文献から文献リストを作成できませんでした。別のスタイルをお試しください。
session-not-copied = 文献リストをコピーできませんでした。もう一度お試しください。
session-not-saved = 文献リストを保存できませんでした。もう一度お試しください。
writing-title = プロジェクト
writing-loading = プロジェクトを読み込み中…
writing-saving = プロジェクトを保存中…
writing-menu = 新規プロジェクト…
writing-about = プロジェクトには引用形式と、必要に応じて文献リストをまとめて保存できます。アプリごとに選択が記憶され、変更はこのプロジェクトを使うすべての場所に反映されます。Ibisは個々の書類を識別しません。
writing-session-only = Ibisではアプリを識別できないため、このプロジェクトはIbisが終了するまでのみ適用されます。
writing-close = 閉じる
writing-none = プロジェクトなし
writing-empty = プロジェクトはまだありません。選択するまではアプリの引用形式が使われます。
writing-use = { $name } を使用
writing-selected = 選択したプロジェクト
writing-selected-label = 選択済み
writing-format = 形式：{ $name }
writing-bibliography = 文献リスト：{ $name }
writing-no-bibliography = 文献リストが選択されていません。
writing-choose-bibliography = 文献リストを選択…
writing-remove-bibliography = 文献リストを解除
writing-create = 新規プロジェクト…
writing-confirm-create = プロジェクトを作成
writing-starts-with = 最初の形式は { $format } です。プロジェクトを作成すると、「形式」メニューで変更できます。
writing-name = プロジェクト名
writing-rename = プロジェクト名を変更…
writing-save-name = 名前を保存
writing-remove = プロジェクトを削除…
writing-confirm-remove = プロジェクトを削除
writing-cancel = キャンセル
writing-unsupported = このバージョンのIbisは、プロジェクトの形式に対応していません。
writing-not-read = プロジェクトを読み込めませんでした。このシートを閉じて、もう一度お試しください。
writing-not-saved = プロジェクトを保存できませんでした。以前の選択は有効です。もう一度お試しください。
writing-bibliography-not-saved = 文献リストの選択を保存できませんでした。もう一度お試しください。
writing-pick = 選択すると、このプロジェクトの形式が変わります。
project-check-retry = 再試行
project-check-locate = 文献リストを探す…
picker-choose-project = .bibファイルと照合…
picker-choose-other-project = 別の文献リストと照合…
picker-open-zotero = Zoteroを開く
picker-show-in-zotero = Zoteroで表示
picker-source-changed = ライブラリが変更されました。参考文献を選び直してください。
picker-search-label = 参考文献を検索
picker-search-placeholder = 参考文献を検索…
picker-drag-search-bar = 検索バーの端をドラッグしてピッカーを移動
picker-search-error = ライブラリを検索できませんでした。「再読み込み」を選んでから、もう一度お試しください。
picker-copy-error = コピーできませんでした。もう一度試すか、「再読み込み」を選んでください。
picker-snapshot-changed = ライブラリが変更されました。検索し直し、参考文献を選び直してからコピーしてください。
picker-shared-key = 同じ引用キー { $key } を持つ参考文献が複数あるため、キーで引用できません。Zoteroまたは .bibファイルで別のキーを設定してください。
picker-using-shorthand = { $value } を使用
picker-apply = 適用
# $word: a word that finds the person’s own cited reference, never a sample one.
picker-shorthand-hint = ページを指定するには「{ $word } 417」、引用の前に「参照」を付けるには「see { $word }」と入力します。
picker-tip-page = 次回は { $key } でページを編集できます。
picker-tip-add = 次回は { $key } で参考文献を追加できます。
picker-tip-actions = 次回は { $key } で「{ -commands-name }」を開けます。
picker-tip-commands = 「>」を入力してコマンドを検索できます。
picker-tip-card-title = ヒント
picker-tip-card-commands = 検索フィールドに「>」を入力すると、コマンドを実行できます。
picker-tip-card-peek = プレビューでは、ピッカーの横に参考文献の詳細とPDFが表示されます。
picker-tip-card-details = 引用をクリックすると、ページや前後のテキストを追加できます。
picker-tip-card-lookup = DOIやリンクをペーストして、ライブラリにない文献を追加できます。
picker-tip-card-drag = 引用の横にあるくちばしを、書類にドラッグできます。
picker-tip-card-bibliography = コマンドの「文献リストをコピー」で文献リストをコピーできます。
picker-tip-card-verify = 「引用を確認」で、コピーした引用をライブラリと照合できます。
picker-tip-card-fields = 「a:Vale」や「y:2021」と入力すると、著者名や出版年で結果を絞り込めます。
picker-kept-words = 検索語として扱います。ページを指定するには「room, 22」のようにコンマを追加します。
picker-practice-offer = まずはここでペーストを試しましょう。Enterキーを押してください。
# $citation: exactly what Enter would paste.
picker-practice-pasted = { $citation } をここにペーストしました。次は Enter キーでアプリにペーストできます。
picker-search-as-typed = 入力した内容で検索
picker-apply-locator = { $key } に引用箇所を適用
picker-copied = コピー済み
picker-key-formats = キーで引用する形式
picker-formatted-styles = 引用スタイル
picker-format-active-project = プロジェクト・{ $name }
picker-share-formats = 参考文献を共有
picker-formats-more = その他
picker-filter-formats = 形式を絞り込む
picker-format-for-app = { $format } · { $app }
picker-format-this-paste = { $format } · 今回のペースト
picker-format-remembered = { $app } 用に記憶しました。
picker-format-suggested = { $app }におすすめの形式です。
picker-format-app-default = { $app } 用の形式が保存されていないため、デフォルトを使います。
picker-format-no-app = どのアプリかを確認できないため、デフォルトの形式を使います。
picker-format-held = { $format } は今回のペーストにだけ適用されます。
picker-pick-replaces = 選択した形式に置き換わります。
picker-pick-remembered = 選択した形式をこのアプリ用に記憶します。
picker-pick-default = 選択した形式をデフォルトに設定します。
picker-pick-this-paste = 選択した形式は今回のペーストにのみ適用されます。
picker-pick-to-remember = このアプリ用に記憶する形式を選択してください。
picker-pick-to-set-default = デフォルトにする形式を選択してください。
picker-for-app = { $app } 用
picker-pick-heading-default = デフォルトの形式
picker-pick-heading-this-paste = 今回のペーストのみ
picker-paste-from-now-on = 今後は{ $app }にペースト
picker-copy-only = コピーのみ
picker-preview = プレビュー
picker-citation-details = 引用の詳細
picker-details = 詳細
picker-citation-warnings = 引用の警告
picker-window-reset = ウインドウの位置をリセット
picker-undo = 取り消す
picker-notices = お知らせ
picker-undo-failed = 操作を取り消せませんでした。もう一度お試しください。
picker-preview-pending = 引用を整形中…
picker-preview-error = 指定した形式で引用を作成できませんでした。別のスタイルを選択するか、引用キーをコピーしてください。
picker-preview-refused = 引用を準備できませんでした。Ibisを閉じて開き直し、もう一度お試しください。
picker-preview-style-error = { $style }で引用を作成できませんでした。別のスタイルを選択するか、キーをコピーしてください。
picker-entry-only = { $style }の引用番号は書類全体で決まるため、Ibisは代わりに文献リストの項目をコピーします。
picker-entry-only-short = 文献リストの項目
picker-first-note = 同じ文献を再び引用する注は短くなります。どの注が最初かは書類全体で決まるため、Ibisは最初の注の完全な形式をコピーします。
picker-first-note-short = 最初の注の完全な形式
picker-shelf-stale = ライブラリが変更されました。再読み込みしています…
picker-dismiss = 閉じる
picker-dismiss-warnings = コピー時の警告を閉じる
picker-copy-warnings = コピー時の警告
picker-citation-selection = 引用する参考文献の選択
picker-selected-references = 選択した参考文献
picker-references = 参考文献
# In citation details: back to the search to add another reference to this citation.
picker-details-add = 参考文献を追加
picker-search-results = 検索結果
picker-results = 結果
picker-no-date = 日付なし
picker-native-read-date = 読み込み日時：{ $date }
picker-added-to-citation = 引用に追加されました
picker-add-named = { $name }を引用に追加
picker-remove-named = { $name }を引用から削除
picker-best-matches = 関連度の高い結果
picker-pasted-list = ペーストしたリスト
picker-paste-into = { $app }にペースト · { $output }
# The delivery bar's one action: what Enter does, naming where the citation goes and never its format.
picker-bar-paste = { $app }にペースト
picker-bar-paste-entries =
    { $count ->
       *[other] { $app } に { $count } 件の項目をペースト
    }
picker-bar-copy =
    { $count ->
       *[other] 引用 { $count } 件をコピー
    }
picker-bar-copy-entries =
    { $count ->
       *[other] { $count } 件の項目をコピー
    }
picker-bar-send = エディタに送信
picker-bar-change = 引用を変更
# The first screen's practice: Enter pastes into Ibis itself, to try it.
picker-bar-practice = ここにペーストして試す
# Said to a screen reader when Enter is pressed on a refused citation. $reason: why, in the engine's words.
picker-bar-refused = ペーストもコピーもできませんでした。{ $reason }
picker-last-outcome = 前回の結果：{ $outcome }
picker-closest-matches = 検索語に近い結果
picker-closest-match = 検索語に近い結果
picker-spelling-match = つづりの近い結果
picker-closest-match-warning = 「{ $title }」は検索語に最も近い結果です。一部の検索語だけが一致しました。
picker-no-matches = 一致する参考文献はありません
picker-no-matches-for = 「{ $query }」に一致する結果はありません。
picker-no-matches-in-library = 「{ $name }」に一致する結果がありません。検索範囲を広げるか、検索語を減らしてください。
picker-filter-obstacle = フィルタに一致する結果がありません
picker-filter-obstacle-hint = 指定したタグ、年、またはフィールドの条件に一致する結果がありません。
picker-scope-obstacle-hint = この検索の対象外になっているZoteroライブラリがあります。
picker-not-in-libraries = どのライブラリにもありません
picker-not-in-libraries-hint = ライブラリに追加してから、もう一度検索してください。
picker-clear-search = 検索内容を消去
picker-search-all-libraries = すべてのZoteroライブラリを検索
picker-more = その他
picker-keep-my-order = 指定した順序を保持
picker-change-last-citation = 最後の引用を変更
picker-paste-reference-list = 文献リストをペースト
picker-copy-reference-list = 文献リストをコピー
picker-reference-list-title = 文献リスト
# $app: the app's own name. The list holds this app's citations from this run of Ibis.
picker-reference-list-help =
    { $count ->
       *[other] Ibis を開いてから { $app } で引用した参考文献 { $count } 件
    }
picker-forget-recent = 最近の引用を消去
picker-change-citation = 引用を変更 · { $format }
picker-keep-open = ウインドウを開いたままにする
picker-keep-open-menu = ウインドウを開いたままにする
picker-change-format = 形式を変更…
picker-drag-citation = 引用を別のアプリにドラッグ
picker-more-title = その他のアクション（{ $keys }）
picker-use-zotero = Zoteroを使用
picker-library-region = ライブラリ
picker-picker-actions = ピッカーのアクション
picker-library-status = ライブラリの状態
picker-reload-library = ライブラリを再読み込み
picker-try-again = 再試行
picker-choose-zotero-profile = Zoteroプロファイルを選択…
picker-zotero-profile = Zoteroプロファイル
picker-choose-library-menu = ライブラリを選択…
picker-format-label = 引用形式
picker-quit-label = Ibisを終了
picker-settings = 設定…
picker-zotero-libraries = Zoteroライブラリ
picker-search-in = 検索対象
picker-all-libraries = すべてのライブラリ
picker-my-library = マイライブラリ
picker-group-library = グループ{ $id }
picker-keep-one-library = 少なくとも1つのZoteroライブラリをオンにしてください。
key-title = キーボードショートカット
key-close = 閉じる
key-footer = キー
key-copy = コピー
key-copy-as = { $format } でコピー
key-copy-several-as = { $count }件を{ $format }でコピー
key-add-to-citation = 引用に追加
key-remove-from-citation = 引用から削除
key-close-menu = メニューを閉じる
key-clear-search = 検索内容を消去
key-hide = Ibisを隠す
library-live-updates-off = ライブラリの変更は自動で反映されません。編集したあとで、ライブラリを再読み込みしてください。
row-et-al = ほか
copied-notice-title = コピー済み
copied-notice-plugin-note = この書類でZotero、Mendeley、EndNote、Citavi、Paperpileなどの文献管理プラグインを使用している場合は、そのプラグインで引用を挿入してください。
copied-notice-source = Ibis
copied-notice-notice-failed = コピーの確認を表示できませんでした。
# Names inside these sentences arrive isolated (⁨…⁩), so a right-to-left name keeps its place.
reader-indicator = p. { $printed } · PDF { $index }／{ $count }ページ
reader-pdf-page = PDF { $index }
setup-found-on =
    { $platform ->
        [macos] このMacで検出
        [windows] このPCで検出
       *[other] このコンピュータで検出
    }
setup-zotero-access-off = 参考文献を読み込むには、Zoteroの「設定」＞「詳細」で「このコンピュータ上の他のアプリケーションがZoteroと通信することを許可」をオンにしてください。
setup-zotero-open = Zoteroは開いています。
setup-zotero-installed = Zoteroはこのコンピュータにインストールされています。
setup-bib-found =
    { $count ->
       *[other] .bib ファイルが { $count } 件見つかりました。
    }
session-remove-named = { $name }を削除
session-undo-remove = 削除を取り消す
session-undo-remove-named = { $name }の削除を取り消す
session-absent =
    { $count ->
       *[other] 開いているライブラリにない参考文献 { $count } 件を除外しました。
    }
session-left-out = このスタイルで出力できないため、次の参考文献を省略しました。{ $names }
session-bibliography-in = { $style }の文献リスト
session-saved = { $name }を保存しました。
writing-remove-question = Ibisから「{ $name }」を削除しますか？ 文献リストのファイルは元の場所に残ります。
writing-remembered = 「{ $name }」に記憶しました。
picker-project-state =
    { $state ->
        [in] { $name }に登録済み
        [missing] { $name }に未登録
        [could-not-check] { $name }を確認できませんでした
        [repeated] 同じキーが複数あります
       *[may-name-another] キーが別の参考文献を指している可能性があります
    }
picker-project-lines =
    { $count ->
       *[other] { $lines } 行目
    }
picker-project-reading = { $name }を読み込み中
picker-project-undo = 「{ $project }」の文献リストへの追加を取り消す
picker-project-undone = 「{ $project }」の文献リストを復元しました。
picker-project-damaged = 「{ $name }」の一部を読み込めなかったため、参考文献の不足は判定しませんでした。
picker-project-failed = { $name }を読み込めませんでした。
# Why a project bibliography could not be read, after picker-project-failed.
picker-project-problem-unavailable = 指定された場所にファイルがないか、まだこのコンピュータにダウンロードされていません。
picker-project-problem-not-a-file = 指定された項目はファイルではありません。
picker-project-problem-too-large = ファイルが64 MiBを超えています。
picker-project-problem-not-utf8 = ファイルがUTF-8でエンコードされていません。
picker-project-problem-changing = ファイルの変更がまだ終わっていません。
picker-project-problem-not-bibtex = BibTeXまたはBibLaTeXのファイルが必要です。
picker-project-checking = { $name }と照合中
picker-project-check-lines =
    { $count ->
       *[other] { $lines } 行目を確認してください。
    }
picker-stop-project = { $name }との照合を停止
picker-copy-project-entry = { $name }の項目をコピー
picker-project-entry =
    { $outcome ->
        [copied] { $key }の項目をファイルからそのままコピーしました。fileやnoteフィールドも含まれます。内容を確認してから、{ $name }に追加してください。
        [no-original] この参考文献の元のBibTeX項目はありません。文献管理ツールでキーを保持したまま、プロジェクト用に書き出してください。
        [changed] ライブラリまたは参考文献が変更されました。もう一度検索してから、もう一度お試しください。
        [repeated] ライブラリファイルに同じキーの項目が複数あるため、コピーする項目を特定できません。
       *[dependency] この項目に必要な相互参照、xdata、@stringのいずれかを含められません。文献管理ツールでキーを保持したまま書き出してください。
    }
picker-editor-waiting = エディタ用の引用を{ $format }で作成します。Escキーでキャンセルできます。
# The header names the format an editor asked for; this line says only who asked.
picker-editor-asking = エディタ用の引用を作成します。Escキーでキャンセルできます。
picker-send = 送信・{ $format }
picker-delivery-editor = エディタ
picker-delivery-clipboard = クリップボード
picker-delivery-paste = 自動ペースト
picker-find-source = { $name } を探す…
picker-find-source-unnamed = 場所を探す…
picker-show-source-folder =
    { $platform ->
        [macos] Finder に表示
       *[other] フォルダに表示
    }
picker-open-source = { $name }を開く
picker-open-library = ライブラリを開く
picker-source-open-failed =
    { $source ->
        [zotero] Zoteroを開けませんでした。もう一度お試しください。
       *[file] ソースファイルを開くことができませんでした。もう一度お試しください。
    }
picker-warning-count =
    { $count ->
       *[other] 警告 { $count } 件
    }
picker-copy-citations =
    { $count ->
       *[other] 引用 { $count } 件をコピー
    }
picker-entry-output =
    { $count ->
       *[other] { $style } 形式の項目 { $count } 件
    }
picker-missing-citations = ライブラリにありません：{ $keys }
picker-matched-in =
    { $field ->
        [doi] DOIで一致
        [keyword] キーワードで一致
        [container] 掲載誌または書籍で一致
        [abstract] 要旨で一致
        [identifier] 識別子またはURLで一致
        [publisher] 出版社で一致
        [collection] コレクションで一致
        [type] 参考文献の種類で一致
        [note] メモで一致
        [attachment] 添付ファイルで一致
        [citekey] 引用キーで一致
        [year] 年で一致
       *[other] { $field }で一致
    }
# The list's heading when it shows recent references; $state is cited or added.
picker-recent-heading =
    { $state ->
        [cited] 最近引用した参考文献
       *[added] 最近追加した参考文献
    }
# After a copied citation's excerpt: how many more references it holds.
picker-more-references = ほか{ $count }件
picker-result-count =
    { $count ->
       *[other] { $count } 件
    }
picker-selection-count =
    { $count ->
       *[other] 引用する参考文献 { $count } 件を選択中
    }
picker-shortcut-not-used = ショートカットの設定は適用されませんでした。{ $reason }
picker-shortcut-unavailable = ショートカット「{ $shortcut }」を利用できません。{ $reason }
key-copy-entries =
    { $count ->
       *[other] { $style } 形式の項目 { $count } 件をコピー
    }
library-opening = { $name }を開いています…
library-opening-unnamed = ライブラリを開いています…
library-reloading = { $name }を再読み込み中…
library-reloading-unnamed = ライブラリを再読み込み中…
library-reloaded = { $name }を再読み込みしました
library-zotero-not-read = { $name }は読み取れませんでした。{ $reason }
library-open-zotero-then-reload = Zoteroを開いて、再読み込みしてください。
library-file-not-opened = ライブラリ「{ $name }」を開けませんでした。{ $reason } ファイルを選び直すか、ドライブを接続し直してください。
library-the-chosen-file = 選択したファイル
library-empty-title = { $name }に参考文献はありません
library-empty-title-unnamed = このライブラリには参考文献はありません。
library-checking = ライブラリを確認中…
library-details-unavailable = ライブラリの詳細が利用できません
library-none-chosen = ライブラリ未選択
library-not-opened = 未読み込み
library-moved = 移動済み
library-not-updated = 更新されていません
library-no-references = 参考文献なし
library-references =
    { $count ->
       *[other] 参考文献 { $count } 件
    }
library-skipped =
    { $count ->
       *[other] { $count } 件をスキップ
    }
library-to-check = 要確認{ $count }件
library-age-opening = 開いています…
library-age-reloading = 再読み込み中…
library-updated = 更新：{ $ago }
library-checked-at = 確認：{ $ago }（{ $time }）
library-last-read-at = 前回の読み込み：{ $ago }（{ $time }）
library-zotero-unreachable = Zoteroに接続できませんでした
library-file-unreadable = ファイルが読み取れませんでした。
library-where = ({ $lines })
library-key-users = キー「{ $key }」を使用している参考文献：{ $count }件
library-others-share =
    { $count ->
       *[other] ほかに { $count } 件が同じキーを使用
    }
library-could-not-read =
    { $skipped ->
       *[other] { $count } 件を読み込めませんでした
    }
library-skipped-because =
    { $skipped ->
       *[other] { $skipped } 件をスキップしました。{ $reasons }。
    }
library-check = { $lines }を確認してください。
library-check-library = ライブラリを確認してください。
library-line = { $line }行目
library-line-why = { $line }行目：{ $why }
library-and-more = ほか{ $count }件
library-lines = { $lines }、{ $last }行目
library-lines-and-others = { $lines }、{ $last }行目、ほか
library-work-limit = ライブラリが大きすぎて、すべての項目を読み込めませんでした。
library-cloud-synced = クラウドと同期するフォルダにあるため、変更の反映に時間がかかることがあります。
library-zotero-newer = このバージョンのIbisで動作を確認したものより新しいZoteroです。読み込み結果に問題は見つかっていませんが、可能になり次第Ibisをアップデートしてください。
library-keys-unavailable = Better BibTeXのキーを読み取れなかったため、Zoteroの引用キーフィールドが空の項目には引用キーがありません。
time-just-now = たった今
time-on = { $date }に
time-short =
    { $unit ->
        [now] 今
        [minute] { $n } 分
        [hour] { $n } 時間
       *[day] { $n } 日
    }
# Short word for a CSL item type, read by screen readers; other types say none.
row-item-type =
    { $type ->
        [article] 記事
        [article-journal] 学術雑誌論文
        [article-magazine] 雑誌記事
        [article-newspaper] 新聞記事
        [book] 書籍
        [chapter] 章
        [dataset] データセット
        [entry-dictionary] 辞書項目
        [entry-encyclopedia] 百科事典項目
        [manuscript] 原稿
        [paper-conference] 会議論文
        [patent] 特許
        [post] 投稿
        [post-weblog] ブログ記事
        [report] 報告書
        [review] レビュー
        [review-book] 書評
        [software] ソフトウェア
        [speech] 講演
        [standard] 規格
        [thesis] 学位論文
        [webpage] Web ページ
       *[other] {""}
    }
picker-paste-refusal =
    { $reason ->
        [paste-off] 設定でペーストがオフになっています。
        [unsupported-system] ここでは自動ペーストは利用できません。
        [no-target] ペーストするアプリはありません。
        [copy-only] このアプリでは「コピーのみ」が設定されています。
        [nonstandard-shortcut] このアプリでは独自のペーストコマンドを使用してください。
        [target-changed] ペースト先のアプリまたはウインドウが変わりました。
        [clipboard-changed] { picker-delivery-clipboard-changed }
        [paste-expired] ペーストできる時間を過ぎました。
        [no-permission] Ibisにペーストを許可する必要があります。
        [accessibility-required] 安全にペーストするには、Ibis にアクセシビリティへのアクセスを許可してください。
        [terminal] ターミナルには手動でペーストしてください。
        [remote-desktop] リモートデスクトップには手動でペーストしてください。
        [virtual-machine] 仮想マシンには手動でペーストしてください。
        [secure-field] Ibisはパスワード欄にペーストしません。
        [secure-input] 「セキュアキーボード入力」が有効になっています。
        [elevated-app] { $named ->
            [yes] { $app } は管理者として実行されています。
           *[no] アプリは管理者として実行されています。
        }
        [selection-not-shown] Ibisは表示したテキストだけを置き換えます。
        [citation-not-selected] 引用を置き換えるには、その引用を選択してください。
        [prior-paste] { picker-delivery-prior-paste }
       *[paste-unavailable] ペースト先を確認できませんでした。
    }
picker-delivery-copied =
    { $reason ->
        [explicit-copy] コピーしました。ペーストするには{ $key }を押してください。
        [clipboard-changed] { picker-paste-refusal }
        [nonstandard-shortcut] コピーしました。{ picker-paste-refusal }
        [terminal] コピーしました。ターミナルのペーストコマンドを使用してください。
        [citation-not-selected] コピーしました。置き換える引用を選択し、{ $key }を押してください。
        [elevated-app] { $named ->
            [yes] コピーしました。{ $app } は管理者として実行されています。そのアプリで { $key } を押してください。
           *[no] コピーしました。アプリは管理者として実行されています。{ $key } を押してペーストしてください。
        }
        [prior-paste] コピーしました。{ picker-paste-refusal } { picker-delivery-check }
       *[refused] コピーしました。{ picker-paste-refusal } { $key }を押してペーストしてください。
    }
picker-delivery-paste-sent =
    { $named ->
        [yes] { $app }にペーストの操作を送信しました。
       *[no] { picker-delivery-paste-sent-generic }
    }
picker-delivery-paste-sent-generic = ペーストの操作を送信しました。
picker-delivery-clipboard-changed = クリップボードが変更されました。引用をもう一度コピーしてください。
picker-delivery-prior-paste = ペーストの操作はすでに送信されている可能性があります。
picker-delivery-check =
    { $named ->
        [yes] { $app }を確認し、引用が挿入されていない場合にだけ{ $key }を押してください。
       *[no] 書類を確認し、引用が挿入されていない場合にだけ{ $key }を押してください。
    }
picker-delivery-uncertain =
    { $reason ->
        [ctrl-held] ペーストの操作を送信しました。入力を続ける前に、Ctrlキーを押して放してください。
        [v-held] ペーストの操作を送信しました。Vキーを押して放し、「v」が入力された場合は削除してください。
        [ctrl-and-v-held] ペーストの操作を送信しました。Ctrlキーを押して放し、次にVキーを押して放してください。「v」が入力された場合は削除してください。
        [word-field] { picker-word-field-unconfirmed }
       *[partial-input] ペーストの操作を最後まで送信できませんでした。{ picker-delivery-check }
    }
picker-delivery-write-failed = 引用をクリップボードに書き込めませんでした。もう一度お試しください。
picker-word-insert-editable = 編集可能な引用を挿入
picker-word-pasted-text = Wordで編集可能な引用を挿入できなかったため、プレーンテキストをペーストしました。再試行する前に、Wordでペーストを取り消してください。
picker-word-copied-text = Wordで編集可能な引用を挿入できなかったため、プレーンテキストをコピーしました。そのままペーストするか、ピッカーを開き直してもう一度お試しください。
picker-word-paste-uncertain = Wordで編集可能な引用を挿入できませんでした。再試行する前に、書類にプレーンテキストがペーストされていないか確認してください。
picker-word-insert-failed = Wordで編集可能な引用の挿入もテキストのコピーもできませんでした。ピッカーを開き直して、もう一度お試しください。
picker-word-field-unconfirmed = Wordで引用の挿入を確認できませんでした。再試行する前に、書類に引用が入っているか確認してください。
update-title = Ibisをアップデート中
app-newer-installed = 新しいバージョンのIbisがインストールされています。Ibisを終了して開き直してください。
update-downloading = ダウンロード中
update-installing = 確認とインストール
update-failed = アップデートをインストールできませんでした。「設定」＞「Ibisについて」で「アップデートを確認」を選択してください。
library-entries-to-check =
    { $count ->
       *[other] 要確認 { $count } 件
    }
library-more-not-listed =
    { $count ->
       *[other] ほか { $count } 件は表示されていません。
    }

citations-documents = Word、LibreOffice、その他の書類
citations-keys = LaTeX、Markdown、Obsidian
citations-keys-description = 引用キーを直接書くアプリや、Ibisが識別できないアプリで使います。
citations-apps = アプリごとに記憶した形式
citations-forget = 記憶した形式を解除
citations-writings = プロジェクト
settings-open-file = 設定ファイルを開く
settings-open = 開く
settings-file-description = Ibisの実行中に settings.json を編集できます。
picker-use-usual = { $app }で{ $format }を再び使用
picker-stop-writing = { $app }で「{ $name }」の使用を停止

copied-notice-suggested = { $format }でペーストしました
copied-notice-suggestion = 候補：{ $format }
copied-notice-change = 変更

picker-find-open = PDFを開くか、Zoteroで項目を表示
shortcuts-action-find-open = PDFを開くか、項目を表示

citations-unlisted = カスタム形式

picker-format-suggestion = 形式を選択するまで、この候補を表示します。
## The Ibis window

home-open = Ibisのウインドウを開く
verify-command = 引用を確認
verify-unsupported-file = 対応する形式の原稿ファイルを選択してください。
verify-in-library = ライブラリにあり
verify-online = ライブラリ外でオンライン検索に一致
verify-not-found = 見つかりませんでした
verify-mismatch = 不一致
verify-fix = 修正
verify-fixed = 修正済み
verify-add = 追加
verify-added = 追加済み
verify-copy-corrected = 修正したテキストをコピー
verify-copied = コピー済み
verify-ambiguous = 一致する参考文献が複数あります
verify-year = 年が異なります
verify-doi = DOIが異なります
verify-title = タイトルが異なります
verify-page = 参考文献にないページです
verify-number = この番号に一致する参考文献を特定できません
verify-online-unavailable = オンラインでDOIを確認できませんでした。
verify-empty = 引用が見つかりませんでした
verify-empty-clipboard = クリップボードに照合するテキストがありません
verify-incomplete = 一部の引用を読み取れなかったか、照合できませんでした。
pdf-index-queued = PDF · 新たに待機中{ $queued }件、すでに待機中または索引作成済み{ $known }件、利用不可{ $unavailable }件
pdf-index-status = PDFの索引作成 · 待機中 { $waiting } 件、準備完了 { $ready } 件、失敗 { $failed } 件。
pdf-index-ocr = このPDFの全{ $total }ページのうち、{ $page }ページの文字認識が完了しました。
import-preflight-title = 読み込みファイルを確認
import-preflight-help = BibTeX、RIS、EndNote XMLのファイルから読み込める項目を確認します。
import-preflight-choose = 読み込むファイルを選択
import-preflight-count = 読み込み可能 { $accepted } 件 · 読み込み不可 { $rejected } 件
import-preflight-more = ほかに読み込み不可 { $count } 件
import-preflight-incomplete = 読み込みが上限に達しました。確認が必要な項目が残っています。
import-preflight-line = { $line } 行目
import-preflight-entry = 名前のない項目
import-preflight-duplicate = この引用キーまたはレコード IDが重複しています
import-preflight-placeholder = この引用キーは仮のものです
import-preflight-too-large = この項目が大きすぎるため、読み込めません。
home-share-references = これらの参考文献を共有
home-document = この書類
home-cited = 引用済み
home-share = 共有
home-choose-document = 書類を選択…
home-drop-document = Word、OpenDocument、Markdown、LaTeX、Quartoのファイルをここにドロップしてください。
home-check-document = 書類を確認
home-finish-document = 書類を仕上げる…
home-export-references = 参考文献を書き出す
home-export-bibtex = BibTeXに書き出す…
home-export-ris = RISに書き出す…
home-export-csl-json = CSL-JSONに書き出す…
home-export-csv = CSVに書き出す…
home-export-cff = CITATION.cffに書き出す…
home-export-html = HTML…
home-export-markdown = Markdown…
home-export-text = プレーンテキスト…
home-export-rich-text = リッチテキスト…
home-save-bibliography = 文献リストを保存
home-history = 履歴
home-history-all = すべての履歴
home-history-since-opening = 起動後
home-citation-style = 引用スタイル
home-pack-format = パック形式
home-pack-folder = フォルダ
home-pack-zip = ZIP
home-pack-references = 参考文献
home-share-pack = パックを共有
home-archive-snapshot = アーカイブのスナップショットを探す
home-finding-snapshot = アーカイブのスナップショットを検索中…
home-no-snapshot = Waybackにはこのリンクのスナップショットはありません。
home-open-document = 書類を開く
home-reveal-file = ファイルの場所を表示
home-copy-file = ファイルをコピー
home-file-copied = パックをコピーしました。「メール」、「メッセージ」、または Finderのフォルダにペーストできます。
home-copy-pack = コピー
home-list-copied = 文献リストをコピーしました。チャットやメールにペーストできます。
home-include-reference-files = 参考文献ファイル（.bib、RIS、CSV）
home-copy-hint-text = Returnキーで文献リストをテキストとしてコピーし、チャットやメールで使えます。
home-copy-hint-files = Returnキーでパックを1つのファイルとしてコピーします。「メール」、「メッセージ」、または Finderのフォルダにペーストできます。
home-recopy = 引用をコピー
home-open-reference = 参考文献を開く
home-refresh = 更新
home-current-draft = 現在の原稿
home-chosen-references = 選択した参考文献
home-choose-references = ピッカーで選択
home-save-pack = パックを保存…
home-start-references = 参考文献ファイルを作成…
home-paste-to-add = ペーストして追加…
home-reference-input = 識別子、参考文献のデータ、またはタイトルを入力してください。
home-add-reference = 参考文献を追加
home-references-filename = 参考文献
home-finished-suffix = finished
home-cancel = キャンセル
home-opening = 開いています…
home-loading-library = ライブラリを読み込み中…
home-reading-history = 最近の引用を読み込み中…
home-checking = 引用を確認中…
home-checking-online = オンラインでリンクと DOIを確認中…
home-exporting = 参考文献を書き出し中…
home-finishing = 自動更新しないコピーを作成中…
home-copying = 引用を準備中…
home-packing = 共有パックを作成中…
home-saving = 保存中…
home-cancelling = キャンセル中…
home-cancelled = キャンセルしました。
home-done = 完了しました。
home-unsupported-document = Word、OpenDocument、Markdown、Quarto、R Markdown、LaTeX、Typstのいずれかの書類を選んでください。
home-unreadable-document = この書類を読み込めませんでした。
# The Ibis window's subtitle for a checked document.
home-checked =
    { $citations ->
       *[other] 引用 { $citations } 件
    }{ $findings ->
        [0] {""}
       *[other] {" · "}要確認 { $findings } 件
    }
home-local-check = オフラインで確認しました。リンクとDOIも確認するには、オンライン操作をオンにしてください。
home-incomplete-check = 書類の一部を確認できませんでした。
home-check-marker = 読み取れない引用マーカー
home-check-missing = ライブラリに{ $key }がありません。
home-check-ambiguous = { $key }に一致する参考文献が複数あります。
home-check-damaged = { $key }の項目を読み込めません。
home-check-renamed = { $key }は現在{ $current }です
home-check-everything = 文献リスト全体を引用
home-check-quote-page = 引用文にページ番号がありません。
home-check-review = { $key }の引用に対応する参考文献を確認してください。
home-check-doi = { $key }の無効なDOI
home-check-doi-not-found = Crossrefに{ $doi }のレコードがありません
home-check-doi-unavailable = Crossrefで{ $doi }を確認できませんでした。
home-check-doi-update = Crossrefに{ $doi }の更新情報があります（{ $update }）。
home-update-retracted = 撤回
home-update-partial = 部分的な撤回
home-update-withdrawn = 取り下げ
home-update-corrected = 訂正
home-update-concern = 懸念表明
home-update-reinstated = 復活
## The Ibis window as a document inspector, and Review Changes.
home-added-by-ai = AIで追加
home-documents = 書類
home-needs-attention = 注意が必要
home-citations = 引用
home-document-no-citations = この書類にはまだ引用がありません。
home-share-action = 共有…
# Where a citation is. Word and OpenDocument count paragraphs; text files count lines.
home-place-paragraph = 段落{ $line }
home-place-line = { $line }行目
home-review-changes = 変更内容を確認
home-tidy-file = 参考文献ファイルを整理…
home-show-diff = 差分を表示
home-change-added = 追加済み
home-change-removed = 削除済み
home-change-changed = 変更済み
home-change-moved = 移動済み
home-applied = 変更を適用しました。
bib-change-apply = { $count ->
       *[other] 変更 { $count } 件を適用
    }
## The Ibis plugin in each Obsidian vault, in Settings and Welcome.
settings-obsidian = Obsidian
settings-obsidian-footer = オンにした保管庫にIbisプラグインをインストールし、最新の状態に保ちます。
settings-obsidian-vault-off = 未インストール
settings-obsidian-vault-on = インストール済み · オン
settings-obsidian-vault-outdated = インストール済み · アップデート待ち
settings-obsidian-vault-disabled = インストール済み · Obsidianの「コミュニティプラグイン」でオフ
settings-obsidian-reopen = Obsidianで保管庫を開き直してください。確認画面が表示されたら、コミュニティプラグインをオンにしてください。
settings-obsidian-failed = この保管庫のプラグインを変更できませんでした。保管庫のフォルダにファイルを保存できることを確認してから、もう一度お試しください。
settings-obsidian-update = アップデート
settings-welcome-obsidian-more = ほかの保管庫は「設定」＞「引用」にあります。
## Welcome: the menu bar and the Office step.
picker-native-cite = 引用…
picker-native-review-additions = 確認…
settings-welcome-login = ログイン時に開く
settings-welcome-login-line = メニューバーでIbisが待機し、ショートカットですぐに開けます。
settings-welcome-office = Officeアドイン
settings-welcome-office-line = Word、PowerPoint、Excelで引用できます。Ibisを起動しておいてください。
settings-welcome-office-button = Officeに追加
settings-welcome-recommended = 推奨
settings-welcome-get-started = はじめる
settings-welcome-zotero-found = このMacで検出
settings-welcome-file-line = 文献管理ツールの .bib、RIS、EndNoteファイル
settings-welcome-create-line = 空のファイルを作成し、DOIやタイトルから論文を追加
settings-welcome-sample-line = Shannonから Darwinまで、著名な論文を使ってIbisを試す
settings-welcome-shortcut-change = ここで変更するか、あとで「設定」から変更できます。
settings-welcome-library-line = 参考文献の保存場所を選んでください。
settings-welcome-library-footer = あとから「設定」で変更できます。
settings-welcome-office-footer = Macのパスワードを1回入力します。その後、Word、PowerPoint、Excelのいずれかを開き直し、「ホーム」タブのIbisを選びます。
settings-welcome-paste-sentence = 情報理論が示したように
settings-welcome-intro-note = Ibisは、普段お使いの文献管理ツールのライブラリから引用します。
settings-welcome-writing-title = どのアプリで書きますか？
settings-welcome-writing-line = 該当するものをすべて選んでください。最初に選んだものがデフォルトになります。
settings-welcome-writing-footer = ほかの項目は、あとから「設定」でオンにできます。
settings-welcome-writing-latex = LaTeX
settings-welcome-writing-markdown = Markdownまたは Pandoc
settings-welcome-writing-word = Word
settings-welcome-writing-word-line = Ibisアドインを使用
settings-welcome-writing-google-docs = Google Docs
settings-welcome-writing-anywhere = その他のアプリ
settings-welcome-writing-anywhere-line = アプリに合わせてIbisが形式を選びます
settings-privacy = プライバシー
settings-monochrome-menu-bar = モノクロのメニューバーアイコン
settings-monochrome-menu-bar-line = Ibisのアイコンを、システムのアイコンと同じ色で表示します。
settings-monochrome-menu-bar-words = メニューバー トレイ アイコン 色 モノクロ 白黒 テンプレート
# Lines of `ibis retraction-check`, after adding a reference and on flagged search results. $updates lists the updates.
online-doi-no-updates = { $doi } — Crossrefに撤回や訂正の記録はありません。
online-doi-not-found = { $doi } — CrossrefにはこのDOIの記録がありません。
online-doi-unavailable = { $doi } — IbisではDOIをCrossrefで確認できませんでした。
online-doi-invalid = { $doi } — 有効なDOIではありません。
online-doi-updates = { $doi } — Crossrefに次の記録があります：{ $updates }。引用する前に出版社の告知を確認してください。
online-update-notice = { $update }の告知
online-update-related = { $update } ({ $doi })
# Lines of `ibis open-access`. $version is Unpaywall's word for the copy, such as acceptedVersion.
online-oa-free = { $doi } — 無料で読める版（{ $version }）：{ $url }。全文が引用する版と一致するか確認してください。
online-oa-closed = { $doi } — Unpaywallに記録はありますが、無料で読める版は見つかりませんでした。
online-oa-not-found = { $doi } — UnpaywallにはこのDOIの記録がありません。
online-oa-unavailable = { $doi } — IbisではDOIをUnpaywallで確認できませんでした。
# Lines of `ibis check-identifiers` and `ibis suggest-names`. $key is a citation key; $value a DOI, ISBN or names.
review-invalid-doi = { $key } — DOI { $value } は無効です。
review-invalid-isbn = { $key } — ISBN { $value }のチェックディジットが一致しません。
review-doi-not-found = { $key } — doi.orgにDOI { $value }の記録がありません。
review-doi-tidied = { $key } — DOIを{ $value }と記載してください。
review-doi-found = { $key } — Crossrefにタイトルと出版年が完全に一致する文献があります。DOIは{ $value }です。
review-names = { $key } — ORCIDによる、より詳しい著者名の表記：{ $value }。
review-nothing = 変更する項目はありません。
review-offline = このデバイス内でのみ確認しました。doi.orgとCrossrefで確認するには、「オンライン操作」と「Crossref」をオンにしてください。
review-not-checked = { $count ->
   *[other] { $count } 件の文献をオンラインで確認できませんでした。あとで再試行してください。
}
home-check-link-dead = リンク切れ：{ $url }
home-check-link-unavailable = リンクを確認できませんでした：{ $url }
home-check-link-refused = オンラインでのリンク確認のルールにより、このリンクは確認できません。
home-exported = 参考文献を保存しました。
home-export-partial = 書き出せる参考文献を保存しました。確認が必要な引用があります。
home-export-empty = 書き出せる参考文献を特定できませんでした。
home-finished =
    自動更新しないコピーを保存しました（引用 { $citations ->
       *[other] { $citations } 件
    }、参考文献 { $references ->
       *[other] { $references } 件）。
    }
home-finish-left = 書類本文の外に残っているマーカーを確認してください。
home-finish-markers = 自動更新しないコピーを作成する前に、マーカーが付いた引用を確認してください。
home-finish-no-markers = この書類には変換できる引用マーカーがありません。
home-finish-style = このスタイルでは、これらの引用の自動更新しないコピーを作成できませんでした。
home-finish-destination = 元の書類と同じ形式で、新しいファイルを指定してください。
home-no-citations = 参考文献を引用すると、最近の引用がここに表示されます。
home-history-off = 最近の引用の記録はオフになっています。
home-cited-group = { $document } · { $app }
home-no-reference-link = この参考文献に対応する、開けるファイルやリンクが見つかりませんでした。
home-copied = 引用をコピーしました。
home-no-draft = ピッカーで引用の作成を始めてから、「これらの参考文献を共有」を選択してください。
home-pack-preview = このパックにはファイルが{ $files }件含まれます。
home-pack-saved = ファイル{ $files }件を含む共有パックを保存しました。
home-library-created = 参考文献ファイルを作成しました。
home-reference-library = 参考文献を保存する .bib ファイルの名前を指定してください。

## The palette: the format chooser and More (ui/Palette).
palette-back = 戻る
palette-run = 実行
palette-recent = 最近使った項目
palette-citation = この引用
palette-reference = この文献
palette-library = このライブラリ
palette-ibis = Ibis
palette-word = このWord書類
picker-online-lookup = オンラインで照会
picker-online-enable-lookup = オンにして照会
picker-online-lookup-named = 「{ $query }」をオンラインで照会
picker-online-lookup-title = オンラインで照会
picker-online-confirm-lookup = 参考文献を追加するために「オンライン操作」をオンにしますか？ オンライン照会では、入力した識別子、URL、検索語を送信します。ペーストした法律文献の引用は、このデバイス上で読み取ります。
picker-online-confirm-pdf = { $id }をオンラインで照会しますか？ IbisはPDFから読み取った識別子を送信します。
picker-online-save-to-stage = 原稿に追加するには、この参考文献を保存してください。
# A search result's flag from the last online check, shown as a card while the row is selected.
picker-flag-retracted = 撤回
picker-flag-withdrawn = 取り下げ
picker-flag-partial = 部分的な撤回
picker-flag-concern = 懸念表明
picker-flag-corrected = 訂正
picker-flag-update-line = Crossrefにこの文献の告知が掲載されています。引用する前に確認してください。
picker-flag-dead-link = リンク切れ
picker-flag-dead-link-line = 前回の確認時に、このリンクは開けませんでした。
picker-flag-archived-line = 前回の確認時に、このリンクは開けませんでした。アーカイブのコピーを利用できます。
picker-flag-open-notice = 告知を開く
picker-flag-open-doi = DOIを開く
picker-flag-open-archive = アーカイブのコピーを開く
picker-online-retraction = 撤回や訂正を確認
picker-online-dead-link = リンクを確認
picker-online-archive = Wayback Machineのスナップショットを探す
picker-online-save = Wayback Machineに公開スナップショットを作成するよう依頼
picker-online-bibtex = BibTeXに保存
picker-online-zotero = Zoteroに保存
picker-online-undo = 追加を取り消す
picker-online-copy = オンライン照会の結果をコピー
picker-online-open-pdf = 無料のPDFを開く
picker-online-choose-bibtex = .bib ファイルを選択…
picker-online-attachment = PDF
picker-online-confirm-save = 参考文献を保存
picker-online-cancel-save = キャンセル
picker-online-cite-existing = 登録済みの参考文献を引用
picker-online-saved-bibtex = 参考文献をBibTeXに保存しました。
picker-online-saved-zotero = 参考文献をZoteroに保存しました。
picker-online-saved-pdf = 参考文献とPDFをZoteroに保存しました。
picker-online-pdf-failed = 参考文献をZoteroに保存しました。ZoteroではPDFを添付できませんでした。
picker-online-undone = 追加を取り消しました。
palette-peek = 参考文献をプレビュー
picker-word-bibliography = 文献リストを挿入
picker-word-refresh = 引用を更新
picker-word-restyle = 書類の引用スタイルを変更
picker-word-restyle-named = 書類の引用スタイルを{ $format }に変更
palette-actions-title = { -commands-name }
palette-search-actions = コマンドを検索
picker-add-reference = 参考文献を追加…
picker-cited-since-opening = 起動後の引用
picker-switch-library = ライブラリを切り替え…
picker-open-named-source = { $name }を開く
picker-commands = コマンド
picker-keys-navigation = ナビゲーション
picker-keys-search = 検索
picker-keys-deliver = 引用の挿入
palette-no-actions = 一致するアクションはありません
palette-running = { $action }…
palette-added = 参考文献を追加しました。
palette-removed = 参考文献を削除しました。
palette-style-order = この形式で定められた参考文献の順序にしました。
palette-your-order = 指定した参考文献の順序を保持します。
palette-undone = 引用の編集を取り消しました。
palette-redone = 引用の編集をやり直しました。
palette-started-over = 引用を最初から作り直します。
palette-cleared = 検索内容を消去しました。
palette-dismissed = 閉じました。
palette-open-reference = 参考文献を開く
palette-open-at-page = ページを指定して開く
palette-reveal-in-zotero = Zoteroで表示
palette-page-example = PDFのある参考文献を選び、「>open」と入力して「42ページを開く」を選択してください。
picker-format-title = 形式
palette-search-formats = 形式を検索
palette-no-formats = 該当する形式はありません。
picker-format-pin = 形式をピンで固定
picker-format-unpin = 形式の固定を解除
picker-format-remember-app = このアプリ用に記憶
picker-format-menu-remembered = このアプリ用に記憶した形式：{ $format }
picker-format-options = 形式のオプション
palette-choose = 選択
palette-no-matches = 一致はありません
palette-use-again = { $app }で{ $format }を再び使用
palette-use-for-app = { $app } に使用
palette-use-default = すべてのアプリで使用
palette-use-this-paste = 今回のペーストで使用
palette-style-unavailable = 現在は利用できません。
palette-preview-example = 例
palette-preview-key = ペーストする内容
palette-preview-more = ほか{ $count }件
palette-preview-unavailable = この形式にはプレビューがありません。
palette-words-source = 開く ファイル フォルダ Zotero 表示 ライブラリ
palette-words-reveal-source = Finder エクスプローラー フォルダ ファイル 場所
palette-words-choose-source = ライブラリ ファイル bib Zotero 開く 切り替え 変更
palette-words-project-entry = 文献リスト bib 項目 不足 コピー
palette-words-project-choose = 文献リスト bib 照合 プロジェクト
palette-words-project-stop = 文献リスト bib 照合 停止
palette-words-format = 形式 スタイル 出力 APA Pandoc LaTeX 構文 共有 書き出し BibTeX DOI JSON
palette-words-share = 共有 書き出し 送信 コピー 参考文献
palette-words-peek = 詳細 プレビュー クイックルック 情報
palette-words-change-last = 編集 置き換え 直前 引用 やり直し
palette-words-reference-list = 文献リスト 参考文献 引用文献 リスト 項目 ペースト コピー
palette-words-citation-focus = フォーカス トークン 参考文献 引用
palette-words-citation-edit = 編集 ページ 引用箇所 詳細 引用
palette-words-citation-move-left = 移動 並べ替え 前 トークン 参考文献 引用
palette-words-citation-move-right = 移動 並べ替え 次 トークン 参考文献 引用
palette-words-citation-remove = 削除 取り除く トークン 参考文献 引用
palette-words-keep-order = 順序 並べ替え 順番
palette-words-session-references = 文献リスト 履歴 引用済み リスト 参考文献
palette-words-forget-recent = 消去 履歴 プライバシー 最近
palette-words-pin = 固定 フローティング ウインドウ 開いたまま
palette-words-keys = キーボード ショートカット キー ヘルプ ホットキー
palette-words-settings = 設定 オプション 構成
palette-words-quit = 終了 閉じる 停止
reason-strict-citation = 厳密モードでは、情報の欠落や出典の問題がない、完全な引用が必要です。
    .app = 出典と引用のオプションを確認してから、もう一度お試しください。

# The desktop's bundled command. Never execute another program to check its version.
command-install = ibis コマンドをインストール
command-install-button = インストール
command-install-description = 同じライブラリと設定を使って、ターミナルから参考文献の検索と引用ができます。
command-remove = コマンドを削除
command-checking = ibis コマンドを確認中…
command-missing = 未インストール
command-matching = ibis { $version } — このアプリと同じバージョン
command-different = ibis { $version } - このアプリとは別のバージョン
command-foreign = 別の ibis コマンドが使われています：{ $path }。バージョンは確認できません。
command-profile = この行をシェルのプロファイルに追加し、ターミナルを開き直してください。Ibisはアプリから利用できるPATHを確認します。
command-copy = コピー
command-copied = コピー済み
command-failed = ibis コマンドの設定を変更できませんでした。フォルダの権限を確認してから、もう一度お試しください。

# Source status and reading warnings; separate from citation warnings.
source-warning-zotero-newer-than-tested = このバージョンのIbisで動作を確認したものより新しいZoteroです。読み込み結果に問題は見つかっていませんが、可能になり次第Ibisをアップデートしてください。
source-warning-cloud-synced-directory = ライブラリはクラウドと同期しているフォルダにあるため、変更が遅れる可能性があります。
source-warning-citation-keys-unavailable = Better BibTeXのキーが読み取れなかったため、Zoteroの引用キーフィールドがないアイテムにはキーがありません。
source-warning-syntax = 読み込めない項目はIbisでスキップされます。
source-warning-duplicate-key = 同じキーまたはキーIDを持つ項目が複数あるため、該当する項目はすべてスキップされます。
source-warning-field = フィールドを完全に変換できませんでした。この項目を確認してください。
source-warning-work-limit = ライブラリが大きすぎて、すべての項目を読み込めませんでした。
source-warning-invalid-attachment = 添付リンクは有効ではありません。
source-warning-pdfs-not-kept = このフォルダのPDFは、まだIbisに登録されていません。

# Per-setting reset actions name their setting for assistive technology.
settings-use-default = { $setting }をデフォルトに戻す
settings-default-restored = { $setting }をデフォルトに戻しました。
settings-undo-default = { $setting }をデフォルトに戻した操作を取り消す
settings-details = 詳細…
settings-shortcut-words = キーボード ホットキー キー割り当て

## Citation diagnostics carried to clients before rendering.
problem-empty-selection = 引用するものは何もありません。
problem-too-many-items = 1つの引用に含められる参考文献は{ $count }件までです。
problem-invalid-locator = この参考文献のページ番号または引用箇所を修正してください。
    .named = { $reference }のページ番号または引用箇所が空か、制御文字が含まれています。
problem-invalid-rich-text = この参考文献の前または後に付けるテキストを修正してください。
    .named = { $reference }の前または後のテキストには、Ibisが書けない文字が含まれています。
problem-output-too-large = 引用が大きすぎるため、作成できません。
problem-unsupported-form = この出力形式では、選択した引用の表示方法を使用できません。
    .app-named = { $reference }：「{ $form }」は、この出力形式や参考文献の組み合わせでは使用できません。
    .named = { $output }では、この表示方法やオプションで{ $reference }を引用できません。
    .app = 著者名を括弧内に表示して単独で引用するか、別の出力形式を選択して引用してください。
    .bibliography = このスタイルで出力できない参考文献をリストから削除してください。
problem-missing-item = この参考文献は、引用中に削除されました。
    .named = { $reference }は引用中に変更または削除されました。
    .app = もう一度検索してください。
problem-changed-item = 引用の作成中に、この参考文献が変更されました。
    .named = 引用の作成中に、{ $reference }が変更されました。
    .app = もう一度検索してください。
problem-missing-key = この参考文献には引用キーがありません。
    .named = { $reference }には引用キーがありません。
    .app = ライブラリで引用キーを追加するか、引用スタイルを選択してください。Zoteroでは引用キーフィールドまたはBetter BibTeXを使用できます。
problem-missing-details = この参考文献には引用に必要な情報がありません。ライブラリで情報を追加してください。
    .named = { $reference }には引用に必要な情報がありません。
    .app = ライブラリでタイトルまたは著者名を追加してください。

problem-ambiguous-key = この引用キーを使用している参考文献が複数あります。
    .named = { $reference }の引用キーを使用している参考文献がほかにもあります。
    .app = ライブラリ内の各参考文献に異なる引用キーを付けてください。
problem-conflicting-key = この参考文献には矛盾する引用キーがあります。
    .named = ライブラリで{ $reference }に異なる引用キーが複数付いています。
    .app = ライブラリで引用キーを1つに絞るか、引用スタイルを選択してください。
problem-invalid-key = この出力形式では参考文献の引用キーを出力できません。
    .named = { $reference }の引用キーには、{ $output }で出力できない文字があります。
problem-unsupported-output = この引用の出力形式は利用できません。
    .named = { $output }は出力形式として利用できません。
problem-unsupported-timestamp = この引用形式ではタイムスタンプを指定できません。別の形式を選択してください。
problem-invalid-locale = この引用言語は利用できません。
    .named = その引用言語は利用できません。
problem-cancelled = 引用の作成をキャンセルしました。
problem-formatter-unavailable = 引用を作成できませんでした。
    .named = 引用を作成できませんでした。もう一度お試しください。
problem-annotation-mismatch = この注釈は別の参考文献に付いています。
    .named = { $reference }に指定した注釈は、別の参考文献に付いています。
problem-not-citable = この項目は参考文献として引用できません。
    .named = { $reference }はメモなど、参考文献として引用できない項目です。
problem-not-from-zotero = この参考文献はZoteroから読み込んだものではありません。
    .named = { $reference }はZoteroライブラリから読み込んだものではないため、Zoteroで見つかりません。
    .app = Zoteroライブラリから引用するか、別の出力形式を選択してください。
problem-missing-doi = 選択した参考文献に有効なDOIがありません。
    .named = { $reference }にDOIがありません。
    .app = 引用形式メニューでBibTeXを選択してください。

## Native command failures.
app-failure-cli-status = コマンドラインの設定を読み込めませんでした。
app-failure-set-cli-installed = コマンドラインの設定を変更できませんでした。
app-failure-copy-cli-profile = シェルの設定をコピーできませんでした。
app-failure-hide-picker = ピッカーを非表示にできませんでした。
app-failure-copy-editor-endpoint = エディタ用のアドレスをコピーできませんでした。
app-failure-copy-version = バージョンをコピーできませんでした。
app-failure-set-window-size = ウインドウサイズを保存できませんでした。
app-failure-undo-window-position = ウインドウの位置を元に戻せませんでした。
app-failure-copy-project-entry = 参考文献の項目をコピーできませんでした。
app-failure-finish-paste-guide = ペースト設定が完了できませんでした。
app-failure-row-context = 参考文献の詳細情報を読み込めませんでした。
app-failure-find-zotero = Zoteroを確認できませんでした。
app-failure-find-sources = ライブラリが見つかりませんでした。
app-failure-open-found-library = このライブラリは開けませんでした。
app-failure-configure-shortcuts = キーボードショートカットの設定を開くことができませんでした。
app-failure-use-sample-library = サンプルライブラリを開けませんでした。
app-failure-use-zotero-libraries = Zoteroライブラリを1つ以上、重複しないように選択してください。
app-failure-recent-references = 最近の参考文献を読み込めませんでした。
app-failure-search = その検索は完了できませんでした。
app-failure-drag-paste-app = Ibisアプリをドラッグできませんでした。

app-command-no-library = 検索するライブラリを選択してください。
app-project-error-invalid-name = プロジェクト名は、制御文字を含まない1〜80文字で入力してください。
app-project-error-duplicate-name = その名前は別のプロジェクトで使用されています。別の名前を選んでください。
app-project-error-not-found = そのプロジェクトはもう利用できなくなりました。別のプロジェクトを選んでください。
app-project-error-too-many = 記憶できるプロジェクトは64件までです。1件削除してから追加してください。
app-project-error-invalid = プロジェクト定義が有効ではありません。設定を確認してください。
app-project-error-changed = プロジェクトまたは挿入先が変更されました。「形式」メニューを開き直してください。
app-project-error-editor = このエディタからのリクエストには、出力形式が指定されています。処理を終えてからプロジェクトを変更してください。
app-project-error-output = このプロジェクトの形式はピッカーでは使用できません。別の形式を選択してください。
app-settings-error-unreadable = 設定ファイルを読み取ったり保存したりできませんでした。
app-settings-error-invalid = 設定ファイルが無効です。「設定」を開いて確認してください。
    .settings = settings.json が無効なため、最後に読み込めた設定を使用しています。
app-settings-error-newer = 設定ファイルは新しいバージョンのIbisで作成されています。設定を変更するには、Ibisをアップデートしてください。
app-settings-error-read-only = 設定ファイルは読み取り専用です。書き込みを許可してから、もう一度お試しください。
app-command-output-not-saved = 形式の選択は保存できませんでした。
app-command-delivery-not-saved = 形式は保存しましたが、ペーストの設定は保存できませんでした。

app-command-page-missing = 参考文献{ $number }：{ $label }にはページ番号または範囲が必要です。ラベルの後に入力するか、{ $label }を消去してください。
app-command-page-invalid = 参考文献{ $number }：{ $label }の後に有効なページ番号または範囲を入力してください。値を修正するか、{ $label }を消去してください。
app-command-locator-missing = 参考文献{ $number }：{ $label }に値が必要です。ラベルの後に値を入力するか、引用箇所を消去してください。
app-command-locator-invalid = 参考文献{ $number }：{ $label }に有効な値が必要です。値を修正するか、引用箇所を消去してください。
app-reference-number = 参考文献{ $number }
app-command-locator-conflict = 参考文献{ $number }：手入力した引用箇所と取り込んだ引用箇所を同時に指定することはできません。
app-command-bibliography-unsupported = このスタイルでは次の参考文献を出力できません：{ $references }。続けるには、これらをリストから削除してください。

## MCP validation facts.
app-bibliography-unavailable = 文献リストを作ることができませんでした。もう一度やり直してください。
app-bibliography-not-saved = 文献リストを保存できませんでした。もう一度お試しください。
app-bibliography-name-taken = 同じ名前のファイルがすでにあります。別の名前を選択してください。
app-bibliography-format = .rtf、.html、.txt のいずれかの形式で保存してください。
app-clipboard-unavailable = クリップボードに書き込みできませんでした。もう一度試してください。

app-recent-history-not-saved = 最近の引用履歴を消去できませんでした。もう一度お試しください。
app-project-citation-conflict = 引用キー{ $keys }が文献リストで別の文献を指しています。コピーする前に文献リストを確認してください。

app-settings-error-changed = 保存中に設定が変更されました。もう一度試してください。
app-settings-error-busy = 別のIbisが設定を保存しています。保存が終わってから、もう一度お試しください。
app-settings-error-still-saving = 設定を保存しています。少し待ってから、もう一度確認してください。
app-settings-error-document-format = 書類のスタイルを選択してください。
app-settings-error-key-format = LaTeX, Markdown, Obsidianのキー形式を選択してください。
app-project-error-context-unavailable = この書類の文献リストと引用スタイルを読み込めませんでした。もう一度お試しください。
app-project-error-invalid-context = 書類内で文献リストとCSLスタイルを1つずつ、単一の値として指定してください。
app-project-error-ambiguous-context = この文献リストと引用スタイルに一致するプロジェクトが複数あります。プロジェクト名を指定してください。
app-failure-open-settings-file = 設定ファイルを開くことができませんでした。もう一度試してください。

## Command-line requests, diagnostics and reports.

-cli-name-library = --file PATH、--zotero、--zotero-group ID のいずれかでライブラリを指定してください
settings-backup-no-settings = このコンピュータにはまだ設定がありません。先にIbisを開いて設定してください。
settings-backup-current-newer = { $reason } Ibisをアップデートしてから、もう一度お試しください。
settings-backup-current-repair = { $reason } Ibisを開いて設定を修復してください。
settings-backup-exists = ファイルがすでに存在します。別の名前を指定するか、--force を追加して置き換えてください。
settings-backup-not-saved = 指定の場所にバックアップを書き込めませんでした。
settings-backup-not-downloaded = バックアップがこのコンピュータにまだダウンロードされていません。Finderまたはエクスプローラーで開いてダウンロードし、もう一度お試しください。
settings-backup-no-file = 指定したパスにバックアップファイルがありません。
settings-backup-unreadable = バックアップファイルを読み込めませんでした。
settings-backup-not-a-backup = そのファイルはIbis設定のバックアップではありません。
settings-backup-settings-file = 指定されたのはIbisの設定ファイルです。バックアップを作成するには ibis settings export FILE を実行してください。
settings-backup-invalid = バックアップが無効です。{ $reason }
settings-backup-changed = 復元中に設定が変更されたため、復元は行われませんでした。もう一度お試しください。
settings-backup-newer = このバックアップは新しいバージョンのIbisで作成されました。復元するにはIbisをアップデートしてください。
settings-backup-zotero-entry = バックアップが無効です。Zoteroライブラリの項目{ $position }が正しくありません。
settings-backup-settings-invalid = バックアップの設定は有効ではありません。
settings-backup-unchanged = 設定は変更されていません。
settings-error-changed = 保存中に settings.json が変更されました。もう一度お試しください。
settings-error-busy = 別のIbisが設定を保存しています。
settings-error-busy-retry = 別のIbisが設定を保存しています。保存が終わってから、もう一度お試しください。
settings-error-unreadable = settings.json を読み込めませんでした。
settings-error-invalid = settings.json が無効です。
settings-error-zotero-entry = settings.json に無効なZoteroライブラリの項目があります。
settings-error-zotero-entry-at = settings.jsonが無効です。Zoteroライブラリの { $position } 番目の項目には "user" または { "{" }"group": <non-negative integer ID>{ "}" } を指定してください。
settings-error-newer = settings.json は新しいバージョンのIbisで作成されました。
settings-error-backup-newer = settings.json.bak は新しいバージョンのIbisで作成されました。
settings-error-backup-invalid = settings.json.bak が無効です。
settings-error-backup-unreadable = settings.json.bak を読み込めませんでした。
quote-found-printed-page = PDFの{ $page }ページ目（印刷ページ番号{ $label }）に一致する箇所が見つかりました。
quote-found-unknown-page = PDFの{ $page }ページ目で見つかりました。引用する前に、印刷ページ番号を確認してください。
quote-found-supplied-page = PDFの{ $page }ページ目で見つかりました。印刷ページ番号が不明なため、指定された{ $label }ページとして引用します。
quote-found-across-pages = PDFの{ $page }ページ目と{ $next }ページ目（印刷ページ番号{ $label }）にまたがって見つかりました。
# Settings and ibis agents share these app connections.
settings-ai-apps = AIアプリ
ai-apps-group = このコンピュータ上のアプリ
ai-apps-command-line = コマンドライン
ai-apps-description = このコンピュータのAIアプリにIbisを接続します。
ai-apps-words = エージェント MCP Claude Codex Cursor VS Code Copilot Gemini Windsurf LM Studio ChatGPT AIアプリ 接続 切断 削除 手動設定
command-words = コマンドライン ターミナル シェル PATH エージェント MCP
ai-apps-checking = AIアプリを確認中…
ai-apps-empty = このコンピュータに対応するAIアプリが見つかりませんでした。
ai-apps-refresh = 更新
ai-apps-not-connected = 未接続
ai-apps-connected = 接続済み。Ibisを使うには、アプリで新しいセッションを開始してください。
ai-apps-stale = ibisコマンドが移動されたか、見つかりません。
ai-apps-different = このアプリには別のIbis接続があります。下の置き換え内容を確認してください。置き換えると、Ibisがバックアップを保存します。
ai-apps-plugin = Ibisプラグイン経由で接続済み。
ai-apps-connect = 接続
ai-apps-disconnect = 切断
ai-apps-repair = 修復
ai-apps-replace = 接続を置き換え
ai-apps-command-needed = このアプリに接続するには、Ibisを固定の場所にインストールして開き直してください。
ai-apps-claude-connected = 接続済み。接続の削除に必要な Claude Codeの実行ファイルが見つかりませんでした。
ai-apps-claude-command-missing = Claude Codeの実行ファイルが見つかりませんでした。接続を管理するには、Claude Codeをインストールして一覧を更新してください。
ai-apps-claude-replace = Claude Codeには別のIbis接続があります。下の置き換え内容を確認してください。
ai-apps-changed = アプリの設定が変更されました。更新された接続を確認して、もう一度試してください。
ai-apps-action-unavailable = この接続では、その操作は利用できなくなりました。
ai-apps-connected-outcome = Ibisは { $app } に接続しました。
ai-apps-connected-unrecorded = { $app }に接続しましたが、Ibisの設定に接続を記録できなかったため、許可したユーザを表示できません。記録するには、一度切断してから再接続してください。
ai-apps-permissions-off = { $app }は接続されたままですが、アクセス権を復元できなかったため、権限をオフにしました。下の設定でオンに戻してください。
ai-apps-unrecorded =Ibisの設定を更新できなかったため、{ $app }は接続されたままです。Ibisの設定フォルダに書き込めることを確認してから、もう一度お試しください。
ai-apps-removed-outcome = { $app } から Ibis の接続を削除しました。
ai-apps-copy = 手動設定をコピー
ai-apps-manual-setup = 手動設定
ai-apps-setup-description = Ibisのサーバ設定を、別のMCPアプリの設定にペーストしてください。
ai-apps-setup-unavailable = 設定をコピーするには、Ibisを固定の場所にインストールして開き直してください。
ai-apps-copied = 設定をコピーしました。
ai-apps-copy-failed = 設定をコピーできませんでした。もう一度お試しください。
ai-apps-read-failed = AIアプリの接続を確認できませんでした。一覧を更新してから、もう一度お試しください。
ai-apps-change-failed = 接続の変更を確認できませんでした。
ai-apps-failed = AIのアプリ接続を変更できませんでした。アプリの設定とフォルダ権限を確認してから、もう一度試してください。
ai-apps-failed-detail = AIアプリの接続を変更できません。{ $detail }
ai-apps-previous-restored = { $app } の Ibis 接続を置き換えられなかったため、以前の接続を復元しました。{ $detail }
ai-apps-previous-lost = { $app } の Ibis 接続を置き換えられず、以前の接続も復元できませんでした。コピーを { $copy } に保存しました。接続を戻すには、ターミナルで { $command } を実行してください。{ $detail }
# Short reasons inside a connection failure. They never quote a file.
ai-apps-cause-permission = アクセス権がありません
ai-apps-cause-read-only = このファイルは読み取り専用です
ai-apps-cause-read-only-disk = このディスクは読み取り専用です
ai-apps-cause-in-use = 別のプログラムが使用中
ai-apps-cause-full = ディスクに空き容量がありません
ai-apps-cause-unsafe-disk = このディスクでは安全に保存できません
ai-apps-cause-system = システムエラー{ $code }
ai-apps-kept = ほかのサーバと設定は保持されます。ターミナルで ibis agents を実行したときと同様に、変更されたファイルと同じフォルダにバックアップが保存されます。
app-failure-agent-apps = { ai-apps-failed }
app-failure-connect-agent-app = { ai-apps-failed }
app-failure-disconnect-agent-app = { ai-apps-failed }

# Native macOS Library window.
library-window-pdf-not-indexed = PDFテキストの索引が未作成
library-window-no-local-pdf = ローカルのPDFファイルなし
library-window-pdf-text-unavailable = PDFテキストを利用できません
library-window-pdf-too-large = PDFが大きすぎて検索できません
library-window-pdf-missing = PDFファイルが見つかりません
library-window-pdf-not-local = PDFをローカルファイルとして読み込めません
library-window-file-not-pdf = PDFファイルではありません
library-window-pdf-damaged = PDFが破損しています
library-window-pdf-locked = PDFにはパスワードが必要です
library-window-pdf-cloud-only = PDFはオンラインにのみあります。このコンピュータにダウンロードしてください
library-window-pdf-not-downloaded = ZoteroはこのPDFをまだダウンロードしていません。Zoteroで一度開いてください
library-window-pdf-no-text = このPDFに検索できるテキストがありません。スキャン画像の場合はOCRが必要です。
library-window-pdf-timed-out = PDFのテキストの読み込みがタイムアウトしました。
library-window-pdf-outside-library = PDFはライブラリのフォルダの外にあります
library-window-passage-changed = PDFまたは該当箇所が変更されました。検索し直してください。
library-window-reference-changed = この参考文献が変更されました。ピッカーで探して、もう一度開いてください。
library-window-no-physical-page = PDF内でこの一節の位置を特定できませんでした。

# Native macOS picker and menu bar.
picker-native-app = Ibis
picker-native-panel = Ibisの引用ピッカー
picker-native-open = Ibisを開く
picker-native-reset-position = ピッカーの位置をリセット
picker-native-quit = Ibisを終了
picker-native-allow-paste = ペーストを許可…
picker-native-use-references = 参考文献を使用
picker-native-copied-paste = コピーしました。⌘Vでペーストできます。
picker-native-check-document = { $name } を確認…
picker-native-bibliography-copied = 文献リストをコピーしました。
picker-native-bibliography-saved = 文献リストを保存しました。
picker-native-paste-copy-mode = Ibisが引用をコピーします。⌘Vでペーストしてください。
picker-native-open-library = ライブラリを開く
picker-native-shortcut-unavailable = Ibisのショートカットを利用できません。
picker-native-shortcut-not-saved = Ibisはショートカットが保存されているか確認できませんでした。
picker-native-start-over = 最初からやり直す
picker-native-resumed-now = 直前の続き
picker-native-resumed-minutes =
    { $count ->
       *[other] { $count } 分前の続き
    }
picker-native-format = 形式
picker-native-cite-highlight = このページを引用
picker-native-format-value = 形式：{ $format }
picker-native-search-hint = 著者名やタイトルなど、ライブラリ内の情報で検索できます。
picker-type-for-actions = 「>」を入力してアクションを検索
picker-native-resumed-other-app = 作成中の引用は別のアプリで開いています。
picker-chosen-references = 選択した参考文献
picker-chosen-count = { $count } 件を選択中
picker-keyboard-help = キーボードショートカット
picker-key-move = 選択位置を移動
picker-key-run-action = アクションを実行
picker-key-next-control = 次のコントロール
picker-key-close = 閉じるか消去
picker-key-remove-last = 最後の参考文献を削除
picker-key-deliver-by-number = 番号で引用
picker-key-move-token = 参考文献の間を移動
picker-reopen-last = 最後の引用を変更
picker-row-menu = 参考文献のアクション
picker-row-copy-doi = DOIをコピー
picker-row-copy-bibtex = BibTeXをコピー
picker-row-copy-link = リンクをコピー
picker-row-copy-ris = RISをコピー
picker-row-copy-csl-json = CSL-JSONをコピー
picker-row-open-link = リンクを開く
picker-row-open-pdf = PDFを開く
picker-row-open-pdf-in-zotero = ZoteroでPDFを開く
picker-row-reveal-pdf = FinderでPDFを表示
picker-row-reveal-pdf-windows = エクスプローラーでPDFを表示
picker-row-reveal-pdf-linux = フォルダでPDFを表示
picker-row-copy-pdf-path = PDFのパスをコピー
picker-row-save-pdf-copy = PDFを別名で保存…
picker-row-pdf-copy-saved = PDFのコピーを保存しました。
picker-row-show-in-bibdesk = BibDeskで表示
picker-row-quick-look-pdf = PDFをクイックルック
picker-row-no-local-pdf = この参考文献にはプレビュー用のローカルPDFがありません。
picker-row-no-local-pdf-open = この参考文献には開けるローカルPDFがありません。
picker-deliver-entry = 文献リストの項目を出力
picker-tray-recent-citations = 最近の引用
picker-tray-recent-bibliography = 文献リストの項目をコピー · { $citation }
picker-tray-last-ai-request = 最後のAIリクエスト：{ $time }
picker-spotlight-library = Spotlightに参考文献を表示
picker-spotlight-named-library = Spotlightに { $name } を表示
picker-spotlight-explanation = このMacのSpotlightで、Ibisを開かなくてもこれらのタイトルを検索できます。
picker-larger-picker = ピッカーを大きくする
picker-sort = 検索結果を並べ替え
picker-sort-relevance = 関連度
picker-sort-year = 年
picker-sort-date-added = 追加日
picker-remove-filter = { $filter }を解除
picker-copy-instead = 代わりにコピー
picker-copy-entry = 文献リストの項目をコピー
picker-preview-note = 注
picker-native-choose-title = ライブラリを選択
picker-native-sample-intro = ライブラリを選ぶ前に、ここで引用を試せます。
picker-sample-card-title = サンプルの参考文献でIbisを試す
picker-sample-card-line = 「shannon」と入力し、Enterキーを押してください。
picker-sample-card-line-mac = 「shannon」と入力し、Returnキーを押してください。
picker-use-own-library = 自分のライブラリを使う…
picker-native-practice-confirm = 引用を練習
picker-native-practice-result = 練習で作成した引用
picker-native-login-offer = ログイン時にIbisを開きますか？
picker-native-login-offer-turn-on = オンにする
picker-native-login-offer-not-now = 今はしない
picker-native-notice-restart = Ibisのアップデートを適用できます。
picker-native-notice-restart-action = 再起動してアップデート
picker-native-notice-crash = 前回、Ibisは予期せず終了しました。
picker-native-notice-crash-action = レポートをコピー
picker-native-notice-dismiss = 通知を閉じる
picker-native-focus-footer = ピッカー下部に移動
picker-native-choose-sources = Zoteroまたはライブラリファイルを選んでください。
picker-native-choose-hint = 検索するZoteroライブラリまたはライブラリファイルを選んでください。
picker-native-choose-to-search = 検索するライブラリを選択
picker-native-use-previous-zotero = 以前の NightlyのZoteroライブラリを使う
picker-native-previous-zotero-unreadable = 以前の Nightlyのライブラリ設定を読み込めませんでした。検索するライブラリを選んでください。
picker-native-settings-read-failed = Ibisの設定を読み込めませんでした。
picker-native-settings-replace-library = ライブラリを変更…
picker-native-settings-paste-ready = 許可済み
picker-native-settings-paste-access-needed = 未許可 · Ibisはコピーします
picker-native-library-loading = { $name }を開いています…
picker-native-library-loading-hint = 大きなライブラリは、初回に開くまで1分ほどかかることがあります。
picker-native-library-missing = ライブラリ「{ $name }」が見つかりません。
picker-native-library-missing-hint = 移動されたか、名前が変更された可能性があります。
picker-library-gone = ライブラリファイルが移動または削除されました。再び引用するには、ファイルを探してください。
picker-zotero-closed = Zoteroが閉じているため、開いていたときの参考文献を表示しています。
picker-native-library-unreadable = { $name } を読み込めませんでした
picker-native-locate-file = ファイルを探す…
# $reason is a complete explanation without its final period.
picker-native-library-unreadable-detail = { $reason }。
picker-native-library-unreadable-hint = 別のライブラリファイルを選ぶか、Zoteroに接続してください。
picker-native-zotero-sharing-off = Zoteroの「設定」＞「詳細」で「このコンピュータ上の他のアプリケーションがZoteroと通信することを許可」をオンにしてください。Ibisを開くたびに接続を再試行します。
picker-native-select-reference = 先に参考文献を選んでください。
picker-native-no-citation = 引用する参考文献を選んでください。
picker-native-order-unavailable = 選択順を維持するには、参考文献を2件追加し、引用スタイルを選んでください。
picker-native-nothing-to-undo = 取り消せる操作はありません。
picker-native-nothing-to-redo = やり直せる操作はありません。
picker-native-no-draft = 再開した引用はありません。
picker-native-no-missing-file = 見つからないライブラリファイルはありません。
picker-native-text-limit = ピッカーの文字サイズが上限に達しました。
picker-native-no-notice = 対応が必要な通知はありません。
picker-native-no-search = 検索フィールドは空です。
picker-native-citation-unavailable = 引用を準備できませんでした。選択した参考文献と形式を確認してください。
picker-native-find-library = { $name } を探す…
picker-native-zotero = Zotero
picker-native-untitled = 名称未設定
picker-native-cited = 引用に追加済み
picker-native-journal-article = 学術論文
picker-native-other-reference = 参考文献
picker-native-author-others = { $author } { row-et-al }
picker-token-two-authors = { $first } & { $last }
picker-native-unmatched-segment = 「{ $query }」に対応する参考文献を選んでください。
picker-native-token = 引用：{ $citation }
picker-native-locator-type = 引用箇所の種類
picker-native-edit-page = ページや引用箇所を編集
picker-native-return = Return
picker-native-open-source = 出典を開く
picker-native-text-larger = 文字を大きくする
picker-native-text-smaller = 文字を小さくする
picker-native-text-reset = デフォルトの文字サイズ
picker-native-density = 行の間隔
# macOS and Windows: search the library for text recognized on screen.
picker-native-search-from-screen = 画面から検索
picker-native-snip-no-text = 指定した範囲にテキストが見つかりませんでした。
# Windows: the snipping overlay would not open.
picker-native-snip-unavailable = Windowsの Snipping Toolを開けませんでした。Print Screenキーでスクリーンショットをコピーし、「コピーしたスクリーンショットを使用」を選んでください。
picker-native-screen-recording-required = 範囲を指定するには、「システム設定」＞「プライバシーとセキュリティ」＞「画面収録とシステムオーディオ録音」でIbisを許可してください。または、Control＋Shift＋Command＋4キーでスクリーンショットをコピーし、「画面から検索」をもう一度選んで「コピーしたスクリーンショットを使用」を選択してください。
picker-allow-screen-recording = 「画面収録とシステムオーディオ録音」設定を開く
picker-use-copied-screenshot = コピーしたスクリーンショットを使用
# macOS: Screen Recording was just allowed; the system applies it only after Ibis restarts.
picker-native-screen-recording-restart = 「画面収録とシステムオーディオ録音」でIbisをオンにしてから、Ibisを再起動してください。
picker-native-restart-ibis = Ibisを再起動
# macOS: open Privacy & Security → Automation so Ibis may control Word.
picker-allow-automation = オートメーション設定を開く
# macOS: open Privacy & Security → Files and Folders so Ibis may read the library.
picker-allow-file-access = 「ファイルとフォルダ」の設定を開く
picker-word-automation-denied = macOSでIbisにWordの操作が許可されていないため、プレーンテキストを使用しました。「プライバシーとセキュリティ」＞「オートメーション」で、Ibisの下にある Microsoft Wordをオンにしてください。
picker-settings-unreadable = Ibisの設定ファイルを読み込めませんでした
picker-settings-unreadable-hint = 「設定」を開いて原因を確認するか、設定をリセットしてください。ライブラリは変更されていません。
picker-native-copied-screenshot = コピーしたスクリーンショットから読み取りました。
picker-native-reading-screen-text = 読み取り中…
picker-allow-paste = ペーストをオンにする…
picker-native-secure-input-shortcut = 「セキュアキーボード入力」がオンになっています。ショートカットを使用できない場合があります。
picker-native-access-title = { $app } にペーストを許可
picker-native-access-why = { $app } が元のアプリで ⌘V を押すには、アクセシビリティへのアクセスが必要です。入力した内容は読み取りません。
picker-native-access-turn-on = リストで{ $app }をオンにする
picker-native-access-drag = リストに表示されていない場合は、このアイコンをリストにドラッグしてください。
picker-native-move-earlier = 前に移動
picker-native-move-later = 後ろに移動
picker-native-reference-count = { $count }件を選択中
picker-native-read-locator = { $term } { $value }
picker-native-read-prefix = 前に「{ $text }」
picker-native-read-more =
    { $count ->
       *[other] 続いて参考文献 { $count } 件
    }
picker-native-engine-disconnected = Ibisエンジンが停止しました。もう一度お試しください。
picker-native-engine-invalid = Ibisエンジンは無効な応答を送信しました。
picker-native-engine-peer = このコンピュータのIbisエンジンを確認できませんでした。
picker-native-engine-newer = 新しいバージョンのIbisが起動しています。このIbisを終了し、新しいバージョンを開いてください。
picker-native-engine-launch = このコンピュータのIbisエンジンを起動できませんでした。
picker-native-engine-busy = Ibisは別の引用を出力中です。
picker-native-engine-changed = 引用が変更されました。内容を確認してから、もう一度お試しください。
picker-native-request-failed = リクエストを完了できませんでした。もう一度お試しください。
picker-native-before-example = 参照
picker-native-after-example = 強調は引用者
picker-native-form-narrative = 著者名を文中に表示
picker-native-copy-citation = 引用をコピー
picker-native-copy-key = 引用キーをコピー
picker-native-window-document = この書類
picker-native-window-document-empty = 書類をここにドロップすると、引用を確認し、引用した参考文献を書き出せます。
picker-native-window-cited = 引用済み
picker-native-window-cited-empty = 作成した引用が書類やアプリごとに表示されます。
picker-native-window-inbox = 受信トレイ
picker-native-window-inbox-empty = MacのIbisの設定で、追加された参考文献を確認できます。
picker-native-window-share = 共有
picker-native-window-share-empty = 参考文献、.bibファイル、PDFをまとめて、共有用のパックを作成できます。
picker-native-copy-references = 参考文献をコピー
picker-native-paste-reference-list = 文献リストをペースト
picker-native-copy-reference-list = 文献リストをコピー
picker-native-reference-list-detail =
    { $count ->
       *[other] Ibis を開いてから { $app } で引用した参考文献 { $count } 件
    }
picker-native-format-preview = プレビュー
picker-native-format-preview-unavailable = プレビューなし
picker-why-format = この形式が選ばれた理由
picker-why-documents = 書類
picker-why-keys = 引用キー
picker-why-this-app = このアプリ
picker-why-in-use = 使用中
picker-why-alternative = 別の形式
picker-why-yours-label = { $kind } に普段使う形式
picker-why-suggested-label = おすすめの形式
picker-why-project = プロジェクト「{ $project }」では{ $format }を使用します。
picker-why-remembered = Ibisは { $app } 用に { $format } を記憶しています。
picker-why-yours = { $format }は{ $kind }に普段使う形式です。
picker-why-suggestion = Ibisは { $kind } に { $format } を提案しています。
picker-why-held = この引用には { $format } を選択しました。{ $reason }
picker-why-use-once = 今回のみ使用
picker-why-show-preview = プレビューを表示
picker-why-make-default = デフォルトに設定
picker-why-make-default-for = { $app }のデフォルトに設定
picker-peek-heading = { $format } で表示
picker-sample-sentence = 印刷された暦が出回ったあとも、港町では独自の潮汐表を長く使い続けた
picker-sample-sentence-end = 。
picker-sample-heading-references = 参考文献
picker-sample-heading-bibliography = 文献リスト
picker-sample-heading-works-cited = 引用文献
picker-peek-key = キー
picker-peek-citation = 引用
picker-peek-entry = 文献リスト
picker-peek-choose-format = プレビューを表示するには、引用形式を選択してください。
picker-peek-project = この参考文献をプレビューする前に、プロジェクトの文献リストを確認してください。
picker-peek-no-entry = この形式では、文献リストは執筆アプリで作成します。
picker-peek-numbered = 本文中の引用番号は書類側で付けられます。
picker-peek-unavailable = プレビューを準備できませんでした。
picker-native-paste-short = ペースト
picker-native-linux-paste-destination = 元のアプリ

picker-native-remember-format = { $app } 用に記憶
picker-native-format-project = プロジェクト：{ $name }
picker-native-format-project-blocked = 引用する前に、デスクトップのピッカーで { $name } を開き、文献リストを確認してください。
picker-native-use-usual = { $format } に戻す
picker-native-forget-format = { $app }用に記憶した形式を解除

# Settings navigation and preferences
settings-libraries = ライブラリ
settings-connections = 接続
settings-connection-writing = 執筆アプリ
settings-connection-services = アシスタントとオンラインサービス
settings-connection-open = 詳細を開く
settings-libreoffice = LibreOffice
settings-libreoffice-line = ピッカーからLibreOfficeに引用をコピーまたはペーストできます。
settings-doi = DOIと PubMedの照会
settings-doi-line = 指定した DOIまたは PubMed IDを照会します。
settings-retractions = Crossref
settings-retractions-line = 指定した文献の撤回情報を Crossrefで確認します。
settings-links = リンクの確認とWayback Machine
settings-links-line = 指定したリンクを確認するか、Wayback Machineに保存済みのページを照会します。
settings-accent = アクセントカラー
settings-accent-line = ピッカーのアクセントカラーを選択します。
settings-accent-ibis = Ibis
settings-interface-language = 表示言語
settings-interface-language-line = Ibisのメニューやメッセージに使う言語を選びます。
# The Mac's row, which opens System Settings. $review is "machine" while the
# language is a machine translation nobody fluent has reviewed yet.
settings-interface-language-system-line = { $review ->
    [machine] 機械翻訳です。システム設定の「言語と地域」＞「アプリケーション」で Ibis の言語を選んでください。
   *[reviewed] システム設定の「言語と地域」＞「アプリケーション」で Ibis の言語を選んでください。
}
settings-interface-language-open = システム設定を開く
settings-bibliography-format = 文献リストの形式
settings-bibliography-format-line = ピッカーから文献リストの項目をコピーするときの形式を選びます。
settings-bibliography-rich-text = リッチテキスト
settings-bibliography-plain-text = プレーンテキスト
settings-row-citekey = 引用キーを表示
settings-row-citekey-line = 検索結果に各参考文献の引用キーを表示します。
settings-row-doi = DOIを表示
settings-row-doi-line = 参考文献にDOIがある場合は、検索結果に表示します。
settings-row-tags = タグを表示
settings-row-tags-line = 各参考文献に保存されているタグを表示します。
settings-pinned-styles = 固定した形式
settings-pinned-styles-line = ピッカーの「形式」メニューの上部に、よく使う形式を固定します。
settings-custom-styles = カスタムCSLスタイル
settings-custom-styles-line = 独立した .csl ファイルを読み込むと、ピッカーで使ったり、よく使うスタイルとして固定したりできます。
settings-custom-style-load = スタイルを読み込む…
settings-custom-style-folder = インストール済みのスタイルファイル
settings-open-folder = フォルダを開く
settings-recent-citations = 引用履歴
settings-recent-citations-line = このコンピュータで最近引用した参考文献を記録します。
settings-clear-history = 引用履歴を消去
settings-clear-history-line = Ibisが記録した最近の引用履歴を消去します。
settings-learn-search = 引用履歴を検索に反映
settings-learn-search-line = 検索語との関連度が同じ場合、このコンピュータの引用履歴を使って検索結果を並べ替えます。
settings-clear-search-history = 検索履歴を消去
settings-clear-search-history-line = 検索結果の並べ替えに使う、引用履歴から学習した内容を消去します。
settings-clear-button = 消去
settings-screen-access = 画面のテキストの読み取り
settings-screen-access-line = 撮影したスクリーンショットから、Ibisがテキストを読み取れるようにします。
settings-permission-review = アクセス権を確認
settings-pause-ai = すべてのAIアクセスを一時停止
settings-resume-ai = AIアクセスを再開
settings-pause-paste = ペーストを一時停止
settings-resume-paste = ペーストを再開
settings-pause-ai-line = アクセスを再開するまで、IbisはすべてのAIアプリからのリクエストを受け付けません。
settings-ai-paused = IbisではAIアクセスを一時停止しています。
settings-install-cli = コマンドラインツールをインストール
settings-install-cli-line = ibis コマンドのインストール先として、PATHに含まれるフォルダを選択してください。
settings-install-cli-windows = ibis.exe を含むフォルダを、ユーザの環境変数PATHに追加します。
settings-install-cli-linux = システム設定を変更せず、~/.local/bin に ibis コマンドへのリンクを作成します。
settings-tool-path-installed = コマンドラインツールをインストールしました。使用するには、新しいターミナルを開いてください。
settings-install-cli-button = インストール…
settings-copy-key = 設定キーをコピー
settings-cancel = キャンセル
settings-reset-page-confirm = このページの設定をデフォルトに戻しますか？
settings-licence-no-text = このパッケージにはライセンスの本文が付属していません。
settings-licence-see-notices = パッケージに付属のライセンス通知を確認してください。
settings-welcome-create = 新規作成…
settings-welcome-practice = 引用を試す
settings-welcome-practice-prompt = 「shannon」を検索
settings-welcome-filename = references.bib
settings-tool-installed = コマンドラインツールをインストールしました。
settings-install-cli-failed = リンクを作成できませんでした。書き込み可能で、ibis コマンドがまだ存在しないフォルダを選択してください。
settings-app-remembered-format = { $value } · このアプリまたはサイト用に記憶済み
settings-permission-screen-open = 「画面収録とシステムオーディオ録音」設定を開く
settings-library-path = パス
settings-library-details = ライブラリの詳細情報
settings-remembered = 設定を記憶したアプリとサイト
settings-remembered-line = アプリやサイトごとに記憶した設定を確認したり、解除したりできます。
settings-remembered-empty = 設定を記憶したアプリやサイトはまだありません。
settings-detail-select = 選択
settings-detail-selected = 選択済み
settings-detail-no-results = 該当する設定値はありません。
settings-detail-refresh = 更新
settings-about-links = リンク
settings-about-copy-version = バージョンをコピー
settings-doi-field = DOI
settings-doi-lookup = 照会
settings-doi-enable = DOIで引用するには、「設定」でオンライン照会を許可してください。
ai-apps-reveal-config = 設定ファイルを表示
ai-apps-search-and-cite = 検索と引用
settings-project-append = このプロジェクトの文献リストへの追加を許可
ai-add-setting = 参考文献を追加
ai-add-setting-line = 確認済みの参考文献は自動で追加されます。それ以外の参考文献は、追加する前に確認を求めます。
ai-add-manual = 手動で設定したアプリから参考文献を追加
ai-add-review = AIで追加
ai-add-review-count =
    { $count ->
       *[other] AI が追加した要確認の参考文献 { $count } 件
    }
ai-add-keep = 残す
ai-add-remove = 削除
ai-add-keep-all = すべて残す
ai-add-review-previous = 前へ
ai-add-review-next = 次へ
ai-add-confirm-title = { $app }から参考文献の追加リクエスト
ai-add-confirm-message = 「{ $reference }」を「{ $library }」に追加しますか？ { $reason }
ai-add-confirm-yes = 追加
ai-add-confirm-no = 追加しない
ai-add-no-identifier = リクエストにカタログで認識できる識別子が含まれていません。
ai-add-online-off = オンライン操作がオフのため、この参考文献を確認できませんでした。
ai-add-no-match = 一致するカタログのレコードが見つかりませんでした。
ai-add-lookup-unavailable = この参考文献をカタログで確認できませんでした。
ai-add-conflicting-title = カタログから、指定されたタイトルとは異なるタイトルが返されました。
ai-add-receipt = { $app }が{ $reference }を追加しました
ai-add-zotero-authorize = Zoteroへの追加を許可…
ai-apps-online = オンラインで照会
ai-apps-allow-once = 一度だけ許可
ai-apps-remember = 記憶
ai-apps-recent = 最近のリクエスト
ai-apps-log-queries = アクティビティログに検索語を含める
ai-apps-connect-for-controls = このアプリを再接続して、権限を個別に設定してください。
ai-apps-use-default = デフォルトを使用
ai-apps-granted-settings = Ibisの設定で許可済み
ai-apps-granted-cli = コマンドラインから許可済み
ai-apps-propose-outputs = 引用の挿入や書き出しを提案
ai-apps-propose-outputs-line = ピッカーで提案された引用を確認し、書き出し先を選択します。
picker-assistant-output = { $app }が{ $title }を提案しました。
picker-assistant-output-more = { $app }が{ $title }と、ほか{ $count }件を提案しました。
picker-assistant-insert = 引用を確認
picker-assistant-export = 書き出しファイルを保存…
picker-assistant-export-done = 提案された書き出しファイルを保存しました。
settings-library-include = ピッカーの検索対象に含める
settings-library-include-line = Ibisを開いたときに、この保存済みのライブラリも検索します。

## .bib tools: one line summing up a change before it is made.
bib-change-changed = { $count ->
       *[other] 項目 { $count } 件を変更
    }
bib-change-added = { $count ->
       *[other] 項目 { $count } 件を追加
    }
bib-change-removed = { $count ->
       *[other] 項目 { $count } 件を削除
    }
bib-change-moved = { $count ->
       *[other] 項目 { $count } 件を移動
    }
bib-change-outside = 項目の外にあるテキストが変更されます。
bib-change-none = 変更はありません。
## The Obsidian plugin. `node scripts/gen.mjs` writes these into
## plugins/obsidian/main.js, each by its name after `obsidian-` in camel case,
## in every language. The plugin fills in each variable as it is, so no
## translation may select on one, except `$count`: a message with it goes
## to the plugin as one text for each plural category, which the plugin
## picks by the number. Write the number as `{ $count }`, not as a word.

obsidian-no-matches = 一致する参考文献がありません
obsidian-type-to-search = 入力して参考文献を検索
obsidian-too-long = このノートはパネルが一度に読み込めるサイズ（64 KB）を超えているため、引用は一覧に表示されません。
obsidian-update-ibis = Ibis：新しいバージョンの ibisコマンドが必要です。Ibisをアップデートしてから、もう一度お試しください。
obsidian-not-installed = Ibis：ibisコマンドが見つかりませんでした。ibiscite.orgからIbisをインストールするか、このプラグインの設定でコマンドのパスを指定してください。
obsidian-failed = Ibis：{ $reason }
obsidian-no-citation = Ibis：この参考文献の引用を作成できませんでした。
obsidian-untitled = 名称未設定
obsidian-paragraph-too-long = Ibis：この段落は長すぎて一度に読み込めません。
obsidian-paragraph-unreadable = Ibisはこの段落の引用を読み込めませんでした。
obsidian-not-in-libraries = Ibis：{ $key } はライブラリにありません。
obsidian-not-in-libraries-to-edit = Ibis：{ $key } がライブラリにないため、ここではこの引用を編集できません。
obsidian-put-cursor = Ibis：編集するには、[@key, p. 4] のような引用にカーソルを置いてください。
obsidian-no-note-at = Ibis：{ $path } にノートがありません。
obsidian-search-placeholder = 著者、タイトル、年、キーで検索。p 12のようにページを追加
obsidian-edit-placeholder = 参考文献を追加するか、Enterキーで引用を更新
obsidian-key-insert = 挿入
obsidian-key-update = 更新
obsidian-key-add = もう1件追加
obsidian-key-narrative = 著者名を文中に表示
obsidian-key-link = ノートにリンク
obsidian-key-cancel = キャンセル
obsidian-chip = { $title }。クリックすると、ページ番号や文言を変更できます。
obsidian-remove = 削除
obsidian-page-or-place = ページまたは箇所
obsidian-before = 前に付けるテキスト
obsidian-before-example = 参照
obsidian-after = 後ろに付けるテキスト
obsidian-after-example = 強調は引用者
obsidian-narrative = 著者名を文中に表示
obsidian-suppress = 著者名を省略
obsidian-insert-row = { $citation } を挿入
obsidian-update-row = { $citation } に更新
obsidian-inserts = { $citation }を挿入します。
obsidian-updates = { $citation }に更新します。
obsidian-no-key-to-cite = Ibis：この参考文献に引用キーがありません。
obsidian-missing-details = Ibis：この検索結果には引用に必要な情報がありません。検索し直してください。
obsidian-no-key = 引用キーなし
obsidian-author-left-out = 著者名を省略
obsidian-chosen = 選択済み
obsidian-in-this-note = このノート内
obsidian-recent = 最近
obsidian-note-changed = Ibis：引用中にノートが変更されたため、挿入できませんでした。もう一度お試しください。
obsidian-missing = ライブラリにありません。
obsidian-missing-keys = ライブラリにありません：{ $keys }。
obsidian-no-note-named = { $links } というノートがありません。
obsidian-zotero-failed = Ibis：Zoteroで { $key } を開けませんでした。
obsidian-view = 参考文献
obsidian-open-a-note = ノートを開くと、引用している参考文献が表示されます。
obsidian-note-unreadable = Ibisはこのノートの引用を読み込めませんでした。{ $reason }
obsidian-cites-nothing-yet = このノートに引用はまだありません。
obsidian-cites-nothing = Ibis：このノートでは、ライブラリの参考文献をまだ引用していません。
obsidian-note-cites-nothing = このノートでは、ライブラリの参考文献をまだ引用していません。
obsidian-notes-cite-nothing = これらのノートでは、ライブラリの参考文献をまだ引用していません。
obsidian-notes-heading = メモ
obsidian-copy-list = 文献リストをコピー
obsidian-list-copied = Ibis：文献リストをコピーしました。
obsidian-insert-list-text = 文献リストをテキストとして挿入
obsidian-written-in-full = 省略せずに記載しています。
obsidian-partly-read = ノートが長くて一度に読み込めないため、後半の引用は表示されません。
obsidian-note-link = ノート
obsidian-template-not-found = Ibis：テンプレート { $path } が見つかりませんでした。
obsidian-folder-not-note = Ibis：{ $path } はフォルダです。ノートを指定してください。
obsidian-open-note-placeholder = 著者、タイトル、年、キーで検索して参考文献のノートを開く
obsidian-no-key-to-name = Ibis：この参考文献には、ノートの名前に使う引用キーがありません。
obsidian-library-files = ライブラリファイル
obsidian-library-files-about = 検索する .bib、CSL-JSON、RISファイルを1行に1パスずつ指定します。絶対パス、~/ から始まるパス、この保管庫内のパス（例：References/library.bib）が使えます。空欄の場合は、Ibisアプリで選んだライブラリを使います。
obsidian-zotero-about = Zoteroの起動状態にかかわらず、ローカルのZoteroライブラリも検索します。
obsidian-command = ibisコマンド
obsidian-command-about = 空欄の場合は、Ibisアプリに付属するコマンドか、PATHまたはIbisや Homebrewのインストール先にあるコマンドを使います。この設定はこのコンピュータだけに保存されます。
obsidian-citations = 引用
obsidian-suggest = 入力中に参考文献を表示
obsidian-suggest-about = ノートに起動文字を入力すると、一致する参考文献が最近よく引用された順に表示されます。Enterキーを押すと、@ と引用キーが挿入されます。別のプラグインも @ に反応する場合は、[@ または @@ を選んでください。
obsidian-trigger-brackets = 括弧内の [@
obsidian-style = 引用スタイル
obsidian-style-about = ノートに表示する引用や、「参考文献」パネルと「文献リストを挿入」で使う引用スタイルです。ノートにPandocが読み取れる csl や lang のプロパティがある場合、そのノートではそちらが優先されます。
obsidian-render = スタイルを適用して引用を表示
obsidian-render-about = 閲覧ビューとライブプレビューで、(Vale, 2024a, p. 4) や注番号のように、指定したスタイルで引用を表示します。カーソルを引用に置くと、元の記述が表示されます。
obsidian-reference-notes = 参考文献ノート
obsidian-folder = フォルダ
obsidian-folder-about = 「参考文献ノートを開く」で作成したノートの保存先です。参考文献ごとに、引用キーを名前にしたノートを保存します。
obsidian-template = テンプレート
obsidian-template-about = 各参考文献ノートのひな型にする、この保管庫内のノートです。{ $fields } を使用できます。空欄の場合はIbisのひな型を使用します。
obsidian-references-base = 参考文献ベース
obsidian-references-base-about = 上のフォルダにあるベースです。参考文献ノートを年順に並べ、種類別のビューも用意します。初めて開いたときに作成します。
obsidian-open-base = ベースを開く
obsidian-insert-citation = 引用を挿入
obsidian-edit-citation-at-cursor = カーソル位置の引用を編集
obsidian-insert-live-list = 自動更新する文献リストを挿入
obsidian-insert-list = 文献リストを挿入
obsidian-open-reference-note = 参考文献ノートを開く
obsidian-open-references-base = 参考文献ベースを開く
# The base of reference notes: its file name, its views and the name column.
obsidian-base-name = 参考文献
obsidian-base-all = すべての参考文献
obsidian-base-by-type = 種類別
obsidian-base-key = キー
obsidian-show-references = このノートの参考文献を表示
obsidian-edit-citation = 引用を編集
obsidian-open-note-for = { $key } のノートを開く
# How many works a note cites, in the References view and the status bar.
obsidian-cited-count = { $count } 件を引用
# How many of a note's citations are not in the libraries, after the above.
obsidian-missing-count = 見つからない参考文献{ $count }件
# A reference note's section in the References view: the notes that cite it.
obsidian-cited-in =
    { $count ->
       *[other] { $count } 件のノートで引用
    }
obsidian-cited-in-none = この保管庫で { $key } を引用しているノートはまだありません。
# A picker row for a DOI, arXiv ID or ISBN that no library has.
obsidian-look-up = { $id } をオンラインで照会
obsidian-look-up-about = ライブラリにありません。Ibisで項目を確認してから追加できます。
obsidian-online-off = Ibis：オンラインでの照会はオフです。Ibisの「設定」＞「プライバシーと権限」で「オンライン操作」をオンにしてから、もう一度お試しください。
obsidian-service-off = Ibis：照会に必要なサービスがオフです。Ibisの「設定」＞「オンライン操作」＞「オンラインサービス」でオンにしてから、もう一度お試しください。
# A citation whose reference Ibis has but cannot write in the chosen style.
obsidian-unwritten = Ibisはこの参考文献に指定のスタイルを適用できません。著者名が「ほか」で終わるなど、文献情報が不足している可能性があります。
# A library file named in the plugin's settings that is not on this computer.
obsidian-library-not-found = Ibis：{ $path } が見つからなかったため、読み込みをスキップしました。このプラグインの設定で「ライブラリファイル」を確認してください。
obsidian-no-library = ライブラリファイルが見つかりませんでした：{ $path }。このプラグインの設定で「ライブラリファイル」を確認してください。
obsidian-library-gone = Ibis：ライブラリファイルが見つかりませんでした。このプラグインの設定で「ライブラリファイル」を確認してください。
# The ibis command the plugin keeps running stopped by itself.
obsidian-stopped-because = Ibisは停止しました。{ $reason }
obsidian-stopped-unexpectedly = Ibisは予期せず終了しました。もう一度試すか、Ibisをアップデートしてください。
obsidian-add-where = Ibis：参考文献を追加するには、このプラグインの設定で「ライブラリファイル」に .bibファイルを指定するか、Zoteroをオンにしてください。
obsidian-add-to = { $library } に追加
obsidian-cancel = キャンセル

obsidian-choose-style = このノートの引用スタイルを選ぶ
obsidian-browse-styles = すべて見る
obsidian-style-placeholder = 名前、分野、学術誌で引用スタイルを検索
obsidian-style-default = 既定のスタイル（{ $style }）を使用
obsidian-in-use = 使用中
obsidian-style-set = Ibis：このノートの引用スタイルを { $style } に変更しました。
obsidian-copy-note = 引用を整形してノートをコピー
obsidian-note-copied = Ibis：引用と参考文献を { $style } で整形してノートをコピーしました。
obsidian-references-heading = 参考文献
obsidian-read-on-computer = Ibisが入ったコンピューターでこのノートを一度開くと、ここでも参考文献を表示できます。
obsidian-no-library-chosen = Ibis：ライブラリがまだ選択されていません。Ibisアプリで選ぶか、このプラグインの設定でライブラリファイルを指定するか、Zoteroをオンにしてください。
obsidian-ready = Ibisの準備ができました。ノートに @ を入力すると引用できます。
obsidian-did-you-mean = { $keys } ですか？
obsidian-use-key = { $key } を使う
obsidian-key-changed = このノートの { $old } を { $new } に変更しました。
obsidian-undo = 取り消す
obsidian-added = { $key } を { $library } に追加しました。
obsidian-add-undone = 追加した { $key } を削除しました。
obsidian-flatpak-no-host = Ibis：Flathub版のObsidianから ibis コマンドにアクセスできません。FlatsealでObsidianが org.freedesktop.Flatpak と通信できるようにするか、`flatpak override --user --talk-name=org.freedesktop.Flatpak md.obsidian.Obsidian` を実行してください。その後、Obsidianを再起動してください。
# Quoting a reference's PDF, with the page the quotation is printed on.
obsidian-quote-from-pdf = 参考文献のPDFから引用
obsidian-quote-reference-placeholder = 引用する参考文献を検索
obsidian-quote-placeholder = { $key } の PDF 内の語句を入力
obsidian-quote-type-words = 引用する語句を3文字以上入力
obsidian-quote-no-pdf = Ibis：{ $key } に、Ibisがテキストを読み込めるPDFがありません。
obsidian-quote-page = { $page } ページ
obsidian-quote-pdf-page = PDFの { $page } ページ
obsidian-quoted = 「{ $quote }」
obsidian-quote-page-unknown = Ibis：PDFから引用箇所の印刷ページ番号を特定できなかったため、引用にはページ番号が入りません。ページ番号を手動で追加してください。

## The Word pane. `ibis word serve` hands the pane these in the app's
## interface language, each by its name after `word-pane-` in camel case,
## with the locator terms above. The pane fills in each variable as it is,
## so no translation may select on one, except `$count`, as for Obsidian.

word-pane-views = Ibis作業ウインドウ
word-pane-cite = 引用
word-pane-document = 書類
word-pane-clues = 仮の引用
word-pane-waiting = Officeからの応答を待っています。
word-pane-desktop = Macまたは Windowsのデスクトップ版Word、PowerPoint、Excelが必要です。すでにデスクトップ版をお使いの場合は Officeを更新してください。
word-pane-shortcut = { $keys } を押すと、検索できる状態で Ibis が開きます。
word-pane-plain-text = 引用はプレーンテキストになります。Ibisは文献リストを作るために、このファイル内の引用を記録します。
word-pane-reference-list = 文献リストを挿入
word-pane-nowhere = スライドのテキストやセルなど、引用を入れる場所をクリックしてから、もう一度お試しください。
word-pane-unsaved = 引用は挿入されましたが、文献リスト用に記録できませんでした。
word-pane-search-library = ライブラリを検索
word-pane-search-replacement = 置き換える参考文献を検索
word-pane-clear-search = 検索内容を消去
word-pane-dismiss = メッセージを閉じる
word-pane-references = 参考文献
word-pane-start-title = 書きながら引用
word-pane-start-search = 著者、タイトル、年でライブラリを検索します。Vale 2024 p. 41のように、ページや章を続けて入力できます。
word-pane-start-insert = { $key } キーで引用を挿入します。
word-pane-start-add = { $key } キーで引用に参考文献を追加します。
word-pane-cited-here = この書類で引用した参考文献
word-pane-cited-in-file = このファイルで引用した参考文献
word-pane-export-cited = 引用した参考文献をコピー
word-pane-find-in-pdf = PDF内を検索
word-pane-pdf-words = 検索する語句
word-pane-back-to-results = 検索結果に戻る
word-pane-pdf-nothing = このPDFにその語句はありません。
word-pane-pdf-page = PDFの { $page } ページ
word-pane-printed-page = { $page } ページ
word-pane-quote = 引用文
word-pane-show-page = ページを表示
word-pane-hide-page = ページを非表示
word-pane-zoom-page = クリックして拡大または縮小
word-pane-reading-list = 文献リスト
word-pane-untitled-heading = 見出しなし
word-pane-not-copied = Wordでコピーできませんでした。もう一度お試しください。
word-pane-nothing-cited = この書類に引用はまだありません。
word-pane-cite-again = { $title } を検索
word-pane-locator = 引用箇所
word-pane-locator-for = { $title } の引用箇所
word-pane-untitled = タイトルのない参考文献
word-pane-style = 引用スタイル
word-pane-style-for-new = 引用スタイル
word-pane-restyled = 書類の引用スタイルを{ $title }に変更しました。
word-pane-insert = 引用を挿入
word-pane-add = 追加
word-pane-add-tip = 引用に参考文献を追加（{ $key }+Enter）
word-pane-more = その他
word-pane-prefix = 前に付けるテキスト
word-pane-suffix = 後ろに付けるテキスト
word-pane-omit-author = 著者名を省略
word-pane-author-omitted = 著者名を省略
word-pane-in-citation = この引用に含まれる参考文献
word-pane-remove = { $title } を削除
word-pane-citations = 引用
word-pane-no-citations = 引用はまだありません。
word-pane-empty-citation = 空の引用
word-pane-manual = 手動で編集済み
word-pane-missing = 文献情報が不足
word-pane-locked = Zoteroでロック中
word-pane-fix = 修正
word-pane-swap = 置き換え
word-pane-cancel = キャンセル
word-pane-save = 保存
word-pane-bibliography = 文献リストを挿入
word-pane-refresh = すべての引用を更新
word-pane-language = 引用の言語
word-pane-style-language = スタイルの言語
word-pane-unlink = 引用のリンクを解除
word-pane-unlink-title = 引用のリンクを解除しますか？
word-pane-unlink-body = すべての引用と文献リストがプレーンテキストに変わり、IbisやZoteroで更新できなくなります。Wordで操作を取り消すと元に戻せます。
word-pane-unlink-confirm = リンクを解除
word-pane-unlinked = 引用と文献リストをプレーンテキストに変換しました。
word-pane-clue-help = 執筆中に { $example } のような仮の引用を入力します。「仮の引用を検索」で対応する参考文献を確認し、「すべて引用」で置き換えられます。
word-pane-find = 仮の引用を検索
word-pane-pick = 別の候補を選択
word-pane-hide-matches = 候補を非表示
word-pane-include = 「すべて引用」に { $clue } を含める
word-pane-no-match = 一致する候補がありません
word-pane-cite-all = すべて引用
word-pane-no-clues = 仮の引用が見つかりませんでした。
word-pane-invalid-clue-empty-reference = 仮の引用の各部分に、参考文献を指定してください。
word-pane-invalid-clue-too-long = この仮の引用は長すぎます。
word-pane-invalid-clue-too-many-references = この仮の引用には参考文献が多すぎます。
word-pane-changed = Word内の引用が変更されました。一覧を更新して、もう一度お試しください。
word-pane-unavailable = Ibisから応答がありません。Ibisを開いて、もう一度お試しください。
word-pane-no-library = Ibisでライブラリを選んでから、もう一度お試しください。
word-pane-word-error = Wordで操作を完了できませんでした。
word-pane-did-not-finish = Ibisは引用を更新できませんでした。
word-pane-empty-left = { $message } 書類に空の引用や文献リストが残っている可能性があります。
word-pane-action-engine-unavailable = Ibisに接続できませんでした。
word-pane-action-engine-invalid-reply = Ibisから無効な応答が返されました。
word-pane-action-engine-failed = Ibisの処理に失敗しました: { $reason }
word-pane-action-fields-refused = Ibisが要求を拒否しました: { $reason }
word-pane-action-document-changed = Ibisの処理中に文書が変更されました。もう一度実行してください。
word-pane-action-citation-changed = 選択した引用が変更されました。引用を読み込み直してください。
word-pane-action-placeholder-changed = 新しいフィールドを挿入した後に文書が変更されました。もう一度実行してください。
word-pane-action-style-placement = 引用の位置が本文内または注のまま変わらないスタイルを選んでください。
word-pane-action-choose-language = 一覧から言語を選んでください。
word-pane-action-clues-changed = 文書が変更されました。仮の引用を検索し直してください。
word-pane-action-field-missing = Wordに新しいフィールドが保持されませんでした。
word-pane-action-clues-not-formatted = Ibisで選択した仮の引用すべての書式を設定できませんでした。
word-pane-refusal-no-style = この書類の引用スタイルを選択してください。
word-pane-refusal-unknown-style = Ibisはこの引用スタイルを認識できません。
word-pane-refusal-unreadable-prefs = この書類の引用設定を読み込めませんでした。
word-pane-refusal-unreadable-field = Ibisは引用を読み込めませんでした。不足している参考文献がないか確認し、「置き換え」を試してください。
word-pane-refusal-same-id = Ibisは2つの引用を区別できませんでした。一覧を更新して、もう一度お試しください。
word-pane-refusal-reference = 参考文献がライブラリに見つかりませんでした。
word-pane-refusal-citation = この引用スタイルでは、一部の参考文献を指定どおりに引用できません。
word-pane-refusal-locator-not-printed = この引用スタイルでは、入力したページや節を表示できません。
word-pane-refusal-style-cannot-write = この引用スタイルでは、書類内の引用の書式を設定できません。
# After a work's authors in the results, when the document cites it more than once.
word-pane-cited-times =
    { $count ->
       *[other] { $count } 回引用
    }
word-pane-copied =
    { $count ->
       *[other] 参考文献 { $count } 件を { $format } でコピーしました。
    }
# How many of the placeholders found are ready to cite.
word-pane-clues-ready = { $total } 件中 { $count } 件の準備が完了
word-pane-clues-cited =
    { $count ->
       *[other] 仮の引用 { $count } 件を文献の引用に置き換えました。
    }
word-pane-updates-made =
    { $count ->
       *[other] Word で { $count } 件更新しました。
    }
word-pane-no-updates = 更新は不要です。
# Citations whose text the writer edited by hand, which a refresh left alone.
word-pane-kept-edited = 手動で編集した{ $count }件の引用はそのまま残しました。

## Each language's name in that language, for Settings' Language menu.
## Translations leave these out, so every reader finds their own language.
reason-zotero-web-key-needed = 「設定」›「ライブラリ」でzotero.orgのAPIキーを追加してください。
reason-zotero-web-key-refused = zotero.orgがAPIキーを受け付けませんでした。入力ミス、削除済み、またはこのライブラリを読む権限がない可能性があります。「設定」›「ライブラリ」で新しいキーを追加してください。
reason-zotero-web-key-store = このコンピュータのパスワード保管庫からzotero.orgのキーを取得できませんでした。保管庫のロックを解除するか、「設定」›「ライブラリ」でキーをもう一度追加してください。
reason-zotero-web-unfinished = zotero.orgからライブラリを受信中です。次回は中断したところから続けます。
app-library-zotero-web-key-needed = 「設定」›「ライブラリ」でzotero.orgのAPIキーを追加してください
app-library-zotero-web-key-refused = zotero.orgがAPIキーを受け付けませんでした。入力ミス、削除済み、またはこのライブラリを読む権限がない可能性があります
app-library-zotero-web-key-store = このコンピュータのパスワード保管庫からzotero.orgのキーを取得できませんでした。ロックを解除するか、キーをもう一度追加してください
app-library-zotero-web-unfinished = zotero.orgからライブラリを受信中です。中断したところから続けます
app-library-zotero-web-offline = zotero.orgに接続できませんでした。接続を確認してください
app-library-zotero-web-busy = zotero.orgから、次の同期まで待つよう求められました
app-library-zotero-web-not-found = zotero.orgにそのライブラリがないか、キーで参照できません
app-library-zotero-web-try-again = zotero.orgを読み込めませんでした。もう一度お試しください。
picker-native-zotero-web = zotero.org
settings-zotero-web-my-library = マイライブラリ
settings-zotero-web = zotero.org
settings-zotero-web-line = Zoteroアプリなしでzotero.orgのライブラリを使えます。Ibisはキーで読み込み、オフラインでも使えるようにこのコンピュータにコピーを保存します。読み取り専用です。
settings-zotero-web-key = APIキー
settings-zotero-web-key-line = キーは設定ファイルではなく、このコンピュータのパスワード保管庫に保存されます。読み取り専用のキーで十分です。
settings-zotero-web-key-saved = このコンピュータに保存済み
settings-zotero-web-key-none = 未追加
settings-zotero-web-key-locked = パスワード保管庫がロックされています
settings-zotero-web-key-placeholder = キーを貼り付け
settings-zotero-web-key-add = キーを追加
settings-zotero-web-key-replace = キーを置き換え
settings-zotero-web-get-key = zotero.orgでキーを作成
settings-zotero-web-get-key-button = zotero.orgを開く
settings-zotero-web-forget = キーを削除
settings-zotero-web-forget-line = このコンピュータからキーを削除します。zotero.orgのライブラリはそのままです。
settings-zotero-web-forget-button = 削除
settings-zotero-web-libraries = ライブラリ
settings-zotero-web-libraries-line = 検索や引用に使うライブラリをオンにします。最初のライブラリは現在のライブラリと置き換わります（元に戻せます）。
settings-zotero-web-unreachable = ライブラリを一覧表示できませんでした
settings-zotero-web-sync = 前回の同期
settings-zotero-web-sync-line = Ibisは数分ごとにzotero.orgの変更を確認し、変更分だけを取得します。文献の編集はZoteroかzotero.orgで行ってください。
settings-zotero-web-sync-button = 今すぐ同期

## Additional interface messages

settings-library-details-description = 各ライブラリの内容と、Ibisで読み込めない場合の対処方法を確認できます。
settings-online-services-help = 各サービスに情報を送るのは、そのサービスをオンにした場合だけです。「オンライン操作」がオンの場合、ソフトウェアやメディアへのリンクは、PyPI、npm、CRAN、GitHub、Zenodo、YouTube、Vimeo、Spotify、Apple Podcastsのうち、リンク先のサービスで照会されます。
settings-permissions-access = アクセス
settings-permissions-history = 履歴
settings-word-refresh-blocked = Wordのアドインを更新してください。macOSがIbisによるWordのフォルダへのアクセスを制限しています。「ファイルを表示」で両方のフォルダを開き、新しいibis-word.xmlを古いファイルにドラッグして「置き換える」を選び、Wordを再起動してください。
settings-word-show-files = ファイルを表示
settings-updates-managed = Ibisは{ $value }で管理されています。他の{ $value }パッケージと同じ方法でアップデートしてください。
settings-updates-damaged = ダウンロードしたファイルがリリース情報と一致しなかったため、Ibisは削除しました。しばらくしてからお試しください。
settings-updates-folder-locked = Ibisがアプリのフォルダに書き込めません。リリースページから新しいバージョンを入手してください。
settings-updates-io = アップデートを保存できませんでした。空き容量を確認して、もう一度お試しください。
settings-updates-whats-new = 新機能
settings-updates-channel = アップデートの種類
settings-updates-channel-line = Stableではテスト済みのリリース、Nightlyでは最新の変更を受け取ります。
settings-updates-channel-description = Stableではテスト済みのリリース、Nightlyでは最新の変更を受け取ります。Stableに切り替えると、より新しいStable版が出るまで現在のバージョンを使い続けます。
settings-updates-channel-stable = Stable
settings-updates-channel-nightly = Nightly
settings-file-sync-copies = 同期サービスが設定ファイルのコピーを作りました: { $names }。Ibisが使うのはsettings.jsonだけです。コピーに残したい変更がないか確認してから削除してください。
settings-repair-ibis = Ibisを修復
settings-repair-ibis-line = Word、Obsidian、AIアプリへの連携が動作しなくなった場合に、Ibisが追加した項目を設定し直します。
settings-repair-ibis-button = 修復…
settings-repair-ibis-words = 修復 修理 破損 再インストール Word Obsidian アドイン プラグイン
settings-remove-ibis = Ibisを取り除く
settings-remove-ibis-line = ライブラリと設定を残したまま、Word、Obsidian、AIアプリからIbisの連携を取り除きます。
settings-remove-ibis-button = 取り除く…
settings-remove-ibis-words = 削除 アンインストール 取り除く クリーンアップ
maintenance-repair-title = Ibisを修復しますか？
maintenance-repair-line = Ibisは次の操作を行います。
maintenance-repair-button = 修復
maintenance-repair-nothing = 修復は不要です
maintenance-repair-nothing-line = Ibisが他のアプリに追加した項目はすべて設定済みで、最新です。
maintenance-repair-done = Ibisの修復が完了しました
maintenance-remove-title = Ibisを取り除きますか？
maintenance-remove-line = Ibisが他のアプリに追加した項目を取り除いて終了します。そのあと、アプリ本体を削除できます。ライブラリ、文書、設定は残ります。
maintenance-remove-button = 取り除く
maintenance-remove-done = 他のアプリからIbisの連携を取り除きました
maintenance-remove-done-line-macos = Ibisを終了し、Finderでアプリ本体を表示します。ゴミ箱に移動して削除を完了してください。
maintenance-remove-done-line-windows = Ibisを終了し、「インストールされているアプリ」を開きます。Ibisの「アンインストール」を選んでください。
maintenance-remove-done-line-linux = Ibisを終了します。ソフトウェア管理アプリからIbisを削除してください。
maintenance-ok = OK
maintenance-failed = 一部の操作を完了できませんでした
maintenance-step-word-remove = WordからIbisのアドインと証明書を取り除く
maintenance-step-word-repair = WordのIbisペインを設定し直す
maintenance-step-obsidian-remove = 保管庫「{ $target }」からIbisプラグインを取り除く
maintenance-step-obsidian-repair = 保管庫「{ $target }」のIbisプラグインを更新する
maintenance-step-ai-remove = { $target }からIbisの連携を取り除く
maintenance-step-ai-repair = { $target }のIbis連携を更新する
maintenance-step-cache-remove = Ibisが再取得できるダウンロードデータを削除する
maintenance-step-failed = { $step }を完了できませんでした。{ $detail }
settings-default-key-format = 既定の引用キー形式
settings-default-key-format-line = LaTeX、Markdownなどのエディタで、引用キーを挿入するときの既定の形式を設定します。
settings-keys-word = Word
settings-keys-more-footer = キーが割り当てられていない項目も「{ -commands-name }」から使えます。よく使う項目にはキーを割り当ててください。
settings-state-on = オン
settings-state-off = オフ
settings-state-paused = 一時停止中
settings-state-customised = 変更済み
recommended-title = 推奨設定
recommended-line = 多くの方に適した設定です。今すぐ変更することも、あとで「設定」から変更することもできます。
recommended-extras = 通常は不要な設定
recommended-why-online = 追加する文献の識別子またはタイトルだけを照会し、新しいDOIに撤回情報がないか確認します。
recommended-why-recent = よく引用する文献を先に表示します。履歴はこのコンピュータに保存します。
recommended-why-learn = 検索履歴をもとに結果の順序を調整します。外部への送信はありません。
recommended-why-login = サインイン後すぐにショートカットが使えます。
recommended-why-services = Unpaywallにはメールアドレスが必要です。リンクの確認では各リンク先に接続し、Waybackではリンクが公開されます。
recommended-why-rows = 各検索結果に詳しい情報を表示するため、行に表示される項目が増えます。
recommended-why-remember = 空の検索欄の代わりに、前回の検索内容を表示します。
recommended-why-preview = ピッカーを広く表示し、リストの横で参考文献の内容を確認できます。
settings-backup = バックアップと同期
settings-backup-folder = バックアップフォルダ
settings-backup-folder-line = iCloud Drive、Dropbox、OneDriveなど、選んだフォルダに設定のコピーを保存します。ほかのコンピュータでこの設定を使うか確認され、選ぶまでは設定は変わりません。
settings-backup-folder-short = 別のコンピュータでも使えるよう、同期フォルダに設定を保存します。
settings-backup-folder-none = 未設定
settings-backup-folder-choose = フォルダを選択…
settings-backup-folder-change = フォルダを変更…
settings-backup-folder-stop = 停止
settings-backup-folder-button = 設定…
settings-backup-folder-slow = バックアップフォルダにアクセスできません。Ibisがあとで再試行します。
settings-backup-folder-words = 同期 クラウド iCloud Dropbox OneDrive 別のコンピュータ コピー バックアップ
settings-backup-from-macos = Macに新しい設定があります
settings-backup-from-windows = Windows PCに新しい設定があります
settings-backup-from-linux = Linuxコンピュータに新しい設定があります
settings-backup-from-other = 別のコンピュータに新しい設定があります
settings-backup-change = { $from } → { $to }
settings-backup-default = デフォルト
settings-backup-on = オン
settings-backup-off = オフ
settings-backup-review = この設定を使いますか？
settings-backup-review-line = 適用した直後なら元に戻せます。「今の設定を保持」を選ぶと、このコンピュータの設定は変わりません。
settings-backup-review-body = 「設定」を開いて内容を確認してください。選ぶまでは設定は変わりません。
settings-backup-apply = 適用
settings-backup-keep-mine = 今の設定を保持
picker-delivery-sent-to-app =
    { $named ->
        [yes] { $app }に引用を挿入しました。
       *[no] アプリに引用を挿入しました。
    }
settings-kept-bib = ライブラリを1つの.bibファイルに保存
settings-kept-bib-line = Zettlr、Typst、LaTeXエディタで読み込める.bibファイルを作り、ライブラリの変更に合わせて更新します。
settings-kept-bib-help = Ibisは引用キーのある参考文献をすべてキー順に書き出し、ライブラリが変わるたびにファイルを更新します。Zettlr、Typst、VS Code、Neovimなど、.bibを読み込めるアプリでピッカーと同じ参考文献を使えます。
settings-kept-bib-none = ファイルが選ばれていません
settings-kept-bib-choose = ファイルを選択…
settings-kept-bib-change = 変更…
settings-kept-bib-waiting = 次にピッカーを開いたときに書き出します。
settings-kept-bib-written = 参考文献{ $references }件{ $left ->
    [0] {""}
   *[other] {" "}· 引用キーのない{ $left }件は除外
}
settings-kept-bib-not-ours = 書き出せませんでした。この.bibはIbisで作成されたものではありません。新しいファイルを選んでください。
settings-kept-bib-open-zotero = Zoteroを待っています。このファイルはBetter BibTeXで作成されたため、更新するにはZoteroを開いてください。
settings-kept-bib-unwritable = 書き出せませんでした。Ibisがこのフォルダに書き込めません。
settings-kept-bib-failed = 書き出せませんでした。ライブラリが変わったときに再試行します。
settings-kept-bib-stop = 自動更新を停止
settings-kept-bib-stop-line = ファイルはそのまま残り、Ibisによる更新が止まります。
settings-obsidian-help = 保管庫をオンにするとIbisプラグインがインストールされ、有効になります。そのあとObsidianで保管庫を開き直してください。オフにすると設定を残したままプラグインを取り除きます。Ibisが確認するのはObsidianに登録されている保管庫だけです。
settings-obsidian-words = Obsidian 保管庫 プラグイン Markdown ノート コミュニティプラグイン
settings-obsidian-none = 開ける保管庫が見つかりませんでした。Obsidianで保管庫を開くか作成してから、ここに戻ってIbisをオンにしてください。
settings-welcome-online-line = 参考文献を追加したり確認したりすると、IbisがDOI、ID、タイトルをオンラインで照会します。送信するのは該当する識別子またはタイトルだけです。
settings-found-in = { $app }で開く
settings-use-found = 使用
settings-found-title = このコンピュータで検出
settings-welcome-hello-found = Zoteroのライブラリが見つかりました。
settings-welcome-try-title = 引用を試す
settings-welcome-try-line = サンプルの論文を使うので、お使いのライブラリや文書は変わりません。
settings-welcome-try-prompt = { $value }を押し、「shannon」と入力してReturnキーを押します。
settings-welcome-try-prompt-button = 「Ibisを開く」をクリックし、「shannon」と入力してReturnキーを押します。
settings-welcome-try-done = これで完了です。どのアプリでも{ $value }を押すと、お使いのライブラリから引用できます。
settings-welcome-try-done-open = これで完了です。Ibisを開くと、いつでもお使いのライブラリから引用できます。
settings-welcome-try-again = もう一度試す
settings-welcome-skip = スキップ
settings-welcome-tour-title = 便利なキー操作
settings-welcome-tour-line = Ibisを開いている間に使えます。
settings-welcome-tip-several = 複数の文献を引用
settings-welcome-tip-several-line = 選択中の論文を引用に加え、そのまま検索を続けます。
settings-welcome-tip-peek = プレビュー
settings-welcome-tip-peek-line = 参考文献の詳細を確認し、PDFを開けます。
settings-welcome-tip-format = 形式を変更
settings-welcome-tip-format-line = APA、Chicago、LaTeXの引用キーなどから選べます。
settings-welcome-tip-again = もう一度引用
settings-welcome-tip-again-line = 直前の引用を呼び出して変更します。
settings-welcome-tip-commands = コマンド
settings-welcome-tip-commands-line = Ibisのほかの機能を名前で検索できます。
settings-welcome-home-mac = Ibisはメニューバーに待機します。どのアプリでもショートカットを押すか、鳥のアイコンをクリックすると開けます。
settings-welcome-home-windows = Ibisは通知領域に待機します。どのアプリでもショートカットを押すか、鳥のアイコンをクリックすると開けます。
settings-welcome-home-linux = Ibisはバックグラウンドで待機します。どのアプリでもショートカットを押すか、「アクティビティ」からIbisを開いてください。
settings-welcome-finish = 引用を始める
picker-flag-zotero-line = Zoteroではこの文献が撤回済みになっています。引用する前に撤回通知をお読みください。
picker-online-free-copy = 無料で読める版を探す
picker-online-held = { $library }に登録済み
picker-online-held-unnamed = ライブラリに登録済み
picker-online-not-held = ライブラリに未登録
picker-word-done = Wordで完了しました。
picker-word-not-done = Wordで操作を完了できませんでした。
picker-native-cite-selection = 選択した文献を引用
picker-suggestion-zotero-selection = Zoteroで参考文献{ $count }件を選択中
picker-row-drag-file = ファイルをドラッグ
picker-native-screen-capture-unavailable = このデスクトップではIbisがスクリーンショットを撮れませんでした。文字をコピーして、検索欄に貼り付けてください。
picker-native-screen-reader-missing = 画面上の文字を読み取るには、Tesseract（tesseract-ocrパッケージ）をインストールしてから、もう一度お試しください。
picker-native-screen-area = 読み取る文字の範囲をドラッグしてください。Escキーでキャンセルできます。
picker-native-repeat-reference = この参考文献をもう一度引用
picker-native-paste-reference-bibtex = 引用した参考文献のBibTeXを貼り付け
picker-native-copy-reference-bibtex = 引用した参考文献のBibTeXをコピー
picker-native-reference-bibtex-detail = Ibisを開いてから{ $app }で引用した参考文献{ $count }件のBibTeXを.bibファイル用に出力します
word-pane-go-to-bibliography = 文献リストに移動
word-pane-document-preferences = 文書設定
word-pane-more-actions = その他の操作
word-pane-tracked-title = 変更履歴の記録がオンです
word-pane-tracked-body = Ibisがこの文書の引用を更新し、Wordにすべての更新が変更履歴として記録されます。
word-pane-tracked-confirm = 更新を続ける
word-pane-include-paginated-urls = ページ番号が付いた記事の参考文献にもURLを含める
word-pane-use-medline-abbreviations = MEDLINEの雑誌名略称を使う
word-pane-reconnected = Ibisが再起動したため、ペインを読み込み直しました。もう一度お試しください。
word-pane-other-citations = { $app }で挿入した引用{ $count }件はそのまま残ります。更新するには{ $app }をお使いください。
reason-upload-sign-in = サービスがサインイン用トークンを拒否しました。Ibisが示す権限で新しいトークンを作成し、追加し直してください。
reason-attachment-outside-library = この添付ファイルはライブラリやZoteroのフォルダの外にあります。読み込みやパックへの追加を許可するには、Ibisの「設定」＞「ライブラリ」で「ライブラリ外の添付ファイルを読み込む」をオンにしてください。ファイルは手動で開くこともできます。
app-share-page-pdfs = Attachmentsフォルダに付属のファイルがあります。
app-tray-update-ready = Ibis { $value }にアップデート…
updates-available-title = Ibis { $value }が利用できます
updates-available-body = インストールするには「設定」を開いてください。
about-idea = アイデアを提案する
attachment-text-outside-label = ライブラリ外の添付ファイルを読み込む
attachment-text-outside-description = ライブラリに記載された添付ファイルを、ライブラリやZoteroのフォルダの外にあっても読み込み、パックに追加できるようにします。許可したAIアプリも読み込めるようになります。自分でファイルを開いたり場所を表示したりする操作はどこでも使えます。他の人の.bibを使うときはオフのままにしてください。
verify-not-checked = 未確認
verify-author = 筆頭著者が異なります
verify-limit = 未確認: このリクエストのオンライン照会が上限に達しました
verify-retracted = 撤回済み
verify-concern = 懸念表明あり
home-check-library = ライブラリを確認
home-pack-numbered = 番号付き
home-share-link = リンクで共有
home-share-link-help = このクラウドフォルダにパックを保存し、共有メニューを開きます。クラウドサービスがリンクを作成し、リンクを知っている人はPDFも含めてパックを開けます。
home-include-pdfs = 添付ファイルを含める
home-checking-identifiers = DOIとISBNを確認中…
home-checking-names = ORCIDで氏名の詳細を照会中…
home-checking-free-copies = 無料で読める版を検索中…
home-free-copy = 「{ $title }」の無料で読める版
home-library-checked = { $changes ->
    [0] 変更の提案はありません
   *[other] 確認が必要な変更が{ $changes }件あります
}。{ $findings ->
    [0] ほかの検出事項はありません。
   *[other] ほかに{ $findings }件の検出事項があります。
}
home-uploading = パックをアップロード中…
home-uploaded-gist = ファイル{ $files }件を限定公開のGistに保存しました。一覧には表示されませんが、リンクを知っている人は閲覧できます。
home-upload-to-zenodo = Zenodoにアップロード
home-zenodo-attachment-help = 公開する許可のないPDFは含めないでください。
home-zenodo-open-draft = 下書きを開く
home-zenodo-token = Zenodoトークン
home-zenodo-save-token = トークンを保存
home-zenodo-token-help = deposit:write権限だけを持つZenodoトークンを作成してください
home-zenodo-token-saved = トークンをキーチェーンに保存しました
home-uploaded-zenodo = ファイル{ $files }件をZenodoの下書きに保存しました。閲覧できるのは自分だけです。下書きを開いて著者を追加し、準備ができたらZenodoで「公開」を選びます。
home-check-near = { $keys }のことですか？
home-check-candidate = { $work }の可能性があります。
home-fix-add = { $file }に追加
home-fix-rename = { $key }を使用
home-fix-renamed = { $document }の引用キーを{ $key }に変更しました。
home-check-trial = 試験番号{ $number }の桁数が不足している可能性があります。この登録機関の番号は{ $digits }桁です。
home-rename-files = 添付ファイルの名前を変更…
home-free-pdfs = 無料PDFを探す…
home-pack-omissions = 一部の添付ファイルが除外されたか、一部の参考文献をすべての形式で書き出せませんでした。
ai-apps-attachments = ファイルを読み込む
ai-apps-attachment-defaults = 既定のファイルアクセス
home-library-kind-zotero = Zoteroライブラリ
home-library-kind-file = ライブラリファイル
home-library-references = 参考文献{ $count }件
home-library-checked-never = 未確認
home-library-checked-today = 本日確認済み
home-library-checked-days = { $count ->
    [1] 昨日確認済み
   *[other] { $count }日前に確認済み
}
demo-cite = 引用…
demo-end = デモを終了
demo-present = プレゼンテーションを開始
demo-end-presentation = プレゼンテーションを終了
demo-presenter-notes = 発表者ノート
demo-replay-scene = この場面を再生
demo-scene = 場面
demo-previous-scene = 前の場面
demo-next-scene = 次の場面
demo-library-copy = デモ用ライブラリのコピー
demo-choose-library-copy = ライブラリのコピーを読み込む…
demo-library-import-failed = このライブラリのデモ用コピーを作成できませんでした。参考文献の入ったBibTeXまたはCSL-JSONの書き出しファイルを選んでください。
demo-word-unavailable = 編集できるデモ文書を開くには、Microsoft Wordをインストールしてください。
demo-markdown-unavailable = デモのMarkdownをプレビューするには、Pandocをインストールしてください。
demo-latex-unavailable = デモの章をコンパイルするには、latexmkとpdfLaTeXをインストールしてください。
demo-external-failed = デモの出力を開けませんでした。選んだツールを確認して、もう一度お試しください。
demo-open-word = Wordで開く…
demo-render-markdown = Markdownをプレビュー
demo-compile-latex = PDFをコンパイル
demo-tab-latex = chapter.tex
demo-tab-markdown = notes.md
demo-tab-word = エッセイ
demo-tab-check = 下書きを確認
demo-tab-share = 文献パック
demo-tab-ai = AIアプリ
demo-cue-latex = 参考文献を2件まとめて引用します。ページ番号を追加すると、Ibisが生成するLaTeXの引用コマンドを確認できます。
demo-cue-markdown = Markdownの引用を挿入します。別の形式を選ぶと、同じ参考文献を異なるスタイルで表示できます。
demo-cue-word = Wordでエッセイを開き、文末にカーソルを置きます。Ibisのショートカットを使って編集可能な引用を挿入します。
demo-cue-check = 有効な引用と、参考文献が見つからない引用を1件ずつ含む下書きを確認します。送る前にIbisで問題を見つけられます。
demo-cue-share = 共同作業者が普段のツールで開けるパックを作成します。文献リストと、付属するライブラリファイルを確認できます。
demo-check-action = 引用を確認
demo-share-action = 文献パックをプレビュー
demo-example-continue = 次の手順を実行
demo-check-manuscript =
    まず、この参考文献を参照します [@{ $known }]。
    別の主張には、まだ出典が必要です [@{ $missing }]。
demo-share-manuscript = 共有する文献 [{ $citations }]。
demo-intro-title = ショートカットひとつで引用
demo-intro-line = Ibisは参考文献ライブラリを検索し、執筆中の場所に引用を挿入します。無料で、アカウントなしでオフラインでも使えます。
demo-outro-title = Ibisを試す
demo-outro-line = ZoteroやBibTeXのライブラリと一緒に無料で使えます。ibiscite.orgから入手できます。
demo-slide-latex = 同じ参考文献をLaTeXで引用
demo-slide-latex-line = Ibisはアプリごとの形式を記憶します。ここではLaTeXの引用コマンドを使います。
demo-slide-markdown = 執筆中の文にそのまま引用
demo-slide-markdown-line = ショートカットを押し、著者名とページを入力すると、入力中の位置に引用が挿入されます。Pandocで文献リストと一緒に整形できます。
demo-slide-word = Wordで編集できる引用
demo-slide-word-line = IbisはWordで更新できる引用フィールドと、対応する文献リスト項目を挿入します。
demo-slide-check = 送信前に出典の不足を見つける
demo-slide-check-line = IbisはMac上で、下書きのすべての引用をライブラリと照合します。
demo-slide-share = 引用した文献を共有
demo-slide-share-line = 文献リストとライブラリファイルをまとめ、共同作業者が普段のツールで開けるようにします。
demo-slide-ai = AIアプリがライブラリに問い合わせる
demo-slide-ai-line = AIアプリはIbisのMCPツールを通じて検索、引用、確認を行い、実在する参考文献を参照します。
demo-explain-how = Ibisのしくみ
demo-explain-how-line = Ibisは既存の場所からライブラリを読み込み、エディタに合った形式で引用を書き出します。
demo-explain-library = ライブラリ
demo-explain-library-line = Zotero、BibTeXファイル、CSL JSON
demo-explain-ibis = Ibis
demo-explain-ibis-line = Mac上で検索と整形
demo-explain-editors = 執筆に使うアプリ
demo-explain-editors-line = LaTeX、Markdown、Wordなど
demo-explain-ai = AIアプリがライブラリを使うしくみ
demo-explain-ai-line = AIアプリがIbisに問い合わせると、Ibisがお使いのライブラリにある参考文献をもとに回答します。
demo-explain-ai-app = AIアプリ
demo-explain-ai-app-line = MCPツールに接続できるアプリ
demo-explain-ibis-tools = Ibis
demo-explain-ibis-tools-line = 検索、引用、確認
demo-explain-library-local = ライブラリ
demo-explain-library-local-line = Mac上で読み取り、アプリには回答だけを返します
demo-explain-word = Wordで引用する2つの方法
demo-explain-word-line = ショートカットでさっと引用するか、ペインから編集できる引用を挿入します。
demo-explain-word-shortcut = ショートカット
demo-explain-word-shortcut-line = Wordでショートカットを押し、参考文献を選びます。Windowsでは引用フィールド、Macでは書式付きテキストを挿入します。
demo-explain-word-pane = Ibisペイン
demo-explain-word-pane-line = Wordの「ホーム」タブから必要に応じて開き、Zoteroで更新できる引用や文献リストを挿入します
demo-explain-fit = Ibisでできること
demo-explain-fit-line = Ibisは普段お使いのライブラリから引用を挿入します。参考文献は現在の場所に保存したままで使えます。
demo-explain-fit-library = 使い慣れたライブラリをそのまま使用
demo-explain-fit-library-line = Zotero、BibTeX、CSL JSONを既存の場所から読み込みます
demo-explain-fit-offline = Mac上でオフライン作業
demo-explain-fit-offline-line = 検索と整形はオフラインで動作し、アカウントや使用状況の送信は不要です
demo-explain-fit-online = 必要なときにオンラインで照会
demo-explain-fit-online-line = 照会、確認、アーカイブでは指定した識別子またはリンクだけを送信します
demo-cue-ai = AIアプリがIbisを通して参考文献を探し、引用し、確認する流れを示します。
demo-text-markdown =
    # 情報についてのノート
    情報をビットで数えられるという考え方は、その後のあらゆるネットワークの基礎になりました
demo-text-word = リスクのある意思決定では、期待値に加えて、同じ大きさの利益よりも損失を重く受け止める傾向が影響します
demo-tour-title = ツアー
demo-tour-progress = { $count }項目中{ $value }項目を完了
demo-tour-done = 基本操作を試しました。このまま続けることも、最初からやり直すこともできます。
demo-reset = 最初からやり直す
demo-reset-line = 文書とツアーの進み具合をリセットします。
demo-step-cite = 参考文献を引用
demo-step-cite-hint = 文書でIbisを開き、turingと入力してReturnキーを押します。
demo-step-add = 2件まとめて引用
demo-step-add-hint = このキーで1件追加し、もう1件を選んでReturnキーを押します。
demo-step-locator = ページを指定して引用
demo-step-locator-hint = turing, 433のように、コンマのあとにページ番号を入力します。
demo-step-format = 形式を変更
demo-step-format-hint = 別の形式を選びます。Ibisはこのタブで選んだ形式を記憶します。
demo-step-peek = 参考文献をプレビュー
demo-step-peek-hint = 引用する前に参考文献の詳しい情報を確認します。
demo-step-bibliography = 文献リスト項目を貼り付け
demo-step-bibliography-hint = Returnキーの代わりにこのキーを押します。
demo-step-commands = コマンドを開く
demo-step-commands-hint = すべての操作を1つのリストで検索できます。
demo-example = 使用例
demo-example-line = 架空の会話です。AIアプリがMCPツールでIbisに参考文献を問い合わせます。
demo-ai-ask = Transformerを提案したのはどの論文ですか？ ノート用にAPAスタイルで引用してください。
demo-ai-search = 「transformer attention」を検索 → 参考文献1件: Attention Is All You Need (2017)
demo-ai-cite = APAスタイル → (Vaswani et al., 2017)
demo-ai-answer = Transformerは「Attention Is All You Need」(Vaswani et al., 2017)で提案されました。お使いのライブラリの登録情報に基づく引用です。
demo-ai-check = 下書きにあるTuringの引用は正しいですか？
demo-ai-verify = テキスト「(Turing, 1950)」→ Computing Machinery and Intelligence, Mind 59と一致
demo-ai-verified = はい。(Turing, 1950)はお使いのライブラリの「Computing Machinery and Intelligence」と一致します。
picker-sort-by-relevance = 関連度順に並べ替える
picker-sort-by-year = 年順に並べ替える
picker-sort-by-date-added = 追加日順に並べ替える
picker-sorted-by = { $order }順
reason-settings-invalid = Ibisは設定ファイルを読み込めませんでした。設定を開いて問題を確認するか、設定をリセットしてください。ライブラリは変更されていません。
shortcuts-hyprland = HyprlandのショートカットはHyprland側で設定します。Super+Iなどのキーを { $command } に割り当てると、そのキーでIbisを開けます。
