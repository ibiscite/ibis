## Ibis in Arabic, drafted by machine translation and not yet reviewed by a
## fluent speaker (decision 0080). A message missing here is shown in
## English. ar.from.json records the English each message was made from:
## `node scripts/translations.mjs stale ar` lists the ones English has
## changed since.

## Errors

error-not-found = لم يُعثر على أي تطابق.
error-source-unavailable = تعذّرت قراءة إحدى المكتبات الآن.
    .app = حاول مرة أخرى.
error-internal = تعذّر على Ibis إكمال هذا.
    .app = حاول مرة أخرى.
error-cancelled = أُلغي الطلب.
app-settings-error-invalid = ملف الإعدادات غير صالح. افتح الإعدادات لمراجعته.
    .settings = ملف settings.json غير صالح، لذا يستخدم Ibis آخر إعدادات سليمة لديك.

## Shortcuts and Siri

intent-authors = المؤلفون
intent-year = السنة
intent-phrase-open = افتح منتقي { $applicationName }
intent-phrase-search = ابحث في مراجع { $applicationName }

## The picker

picker-search-label = ابحث في المراجع
picker-chosen-count =
    { $count ->
        [zero] لم يُختر شيء
        [one] مرجع واحد مختار
        [two] مرجعان مختاران
        [few] { $count } مراجع مختارة
        [many] { $count } مرجعًا مختارًا
       *[other] { $count } مرجع مختار
    }
picker-result-count =
    { $count ->
        [zero] لا نتائج
        [one] نتيجة واحدة
        [two] نتيجتان
        [few] { $count } نتائج
        [many] { $count } نتيجة
       *[other] { $count } نتيجة
    }
picker-native-reference-count =
    { $count ->
        [zero] لم يُختر شيء
        [one] مرجع واحد مختار
        [two] مرجعان مختاران
        [few] { $count } مراجع مختارة
        [many] { $count } مرجعًا مختارًا
       *[other] { $count } مرجع مختار
    }
picker-native-resumed-minutes =
    { $count ->
        [zero] من حيث توقفت، قبل أقل من دقيقة
        [one] من حيث توقفت، قبل دقيقة
        [two] من حيث توقفت، قبل دقيقتين
        [few] من حيث توقفت، قبل { $count } دقائق
        [many] من حيث توقفت، قبل { $count } دقيقة
       *[other] من حيث توقفت، قبل { $count } دقيقة
    }
picker-bar-paste = الصق في { $app }
picker-copied = نُسخ
picker-clear-search = امسح البحث
picker-commands = الأوامر
picker-best-matches = أفضل التطابقات
picker-closest-matches = أقرب التطابقات
picker-references = المراجع
picker-undo = تراجع
picker-native-open = افتح Ibis
picker-native-quit = أنهِ Ibis
picker-native-panel = Ibis، منتقي الاستشهادات
keys-shortcut = الاختصار

picker-native-settings-libraries = المكتبات
picker-native-settings-paste-access = إذن اللصق
picker-native-settings-give-back = استعد الحافظة بعد اللصق
picker-native-settings-give-back-description = بعد ثانية من اللصق، يعيد Ibis ما كنت قد نسخته، حين يسمح macOS لـ Ibis بقراءة الحافظة دون أن يسأل. لا تُعاد كلمات المرور، ولا ما يعدّه تطبيقٌ نسخًا خاصًا، ولا النص المنسوخ داخل Ibis. قد يحصل تطبيقٌ بطيء في قراءة اللصق على نسختك السابقة بدلًا منه.
picker-native-settings-give-back-words = الحافظة استعادة سابق السجل مدير clipboard restore
picker-native-settings-library-description = اختر المكتبة التي يبحث فيها Ibis.
picker-native-settings-picker = المنتقي
picker-native-edit-menu = تحرير
picker-native-redo = إعادة
picker-native-cut = قص
picker-native-copy = نسخ
picker-native-paste = لصق
picker-native-select-all = تحديد الكل
picker-native-login-item-remove = أزل عنصر تسجيل الدخول
picker-native-window-menu = نافذة
picker-native-close-window = أغلق النافذة
picker-native-help-menu = مساعدة
picker-native-paste-step-return = عد إلى مستندك وافتح Ibis مرة أخرى. اضغط Return للمحاولة مجددًا.
picker-native-shortcut-needs-modifier =
    { $platform ->
        [windows] أضف Ctrl أو Alt. لا يكفي Shift وحده.
       *[other] أضف Control أو Option أو Command. لا يكفي Shift وحده.
    }
