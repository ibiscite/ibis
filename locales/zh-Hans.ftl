## Errors

error-not-found = 没有找到匹配项。
error-source-unavailable = 暂时无法读取某个文献库。
    .app = 请重试。
error-internal = Ibis 无法完成此操作。
    .app = 请重试。
error-cancelled = 请求已取消。
app-settings-error-invalid = 设置文件无效。请打开“设置”进行检查。
    .settings = settings.json 无效，因此 Ibis 正在使用你上次有效的设置。

-proposal-ask-again = 请让提出此更改的应用重新提议。
reason-unknown-style = 找不到所选样式。请在“设置”›“引用”中添加其 .csl 文件，或选择其他样式。
reason-unknown-output = 没有该 ID 的输出。
reason-unknown-locale = 该引用语言不可用。
reason-duplicate-key = 文献库中有多个条目使用此引用键，因此 Ibis 会全部跳过。请为每个条目设置唯一的键。
reason-damaged-entry = 文献库中有使用此引用键的条目，但 Ibis 无法读取，因此跳过了该条目。
    .app = 请在文献库中修复该条目。
reason-ambiguous-key = 有多条参考文献使用此引用键。
    .app = 请在文献库中为每条参考文献设置唯一的键。
reason-missing-key = 此参考文献没有引用键。
    .app = 请选择一种引用样式。
reason-reference-gone = 此参考文献已不在你的文献库中。
    .app = 如需引用，请重新添加。
reason-missing-file = 文献库文件已被移动、重命名或删除。
    .app = 请找到文献库文件。
reason-file-read-timeout = 文献库文件未能及时读取完毕。
reason-online-only-file = 文件仅存储在云端。
    .app = 请将其下载到这台电脑，然后重试。
reason-file-changing = 文献库文件仍在保存中。
    .app = 保存完成后请重试。
reason-pdf-changed = 此 PDF 在打开后已更改，因此 Ibis 未保存或复制任何内容。请关闭后重新打开。
reason-project-name = 已有项目使用此名称，或者名称为空或过长。请换一个名称。
reason-file-permission = Ibis 无权打开文献库文件。
    .app = 请检查文件权限，然后重试。
reason-link-refused = Ibis 无法使用此链接指向的内容。
    .app = 请选择文件本身。
reason-app-missing = 找不到 Ibis 应用。
reason-not-ibis = 指定为 Ibis 应用的程序不是 Ibis。
reason-no-answer = Ibis 应用已启动，但没有响应。
reason-not-taken = 未插入。应用没有响应。
reason-online-actions-off = 在线操作已关闭。请在“设置”›“{ settings-libraries }”中打开“{ settings-online-actions }”。
reason-online-service-off = 此操作所需的在线服务已关闭。请在“设置”›“{ settings-libraries }”›“{ settings-online-services }”中将其打开。
reason-lab-catalogue-missing = 请先设置实验室目录。在终端中运行 ibis settings set lab_catalogue，后接包含 name、standard 和 address 的 JSON 对象。
reason-unpaywall-email-missing = Unpaywall 需要你的电子邮件地址。请在“设置”›“{ settings-libraries }”›“{ settings-online-services }”中添加。
reason-online-service = 在线服务无法响应。请稍后重试。
reason-online-offline = Ibis 无法连接到互联网。请检查网络连接，然后重试。
reason-online-limited = 在线服务要求 Ibis 放慢请求速度。请等待一分钟后重试。
reason-online-doi-registry = Ibis 不支持此 DOI 注册机构。请尝试按标题搜索。
reason-online-not-found = Ibis 找不到与该查询对应的参考文献。
reason-online-input = 请输入公开网址、受支持的标识符或法律引注、标题、搜索短语，或者一条 BibTeX、RIS 或 CSL-JSON 参考文献。
reason-online-path = 这看起来像文件路径，而 Ibis 绝不会将路径发送到网上。如果这是标题，请去掉其中的斜杠或反斜杠。
reason-online-pdf = Ibis 无法读取此本地 PDF。请确认它已下载且可以打开。
reason-online-zotero = Zotero 无法保存该参考文献。请打开 Zotero 后重试。
reason-ai-adding-disabled = 在 Ibis 设置中，此 AI 应用的“添加参考文献”已关闭。
reason-addition-duplicate = 匹配的参考文献已在文献库中，或正在等待确认。
reason-addition-changed = 在 Ibis 完成之前，参考文献或文献库已发生变化。
reason-zotero-add-authorization = Ibis 没有向 Zotero 添加参考文献的权限。请打开 Zotero 10，重试并选择“始终允许”。
reason-online-bib = Ibis 无法更改该 BibTeX 文件。请选择一个可写的 .bib 文件，并确认该条目没有变化。
reason-settings-read-timeout = 读取 Ibis 应用的文献库设置超时。
reason-shortcuts-permission = 快捷指令无法使用此文献库或参考文献。请在 Ibis 的“设置”›“{ settings-libraries }”中，为该文献库打开快捷指令。
reason-no-library-chosen = 这台电脑上的 Ibis 尚未选择文献库。
    .app = 请选择文献库。
reason-zotero-update-needed = 请更新到 Zotero 10，以便在 Ibis 中使用你的文献库。
reason-zotero-sharing-off = Zotero 已打开，但没有与其他应用共享你的文献库。
reason-zotero-profile-needed = Zotero 已关闭，Ibis 需要知道应读取哪个配置文件。
    .app = 请打开 Zotero，或选择一个配置文件。
reason-zotero-needs-opening = Zotero 关闭时无法读取你的 Zotero 文献库。
reason-zotero-not-found = 这台电脑上没有找到 Zotero 文献库。
reason-zotero-no-space = 可用空间不足，无法在 Zotero 关闭时读取它。
    .app = 请释放一些空间，或打开 Zotero。
reason-zotero-reference-needed = 请从 Zotero 文献库中选择一条参考文献。
reason-zotero-pdf-missing = Ibis 找不到此参考文献的 PDF。
reason-zotero-pdf-choice-needed = 此参考文献有多个 PDF。请按附件键选择一个。
reason-csv-template = 此 CSV 文件的第一行与 Ibis 的模板不符：必须包含类型列和标题列，且只能包含模板列出的列。
    .app = 请重命名第一行中的列；Ibis 兼容性指南中的 CSV 模板列出了这些列。
reason-library-cut-short = 在 Ibis 已读取的内容中没有使用此键的参考文献，但文献库太大，无法完整读取（Ibis 最多读取 200,000 个条目），因此该键可能位于未读取的部分。
    .app = 请将文献库拆分为较小的文件。
reason-unknown-format = 此文件的格式 Ibis 无法读取：{ -library-formats }。
    .app = 请选择其他文件。
reason-duplicate-record = 随请求发送的两条记录 ID 相同（1 和 "1" 视为相同），因此 Ibis 无法判断指的是哪一条。
reason-rejected-record = 随请求发送的一条记录不是有效的 CSL-JSON，因此 Ibis 不会引用任何记录，以免将其遗漏。
reason-no-attachment-text = Ibis 无法读取此附件的文本：Zotero 尚未为其建立索引，它是一个链接，或其文件缺失、损坏或无法读取。
reason-no-pdf-text = 此 PDF 没有可搜索的文本；它可能是需要 OCR 的扫描件。
reason-pdf-indexing = Ibis 正在准备此 PDF 的文本。请查看 PDF 索引状态，然后重新打开附件。
reason-import-format = 请选择 BibTeX、RIS 或 EndNote XML 文件。
reason-no-such-pages = 此附件没有这些页面的文本，或者不知道其页码从何处开始。
reason-quote-not-found = 在同一 PDF 页面上找不到这些文字。请检查措辞，或在 PDF 中搜索更短的短语。
reason-quote-needs-pdf = 请选择要引用的 PDF 附件。
reason-quote-multiple-pages = 这些文字出现在多个 PDF 页面上。请选择一个 PDF 页面，或提供更长的引文。
reason-page-images-unavailable = Ibis 无法在此处绘制 PDF 页面。在 Mac 或 Windows 上，请安装 Ibis 应用；在 Linux 上，请安装 Poppler。
reason-destination-exists = 该位置已有同名项目。请选择其他名称或位置；Ibis 绝不会替换它。
reason-destination-changed = 有人更改了此文件，或它由较早版本的 Ibis 写入，因此 Ibis 未作改动。请移动该文件或选择其他名称。
reason-destination-unwritable = Ibis 无法写入该位置。请选择一个已存在、你可以写入且磁盘仍有空间的文件夹。
reason-document-citations = Ibis 无法读取并解析所有引用键。请对稿件运行 ibis check 查看详情。
reason-no-document-citations = Ibis 没有找到带键的引用标记。请在 Markdown 或 Quarto 中添加引用，例如 [@key, p. 12]，或列出要共享的键。
reason-source-not-found = Ibis 无法启动该名称的来源适配器。
reason-source-manager-closed = 文献管理器未打开，而此来源只能在它打开时读取。
reason-source-library-needed = 文献管理器打开了多个文献库，Ibis 需要知道应读取哪一个。
reason-source-library-not-found = 文献管理器打开的文献库中没有该名称。
reason-source-permission = 操作系统不允许 Ibis 向文献管理器请求其文献库。
reason-source-failed = 来源适配器没有读取文献库：它无法读取、已停止、耗时过长，或者其响应方式 Ibis 不接受。
reason-strict-citation = 严格模式要求引用完整，没有信息丢失或来源问题。
    .app = 请检查来源和引用选项，然后重试。
refusal-proposal-unreadable = 无法读取此提议的文件。
    .app = { -proposal-ask-again }
refusal-store-unreadable = Ibis 无法读取提议文件夹。请确认 Ibis 可以读取它，然后重试。
refusal-not-saved = 无法将提议保存在 Ibis 设置旁边。请确认 Ibis 可以写入该位置，然后重试。
refusal-too-many = 已有 { $count } 个提议在等待。
    .app = 请确认或拒绝一个等待中的添加以腾出空间。
refusal-too-large = 一个提议最多为 { $kib } KiB。
refusal-decided = 此提议已被应用或拒绝。
refusal-cancelled = { home-cancelled }
refusal-invalid = 此提议中的某个字段无法使用。
refusal-invalid-field = 提议中不能使用 `{ $field }`。
refusal-no-target = 请选择要添加到的文献库。
refusal-unknown-library = 指定的文献库未打开。
refusal-unknown-reference = 该参考文献不在已打开的文献库中；请重新搜索。
refusal-library-kind = 请选择 BibTeX 或 Zotero 文献库来添加参考文献。
    .app = 请为新参考文献选择 BibTeX 或 Zotero 文献库。
refusal-already-in-library = { reason-addition-duplicate }
refusal-not-open = 该文献库未在 Ibis 中打开。
    .app = 请在 Ibis 中打开提议所指的文献库，然后重试。
refusal-changed = { reason-addition-changed }
refusal-folder-changed = Ibis 保存 PDF 时，PDF 文件夹或其参考文献发生了变化。请重新运行命令。
refusal-key-taken = 另一个条目现在使用了此引用键；没有写入任何内容。
refusal-damaged = 文件中有条目无法读取，因此 Ibis 不会改动该文件。
    .app = 请检查文献库中是否有格式错误的条目。
refusal-string-conflict = 两个文件对同一个 @string 的定义不同，因此 Ibis 不会合并它们。
    .app = 请让两个定义保持一致，然后再次合并。
refusal-repeated = 文件中有两个条目使用此引用键。
    .app = 请在文献库文件中为每个条目设置唯一的键。
refusal-unreadable = 无法将文献库文件作为文本读取。
    .app = 请确认文献库文件仍在原处且可读取。
refusal-backup-failed = 无法写入文件备份；没有做任何更改。
    .app = 请确认 Ibis 可以写入其设置文件夹且磁盘有可用空间，然后重试。
refusal-not-written = 无法写入文件；没有做任何更改。
    .app = 请确认文献库文件可写且磁盘有可用空间，然后重试。
refusal-not-put-back = 文献库文件没有更改，但这些 PDF 的名称与文献库中的不再一致：{ $files }
    .app = 请关闭正在打开它们的应用并重新启动 Ibis，或自行重命名。
refusal-not-downloaded = 没有一个免费 PDF 能下载；没有做任何更改。
    .app = 有些网站只在网页上显示 PDF。请打开文献的链接自行保存。
refusal-adding-disabled = { reason-ai-adding-disabled }
refusal-zotero-authorization = { reason-zotero-add-authorization }
refusal-zotero-write = { reason-online-zotero }
refusal-lookup-off = 在线操作已关闭，因此 Ibis 无法查询此标识符。
    .app = 请在“设置”›“{ settings-libraries }”中打开“在线操作”，或提供标题。
refusal-lookup-not-found = 没有与此标识符匹配的目录记录。
refusal-lookup-unavailable = { reason-online-service }
refusal-zotero-read-only = 此 Zotero 群组对你是只读的。请选择“我的文库”或你可以编辑的群组。
refusal-link-moved = 所选文件已移动，或现在需通过链接访问，因此未写入任何内容。
    .app = 请重新选择该文件。如果它属于某个项目，请在“设置”›“{ settings-projects }”中重新选择。
refusal-kept-by-better-bibtex = Better BibTeX 会根据 Zotero 重写此文件，因此 Ibis 不会更改它。
    .app = 请在 Zotero 中进行更改，或选择只由 Ibis 写入的 .bib 文件。
cause-not-closed = 它没有闭合
cause-no-key = 它没有引用键
cause-missing-value = 某个字段没有值
    .field = { $field } 没有值
cause-unbalanced = 某个字段的括号或引号不成对
    .field = { $field } 中的括号或引号不成对
cause-unexpected-text = 应为字段的位置有文本
    .field = { $field } 包含 Ibis 无法读取的文本
cause-unknown-type = 它的类型 Ibis 不认识
cause-conflicting = 它有重复或冲突的字段值
    .field = { $field } 出现了不止一次
cause-wrong-cells = 它的单元格数与第一行不同
cause-missing-field = 某个必填字段为空
    .field = { $field } 为空
cause-no-start = 它的字段出现在任何 TY 行之前
cause-string-definition = 无法读取某个 @string 定义
cause-unreadable = 无法读取它
cause-abbreviation = 某个字段使用了未定义或无法展开的缩写
    .field = { $field } 使用了未定义或无法展开的缩写
cause-date = 某个日期无法完整读取
    .field = 无法将 { $field } 完整读取为日期
cause-names = 无法读取某个姓名列表
    .field = 无法读取 { $field } 中的姓名
cause-role = 某个角色在 CSL 中没有对应项，因此这些姓名计为贡献者
    .field = { $field } 在 CSL 中没有对应项，因此这些姓名计为贡献者
cause-link = 某个链接是私有的或不是网址，因此已省略
    .field = { $field } 是私有的或不是网址，因此已省略
cause-inheritance = 某个交叉引用缺失或形成循环
    .field = { $field } 指向的条目缺失或形成循环
cause-inheritance-limit = Ibis 已达到读取关联条目的上限
    .field = { $field } 达到了 Ibis 读取关联条目的上限
cause-too-large = 某个字段太大，无法读取
    .field = { $field } 太大，无法读取
cause-identifier = 某个标识符无效
    .field = { $field } 不是有效的标识符
cause-language = 它的语言 Ibis 无法识别
    .field = { $field } 指定的语言 Ibis 无法识别
cause-tex-command = 它使用了 Ibis 无法理解的 TeX 命令，已按原样保留
cause-unknown-field = 某个字段不属于该格式，因此已省略
    .field = { $field } 不是该格式的字段，因此已省略
cause-value = 某个值无法按原样读取
    .field = 无法按原样读取 { $field }

## Shortcuts and Siri

intent-authors = 作者
intent-year = 年份
intent-phrase-open = 打开 { $applicationName } 选取器
intent-phrase-search = 搜索 { $applicationName } 参考文献

## The picker

picker-attachment-read = 阅读
picker-reading-title = 阅读视图
picker-reading-text-only = 仅显示文本。打开原文件可查看版式、图片和省略的内容。
picker-reading-position = 第 { $part } 部分，共 { $count } 部分
picker-reading-previous = 上一部分
picker-reading-next = 下一部分
picker-reading-open = 打开原文件
picker-reading-changed = 此文件已移动或更改。请从“附件”中重新选择。
picker-reading-empty = Ibis 在此文件中未找到文本。
picker-reading-too-large = 此文件过大，无法在此处阅读。
picker-reading-unavailable = Ibis 无法读取此文件中的文本。
picker-search-label = 搜索参考文献
picker-first-return = 按 Return 引用，按 Shift+Return 再添加一条
picker-first-enter = 按 Enter 引用，按 Shift+Enter 再添加一条
picker-chosen-count = 已选择 { $count } 项
picker-result-count = { $count ->
   *[other] { $count } 个结果
}
picker-native-reference-count = 已选择 { $count } 项
picker-native-resumed-minutes = { $count ->
   *[other] 从上次离开的地方继续，{ $count } 分钟前
}
picker-bar-paste = 粘贴到 { $app }
picker-copied = 已拷贝
picker-clear-search = 清除搜索
picker-commands = 命令
picker-cited-heading = 本文档中的引文
picker-cited-now = 刚刚
picker-cited-works =
    { $count ->
       *[other] { $title }，以及另外 { $count } 篇
    }
picker-cited-minutes =
    { $count ->
       *[other] { $count } 分钟前
    }
picker-cited-hours =
    { $count ->
       *[other] { $count } 小时前
    }
picker-cited-days =
    { $count ->
       *[other] { $count } 天前
    }
picker-best-matches = 最佳匹配
picker-closest-matches = 最接近的匹配
picker-references = 参考文献
picker-undo = 撤销
picker-native-open = 打开 Ibis
picker-native-quit = 退出 Ibis
picker-native-panel = Ibis，引用选取器
picker-native-settings-paste-access = 粘贴权限
picker-native-settings-give-back = 粘贴后恢复剪贴板
picker-native-settings-give-back-description = 粘贴一秒后，{ $platform ->
        [macos] 如果 macOS 允许 Ibis 无需询问即可读取剪贴板，
       *[other] {""}
    }Ibis 会恢复你之前拷贝的内容。密码、应用标记为私密的拷贝以及在 Ibis 中拷贝的文本不会被恢复。读取粘贴内容较慢的应用可能会得到你之前拷贝的内容。
picker-native-settings-give-back-words = 剪贴板 恢复 之前 历史 管理器
picker-native-settings-library-description = 选择 Ibis 搜索的文献库。
picker-native-edit-menu = 编辑
picker-native-redo = 重做
picker-native-cut = 剪切
picker-native-copy = 拷贝
picker-native-paste = 粘贴
picker-native-select-all = 全选
picker-native-login-item-remove = 移除登录项
picker-native-window-menu = 窗口
picker-native-close-window = 关闭窗口
picker-native-help-menu = 帮助
picker-native-shortcut-needs-modifier =
    { $platform ->
        [windows] 请包含 Ctrl 或 Alt。仅 Shift 不够。
       *[other] 请包含 Control、Option 或 Command。仅 Shift 不够。
    }
picker-native-copy-diagnostics = 拷贝诊断信息
picker-native-diagnostics-copied = 已拷贝诊断信息。其中不含标题、键或文件路径。
picker-native-settings-give-back-line = 粘贴一秒后恢复你之前拷贝的内容。
picker-key-origin = { $key } · { $sources }
picker-checked-documents = 引用此条目的已检查文档
picker-order-kept = 保持你的顺序
picker-open-zotero = 打开 Zotero
picker-apply = 应用
picker-tip-page = 下次可按 { $key } 编辑页码。
picker-tip-add = 下次可按 { $key } 添加参考文献。
picker-tip-actions = 下次可按 { $key } 打开“{ -commands-name }”。
picker-tip-card-commands = 输入要执行的操作，例如“设置”。命令会显示在参考文献下方。
picker-tip-card-peek = “速览”会在选取器旁显示参考文献的详细信息和 PDF。
picker-tip-card-details = 点按引用可添加页码或前后文字。
picker-tip-card-lookup = 粘贴 DOI 或链接即可添加你还没有的参考文献。
picker-tip-card-drag = 将引用旁的鸟喙拖入你的文稿。
picker-tip-card-bibliography = “命令”中的“拷贝参考文献表”会拷贝参考文献列表。
picker-tip-card-verify = “{ verify-command }”会对照你的文献库检查拷贝的引用。
picker-tip-card-fields = 输入 a:Vale 或 y:2021 可只搜索一位作者或一个年份。
picker-key-formats = 键格式
picker-formatted-styles = 引用样式
picker-format-active-project = 项目 · { $name }
picker-share-formats = 共享参考文献
picker-formats-more = 更多
picker-format-remembered = 已为 { $app } 记住。
picker-format-suggested = 为 { $app } 建议。
picker-format-held = { $format } 仅用于本次粘贴。
picker-pick-heading-default = 默认格式
picker-citation-details = 引用详细信息
picker-details = 详细信息
picker-dismiss = 关闭
picker-details-add = 添加参考文献
picker-search-results = 搜索结果
picker-results = 结果
picker-native-read-date = 阅读于 { $date }
picker-add-named = 将 { $name } 添加到引用
picker-remove-named = 从引用中移除 { $name }
picker-pasted-list = 已粘贴的列表
picker-bar-send = 发送到编辑器
picker-bar-several = { $count ->
   *[other] { $action }：{ $count } 条参考文献
}
picker-closest-match = 最接近的匹配
picker-clue = “{ $clue }”
picker-clue-list = { $before }、{ $clue }
picker-clues-matched = 匹配{ $clues }
picker-clues-missing = 缺少{ $clues }
picker-spelling-match = 拼写匹配
picker-no-matches = 没有匹配的参考文献
picker-no-matches-for = 没有与“{ $query }”匹配的结果
picker-no-matches-in-library = “{ $name }”中没有匹配项。请在线查询，或减少搜索词。
picker-no-matches-sends = “{ $name }”中没有匹配项。{ picker-online-sends }
picker-use-style-order = 使用样式顺序
picker-keep-my-order = 保持我的顺序
picker-keep-open = 保持窗口打开
picker-change-format = 更改格式…
picker-library-region = 文献库
picker-reload-library = 重新载入文献库
picker-try-again = 重试
picker-choose-library-menu = 选择文献库…
picker-format-label = 引用格式
picker-group-library = 群组 { $id }
picker-project-undo = 撤销对 { $project } 的参考文献追加
picker-project-undone = 已恢复 { $project } 的参考文献。
picker-project-missing =
    { $count ->
        [0] “{ $title }”尚未加入 { $project } 的参考文献。
       *[other] “{ $title }”和另外 { $count } 条文献尚未加入 { $project } 的参考文献。
    }
picker-project-unconfirmed =
    { $count ->
        [0] Ibis 无法确认引用是否已插入，因此没有将“{ $title }”加入 { $project } 的参考文献。
       *[other] Ibis 无法确认引用是否已插入，因此没有将“{ $title }”和另外 { $count } 条文献加入 { $project } 的参考文献。
    }
picker-project-added =
    { $count ->
        [0] 已将“{ $title }”加入 { $project } 的参考文献。
       *[other] 已将“{ $title }”和另外 { $count } 条文献加入 { $project } 的参考文献。
    }
picker-project-clash = 在 { $project } 的参考文献文件 { $file } 中，正文里的 { $key } 现在指的是“{ $other }”，而不是“{ $title }”。没有添加任何内容。请为“{ $title }”设置另一个引用键，然后替换正文中的引用。
picker-project-unreadable = Ibis 无法读取 { $file }。请确认它仍在原处且可读取。
picker-project-unwritable = Ibis 无法写入 { $file }。请确认该文件可写且磁盘有可用空间。
picker-project-moved =
    { $count ->
        [0] 引用“{ $title }”之后，{ $project } 已不再使用原来的参考文献文件，因此没有添加。
       *[other] 引用“{ $title }”和另外 { $count } 条文献之后，{ $project } 已不再使用原来的参考文献文件，因此没有添加。
    }
picker-editor-waiting = 正在以 { $format } 为你的编辑器引用。按 Esc 取消。
picker-delivery-editor = 编辑器
picker-open-library = 打开文献库
picker-matched-in =
    { $field ->
        [author] 在作者中匹配
        [doi] 在 DOI 中匹配
        [keyword] 在关键词中匹配
        [container] 在期刊或书籍中匹配
        [abstract] 在摘要中匹配
        [identifier] 在标识符或网址中匹配
        [publisher] 在出版者中匹配
        [collection] 在分类中匹配
        [type] 在参考文献类型中匹配
        [note] 在笔记中匹配
        [attachment] 在附件中匹配
        [citekey] 在引用键中匹配
        [year] 在年份中匹配
       *[other] 在 { $field } 中匹配
    }
picker-matched-highlight =
    { $found ->
        [no-page] 在高亮中匹配
        [one-page] 高亮，第 { $pages } 页
       *[pages] 高亮，第 { $pages } 页
    }
picker-sentence-place =
    { $field ->
        [abstract] 摘要中
        [note] 笔记中
        [highlight] 高亮
        [page] 高亮，第 { $page } 页
       *[attachment] PDF 中
    }
picker-add-page = 添加页码
picker-add-page-description = 为此引用添加页码
picker-recent-heading =
    { $state ->
        [cited] 最近在此引用
       *[added] 最近添加
    }
picker-paste-refusal =
    { $reason ->
        [paste-off] “设置”中已关闭粘贴。
        [unsupported-system] 此处无法自动粘贴。
        [no-target] 没有可粘贴的应用。
        [copy-only] 此应用已设为“仅拷贝”。
        [nonstandard-shortcut] 请使用此应用自己的粘贴命令。
        [target-changed] 目标应用或窗口已更改。
        [clipboard-changed] { picker-delivery-clipboard-changed }
        [paste-expired] 粘贴已过期。
        [no-permission] Ibis 需要你的许可才能粘贴。
        [accessibility-required] Ibis 需要辅助功能权限才能安全粘贴。
        [terminal] 粘贴到终端需由你自己完成。
        [remote-desktop] 粘贴到远程桌面需由你自己完成。
        [virtual-machine] 粘贴到虚拟机需由你自己完成。
        [secure-field] Ibis 不会粘贴到密码字段。
        [secure-input] “安全键盘输入”已打开。
        [elevated-app] { $named ->
            [yes] { $app } 以管理员身份运行。
           *[no] 该应用以管理员身份运行。
        }
        [selection-not-shown] Ibis 只替换它向你显示过的文本。
        [citation-not-selected] Ibis 只在引用被选中时替换它。
        [prior-paste] { picker-delivery-prior-paste }
       *[paste-unavailable] Ibis 无法确认文本会粘贴到哪里。
    }
picker-delivery-copied =
    { $reason ->
        [explicit-copy] 已拷贝。按 { $key } 粘贴。
        [clipboard-changed] { picker-paste-refusal }
        [nonstandard-shortcut] 已拷贝。{ picker-paste-refusal }
        [terminal] 已拷贝。请使用终端的粘贴命令。
        [citation-not-selected] 已拷贝。请选中旧引用，然后按 { $key }。
        [elevated-app] { $named ->
            [yes] 已拷贝。{ $app } 以管理员身份运行。请在其中按 { $key }。
           *[no] 已拷贝。该应用以管理员身份运行。按 { $key } 粘贴。
        }
        [prior-paste] 已拷贝。{ picker-paste-refusal }{ picker-delivery-check }
       *[refused] 已拷贝。{ picker-paste-refusal }按 { $key } 粘贴。
    }
picker-delivery-paste-sent =
    { $named ->
        [yes] 已向 { $app } 发送粘贴。
       *[no] { picker-delivery-paste-sent-generic }
    }
picker-delivery-paste-sent-generic = 已发送粘贴。
picker-delivery-clipboard-changed = 剪贴板已更改。请重新拷贝引用。
picker-delivery-prior-paste = 可能已经发送过一次粘贴。
picker-delivery-check =
    { $named ->
        [yes] 请检查 { $app }，仅当引用缺失时再在其中按 { $key }。
       *[no] 请检查你的文稿，仅当引用缺失时再按 { $key }。
    }
picker-delivery-uncertain =
    { $reason ->
        [ctrl-held] { picker-delivery-ctrl-held }
        [v-held] { picker-delivery-v-held }
        [ctrl-and-v-held] { picker-delivery-ctrl-and-v-held }
        [word-field] { picker-word-field-unconfirmed }
        [no-answer] { picker-delivery-no-answer }
       *[partial-input] Ibis 未能完成发送粘贴。{ picker-delivery-check }
    }
picker-delivery-sent-copy-failed = 已在应用中插入引用。Ibis 未能拷贝引用。
picker-delivery-app-unconfirmed-copy-failed = 已发送引用。请检查文稿。Ibis 未能拷贝引用。
picker-delivery-app-unconfirmed-generic = 已发送引用。重试前请检查文稿。
picker-delivery-app-confirmed-generic = 已在应用中插入引用。
picker-delivery-partial-input = Ibis 未能完成粘贴。重试前请检查文稿。
picker-delivery-no-answer = Ibis 无法确定引用是否已插入。请检查文稿。
picker-delivery-ctrl-held = Ibis 已发送粘贴。请先按下并松开 Ctrl 再输入。
picker-delivery-v-held = Ibis 已发送粘贴。请按下并松开 V，然后删除输入的 v。
picker-delivery-ctrl-and-v-held = Ibis 已发送粘贴。请按下并松开 Ctrl，再按下并松开 V，然后删除输入的 v。
picker-delivery-write-failed = 剪贴板未接受该引用。请重试。
picker-delivery-not-taken = 未插入。{ $app } 没有响应。引用仍在选取器中。
picker-delivery-waiting = 正在等待 { $app }…
picker-word-inserted = 已在 Word 中插入可编辑的引用。
picker-word-insert-failed = 未插入。Word 无法添加此引用。引用仍在选取器中。
picker-damaged-kept = 无法读取第 { $position } 条引文“{ $text }”，已保留原文，请在刷新前检查。
picker-insert-unknown = Ibis 无法确认是否已插入，请在重试前检查文稿。
picker-writer-damaged = Ibis 无法读取第 { $position } 条引文“{ $text }”，请在 Writer 中修复后重试。
picker-damaged-citation = Ibis 无法读取第 { $position } 条引文“{ $text }”，请在 Word 窗格中用“替换”修复后重试。
picker-word-refused =
    { $reason ->
        [automation] 未插入。macOS 尚未允许 Ibis 控制 Word。请在“隐私与安全性”›“自动化”中，打开 Ibis 下的 Microsoft Word。
        [not-in-front] 未插入。Word 已不在最前面。请点按文稿，然后重试。
        [no-answer] 未插入。Word 没有响应。请稍等片刻，然后重试。
        [no-document] 未插入。Word 中没有打开的文稿。
        [changed] 未插入。Ibis 处理期间文稿发生了更改。请重试。
        [selection] 未插入。Ibis 无法在此处添加引用。请点按正文，然后重试。
        [protected] 未插入。此文稿受保护或为只读。请在 Word 中允许编辑，然后重试。
        [zotero] 未插入。此文稿中的引用由 Zotero 管理。要切换到 Ibis，请制作文稿副本，并在副本中选择“更新引用”。你的引用仍在选取器中。
        [unreadable] 未插入。Ibis 无法读取此文稿中已有的引用。
        [reference] 未插入。Ibis 在你的文献库中找不到某条参考文献。
        [another-work] 未插入。{ word-pane-refusal-another-work }
        [citation] 未插入。文稿的引用样式无法格式化此引用。
        [locator] 未插入。文稿的引用样式无法显示你输入的页码或章节。
        [style] 未插入。 请在“设置”›“引用”中添加 .csl 文件，或选择其他样式。
        [too-large] 未插入。{ word-pane-refusal-too-large }
       *[failed] { picker-word-insert-failed }
    }
