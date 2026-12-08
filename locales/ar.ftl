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