picker-native-copy-diagnostics = انسخ التشخيصات
picker-native-diagnostics-copied = نُسخت التشخيصات. لا تحوي عناوين ولا مفاتيح ولا مسارات ملفات.
picker-native-settings-give-back-line = يعيد ما كنت قد نسخته، بعد ثانية من اللصق.
picker-key-origin = { $key } · { $sources }
picker-order-kept = يُحافَظ على ترتيبك
picker-your-order = ترتيبك
picker-choose-project = تحقّق مقابل ملف ‎.bib…
picker-choose-other-project = تحقّق مقابل قائمة مراجع أخرى…
picker-open-zotero = افتح Zotero
picker-show-in-zotero = اعرض في Zotero
picker-source-changed = تغيّرت المكتبة؛ اختر المرجع مرة أخرى.
picker-search-placeholder = ابحث في المراجع…
picker-drag-search-bar = اسحب حافة شريط البحث لتحريك المنتقي
picker-search-error = تعذّر على Ibis البحث في مكتبتك. استخدم «إعادة التحميل»، ثم حاول مجددًا.
picker-copy-error = لم يُنسخ شيء. حاول مجددًا، أو استخدم «إعادة التحميل».
picker-snapshot-changed = تغيّرت المكتبة. ابحث مجددًا واختر المراجع ثانيةً قبل النسخ.
picker-shared-key = أكثر من مرجع يحمل المفتاح { $key }، لذا لا يمكن الاستشهاد به بالمفتاح. أعطِ أحدها مفتاحًا مختلفًا في Zotero أو في ملف ‎.bib.
picker-using-shorthand = يُستخدم { $value }
picker-apply = طبّق
picker-shorthand-hint = «{ $word } 417» لصفحة، و«see { $word }» لكلمة «see».
picker-tip-page = في المرة القادمة، اضغط { $key } لتعديل الصفحة.
picker-tip-add = في المرة القادمة، اضغط { $key } لإضافة مرجع.
picker-tip-actions = في المرة القادمة، اضغط { $key } لفتح الإجراءات.
picker-tip-commands = اكتب > للعثور على أمر.
picker-tip-card-title = هل تعلم؟
picker-tip-card-commands = اكتب > في البحث لتشغيل أي أمر.
picker-tip-card-peek = تعرض «نظرة» تفاصيل المرجع وملف PDF بجانب المنتقي.
picker-tip-card-details = انقر الاستشهاد لإضافة صفحة أو كلمات حوله.
picker-tip-card-lookup = الصق DOI أو رابطًا لإضافة مرجع ليس لديك.
picker-tip-card-drag = اسحب المنقار بجانب الاستشهاد إلى مستندك.
picker-tip-card-bibliography = «انسخ قائمة المراجع» في الأوامر تنسخ قائمة المراجع.
picker-tip-card-verify = «تحقّق من الاستشهادات» تفحص الاستشهادات المنسوخة مقابل مكتبتك.
picker-tip-card-fields = اكتب a:Vale أو y:2021 للبحث عن مؤلف واحد أو سنة واحدة.
picker-kept-words = أُبقيت كلمات. لصفحةٍ، أضف فاصلة: «room, 22».
picker-practice-offer = جرّب اللصق هنا أولًا: اضغط Enter.
picker-practice-pasted = لُصق { $citation } هنا. بعد ذلك، يلصق Enter في تطبيقك.
picker-search-as-typed = ابحث كما كُتب
picker-apply-locator = طبّق محدد الموضع على { $key }
picker-key-formats = تنسيقات المفاتيح
picker-formatted-styles = أنماط الاستشهاد
picker-format-active-project = المشروع · { $name }
picker-share-formats = شارك المراجع
picker-formats-more = المزيد
picker-filter-formats = صفِّ التنسيقات
picker-format-for-app = { $format } · { $app }
picker-format-this-paste = { $format } · هذا اللصق
picker-format-remembered = محفوظ لـ { $app }.
picker-format-suggested = مقترح لـ { $app }.
picker-format-app-default = لا تنسيق محفوظًا لـ { $app }، لذا يُطبَّق تنسيقك الافتراضي.
picker-format-no-app = لا يعرف Ibis لأي تطبيق هذا، لذا يُطبَّق تنسيقك الافتراضي.
picker-format-held = يُطبَّق { $format } على هذا اللصق فقط.
picker-pick-replaces = اختيارك يحلّ محله.
picker-pick-remembered = يُحفظ اختيارك لهذا التطبيق.
picker-pick-default = يصبح اختيارك هو الافتراضي.
picker-pick-this-paste = يُطبَّق اختيارك على هذا اللصق فقط.
picker-pick-to-remember = اختر تنسيقًا ليُحفظ لهذا التطبيق.
picker-pick-to-set-default = اختر تنسيقًا ليصبح الافتراضي.
picker-for-app = لـ { $app }
picker-pick-heading-default = التنسيق الافتراضي
picker-pick-heading-this-paste = هذا اللصق فقط
picker-paste-from-now-on = الصق في { $app } من الآن فصاعدًا
picker-copy-only = انسخ فقط
picker-preview = معاينة
picker-citation-details = تفاصيل الاستشهاد
picker-details = التفاصيل
picker-citation-warnings = تحذيرات الاستشهاد
picker-window-reset = أُعيد تعيين موضع النافذة.
picker-notices = الإشعارات
picker-undo-failed = تعذّر التراجع. حاول مجددًا.
picker-preview-pending = جارٍ التنسيق…
picker-preview-error = تعذّر تنسيق هذا الاستشهاد. اختر نمطًا آخر، أو انسخ مفاتيح الاستشهاد.
picker-preview-refused = تعذّر تجهيز هذا الاستشهاد. أغلق Ibis وافتحه مجددًا للمحاولة.
picker-preview-style-error = تعذّر التنسيق بنمط { $style }. اختر نمطًا آخر، أو انسخ المفاتيح.
picker-entry-only = تعتمد أرقام { $style } على مستندك كله، لذا ينسخ Ibis مدخل المرجع بدلًا منها.
picker-entry-only-short = مدخل المرجع
picker-first-note = تُختصر الحواشي اللاحقة للعمل نفسه، وأيّ حاشية تأتي أولًا يعتمد على مستندك كله، لذا ينسخ Ibis الحاشية الأولى كاملة.
picker-first-note-short = الحاشية الأولى كاملة
picker-shelf-stale = تغيّرت المكتبة. تُقرأ مجددًا…
picker-dismiss = تجاهل
picker-dismiss-warnings = تجاهل تحذيرات النسخ
picker-copy-warnings = تحذيرات النسخ
picker-citation-selection = اختيار الاستشهاد
picker-selected-references = المراجع المختارة
picker-details-add = أضف مرجعًا
picker-search-results = نتائج البحث
picker-results = النتائج
picker-no-date = بلا تاريخ
picker-native-read-date = قُرئ في { $date }
picker-added-to-citation = أُضيف إلى الاستشهاد
picker-add-named = أضف { $name } إلى الاستشهاد
picker-remove-named = أزل { $name } من الاستشهاد
picker-pasted-list = القائمة الملصقة
picker-paste-into = الصق في { $app } · { $output }
picker-bar-paste-entries =
    { $count ->
        [zero] الصق المدخلات في { $app }
        [one] الصق المدخل في { $app }
        [two] الصق المدخلين في { $app }
        [few] الصق { $count } مدخلات في { $app }
        [many] الصق { $count } مدخلًا في { $app }
       *[other] الصق { $count } مدخل في { $app }
    }
picker-bar-copy =
    { $count ->
        [zero] انسخ
        [one] انسخ
        [two] انسخ الاستشهادين
        [few] انسخ { $count } استشهادات
        [many] انسخ { $count } استشهادًا
       *[other] انسخ { $count } استشهاد
    }
picker-bar-copy-entries =
    { $count ->
        [zero] انسخ المدخلات
        [one] انسخ المدخل
        [two] انسخ المدخلين
        [few] انسخ { $count } مدخلات
        [many] انسخ { $count } مدخلًا
       *[other] انسخ { $count } مدخل
    }