picker-word-inserted-edited =
    { picker-word-inserted }{ $count ->
       *[other] 另有 { $count } 条引用保留了你修改的文本。
    }
picker-word-field-unconfirmed = Word 未确认插入。重试前请检查引用是否已在文稿中。
picker-format-suggestion = 在你选择格式之前使用建议格式。
picker-native-cite = 引用…
picker-native-review-additions = 审阅…
picker-online-lookup = 在线查询
picker-online-enable-lookup = 打开并查询
picker-online-confirm-lookup = 要打开“在线操作”来添加参考文献吗？在线查询会发送你提交的标识符、网址或搜索文本。粘贴的法律引注由 Ibis 在本设备上读取。
picker-online-sends = 在线查询会将“{ $query }”发送到 { $to }。
picker-online-confirm-sends = 要打开“在线操作”来添加参考文献吗？这次查询会将“{ $query }”发送到 { $to }。
picker-online-confirm-pdf = 要在线查询 { $query } 吗？Ibis 会将 PDF 中的标识符发送到 { $to }。
picker-online-longer = { $start }…（另有 { $count } 个字符）
picker-online-save-to-stage = 保存此参考文献，即可将其添加到草稿。
picker-flag-unfinished = 未完成的参考文献
picker-flag-needs-title = 请填写这条参考文献的标题。
picker-flag-retracted = 已撤稿
picker-flag-withdrawn = 已撤回
picker-flag-partial = 部分撤稿
picker-flag-concern = 编辑部关切声明
picker-flag-corrected = 已更正
picker-flag-update-line = Crossref 列出了关于此作品的一则通知。引用前请先阅读。
picker-flag-dead-link = 链接失效
picker-flag-dead-link-line = 上次检查时此链接已失效。
picker-flag-archived-line = 上次检查时此链接已失效。有可用的存档副本。
picker-flag-open-notice = 打开通知
picker-flag-open-doi = 打开 DOI
picker-flag-open-archive = 打开存档副本
picker-online-retraction = 检查撤稿或更正
picker-online-dead-link = 检查链接
picker-online-archive = 查找 Wayback 快照
picker-online-save = 请求公开的 Wayback 快照
picker-online-bibtex = 保存到 BibTeX
picker-online-zotero = 保存到 Zotero
picker-online-undo = 撤销添加
picker-online-copy = 拷贝在线结果
picker-online-open-pdf = 打开免费 PDF
picker-online-choose-bibtex = 选择 .bib 文件…
picker-online-attachment = PDF
picker-online-confirm-save = 保存参考文献
picker-online-cancel-save = 取消
picker-online-cite-existing = 引用已有条目
picker-online-saved-bibtex = 参考文献已保存到 BibTeX。
picker-online-saved-zotero = 参考文献已保存到 Zotero。
picker-online-saved-pdf = 参考文献和 PDF 已保存到 Zotero。
picker-online-pdf-failed = 参考文献已保存到 Zotero。Zotero 未附加 PDF。
picker-online-undone = 已撤销添加。
picker-word-bibliography = 插入参考文献表
picker-word-refresh = 更新引用
picker-word-restyle = 更改文稿样式
picker-word-restyle-named = 将文稿样式改为 { $format }
picker-add-reference = 添加参考文献…
picker-cited-since-opening = 打开后引用的文献
picker-switch-library = 切换文献库…
picker-open-named-source = 打开 { $name }
picker-keys-navigation = 导航
picker-keys-search = 搜索
picker-keys-deliver = 粘贴与拷贝
picker-format-pin = 固定格式
picker-format-unpin = 取消固定格式
picker-format-remember-app = 设为此应用的默认格式
picker-format-options = 格式选项
picker-format-back-to-references = 返回参考文献
picker-native-app = Ibis
picker-native-reset-position = 重置选取器位置
picker-native-allow-paste = 允许粘贴…
picker-native-use-references = 使用这些文献
picker-native-check-document = 检查“{ $name }”…
picker-native-bibliography-copied = 已拷贝参考文献表。
picker-native-bibliography-saved = 已保存参考文献表。
picker-native-paste-copy-mode = Ibis 会拷贝引用。按 { general-paste-key } 粘贴。
picker-native-open-library = 打开文献库
picker-native-shortcut-unavailable = Ibis 快捷键不可用。
picker-native-shortcut-not-saved = Ibis 无法确认快捷键已保存。
picker-native-start-over = 重新开始
picker-native-resumed-now = 从上次离开的地方继续，刚刚
picker-native-format = 格式
picker-native-cite-highlight = 引用此页
picker-missing-style = 样式缺失
picker-native-format-value = 格式，{ $format }
picker-native-search-hint = 可按文献库中的任何内容搜索。
picker-native-resumed-other-app = 你的草稿在另一个应用中打开。
picker-citation-missing =
    { $count ->
       *[other] { $count } 篇论文不在打开的文献库中。
    }
picker-chosen-references = 已选参考文献
picker-keyboard-help = 键盘快捷键
picker-key-move = 移动高亮
picker-key-run-action = 运行命令
picker-key-next-control = 下一个控件
picker-key-previous-control = 上一个控件
picker-key-close = 清除搜索或关闭
picker-key-remove-last = 移除最后一条参考文献
picker-key-deliver-by-number = 按编号粘贴或拷贝
picker-key-move-token = 在标记之间移动
picker-reopen-last = 重复使用上一条引用
picker-row-menu = 参考文献操作
picker-row-files = 文件
picker-peek-named = 速览{ $name }
picker-format-current = 当前格式
picker-row-copy-doi = 拷贝 DOI
picker-row-copy-bibtex = 拷贝 BibTeX
picker-row-copy-link = 拷贝链接
picker-row-copy-at-timestamp = 拷贝从 { $time } 开始的链接
picker-row-copy-selection = 拷贝为 { $name }
picker-selection-unavailable = 未拷贝任何内容。请检查这条参考文献是否包含模板所需的字段。
picker-row-copy-ris = 拷贝 RIS
picker-row-copy-csl-json = 拷贝 CSL-JSON
picker-row-open-link = 打开链接
picker-row-open-at-timestamp = 从 { $time } 打开
picker-row-open-pdf = 打开 PDF
picker-row-open-pdf-in-zotero = 在 Zotero 中打开 PDF
picker-row-reveal-pdf = 在访达中显示 PDF
picker-row-reveal-pdf-windows = 在文件资源管理器中显示 PDF
picker-row-reveal-pdf-linux = 在文件夹中显示 PDF
picker-row-copy-pdf-path = 拷贝 PDF 路径
picker-row-save-pdf-copy = 将 PDF 存储为…
picker-row-pdf-copy-saved = 已存储 PDF 的副本。
picker-row-show-in-bibdesk = 在 BibDesk 中显示
picker-row-quick-look-pdf = 快速查看 PDF
picker-row-no-local-pdf = 此参考文献没有可预览的本地 PDF。
picker-row-no-local-pdf-open = 此参考文献没有可打开的本地 PDF。
picker-deliver-entry = 粘贴或拷贝参考文献条目
picker-tray-recent-citations = 最近的引用
picker-tray-recent-bibliography = 拷贝参考文献条目 · { $citation }
picker-tray-last-ai-request = 上次 AI 请求 { $time }
picker-command-palette = PowerToys 命令面板
picker-command-palette-help = 选择命令面板可在此电脑上搜索的文献库。搜索结果会显示标题、作者和年份。
picker-desktop-search-library = 在桌面搜索中显示 { $name } 的参考文献
picker-spotlight-library = 在聚焦中显示参考文献
picker-spotlight-named-library = 在聚焦中显示 { $name }
picker-spotlight-explanation = 聚焦可以在这台 Mac 上于 Ibis 之外找到这些标题。
picker-shortcuts-library = 允许快捷指令使用这些参考文献
picker-shortcuts-named-library = 允许快捷指令使用 { $name }
picker-shortcuts-explanation = 这台 Mac 上的快捷指令可以搜索、引用这些参考文献，并用它们进行检查。关闭后，任何快捷指令都无法使用它们。
picker-larger-picker = 更大的选取器
picker-sort = 结果排序
picker-sort-relevance = 相关性
picker-sort-year = 年份
picker-sort-date-added = 添加日期
picker-remove-filter = 移除 { $filter }
picker-copy-instead = 改为拷贝
picker-copy-entry = 拷贝参考文献条目
picker-preview-note = 注释
picker-native-choose-title = 选择文献库
picker-native-sample-intro = 在选择文献库之前，先在这里试一次引用。
picker-sample-card-title = 用示例参考文献试用 Ibis
picker-sample-card-line = 输入 { $words }，然后按 Enter。
picker-sample-card-line-mac = 输入 { $words }，然后按 Return 键。
picker-sample-card-more = 按 Enter 引用它，或输入 darwin 再添加一篇。
picker-sample-card-more-mac = 按 Return 键引用它，或输入 darwin 再添加一篇。
picker-use-own-library = 使用你自己的文献库…
picker-native-practice-confirm = 练习引用
picker-native-practice-result = 你的练习引用
picker-native-login-offer = 登录时打开 Ibis？
picker-native-login-offer-turn-on = 打开
picker-native-login-offer-not-now = 以后再说
picker-native-notice-restart = Ibis 更新已准备就绪。
picker-native-notice-restart-action = 重新启动以更新
picker-native-notice-crash = Ibis 上次意外退出。
picker-native-notice-crash-action = 拷贝报告
picker-native-notice-dismiss = 关闭通知
picker-native-focus-footer = 聚焦选取器底栏
local-key = 引用键
local-venue = 出版物
local-origin = 来源
picker-native-choose-hint = 它们仍保留在原来的位置。
picker-native-choose-to-search = 选择要搜索的文献库
picker-native-use-previous-zotero = 使用上一个 Nightly 版本的 Zotero
picker-native-previous-zotero-unreadable = Ibis 无法读取上一个 Nightly 版本的文献库设置。请选择要搜索的文献库。
picker-native-settings-read-failed = Ibis 无法读取你的设置。
picker-native-settings-replace-library = 替换文献库…
picker-native-settings-paste-ready = 已允许
picker-native-settings-paste-access-needed = 未允许 · Ibis 改为拷贝
picker-native-settings-paste-limited = 仅限所选 App · 在其他 App 中，Ibis 会拷贝引文
picker-native-library-loading = 正在打开 { $name }…
picker-native-library-loading-hint = 大型文献库首次打开可能需要一分钟。
picker-native-library-missing = 找不到 { $name }
picker-native-library-missing-hint = 它可能已被移动或重命名。
picker-library-gone = 文献库文件已被移动或删除。其中的文献仍可引用。
picker-zotero-closed = Zotero 已关闭，因此 Ibis 显示的是它打开时的参考文献。
picker-native-library-unreadable = 无法读取 { $name }
picker-native-locate-file = 查找文件…
picker-native-library-unreadable-detail = { $reason }。
picker-native-library-unreadable-hint = 请选择其他文献库文件，或连接 Zotero。
picker-native-zotero-sharing-off = 在 Zotero 中，打开“设置”›“高级”，并打开“允许此电脑上的其他应用程序与 Zotero 通信”。Ibis 每次打开时都会重试。
picker-native-select-reference = 请先选择一条参考文献。
picker-native-no-citation = 请选择要引用的参考文献。
picker-native-order-unavailable = 保持你的顺序需要添加两条参考文献并选择引用样式。
picker-native-nothing-to-undo = 没有可撤销的操作。
picker-native-nothing-to-redo = 没有可重做的操作。
picker-native-no-draft = 没有可重新开始的内容。
picker-native-no-missing-file = 没有需要查找的缺失文献库文件。
picker-native-text-limit = 选取器已达到文字大小上限。
picker-native-no-notice = 没有可处理的通知。
picker-native-no-search = 搜索已清空。
picker-native-citation-unavailable = Ibis 无法准备此引用。请检查所选参考文献和格式。
picker-native-find-library = 查找 { $name }…
picker-native-zotero = Zotero
picker-native-untitled = 无标题
picker-native-cited = 在引用中
picker-native-journal-article = 期刊文章
picker-native-other-reference = 参考文献
row-et-al = 等
picker-native-author-others = { $author } { row-et-al }
picker-token-two-authors = { $first } 和 { $last }
picker-native-unmatched-segment = 请为“{ $query }”选择一条参考文献。
picker-native-token = 引用：{ $citation }
picker-native-locator-type = 定位类型
picker-native-edit-page = 编辑页码或定位
picker-native-return = 返回
picker-native-open-source = 打开来源
picker-native-text-larger = 放大文字
picker-native-text-smaller = 缩小文字
picker-native-text-reset = 默认文字大小
picker-native-density = 行大小
picker-native-read-page-photo = 从照片读取书页
picker-native-photo-check = 核对建议的页码，或输入照片中的页码。校正识别出的文字，然后选中要引用的内容。
picker-native-photo-page = 印刷页码
picker-native-photo-copy = 复制所选文字和页码
picker-native-photo-invalid = 请输入一个页码，并选中要复制的文字。
picker-native-photo-unreadable = Ibis 无法读取此页。请选择仅含一页内容的清晰 JPEG 或 PNG 图片。
picker-native-photo-reader = 要从照片读取书页，请安装 Tesseract（tesseract-ocr 软件包）及其英语语言数据。
picker-native-photo-language = 请在 Windows 设置中安装适用于你所用语言的文字识别功能，然后重试。
picker-native-photo-prefix = p.
picker-native-search-from-screen = 从屏幕搜索
picker-native-snip-no-text = 该区域中没有找到文本。
picker-native-ocr-language = 请在 Windows 设置中安装适用于你的语言的文字识别功能，或手动输入搜索词。
picker-native-ocr-unavailable = Windows 无法识别此图片。请手动输入搜索词。
picker-native-suggest-clipboard = 从剪贴板查找文献
picker-native-snip-unavailable = Windows 无法打开截图工具。请用 Print Screen 拷贝屏幕截图，然后选择“使用已拷贝的屏幕截图”。
picker-native-screen-recording-required = 若要框选区域，请在“系统设置”中允许 Ibis 进行屏幕录制。你也可以按 Control-Shift-Command-4 拷贝屏幕截图，然后再次选择“从屏幕搜索”并选择“使用已拷贝的屏幕截图”。
picker-allow-screen-recording = 打开屏幕录制设置
picker-use-copied-screenshot = 使用已拷贝的屏幕截图
picker-native-screen-recording-restart = 在“屏幕录制”中打开 Ibis 后，请重新启动 Ibis，以便 macOS 允许它查看屏幕。
picker-native-restart-ibis = 重新启动 Ibis
picker-allow-automation = 打开自动化设置
picker-allow-file-access = 打开文件与文件夹设置
picker-settings-unreadable = Ibis 无法读取其设置文件
picker-settings-unreadable-hint = 请打开“设置”查看问题或进行重置。你的文献库没有变化。
picker-native-copied-screenshot = 来自你拷贝的屏幕截图。
picker-native-reading-screen-text = 正在读取…
picker-allow-paste = 打开粘贴…
picker-native-secure-input-shortcut = “安全键盘输入”已打开。快捷键可能不可用。
picker-native-access-title = 允许 { $app } 粘贴
picker-native-access-why = { $app } 需要辅助功能权限，才能在你来自的应用中按 ⌘V。它绝不会读取你输入的内容。
picker-native-access-override = { $app } 会检查当前窗口并按下 ⌘V。请在“系统设置”中打开“隐私与安全性”→“覆盖系统与 App 保护”，查看它可以控制哪些 App。你也可以按 ⌘V 手动粘贴。
picker-native-access-readd = 如果 { $app } 已开启，请在列表中选中它，点按减号按钮（−），然后重新添加。
picker-native-move-earlier = 前移
picker-native-main-menu = 主菜单
picker-native-move-later = 后移
picker-native-read-locator = { $term } { $value }
picker-native-read-prefix = 前面是“{ $text }”
picker-native-read-more = { $count ->
   *[other] 然后还有 { $count } 条参考文献
}
picker-native-engine-disconnected = Ibis 引擎已停止。请重试。
picker-native-engine-invalid = Ibis 引擎发送了无效的响应。
picker-native-editor-delivery-unconfirmed = Ibis 无法确认编辑器是否已收到引文。
picker-native-engine-launch = Ibis 无法启动其本地引擎。
picker-native-engine-changed = 引用已更改。请检查后重试。
picker-native-request-failed = Ibis 无法完成此请求。请重试。
picker-native-before-example = 参见
picker-native-after-example = 着重号为引者所加
picker-native-form-narrative = 正文中的姓名
picker-native-copy-citation = 拷贝引用
picker-native-copy-key = 拷贝引用键
picker-native-window-share = 共享
picker-native-copy-references = 拷贝参考文献
picker-native-paste-reference-list = 粘贴参考文献列表
picker-native-copy-reference-list = 拷贝参考文献列表
picker-native-reference-list-detail = { $count ->
   *[other] 自 Ibis 打开以来你在 { $app } 中引用的 { $count } 条参考文献
}
picker-native-format-preview = 预览
picker-native-format-preview-unavailable = 无可用预览
picker-why-format = 为什么是这种格式？
picker-why-documents = 文稿
picker-why-keys = 引用键
picker-why-this-app = 此应用
picker-why-in-use = 正在使用
picker-why-alternative = 其他格式
picker-why-yours-label = 你用于{ $kind }的常用格式
picker-why-suggested-label = 建议格式
picker-why-project = { $project } 使用 { $format } 作为格式。
picker-why-remembered = Ibis 为 { $app } 记住了 { $format }。
picker-why-yours = { $format } 是你用于{ $kind }的常用格式。
picker-why-suggestion = 对于{ $kind }，Ibis 建议使用 { $format }。
picker-why-held = 你为此引用选择了 { $format }。{ $reason }
picker-why-use-once = 使用一次
picker-why-show-preview = 显示预览
picker-why-make-default = 设为默认
picker-why-make-default-for = 设为 { $app } 的默认格式
picker-peek-heading = 以 { $format } 呈现
picker-sample-sentence = 印刷历书问世很久之后，港口城镇仍保留着各自的潮汐表
picker-sample-sentence-end = 。
picker-sample-heading-references = 参考文献
picker-sample-heading-bibliography = 参考书目
picker-sample-heading-works-cited = 引用文献
picker-peek-key = 键
picker-peek-citation = 引用
picker-peek-entry = 参考文献表
picker-peek-choose-format = 选择引用格式以查看预览。
picker-peek-no-entry = 此格式将参考文献表交由你的写作应用处理。
picker-peek-numbered = 正文引用编号由文稿提供。
picker-peek-unavailable = 无法准备预览。
picker-native-paste-short = 粘贴
picker-native-linux-paste-destination = 上一个应用
picker-native-format-project = 项目：{ $name }
picker-native-use-usual = 再次使用 { $format }
picker-native-forget-format = 忘记 { $app } 的格式
picker-assistant-output = { $app } 提议了 { $title }。
picker-assistant-output-more = { $app } 提议了 { $title } 及另外 { $count } 项。
picker-assistant-insert = 审阅引用
picker-assistant-export = 保存导出…
picker-assistant-export-done = 已保存提议的导出。
shortcuts-description = 点按快捷键，然后输入新的快捷键。按 Esc 取消。
shortcuts-record = 输入快捷键…
shortcuts-use-default = 使用默认
shortcuts-not-assigned = 未指定
shortcuts-awaiting-approval = 快捷键正在桌面窗口中等待批准。
shortcuts-open-from-launcher = 请从应用程序启动器打开 Ibis 以设置快捷键。
shortcuts-parent-unavailable = Ibis 无法打开桌面的快捷键窗口。
shortcuts-configure-failed = 桌面无法打开其快捷键设置。请重试。
shortcuts-failed = Ibis 无法更改快捷键。请重试。
shortcuts-refusal-invalid = Ibis 无法使用该组合键。请尝试其他快捷键。
shortcuts-refusal-app-shortcut = 该快捷键用于应用命令。请再添加一个修饰键。
shortcuts-refusal-alt-gr = 在 Windows 上，Ctrl+Alt 加输入键用作 AltGr。请尝试其他快捷键。
shortcuts-refusal-in-use = 其他应用或系统可能正在使用该快捷键。请尝试其他快捷键。
shortcuts-refusal-unavailable =
    { $platform ->
        [windows] 其他应用可能正在使用此快捷键。请从“开始”菜单打开 Ibis。
       *[linux] 此桌面不支持全局快捷键。请从应用程序启动器打开 Ibis。
    }
shortcuts-command-settings = 设置
shortcuts-action-text-size = 放大或缩小文字
palette-recent = 最近
palette-citation = 此引用
palette-reference = 此参考文献
palette-library = 此文献库
palette-ibis = Ibis
palette-word = 此 Word 文稿
palette-peek = 速览参考文献
palette-actions-title = { -commands-name }
palette-search-actions = 搜索命令
palette-no-actions = 没有匹配的命令
palette-running = { $action }…
palette-added = 已添加参考文献。
palette-removed = 已移除参考文献。
palette-style-order = 使用该格式的参考文献顺序。
palette-your-order = 保持你的参考文献顺序。
palette-undone = 已撤销引用编辑。
palette-redone = 已重做引用编辑。
palette-started-over = 已清除引用。
palette-cleared = 已清除搜索。
palette-dismissed = 已关闭通知。
palette-open-reference = 打开参考文献
palette-open-at-page = 在指定页打开
palette-reveal-in-zotero = 在 Zotero 中显示
palette-page-example = 选择一条带 PDF 的参考文献，然后输入 open at page 42。
palette-search-formats = 搜索格式
palette-no-formats = 没有匹配的格式
palette-words-peek = 详细信息 预览 快速查看 信息 details preview quick look info
palette-words-settings = 偏好 选项 配置 设置 preferences options configure

## Settings

app-tray-settings = 设置…
settings-about = 关于 Ibis
settings-list-search = 搜索
settings-search = 搜索设置
settings-no-results = 没有与“{ $query }”匹配的设置
general-login-place =
    { $platform ->
        [macos] “系统设置”>“通用”>“登录项”
        [windows] “设置”>“应用”>“启动”
       *[linux] 你的桌面的启动应用程序设置
    }
general-login-label =
    { $platform ->
        [macos] 登录时打开
        [windows] 登录时启动 Ibis
       *[linux] 登录时启动
    }
general-paste-open = 打开“系统设置”
look-appearance = 外观
look-system = 跟随系统
look-light = 浅色
look-dark = 深色
settings-general = 通用
settings-shortcuts = 快捷键
settings-startup = 启动
settings-shortcut-line = 从任意应用打开 Ibis。
settings-key-line = 在选取器打开时有效。
settings-key-none = 无按键
settings-key-reader-line = 在 Ibis 中打开 PDF 时有效。
settings-key-window-line = 在 Ibis 窗口中有效。
settings-keys-window = Ibis 窗口
settings-key-help = 按下新的组合键进行更改，按 Backspace 移除按键，或将其恢复为默认值。如果系统或 Ibis 的其他按键已使用某个组合，Ibis 会拒绝它。
settings-key-words = 快捷键 按键 键盘 热键 加速键 绑定 shortcut key keyboard hotkey accelerator binding
settings-key-notice-action = 通知操作
settings-key-deliver = 粘贴或拷贝引用
settings-key-unreadable = Ibis 无法使用该按键。请尝试字母、数字或功能键加修饰键。
settings-key-needs-modifier =
    { $platform ->
        [macos] 请添加 Control、Option 或 Command，以便仍可在搜索栏中输入。
       *[other] 请添加 Ctrl 或 Alt，以便仍可在搜索栏中输入。
    }
settings-key-system = 系统或文本编辑已在使用该组合键。
settings-key-taken-open = 打开 Ibis 的快捷键已在使用该组合键。
settings-key-taken = { $command } 已在使用该组合键。
settings-shortcut-edge-line = Ctrl+Shift+Y 也会打开 Edge 的“集锦”；如果你使用它，请在此更改。
settings-shortcut-edge = Ctrl+Shift+Y 也会打开 Microsoft Edge 中的“集锦”；Ibis 运行时会占用它。如果你使用“集锦”，请在此更改。
settings-library-ready = { $count ->
   *[other] 就绪 · { $count } 条参考文献
}
settings-library-missing = 找不到此文件
settings-library-unreadable = 无法读取此文献库
settings-library-sharing-off = Zotero 未共享它
settings-library-not-opened = 随选取器打开
settings-online-actions = 在线操作
settings-projects = 项目
settings-projects-line = 为每个项目选择引用格式，并可选择参考文献文件。
settings-project = 项目
settings-project-add = 创建项目
settings-project-name = 项目名称
settings-project-format = 引用格式
settings-project-bibliography = 参考文献
settings-project-append-bibliography = 将参考文献添加到参考文献文件
settings-project-choose-bibliography = 选择 BibTeX 文件…
settings-project-clear-bibliography = 清除参考文献文件
settings-project-remove = 移除项目
settings-project-save = 保存项目
settings-project-none = 无项目
settings-online-actions-help = 只有你选中的服务才会在你请求查询时收到标识符、链接或搜索词。
settings-online-actions-words = 隐私 互联网 网络 撤稿 查询 检查 链接 存档 privacy internet network PubMed Crossref OpenAlex Wayback retraction lookup check links archive
settings-online = 联网
university-title = 大学图书馆
university-domain = 大学邮箱域名
university-help = Ibis 使用 Zotero 的本地 OpenURL 设置或你在此输入的域名。只需输入 @ 后面的部分。Ibis 会在本机的小型列表中查找匹配项。
university-entry = 仅输入邮箱域名
university-suggest = 推荐图书馆
university-clear = 使用 Zotero 设置
university-unknown = 找不到匹配的域名。请尝试其他域名或在 Zotero 中设置 OpenURL。
university-ask = 找不到免费副本时，是否显示此图书馆的链接？浏览器只会在打开链接时发送 DOI。
university-use = 使用此图书馆
university-skip = 不使用图书馆
university-off = 大学图书馆链接已关闭。
university-change = 重新选择
university-confirmed = 图书馆链接已开启。浏览器只在打开链接时发送 DOI。
university-offer = 要使用 { $name } 吗？请在设置 › { settings-libraries } › { settings-online-services } 中选择。
university-setup = 在设置 › { settings-libraries } › { settings-online-services } 中选择大学图书馆。
university-find = 在 { $name } 查找 { $doi }
university-worldcat = 在 WorldCat 查找 { $doi }
settings-online-services = 在线服务
settings-online-services-line = Ibis 只向已打开的服务发送数据。
settings-online-services-words = 隐私 互联网 网络 服务 存档 电子邮件 开放获取 privacy internet network services Crossref DataCite PubMed arXiv Open Library OpenAlex Wayback archive Unpaywall ORCID email open access PyPI npm CRAN GitHub Zenodo YouTube Vimeo Spotify 软件 播客
settings-online-service-crossref = Crossref 和 DataCite
settings-online-service-crossref-line = 将 DOI 或标题和年份发送到 doi.org、Crossref 和 DataCite，用于查询、核实或检查撤稿。
settings-online-service-pubmed = PubMed
settings-online-service-pubmed-line = 将 PMID 或 PMCID 发送至 NCBI 以查找文章。
settings-online-service-arxiv = arXiv
settings-online-service-arxiv-line = 将 arXiv ID 发送到 arXiv 进行查询。
settings-online-service-open-library = Open Library
settings-online-service-open-library-line = 将 ISBN 发送到 Open Library 进行查询。
settings-online-service-dnb = 德国国家图书馆 (DNB)
settings-online-service-dnb-line = 仅发送在“dnb:”后输入的搜索词。
settings-online-service-bnf = 法国国家图书馆 (BnF)
settings-online-service-bnf-line = 仅发送“bnf:”后面的搜索词。如需更改地址，请运行 ibis settings set bnf_endpoint，后接 bnf.fr 或其子域名下的 HTTPS 网址。
settings-online-service-swisscovery = swisscovery
settings-online-service-swisscovery-line = 仅发送在“swisscovery:”后输入的搜索词。
settings-online-service-canada = 加拿大开放政府门户
settings-online-service-canada-line = 仅发送在“canada:”后输入的搜索词。
settings-online-service-lab = 实验室目录
settings-online-service-lab-line = 仅发送小写“lab:”后面的搜索词。在终端中运行 ibis settings set lab_catalogue，后接包含 name、standard（sru 或 ckan）和 address（HTTPS）的 JSON 对象。
settings-online-service-openalex = OpenAlex
settings-online-service-openalex-line = 将搜索词发送到 OpenAlex。查找相关文献或 Ibis 不支持相应的 DOI 注册机构时，也会发送 DOI。查找新的相关文献时，会将文档中参考文献的 DOI 发送到 OpenAlex。
settings-online-service-wikidata = 维基数据
settings-online-service-wikidata-line = 将 QID 发送到维基数据，查询该条目及其关联的作者或出版物名称。
settings-online-service-clinical-trials = ClinicalTrials.gov
settings-online-service-clinical-trials-line = 将 NCT 编号发送至 ClinicalTrials.gov 以查找试验。
settings-online-service-federal-register = Federal Register
settings-online-service-federal-register-line = 将文件编号发送至 Federal Register 以查找文件。
settings-online-service-court-listener = CourtListener
settings-online-service-court-listener-line = 在线核对卷号、判例汇编和页码。需要在引擎环境中设置 COURTLISTENER_API_TOKEN。
settings-online-service-wayback = Internet Archive
settings-online-service-wayback-line = 将链接发送到 Wayback Machine 以查找快照。只有在你请求时才会保存公开快照。
settings-online-service-websites = 链接的网站
settings-online-service-websites-line = 询问参考文献所链接的网站，该链接是否仍然有效。
settings-online-service-unpaywall = Unpaywall
settings-online-service-unpaywall-line = 将 DOI 和你的电子邮件发送到 Unpaywall，以查找免费副本。
settings-online-service-orcid = ORCID
settings-online-service-orcid-line = 将 DOI 发送到 ORCID，以查找其作者登记的姓名。
settings-online-service-needs-address = 需要公共 HTTPS 地址
settings-online-service-needs-email = 需要你的电子邮件
settings-unpaywall-email = 用于 Unpaywall 的电子邮件
settings-unpaywall-email-line = Unpaywall 需要电子邮件地址，每次检查时只发送给 Unpaywall。
settings-unpaywall-email-placeholder = you@example.org
settings-permission-words = 权限 辅助功能 隐私 安全 允许 访问 permission accessibility privacy security allow access
settings-word-title = Microsoft Word
settings-word-fields = Word 中的可编辑引用
settings-word-fields-line = 开启粘贴后，选取器无需窗格即可插入可编辑的域。
settings-word-fields-words = 域 实时 更新 可编辑 纯文本 word microsoft office fields live update editable plain text zotero docx
settings-word = Word 中的 Ibis 窗格
settings-word-line = 设置可选窗格时，系统会询问你是否信任仅供这台电脑使用的证书。
settings-word-help = Ibis 会创建一个仅供这台电脑使用的证书，请你信任它，并将 Ibis 窗格添加到 Word。引用以 Zotero 自己的格式保存，因此 Zotero 也可以更新它们。
settings-word-words = 加载项 窗格 插件 参考文献 域 word microsoft office add-in addin pane plugin bibliography fields zotero docx
settings-word-ready = 就绪 · 在 Word 的“开始”选项卡上点按 Ibis。如果启动 Word 时没有看到它，请从“加载项”›“开发人员加载项”打开一次 Ibis。
settings-word-needed = 未设置
settings-word-working = 正在设置 · 请确认安全提示，它可能在此窗口后面
settings-word-removing = 正在移除 · 请确认安全提示，它可能在此窗口后面
settings-word-missing = 这台电脑上没有 Word
settings-word-set-up = 设置 Word…
settings-word-remove = 移除
settings-word-stopped = 已停止 · Word 中的 Ibis 窗格无法连接到 Ibis
settings-word-restart = 重新启动
settings-word-port-busy = 端口 37477 已被占用，Ibis 窗格需要它 · 请退出占用该端口的程序后重试
settings-word-try-again = 重试
settings-word-expired = 窗格的证书即将到期 · 请续期并确认安全提示
settings-word-renew = 续期…
settings-word-outdated = Word 中的 Ibis 窗格版本较旧
settings-word-update = 更新
settings-updates = 更新
settings-updates-words = 更新 升级 版本 新版本 发布 update upgrade version new release nightly
settings-updates-check = 检查更新
settings-updates-check-description = Ibis 每天会在 GitHub 上查找几次新版本。
settings-updates-checked = 上次检查时间：{ $value }
settings-updates-never = 尚未检查
settings-updates-checking = 正在检查…
settings-updates-available = Ibis { $value } 现已推出
settings-updates-downloading = 正在下载 Ibis { $value }…
settings-updates-failed = 无法检查。Ibis 稍后会重试。
settings-updates-ready = Ibis { $value } 已准备就绪
settings-updates-check-now = 立即检查
settings-updates-restart = 重新启动以更新
settings-updates-install = 安装并重新启动
settings-updates-automatic = 让 Ibis 保持最新
settings-updates-automatic-line = 在你不使用 Ibis 时安装新版本。
settings-updates-automatic-description = 在你不使用 Ibis 时安装新版本。关闭此选项后，新版本会等到你选择“重新启动以更新”时再安装。
welcome-paste-permission = 完成设置时，macOS 可能会询问是否允许 Ibis 控制部分 App 或整台 Mac。关闭此选项则只复制。
settings-paste-access-line =
    { $platform ->
        [macos] 允许 Ibis 在你来自的应用中按 ⌘V。
       *[other] 允许 Ibis 在你来自的应用中按 Ctrl+V。
    }