picker-bar-send = أرسل إلى المحرر
picker-bar-change = غيّر الاستشهاد
picker-bar-practice = الصق هنا للتجربة
picker-bar-refused = لم يُلصق ولم يُنسخ. { $reason }
picker-last-outcome = آخر نتيجة. { $outcome }
picker-closest-match = أقرب تطابق
picker-spelling-match = تطابق إملائي
picker-closest-match-warning = «{ $title }» أقرب تطابق: لم تتطابق إلا بعض كلمات البحث.
picker-no-matches = لا مراجع مطابقة
picker-no-matches-for = لا تطابقات لـ «{ $query }»
picker-no-matches-in-library = لا شيء في { $name } يطابق. ابحث عنه على الإنترنت، أو جرّب كلمات أقل.
picker-filter-obstacle = لا تطابقات مع هذا المرشح
picker-filter-obstacle-hint = وسمٌ أو سنةٌ أو حقلٌ في بحثك لا يُبقي شيئًا.
picker-scope-obstacle-hint = بعض مكتبات Zotero لديك مستبعدة من هذا البحث.
picker-not-in-libraries = ليس في مكتباتك
picker-not-in-libraries-hint = أضفه إلى مكتبتك، ثم ابحث مجددًا.
picker-search-all-libraries = ابحث في كل مكتبات Zotero
picker-more = المزيد
picker-keep-my-order = حافظ على ترتيبي
picker-change-last-citation = غيّر آخر استشهاد
picker-paste-reference-list = الصق قائمة المراجع
picker-copy-reference-list = انسخ قائمة المراجع
picker-reference-list-title = قائمة المراجع
picker-reference-list-help =
    { $count ->
        [zero] لم تستشهد بأي مرجع في { $app } منذ فُتح Ibis
        [one] المرجع الذي استشهدت به في { $app } منذ فُتح Ibis
        [two] المرجعان اللذان استشهدت بهما في { $app } منذ فُتح Ibis
        [few] المراجع الـ { $count } التي استشهدت بها في { $app } منذ فُتح Ibis
        [many] المراجع الـ { $count } التي استشهدت بها في { $app } منذ فُتح Ibis
       *[other] المراجع الـ { $count } التي استشهدت بها في { $app } منذ فُتح Ibis
    }
picker-forget-recent = انسَ الاستشهادات الأخيرة
picker-change-citation = غيّر الاستشهاد · { $format }
picker-keep-open = أبقِ النافذة مفتوحة
picker-keep-open-menu = أبقِ النافذة مفتوحة
picker-change-format = غيّر التنسيق…
picker-drag-citation = اسحب الاستشهاد إلى أي تطبيق
picker-more-title = إجراءات أخرى ({ $keys })
picker-use-zotero = استخدم Zotero
picker-library-region = المكتبة
picker-picker-actions = إجراءات المنتقي
picker-library-status = حالة المكتبة
picker-reload-library = أعد تحميل المكتبة
picker-try-again = حاول مجددًا
picker-choose-zotero-profile = اختر ملف Zotero الشخصي…
picker-zotero-profile = ملف Zotero الشخصي
picker-choose-library-menu = اختر مكتبة…
picker-format-label = تنسيق الاستشهاد
picker-quit-label = أنهِ Ibis
picker-settings = الإعدادات…
picker-zotero-libraries = مكتبات Zotero
picker-search-in = ابحث في
picker-all-libraries = كل المكتبات
picker-my-library = مكتبتي
picker-group-library = المجموعة { $id }
picker-keep-one-library = أبقِ مكتبة Zotero واحدة على الأقل مفعّلة.
picker-project-state =
    { $state ->
        [in] موجود في { $name }
        [missing] غير موجود في { $name }
        [could-not-check] تعذّر التحقق من { $name }
        [repeated] يتكرر المفتاح أكثر من مرة
       *[may-name-another] قد يشير المفتاح إلى مرجع آخر
    }
picker-project-lines =
    { $count ->
        [zero] الأسطر { $lines }
        [one] السطر { $lines }
        [two] السطران { $lines }
        [few] الأسطر { $lines }
        [many] الأسطر { $lines }
       *[other] الأسطر { $lines }
    }
picker-project-reading = تُقرأ { $name }
picker-project-undo = تراجع عن إلحاق قائمة المراجع لـ { $project }
picker-project-undone = استُعيدت قائمة المراجع لـ { $project }.
picker-project-damaged = تعذّرت قراءة { $name } كاملًا، لذا لا يُعدّ شيء مفقودًا.
picker-project-failed = تعذّرت قراءة { $name }.
picker-project-problem-unavailable = إنه غير موجود، أو لم يصل إلى هذا الحاسوب بعد.
picker-project-problem-not-a-file = إنه ليس ملفًا.
picker-project-problem-too-large = حجمه أكبر من 64 ميبيبايت.
picker-project-problem-not-utf8 = ليس نصًا بترميز UTF-8.
picker-project-problem-changing = ما زال يتغيّر.
picker-project-problem-not-bibtex = يجب أن يكون ملف BibTeX أو BibLaTeX.
picker-project-checking = يُتحقَّق مقابل { $name }
picker-project-check-lines =
    { $count ->
        [zero] تحقّق من الأسطر { $lines }.
        [one] تحقّق من السطر { $lines }.
        [two] تحقّق من السطرين { $lines }.
        [few] تحقّق من الأسطر { $lines }.
        [many] تحقّق من الأسطر { $lines }.
       *[other] تحقّق من الأسطر { $lines }.
    }
picker-stop-project = أوقف التحقق مقابل { $name }
picker-copy-project-entry = انسخ المدخل لـ { $name }
picker-project-entry =
    { $outcome ->
        [copied] نُسخ مدخل { $key } كما هو في ملفك، بما في ذلك أي حقل ملف أو ملاحظة. راجعه، ثم أضفه إلى { $name }.
        [no-original] لا يوجد لهذا المرجع مدخل BibTeX أصلي هنا. صدّره من مدير المراجع بلهجة مشروعك، مع الإبقاء على مفتاحه.
        [changed] تغيّرت المكتبة أو قائمة المراجع. ابحث مجددًا، ثم حاول مرة أخرى.
        [repeated] يكرر ملف المكتبة هذا المفتاح، لذا لا يعرف Ibis أي مدخل ينسخ.
       *[dependency] يعتمد هذا المدخل على crossref أو xdata أو @string لا يمكن نقله معه. صدّره من مدير المراجع، مع الإبقاء على مفتاحه.
    }
picker-editor-waiting = يُستشهد لمحررك بتنسيق { $format }. يلغي Esc.
picker-editor-asking = يُستشهد لمحررك. يلغي Esc.
picker-send = أرسل · { $format }
picker-delivery-editor = المحرر
picker-delivery-clipboard = الحافظة
picker-delivery-paste = لصق تلقائي
picker-find-source = ابحث عن { $name }…
picker-find-source-unnamed = ابحث…
picker-show-source-folder =
    { $platform ->
        [macos] اعرض في Finder
       *[other] اعرض في المجلد
    }
picker-open-source = افتح { $name }
picker-open-library = افتح المكتبة
picker-source-open-failed =
    { $source ->
        [zotero] تعذّر فتح Zotero. حاول مجددًا.
       *[file] تعذّر فتح الملف المصدر. حاول مجددًا.
    }
picker-warning-count =
    { $count ->
        [zero] لا تحذيرات
        [one] تحذير واحد
        [two] تحذيران
        [few] { $count } تحذيرات
        [many] { $count } تحذيرًا
       *[other] { $count } تحذير
    }
picker-copy-citations =
    { $count ->
        [zero] انسخ الاستشهادات
        [one] انسخ استشهادًا واحدًا
        [two] انسخ استشهادين
        [few] انسخ { $count } استشهادات
        [many] انسخ { $count } استشهادًا
       *[other] انسخ { $count } استشهاد
    }
picker-entry-output =
    { $count ->
        [zero] لا مدخلات بنمط { $style }
        [one] مدخل بنمط { $style }
        [two] مدخلان بنمط { $style }
        [few] { $count } مدخلات بنمط { $style }
        [many] { $count } مدخلًا بنمط { $style }
       *[other] { $count } مدخل بنمط { $style }
    }
picker-missing-citations = ليس في مكتبتك: { $keys }
picker-matched-in =
    { $field ->
        [doi] تطابق في DOI
        [keyword] تطابق في الكلمات المفتاحية
        [container] تطابق في المجلة أو الكتاب
        [abstract] تطابق في الملخص
        [identifier] تطابق في معرّف أو رابط
        [publisher] تطابق في الناشر
        [collection] تطابق في مجموعة
        [type] تطابق في نوع المرجع
        [note] تطابق في ملاحظة
        [attachment] تطابق في مرفق
        [citekey] تطابق في مفتاح الاستشهاد
        [year] تطابق في السنة
       *[other] تطابق في { $field }
    }
picker-recent-heading =
    { $state ->
        [cited] استُشهد به هنا مؤخرًا
       *[added] أُضيف مؤخرًا
    }
picker-more-references = +{ $count } أخرى
picker-selection-count =
    { $count ->
        [zero] لم يُختر أي مرجع للاستشهاد
        [one] مرجع واحد مختار للاستشهاد
        [two] مرجعان مختاران للاستشهاد
        [few] { $count } مراجع مختارة للاستشهاد
        [many] { $count } مرجعًا مختارًا للاستشهاد
       *[other] { $count } مرجع مختار للاستشهاد
    }
picker-shortcut-not-used = لم يُستخدم إعداد اختصارك: { $reason }
picker-shortcut-unavailable = الاختصار { $shortcut } غير متاح: { $reason }
picker-paste-refusal =
    { $reason ->
        [paste-off] اللصق معطّل في الإعدادات.
        [unsupported-system] اللصق التلقائي غير متاح هنا.
        [no-target] لا يوجد تطبيق للصق فيه.
        [copy-only] اخترت «انسخ فقط» لهذا التطبيق.
        [nonstandard-shortcut] استخدم أمر اللصق الخاص بهذا التطبيق.
        [target-changed] تغيّر التطبيق أو النافذة المستهدفة.
        [clipboard-changed] { picker-delivery-clipboard-changed }
        [paste-expired] انتهت صلاحية اللصق.
        [no-permission] يحتاج Ibis إلى موافقتك ليلصق.
        [accessibility-required] يحتاج Ibis إلى إذن تسهيلات الاستخدام ليلصق بأمان.
        [terminal] يترك Ibis لك اللصق في الطرفية.
        [remote-desktop] يترك Ibis لك اللصق في سطح المكتب البعيد.
        [virtual-machine] يترك Ibis لك اللصق في الآلة الافتراضية.
        [secure-field] لا يلصق Ibis في حقول كلمات المرور.
        [secure-input] إدخال لوحة المفاتيح الآمن مفعّل.
        [elevated-app] { $named ->
            [yes] يعمل { $app } بصلاحيات المسؤول.
           *[no] يعمل التطبيق بصلاحيات المسؤول.
        }
        [selection-not-shown] لا يستبدل Ibis إلا نصًا عرضه عليك.
        [citation-not-selected] لا يستبدل Ibis استشهادًا إلا حين يكون محددًا.
        [prior-paste] { picker-delivery-prior-paste }
       *[paste-unavailable] تعذّر على Ibis التأكد من مكان وصول النص.
    }
picker-delivery-copied =
    { $reason ->
        [explicit-copy] نُسخ. اضغط { $key } للصق.
        [clipboard-changed] { picker-paste-refusal }
        [nonstandard-shortcut] نُسخ. { picker-paste-refusal }
        [terminal] نُسخ. استخدم أمر اللصق في الطرفية.
        [citation-not-selected] نُسخ. حدّد الاستشهاد القديم، ثم اضغط { $key }.
        [elevated-app] { $named ->
            [yes] نُسخ. يعمل { $app } بصلاحيات المسؤول. اضغط { $key } هناك.
           *[no] نُسخ. يعمل التطبيق بصلاحيات المسؤول. اضغط { $key } للصق.
        }
        [prior-paste] نُسخ. { picker-paste-refusal } { picker-delivery-check }
       *[refused] نُسخ. { picker-paste-refusal } اضغط { $key } للصق.
    }
picker-delivery-paste-sent =
    { $named ->
        [yes] أُرسل اللصق إلى { $app }.
       *[no] { picker-delivery-paste-sent-generic }
    }
picker-delivery-paste-sent-generic = أُرسل اللصق.
picker-delivery-clipboard-changed = تغيّرت الحافظة. انسخ الاستشهاد مجددًا.
picker-delivery-prior-paste = ربما أُرسل لصقٌ بالفعل.
picker-delivery-check =
    { $named ->
        [yes] راجع { $app } واضغط { $key } هناك فقط إن كان الاستشهاد مفقودًا.
       *[no] راجع مستندك واضغط { $key } فقط إن كان الاستشهاد مفقودًا.
    }