settings-text-size-words = 文字 大小 字体 放大 缩小 缩放 text size font bigger smaller larger zoom
settings-row-authors = 显示作者
settings-row-authors-line = 每个结果会在标题下方列出作者。
settings-row-year = 显示年份
settings-row-year-line = 每个结果会在行末显示日期。
settings-row-venue = 显示期刊或网站
settings-row-venue-line = 每个结果会列出其发表位置，例如期刊或网站。
settings-row-details-words = 行 详细信息 作者 年份 日期 期刊 网站 显示 隐藏 row details byline authors year date journal venue website site show hide
settings-preview-panel = 在选取器旁打开速览
settings-preview-panel-line = 搜索时显示高亮参考文献的引用和参考文献条目。
settings-preview-panel-words = 预览 面板 引用 参考文献 速览 快速查看 preview panel citation bibliography peek quick look
settings-file = 设置文件
settings-file-line = 所有设置都保存在一个可以编辑的文本文件中。
settings-file-open = 打开设置文件
settings-file-unreadable = 此文件修复前 Ibis 无法使用：{ $reason }
settings-file-unknown = Ibis 不使用这些设置，因此保持原样：{ $names }。
settings-reset-all = 重置所有设置
settings-reset-all-line = 除你的文献库外，将所有设置恢复为 Ibis 的初始状态。
settings-reset-all-button = 重置所有设置
settings-reset-all-confirm = 要重置所有设置吗？
settings-reset-all-confirm-line = 你的偏好设置将恢复为默认值。你可以在八秒内撤销重置。
settings-reset-all-confirm-button = 重置
settings-reset-all-done = 已重置所有设置。
settings-density-words = 行 小 中 大 大小 间距 紧凑 列表 rows size spacing compact
settings-citing = 引用
settings-more = 更多选项
settings-library-source = 来源
settings-library-reload = 重新载入文献库
settings-reload = 重新载入
settings-library-reload-line = 从你的文献库读取最新的参考文献。
settings-zotero-profile = Zotero 配置文件
settings-zotero-profile-line = 选择 Zotero 关闭时 Ibis 读取的文献库。
settings-zotero-profile-default = 需要时询问
settings-zotero-groups = Zotero 文献库和群组
settings-zotero-groups-line = 选择要搜索的 Zotero 文献库。
settings-zotero-personal = 我的文库
settings-zotero-group = 群组
settings-zotero-groups-unavailable = 打开 Zotero 以查看可用的群组。
settings-zotero-better-bibtex = 使用 Better BibTeX 键
settings-zotero-better-bibtex-line = 当 Zotero 自身没有键时，使用 Better BibTeX 的键。更改此选项后请重新载入文献库。
settings-zotero-auto-export = 保持 .bib 文件最新
settings-zotero-auto-export-how = 方法
settings-zotero-auto-export-missing = 未安装 Better BibTeX
settings-zotero-auto-export-missing-line = 对于 LaTeX、Pandoc 或 Overleaf，Zotero 插件 Better BibTeX 可以让 .bib 文件保持最新。请在 Zotero 中通过“工具”›“插件”安装。
settings-zotero-auto-export-none = 尚无自动导出
settings-zotero-auto-export-none-line = 在 Zotero 中，将文献库或分类导出为 Better BibLaTeX 或 Better BibTeX，并勾选“保持更新”。
settings-zotero-auto-export-on = 由 Better BibTeX 保持最新
settings-zotero-auto-export-on-line = Better BibTeX 会根据 Zotero 更新 { $files }。Ibis 读取它们，但绝不更改。
settings-library-kept = 由 Better BibTeX 维护
settings-library-kept-line = Better BibTeX 会根据 Zotero 重写此文件，因此 Ibis 只读取它，绝不更改。请在 Zotero 中添加参考文献。
settings-citing-formats = 格式
settings-default-format = 默认引用和参考文献格式
settings-default-format-line = 设置文稿中引用和参考文献的常用样式。
settings-format-default = 建议格式
settings-app-formats = 应用格式
settings-app-formats-line = 管理你为各个应用和网站记住的格式。
settings-citation-locale = 引用语言
settings-citation-locale-line = 在格式化引用中，术语、日期和标点使用此语言。
settings-citation-style-default = 使用样式的语言
settings-picker-appearance = 外观
settings-picker-row-fields = 结果详细信息
settings-picker-behaviour = 行为
settings-double-click = 双击执行引用操作
settings-double-click-line = 双击所选参考文献，执行与按 Return 键相同的操作。
settings-double-click-words = 鼠标 点按 粘贴 拷贝 引用 mouse click paste copy citation
settings-commands-in-search = 搜索时显示命令
settings-commands-in-search-line = 输入命令的名称，例如“设置”，它会显示在参考文献下方。
settings-commands-in-search-words = 命令 面板 操作 command palette actions
settings-always-add-page = 始终显示“添加页码”
settings-always-add-page-line = 关闭后，仅在可能需要页码时显示，例如引用原文。
settings-always-add-page-words = 页码 定位 原文 引用 page number
settings-item-type = 显示条目类型
settings-item-type-line = 在每一行中显示参考文献是文章、图书还是其他类型。
settings-item-type-words = 图标 书籍 文章 类型 行 字段 icon book article kind type row fields
settings-picker-size = 选取器大小
settings-picker-size-line = 选择选取器在屏幕上所占的空间。
settings-picker-size-words = 窗口 宽度 高度 紧凑 大 window width height compact large
settings-picker-compact = 紧凑
settings-picker-standard = 标准
settings-picker-large = 大
settings-search-icon = 搜索图标
settings-search-icon-line = 选择选取器搜索栏旁的符号。
settings-search-icon-words = 鸟 放大镜 标志 无 标题栏 bird magnifier logo none header
settings-search-icon-bird = 朱鹭
settings-search-icon-magnifier = 放大镜
settings-search-icon-none = 无
settings-remember-search = 记住上次搜索
settings-remember-search-line = 在 Ibis 运行期间重复使用上次搜索。
settings-remember-search-words = 重新打开 上次 查询 历史 reopen previous query history
settings-editor-title = 编辑器
settings-keys-citing = 引用
settings-keys-navigation = 导航
settings-keys-library = 文献库
settings-keys-view = 显示
settings-keys-help = 帮助与命令
settings-reset-picker-keys = 重置所有按键
settings-reset-picker-keys-line = 在这台电脑上将所有按键恢复为默认。
settings-reset-keys-button = 重置选取器按键
settings-permission-portal = 全局快捷键
settings-permission-portal-line = 允许桌面从任意应用打开 Ibis。
settings-permission-portal-ready = 快捷键已注册
settings-permission-portal-needed = 需要桌面批准
settings-permission-shortcuts = 检查快捷键
settings-permission-ai-line = 允许已连接的 AI 应用在这台电脑上向 Ibis 发出请求。
settings-permission-ai-needed = 未连接 AI 应用
settings-permission-online-line = 允许所选的查询发送标识符或你的搜索短语。
settings-permission-online = 检查在线设置
settings-permission-editor-line = 允许本地编辑器通过 Ibis 请求引用。
settings-permission-on = 已允许
settings-permission-off = 关闭
settings-reset-page = 重置此页
settings-page-reset-done = 已重置此页。
settings-reset-row = 恢复默认
settings-library-switched = 已切换文献库。
settings-changed = 已更改默认值
settings-import = 导入设置
settings-import-line = 从 Ibis 设置备份中应用可迁移的选项。
settings-import-button = 导入…
settings-import-confirm = 要导入设置吗？
settings-import-confirm-line = 这会将所选备份中的选项应用到 Ibis。
settings-import-done = 已导入设置。
settings-export = 导出设置
settings-export-line = 保存可迁移设置的备份。
settings-export-button = 导出…
settings-export-done = 已导出设置。
settings-diagnostics = 诊断
settings-diagnostics-line = 拷贝一份离线报告，用于分享你遇到的问题。
settings-choose = 选择…
settings-about-title = 关于
settings-about-app-name = Ibis
settings-about-creator = 由 Diyanko Bhowmik 创建
settings-about-licence = Ibis 许可证
settings-about-licence-line = 阅读 GNU Affero 通用公共许可证第 3 版或更高版本。
settings-view-licence = 查看许可证
settings-about-open-source = 开源许可证
settings-about-open-source-line = 浏览此版本中包含的软件包及其许可证。
settings-view-licences = 查看开源许可证
settings-licences-search = 搜索许可证
settings-about-links-line = 查找项目信息并报告问题。
settings-about-links-button = 查看链接
settings-about-changelog = 更新日志
settings-about-privacy = 隐私
settings-about-trademarks = 商标
settings-about-stable = 稳定版
settings-about-nightly = Nightly
settings-about-development = 开发版
settings-about-version-line = 版本 { $version } · { $channel }
settings-about-build = 构建版本 { $build }
settings-about-commit = 提交 { $commit }
settings-results = 搜索结果
settings-read-failed = Ibis 无法读取你的设置；请重新打开“设置”再试。
settings-open-failed = Ibis 无法打开设置文件。
settings-choice-failed = Ibis 无法保存此选项；显示的是已保存的值。
settings-startup-words = 启动 开机 重新启动 登录 startup launch restart login
settings-windows-startup-disabled-by-user = Ibis 已在 Windows 中关闭。请在“设置”>“应用”>“启动”中将其打开。
settings-windows-startup-disabled-by-policy = Windows 策略禁止 Ibis 在你登录时启动。
settings-windows-startup-enabled-by-policy = Windows 策略要求 Ibis 在登录时启动。
settings-windows-startup-read-failed = Ibis 无法读取 Windows 启动设置。
settings-windows-startup-change-failed = Windows 未更改 Ibis 是否在你登录时启动。
settings-paste-words = 粘贴 拷贝 剪贴板 paste copy clipboard Enter
settings-app-delivery = 各应用的粘贴与拷贝设置
settings-app-delivery-line = 选择在每个应用中按 Enter 时的操作。
settings-app-delivery-copy-only = 仅拷贝
settings-app-delivery-forget = 忘记
settings-app-forget = 忘记此应用
settings-app-delivery-unknown = 未知应用
settings-appearance-words = 深色模式 浅色 主题 系统 dark mode light theme system
settings-surprises-words = 惊喜 彩蛋 趣味 delight easter egg fun
settings-tips-words = 你知道吗 提示 帮助 学习 did you know hint help learn
settings-copied-text-words = 回执 已拷贝 剪贴板 确认 receipt copied clipboard confirmation
settings-obsidian = Obsidian
settings-obsidian-footer = Ibis 会将其插件放入你打开的仓库中，并保持最新。
settings-obsidian-vault-off = 未安装
settings-obsidian-vault-on = 已安装并打开
settings-obsidian-vault-outdated = 已安装 · 有待更新
settings-obsidian-vault-disabled = 已安装 · 已在 Obsidian 的第三方插件中关闭
settings-obsidian-reopen = 请在 Obsidian 中重新打开仓库。如果 Obsidian 询问，请打开第三方插件。
settings-obsidian-failed = Ibis 无法更改此仓库中的插件。请确认你可以在该仓库的文件夹中保存文件，然后重试。
settings-obsidian-update = 更新
settings-welcome-paste-sentence = 这项研究改变了我们衡量信息的方式 { $value }。
settings-welcome-writing-title = 你在哪里写作？
settings-welcome-writing-set-up = 设置
settings-welcome-writing-latex = LaTeX 或 Overleaf
settings-welcome-writing-markdown = Markdown 或 Obsidian
settings-welcome-writing-word = Word
settings-welcome-writing-word-line = 无需安装窗格。开启粘贴和 Word 中的可编辑引用即可。在 Mac 上，请允许 Ibis 控制 Word。
settings-welcome-writing-writer = LibreOffice Writer
settings-welcome-writing-writer-line = 安装 Ibis 扩展并重新启动 LibreOffice，即可插入可编辑的引用。
settings-welcome-writing-google-docs = Google 文档
settings-welcome-writing-anywhere = 其他任何地方
settings-welcome-writing-anywhere-line = 在任何应用中以你的样式插入成品文本，插入后保持不变。
settings-privacy = 隐私
settings-monochrome-menu-bar = 单色菜单栏图标
settings-monochrome-menu-bar-line = 以单色显示 Ibis 图标，与系统自带图标一致。
settings-monochrome-menu-bar-words = 菜单栏 托盘 图标 颜色 单色 黑白 模板 menu bar tray icon colour color monochrome black white template
settings-shortcut-words = 键盘 热键 按键绑定 keyboard hotkey keybinding
settings-backup-no-settings = 这台电脑上还没有设置；请先打开 Ibis 并做一些选择。
settings-backup-current-newer = { $reason }；请先更新 Ibis 再重试。
settings-backup-current-repair = { $reason }；请打开 Ibis 进行修复。
settings-backup-exists = 该文件已存在；请选择其他名称，或添加 --force 以替换它。
settings-backup-not-saved = 无法在该位置写入备份。
settings-backup-not-downloaded = 备份尚未下载到这台电脑；请在{ $platform ->
        [macos] 访达
        [windows] 文件资源管理器
       *[other] 文件
    }中打开它以便下载，然后重试。
settings-backup-no-file = 该路径下没有备份文件。
settings-backup-unreadable = 无法读取备份文件。
settings-backup-not-a-backup = 该文件不是 Ibis 设置备份。
settings-backup-settings-file = 这是 Ibis 设置文件，不是备份；请用以下命令创建备份：ibis settings export FILE
settings-backup-invalid = 备份无效：{ $reason }。
settings-backup-changed = 恢复期间设置发生了变化；没有恢复任何内容。请重试。
settings-backup-newer = 备份由较新版本的 Ibis 创建；请更新 Ibis 后再恢复。
settings-backup-zotero-entry = 备份无效：其第 { $position } 个 Zotero 文献库条目有误。
settings-backup-settings-invalid = 备份中的设置无效。
settings-backup-unchanged = 没有做任何更改。
settings-error-changed = 保存时 settings.json 发生了变化；请重试
settings-error-busy = 另一个 Ibis 正在保存设置
settings-error-busy-retry = 另一个 Ibis 正在保存设置；请等待其完成后重试
settings-error-unreadable = 无法读取 settings.json
settings-error-invalid = settings.json 无效
settings-error-zotero-entry = settings.json 中有无效的 Zotero 文献库条目
settings-error-zotero-entry-at = settings.json 无效：第 { $position } 个 Zotero 文献库条目必须是 "user" 或 { "{" }"group": <非负整数 ID>{ "}" }
settings-error-newer = settings.json 由较新版本的 Ibis 写入
settings-error-backup-newer = settings.json.bak 由较新版本的 Ibis 写入
settings-error-backup-invalid = settings.json.bak 无效
settings-error-backup-unreadable = 无法读取 settings.json.bak
settings-ai-apps = AI 应用
settings-libraries = 文献库
settings-connection-open = 打开详细信息
settings-google-docs = Google 文档
settings-google-docs-line = 在 Google 文档的 Ibis 边栏中插入和更新引用。
settings-google-docs-add = 添加到 Google 文档
settings-google-docs-connected = 已连接。
settings-google-docs-off = 未连接。
google-docs-pair = Google 文档想使用你的文献库。要允许吗？
google-docs-allow = 允许
google-docs-connect = 连接 Ibis
google-docs-import-word = 从 Word 加载引文数据
google-docs-return-word = 保存供 Word 使用的引文数据
google-docs-pairing = 请在 Ibis 中允许访问，以便在这里使用你的文献库。
google-docs-caret = 请将光标放在引用之外的段落中。
google-docs-storage = 此文稿的引用数据过多。请尝试较短的文稿。
google-docs-missing = 有一处引用缺少数据。请检查原始文稿。
google-docs-bibl = 此标签页已有参考文献表。更新它即可更新其中的条目。
google-docs-kept = 已保留编辑内容
google-docs-origin-help = 已部署的边栏或桥接的确切 HTTPS 来源
google-docs-language-help = 边栏的界面语言标签
google-docs-service = 在这台电脑上提供 Google 文档边栏
google-docs-start-failed = Ibis 无法启动与 Google 文档的连接。请检查边栏来源和端口 37478。
settings-libreoffice = LibreOffice
settings-libreoffice-line = 在 Writer 中，使用 Ibis 菜单更新引用并添加参考文献表。
settings-accent = 强调色
settings-accent-line = 选择选取器的强调色。
settings-accent-ibis = Ibis
settings-interface-language = 界面语言
language-preview = 此预览版采用机器翻译。
language-preview-name = { $name }（机器翻译预览版）
settings-interface-language-line = { $review ->
    [machine] { language-preview }选择 Ibis 菜单和消息使用的语言。
   *[reviewed] 选择 Ibis 菜单和消息使用的语言。
}
settings-interface-language-system-line = { $review ->
    [machine] { language-preview }请在“系统设置”的“语言与地区”›“应用程序”中选择 Ibis 的语言。
   *[reviewed] 请在“系统设置”的“语言与地区”›“应用程序”中选择 Ibis 的语言。
}
settings-interface-language-open = 打开“系统设置”
settings-bibliography-format = 参考文献格式
settings-bibliography-format-line = 选择 Ibis 从选取器拷贝参考文献条目的方式。
settings-bibliography-rich-text = 富文本
settings-bibliography-plain-text = 纯文本
settings-row-citekey = 显示引用键
settings-row-citekey-line = 在结果中显示每条参考文献的引用键。
settings-row-doi = 显示 DOI
settings-row-doi-line = 当参考文献有 DOI 时显示它。
settings-row-tags = 显示标签
settings-row-tags-line = 显示每条参考文献保存的标签。
settings-pinned-styles = 固定的格式
settings-pinned-styles-line = 将常用格式保留在选取器“格式”菜单的顶部附近。
settings-custom-styles = 自定 CSL 样式
settings-custom-styles-line = 载入独立的 .csl 文件，以便在选取器中使用并将其固定为常用样式。
settings-custom-style-load = 载入样式…
settings-custom-style-folder = 已安装的样式文件
settings-open-folder = 打开文件夹
settings-recent-citations = 引用历史
settings-recent-citations-line = 在本机记住引文、页码、版本、日期、DOI 和为各篇文稿选择的文献库。
settings-clear-history = 清除引用历史
settings-clear-history-line = 清除最近的引文和为各篇文稿选择文献库的记录。
settings-learn-search = 从我的引用中学习
settings-learn-search-line = 使用这台电脑上的引用，为相关性相同的搜索结果排序。
settings-clear-search-history = 清除搜索历史
settings-clear-search-history-line = 移除 Ibis 从你的引用中学到的内容。
settings-clear-button = 清除
settings-screen-access = 屏幕读取
settings-screen-access-line = 允许 Ibis 从你截取的屏幕图像中读取文本。
settings-permission-review = 检查权限
settings-ai-access = AI 访问权限
ai-apps-success = 成功
ai-apps-failure = 失败
ai-apps-test = 测试搜索
ai-apps-test-help = 复制提示词并粘贴到此应用的新对话中。
ai-apps-test-prompt = 请使用 Ibis 在我的文献库中搜索标题。先问我要查找哪个标题。
ai-add-reviewed = 已审阅所有请求
ai-add-to-confirm = 有 { $count } 条来自 AI 应用的请求待审阅
settings-pause-ai = 暂停所有 AI 访问
settings-resume-ai = 恢复 AI 访问
settings-pause-paste = 暂停粘贴
settings-resume-paste = 恢复粘贴
settings-pause-ai-line = 在你恢复访问之前，停止 Ibis 中所有助手请求。
settings-ai-paused = Ibis 中的 AI 访问已暂停。
settings-install-cli = 安装命令行工具
settings-install-cli-line = 为 ibis 命令选择 PATH 中的一个文件夹。
settings-install-cli-windows = 将包含 ibis.exe 的文件夹添加到你的用户 PATH。
settings-install-cli-linux = 将 ibis 命令链接到 ~/.local/bin，不更改系统设置。
settings-tool-path-installed = 命令行工具已安装。请打开新的终端来使用它。
settings-install-cli-button = 安装…
settings-copy-key = 拷贝设置键
settings-cancel = 取消
settings-reset-page-confirm = 要将此页恢复为默认值吗？
settings-licence-no-text = 此软件包未附带许可证文本。
settings-licence-see-notices = 请参阅随附的许可证声明。
settings-tool-installed = 命令行工具已安装。
settings-library-path = 路径
settings-library-details = 文献库详细信息
settings-remembered = 记住的应用和网站
settings-remembered-line = 检查或忘记你为各个应用和网站保存的选项。
settings-remembered-empty = 尚未记住任何应用或网站。
settings-detail-select = 选择
settings-detail-selected = 已选择
settings-detail-no-results = 没有匹配的设置。
settings-detail-refresh = 刷新
settings-about-links = 链接
settings-about-copy-version = 拷贝版本
settings-doi-field = DOI
settings-library-include = 包含在选取器搜索中
settings-library-include-line = 打开 Ibis 时搜索此已保存的文献库。
setup-samples = 试用示例参考文献
setup-sample-title = 示例参考文献
setup-own-library = 使用你自己的文献库
setup-empty-line = 请向其中添加参考文献，或选择其他文献库。
setup-open-file-help = 在对应的应用中打开此文件
setup-try-again = 重试
general-login-description = 重新启动后，快捷键仍可随时使用。
general-login-when =
    { $platform ->
        [windows] 登录
       *[other] 登录
    }
general-login-unsupported = 此系统无法在你{ general-login-when }时启动 { $name }。你可以在{ general-login-place }中添加它。
general-login-needs-approval = macOS 正在等待你的批准。请在{ general-login-place }中打开 { $name }。
general-login-refused = 系统不允许 { $name } 更改此项。你可以在{ general-login-place }中更改。
general-login-unreadable = { $name } 无法检查自己是否会在你{ general-login-when }时启动。请在{ general-login-place }中查看。
general-placement = Ibis 的打开位置
general-placement-description = 如果应用不向 Ibis 显示你正在写的句子，则在中间打开。
general-placement-words = 位置 屏幕 显示器 角落 中央 打开 position screen display corner centre center opens 句子 侧边
general-placement-sentence = 在你的句子下方
general-placement-centre = 中间
general-placement-side = 侧边
general-placement-top-left = 左上角
general-placement-top-right = 右上角
general-placement-bottom-left = 左下角
general-placement-bottom-right = 右下角
general-paste-title = 粘贴
general-paste-label = 粘贴到你来自的应用
general-paste-key =
    { $platform ->
        [macos] ⌘V
       *[other] Ctrl+V
    }
general-paste-description = 否则 Ibis 会拷贝，由你按 { general-paste-key }。
general-paste-guide-why =
    { $platform ->
        [macos] 为了安全地粘贴，Ibis 需要辅助功能权限来检查哪个窗口正在接收键盘输入，并需要按 ⌘V 的权限。它绝不会读取你输入的内容。
       *[other] 为了直接粘贴，Ibis 会检查哪个窗口正在接收键盘输入并按 Ctrl+V。它绝不会读取你输入的内容。
    }
general-rows-description = 小行显示一行，中行显示两行，大行再加上论文中的一句话。
general-density-small = 小
general-density-medium = 中
general-density-large = 大
general-small-surprises-label = 小惊喜
general-small-surprises-description = 达到里程碑时显示一条简短提示。
general-show-tips-label = 显示提示
general-show-tips-description = 每天在选取器中显示一条“你知道吗？”提示。
general-show-copy-receipt-label = 显示拷贝确认
general-show-copy-receipt-description = 每次 Ibis 拷贝引用时显示简短的确认。
general-show-copied-text-label = 显示拷贝的文本
general-show-copied-text-description = 拷贝确认会显示所拷贝的引用。
onboarding-title = 欢迎使用 Ibis
onboarding-back = 返回
onboarding-next = 继续
onboarding-card-change = 更改快捷键
onboarding-card-close = 关闭
look-text-size-line = 选取器和“设置”中文字的大小。
look-appearance-description = 跟随系统，或为 Ibis 选择浅色或深色。
look-text-size = 文字大小
look-text-size-description =
    { $platform ->
        [macos] Ibis 和“设置”中文字的大小，与 Mac 自身的文字大小无关。
       *[other] Ibis 和“设置”中文字的大小，与系统自身的文字大小无关。
    }
look-text-smaller = 较小
look-default-text = 默认
look-larger-text = 较大
about-copy-version = 拷贝版本
about-version-copied = 已拷贝版本。
about-mission = 一个快捷键，在任意应用中从你的文献库引用。
about-fact-thoth = 在古埃及，朱鹭象征着书写之神托特。
about-fact-scarlet = 美洲红鹮的颜色来自它吃的虾和蟹。
about-fact-bill = 朱鹭靠触觉觅食，用长而弯的喙探入泥中。
about-fact-flight = 朱鹭排成 V 字形飞行，轮流领飞。
about-fact-label = 朱鹭小知识
about-website = 网站
about-source = 源代码
about-problem = 报告问题
about-licences = 许可证

## The Word pane and Obsidian