picker-delivery-uncertain =
    { $reason ->
        [ctrl-held] أرسل Ibis اللصق. اضغط Ctrl وحرّره قبل الكتابة.
        [v-held] أرسل Ibis اللصق. اضغط V وحرّره، ثم احذف حرف v الذي يكتبه.
        [ctrl-and-v-held] أرسل Ibis اللصق. اضغط Ctrl وحرّره، ثم V، واحذف حرف v الذي يكتبه.
        [word-field] { picker-word-field-unconfirmed }
       *[partial-input] تعذّر على Ibis إكمال إرسال اللصق. { picker-delivery-check }
    }
picker-delivery-write-failed = لم تقبل الحافظة الاستشهاد. حاول مجددًا.
picker-word-insert-editable = أدرج استشهادًا قابلًا للتعديل
picker-word-pasted-text = لُصق كنص عادي لأن Word تعذّر عليه إدراج استشهاد قابل للتعديل. تراجع في Word قبل إعادة المحاولة.
picker-word-copied-text = نُسخ كنص عادي لأن Word تعذّر عليه إدراج استشهاد قابل للتعديل. الصقه أو أعد فتح المنتقي لإعادة المحاولة.
picker-word-paste-uncertain = تعذّر على Word إدراج استشهاد قابل للتعديل. ابحث في المستند عن لصق نصي عادي قبل إعادة المحاولة.
picker-word-insert-failed = تعذّر على Word إدراج استشهاد قابل للتعديل أو نسخ النص. أعد فتح المنتقي لإعادة المحاولة.
picker-word-field-unconfirmed = لم يؤكد Word الإدراج. تحقّق من وجود الاستشهاد في المستند قبل إعادة المحاولة.
picker-use-usual = استخدم { $format } في { $app } مجددًا
picker-stop-writing = توقف عن استخدام { $name } في { $app }
picker-find-open = افتح PDF، أو اعرض العنصر في Zotero
picker-format-suggestion = مقترح إلى أن تختار تنسيقًا.
picker-native-cite = استشهد…
picker-native-review-additions = راجع…
picker-online-lookup = ابحث على الإنترنت
picker-online-enable-lookup = فعّل وابحث
picker-online-lookup-named = ابحث عن «{ $query }» على الإنترنت
picker-online-lookup-title = ابحث على الإنترنت
picker-online-confirm-lookup = أتفعّل الإجراءات عبر الإنترنت لإضافة المراجع؟ يرسل البحث عبر الإنترنت المعرّف أو الرابط أو نص البحث المُرسَل. يقرأ Ibis الاستشهادات القانونية الملصقة على هذا الجهاز.
picker-online-confirm-pdf = أتبحث على الإنترنت عن { $id }؟ يرسل Ibis المعرّف الموجود في ملف PDF.
picker-online-save-to-stage = احفظ هذا المرجع لإضافته إلى مسودة.
picker-flag-retracted = مسحوب
picker-flag-withdrawn = مستبعد
picker-flag-partial = مسحوب جزئيًا
picker-flag-concern = تعبير عن قلق
picker-flag-corrected = مصحَّح
picker-flag-update-line = تذكر Crossref إشعارًا عن هذا العمل. اقرأه قبل الاستشهاد.
picker-flag-dead-link = رابط معطّل
picker-flag-dead-link-line = كان هذا الرابط معطّلًا عند آخر فحص.
picker-flag-archived-line = كان هذا الرابط معطّلًا عند آخر فحص. تتوفر نسخة مؤرشفة.
picker-flag-open-notice = افتح الإشعار
picker-flag-open-doi = افتح DOI
picker-flag-open-archive = افتح النسخة المؤرشفة
picker-online-retraction = تحقّق من سحب أو تصحيح
picker-online-dead-link = افحص الرابط
picker-online-archive = ابحث عن لقطة في Wayback
picker-online-save = اطلب لقطة عامة في Wayback
picker-online-bibtex = احفظ في BibTeX
picker-online-zotero = احفظ في Zotero
picker-online-undo = تراجع عن الإضافة
picker-online-copy = انسخ النتيجة من الإنترنت
picker-online-open-pdf = افتح ملف PDF المجاني
picker-online-choose-bibtex = اختر ملف ‎.bib…
picker-online-attachment = PDF
picker-online-confirm-save = احفظ المرجع
picker-online-cancel-save = إلغاء
picker-online-cite-existing = استشهد بالموجود
picker-online-saved-bibtex = حُفظ المرجع في BibTeX.
picker-online-saved-zotero = حُفظ المرجع في Zotero.

picker-online-saved-pdf = حُفظ المرجع وملف PDF في Zotero.
picker-online-pdf-failed = حُفظ المرجع في Zotero. لم يُرفق Zotero ملف PDF.
picker-online-undone = أُلغيت الإضافة.
picker-word-bibliography = أدرج قائمة المراجع
picker-word-refresh = حدّث الاستشهادات
picker-word-restyle = غيّر نمط المستند
picker-word-restyle-named = غيّر نمط المستند إلى { $format }
picker-add-reference = أضف مرجعًا…
picker-cited-since-opening = ما استُشهد به منذ الفتح
picker-switch-library = بدّل المكتبة…
picker-open-named-source = افتح { $name }
picker-keys-navigation = التنقل
picker-keys-search = البحث
picker-keys-deliver = التسليم
picker-format-title = التنسيق
picker-format-pin = ثبّت التنسيق
picker-format-unpin = ألغِ تثبيت التنسيق
picker-format-remember-app = تذكّره لهذا التطبيق
picker-format-menu-remembered = محفوظ لهذا التطبيق: { $format }
picker-format-options = خيارات التنسيق
# Native macOS picker and menu bar.
picker-native-app = Ibis
picker-native-reset-position = أعد ضبط موضع المنتقي
picker-native-allow-paste = اسمح باللصق…
picker-native-paste-copy-mode = ينسخ Ibis الاستشهادات. اضغط ⌘V للصق.
picker-native-open-library = افتح المكتبة
picker-native-shortcut-unavailable = اختصار Ibis غير متاح.
picker-native-shortcut-not-saved = تعذّر على Ibis التأكد من حفظ الاختصار.
picker-native-start-over = ابدأ من جديد
picker-native-resumed-now = من حيث توقفت، قبل لحظات
picker-native-format = التنسيق
picker-native-cite-highlight = استشهد بهذه الصفحة
picker-native-format-value = التنسيق، { $format }
picker-native-search-hint = ابحث بأي شيء في مكتبتك.
picker-type-for-actions = اكتب > للإجراءات
picker-native-resumed-other-app = مسودتك مفتوحة في تطبيق آخر.
picker-chosen-references = المراجع المختارة
picker-keyboard-help = اختصارات لوحة المفاتيح
picker-key-move = حرّك التمييز
picker-key-run-action = نفّذ الإجراء
picker-key-next-control = عنصر التحكم التالي
picker-key-close = أغلق أو امسح
picker-key-remove-last = أزل آخر مرجع
picker-key-deliver-by-number = سلّم بالرقم
picker-key-move-token = تنقّل بين المراجع
picker-reopen-last = غيّر آخر استشهاد
picker-row-menu = إجراءات المرجع
picker-row-copy-doi = انسخ DOI
picker-row-copy-bibtex = انسخ BibTeX
picker-row-copy-link = انسخ الرابط
picker-row-copy-ris = انسخ RIS
picker-row-copy-csl-json = انسخ CSL-JSON
picker-row-open-link = افتح الرابط
picker-row-open-pdf = افتح PDF
picker-row-open-pdf-in-zotero = افتح PDF في Zotero
picker-row-reveal-pdf = اعرض PDF في Finder
picker-row-show-in-bibdesk = اعرض في BibDesk
picker-row-quick-look-pdf = نظرة سريعة على PDF
picker-row-no-local-pdf = لا يوجد لهذا المرجع ملف PDF محلي لمعاينته.
picker-row-no-local-pdf-open = لا يوجد لهذا المرجع ملف PDF محلي لفتحه.
picker-deliver-entry = سلّم مدخل قائمة المراجع
picker-tray-recent-citations = الاستشهادات الأخيرة
picker-tray-recent-bibliography = انسخ مدخل قائمة المراجع · { $citation }
picker-tray-last-ai-request = آخر طلب للذكاء الاصطناعي { $time }
picker-spotlight-library = اعرض المراجع في Spotlight
picker-spotlight-named-library = اعرض { $name } في Spotlight
picker-spotlight-explanation = يمكن لـ Spotlight العثور على هذه العناوين خارج Ibis على هذا الـ Mac.
picker-larger-picker = منتقٍ أكبر
picker-sort = رتّب النتائج
picker-sort-command = رتّب حسب { $order }
picker-sort-relevance = الصلة
picker-sort-year = السنة
picker-sort-date-added = تاريخ الإضافة
picker-remove-filter = أزل { $filter }
picker-copy-instead = انسخ بدلًا من ذلك
picker-copy-entry = انسخ مدخل قائمة المراجع
picker-preview-note = ملاحظة
picker-native-choose-title = اختر مكتبة
picker-native-sample-intro = جرّب استشهادًا واحدًا هنا قبل اختيار مكتبة.
picker-sample-card-title = جرّب Ibis بمراجع نموذجية
picker-sample-card-line = اكتب shannon، ثم اضغط Enter.
picker-sample-card-line-mac = اكتب shannon، ثم اضغط Return.
picker-use-own-library = استخدم مكتبتك…
picker-native-practice-confirm = استشهاد تجريبي
picker-native-practice-result = استشهادك التجريبي
picker-native-login-offer = أتريد فتح Ibis عند تسجيل الدخول؟
picker-native-login-offer-turn-on = فعّل
picker-native-login-offer-not-now = ليس الآن
picker-native-notice-restart = تحديث Ibis جاهز.
picker-native-notice-restart-action = أعد التشغيل للتحديث
picker-native-notice-crash = توقف Ibis بشكل غير متوقع في المرة السابقة.
picker-native-notice-crash-action = انسخ التقرير
picker-native-notice-dismiss = تجاهل الإشعار
picker-native-focus-footer = ركّز على تذييل المنتقي
picker-native-choose-sources = اختر Zotero أو ملف مكتبة.
picker-native-choose-hint = اختر Zotero أو ملف مكتبة للبحث فيه.
picker-native-choose-to-search = اختر مكتبة للبحث فيها
picker-native-use-previous-zotero = استخدم Zotero من الإصدار الليلي السابق
picker-native-previous-zotero-unreadable = تعذّر على Ibis قراءة إعدادات المكتبة من الإصدار الليلي السابق. اختر مكتبة للبحث فيها.
picker-native-settings-read-failed = تعذّر على Ibis قراءة إعداداتك.
picker-native-settings-replace-library = استبدل المكتبة…
picker-native-settings-paste-ready = مسموح
picker-native-settings-paste-access-needed = غير مسموح · ينسخ Ibis بدلًا من ذلك
picker-native-library-loading = يُفتح { $name }…
picker-native-library-loading-hint = قد تستغرق المكتبة الكبيرة دقيقة لتُفتح أول مرة.
picker-native-library-missing = تعذّر العثور على { $name }.
picker-native-library-missing-hint = ربما نُقل أو أُعيدت تسميته.
picker-library-gone = نُقل ملف المكتبة أو حُذف. اعثر عليه لتستشهد منه مجددًا.
picker-zotero-closed = أُغلق Zotero، لذا يعرض Ibis مراجعك كما كانت حين كان مفتوحًا.
picker-native-library-unreadable = تعذّر على Ibis قراءة { $name }
picker-native-locate-file = اعثر على الملف…
# $reason is a complete explanation without its final period.
picker-native-library-unreadable-detail = { $reason }.
picker-native-library-unreadable-hint = اختر ملف مكتبة آخر أو اربط Zotero.
picker-native-zotero-sharing-off = في Zotero، افتح الإعدادات › متقدم وفعّل «السماح للتطبيقات الأخرى على هذا الحاسوب بالتواصل مع Zotero». يحاول Ibis مجددًا في كل مرة يُفتح فيها.
picker-native-select-reference = اختر مرجعًا أولًا.
picker-native-no-citation = اختر مرجعًا للاستشهاد به.
picker-native-order-unavailable = يتطلب الحفاظ على ترتيبك مرجعين مضافين ونمط استشهاد.
picker-native-nothing-to-undo = لا يوجد ما يمكن التراجع عنه.
picker-native-nothing-to-redo = لا يوجد ما يمكن إعادته.
picker-native-no-draft = لا يوجد استشهاد مستأنف.
picker-native-no-missing-file = لا يوجد ملف مكتبة مفقود للعثور عليه.
picker-native-text-limit = بلغ المنتقي حدّ حجم النص.
picker-native-no-notice = لا يوجد إشعار لاتخاذ إجراء بشأنه.
picker-native-no-search = البحث فارغ بالفعل.
picker-native-citation-unavailable = تعذّر على Ibis تجهيز هذا الاستشهاد. تحقّق من المراجع المختارة والتنسيق.
picker-native-find-library = اعثر على { $name }…
picker-native-zotero = Zotero
picker-native-untitled = بلا عنوان
picker-native-cited = في الاستشهاد
picker-native-journal-article = مقال في مجلة
picker-native-other-reference = مرجع