word-pane-views = Ibis 任务窗格
word-pane-cite = 引用
word-pane-document = 文稿
word-pane-clues = 占位符
word-pane-waiting = 正在等待 Office。
word-pane-desktop = Ibis 需要 Mac 或 Windows 上的桌面版 Word、PowerPoint 或 Excel。如果你已在使用桌面应用，请更新 Office。
word-pane-shortcut = 按 { $keys } 可返回 Ibis，并准备好搜索。
word-pane-plain-text = 此处的引用是纯文本。Ibis 会记录此文件引用的内容，用于参考文献列表。
word-pane-reference-list = 插入参考文献列表
word-pane-nowhere = 请点按引用要放置的位置（幻灯片文本或单元格中），然后重试。
word-pane-already-added = 当前引文已包含此文献，但详细信息不同。请先将其移除，再重新添加。
word-pane-unsaved = 引用已插入，但 Ibis 无法将其记入参考文献列表。
word-pane-search-library = 搜索你的文献库
word-pane-search-replacement = 搜索替代项
word-pane-clear-search = 清除搜索
word-pane-dismiss = 关闭消息
word-pane-references = 参考文献
word-pane-start-title = 边写边引用
word-pane-start-search = 按作者、标题或年份搜索你的文献库。可在后面加页码或章节，例如 Vale 2024 p. 41。
word-pane-start-insert = 按 { $key } 插入引用。
word-pane-start-add = 按 { $key } 再添加一条参考文献。
word-pane-cited-here = 此文稿中的引用
word-pane-cited-in-file = 此文件中的引用
word-pane-export-cited = 拷贝所引作品
word-pane-find-in-pdf = 在 PDF 中查找
word-pane-pdf-words = 要查找的文字
word-pane-back-to-results = 返回结果
word-pane-pdf-nothing = 此 PDF 中没有这些文字。
word-pane-pdf-page = PDF 第 { $page } 页
word-pane-printed-page = 第 { $page } 页
word-pane-quote = 引文
word-pane-show-page = 显示页面
word-pane-hide-page = 隐藏页面
word-pane-zoom-page = 点按以放大或缩小
word-pane-reading-list = 阅读清单
word-pane-untitled-heading = 无标题的标题
word-pane-not-copied = Word 不允许拷贝。请重试。
word-pane-nothing-cited = 此文稿尚未引用任何内容。
word-pane-cite-again = 搜索 { $title }
word-pane-locator = 定位
word-pane-locator-for = { $title } 的定位
word-pane-untitled = 无标题的参考文献
word-pane-style = 引用样式
word-pane-style-for-new = 引用样式
word-pane-restyled = 文稿现在使用 { $title }。
word-pane-restyled-tracked = 文稿现在使用 { $title }。修订中不会显示此更改。
word-pane-insert = 插入引用
word-pane-add = 添加
word-pane-add-tip = 向此引用再添加一条参考文献（{ $key }+Enter）
word-pane-more = 更多
word-pane-prefix = 前置文本
word-pane-suffix = 后置文本
word-pane-omit-author = 省略作者
word-pane-author-omitted = 已省略作者
word-pane-in-citation = 此引用中
word-pane-remove = 移除 { $title }
word-pane-citations = 引用
word-pane-no-citations = 尚无引用。
word-pane-citations-lost = 如果此文稿原本包含引用，LibreOffice 已将其保存为纯文本。请在 Writer 中打开原文稿，然后选择“Ibis”›“为 Word 保存副本”。
word-pane-empty-citation = 空引用
word-pane-manual = 已手动编辑
word-pane-list-edited = 参考文献表经过手动编辑，Ibis 不再更新它。“恢复”会替换这些编辑并加入新文献。
word-pane-missing = 缺少参考文献详细信息
word-pane-held = 含有待接受或拒绝的修订
word-pane-keep = 保留
word-pane-restore = 恢复
word-pane-citation-copied = 已复制引文。
word-pane-pdf-open-failed = Ibis 无法打开此 PDF。
word-pane-update-citation = 更新引文
word-pane-swap = 替换
word-pane-cancel = 取消
word-pane-save = 保存
word-pane-bibliography = 插入参考文献表
word-pane-refresh-library = 从当前文献库更新
word-pane-delay-updates = 将其他更新推迟到选择“更新引用”时
word-pane-edit-bibliography = 编辑参考文献表
word-pane-entry-text = 替换条目文本
word-pane-omit-entry = 省略条目
word-pane-restore-entry = 恢复条目
word-pane-refresh = 更新引用
word-pane-language = 引用语言
word-pane-style-language = 样式的语言
word-pane-unlink = 取消链接引用
word-pane-unlink-title = 要取消链接引用吗？
word-pane-unlink-body = 所有引用和参考文献表都将变为纯文本。Ibis 和 Zotero 将无法再更新它们。Word 的“撤销”可以恢复它们。
word-pane-unlink-tracked = 修订已打开，但不会向审阅者显示此更改。
word-pane-unlink-confirm = 取消链接
word-pane-unlinked = 引用和参考文献表现在是纯文本。
word-pane-clue-help = 写作时，输入类似 { $example } 的占位符。“查找占位符”会显示每个占位符匹配的内容，“全部引用”会将它们转换为引用。
word-pane-find = 查找占位符
word-pane-pick = 选择其他匹配项
word-pane-hide-matches = 隐藏匹配项
word-pane-include = 将 { $clue } 包含在“全部引用”中
word-pane-no-match = 没有找到匹配项
word-pane-cite-all = 全部引用
word-pane-no-clues = 没有找到占位符。
word-pane-invalid-clue-empty-reference = 占位符的每个部分都需要一条参考文献。
word-pane-invalid-clue-too-long = 此占位符太长。
word-pane-invalid-clue-too-many-references = 此占位符中的参考文献太多。
word-pane-unavailable = Ibis 无法响应。请打开 Ibis 后重试。
word-pane-nothing-added = 未添加任何内容。Ibis 未能及时完成，文档较长时可能会出现这种情况。请重试。
word-pane-no-library = 请在 Ibis 中选择文献库，然后重试。
word-pane-word-error = Word 无法完成此操作。
word-pane-did-not-finish = Ibis 无法更新引用。
word-pane-empty-left = { $message } 文稿中可能仍留有空引用或空参考文献表。
word-pane-action-engine-unavailable = 无法连接到 Ibis。
word-pane-action-engine-invalid-reply = Ibis 返回了无效的响应。
word-pane-action-engine-failed = Ibis 操作失败：{ $reason }
word-pane-action-fields-refused = Ibis 拒绝了请求：{ $reason }
word-pane-action-document-changed = Ibis 处理期间文档发生了更改。请重试。
word-pane-action-selection = Ibis 无法在此处添加。请点按正文，然后重试。
word-pane-action-protected = 此文稿受保护或为只读。请在 Word 中允许编辑，然后重试。
word-pane-action-halfway = Word 在更改过程中停止。请反复选择“撤销”，直到文档恢复原样，然后重试。
word-pane-action-citation-changed = 选定的引用已更改。请重新读取引用。
word-pane-action-placeholder-changed = 插入新域后文档发生了更改。请重试。
word-pane-action-style-placement = 请选择保留引用原有位置的样式，使其仍位于正文或注释中。
word-pane-action-clues-changed = 文档已更改。请重新查找占位符。
word-pane-action-field-missing = Word 未保留新域。
word-pane-action-clues-not-formatted = Ibis 未能为所有选定的占位符设置格式。
word-pane-refusal-no-style = 请为此文稿选择引用样式。
word-pane-refusal-unknown-style = 引用样式不可用。请在“设置”›“引用”中添加 .csl 文件，或选择其他样式。
word-pane-refusal-unreadable-prefs = Ibis 无法读取此文稿中的引用偏好设置。
word-pane-refusal-unreadable-field = Ibis 无法读取某条引用。请检查是否缺少参考文献，并尝试“替换”。
word-pane-refusal-second-bibliography = 此文稿已有参考文献表。更新它即可更新其中的条目。
word-pane-refusal-same-id = Ibis 无法区分两条引用。请刷新列表后重试。
word-pane-refusal-named = { $message }引用：{ $citation }
word-pane-refusal-reference = Ibis 在你的文献库中找不到某条参考文献。
word-pane-refusal-another-work = 此文档已引用了另一篇曾使用该引用键的文献。请在文献库中为新的参考文献设置单独的键，然后重新引用。
word-pane-refusal-citation = 此引用样式无法按要求格式化其中一条参考文献。
word-pane-refusal-locator-not-printed = 此引用样式无法显示你输入的页码或章节。
word-pane-refusal-style-cannot-write = 此引用样式无法格式化文稿中的引用。
word-pane-refusal-stalled = 写入引用连续 30 秒没有进展，Ibis 已停止。请检查文稿后重试。
word-pane-refusal-too-large = 此文稿中的引用数量超过了 Ibis 一次可写入的上限。
word-pane-clues-ready = { $total } 个中有 { $count } 个已就绪
word-pane-clues-cited = { $count ->
   *[other] 已引用 { $count } 个占位符。
}
word-pane-updates-made = { $count ->
   *[other] 已在 Word 中进行 { $count } 处更新。
}
word-pane-no-updates = 无需更新。
word-pane-kept-edited = { $count } 处保留了手动编辑。
word-pane-kept-held = { $count } 处含有修订，已保持原样。请接受或拒绝修订，然后刷新。
word-pane-unprinted = 此样式不显示你输入的页码。Ibis 会保留它们，供能显示页码的样式使用。
word-pane-copied = { $count ->
   *[other] 已将 { $count } 部作品拷贝为 { $format }。
}
word-pane-cited-times = { $count ->
   *[other] 引用 { $count } 次
}
obsidian-byline-pair = { $first }和{ $second }
obsidian-byline-others = { $first }{ row-et-al }
obsidian-picked-count = { $count ->
   *[other] { $count } 条参考文献
}
obsidian-cited-count = 已引用 { $count } 条
obsidian-missing-count = 缺少 { $count } 条
obsidian-no-matches = 没有匹配的参考文献
obsidian-type-to-search = 输入以搜索你的参考文献
obsidian-update-ibis = Ibis：这需要更新版本的 ibis 命令。请更新 Ibis 后重试。
obsidian-not-installed = Ibis：找不到 ibis 命令。请从 ibiscite.org 安装 Ibis，或在此插件的设置中指定命令路径。
obsidian-failed = Ibis：{ $reason }
obsidian-no-citation = Ibis：此参考文献没有引用
obsidian-untitled = 无标题
obsidian-paragraph-unreadable = Ibis 无法读取此段落的引用。
obsidian-not-in-libraries = Ibis：{ $key } 不在你的文献库中。
obsidian-not-in-libraries-to-edit = Ibis：{ $key } 不在你的文献库中，因此无法在此编辑此引用。
obsidian-shared-key = Ibis：你的多条参考文献使用 { $key }，因此无法在此编辑此引用。
obsidian-put-cursor = Ibis：请将光标放在 [@key, p. 4] 这样的引用中以进行编辑。
obsidian-no-note-at = Ibis：{ $path } 处没有笔记。
obsidian-search-placeholder = 按作者、标题、年份或键搜索；可添加页码，例如 p 12
obsidian-edit-placeholder = 添加参考文献，或按 Enter 更新引用
obsidian-key-insert = 插入
obsidian-key-update = 更新
obsidian-key-add = 再添加一条
obsidian-key-open = 打开论文
obsidian-key-differently = 换种方式引用
obsidian-link-note = 链接其笔记
obsidian-key-keep = 保留并继续搜索
obsidian-key-back = 返回搜索
obsidian-key-cancel = 取消
obsidian-chip = { $title }。点按以更改页码或措辞。
obsidian-remove = 移除
obsidian-page-or-place = 页码或位置
obsidian-before = 前置
obsidian-before-example = 参见
obsidian-after = 后置
obsidian-after-example = 着重号为引者所加
obsidian-place-kind = 位置类型
obsidian-author = 作者
obsidian-author-brackets = 括号内
obsidian-author-sentence = 句中
obsidian-author-none = 省略
obsidian-add-another = 再添加一条
obsidian-insert = 插入
obsidian-update = 更新
obsidian-insert-row = 插入 { $citation }
obsidian-update-row = 更新为 { $citation }
obsidian-no-key-to-cite = Ibis：此参考文献没有可用于引用的引用键。
obsidian-missing-details = Ibis：此结果缺少引用详细信息。请重新搜索。
obsidian-no-key = 无引用键
obsidian-author-left-out = 已省略作者
obsidian-chosen = 已选择
obsidian-in-this-note = 在此笔记中
obsidian-recent = 最近
obsidian-note-changed = Ibis：引用期间笔记发生了变化，因此没有插入任何内容。请重试。
obsidian-missing = 不在你的文献库中。
obsidian-missing-keys = 不在你的文献库中：{ $keys }。
obsidian-no-note-named = 没有名为 { $links } 的笔记。
obsidian-zotero-failed = Ibis：Zotero 无法打开 { $key }。
obsidian-view = 参考文献
obsidian-open-a-note = 打开一条笔记以查看其引用的内容。
obsidian-note-unreadable = Ibis 无法读取此笔记的引用：{ $reason }
obsidian-cites-nothing-yet = 此笔记尚未引用任何内容。
obsidian-cites-nothing = Ibis：此笔记尚未引用你文献库中的任何内容。
obsidian-note-cites-nothing = 此笔记尚未引用你文献库中的任何内容。
obsidian-notes-cite-nothing = 这些笔记尚未引用你文献库中的任何内容。
obsidian-notes-heading = 笔记
obsidian-copy-list = 拷贝参考文献列表
obsidian-list-copied = Ibis：已拷贝参考文献列表。
obsidian-insert-list-text = 以文本形式插入参考文献列表
obsidian-partly-read = 此笔记超过 Ibis 一次能读取的长度；后面的引用不会列出。
obsidian-note-link = 笔记
obsidian-template-not-found = Ibis：找不到模板 { $path }。
obsidian-folder-not-note = Ibis：{ $path } 是文件夹，不是笔记。
obsidian-open-note-placeholder = 打开参考文献的笔记：按作者、标题、年份或键搜索
obsidian-no-key-to-name = Ibis：此参考文献没有可用于命名其笔记的引用键。
obsidian-library-files = 文献库文件
obsidian-library-files-about = 要搜索的 .bib、CSL-JSON 或 RIS 文件，每行一个路径：完整路径、以 ~/ 开头的路径，或此仓库中的文件，例如 References/library.bib。留空则使用 Ibis 应用中选择的文献库。
obsidian-zotero-about = 同时搜索本地 Zotero 文献库，无论 Zotero 是否打开。
obsidian-command = ibis 命令
obsidian-command-about = 留空则使用 Ibis 应用自带的命令，或在 PATH 中以及 Ibis 和 Homebrew 的安装位置查找。仅保存在这台电脑上。
obsidian-citations = 引用
obsidian-suggest = 输入时建议参考文献
obsidian-suggest-about = 在笔记中输入触发符会列出匹配的参考文献，最近引用最多的排在前面；按 Enter 会写入 @ 和引用键。如果其他插件也响应 @，请选择 [@ 或 @@。
obsidian-trigger-brackets = 括号内的 [@
obsidian-style = 引用样式
obsidian-style-about = 笔记如何显示引用，以及参考文献面板的列表和“插入参考文献列表”如何写出引用。笔记自身的 csl 和 lang 属性（按 Pandoc 的读法）会在该笔记中取而代之。
obsidian-render = 按样式显示引用
obsidian-render-about = 在阅读视图和实时预览中，按样式在笔记中的显示方式呈现每条引用，例如 (Vale, 2024a, p. 4) 或注释编号。光标进入时会显示源码。
obsidian-reference-notes = 参考文献笔记
obsidian-folder = 文件夹
obsidian-folder-about = “打开参考文献笔记”为每条参考文献保存一条笔记的位置，笔记以其引用键命名。
obsidian-template = 模板
obsidian-template-about = 此仓库中用作每条参考文献笔记起点的笔记，可使用 { $fields } 中的任意字段。留空则使用 Ibis 自带的模板。
obsidian-references-base = 参考文献数据库
obsidian-references-base-about = 上述文件夹中的一个数据库，按年份列出你的参考文献笔记，并有一个按类型分组的视图。首次打开时创建。
obsidian-open-base = 打开数据库
obsidian-insert-citation = 插入引用
obsidian-edit-citation-at-cursor = 编辑光标处的引用
obsidian-insert-live-list = 插入实时参考文献列表
obsidian-insert-list = 插入参考文献列表
obsidian-open-reference-note = 打开参考文献笔记
obsidian-open-references-base = 打开参考文献数据库
obsidian-base-name = 参考文献
obsidian-base-all = 所有参考文献
obsidian-base-by-type = 按类型
obsidian-base-key = 键
obsidian-show-references = 显示此笔记中的参考文献
obsidian-edit-citation = 编辑引用
obsidian-open-note-for = 打开 { $key } 的笔记
obsidian-look-up = 在线查询 { $id }
obsidian-look-up-about = 不在你的文献库中。Ibis 会在添加前显示该条目。
obsidian-online-off = Ibis：在线查询参考文献已关闭。请在 Ibis ›“设置”›“文献库”中打开“在线操作”，然后重试。
obsidian-unwritten = Ibis 无法用此样式写出这条参考文献。其记录可能不完整，例如作者列表以“等”结尾。
obsidian-library-not-found = Ibis：未找到 { $path }，已将其略过。请检查此插件设置中的“文献库文件”。
obsidian-no-library = 未找到任何文献库文件：{ $path }。请检查此插件设置中的“文献库文件”。
obsidian-library-gone = Ibis：有一个文献库文件未找到。请检查此插件设置中的“文献库文件”。
obsidian-stopped-because = Ibis 已停止：{ $reason }
obsidian-stopped-unexpectedly = Ibis 意外停止。请重试，或更新 Ibis。
obsidian-service-off = Ibis：此查询所需的在线服务已关闭。请在 Ibis ›“设置”›“文献库”›“在线服务”中将其打开，然后重试。
obsidian-add-where = Ibis：若要添加参考文献，请在此插件的设置中，在“文献库文件”下指定一个 .bib 文件，或打开 Zotero。
obsidian-add-to = 添加到 { $library }
obsidian-cancel = 取消

obsidian-choose-style = 为此笔记选择引文样式
obsidian-browse-styles = 浏览所有样式
obsidian-style-placeholder = 按名称、学科或期刊搜索引文样式
obsidian-style-default = 使用默认样式（{ $style }）
obsidian-in-use = 正在使用
obsidian-style-set = Ibis：此笔记现在使用 { $style } 样式引用。
obsidian-copy-note = 复制笔记及格式化后的引文
obsidian-note-copied = Ibis：已复制笔记，其中的引文和参考文献均采用 { $style } 样式。
obsidian-left-out = Ibis：此引文格式无法显示页码或引文前后的文字，因此已将其省略。
obsidian-references-heading = 参考文献
obsidian-read-on-computer = 在安装了 Ibis 的电脑上打开一次此笔记，此处也会显示参考文献。
obsidian-no-library-chosen = Ibis：尚未选择文献库。请在 Ibis 应用中选择，或在此插件的设置中指定文献库文件或启用 Zotero。
obsidian-ready = Ibis 已就绪。在笔记中输入 @ 即可引用。
obsidian-did-you-mean = 你是指 { $keys } 吗？
obsidian-use-key = 使用 { $key }
obsidian-key-changed = 已将此笔记中的 { $old } 改为 { $new }。
obsidian-undo = 撤销
obsidian-added = 已将 { $key } 添加到 { $library }。
obsidian-add-undone = 已移除刚添加的 { $key }。
obsidian-flatpak-no-host = Ibis：通过 Flathub 安装的 Obsidian 无法访问 ibis 命令。请在 Flatseal 中允许 Obsidian 与 org.freedesktop.Flatpak 通信，或运行 `flatpak override --user --talk-name=org.freedesktop.Flatpak md.obsidian.Obsidian`。然后重启 Obsidian。
obsidian-quote-from-pdf = 从参考文献的 PDF 中引用
obsidian-quote-reference-placeholder = 搜索要引用的参考文献
obsidian-quote-placeholder = 输入 { $key } 的 PDF 中的文字
obsidian-quote-type-words = 请输入要引用文字中的至少三个字符
obsidian-quote-no-pdf = Ibis：{ $key } 没有 Ibis 能读取文本的 PDF。
obsidian-quote-page = 第 { $page } 页
obsidian-quote-pdf-page = PDF 第 { $page } 页
obsidian-quoted = “{ $quote }”
obsidian-quote-page-unknown = Ibis：此 PDF 没有标明引文位于哪个印刷页码，因此引用中没有页码。请手动添加页码。
obsidian-cited-in = { $count ->
   *[other] 被 { $count } 条笔记引用
}
obsidian-cited-in-none = 此仓库中尚无笔记引用 { $key }。

## The Ibis window

home-open = 打开 Ibis 窗口
home-share-references = 共享这些参考文献
home-document = 此文稿
home-cited = 已引用
home-choose-document = 选择文稿…
home-drop-document = 将 Word、OpenDocument、Markdown、LaTeX 或 Quarto 文件拖放到这里。
drop-one-file = 一次只能拖放一个文件。
drop-unsupported = Ibis 无法使用此文件。请拖放文档、PDF 或文献库文件：{ -library-formats }。
drop-on-library = 要添加这些文献，请打开文献库并将文件拖放到那里。
home-report-changed = 此报告已过时。请重新检查文档。
home-bib-damaged-at = 无法读取第 { $line } 行的条目，Ibis 未更改文件。请修复后重试。
home-check-document-help = 检查文档中的引文或 Python 和 Rust 注释中的引文。
home-reveal-file-help = 在所在文件夹中选中文档。
home-open-link-help = 在浏览器中打开链接。
home-fix-rename-help = 将所示行中的 { $from } 替换为 { $to }。
home-check-library-help = 比较最近引用的版本，检查此文献库中的标识符、姓名和可免费获取的副本。
home-review-help = 写入文件前先查看更改。
home-check-document = 检查文稿
reply-compare = 检查审稿回复…
reply-compare-help = 选择纯文本或 Markdown 格式的回复，将双引号中的句子和行号与此稿件进行比对。
reply-choose = 选择“检查审稿回复”，将引文与此文本文件进行比对。
reply-reveal = 在文件夹中显示回复
reply-copy = 复制替换内容
reply-copy-help = 复制建议的措辞和原稿行号。两个文件都不会更改。
reply-copied = 已复制措辞和行号。
reply-lines = 第 { $first }–{ $last } 行
reply-location = 回复第 { $line } 行
reply-empty = 未找到引文。请用双引号括起引用的句子。
reply-current = 所有引文及其行号均与稿件一致。
reply-review = 请对照稿件检查这些引文。行号从源文件的第一行开始计算。
reply-lines-unverified = 无法核实行号。请检查所示的原稿行号。
reply-unchanged = 措辞一致
reply-moved = 行号已变更
reply-edited = 措辞可能已变更
reply-edited-moved = 行号已变更，措辞也可能已变更
reply-ambiguous = 有多处匹配。请检查稿件。
reply-missing = 未找到匹配的段落。请检查稿件。
home-finish-document = 保存静态副本…
home-export-references = 导出参考文献
home-export-bibtex = 导出 BibTeX…
home-export-ris = 导出 RIS…
home-export-csl-json = 导出 CSL-JSON…
home-export-csv = 导出 CSV…
home-export-cff = 导出 CITATION.cff…
home-export-html = HTML…
home-export-markdown = Markdown…
home-export-text = 纯文本…
home-export-rich-text = 富文本…
home-save-bibliography = 保存参考文献表
home-citation-style = 引用样式
home-review-pack = 检查共享包
home-change-selection = 更改选择
home-open-with = 打开方式…
home-continue-without-files = 不含这些文件，继续
home-pack-total = { $summary } · { $files } 个文件 · { $bytes } 字节
home-pack-unresolved = 已略过未解析的引文 — { $key }
pack-withheld = 为避免在包中包含私人路径，Ibis 省略了 { $reference } 的{ $what }。
home-pack-excluded = 未包含在 { $file } 中 — { $title }
home-pack-no-files = 无可用附件 — { $title }
home-pack-some-files = 部分附件不可用 — { $title }
home-edit-pack = 编辑共享包
home-pack-format = 打包格式
home-pack-folder = 文件夹
home-pack-zip = ZIP
home-share-pack = 共享
home-archive-snapshot = 查找存档快照
home-finding-snapshot = 正在查找存档快照…
home-no-snapshot = Wayback 没有此链接的快照。
online-archive-requested = Wayback 已接受请求。快照链接尚未可用。
home-open-document = 打开文稿
home-reveal-file = 显示文件
home-edit-there = 请在 { $library } 中编辑此参考文献。
home-copy-file = 拷贝文件
home-file-copied = 已拷贝共享包。请将其粘贴到电子邮件、聊天或文件夹中。
home-copy-pack = 拷贝
home-list-copied = 已拷贝阅读清单。可将其粘贴到任何聊天或电子邮件中。
home-include-reference-files = 参考文献文件（.bib、RIS、CSL-JSON、CSV）
home-copy-hint-text = 按 Return 键会将阅读清单拷贝为文本，适用于任何聊天或电子邮件。
home-copy-hint-files = 按 Return 键会将共享包拷贝为一个文件。请将其粘贴到“邮件”、“信息”或访达文件夹中。
home-open-reference = 打开参考文献
home-refresh = 刷新
home-pack-summary = { $references } 条参考文献 · { $attachments } 个附件
home-current-draft = 当前草稿
home-chosen-references = 已选参考文献
home-choose-references = 在选取器中选择
home-save-pack = 保存共享包…
home-start-references = 新建参考文献文件…
home-paste-to-add = 粘贴以添加…
home-reference-input = 请输入标识符、参考文献或标题。
home-add-reference = 添加参考文献
home-references-filename = 参考文献
home-finished-suffix = 定稿
home-cancel = 取消
home-opening = 正在打开…
home-loading-library = 正在读取文献库…
home-checking = 正在检查引用…
home-checking-online = 正在在线检查 DOI…
home-exporting = 正在导出参考文献…
home-finishing = 正在生成静态副本…
home-copying = 正在准备引用…
home-packing = 正在制作共享包…
home-saving = 正在保存…
home-cancelling = 正在取消…
home-cancelled = 已取消。
home-done = 完成。
home-unsupported-document = 请选择纯文本、Word、OpenDocument、Markdown、Quarto、R Markdown、LaTeX 或 Typst 文档，或 Python 或 Rust 源文件。
home-unreadable-document = Ibis 无法读取此文稿。
home-checked =
    { $citations ->
       *[other] { $citations } 条引用
    }{ $findings ->
        [0] {""}
       *[other] {" · "}{ $findings } 条需要注意
    }
home-local-check = 已离线检查。打开“在线操作”即可同时检查 DOI。
home-local-first = 已离线检查。选择“{ home-check-document }”即可同时检查 DOI。
home-incomplete-check = 文稿中有一部分无法检查。
home-check-marker = 无法读取的引用标记
home-check-field = 引用信息已损坏。请重新插入
home-check-missing = { $key } 不在你的文献库中
home-check-ambiguous = { $key } 匹配多条参考文献
home-check-damaged = 无法读取 { $key } 的条目
home-check-renamed = { $key } 现在是 { $current }
home-check-everything = 引用了整个参考文献表
home-check-quote-page = 引文没有页码
home-check-review = 检查 { $key } 的引用
home-check-doi = { $key } 的 DOI 无效
home-check-doi-not-found = Crossref 中没有 { $doi } 的记录
home-check-doi-unavailable = 无法通过 Crossref 检查 { $doi }
home-check-doi-update = Crossref 列出了 { $doi } 的一项更新：{ $update }
home-update-retracted = 撤稿
home-update-partial = 部分撤稿
home-update-withdrawn = 撤回
home-update-corrected = 更正
home-update-concern = 编辑部关切声明
home-update-reinstated = 恢复
home-added-by-ai = AI 请求
home-documents = 文稿
home-needs-attention = 需要注意
home-citations = 引用
home-document-no-citations = 此文稿尚无引用。
home-share-action = 共享…
home-place-paragraph = 第 { $line } 段
home-place-line = 第 { $line } 行
home-review-changes = 审阅更改
home-tidy-file = 整理参考文献文件…
home-show-diff = 显示差异
home-change-added = 已添加
home-change-removed = 已移除
home-change-changed = 已更改
home-change-moved = 已移动
home-applied = 已应用更改。
home-check-link-dead = 链接失效：{ $url }
home-check-link-unavailable = 无法检查此链接：{ $url }
home-check-link-refused = 在线链接规则不允许此链接
home-exported = 已保存参考文献。
home-export-partial = 已保存 Ibis 能导出的参考文献。有些引用需要注意。
home-export-empty = 没有已解析的参考文献可导出。
home-finished = 已保存静态副本，包含 { $citations ->
   *[other] { $citations } 条引用
}和 { $references ->
   *[other] { $references } 条参考文献。
}
home-finish-left = 请检查留在文稿正文之外的标记。
home-finish-markers = 制作静态副本前，请先检查已标记的引用。
home-finish-no-markers = 此文稿没有可转换的引用标记。
home-finish-live = 此文稿的引用已由 Word 或 Writer 保持更新。请在那里添加参考文献列表。在此处制作的副本会在列表中漏掉这些引用。
home-finish-style = 此样式无法为这些引用写出静态副本。
home-finish-destination = 请选择一个与原文稿类型相同的新文件。
home-pages-review = 检查引用页码变动…
home-pages-review-help = 在附件中查找每段引文，选择要更正的引用页码。文稿保持不变。
home-pages-title = 待更正的页码
home-pages-found = { $corrections ->
    [0] 没有可准确更正的页码。
   *[other] 有 { $corrections } 处页码可以更正。
}{ $unresolved ->
    [0] 没有需要你自行核对的引用页码。
   *[other] 还有 { $unresolved } 条引用需要你自行核对。
}
home-pages-save = 更正所选页码并保存副本…
home-pages-save-help = 将每段引文与原文对照，再选择要更正的页码。原文稿保持不变。
home-pages-suffix = 页码
home-pages-saved = { $changed ->
   *[other] 已保存副本，更正了 { $changed } 处页码。
}{ $left ->
    [0] 找到的页码已全部更正。
   *[other] 未选中的 { $left } 处页码保持不变。
}{ $unresolved ->
    [0] 没有需要你自行核对的引用页码。
   *[other] 还有 { $unresolved } 条引用需要你自行核对。
}
home-pages-changed = 上次检查后，文稿、文献库或附件发生了变化，因此未保存任何内容。请重新检查页码。
home-pages-apply = 要保存副本，请重新运行命令，在 --apply 后列出你已核对的每个页码的 ID，并用 --to 指定新文件。
home-pages-limits = 只有紧邻引用标记的引文才能匹配，且只能与带有印刷页码的附件匹配。请为该参考文献添加新版附件，只保留这一版。此处只能检查 Word 和 OpenDocument 文稿，无法更正其中的页码。检查范围不包括文稿引入的其他文件。请将副本与原文稿保存在同一文件夹中，以免指向其他文件的链接失效。
home-pages-unresolved = { $key }，第 { $page } 页：{ $why }
home-pages-unresolved-found = { $key }，第 { $page } 页：{ $why }找到引文的页码：{ $pages }。
home-pages-no-quotation = 此引用标记旁没有可供匹配的引文。
home-pages-several-references = 此引用指向多条参考文献。
home-pages-reference = 无法用此引用键在文献库中确定唯一一条参考文献。
home-pages-not-found = 在附件中找不到这段引文。
home-pages-similar = 仅找到相似的字句或引文的开头。
home-pages-unread = 部分页面或文件无法读取，因此其他位置也可能有这段引文。
home-pages-unknown = 附件中没有引文所在页的印刷页码。
home-pages-several-places = 引文或其页码出现在多个位置。
home-pages-shortened = 引文有删节、经过改写或过短，无法可靠匹配。
home-pages-unwritable = 按当前写法，Ibis 无法安全地更改此页码。
home-pages-document-kind = 请在文稿中自行更正此页码。
home-no-citations = 你引用后，最近的引用会显示在这里。
home-history-off = 最近引用历史已关闭。
home-cited-group = { $document } · { $app }
home-no-reference-link = Ibis 找不到此参考文献可打开的文件或链接。
home-copied = 已拷贝引用。
home-no-draft = 请在选取器中开始一条引用，然后选择“共享这些参考文献”。
library-reloading-unnamed = 正在重新载入文献库…
library-reloaded = 已重新载入 { $name }
library-empty-title = { $name } 中没有参考文献
library-checking = 正在检查文献库…
library-none-chosen = 尚未选择文献库
library-references = { $count ->
   *[other] { $count } 条参考文献
}
library-entries-to-check = { $count ->
   *[other] { $count } 个条目待检查
}
locator-act = 法案
locator-appendix = 附录
locator-article-locator = 条
locator-book = 书
locator-canon = 教规
locator-chapter = 章
locator-column = 栏
locator-elocation = 位置
locator-equation = 公式
locator-figure = 图
locator-folio = 对开页
locator-issue = 期
locator-line = 行
locator-note = 注
locator-opus = 作品号
locator-page = 页
locator-paragraph = 段
locator-part = 部分
locator-rule = 规则
locator-scene = 场
locator-section = 节
locator-sub-verbo = 见词条
locator-supplement = 增刊
locator-table = 表
locator-timestamp = 时间
locator-title-locator = 标题
locator-verse = 诗节
locator-version = 版本
locator-volume = 卷
locator-short-page = 页
locator-short-chapter = 章
locator-short-section = §
locator-short-paragraph = ¶
locator-short-line = 行
locator-short-verse = 诗节
locator-short-volume = 卷
locator-short-book = 书
locator-short-part = 部分
locator-short-figure = 图
locator-short-table = 表
locator-short-note = 注
locator-short-appendix = 附录
locator-short-article-locator = 条
locator-short-canon = 教规
locator-short-column = 栏
locator-short-elocation = 位置
locator-short-equation = 式
locator-short-folio = 对开页
locator-short-issue = 期
locator-short-opus = 作品号
locator-short-rule = 规则
locator-short-scene = 场
locator-short-sub-verbo = s.v.
locator-short-supplement = 增刊
locator-short-timestamp = 时间
locator-short-title-locator = 标题
locator-short-version = 版
locator-short-act = 法案
reader-page-in-view = 当前页
reader-thumbnails = 页面
reader-selection = 已选择文本
reader-region = { $title } 的页面
reader-page-of = PDF 第 { $index } 页，共 { $count } 页
reader-page-unavailable = 无法显示 PDF 第 { $index } 页。
reader-printed-page = 印刷页码
reader-printed-tip = 输入页面上印的页码
reader-no-matches = 没有匹配项
reader-previous-match = 上一个匹配项
reader-next-match = 下一个匹配项
reader-close-find = 关闭查找
reader-recently-cited = 最近引用于
reader-open-in-zotero = 在 Zotero 中打开
verify-command = 检查引用
verify-unsupported-file = 请选择受支持的稿件文件。
verify-in-library = 已在文献库中找到
verify-online = 在线找到，不在文献库中
verify-not-found = 未找到
verify-mismatch = 不匹配
verify-fix = 修复
verify-fixed = 已修复
verify-add = 添加
verify-added = 已添加
verify-copy-original = 拷贝原文
verify-copy-corrected = 拷贝更正后的文本（{ $count }）
verify-copied = 已拷贝
verify-ambiguous = 有多条参考文献匹配
verify-year = 年份不同
verify-doi = DOI 不同
verify-title = 标题不同
verify-page = 页码超出参考文献的范围
verify-number = 没有唯一的参考文献对应此编号
verify-online-unavailable = 无法在线检查此项
verify-references = OpenAlex 列出的参考文献
verify-cited-by = OpenAlex 列出的施引文献
verify-empty = 没有找到引用
verify-empty-clipboard = 剪贴板中没有可检查的文本
verify-incomplete = 有些引用无法读取或检查
writing-cancel = 取消
citations-editor = 从编辑器引用
citations-editor-description = 允许这台电脑上的编辑器通过 Better BibTeX 的“Cite as You Write”打开选取器，并接收你选择的引用。网页无法使用它，也不会有任何内容离开这台电脑。
citations-editor-words = 边写边引 编辑器 端点 端口 网址 cayw cite as you write vs code vscode better bibtex zotero endpoint port url editor
citations-editor-address = 编辑器地址
citations-editor-address-description = 将此地址粘贴到编辑器的“Cite as You Write”网址设置中。任何拥有它的人都可以在这台电脑上打开选取器；关闭再打开会生成新的地址。
citations-editor-copy = 拷贝地址
citations-editor-copied = 已拷贝
citations-editor-port-in-use = Ibis 无法打开编辑器端口，因此开关已关闭。
citations-editor-bad-setting = 无法使用已保存的端点。请关闭再打开以生成新地址。
citations-editor-unavailable = 编辑器地址不可用。请尝试重新打开 Ibis。
citations-unlisted = 自定格式
macos-usage-apple-events = Ibis 会把引注作为可更新的域插入 Word 文档，与 Zotero 的做法相同。
macos-usage-screen-capture = Ibis 会读取你框选区域中的文字，在本机上搜索你的文献库。
macos-service-cite = 用 Ibis 引用
macos-service-doi = 用 Ibis 查找 DOI
intent-open-ibis = 打开 Ibis
intent-open-picker = 打开 Ibis 选取器
intent-open-picker-summary = 打开 Ibis 并搜索 { $query }
intent-control-about = 搜索你的文献库并引用参考文献。
intent-search-references = 搜索参考文献
intent-search-references-summary = 搜索参考文献：{ $query }
intent-cite = 引用参考文献
intent-cite-summary = 以 { $format } 引用 { $references }
intent-cite-rich-text = 以富文本引用参考文献
intent-cite-rich-text-short = 以富文本引用
intent-cite-rich-text-summary = 以 { $format } 将 { $references } 引用为富文本
intent-bibliography = 参考文献的参考文献表
intent-bibliography-summary = 以 { $style } 生成 { $references } 的参考文献表
intent-document-bibliography = 文稿的参考文献表
intent-document-bibliography-summary = 以 { $style } 生成 { $document } 的参考文献表
intent-look-up = 查询 DOI、arXiv ID 或 ISBN
intent-look-up-short = 查询标识符
intent-look-up-summary = 查询 { $identifier }
intent-add-to-library = 添加到文献库
intent-add-to-library-about = 在添加前，先在 Ibis 中审阅一条 BibTeX 条目或标识符。
intent-add-to-library-summary = 将 { $reference } 添加到文献库
intent-check-document = 检查文稿
intent-check-document-summary = 检查 { $document } 中的引用
intent-check-citations = 检查引用
intent-check-citations-summary = 检查 { $text } 中的引用
intent-copy-mcp-setup = 拷贝 MCP 设置
intent-copy-mcp-setup-summary = 拷贝用于 { $app } 的 MCP 设置
intent-search = 搜索
intent-references = 参考文献
intent-format = 格式
intent-style = 样式
intent-document = 文稿
intent-identifier = 标识符
intent-entry-or-identifier = BibTeX 条目或标识符
intent-text = 文本
intent-ai-app = AI 应用
intent-reference = 参考文献
intent-title = 标题
intent-citation-format = 引用格式
intent-bibliography-style = 参考文献表样式
intent-phrase-cite = 用 { $applicationName } 引用参考文献
intent-phrase-cite-rich-text = 用 { $applicationName } 以富文本引用
intent-phrase-bibliography = 用 { $applicationName } 生成参考文献表
intent-phrase-document-bibliography = 用 { $applicationName } 生成文稿的参考文献表
intent-phrase-look-up = 用 { $applicationName } 查询标识符
intent-phrase-add = 向 { $applicationName } 添加参考文献
intent-phrase-check = 用 { $applicationName } 检查文稿
intent-phrase-mcp = 拷贝 { $applicationName } MCP 设置
key-source-bibtex = BibTeX 文件
key-source-csl-json = CSL-JSON 文件
key-source-zotero = Zotero 引用键字段
key-source-zotero-extra = Zotero“其他”字段
key-source-better-bibtex = Better BibTeX
picker-order-style = 按样式排序
key-copy = 拷贝
key-add-to-citation = 添加到引用
key-remove-from-citation = 从引用中移除
delight-library100 = 100 条参考文献。良好的开端。
delight-library1000 = 1,000 条参考文献。扎实的文献库。
delight-library10000 = 10,000 条参考文献。了不起的文献库。
delight-loading = 你的文献库仍在打开中。
delight-citation = { $count ->
    [1] 第一次引用
   *[other] 第 { $count } 次引用
    }
ai-apps-group = 这台电脑上的应用
ai-apps-description = 将 Ibis 连接到这台电脑上的 AI 应用。
ai-apps-words = 代理 连接 断开 移除 手动设置 agents MCP Claude Codex Cursor VS Code Copilot Gemini Antigravity Devin Windsurf LM Studio Zed Cline ChatGPT AI apps connect disconnect remove manual setup
ai-apps-empty = 这台电脑上没有找到受支持的 AI 应用。
ai-apps-refresh = 刷新
ai-apps-not-connected = 未连接
ai-apps-connected = 已连接。请在该应用中开始新的会话以使用 Ibis。
ai-apps-stale = ibis 命令已移动或丢失。
ai-apps-different = 此应用有另一个 Ibis 连接。请审阅下面的替换内容。替换时 Ibis 会保存备份。
ai-apps-plugin = 通过 Ibis 插件连接。
ai-apps-connect = 连接
ai-apps-disconnect = 断开连接
ai-apps-repair = 修复
ai-apps-replace = 替换连接
ai-apps-command-needed = 请将 Ibis 安装在固定位置并重新打开，以连接此应用。
ai-apps-claude-connected = 已连接。Ibis 找不到 Claude Code 可执行文件，无法移除此连接。
ai-apps-claude-command-missing = Ibis 找不到 Claude Code 可执行文件。请安装 Claude Code 并刷新以管理此连接。
ai-apps-claude-replace = Claude Code 有另一个 Ibis 连接。请审阅下面的替换内容。
ai-apps-changed = 该应用的设置已更改。请审阅更新后的连接，然后重试。
ai-apps-action-unavailable = 此操作已不再适用于该连接。
ai-apps-connected-outcome = Ibis 已连接到 { $app }。
ai-apps-connected-unrecorded = Ibis 已连接到 { $app }，但无法在自己的设置中记录，因此无法显示是谁允许了此连接。请断开连接后重新连接以记录。
ai-apps-permissions-off = { $app } 仍处于连接状态，但 Ibis 无法在此恢复其权限，因此这些权限已关闭。请在下方重新打开。
ai-apps-unrecorded = Ibis 无法更新自己的设置，因此 { $app } 仍保持连接。请检查 Ibis 的设置文件夹是否可写，然后重试。
ai-apps-removed-outcome = 已从 { $app } 移除 Ibis 连接。
ai-apps-copy = 拷贝手动设置
ai-apps-manual-setup = 手动设置
ai-apps-setup-description = 将 Ibis 服务器条目粘贴到其他 MCP 应用的设置中。
ai-apps-setup-unavailable = 请将 Ibis 安装在固定位置并重新打开，以拷贝设置。
ai-apps-failed-detail = 无法更改 AI 应用连接。{ $detail }
ai-apps-previous-restored = 无法替换 { $app } 中的 Ibis 连接，因此 Ibis 已恢复之前的连接。{ $detail }
ai-apps-previous-lost = 无法替换 { $app } 中的 Ibis 连接，Ibis 也无法恢复之前的连接。副本已保存在 { $copy }。若要重新添加，请在终端中运行 { $command }。{ $detail }
ai-apps-cause-permission = 权限被拒绝
ai-apps-cause-read-only = 文件为只读
ai-apps-cause-read-only-disk = 磁盘为只读
ai-apps-cause-in-use = 另一个程序正在使用它
ai-apps-cause-full = 磁盘已满
ai-apps-cause-system = 系统错误 { $code }
ai-apps-reveal-config = 显示配置
ai-apps-search-and-cite = 搜索和引用
refusal-edits-disabled = 此应用无法对此文献库提出修改建议。请在“AI 应用”中检查其权限。
recovered-undo-done = 已撤销对 { $file } 的更改。
recovered-undo-ready = 撤销操作在更改 { $file } 之前中断。你可以重试。
recovered-undo-changed = 撤销操作开始后，文献库发生了变化。请检查 { $file } 中的条目。Ibis 不会再次尝试撤销。
ai-edit-setting = 对此文献库提出修改建议
ai-edit-setting-line = 在“AI 请求”中查看标题和年份的修改建议。只有你可以应用这些修改。
ai-edit-title = { $app } 建议修改 { $key }
ai-edit-applied = 你已将 { $app } 建议的修改应用于 { $key }
ai-edit-message = { $library } · { $field }
    修改前: { $before }
    修改后: { $after }
ai-edit-apply = 应用修改
ai-edit-decline = 拒绝
ai-add-setting = 添加参考文献
ai-add-setting-line = 每次添加参考文献前，Ibis 都会请你确认。
ai-add-verified = 目录中找到了与此标识符匹配的文献。
ai-add-manual = 从手动配置的应用添加参考文献
ai-add-review = AI 请求
ai-add-review-count = { $count ->
   *[other] { $count } 项 AI 请求待审阅
}
ai-add-keep = 保留
ai-add-remove = 移除
ai-add-keep-all = 保留所有已验证的条目
ai-add-review-previous = 上一个
ai-add-review-next = 下一个
ai-add-confirm-title = { $app } 想要添加一条参考文献
ai-add-confirm-message = 此请求尚未更改 { $library }。
    选择“添加”会为“{ $reference }”新建一条记录。
    { $reason }
ai-add-confirm-yes = 添加
ai-add-confirm-no = 不添加
ai-add-no-identifier = 该应用没有提供 DOI、ISBN 或其他编号，因此 Ibis 无法核对这条文献。
ai-add-online-off = 在线操作已关闭，因此 Ibis 无法核实此参考文献。
ai-add-no-match = Ibis 找不到匹配的目录记录。
ai-add-lookup-unavailable = Ibis 无法通过目录核实此参考文献。
ai-add-conflicting-title = 目录返回的标题与提供的标题不同。
ai-add-receipt = { $app } 添加了 { $reference }
ai-add-zotero-authorize = 询问 Zotero
ai-add-zotero-authorized = Ibis 可以向 Zotero 添加参考文献。
ai-apps-online = 在线查询
ai-apps-allow-once = 允许一次
ai-apps-remember = 记住
ai-apps-recent = 最近的请求
ai-apps-log-queries = 在活动日志中包含查询文本
ai-apps-connect-for-controls = 重新连接此应用，以单独设置其权限。
ai-apps-use-default = 使用默认
ai-apps-granted-settings = 你在 Ibis 设置中允许了此项
ai-apps-granted-cli = 你在命令行中允许了此项
ai-apps-propose-outputs = 提议插入和导出
ai-apps-propose-outputs-line = 在选取器中审阅提议的引用，并选择导出的保存位置。

## Menus, notices and errors

-library-formats = BibTeX、BibLaTeX、CSL-JSON、RIS、CSV 或 EndNote XML
# The list of every command (Cmd+K or Ctrl+K, and >): one name wherever it is mentioned.
-commands-name = 命令
ai-apps-failed = 无法更改 AI 应用连接。请检查该应用的设置和文件夹权限，然后重试。
app-share-page-title = 阅读清单
app-share-page-import = References.bib 可将这些参考文献载入 Zotero、EndNote 或其他任何文献管理器。
app-share-page-ris = References.ris 可将它们载入能读取 RIS 的文献管理器。
app-window-picker = Ibis 选取器
app-window-settings = Ibis 设置
app-open-link-title = 打开链接
app-update-offer-title = 有可用的更新
app-loss = 此输出无法完整显示{ $what }。
    .named = 此输出无法完整显示 { $reference } 的{ $what }。
app-tray-open = 打开 Ibis
app-tray-open-shortcut = 打开 Ibis（{ $shortcut }）
app-tray-retry = 重试
app-tray-update = 检查更新…
app-tray-help = 帮助
app-tray-shortcuts = 键盘快捷键
app-tray-whats-new = 新功能
app-tray-problem = 报告问题…
app-tray-idea = 提出建议…
app-tray-open-file = 打开 { $name }
app-service-needs-passage = 请选择一小段文字来搜索参考文献。
app-service-needs-doi = 请选择一个要查询的 DOI。
app-tray-library = 文献库
app-tray-version-copy-failed = 无法拷贝版本。请重试。
app-library-file-unavailable = 无法读取文献库文件
app-library-file-online-only = 文献库文件仅存储在云端；请先将其下载到这台电脑
app-library-file-changing = 文献库文件仍在保存中；保存完成后请重试
app-library-file-permission = Ibis 无权打开文献库文件；请检查其权限
app-library-file-moved = 文献库文件已被移动、重命名或删除
app-library-file-timed-out = 文献库文件未能及时读取完毕
app-library-file-invalid = 文献库文件不包含有效的参考文献数据
app-library-file-too-large = 文献库文件大于 64 MiB；请将其拆分为较小的文件，或将文献库保存在 Zotero 中
app-library-file-unfinished = 文献库文件包含未完成的条目
app-library-work-limit = 文献库超出了载入工作量上限；请将其拆分为较小的文件，或将文献库保存在 Zotero 中
app-library-file-not-utf8 = 文献库文件不是 UTF-8 文本；请将其另存为 UTF-8
app-library-zotero-sharing-off = Zotero 已打开，但没有与其他应用共享你的文献库
app-library-zotero-profile-needed = 请选择要读取的 Zotero 配置文件
app-library-zotero-closed = Zotero 关闭时无法读取其文献库
app-library-zotero-not-found = 这台电脑上没有找到 Zotero 文献库
app-library-zotero-no-space = 可用空间不足，无法在 Zotero 关闭时读取它；请释放一些空间或打开 Zotero
app-library-zotero-online-only = Zotero 的文献库文件仅存储在云端；请将其下载到这台电脑，或打开 Zotero
app-library-zotero-cancelled = 读取 Zotero 已取消
app-library-zotero-work-limit = 读取 Zotero 超出了工作量上限
app-library-zotero-newer = 此 Zotero 数据库的版本比 Ibis 能读取的更新
app-library-zotero-group-not-found = 找不到所选的 Zotero 群组文献库；请确认你仍是其成员
app-library-zotero-try-again = 暂时无法读取 Zotero；请重试
app-library-not-refreshed = 无法刷新文献库；保留上次载入的参考文献。
app-command-shared-citation-key = 引用键 `{ $key }` 属于多条参考文献
app-command-citation-too-large = 此引用的文本太多。请缩短其字段或移除参考文献。
app-failure-find-zotero = 无法检查 Zotero。
app-project-error-invalid-name = 请为项目设置 1 到 80 个字符的名称，且不含控制字符。
app-project-error-duplicate-name = 已有项目使用该名称。请选择其他名称。
app-project-error-not-found = 该项目已不可用。请重新选择项目。
app-project-error-too-many = Ibis 最多可记住 64 个项目。请先移除一个再添加。
app-project-error-invalid = 项目定义无效。请检查“设置”。
app-settings-error-unreadable = 无法读取或保存设置文件。
app-settings-error-newer = 设置由较新版本的 Ibis 写入。更改前请先更新 Ibis。
app-settings-error-read-only = 设置为只读。请先让设置文件可写，然后重试。
app-reference-number = 参考文献 { $number }
app-settings-error-changed = 保存时设置发生了变化。请重试。
app-settings-error-busy = 另一个 Ibis 正在保存设置。请等待其完成后重试。
app-settings-error-document-format = 请为文稿选择样式。
app-settings-error-key-format = 请为 LaTeX、Markdown 和 Obsidian 选择键格式。
app-project-error-context-unavailable = 无法读取文稿的参考文献和引用样式。请重试。
app-project-error-invalid-context = 请在文稿中以纯值形式指定一个参考文献文件和一个 CSL 样式。
app-project-error-ambiguous-context = 有多个项目匹配此参考文献和引用样式。请按名称选择项目。
session-remove = 移除
session-copy = 拷贝参考文献表
problem-empty-selection = 没有可引用的内容。
problem-too-many-items = 一条引用最多可包含 { $count } 条参考文献。
problem-invalid-locator = 请更正此参考文献的页码或位置。
    .named = { $reference } 的页码或位置为空或包含控制字符。
problem-invalid-rich-text = 请更正此参考文献前后的文本。
    .named = { $reference } 前后的文本包含 Ibis 无法写出的字符。
problem-output-too-large = 引用太大，无法写出。
problem-unsupported-form = 此输出无法写出所选的引用形式。
    .app-named = { $reference }：{ $form } 无法在此输出或分组中表示。
    .named = { $output } 无法以此形式或这些选项写出 { $reference }。
    .app = 请选择“括号内的姓名”、单独引用它，或选择其他输出。
    .bibliography = 请从此列表中移除此样式无法写出的参考文献。
problem-missing-item = 引用期间此参考文献已被移除。
    .named = 引用期间 { $reference } 已更改或被移除。
    .app = 请重新搜索。
problem-changed-item = 引用期间此参考文献已更改。
    .named = 引用期间 { $reference } 已更改。
    .app = 请重新搜索。
problem-missing-key = 此参考文献没有引用键。
    .named = { $reference } 没有引用键。
    .app = 请在文献库中为它设置一个键（在 Zotero 中为“Citation Key”字段或 Better BibTeX），或选择一种样式。
problem-missing-details = 此参考文献尚无可引用的详细信息。请在其文献库中添加。
    .named = { $reference } 尚无可引用的详细信息。
    .app = 请在其文献库中为它添加标题或作者。
problem-ambiguous-key = 有多条参考文献共用此引用键。
    .named = 有多条参考文献共用 { $reference } 的引用键。
    .app = 请在文献库中为每条参考文献设置唯一的键。
problem-conflicting-key = 此参考文献的引用键相互冲突。
    .named = { $reference } 在其文献库中有多个引用键。
    .app = 请在文献库中只保留一个，或选择一种样式。
problem-invalid-key = 此输出无法写出该参考文献的引用键。
    .named = { $reference } 的引用键中有 { $output } 无法写出的字符。
problem-ris-name = RIS 无法保留 此文献 中的名称，因为它会在逗号处分隔名称。
    .named = RIS 无法保留 { $reference } 中的名称，因为它会在逗号处分隔名称。
problem-unsupported-output = 此引用输出不可用。
    .named = 没有样式 { $output }。
problem-unsupported-timestamp = 此引用格式无法包含时间戳。请选择其他格式。
problem-invalid-locale = 此引用语言不可用。
    .named = 该引用语言不可用。
problem-cancelled = 引用已取消。
problem-formatter-unavailable = 暂时无法写出引用。
    .named = 暂时无法写出引用。请重试。
problem-annotation-mismatch = 此注释属于另一条参考文献。
    .named = 为 { $reference } 提供的注释属于另一条参考文献。
problem-not-citable = 此条目不能作为参考文献引用。
    .named = { $reference } 不是参考文献（例如笔记），因此无法引用。
problem-not-from-zotero = 此参考文献不是从 Zotero 读取的。
    .named = { $reference } 不是从 Zotero 文献库读取的，因此 Zotero 找不到它。
    .app = 请从你的 Zotero 文献库引用它，或选择其他输出。
problem-missing-doi = 所选参考文献中有一条没有可用的 DOI。
    .named = { $reference } 没有可用的 DOI。
    .app = 请在引用格式菜单中选择 BibTeX。
citation-details-locator-type = 定位类型
citation-details-prefix = 前置文本
citation-details-suffix = 后置文本
citation-details-form = 显示为
output-name-pandoc-bare = 不带方括号的 Pandoc
output-name-keys = 仅键
output-name-doi-links = DOI 链接
output-name-scannable-cite = Zotero RTF/ODF 扫描
output-name-chicago-author-date = 芝加哥（著者-出版年）
output-name-chicago-notes-bibliography = 芝加哥（注释）
output-name-gb-numeric = GB/T 7714（顺序编码制）
output-name-gb-author-date = GB/T 7714（著者-出版年制）
output-name-gb-note = GB/T 7714（注释）
import-preflight-title = 检查导入文件
import-preflight-help = 查看 Ibis 可以从 BibTeX、RIS 或 EndNote XML 文件中导入哪些条目。
import-preflight-choose = 选择导入文件
import-preflight-count = 接受 { $accepted } 个 · 拒绝 { $rejected } 个
import-preflight-more = 另有 { $count } 个被拒绝的条目
import-preflight-incomplete = 读取器已达到上限。仍有一些条目需要检查。
import-preflight-line = 第 { $line } 行
import-preflight-entry = 未命名条目
import-preflight-duplicate = 此引用键或记录标识重复
import-preflight-placeholder = 此引用键是占位符
import-preflight-too-large = 此条目太大，无法读取
online-doi-no-updates = { $doi } — Crossref 未列出撤稿或更正。
online-catalogue-choices = 请从 { $source } 选择一条记录。用 --json 保存查询结果，然后将完整标识符填入 ibis add --choice ID --bib refs.bib < results.json 中的 ID 位置。
    { $works }
online-lookup-choices = 以下文献与你输入的词相符。请用标识符查询你要的那一条：
    { $works }
online-doi-not-found = { $doi } — Crossref 中没有此 DOI 的记录。
online-doi-unavailable = { $doi } — Ibis 无法通过 Crossref 检查此 DOI。
online-doi-invalid = { $doi } — 这不是有效的 DOI。
online-doi-updates = { $doi } — Crossref 列出了：{ $updates }。引用前请查看出版者的通知。
online-update-notice = { $update }通知
online-update-related = { $update }（{ $doi }）
later-citation = 论文 { $doi } 发表于 { $published }，引用了 { $cited }。据 Retraction Watch 记录，被引文献已于 { $withdrawn } 撤回。请查看论文是如何引用该文献的。
later-citation-direct = { $finding } 你的文档也直接引用了 { $cited }。
later-citation-indirect = { $finding } Ibis 未在你的文档中找到对 { $cited } 的直接引用。
online-oa-free = { $doi } — 一份免费副本（{ $version }）：{ $url } 请确认全文是你所引用的版本。
online-oa-closed = { $doi } — Unpaywall 知道此作品，但没有找到免费副本。
online-oa-not-found = { $doi } — Unpaywall 中没有此 DOI 的记录。
online-oa-unavailable = { $doi } — Ibis 无法通过 Unpaywall 检查此 DOI。
review-invalid-doi = { $key } — DOI { $value } 无效。
review-invalid-isbn = { $key } — ISBN { $value } 的校验位不正确。
review-doi-not-found = { $key } — doi.org 不认识 DOI { $value }。
review-doi-tidied = { $key } — 请将 DOI 写为 { $value }。
review-doi-found = { $key } — Crossref 中有一部标题和年份完全相同的作品：DOI { $value }。
review-names = { $key } — ORCID 提供了更完整的姓名：{ $value }。
review-nothing = 无需更改。
review-offline = 仅在本地检查。打开“在线操作”和 Crossref，即可通过 doi.org 和 Crossref 检查。
review-not-checked = { $count ->
   *[other] 有 { $count } 部作品未在线检查。请稍后再次运行检查。
}
review-held-back = { $count ->
   *[other] 有 { $count } 个标题看起来像文件路径，因此未发送。
}
source-warning-zotero-newer-than-tested = Zotero 的版本比此版本 Ibis 测试过的更新。结果看起来正确，但请在方便时更新 Ibis。
source-warning-cloud-synced-directory = 文献库位于云同步文件夹中，因此更改可能会延迟。
source-warning-citation-keys-unavailable = 无法读取 Better BibTeX 键，因此 Zotero 中没有“Citation Key”字段的条目没有键。
source-warning-syntax = 有一个条目无法读取，因此 Ibis 跳过了它。
source-warning-duplicate-key = 有多个条目使用相同的键或 ID，因此 Ibis 会全部跳过。
source-warning-repeated-key = 前面的条目已使用相同的键，因此 Ibis 与 LaTeX 一样使用那一条。
source-warning-field = 有一个字段无法完整转换；请检查此条目。
source-warning-work-limit = 文献库太大，无法完整读取。
source-warning-invalid-attachment = 有一个附件链接无效。
source-warning-pdfs-not-kept = 此文件夹中有 Ibis 尚未保存的 PDF。
choice-use-zotero = 使用 Zotero
choice-library-file = 选择文献库文件…
bib-change-apply = { $count ->
   *[other] 应用 { $count } 处更改
}
bib-change-changed = { $count ->
   *[other] 已更改 { $count } 个条目
}
bib-change-added = { $count ->
   *[other] 已添加 { $count } 个条目
}
bib-change-removed = { $count ->
   *[other] 已移除 { $count } 个条目
}
bib-change-moved = { $count ->
   *[other] 已移动 { $count } 个条目
}
bib-change-outside = 条目之外的文本有更改。
bib-change-none = 没有更改。
loss-locator = 页码或位置
loss-prefix = 前置文本
loss-suffix = 后置文本
loss-author-suppression = 省略的作者
loss-rich-text = 文本格式
loss-publisher = 出版者
loss-original-publisher = 原出版者
loss-event = 活动
loss-title = 标题
loss-name = 贡献者姓名
loss-order = 参考文献的顺序
form-normal = 括号内的姓名
form-narrative = 正文中的姓名
form-author-only = 仅姓名
form-year-only = 仅年份
form-full = 完整参考文献
form-bibliography-only = 参考文献列表
notice-needs-document-context = 此样式会在整篇文稿中为引用编号或放置注释，而 Ibis 看不到整篇文稿。请在文稿中检查结果。
notice-reference-entry = 这是完整的参考文献条目。
notice-full-first-note = 这是首次注释使用的完整形式；同一作品的后续注释通常较短。
notice-year-suffix-withheld = 其中两部作品的作者和年份相同。请在文稿中添加年份字母（例如 2026a 和 2026b），因为它们取决于整个参考文献列表。
notice-input-language-unsupported = Ibis 无法识别这种语言的定位词。请用英文给出页码或位置，例如“p. 12”。
undo-removed = 已移除 { $reference }
peek-type = 类型
error-usage = 命令无效。
error-bad-input = 请检查输入内容后重试。
error-timed-out = Ibis 未能及时响应。
error-already-delivered = Ibis 已发送此引用以供插入。再次发送前，请先检查文稿。
error-resource-limit = 请求或其结果太大。
error-newer-format = 此数据由较新版本的 Ibis 写入。请更新 Ibis。
quote-found-printed-page = 在 PDF 第 { $page } 页找到，印刷页码为 { $label }。
quote-found-unknown-page = 在 PDF 第 { $page } 页找到。此 PDF 未注明对应的印刷页码，请手动添加。
quote-found-supplied-page = 在 PDF 第 { $page } 页找到。印刷页码未知。按提供的页码 { $label } 引用。
quote-found-across-pages = 跨 PDF 第 { $page } 页和第 { $next } 页找到，印刷页码为 { $label }。
pdf-index-queued = PDF · { $queued } 个已排队，{ $known } 个已排队或已建立索引，{ $unavailable } 个不可用。
pdf-index-status = PDF 索引 · { $waiting } 个等待中，{ $ready } 个已就绪，{ $failed } 个失败。
pdf-index-ocr = 当前 PDF 已识别 { $total } 页中的 { $page } 页。
warning-source-field = { $reference } 的一个字段无法完整转换。请在文献库中检查。
warning-sentence-case-expected = APA 要求 { $reference } 的标题使用句首大写。其大小写按存储内容保留，请在文稿中检查。
row-item-type =
    { $type ->
        [article] 文章
        [article-journal] 文章
        [article-magazine] 文章
        [article-newspaper] 文章
        [book] 图书
        [chapter] 章节
        [dataset] 数据集
        [entry-dictionary] 词条
        [entry-encyclopedia] 词条
        [manuscript] 手稿
        [paper-conference] 论文
        [patent] 专利
        [post] 帖子
        [post-weblog] 帖子
        [report] 报告
        [review] 评论
        [review-book] 评论
        [software] 软件
        [speech] 演讲
        [standard] 标准
        [thesis] 学位论文
        [webpage] 网页
       *[other] {""}
    }

## The Demo's way in. Its scenes follow once the Demo settles.

demo-title = Ibis 演示
demo-line = 用示例参考文献试用 Ibis。这里的操作不会更改你自己的文献库或设置。
reason-zotero-web-key-needed = 请在“设置”›“文献库”中添加你的 zotero.org API 密钥。
reason-zotero-web-key-refused = zotero.org 不接受你的 API 密钥。它可能输入有误、已被删除，或不再有权读取此文献库。请在“设置”›“文献库”中添加新密钥。
reason-store-locked = 密码库已锁定。请解锁或替换已保存的密钥。
reason-store-denied = 密码库拒绝了访问请求。请检查应用权限。
reason-store-unavailable = 系统密码库不可用。请检查它是否正在运行。
reason-store-ambiguous = 此账号有多个密钥。请先移除它们，再添加一个密钥。
reason-store-failed = 密码库未能完成请求。请先检查账号再重试。
reason-zotero-web-unfinished = zotero.org 同步尚未完成。Ibis 会在下次同步时继续。
app-library-zotero-web-key-needed = 请在“设置”›“文献库”中添加你的 zotero.org API 密钥
app-library-zotero-web-key-refused = zotero.org 不接受你的 API 密钥；它可能输入有误、已被删除，或不再有权读取此文献库
app-library-zotero-web-unfinished = zotero.org 同步尚未完成。Ibis 会在下次同步时继续
app-library-zotero-web-offline = 无法连接 zotero.org；请检查网络连接
app-library-zotero-web-busy = zotero.org 要求 Ibis 稍后再同步
app-library-zotero-web-not-found = zotero.org 上没有这个文献库，或你的密钥无法访问它
app-library-zotero-web-try-again = 暂时无法读取 zotero.org；请重试
picker-native-zotero-web = zotero.org
settings-zotero-web-my-library = 我的文献库
settings-zotero-web = zotero.org
settings-zotero-web-line = 无需 Zotero 应用即可使用你的 zotero.org 文献库。Ibis 用你的密钥读取它们，并在这台电脑上保留副本以便离线使用。只读。
settings-zotero-web-key = API 密钥
settings-zotero-web-key-line = Ibis 将密钥保存在这台电脑的密码存储中，绝不写入其设置文件。只读密钥即可。
settings-zotero-web-key-saved = 已保存在这台电脑上
settings-zotero-web-key-none = 未添加
account-identity = { $name } · 密钥 ID { $id }
account-uploads = 上传账号
account-zenodo = Zenodo（正式环境）
account-zenodo-sandbox = Zenodo 沙盒
account-gist = GitHub Gist
account-manage = 管理令牌
account-sandbox-help = 请使用仅有 deposit:write 权限的沙盒令牌。正式环境令牌单独保存。
account-gist-help = 请使用仅有 gist 权限的 GitHub 令牌。任何持有链接的人都能阅读秘密 Gist。
settings-zotero-web-key-placeholder = 粘贴你的密钥
settings-zotero-web-key-add = 添加密钥
settings-zotero-web-key-replace = 替换密钥
settings-zotero-web-get-key = 在 zotero.org 创建密钥
settings-zotero-web-get-key-button = 打开 zotero.org
settings-zotero-web-forget = 移除密钥
settings-zotero-web-forget-line = 从这台电脑移除密钥。你在 zotero.org 上的文献库保持不变。
settings-zotero-web-forget-button = 移除
settings-zotero-web-libraries = 文献库
settings-zotero-web-libraries-line = 打开要搜索和引用的文献库。第一个会替换你当前使用的文献库，可撤销。
settings-zotero-web-unreachable = 无法列出你的文献库
settings-zotero-web-sync = 上次同步
settings-zotero-web-sync-line = Ibis 每隔几分钟向 zotero.org 查询更改，只获取有变化的内容。请在 Zotero 或 zotero.org 上编辑文献。
settings-zotero-web-sync-button = 立即同步
settings-zotero-web-syncing = 正在与 zotero.org 同步…
settings-zotero-web-never = 尚未同步
settings-zotero-web-row-line = 无需 Zotero 应用即可使用你在 zotero.org 上的文献库。
settings-zotero-web-set-up = 设置…
choice-use-zotero-web = 使用 zotero.org…

-proposal-choose-library = 使用 `libraries` 查看已打开且可写入的文献库，或请用户打开一个。
-proposal-edit-input = 请修改提案后重试。
-cli-name-library = 用 --file PATH、--zotero 或 --zotero-group ID 指定文献库
about-idea = 提出建议
ai-add-mcp-pending = 正在等待用户在 Ibis 中确认。
ai-add-mcp-writing = Ibis 正在检查文献是否已添加到文献库。
ai-add-mcp-added = Ibis 已添加参考文献。
ai-add-mcp-rejected = 请求已关闭，未添加文献。
ai-add-mcp-removed = 用户已在 Ibis 中移除所添加的文献。
ai-apps-attachments = 读取文件
ai-apps-highlights = 读取你的高亮和批注
ai-apps-highlights-line = 你在 Zotero 的 PDF 中标记和写下的内容。仅在已开启“读取文件”的文献库中有效。
ai-apps-highlights-manual = 允许手动配置的应用读取你的高亮和批注
ai-apps-attachment-defaults = 默认文件访问权限
app-share-page-pdfs = 随附文件位于 Attachments 文件夹中。
app-tray-update-ready = 更新到 Ibis { $value }…
attachment-text-outside-label = 读取文献库文件夹外的附件
attachment-text-outside-description = 允许读取和打包文献库指定的本机任意位置的附件，包括文献库和 Zotero 文件夹外的文件。你授权的 AI 应用也能读取这些文件。无论此选项是否开启，你都可以自行打开或显示任何位置的文件。使用他人提供的 .bib 文件时，请保持关闭。
language-name-en-US = English
language-name-ar = العربية
language-name-zh-Hans = 简体中文
language-name-es = Español
language-name-ja = 日本語
libreoffice-addon-document = 请用 --document 指定现有的 .odt 文件。
libreoffice-addon-position = 请将 --at 与 insert 或 bibliography 一起使用，并指定正整数段落编号。
libreoffice-addon-program = 需要自带 Python 的 LibreOffice。请将 LIBREOFFICE_PROGRAM 设为其程序文件夹。
libreoffice-addon-close = Writer 自动化进程未能正常关闭。
libreoffice-addon-reply = Writer 自动化进程未返回响应就已结束。
libreoffice-addon-format = 该文件不是 Writer 文本文档。
libreoffice-addon-start = LibreOffice 独立实例未启动。
libreoffice-addon-open = Writer 无法打开文档。
libreoffice-addon-read-only = Writer 以只读方式打开了文档。请在其他应用中关闭该文档并检查权限。
libreoffice-addon-paragraph = 指定位置没有正文段落。
libreoffice-addon-field-changed = Writer 域在保存前已更改。
libreoffice-addon-no-citation = 未能及时收到 Ibis 选取器发送的引用。请重新选择。
libreoffice-addon-unfinished = LibreOffice 未完成更改。请检查文档后重试。
libreoffice-addon-open-first = 请先打开 Writer 文档。
libreoffice-addon-automation = Writer 自动化失败（{ $kind }）。
libreoffice-addon-add-citation = 添加引用…
libreoffice-addon-add-bibliography = 添加参考文献表
libreoffice-addon-refresh = 更新引用
libreoffice-addon-restyle = 更改文稿样式…
libreoffice-addon-change = 编辑引用…
libreoffice-addon-save-for-word = 为 Word 保存副本…
libreoffice-addon-step-insert = 添加引用
libreoffice-addon-step-bibliography = 添加参考文献表
libreoffice-addon-step-refresh = 更新引用
libreoffice-addon-step-change = 编辑引用
libreoffice-addon-no-ibis = Ibis 尚未安装，或此扩展找不到它。请从 ibiscite.org 安装 Ibis 后重试。
libreoffice-addon-no-picker = 无法打开 Ibis 选取器。请打开 Ibis，然后按下快捷键。
libreoffice-addon-failed = Ibis 未能完成操作。未做任何更改。
libreoffice-addon-selection = 请将光标放在正文或脚注中，然后重试。
libreoffice-addon-not-in-citation = 请将光标放在引用中，然后重试。
libreoffice-addon-kept-edited = 你手动修改过某条引用或参考文献表，因此 Ibis 将其保留原样。要让 Ibis 重新写入，请选择“更新引用”。
libreoffice-addon-restore-edited = 你手动修改过某条引用或参考文献表，因此 Ibis 将其保留原样。要用 Ibis 写入的内容替换你的修改吗？
libreoffice-addon-kept-held = 某条引用或参考文献表的文字中有待接受或拒绝的修订、脚注或图片，因此 Ibis 将其保留原样。请先处理，再选择“更新引用”。
libreoffice-addon-copied = 有些文字看起来像引用，但不可更新，因此 Ibis 将其保留原样。LibreOffice 会把复制的引用粘贴为纯文本。需要可更新的引用时，请在该处重新引用这条文献。
libreoffice-addon-file-kept = Ibis 未能让此文件中的引用在 Writer 中可更新。请在存为其他格式之前选择“更新引用”。
libreoffice-addon-word-plain = Ibis 未能让引用保持可更新状态，因此 Word 文件中的引用是纯文本。请在关闭文稿前重新保存。如果仍然不行，请将文稿存为 .odt，它能让引用保持可更新。
libreoffice-addon-word-beside = 这次保存之前的文件仍有可更新的引用。Ibis 已把它保留在同一位置：
libreoffice-addon-word-held = 在 Word 文件中，某条引用或参考文献表是纯文本，因为其中有脚注、图片或字段。在打开的文稿中它仍可更新。要保持可更新，请同时将文稿存为 .odt。
libreoffice-addon-format-plain = 此文件格式无法保存可更新的引用，因此文件中的引用是纯文本。要让引用保持可更新，请将文稿另存一份 .odt 或 .docx。

home-check-library = 检查文献库
home-pack-numbered = 编号
home-share-link = 以链接共享
home-share-link-help = Ibis 会将包保存到此云端文件夹并打开共享菜单。云服务会生成链接。任何获得链接的人都能打开包及其中的 PDF。
home-include-pdfs = 包含附件
home-checking-identifiers = 正在检查 DOI 和 ISBN…
home-checking-names = 正在向 ORCID 查询更完整的姓名…
home-checking-free-copies = 正在查找免费副本…
home-free-copy = “{ $title }”的免费副本
home-twice = “{ $title }”在此文献库中不止一条
home-twice-keys = “{ $title }”在此文献库中不止一条：{ $keys }
home-uploading = 正在上传包…
home-uploaded-gist = 已创建包含 { $files } 个文件的秘密 Gist。它不会公开列出，但任何获得链接的人都能阅读。
home-upload-draft = 在 { $account } 上创建草稿
home-upload-gist = 创建秘密 Gist
home-review-gist = 以下文本文件将发送到 { $account }。Gist 不能包含 PDF。此 Gist 不会公开列出，任何持有链接的人都能阅读。
home-review-draft = 将向 { $account } 发送未发布的草稿。发布前仅你可见。请只添加获准分享的文件。
home-upload-setup = 请在“设置 › 文献库 › 在线服务”中添加令牌。
home-upload-open = 在服务中打开
home-upload-unknown = Ibis 无法确认上传结果。再次上传前请检查草稿或 Gist。Ibis 不会自动重试。
home-upload-partial = Zenodo 已创建草稿，但 Ibis 无法确认所有文件。请打开草稿检查内容后再继续。
home-upload-changed = 账号或分享包已更改。请在上传前重新检查分享包。
home-upload-limit = 此分享包超出了服务限制。请缩小分享包后重新检查。
home-zenodo-token-help = 创建仅具有 deposit:write 权限的 Zenodo 令牌
home-uploaded-zenodo = 已在 Zenodo 创建包含 { $files } 个文件的草稿，仅你可见。请打开草稿并添加作者，准备就绪后在 Zenodo 上点按“发布”。
home-check-hint = { $finding }。{ $hint }
home-check-near = 你指的是 { $keys } 吗？
home-check-candidate = 可能是 { $work }。
home-fix-add = 添加到 { $file }
home-fix-rename = 使用 { $key }
home-fix-renamed = { $document } 现在引用了 { $key }。
home-check-trial = 试验编号 { $number } 可能少了一位数字。此注册平台使用 { $digits } 位编号
home-rename-files = 重新命名附件…
home-free-pdfs = 获取免费 PDF…
home-library-kind-zotero = Zotero 文献库
home-library = 文献库
home-library-kind-file = 文献库文件
home-library-checked-never = 尚未检查
home-library-checked-today = 今天已检查
home-library-references = { $count ->
   *[other] { $count } 条参考文献
}
home-library-unread = { $count ->
   *[other] { $count } 个条目无法读取
}
home-library-checked-days = { $count ->
   *[other] { $count } 天前已检查
}
maintenance-repair-title = 修复 Ibis？
maintenance-repair-line = Ibis 将执行以下操作：
maintenance-repair-button = 修复
maintenance-repair-nothing = 无需修复
maintenance-repair-nothing-line = Ibis 添加到其他应用的所有组件均已设置并保持最新。
maintenance-repair-done = Ibis 已修复
maintenance-remove-title = 移除 Ibis？
maintenance-remove-line = Ibis 将进行以下更改并退出。你的文献库、文档和设置将保留。
maintenance-remove-button = 移除
maintenance-remove-done = 已从其他应用中移除 Ibis
maintenance-remove-done-line-macos = Ibis 将退出并在“访达”中显示。将它移到废纸篓即可完成移除。
maintenance-remove-done-line-windows = Ibis 将退出并打开“安装的应用”。请在其中选择 Ibis，然后选择“卸载”。
maintenance-remove-done-line-linux = Ibis 将退出。请在软件管理应用中移除 Ibis 以完成操作。
maintenance-ok = 好
maintenance-failed = 部分步骤未完成
maintenance-step-installation-remove = 移除此用户的应用、启动器和命令
maintenance-step-installation-repair = 恢复此用户的启动器和命令
maintenance-remove-done-line-user = Ibis 将退出。已移除此用户的安装。
maintenance-step-word-remove = 从 Word 中移除 Ibis 加载项及其证书
maintenance-step-word-repair = 重新设置 Word 中的 Ibis 窗格
maintenance-step-libreoffice-remove = 从 LibreOffice Writer 中移除 Ibis 扩展
maintenance-step-obsidian-remove = 从 { $target } 仓库中移除 Ibis 插件
maintenance-step-obsidian-repair = 更新 { $target } 仓库中的 Ibis 插件
maintenance-step-ai-remove = 从 { $target } 中移除 Ibis
maintenance-step-ai-repair = 更新 { $target } 中的 Ibis
maintenance-step-cache-remove = 删除 Ibis 可重新获取的已下载数据
maintenance-step-failed = { $step }：未完成。{ $detail }
picker-flag-zotero-line = Zotero 将此作品标记为已撤稿。引用前请阅读通知。
picker-online-free-copy = 查找免费副本
picker-online-held = 已在 { $library } 中
picker-online-held-unnamed = 已在你的文献库中
picker-online-not-held = 尚未添加到你的文献库
picker-online-choose = 在线找到以下文献。请选择你要的那一条。
picker-word-done = 已在 Word 中完成。
picker-word-not-done = Word 未能完成操作。
picker-native-cite-selection = 引用所选内容
picker-row-drag-file = 拖移文件
picker-sort-by-relevance = 按相关性排序
picker-sort-by-year = 按年份排序
picker-sort-by-date-added = 按添加日期排序
picker-sorted-by = 已按 { $order } 排序
picker-native-screen-capture-unavailable = 此桌面环境不允许 Ibis 截屏。请拷贝文本并粘贴到搜索框中。
picker-native-screen-reader-missing = 如要读取屏幕文本，请安装 Tesseract（tesseract-ocr 软件包）后重试。
picker-native-screen-area = 拖移选中要读取的文本。按 Esc 取消。
picker-native-repeat-reference = 再次引用此文献
picker-reference-already-added = 当前引文已包含此文献。选择“{ picker-native-repeat-reference }”可再次添加。
picker-native-paste-reference-bibtex = 粘贴所引文献的 BibTeX
picker-native-copy-reference-bibtex = 拷贝所引文献的 BibTeX
picker-suggestion-zotero-selection = { $count ->
   *[other] 已在 Zotero 中选择 { $count } 条参考文献
}
picker-native-reference-bibtex-detail = { $count ->
   *[other] 自打开 Ibis 以来在 { $app } 中引用的 { $count } 条文献的 BibTeX，供 .bib 文件使用
}
reason-upload-sign-in = 服务拒绝了登录令牌。请按 Ibis 指定的权限范围创建新令牌并重新添加。
reason-attachment-outside-library = 此附件位于文献库和 Zotero 文件夹之外。如要读取或打包，请在 Ibis 的“设置”›“文献库”中打开“读取文献库文件夹外的附件”。你仍可自行打开该文件。
reason-settings-invalid = Ibis 无法读取设置文件。请打开“设置”查看问题或还原设置。文献库未更改。
reason-settings-unavailable = Ibis 暂时无法读取或保存设置。未做任何更改。请重试。
shortcuts-hyprland = 将此行粘贴到 Hyprland 的 Lua 设置中，即可按 Super+I 打开 Ibis。
    { $binding }
shortcuts-hyprland-copy = 拷贝 Hyprland 快捷键
shortcuts-hyprland-manual = 在 Hyprland 中设置
updates-available-body = 打开“设置”进行安装。
verify-not-checked = 未检查
verify-author = 第一作者不同
verify-limit = 未检查：已达到本次请求的在线查询上限
verify-path = 未在线检查：标题看起来像文件路径
verify-retracted = 已撤稿
verify-concern = 已发布关注声明
word-pane-go-to-bibliography = 前往参考文献表
word-pane-document-preferences = 文档首选项
word-pane-more-actions = 更多操作
word-pane-adopt-zotero = 允许 Ibis 管理并更新此文档中的 Zotero 引文和参考文献列表吗？
word-pane-adopt-confirm = 使用 Ibis
word-pane-refusal-zotero-confirmation = 这些引用由 Zotero 管理。要切换，请在 Ibis 中选择“更新引用”。
word-pane-include-paginated-urls = 在参考文献中包含有页码文章的网址
word-pane-use-medline-abbreviations = 使用 MEDLINE 期刊缩写
word-pane-reconnected = Ibis 已重新启动，窗格已重新载入。请重试。
word-pane-action-automation-failed = { word-pane-word-error }
word-pane-action-automation-code = Word 无法完成此操作（错误 { $code }）。
word-pane-action-need-key = 请用 --key 指定文献。
word-pane-action-need-field = 请用 --field 选择 read 列出的引用。
word-pane-action-unknown-command = 未知命令：{ $command }
word-pane-action-unknown-field = 没有此域：{ $id }
word-pane-action-document-switched = 另一文档切换到了前台，Ibis 已停止更改。
word-pane-other-citations = { $count ->
   *[other] 来自 { $app } 的 { $count } 条引用将保持原样。请在 { $app } 中更新。
}
home-library-checked = { $changes ->
    [0] 没有建议的更改
   *[other] 有 { $changes } 项更改待检查
}，{ $findings ->
    [0] 未发现其他问题。
   *[other] 另有 { $findings } 个问题。
}

settings-library-details-description = 每个文献库的内容，以及如何修复 Ibis 无法读取的文献库。
settings-online-services-help = Ibis 只向已打开的服务发送数据，而且只在你查找、核对或添加参考文献时发送。打开“在线操作”后，Ibis 会在软件或媒体链接的来源网站查询：PyPI、npm、CRAN、GitHub、Zenodo、YouTube、Vimeo、Spotify 或 Apple Podcasts。
settings-permissions-access = 访问权限
settings-word-refresh-blocked = 需要更新 Word 加载项 · macOS 不允许 Ibis 访问 Word 文件夹。点按“显示文件”打开两个文件夹，将新的 ibis-word.xml 拖到旧文件上，选择“替换”，然后重新启动 Word。
settings-word-show-files = 显示文件
settings-updates-managed = { $value } 负责更新 Ibis。请像更新其他 { $value } 软件包一样更新 Ibis。
settings-updates-damaged = 下载内容与发布信息不符，Ibis 已将其移除。请稍后重试。
settings-updates-folder-locked = Ibis 无法写入自身所在的文件夹。请从发布页面获取新版本。
settings-updates-held = { $value } 正在使用 Ibis 的文件，因此未能安装更新。请重试。
settings-updates-io = 无法保存更新。请检查可用空间后重试。
settings-updates-whats-new = 新功能
settings-updates-channel = 更新渠道
settings-updates-channel-line = 稳定版提供经过测试的版本，夜间版包含最新更改。
settings-updates-channel-description = 稳定版提供经过测试的版本，夜间版包含最新更改。切换到稳定版后，将保留当前版本，直到有更新的稳定版发布。
settings-updates-channel-stable = 稳定版
settings-updates-channel-nightly = 夜间版
settings-file-sync-copies = 同步服务创建了此文件的副本：{ $names }。Ibis 只使用 settings.json。请检查副本，保留所需的更改后将其删除。
settings-repair-ibis = 修复 Ibis
settings-repair-ibis-line = 如果集成出现问题，重新设置 Ibis 添加到 Word、Obsidian 和 AI 应用的组件。
settings-repair-ibis-button = 修复…
settings-repair-ibis-words = 修复 故障 重新安装 Word Obsidian 加载项 插件
settings-remove-ibis = 移除 Ibis
settings-remove-ibis-line = 从 Word、Writer、Obsidian 和 AI 应用中移除 Ibis，保留文献库和设置。
settings-remove-ibis-button = 移除…
settings-remove-ibis-words = 移除 卸载 删除 清理
settings-default-key-format = 默认引用键格式
settings-default-key-format-line = 设置在 LaTeX、Markdown 和其他文本编辑器中插入引用键的常用方式。
settings-keys-word = Word
settings-keys-more-footer = 没有快捷键的命令始终可以在“{ -commands-name }”中找到。可为常用命令设置快捷键。要移除快捷键，请在设置时按 Backspace。
settings-state-on = 开
settings-state-paused = 已暂停
settings-backup = 设置备份
settings-source-status = Ibis 搜索的数据源状态。
settings-backup-folder = 备份文件夹
settings-backup-folder-line = 将设置副本保存在你选择的文件夹中，例如 iCloud 云盘、Dropbox 或 OneDrive 中的文件夹。其他电脑会提示你使用此副本。确认前不会更改任何设置。
settings-backup-folder-short = 将设置保存在其他电脑也能使用的同步文件夹中。
settings-backup-folder-none = 未设置
settings-backup-folder-waiting = 有更新的设置待处理
settings-backup-folder-choose = 选取文件夹…
settings-backup-folder-change = 更改文件夹…
settings-backup-folder-stop = 停止
settings-backup-folder-missing = 找不到备份文件夹。文件夹恢复或选择其他文件夹后将继续备份。
settings-backup-folder-slow = 备份文件夹没有响应。Ibis 稍后会重试。
settings-backup-folder-words = 同步 云 iCloud Dropbox OneDrive 另一台电脑 副本
settings-backup-from-macos = 来自 Mac 的更新设置
settings-backup-from-windows = 来自 Windows 电脑的更新设置
settings-backup-from-linux = 来自 Linux 电脑的更新设置
settings-backup-from-other = 来自其他电脑的更新设置
settings-backup-change = { $from } → { $to }
settings-backup-default = 默认
settings-backup-on = 开
settings-backup-off = 关
settings-backup-review = 在此电脑上使用这些设置？
settings-backup-review-line = 应用后可立即撤销。选择“保留我的设置”可让此电脑保持原样。
settings-backup-review-body = 打开“设置”进行检查。做出选择前不会更改任何内容。
settings-backup-apply = 应用
settings-backup-keep-mine = 保留我的设置
settings-kept-bib = 为文献库维护 .bib 文件
settings-kept-bib-line = 供 Zettlr、Typst 和 LaTeX 编辑器读取的单个 .bib 文件，随文献库更改而更新。
settings-kept-bib-help = Ibis 按引用键排序写入所有带键的文献，并在文献库更改时重写文件。Zettlr、Typst、VS Code 和 Neovim 等可读取 .bib 的应用就能看到与选取器相同的文献。
settings-kept-bib-none = 未选择文件
settings-kept-bib-choose = 选取文件…
settings-kept-bib-change = 更改…
settings-kept-bib-waiting = 下次打开选取器时，Ibis 会写入文件。
settings-kept-bib-not-ours = 未写入：此 .bib 文件并非由 Ibis 创建。请选取新文件。
settings-kept-bib-open-zotero = 正在等待 Zotero：此文件由 Better BibTeX 写入，请打开 Zotero 进行更新。
settings-kept-bib-unwritable = 未写入：Ibis 无法写入此文件夹。
settings-kept-bib-failed = 未写入。使用选择器时，Ibis 会重试。
settings-kept-bib-changed = 未写入：此文件在 Ibis 之外被更改，或由较早版本的 Ibis 写入。
settings-kept-bib-review = “替换文件”会更改的内容
settings-kept-bib-replace = 替换文件
settings-kept-bib-replace-line = Ibis 会重新写入自己的版本。当前文件会以其他名称保留在旁边。
settings-kept-bib-stop = 停止维护
settings-kept-bib-stop-line = 文件保留在原位，Ibis 将停止重写。
settings-obsidian-help = 打开仓库开关以安装并启用 Ibis 插件，然后在 Obsidian 中重新打开仓库。关闭开关会移除插件并保留设置。Ibis 只检查 Obsidian 列出的仓库。
settings-obsidian-words = Obsidian 仓库 插件 Markdown 笔记 社区插件
settings-obsidian-none = Ibis 找不到可打开的仓库。请在 Obsidian 中打开或创建仓库，然后回到这里为其启用 Ibis。
settings-found-in = 在 { $app } 中打开
settings-manager-endnote = EndNote
settings-manager-jabref = JabRef
settings-manager-mendeley = Mendeley
settings-use-found = 使用
settings-found-title = 在本机上找到
settings-welcome-try-again = 重试
settings-welcome-tip-several = 同时引用多篇文献
settings-welcome-tip-several-line = 添加高亮的论文，然后继续查找下一篇。
settings-welcome-tip-peek = 速览
settings-welcome-tip-peek-line = 查看完整文献信息并打开 PDF。
settings-welcome-tip-format = 更改格式
settings-welcome-tip-format-line = APA、Chicago、LaTeX 引用键等多种格式，实时显示示例。
settings-welcome-tip-commands = 命令
settings-welcome-tip-commands-line = 按名称查找 Ibis 的其他功能。
settings-welcome-home-mac = Ibis 在菜单栏中等候。在任意应用中按快捷键，或点按小鸟图标。
settings-welcome-home-windows = Ibis 在通知区域中等候。在任意应用中按快捷键，或单击小鸟图标。
settings-welcome-home-linux = Ibis 在后台等候。在任意应用中按快捷键，或从“活动”打开 Ibis。
settings-welcome-finish = 完成
settings-welcome-try-open = 试一试
settings-welcome-library-title = 你的参考文献
settings-welcome-library-none = 尚未选择
settings-welcome-library-later = 你可以先试一次引用，稍后再选择。
settings-welcome-choices-title = 你的参考文献在哪里？
choice-previous-zotero-line = 你之前在 Ibis 中使用的 Zotero 文献库
choice-zotero-line = 你的文献保留在 Zotero 中，无论它是否打开
choice-zotero-found-line = 已在这台电脑上找到。你的文献保留在 Zotero 中。
choice-zotero-web-line = 在线读取，无需 Zotero 应用
choice-file-line = BibTeX、RIS 或 EndNote。文件保留在原处。对于 PDF 文件夹，Ibis 会在其中添加一个列出这些 PDF 的 .bib 文件。
choice-new-file-line = 在你选择的文件夹中新建 .bib 文件。任何文献管理软件都能打开。
choice-manager-line = 想收集和整理论文？请使用文献管理软件，例如免费的 Zotero。Ibis 可与它配合使用。
choice-manager-link = 获取 Zotero
settings-welcome-try-done = 在你自己的文档中也是这样操作。
settings-welcome-try-done-title = 你完成了首次引用
settings-welcome-try-step-open = 选择“{ settings-welcome-try-open }”
settings-welcome-try-step-type = 输入“Shannon”查找论文
settings-welcome-try-step-cite = 按 { $value } 引用
settings-welcome-moves-title = 还能做什么？
settings-welcome-preview-title = 引用的样子
settings-welcome-writing-latex-line = 文档保存论文的引用键。LaTeX 每次编译时据此生成引用。
settings-welcome-writing-markdown-line = 文档保存论文的引用键。导出时 Pandoc 据此生成引用。
settings-welcome-writing-google-docs-line = 使用 Ibis 侧边栏时，引用以后可以更新。没有时，引用为纯文本。
settings-welcome-cite = 将光标放在文档中，然后按 { $value }。
settings-welcome-cite-unset = 先设置快捷键，然后将光标放在文档中并按下它。
settings-welcome-choose = 选择你的参考文献
recommended-title = 推荐设置
recommended-all-on = 全部开启
recommended-except = 全部开启，除了：{ $value }
recommended-turns-on = 将开启：{ $value }
recommended-why-online = 仅查询你指定的标识符或标题，并检查新论文是否被撤稿。
recommended-why-recent = 快速找回最近引用的内容。仅保存在此电脑上。
recommended-why-learn = 将常引用的论文排在前面。不会发送任何内容。
recommended-why-login = 登录后快捷键即可使用。
settings-libreoffice-help = “添加到 LibreOffice”会在 LibreOffice 中打开 Ibis 扩展，安装前会要求确认。然后请重新启动 LibreOffice。在 Writer 中，选取器可插入能随时更新的引用，Ibis 菜单可添加参考文献表并刷新全部引用。要与使用 Word 的人共享文稿，请在该菜单中选择“为 Word 保存副本”。引用的存储方式与 Zotero 相同。
settings-libreoffice-words = LibreOffice Writer ODT 加载项 扩展 引用 参考文献表 Zotero
settings-libreoffice-ready = 已添加。在 Writer 中打开选取器或使用 Ibis 菜单。
settings-libreoffice-needed = 尚未添加
settings-libreoffice-outdated = 扩展更新已就绪
settings-libreoffice-missing = 此电脑未安装 LibreOffice。
settings-libreoffice-python = 未安装 LibreOffice 的 Python 支持。在 Ubuntu 和 Debian 上，请安装 libreoffice-script-provider-python，然后重新启动 LibreOffice。
settings-libreoffice-add = 添加到 LibreOffice
settings-libreoffice-update = 更新扩展
settings-backup-on-system = { $setting }（{ $system ->
    [macos] Mac
    [windows] Windows
   *[linux] Linux
}）
settings-kept-bib-written = { $references ->
   *[other] { $references } 条参考文献
}{ $left ->
    [0] {""}
   *[other] {" "}· 已略过 { $left } 条无引用键的文献
}

demo-cite = 引用…
demo-end = 结束演示
demo-present = 开始演示
demo-end-presentation = 结束放映
demo-presenter-notes = 演讲者备注
demo-replay-scene = 重播场景
demo-scene = 场景
demo-previous-scene = 上一个场景
demo-next-scene = 下一个场景
demo-library-copy = 演示文献库副本
demo-choose-library-copy = 导入文献库副本…
demo-library-import-failed = Ibis 无法创建该文献库的演示副本。请选取包含参考文献的 BibTeX 或 CSL-JSON 导出文件。
demo-word-unavailable = 请安装 Microsoft Word 以打开可编辑的演示文档。
demo-markdown-unavailable = 请安装 Pandoc 以预览演示 Markdown。
demo-latex-unavailable = 请安装 latexmk 和 pdfLaTeX 以编译示例章节。
demo-external-failed = Ibis 无法打开演示输出。请检查所选工具后重试。
demo-open-word = 在 Word 中打开…
demo-render-markdown = 预览 Markdown
demo-compile-latex = 编译 PDF
demo-tab-latex = chapter.tex
demo-tab-markdown = notes.md
demo-tab-word = 文章
demo-tab-check = 检查草稿
demo-tab-share = 阅读包
demo-tab-ai = AI 应用
demo-cue-latex = 同时引用两篇文献。添加页码，展示 Ibis 如何写入 LaTeX 引用命令。
demo-cue-markdown = 插入 Markdown 引用，再选取其他格式，用不同样式显示同一篇文献。
demo-cue-word = 在 Word 中打开文章，将光标放在最后一个字后，再用 Ibis 快捷键插入可编辑的引用。
demo-cue-check = 检查包含一条有效引用和一条缺失文献的草稿。展示 Ibis 如何在发送前发现问题。
demo-cue-share = 准备一个协作者能用自己的工具打开的包。展示阅读清单和随附的文献库文件。
demo-check-action = 检查引用
demo-share-action = 预览阅读包
demo-example-continue = 运行下一步
demo-share-manuscript = 要共享的读物 [{ $citations }]。
demo-intro-title = 一个快捷键，即可引用
demo-intro-line = Ibis 搜索你的文献库，在你写作的位置插入引用。免费、离线可用，无需账户。
demo-outro-title = 试用 Ibis
demo-outro-line = 免费搭配 Zotero 或 BibTeX 文献库使用。请访问 ibiscite.org 获取。
demo-slide-latex = 在 LaTeX 中引用同一篇文献
demo-slide-latex-line = Ibis 会记住每个应用的格式，这里使用 LaTeX 自带的引用命令。
demo-slide-markdown = 写作时直接引用
demo-slide-markdown-line = 按下快捷键，输入作者和页码，引用即插入光标处。Pandoc 会排版引用和参考文献表。
demo-slide-word = Word 中可编辑的引用
demo-slide-word-line = Ibis 插入 Word 可更新的引用域和对应的参考文献条目。
demo-slide-check = 发送前找出缺失的来源
demo-slide-check-line = Ibis 在 Mac 上将草稿中的每条引用与文献库核对。
demo-slide-share = 共享所引文献
demo-slide-share-line = 协作者可用自己的工具打开阅读清单和文献库文件。
demo-slide-ai = AI 应用向文献库提问
demo-slide-ai-line = AI 应用通过 Ibis 的 MCP 工具搜索、引用并核实，确保文献真实存在。
demo-explain-how = Ibis 的工作原理
demo-explain-how-line = Ibis 直接读取现有文献库，按编辑器需要的格式写入每条引用。
demo-explain-library = 你的文献库
demo-explain-library-line = Zotero、BibTeX 文件或 CSL JSON
demo-explain-ibis = Ibis
demo-explain-ibis-line = 在 Mac 上搜索和排版
demo-explain-editors = 写作环境
demo-explain-editors-line = LaTeX、Markdown、Word 等
demo-explain-ai = AI 应用如何查询文献库
demo-explain-ai-line = AI 应用询问 Ibis，Ibis 从文献库中作答，确保每条引用都来自你的馆藏。
demo-explain-ai-app = 你的 AI 应用
demo-explain-ai-app-line = 任何能连接 MCP 工具的应用
demo-explain-ibis-tools = Ibis
demo-explain-ibis-tools-line = 搜索、引用和核实
demo-explain-library-local = 你的文献库
demo-explain-library-local-line = 在 Mac 上读取，应用只收到答案
demo-explain-word = 在 Word 中引用的两种方式
demo-explain-word-line = 选取器和可选窗格都能插入可编辑的引用。
demo-explain-word-shortcut = 快捷键
demo-explain-word-shortcut-line = 开启粘贴和 Word 中的可编辑引用。在 Mac 上，请允许 Ibis 控制 Word。
demo-explain-word-pane = Ibis 窗格
demo-explain-word-pane-line = 在 Word 的“开始”选项卡中打开 Ibis，即可编辑引用并插入参考文献表。
demo-explain-fit = Ibis 的用途与范围
demo-explain-fit-line = Ibis 从你已有的文献库中引用，无需另存文献。
demo-explain-fit-library = 你的文献库由你掌控
demo-explain-fit-library-line = Ibis 在原位置读取 Zotero、BibTeX 或 CSL JSON
demo-explain-fit-offline = 在 Mac 上离线使用
demo-explain-fit-offline-line = 离线搜索和排版，无需账户，不收集遥测数据
demo-explain-fit-online = 仅在你要求时联网
demo-explain-fit-online-line = 查询、核实或存档时仅发送你指定的标识符或链接
demo-cue-ai = 演示 AI 应用如何通过 Ibis 查找、引用和核实文献。
demo-text-word = 风险决策并非仅取决于期望值。人们往往比起同等收益更看重损失
demo-tour-title = 导览
demo-tour-progress = 已完成 { $value }/{ $count }
demo-tour-done = 你已试用基本功能。可以继续探索或重新开始。
demo-reset = 重新开始
demo-reset-line = 清空文档并重置导览。
demo-step-cite = 引用一篇文献
demo-step-cite-hint = 在文档中打开 Ibis，输入 turing，然后按回车键。
demo-step-add = 同时引用两篇文献
demo-step-add-hint = 用此键添加一篇，再选择另一篇并按回车键。
demo-step-locator = 引用指定页
demo-step-locator-hint = 在英文逗号后输入页码，如 turing, 433。
demo-step-format = 更改格式
demo-step-format-hint = 选择其他格式，Ibis 会记住此标签页使用的格式。
demo-step-peek = 速览文献
demo-step-peek-hint = 引用前查看完整的文献信息。
demo-step-bibliography = 粘贴参考文献条目
demo-step-bibliography-hint = 按此键，然后在列表中选择它。
demo-step-commands = 打开命令
demo-step-commands-hint = 可在一个列表中搜索所有命令。
demo-example = 示例
demo-example-line = 虚构对话：AI 应用通过 Ibis 的 MCP 工具请求参考文献。
demo-ai-ask = 哪篇论文提出了 Transformer？请用 APA 格式引用到我的笔记中。
demo-ai-search = 查询“transformer attention”→ 1 条文献：Attention Is All You Need (2017)
demo-ai-cite = 样式 APA → (Vaswani et al., 2017)
demo-ai-answer = Transformer 出自“Attention Is All You Need”(Vaswani et al., 2017)。引用来自你的文献库，与你的记录一致。
demo-ai-check = 草稿中对 Turing 的引用正确吗？
demo-ai-verify = 文本“(Turing, 1950)”→ 匹配 Computing Machinery and Intelligence，Mind 59
demo-ai-verified = 正确，(Turing, 1950) 与文献库中的“Computing Machinery and Intelligence”匹配。
demo-check-manuscript = 先引用这篇文献 [@{ $known }]。
    另一项主张仍需注明来源 [@{ $missing }]。
demo-text-latex = \section{"{"}计算的起源{"}"}
    机器能否思考这一问题最初被表述为一个问答游戏~
demo-text-markdown = # 信息笔记
    信息可以用比特计量，此后的所有网络都以这一理念为基础

mcp-strict-help = 如有损失、拒绝或来源问题则拒绝处理。
mcp-citation-hidden = 此引用包含隐藏字符，无法原样返回。请让用户修正来源或选择其他输出。
mcp-add-instructions = 使用 add_reference 提议添加新文献。每次添加都需要用户在 Ibis 中确认。
mcp-add-description = 通过 DOI、arXiv ID、ISBN、PubMed ID 或 CSL-JSON 字段提议添加新文献。即使在目录中找到匹配项，也要等待用户在 Ibis 中确认。已有文献不会更改。
mcp-append-description = 提议将文献添加到已保存项目的 .bib 文件中，除非其所有者已关闭添加。请使用准确的项目名称和搜索结果中的 ref。用户在 Ibis 中确认。
mcp-duplicate-id = 请求 ID 重复
mcp-cite-description = 按顺序引用搜索返回的 ref，可指定页码等位置。请原样使用返回的文本，并告知用户所有通知、损失和警告。
mcp-error-arguments = arguments 必须是对象。
mcp-error-query = query 应为几个词，如作者姓氏、标题词、年份或引用键。
mcp-error-search-filter = 请为 { $name } 提供名称或键。
mcp-error-shorthand = shorthand 必须为 true 或 false。
mcp-error-reference = ref 必须是搜索返回的 ref 文本。
mcp-error-items = items 必须是对象列表，每个对象包含搜索返回的 ref。
mcp-error-app = for_app 必须是 macOS 包 ID 或 Windows 可执行文件名。
mcp-error-output-choice = format 和 style 只能指定一个。
mcp-error-style = style 必须是文本形式的样式 ID。
mcp-error-locale = locale 必须是文本形式的语言标签，如 de-DE。
mcp-error-key-locale = locale 仅适用于样式。使用键语法时由文档处理器决定语言。
mcp-error-form = form 必须是此工具输入架构中列出的值之一。
mcp-error-records-or-items = records 和 items 只能指定一个。for_app 需要 items。
mcp-error-records-order = keep_order 需要 items，不能与 records 一起使用。
mcp-error-records = records 必须是 CSL-JSON 对象列表，每个对象都有 id 和 type。
mcp-error-manuscript-kind = kind 必须是 markdown、quarto、latex 或 typst，且仅与 text 一起使用。
mcp-error-quotation-locator = 直接引文需要页码或其他位置。请询问原文位置，再通过 locator 发送。
mcp-error-manuscript-path = 请发送稿件文本并注明 kind，或发送已保存文件的绝对路径。
mcp-error-bib-path = 请发送已保存的 .bib 文件的绝对路径。
mcp-error-set = set 必须是表示一组参考文献记录的 CSL-JSON 对象列表。
mcp-error-item = 每项都必须是包含搜索返回的 ref 的对象。
mcp-error-locator = 无法读取位置。请按“p. 12”、“12-14”或“section 7.1.5”的格式填写。
mcp-error-empty-output = 此输出未为这些项目生成文本。请尝试其他引用形式、格式或样式。
mcp-error-limit = limit 必须是正整数，最多返回 { $limit } 条结果。
mcp-error-unknown-argument = { $tool } 没有参数“{ $name }”。可用参数：{ $names }。
mcp-error-format = format 必须是以下值之一：{ $formats }。
mcp-error-text = { $name } 必须是文本。
mcp-error-affix = { $name } 超过 1,000 个字符，请缩短至几个词。
mcp-error-quotation-lost = 第 { $number } 项是直接引文，当前格式或样式无法显示其位置。请选择可显示页码的格式或样式。
mcp-error-number-minimum = { $name } 必须是非负整数。
mcp-error-stale-reference = 此文献在搜索后已更改。请重新搜索，确认是你要找的文献。
mcp-error-attachment-text = 此文献库的文件读取权限已关闭。请在设置 › AI 应用中检查此应用对此文献库的读取文件权限。
mcp-error-highlights = 读取用户的高亮和批注已关闭。请在“设置”›“AI 应用”›“读取你的高亮和批注”中检查此应用的权限。
mcp-error-disconnected = 此应用已与 Ibis 断开连接。请告诉用户，可以在 Ibis 的“设置”›“AI 应用”中重新连接此应用。在重新连接之前，请勿凭记忆或根据之前的对话生成引文。
mcp-error-no-library = 未打开文献库。请让用户在 Ibis 中选择文献库，或用 --file 或 --zotero 启动 `ibis mcp`，然后开始新会话。
mcp-error-writes = { reason-ai-adding-disabled }
mcp-error-strict = { mcp-strict-help }
mcp-error-hidden-citation = { mcp-citation-hidden }
mcp-item-error = 第 { $number } 项：{ $reason }
mcp-item-name = 第 { $number } 项
mcp-output-name = 此输出
mcp-tool-error = 错误：{ $code }。{ $reason }
mcp-error-busy = Ibis 正忙。请稍后重试此工具调用。
mcp-startup-failed = 会话开始时无法打开文献库。{ $error } 请解决问题，然后开始新的 MCP 会话。
mcp-error-citation-format = 此格式导出记录或 Zotero 标记。请选择引用格式。
mcp-proposed-output = 提案正在 Ibis 选取器中等待用户审阅。
mcp-error-outputs-disabled = 在 Ibis 设置中，此 AI 应用的“提议插入和导出”已关闭。
mcp-error-keep-order = keep_order 必须为 true 或 false。
mcp-error-quotation = quotation 必须为 true 或 false。
mcp-error-omit-author = omit_author 必须为 true 或 false。

cli-together-refused = { $output } 无法按要求合并引用这些文献。请逐条引用以找出失败的条目。
cli-loss-left-out = { $output } 无法显示 { $what }{ $target }，已将其略过。
cli-loss-flattened = { $output } 已将 { $what }{ $target } 写为纯文本。
cli-writing-without-bibliography = 无 .bib 文件
cli-loss-unknown = { $output } 更改了 { $what }{ $target }，此版 Ibis 无法说明具体更改。请检查引用。
cli-loss-something = 引用的一部分
cli-doctor-about = 离线检查文献库和设置，不写入或发送任何内容
cli-feedback-about = 在公开的问题页面报告问题或提出建议
cli-feedback-idea = 提出建议而非报告问题
cli-doctor-summary = Ibis { $version } · 接口协议 { $contract } · { $methods } 个引擎方法，{ $outputs } 种键输出，{ $styles } 种引用样式
cli-spelling-match = （拼写匹配）
cli-no-references = 已打开的文献库中没有文献。请添加文献，或用 --file、--zotero 或 --zotero-web 打开其他文献库。文件格式须为 { -library-formats }。CSV 请使用 Ibis 模板。
cli-related-help = 配合 --online 和单个 DOI，从 OpenAlex 获取最多 25 篇参考文献或施引文献
cli-file-help = 打开 { -library-formats } 文件或 Ibis 已收录的 PDF 文件夹，可重复指定多个文献库
cli-folder-not-kept = Ibis 尚未收录此文件夹中的 PDF。请先运行 ibis sources keep --file FOLDER。
cli-file-unreadable = 无法读取，或文献库格式不是 { -library-formats }。请检查权限和内容。
cli-strict-help = 引用存在损失、拒绝或来源问题时拒绝输出
cli-ambiguous-suggestion = 此键不唯一。请选择本次搜索结果的 ID，然后对相同文献库运行 ibis show --id ID_JSON。
cli-ambiguous-search-keys = 注意：已略过 { $count } 条引用键不唯一的结果。请用 --json 搜索并使用结果 ID。
cli-key-suggestions = 你指的是 { $keys } 吗？
cli-keys-unreadable = 无法读取键列表。请提供 UTF-8 文本，每行一个键。
cli-keys-too-large = 键列表超过 1 MiB。请分批发送。
cli-keys-not-utf8 = 键列表须为 UTF-8 文本，每行一个键。
cli-keys-empty = 键列表为空。请至少提供一个引用键。
cli-key-file-unavailable = 键文件不存在、无法读取或不是常规文件。请检查路径，或用 - 表示标准输入。
cli-key-file-unopened = 无法打开键文件。请检查路径和权限。
cli-key-file-not-regular = --keys-from 需要常规文件或表示标准输入的 -。
cli-key-file-timeout = 键文件读取超时。请重试。
cli-toggle-unprepared = 无法准备切换。请确认临时文件夹可写后重试。
cli-app-libraries-unavailable = 此处无法使用 --app-libraries。请指定要读取的文献库。
cli-records-with-libraries = --records 只引用标准输入中的记录，请省略文献库选项。
cli-search-words-needed = 请输入搜索词，如作者、标题词、年份或引用键。
cli-search-words-too-long = 搜索词过长，请减少词数。
cli-id-not-found = 已打开的文献库中没有 --id 指定的文献。
cli-attachment-not-found = 已打开的文献库中没有该附件，或其文献已更改。请重新运行 ibis attachments 获取新 ID。
cli-evidence-help = --evidence 需要表格的 JSON 条目，每项都必须包含 attachment、pdf_page 和 quote。
cli-evidence-row = 无法确定唯一匹配的条目。请用 --row N 指定行号。每个条目的行号必须唯一。
cli-find-in-words = 请输入要查找的文字，最多 200 个字符。
cli-records-too-large = 标准输入中的记录超过 1 MiB。请分批发送。
cli-bibliography-needs-style = --bibliography 需要样式。请用 --style 或可指定样式的 --format。
cli-styles-limit = --limit 必须在 1 到 20000 之间。
cli-request-help = 标准输入须为单个 CitationRequest JSON 对象。详见 ibis schema cite
cli-request-app-output = 使用 --for-app 选择格式时，请省略 JSON 请求中的 output。
cli-records-help = 标准输入须为一个 CSL-JSON 记录组成的 JSON 数组。详见 ibis schema records
cli-recording-time = 请为带有受支持的 YouTube 或 Vimeo 链接的录音或视频指定一个时间点，例如 12:34 或 1:02:03。
cli-location-page = 请使用带有公开 HTTPS 直达链接的文献，链接须指向 .pdf 文件且不能含查询参数。页码从文件首页开始计数。
cli-location-text = 请使用公开 HTTPS 网页中的一小段文字，网址不能含查询参数或片段。
cli-id-help = --id 必须是 ibis search --json 输出的文献 ID（JSON）。
cli-key-option-owner = --{ $flag } 必须放在所属键之后。
cli-key-option-repeated = 为“{ $key }”重复指定了 --{ $flag }。
cli-locator-unreadable = Ibis 无法识别位置 --locator “{ $locator }”。请使用“p. 12”、“12-14”或“section 7.1.5”。
cli-method-unknown = 没有方法“{ $method }”。请选择：{ $names }
cli-style-unknown = 没有样式“{ $style }”。查看列表：ibis styles
cli-verify-not-text = “{ $path }”不是文本文件。检查 Word 或 OpenDocument 稿件请用 ibis check { $path }
cli-style-unknown-close = 没有样式“{ $style }”。你指的是 { $choices } 吗？查看更多：ibis styles { $style }
cli-locale-unknown = 没有语言区域“{ $locale }”。查看列表：ibis styles --locales
cli-params-help = --params 须为 { $method } 的 JSON 参数。详见 ibis schema { $method }
cli-source-findings = 注意：文献库有警告或未能刷新。详见 ibis libraries{ $libraries }{ $json }
cli-keys-waiting = 等待输入键，每行一个。按 Ctrl-D 结束。
cli-search-narrow = 注意：仅显示前 { $count } 条匹配项，请使用更有区分度的搜索词
cli-file-name-invalid = 无法打开 { $path }：名称不是有效文本，请重命名。
cli-app-settings-timeout = 读取 Ibis 设置超时。请重试或{ -cli-name-library }。
cli-chosen-library-unopened = 无法打开在 { $app } 中选择的文献库：{ $reason } 请在其中重新选择，或{ -cli-name-library }。
cli-app-settings-missing = 未指定文献库，且此处没有 Ibis 应用设置。请{ -cli-name-library }。
cli-app-formats-unreadable = 无法读取 { $app } 中所选的格式：{ $reason }。请打开 { $app } 修复设置。
cli-app-libraries-unreadable = 无法读取 { $app } 中所选的文献库：{ $reason }。{ $fix }，或{ -cli-name-library }。
cli-app-library-unchosen = { $app } 中尚未选择文献库。请在其中选择一个，或{ -cli-name-library }。
cli-app-library-relative = { $app } 中所选文献库的路径不完整。请在其中重新选择，或{ -cli-name-library }。
cli-app-settings-changed = 保存时设置已更改，请重试
cli-app-settings-permission = 此程序无权读取其设置文件。请授权或在沙盒外运行
cli-app-settings-file-missing = 设置文件缺失
cli-app-settings-unreadable = 无法读取设置文件
cli-app-settings-invalid = 设置文件无效
cli-app-settings-backup-unused = { $reason }，且 Ibis 在此处不使用备份
cli-app-settings-update = 请更新此 ibis 命令以匹配 { $app }
cli-app-settings-repair = 打开 { $app } 修复设置
cli-app-settings-zotero-invalid = 设置文件无效（Zotero 文献库条目 { $position }）
cli-app-settings-newer = 设置由更新版本的 Ibis 写入（格式 { $version }）
cli-settings-no-folder = 此电脑没有应用设置文件夹（未设置 HOME 或 APPDATA）。
cli-settings-backup-made = Ibis { $version } 在 { $system } 上创建的备份
cli-settings-unchanged = { $app } 已有 { $backup } 中的设置。未做更改。
cli-settings-would-restore = 恢复 { $backup } 将更改 { $app } 的设置：
cli-settings-restored = 已将 { $backup } 恢复到 { $app }：
cli-settings-library-not-found = 注意：本机没有备份中指定的参考文献文件。系统将保留该设置，文件就位后 Ibis 即可找到。
cli-settings-shortcut-kept = 注意：备份中没有适用于此系统的打开快捷键，将保留本机快捷键。
cli-settings-repairs-settings = 注意：本机设置文件已损坏或缺失。恢复时会重写设置，并在旁边保留任何损坏的文件。
cli-settings-dry-run = 未做更改。如要恢复，请去掉 --dry-run 后重新运行。
cli-settings-replaced-backup = 已替换的设置保存在 settings.json.bak 中。
cli-writing-style-unavailable = 该引用样式不可用。查看样式：ibis styles
cli-writing-output-unavailable = 该输出不可用。查看输出：ibis outputs
cli-writing-bibliography-needed = 请选择扩展名为 .bib 的 BibTeX 或 BibLaTeX 参考文献文件。
cli-writing-folder-unavailable = 当前文件夹不可用。请提供参考文献文件的完整路径。
cli-writing-action-needed = 请选择 list、create、rename、update 或 remove。
cli-writings-empty = 暂无项目。创建项目：ibis projects create NAME --format pandoc
cli-writing-format-needed = 请选择 --format 或 --style。
cli-no-library = 未打开文献库。请添加 --file <library> 或 --zotero。
cli-search-no-match-terminal = 没有匹配的文献。请缩短搜索词。
cli-search-no-match = 未找到参考文献。
cli-libraries-empty = 未载入文献库。请用 --file <library> 打开。
cli-styles-no-match = 没有与这些词匹配的样式。
cli-share-not-in-list = 阅读清单略过了样式无法写入的文献：{ $keys }
cli-share-not-in-bibtex = References.bib 略过了没有可用引用键的文献：{ $keys }
cli-share-not-in-ris = RIS 无法安全导出这些条目：{ $keys }
cli-share-not-in-set = 参考文献集略过了这些条目：{ $keys }
cli-share-not-in-csv = 以下条目需要类型和标题，已从 CSV 中略过：{ $keys }
cli-share-without-pdf = 以下文献未能添加文献库内的任何附件：{ $keys }
cli-share-files-left-out = 以下文献的部分附件缺失、位于文献库文件夹之外或不在本机上，已略过：{ $keys }
cli-export-bib-unchanged = { $path } 已是最新。
cli-export-bib-left-out = 因引用键不可用或重复而略过：{ $keys }
cli-outline-none = 此文献没有附件。
cli-highlights-none = 此文献没有高亮或笔记。
cli-highlights-more = 正在显示 { $shown } 条，共 { $total } 条。请加上 --from { $next } 重新运行以查看更多。
cli-outline-pages = 有文本，共 { $count } 页
cli-outline-printed-pages = 有文本，{ $count } 页带印刷页码
cli-outline-text = 有文本，页数未知
cli-outline-not-indexed = 无文本：Zotero 尚未编入索引
cli-outline-no-file = 无文本：只有链接，没有文件
cli-outline-too-large = 无文本：超过 Ibis 读取上限
cli-outline-not-yet = 无文本：Ibis 暂时无法读取此文件
cli-outline-missing = 无文本：文献库指定位置没有文件
cli-outline-not-local = 无文本：并非本机常规文件，可能是链接或仅联机文件
cli-outline-cloud-only = 无文本：文件仅在线可用，请下载到本机后重试
cli-outline-not-downloaded = 无文本：Zotero 尚未下载此文件，请先在 Zotero 中打开一次后重试
cli-outline-not-pdf = 无文本：文件不是 PDF
cli-outline-damaged = 无文本：PDF 已损坏
cli-outline-locked = 无文本：打开 PDF 需要密码
cli-outline-timed-out = 无文本：读取 PDF 超时
cli-outline-outside-library = 无文本：文件在文献库文件夹之外，可在“设置”›“文献库”中允许读取
cli-read-page = [文件第 { $page } 页]
cli-read-printed-page = [文件第 { $page } 页，印刷页码 { $label }]
cli-read-more = 更多文本：{ $command }
cli-find-in-none = 没有包含这些词的段落。
cli-find-in-more = 显示前 { $count } 段。请添加搜索词缩小范围。
cli-entry-no-original = 此处没有该文献的原始 BibTeX 条目。仅 .bib 文献库保留原始条目，Zotero、CSL-JSON、RIS 和 CSV 不保留。请运行 ibis cite KEY --format bibtex 从字段生成条目，或从文献管理器按项目所用语法导出并保留键。
cli-entry-changed = 文献库文件已更改或无法读取。请重新载入后重试。
cli-entry-repeated = 文献库文件中的键重复，Ibis 无法确定要提供哪个条目。
cli-entry-dependency = 此条目依赖无法一并提供的 crossref、xdata 或 @string。请从文献管理器导出并保留键。
cli-library-refresh-failed = 注意：无法刷新此文献库，显示上次成功读取的内容
cli-library-not-watched = 注意：不会自动检测更改
cli-warning-unknown-field = Ibis 已略过无法识别的字段，保留了文献
cli-warning-unknown-type = 条目类型不受支持，已略过
cli-warning-duplicate-key = 多个条目使用此键或 ID，全部略过
cli-warning-syntax-entry = 无法读取此条目，已略过
cli-warning-entry-too-large = 条目太大，无法读取，已略过
cli-warning-library-incomplete = Ibis 未能完整读取文献库，可能缺少部分文献
cli-warning-attachment-skipped = 附件链接无效，已略过
cli-warning-syntax = 无法读取此条目，已略过
cli-warning-field = 字段转换不完整，请检查此条目
cli-warning-work-limit = 文献库太大，无法完整读取
cli-warning-invalid-attachment = 附件链接无效
cli-warning-pdfs-not-kept = 此文件夹中有 Ibis 尚未收录的 PDF，请运行 ibis sources keep --file FOLDER
cli-warning-cloud-directory = 文献库位于云同步文件夹中，更改可能延迟
cli-warning-keys-unavailable = 无法读取 Better BibTeX 键，Zotero 中没有引用键字段的条目将没有键
cli-warning-unknown = 文献库中有待检查的内容
cli-output-disk-full = 磁盘已满，无法写入输出。请释放空间后重试。
cli-output-unwritten = 无法写入输出。请检查输出位置后重试。
cli-file-busy = 正在写入或暂时无法读取，请稍后重试。
cli-file-too-large = 文件大小超过 Ibis 的读取上限或同时打开的文件过多。请拆分文献库或减少打开的文件。
cli-file-missing = 该路径下没有文件，请检查拼写或提供完整路径。
cli-file-is-folder = 这是文件夹，请指定其中的文献库文件。
cli-file-permission = 此程序无权读取。请检查权限或在沙盒外运行。
cli-zotero-unavailable = 找不到或无法读取本机 Zotero 文献库。请确认已安装并打开过 Zotero，或使用 --file。
cli-zotero-damaged = 无法解析数据。请打开一次 Zotero 以修复数据库。
cli-zotero-newer = 此文件由更新版本的 Zotero 写入，请更新 Ibis。
cli-zotero-too-large = 超过 Ibis 单次读取上限。
cli-key-empty = 引用键不能为空。
cli-styles-showing = 显示 { $shown } 种样式，共 { $total } 种。缩小范围：ibis styles WORDS
cli-project-unreadable = 无法读取 { $name }：{ $reason }。
cli-project-appended = 已向 { $name } 添加 { $count } 个条目。撤销令牌：{ $undo }
cli-project-undone = 已将 { $name } 恢复到追加前的状态。
cli-project-damaged = 无法完整读取 { $name }，请检查第 { $lines } 行。
cli-warning-text-kept = { $subject } 未能完整转换，Ibis 将使用原文
cli-warning-date = { $subject } 未能完整转换，文献已保留，请在引用前检查日期
cli-warning-link = { $subject } 是私有地址或不是网址，已略过
cli-warning-names = { $subject } 未能完整读取，Ibis 使用了可读取的姓名
cli-warning-fields-kept = { $subject } 未能完整转换，Ibis 已保留文献和可读取的字段
cli-warning-syntax-field = 无法读取 { $subject }，已略过此条目
cli-warning-duplicate-key-named = 多个条目的键或 ID 为“{ $key }”，全部略过
cli-warning-repeated-key = 前面的条目已使用“{ $key }”，因此 Ibis 与 LaTeX 一样使用那一条
cli-search-stale-at = 注意：无法刷新 { $name }，显示 { $time } 的结果
cli-search-stale = 注意：无法刷新 { $name }，显示上次成功读取的内容
cli-file-unopened = 无法打开 { $path }：{ $reason }
cli-zotero-unreadable-profiles = 无法读取 Zotero 文献库：{ $reason } 配置文件：{ $profiles }。
cli-zotero-unreadable = 无法读取 Zotero 文献库：{ $reason }
cli-key-duplicate = 多个条目使用引用键“{ $key }”{ $at }，全部略过。请为每个条目指定唯一的键。
cli-key-damaged = 无法读取条目“{ $key }”{ $at }，已略过{ $reason }。请在文献库中修复。
cli-key-library-incomplete = 找不到“{ $key }”：{ $reason }
cli-key-ambiguous = 多篇文献使用引用键“{ $key }”。请在文献库中为每篇指定唯一的键。
cli-key-ambiguous-libraries = 以下文献库中不同文献使用引用键“{ $key }”：{ $libraries }。请只打开要引用的文献库。
cli-key-without-library = 无法查找“{ $key }”：未打开文献库。请添加 --file <library> 或 --zotero。
cli-key-not-found-search = 没有文献使用引用键“{ $key }”。请用 ibis search <words> 查找正确的键
cli-key-too-long = 引用键“{ $key }…”过长。
cli-project-unavailable = 文件不存在或尚未存储在本机
cli-project-not-file = 不是文件
cli-project-too-large = 文件超过 64 MiB
cli-project-not-utf8 = 文件不是 UTF-8 文本
cli-project-changing = 文件仍在更改
cli-project-not-bibtex = 参考文献文件必须是 BibTeX 或 BibLaTeX 文件
cli-project-fields-differ = 此条目与文献库不一致
cli-project-case-differs = 键仅有大小写差异
cli-project-alias = 这是其他条目的别名
cli-project-helper = 属于无法引用的 @xdata 条目
cli-project-commented = 位于某些工具仍会读取的 @comment 中
cli-project-key-doubt = 键可能指向其他文献（第 { $line } 行）：{ $reason }
cli-destination-paste = 注意：Ibis 会粘贴到 { $name }。
cli-destination-unsupported = 注意：此系统暂不支持粘贴，Ibis 会拷贝。
cli-destination-terminal = 注意：{ $name } 会将粘贴视为键入，Ibis 会拷贝。
cli-destination-remote = 注意：{ $name } 会将按键发送到其他系统，Ibis 会拷贝。
cli-destination-shortcut = 注意：{ $name } 的粘贴键另有用途，Ibis 会拷贝。
cli-destination-copy = 注意：Ibis 会为 { $name } 拷贝。
cli-doctor-all-good = 一切正常。
cli-doctor-one-finding = 有 1 项待检查。
cli-doctor-findings = 有 { $count } 项待检查。
cli-doctor-last-read = 上次成功读取：{ $age }。
cli-doctor-check-failed = 检查失败。
cli-search-shorthand = 引用内容：{ $cited }；搜索词：{ $words }
cli-project-key-in = 位于 { $name }（第 { $line } 行）
cli-project-key-missing = { $name } 中缺失
cli-project-key-unchecked = 无法检查 { $name }
cli-project-key-repeated = 键重复出现（第 { $lines } 行）
cli-check-summary = 已读取引用：{ $citations }。键：{ $keys }。问题：{ $problems }。
document-unmatched =
    { $more ->
        [0] Ibis 未能匹配以下文献，并保留了已存的详细信息：{ $titles }
       *[other] Ibis 未能匹配以下文献，并保留了已存的详细信息：{ $titles } 等，另有 { $more } 篇
    }
home-check-page-range = 引用的页码超出了为 { $key } 记录的页码范围。
check-comment-markers = 仅检查了注释中用方括号括起来的引文，例如 [@key, p. 12]。
cli-check-markers-pandoc = 读取 [@key, p. 12] 等 Pandoc 引用标记。
cli-check-markers-office = 读取可更新的引用，以及 [@key, p. 12] 等 Pandoc 引用标记。
cli-check-markers-latex = 读取 \cite 等 LaTeX 引用命令。
cli-check-markers-typst = 读取 @key 等 Typst 引用标记。
cli-check-incomplete = 部分稿件未能读取，检查未通过。
cli-check-document-unreadable = 无法读取稿件：{ $reason }。
cli-check-set-unreadable = 无法读取参考文献集：{ $reason }。
cli-check-file-missing = 该路径下没有内容
cli-check-file-not-local = 不是本机常规文件
cli-check-file-timed-out = 读取超时
cli-check-file-unsupported = Ibis 可读取 Markdown、Quarto、R Markdown、LaTeX、Typst、Word 和 OpenDocument 稿件及 CSL-JSON 参考文献集
cli-check-file-too-large = 文件过大，无法读取
cli-check-file-not-text = 文件不是 UTF-8 文本
cli-check-file-damaged = 文件与其类型不符
cli-check-file-unavailable = 无法启动文档读取器
cli-check-unclosed = 引用从此处开始却未闭合，未读取该段余下的内容
cli-check-without-key = 引用的一部分缺少键
cli-check-two-keys = 两个键之间缺少分号 ;
cli-check-locator = 花括号中的内容不是位置标识
cli-check-scan = Zotero Scan 标记的条目标识符或前后缀无效
cli-check-field = 由 Word 或 Writer 保持更新的一处引用信息已损坏。请重新插入
cli-check-too-long = 文本太大或过于复杂，无法完整读取，已在此停止
cli-check-missing = 已打开的文献库中没有此文献
cli-authorities-cases = 判例
cli-authorities-statutes = 法律
cli-authorities-other = 其他法律依据
cli-authorities-rules = 规则
cli-authorities-treatises = 法学专著
cli-authorities-regulations = 法规
cli-authorities-constitution = 宪法条款
cli-authorities-passim = passim
cli-authorities-none = 未找到法律依据。
cli-authorities-untraced = 第 { $line } 行：{ $text } 无法唯一对应前文的法律依据，请手动添加到目录。
cli-authorities-untraced-paragraph = 第 { $line } 段：{ $text } 无法唯一对应前文的法律依据，未标记。请手动添加到目录。
cli-authorities-marked = 已按 Word“标记引文”的方式写入副本，包含 { $marks } 个引文目录条目。
cli-authorities-marked-table = 目录位于文书的 [table of authorities] 处。在 Word 中全选并按 F9 生成页码。
cli-authorities-marked-insert = 在 Word 中将光标放在目录位置，选择“引用”>“插入引文目录”。
cli-authorities-not-word = 未写入副本：引文目录域为 Word 专用，原文书和副本均须为 .docx 文件。
cli-authorities-already-marked = 未写入副本：此文书已有引文目录条目。请在 Word 中更新目录。
cli-authorities-nothing-to-mark = 未写入副本：未找到可标记的法律依据。
cli-authorities-unreadable = 未写入副本：无法按 Word 写入的原样重新读取文书。
cli-authorities-same-file = 未写入副本：副本须为新文件，不能是文书本身。
cli-authorities-output-exists = 未写入副本：文件已存在，请选择新名称。
cli-authorities-output-unwritable = 未写入副本：无法写入该文件夹。
cli-trials-none = 未找到试验注册号。
cli-trials-line = 第 { $places } 行
cli-trials-lines = 第 { $places } 行
cli-trials-paragraph = 第 { $places } 段
cli-trials-paragraphs = 第 { $places } 段
cli-trials-wrong-length = 此注册平台使用 { $digits } 位编号，请向该平台核实
cli-check-near = 你指的是 { $keys } 吗？
cli-check-candidate = 可能是：{ $work }
cli-check-add = 将 { $source } 添加到所引键下：ibis bib add REFS.bib { $key }={ $source }
cli-check-ambiguous = 多篇文献对应此键
cli-check-duplicate = 文献库中此键出现两次，Ibis 均不使用
cli-check-damaged = 无法读取文献库条目
cli-check-cut-short = 文献库太大，无法完整读取，其中可能有此键
cli-check-invalid = Ibis 无法查询此键
cli-check-not-in-set = 参考文献集中没有此键的记录
cli-check-changed = 记录在参考文献集写入后已更改
cli-check-twice-in-set = 参考文献集中此键出现两次
cli-check-uncompared = 无法将记录与参考文献集比较
cli-check-renamed = 旧键：文献库中此文献的现用键为 { $current }
cli-set-saved = 已保存到参考文献集：{ $key }。
cli-set-forgotten = 已从参考文献集移除 { $key }。
cli-set-key-changed = 集合中的键 { $key } 需要检查。请先移除此键，再重新保存文献。
cli-set-offer-mint = 用 ibis reference-set SET_FILE --mint { $key } 将 { $key } 添加到此集合。
cli-set-offer-mint-item = 所引文献 { $item } 需要项目键。请将 search --json 返回的条目 ID 传给 ibis reference-set SET_FILE --id ID_JSON。
cli-set-offer-forget = 用 ibis reference-set SET_FILE --forget { $key } 移除 { $key }。
cli-check-cites-everything = \nocite{"{"}*{"}"} 引用整个参考文献表。仅检查了明确引用的键。
cli-check-quote-not-found = 所引文献的文本中没有这段引文
cli-check-quote-on-other-page = 引文不在所引页，位于 { $pages }
cli-check-quote-page-unknown = 引文在文献中，但印刷页码未知，未检查所引页
cli-check-quote-unchecked = 未核对引文。无法读取附件文本。请对该文献运行 ibis attachments，检查是否有文件位于文献库文件夹之外。
cli-check-quote-without-locator = 引文未标注页码或其他位置
cli-citation-language = 注意：以 { $language } 写入。
cli-library-stale-note = （上次成功读取的内容，刷新失败）
cli-library-watch-note = （不会自动检测更改）
cli-greeting = Ibis { $version } 查找文献并在任意位置引用。
cli-settings-key-unknown = Ibis 没有名为 { $key } 的设置。请使用设置帮助中列出的键，如 row_year。
cli-settings-value-invalid = { $key } 不能设为 { $value }。请使用该设置支持的值，如 true、false 或 null。
cli-engine-stopped = Ibis 后台引擎在响应前停止，无法确定命令是否完成。请检查结果后重新运行。
cli-bib-clean = 未发现问题。
cli-bib-needs = bib { $action } 需要 { $option }。详见 ibis bib --help
cli-bib-pattern-invalid = --find 不是可用的正则表达式。要按字面匹配 ( [ . 等字符，请在其前面加反斜杠。
cli-bib-preview = 未写入。请加上 --yes 重新运行以写入此更改。
cli-bib-ask = 将此更改写入 { $name }？[y/N]
cli-bib-not-written = 未写入任何内容。
cli-bib-applied = 已写入 { $name }。撤销：ibis bib undo { $name } { $undo }
cli-bib-undone = 文件已恢复到更改前的状态。
cli-bib-renamed = { $key } 将改为 { $new }。
cli-bib-renamed-cited = { $key } 将改为 { $new }。请更新 { $documents } 中的引用。
cli-bib-file-renamed = 文件 { $from } 将改为 { $to }。
cli-bib-free-pdf = { $key }：来自 { $url } 的免费 PDF（{ $version }）保存为 { $to }。
cli-bib-not-saved = { $key }：无法下载免费 PDF。请打开文献链接自行保存。
cli-bib-kept = { $key } 保持原键：@comment 块中的分组列出了此键。
cli-bib-missing = 引用了 { $key }，但文件中没有对应条目。
cli-bib-skipped = 无法读取 { $name } 第 { $line } 行的条目，已略过。
cli-bib-damaged-at = 无法读取第 { $line } 行的条目，Ibis 未更改文件。请修复后重新运行命令。ibis bib check 会列出所有问题。
cli-feedback-link = 打开此页面填写。仅预填 Ibis 版本和系统信息，提交前不会发送任何内容。
    { $url }
cli-key-not-found = 没有文献使用键“{ $key }”{ $choices }
    请尝试：{ $command }{ $route }
cli-settings-exported = 已将 { $app } 的设置备份到 { $name }。
    粘贴授权和窗口位置仅保存在本机。
cli-settings-restored-next = 粘贴授权和窗口位置保持不变。
    Ibis 下次打开时将使用恢复的设置。如正在运行，请退出后重新打开。
cli-search-partial = 没有文献匹配所有词。最接近的结果：
    { $rows }
cli-folder-kept = { $folder }：已将 { $kept ->
   *[other] { $kept } 个 PDF
} 保存到 ibis-references.bib（Ibis 无法读取其中 { $unread } 个文件的详细信息），稍后重试：{ $retry }
cli-search-keyless = { $plural ->
   *[other] 注意：{ $count } 条结果没有引用键。详见 ibis search { $query }{ $libraries } --json
}
cli-search-more = { $plural ->
   *[other] 注意：显示前 { $count } 条匹配项。更多结果请用 --limit { $next }
}
cli-writing-saved = { $action ->
    [create] 已创建项目 { $name }。
    [rename] 已将项目重命名为 { $name }。
    [remove] 已移除项目 { $name }。参考文献文件已保留。
   *[update] 已更新项目 { $name }。
}
cli-share-written = { $count ->
   *[other] 已将 { $count } 个文件（{ $size }）写入 { $path }。
}
cli-share-preview = { $count ->
   *[other] { $count } 个文件，共 { $size }。请添加 --to PATH 写入包。
}
cli-export-bib-written = { $count ->
   *[other] 已将 { $count } 个条目写入 { $path }。
}

preview-window = 预览
preview-open = 打开 PDF
preview-passage-missing = Ibis 找不到包含这些词的页面。引用前请核对页面。
preview-passage-partly = 此 PDF 较长，Ibis 未检查所有页面。这些词也可能出现在其他页面。
preview-passage-several = 这些词出现在多个页面（{ $count }）。请确认这是您要的页面。
preview-passage-unplaced = Ibis 找不到包含这些词的页面。请输入要引用的页码。
preview-recent = 打开 PDF…
preview-contents = 目录
preview-pages = 页面
preview-sidebar = 显示或隐藏边栏
preview-back = 后退
preview-forward = 前进
preview-find = 查找
preview-matches = 匹配项
preview-previous-match = 上一个匹配项
preview-next-match = 下一个匹配项
preview-previous-page = 上一页
preview-next-page = 下一页
preview-find-count = 第 { $index } 项，共 { $count } 项
preview-match-count = 第 { $index } 项，共 { $count } 项
preview-find-incomplete = 搜索未完成
preview-no-matches = 无匹配项
preview-no-text = 此页是没有文本的图像
preview-page-text = 页面文本
preview-fit-width = 适合宽度
preview-actual-size = 实际大小
preview-zoom-in = 放大
preview-zoom-out = 缩小
preview-zoom-reset = 重置缩放
preview-go-to-page = 前往页面
preview-unlinked = 为此 PDF 选择参考文献。
preview-link = 关联参考文献
preview-link-search = 搜索参考文献
preview-link-create = 根据“{ $title }”添加新参考文献
preview-link-confirm = 关联
preview-link-create-confirm = 新建并关联
preview-link-cancel = 取消
preview-link-empty = 没有匹配的参考文献
preview-link-missing = 此 PDF 曾关联到《{ $title }》，但 Ibis 现在找不到这条文献了。
preview-link-changed = 此 PDF 曾关联到《{ $title }》，但该文献的条目已更改。
preview-link-unavailable = Ibis 目前无法打开你的文献库，因此此列表为空。
preview-link-file = 已有此 PDF
preview-link-id = 标识符匹配
preview-link-title = 标题匹配
preview-cite = 引用
preview-cite-page = 引用此页
preview-cite-range = 引用第 { $label } 页
preview-cite-through-page = 引用至此页
preview-since-cited = 从上次引用处到此页
preview-cite-selection = 引用所选内容
preview-copy-selection = 复制
preview-copy = 复制
preview-two-languages = 双语对照
preview-use-original = 用作原文
preview-compare-translation = 将译文与原文对照
preview-original = 原文
preview-translation = 译文
preview-show-original = 显示原文
preview-show-translation = 显示译文
preview-original-ready = 保持选中这些文字。在另一个 PDF 中选中译文，然后选择“{ preview-compare-translation }”。
preview-original-needed = 在另一个 PDF 中选中原文，然后选择“{ preview-use-original }”。
preview-different-pdf = 请在另一个 PDF 中选择译文。
preview-copy-with-citation = 拷贝引文
preview-review-scan = 核对识别的文本
preview-recognized = 识别的文本
preview-error-print = 无法打印此 PDF
preview-error-scan = 无法识别此页的文本
preview-share = 共享
preview-open-in = 打开方式…
preview-open-elsewhere = 在其他应用中打开
preview-open-library-file = 打开文献库文件
preview-open-original = 打开方式…
preview-open-zotero = 在 Zotero 中打开
preview-save-as = 另存为…
preview-try-again = 重试
preview-retry = 重试
preview-loading = 正在打开 PDF…
preview-page-loading = 正在绘制页面…
preview-page-failed = 无法绘制此页
preview-page-thumbnail = 页面缩略图
preview-print = 打印…
preview-page-indicator = 第 { $label } 页 · PDF 第 { $page } 页，共 { $count } 页
preview-page-unknown = PDF 第 { $page } 页，共 { $count } 页 · 无印刷页码
preview-page-not-citable = 请输入页码或范围，例如 12、12–15 或 xii。
preview-page-uncitable = PDF 第 { $page } 页，共 { $count } 页 · “{ $label }” · 无印刷页码
preview-page-duplicate = { " · " }也在 PDF 第 { $page } 页
preview-page-pdf-label = 来自 PDF 页码标签
preview-page-confirmed-label = 来自你确认的印刷页码
preview-error-no-pdf = 此参考文献没有 PDF
preview-error-missing = 找不到此 PDF
preview-error-cloud = 此 PDF 不在本机上
preview-error-password = 此 PDF 受密码保护
preview-error-damaged = 此 PDF 已损坏
preview-error-large = 此 PDF 过大，无法在 Ibis 中打开
preview-error-slow = 打开此 PDF 超时
preview-error-unavailable = Ibis 无法打开此 PDF
preview-error-evidence = 此行内容无法再与唯一一处原文匹配。文献库或 PDF 可能已更改。请重新核对来源。
preview-error-page = 无法绘制此页
preview-error-image = 此页的部分内容过大，无法绘制
preview-inferred = 根据标题生成的目录
preview-choose-file = 选择 PDF…
preview-copied = 已复制
preview-no-printed-page = 此 PDF 中没有印刷页码为 { $page } 的页面
preview-several-printed-pages = 有多个页面的印刷页码为 { $page }
preview-go-to-pdf-page = 前往 PDF 第 { $page } 页
preview-shortcuts = 在预览中
preview-zoom = 缩放
preview-pdf-page = PDF 第 { $page } 页

home-local-save = 保存
home-local-title = 标题
home-local-author = 作者
home-local-year = 年份
home-local-notes = 笔记
home-local-cite = 拷贝引用
home-local-undo = 撤销{ $action }
home-local-name = 名称
home-local-all = 全部
home-local-filter = 筛选和排序
home-library-selection = 已选 { $selected } 条，共 { $total } 条
home-library-by = 按{ $field }排序
home-local-sort = 排序
reading-week-title = 一周阅读
reading-week-filter = 仅显示带批注的标记
reading-week-empty = 过去七天内没有符合条件的 PDF 高亮或下划线。
reading-week-limited = 部分标记未显示。Ibis 最多显示符合条件的最新 100 条标记。
home-local-date-added = 添加日期
home-local-relevance = 相关性
home-local-with-pdf = 有 PDF
home-local-without-pdf = 无 PDF
home-local-import = 导入文件…
home-local-back = 返回
home-local-empty = 还没有文献
home-local-no-matches = 没有匹配的参考文献
home-local-clear-filters = 清除筛选条件
home-local-select-all = 全选（最多 1,000 条）
home-local-pdf = PDF

collection-preview = 预览 { $library } 中的分类
collection-preview-help = 创建分类前，查看引用的哪些条目已在 { $library } 中。
collection-create = 在 { $library } 中创建分类
collection-create-help = 将所列条目添加到 { $library } 的新分类中。现有分类保持不变。
collection-review = 请核对 { $library } 中的“{ $name }”。
collection-existing = { $library } 中已有名为“{ $name }”的分类。未添加任何条目。
collection-empty = 没有可添加到 { $library } 中“{ $name }”的引用条目。
collection-saved = 已在 { $library } 中创建“{ $name }”。
collection-partial = { $library } 中已有“{ $name }”。部分条目尚未确认添加，请在 Zotero 中核对。
collection-unknown = 请在 Zotero 中查看 { $library } 内是否有“{ $name }”。Ibis 无法确认是否已创建。
collection-receipt = 分类 { $key } · 共 { $total } 条，已确认 { $added } 条
collection-members = 已选条目 · { $keys }
collection-duplicates = 重复引用，仅计一次 · { $keys }
collection-unresolved = 无法匹配的引用，已跳过 · { $keys }
cli-set-path = 项目的 CSL-JSON 文献集，或与 --collection 一起使用的稿件
cli-set-collection = 在 ibis libraries 列出的文献库中预览以稿件命名的分类
cli-set-cited = 将 KEY 与这台电脑上最近的引文进行比较。请用新的 CSL-JSON 文件保存文献库中的版本
cli-set-confirm = 使用预览中的令牌创建分类或保存已核对的文献

settings-matching = 与“{ $value }”匹配的设置
settings-clear-query = 清除搜索
shortcuts-configure = 配置快捷键…
home-review-next = 审阅下一项
home-previous-evidence = 上一处依据
home-next-evidence = 下一处依据
home-recheck = 重新检查

record-journal = 期刊文章
record-conference = 会议论文
record-web = 网页
record-other = 其他
record-date = 日期
record-publisher = 出版商
record-isbn = ISBN
record-url = URL
record-abstract = 摘要
record-editor = 编者
record-translator = 译者
record-people = 人员
record-person = 个人
record-organization = 组织
record-role = 角色
record-family = 姓
record-given = 名
record-longer = 笔记和摘要
record-add-person = 添加人员
record-up = 上移
record-down = 下移
record-aliases = 以前的引用键
record-empty-name = 请输入名称或移除此行。
record-empty-title = 请输入标题。
record-invalid-date = 请输入年份、类似 2026-05 或 2026-05-21 的日期，或“待刊”等文字。
record-invalid-doi = 请输入完整的 DOI，例如 10.1234/river。
record-invalid-key = 请输入有效的引用键。
record-duplicate-key = 其他文献已使用此引用键。请选择另一个。
record-length = 请缩短文本并删除空字符。

intake-review = 检查参考文献
intake-folder = 选择文件夹…
intake-changed = 文件或文献库已更改，Ibis 已重新读取。请在保存前检查更新后的列表。
intake-pending = 尚未查询
intake-no-title = 此参考文献没有标题。
intake-folder-empty = Ibis 在此文件夹中找不到可读取的参考文献或 PDF。
intake-unreadable = Ibis 无法读取此条目。请检查格式和标点。
intake-limit = Ibis 无法读取全部内容。请减少文件数量或使用较小的文件。
intake-repeat = 在此列表中出现两次，详情不同
intake-key = 另一参考文献已使用此引用键，因此将为其分配新键
intake-unread = 无法读取
intake-more = 更多参考文献
intake-decisions = 需要检查
intake-incoming = 导入的参考文献
intake-save-count = 保存 { $count } 条
intake-count-review = { $count } 条需要检查
intake-count-new = { $count } 条新增
intake-count-held = 文献库中已有 { $count } 条
intake-count-unread = { $count } 条无法读取
intake-no-pdf = Ibis 无法打开的 PDF：{ $count }。
intake-existing = 文献库中已有此条目
intake-alike = 与已有的一条参考文献相似
intake-guess = 按词语找到。请确认是否正确
intake-new = 新增
intake-rest = { $count ->
   *[other] 另外 { $count } 条参考文献
 }
intake-rest-reason = { $saves ->
    [0] 这些都不会保存。
   *[other] 将保存其中 { $saves } 条。
 }{ $left ->
    [0] {""}
   *[other] 不包括 { $left } 条已在文献库中或需要你决定的条目。再次导入此文件可先查看这些条目
 }
intake-saved = 已保存的参考文献数：{ $count }
intake-save-to = 保存到 { $library }
intake-zotero-limit = Ibis 每次最多可向 Zotero 保存 { $count } 条参考文献。请减少所选数量。
intake-skipped = Ibis 已跳过无法在本地读取的文件或文件夹。

search-unread-still-reading = { $count } 个 PDF（正在读取）
search-unread-too-large = { $count } 个 PDF（文件过大）
search-unread-could-not-open = { $count } 个 PDF（无法打开）
search-unread-outside-library = { $count } 个 PDF（位于文献库文件夹之外）
search-unread-switched-off = { $count } 个 PDF（已关闭读取功能）
search-unread-line = Ibis 尚未搜索以下文件：{ $reasons }。
search-no-matches-reading = 暂时没有匹配项。 { $coverage }
search-no-matches-partial = 已搜索的内容中没有匹配项。 { $coverage }

home-check-bib-case-duplicate = 参考文献中有仅大小写不同的键（{ $key } 和 { $current }）
home-check-bib-not-closed = 参考文献第 { $line } 行的条目未闭合
cli-check-bib-case-duplicate = 参考文献中有仅大小写不同的键（{ $key } 和 { $current }）
cli-check-bib-not-closed = 参考文献第 { $line } 行的条目未闭合
bib-export-untitled = 无标题文献

document-style-back = 要恢复原样，请重新选择 { $style }。

home-pack-ris-date-shortened = References.ris 简化或省略了《{ $title }》的出版日期。

cli-share-ris-dates-shortened = RIS 简化或省略了 { $keys } 的出版日期。

home-check-open-library = 已对照打开的文献库检查。

home-check-bibliography = 已对照 { $files } 检查。
check-unread-files = { $count } · 未读取以下引入的文件：{ $files }。

loss-publication-date = 出版日期

source-warning-key-case = 两个引用键仅大小写不同。Ibis 保留了两条文献。

home-export-short-dates = RIS 简化或省略了 { $count } 条文献的出版日期。

home-check-changed = { $key } 自保存参考文献后已有更改
home-check-key-changed = { $key } 现在可能指向另一条参考文献
home-check-not-in-set = 已保存的参考文献中没有 { $key }
home-check-keyless-not-in-set = 有一条引文未包含在已保存的参考文献中
home-check-twice-in-set = { $key } 在已保存的参考文献中出现了两次
home-check-uncompared = 无法将 { $key } 与已保存的参考文献进行比较
revision-entry = { $key } · { $detail }
revision-saved = 保存时：{ $saved }。
revision-empty = 未保存版本、日期或 DOI。
revision-unavailable = 无法为此引用键确定唯一可读的已保存版本。
revision-not-cited = 文档中未引用此键。
revision-recent = { $title }（{ $key }）· 最近引用的是{ $cited }。文献库中现为{ $current }。
revision-save = 将文献库中的版本另存为新文献集…
revision-save-help = 仅将这条文献保存到新的 CSL-JSON 文件中。引文和现有文献集保持不变。
revision-filename = 修订后的文献
revision-saved-new = 已将文献库中的版本保存到新的文献集。
revision-unavailable-now = 没有匹配的近期引文，或文献已更改。请重新检查文献库。
revision-changed = 保存时：{ $saved }。当前文献库中：{ $current }。
revision-version = 版本 { $value }
revision-no-version = 无版本号
revision-date = 日期 { $value }
revision-no-date = 无日期
revision-doi = DOI { $value }
revision-no-doi = 无 DOI
home-compare-set = 与 { $file } 比较
home-compare-set-help = 查看自保存 { $file } 后哪些引用的文献发生了变化。文件不会被修改。
home-compared-set = 已与 { $file } 比较。文件未被修改。
home-set-unreadable = Ibis 无法读取已保存的参考文献。请重新导出，或选择“检查文稿”。
home-check-free-copy = 与免费版本核对…
home-check-free-copy-help = 核对引文前，查看将发送给 Unpaywall 的信息。
home-free-copy-submit = 发送 DOI 和电子邮箱地址
home-back-to-check = 返回文档检查
home-back-to-check-help = 在本机重新检查文档。
free-copy-disclosure = Ibis 会将 DOI { $doi } 和你的电子邮箱地址 { $email } 发送给 Unpaywall。如果有免费的 PDF，Ibis 会向托管网站请求该文件，在本机核对引文后丢弃 PDF。引文不会离开本机。
free-copy-unchecked = 未核对引文。Ibis 无法获取免费版本，或未能读取足够的内容。
free-copy-unavailable = 未核对引文。Unpaywall 没有此 DOI 对应的免费 PDF。
free-copy-inconclusive = Ibis 在免费版本中找到了相似表述，但无法核实整段引文。请与引用的版本对照。
free-copy-not-found = Ibis 在免费版本中未找到这段文字。请检查你引用的版本。
free-copy-multiple = 免费版本的多页都出现了这段引文。请确认引用的段落和版本。
free-copy-unknown-page = Ibis 在免费版本中找到了引文，但无法核实印刷页码。请检查你引用的版本。
free-copy-found = Ibis 在免费版本的第 { $pages } 页找到了引文。请核对引用版本中的页码。
cli-free-copy-confirm = 如同意，请使用同一段引文，添加 --confirm-free-copy { $token } 并重新运行命令。
home-key-pages = 显示页面