row-et-al = وآخرون
picker-native-author-others = { $author } { row-et-al }
picker-token-two-authors = { $first } و{ $last }
picker-native-unmatched-segment = اختر مرجعًا لـ «{ $query }».
picker-native-token = الاستشهاد: { $citation }
picker-native-locator-type = نوع المحدِّد
picker-native-edit-page = عدّل الصفحة أو المحدِّد
picker-native-return = Return
picker-native-open-source = افتح المصدر
picker-native-text-larger = نص أكبر
picker-native-text-smaller = نص أصغر
picker-native-text-reset = حجم النص الافتراضي
picker-native-density = كثافة الصفوف
# macOS and Windows: search the library for text recognized on screen.
picker-native-search-from-screen = ابحث من الشاشة
picker-native-snip-no-text = لم يُعثر على نص في تلك المنطقة.
# Windows: the snipping overlay would not open.
picker-native-snip-unavailable = تعذّر على Windows فتح أداة القصاصة. انسخ لقطة شاشة بزر Print Screen، ثم اختر «استخدم لقطة الشاشة المنسوخة».
picker-native-screen-recording-required = لرسم مربع، اسمح بتسجيل الشاشة لـ Ibis في إعدادات النظام. يمكنك أيضًا نسخ لقطة شاشة بـ Control-Shift-Command-4، ثم اختيار «ابحث من الشاشة» مجددًا وتحديد «استخدم لقطة الشاشة المنسوخة».
picker-allow-screen-recording = افتح إعدادات تسجيل الشاشة
picker-use-copied-screenshot = استخدم لقطة الشاشة المنسوخة
# macOS: Screen Recording was just allowed; the system applies it only after Ibis restarts.
picker-native-screen-recording-restart = بعد تفعيل Ibis في تسجيل الشاشة، أعد تشغيل Ibis ليسمح له macOS برؤية الشاشة.
picker-native-restart-ibis = أعد تشغيل Ibis
# macOS: open Privacy & Security → Automation so Ibis may control Word.
picker-allow-automation = افتح إعدادات الأتمتة
# macOS: open Privacy & Security → Files and Folders so Ibis may read the library.
picker-allow-file-access = افتح إعدادات الملفات والمجلدات
picker-word-automation-denied = لم يسمح macOS لـ Ibis بالتحكم في Word، لذا استخدم Ibis نصًا عاديًا. في الخصوصية والأمن ← الأتمتة، فعّل Microsoft Word تحت Ibis.
picker-settings-unreadable = تعذّر على Ibis قراءة ملف إعداداته
picker-settings-unreadable-hint = افتح الإعدادات لمعرفة الخطأ أو لإعادة ضبطها. لم تتغيّر مكتبتك.
picker-native-copied-screenshot = من لقطة الشاشة التي نسختها.
picker-native-reading-screen-text = تجري القراءة…
picker-allow-paste = فعّل اللصق…
picker-native-secure-input-shortcut = إدخال لوحة المفاتيح الآمن مفعّل. قد لا يعمل الاختصار.
picker-native-access-title = اسمح لـ { $app } باللصق
picker-native-access-why = يحتاج { $app } إلى إذن تسهيلات الاستخدام ليضغط ⌘V في التطبيق الذي أتيت منه. لا يقرأ أبدًا ما تكتبه.
picker-native-access-turn-on = فعّل { $app } في القائمة
picker-native-access-drag = غير موجود؟ اسحب هذه الأيقونة إليها.
picker-native-move-earlier = انقل إلى الأمام
picker-native-move-later = انقل إلى الخلف
picker-native-read-locator = { $term } { $value }
picker-native-read-prefix = «{ $text }» قبله
picker-native-read-more =
    { $count ->
        [zero] ولا مراجع أخرى
        [one] ثم مرجع واحد آخر
        [two] ثم مرجعان آخران
        [few] ثم { $count } مراجع أخرى
        [many] ثم { $count } مرجعًا آخر
       *[other] ثم { $count } مرجع آخر
    }
picker-native-engine-disconnected = توقف محرك Ibis. حاول مجددًا.
picker-native-engine-invalid = أرسل محرك Ibis استجابة غير صالحة.
picker-native-engine-peer = تعذّر على Ibis التحقق من محركه المحلي.
picker-native-engine-newer = نسخة أحدث من Ibis قيد التشغيل. أنهِ هذه النسخة وافتح الأحدث.
picker-native-engine-launch = تعذّر على Ibis تشغيل محركه المحلي.
picker-native-engine-busy = يجري تسليم آخر من Ibis.
picker-native-engine-changed = تغيّر الاستشهاد. راجعه قبل إعادة المحاولة.
picker-native-request-failed = تعذّر على Ibis إكمال هذا الطلب. حاول مجددًا.
picker-native-before-example = انظر
picker-native-after-example = التشديد مضاف
picker-native-form-narrative = الاسم في المتن
picker-native-copy-citation = انسخ الاستشهاد
picker-native-copy-key = انسخ مفتاح الاستشهاد
picker-native-window-document = هذا المستند
picker-native-window-document-empty = أفلت مستندًا هنا للتحقق من استشهاداته وتصدير ما يستشهد به.
picker-native-window-cited = المُستشهد به
picker-native-window-cited-empty = تظهر هنا الاستشهادات التي تصنعها، حسب المستند والتطبيق.
picker-native-window-inbox = الوارد
picker-native-window-inbox-empty = راجع المراجع المضافة في إعدادات Ibis على Mac.
picker-native-window-share = المشاركة
picker-native-window-share-empty = أنشئ حزمة من المراجع وملف ‎.bib وملفات PDF لمشاركتها.
picker-native-copy-references = انسخ المراجع
picker-native-paste-reference-list = الصق قائمة المراجع
picker-native-copy-reference-list = انسخ قائمة المراجع
picker-native-reference-list-detail =
    { $count ->
        [zero] لم تستشهد بأي مرجع في { $app } منذ فُتح Ibis
        [one] المرجع الذي استشهدت به في { $app } منذ فُتح Ibis
        [two] المرجعان اللذان استشهدت بهما في { $app } منذ فُتح Ibis
        [few] المراجع الـ { $count } التي استشهدت بها في { $app } منذ فُتح Ibis
        [many] المراجع الـ { $count } التي استشهدت بها في { $app } منذ فُتح Ibis
       *[other] المراجع الـ { $count } التي استشهدت بها في { $app } منذ فُتح Ibis
    }
picker-native-format-preview = معاينة
picker-native-format-preview-unavailable = لا تتوفر معاينة
picker-why-format = لماذا هذا التنسيق؟
picker-why-documents = المستندات
picker-why-keys = مفاتيح الاستشهاد
picker-why-this-app = هذا التطبيق
picker-why-in-use = قيد الاستخدام
picker-why-alternative = تنسيق آخر
picker-why-yours-label = تنسيقك المعتاد لـ { $kind }
picker-why-suggested-label = التنسيق المقترح
picker-why-project = يستخدم { $project } التنسيق { $format }.
picker-why-remembered = يتذكر Ibis التنسيق { $format } لـ { $app }.
picker-why-yours = { $format } هو تنسيقك المعتاد لـ { $kind }.
picker-why-suggestion = يقترح Ibis التنسيق { $format } لـ { $kind }.
picker-why-held = اخترت { $format } لهذا الاستشهاد. { $reason }
picker-why-use-once = استخدمه مرة واحدة
picker-why-show-preview = اعرض المعاينة
picker-why-make-default = اجعله الافتراضي
picker-why-make-default-for = اجعله الافتراضي لـ { $app }
picker-peek-heading = معروض بتنسيق { $format }
picker-sample-sentence = احتفظت مدن الموانئ بجداول المد والجزر الخاصة بها طويلًا بعد وصول التقاويم المطبوعة
picker-sample-sentence-end = .
picker-sample-heading-references = المراجع
picker-sample-heading-bibliography = قائمة المراجع
picker-sample-heading-works-cited = الأعمال المستشهد بها
picker-peek-key = المفتاح
picker-peek-citation = الاستشهاد
picker-peek-entry = قائمة المراجع
picker-peek-choose-format = اختر تنسيق استشهاد لرؤية معاينة.
picker-peek-project = راجع قائمة مراجع المشروع قبل معاينة هذا المرجع.
picker-peek-no-entry = يترك هذا التنسيق قائمة المراجع لتطبيق الكتابة لديك.
picker-peek-numbered = يوفّر المستند رقم الاستشهاد في المتن.
picker-peek-unavailable = تعذّر تجهيز المعاينة.
picker-native-paste-short = الصق
picker-native-linux-paste-destination = التطبيق السابق
picker-native-remember-format = تذكّره لـ { $app }
picker-native-format-project = المشروع: { $name }
picker-native-format-project-blocked = افتح { $name } في منتقي سطح المكتب للتحقق من قائمة مراجعه قبل الاستشهاد.
picker-native-use-usual = استخدم { $format } مجددًا
picker-native-forget-format = انسَ التنسيق لـ { $app }
picker-assistant-output = اقترح { $app } { $title }.
picker-assistant-output-more =
    { $count ->
        [zero] اقترح { $app } { $title }.
        [one] اقترح { $app } { $title } وعنصرًا آخر.
        [two] اقترح { $app } { $title } وعنصرين آخرين.
        [few] اقترح { $app } { $title } و{ $count } عناصر أخرى.
        [many] اقترح { $app } { $title } و{ $count } عنصرًا آخر.
       *[other] اقترح { $app } { $title } و{ $count } عنصر آخر.
    }
picker-assistant-insert = راجع الاستشهاد
picker-assistant-export = احفظ التصدير…
picker-assistant-export-done = حُفظ التصدير المقترح.

## Settings

app-tray-settings = الإعدادات…
settings-about = حول Ibis
settings-search = ابحث في الإعدادات
settings-no-results = لا إعدادات تطابق ‘{ $query }’
about-version = الإصدار { $version }
general-login-place =
    { $platform ->
        [macos] إعدادات النظام > عام > عناصر تسجيل الدخول
        [windows] الإعدادات > التطبيقات > بدء التشغيل
       *[linux] إعدادات تطبيقات بدء التشغيل في سطح المكتب لديك
    }
general-login-label =
    { $platform ->
        [macos] افتح عند تسجيل الدخول
        [windows] شغّل Ibis عند تسجيل الدخول
       *[linux] شغّل عند تسجيل الدخول
    }
general-paste-open = افتح إعدادات النظام
look-appearance = المظهر
look-system = النظام
look-light = فاتح
look-dark = داكن

## The Word pane and Obsidian

word-pane-copied =
    { $count ->
        [zero] لم يُنسخ أي عمل بتنسيق { $format }.
        [one] نُسخ عمل واحد بتنسيق { $format }.
        [two] نُسخ عملان بتنسيق { $format }.
        [few] نُسخت { $count } أعمال بتنسيق { $format }.
        [many] نُسخ { $count } عملًا بتنسيق { $format }.
       *[other] نُسخ { $count } عمل بتنسيق { $format }.
    }
word-pane-cited-times =
    { $count ->
        [zero] لم يُستشهد به
        [one] استُشهد به مرة واحدة
        [two] استُشهد به مرتين
        [few] استُشهد به { $count } مرات
        [many] استُشهد به { $count } مرة
       *[other] استُشهد به { $count } مرة
    }
obsidian-cited-count =
    { $count ->
        [zero] لا استشهادات
        [one] عمل واحد مستشهد به
        [two] عملان مستشهد بهما
        [few] { $count } أعمال مستشهد بها
        [many] { $count } عملًا مستشهدًا به
       *[other] { $count } عمل مستشهد به
    }
obsidian-missing-count =
    { $count ->
        [zero] لا شيء مفقود
        [one] واحد مفقود
        [two] اثنان مفقودان
        [few] { $count } مفقودة
        [many] { $count } مفقودًا
       *[other] { $count } مفقود
    }
