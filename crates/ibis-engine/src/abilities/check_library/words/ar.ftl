check-library-title = { home-check-library }
check-library-help = قارن الإصدارات التي استشهدت بها مؤخرًا وتحقّق من المعرّفات والأسماء والنسخ المجانية في هذه المكتبة.
check-library-identifiers = جارٍ فحص معرّفات DOI وISBN…
check-library-names = جارٍ طلب أسماء أكمل من ORCID…
check-library-free-copy = نسخة مجانية من «{ $title }»
check-library-twice-keys = «{ $title }» موجود أكثر من مرة في هذه المكتبة: { $keys }
check-library-checked = { $changes ->
    [0] لا تغييرات مقترحة
    [zero] لا تغييرات مقترحة
    [one] تغيير واحد للمراجعة
    [two] تغييران للمراجعة
    [few] { $changes } تغييرات للمراجعة
    [many] { $changes } تغييرًا للمراجعة
   *[other] { $changes } تغيير للمراجعة
}، { $findings ->
    [0] { $part ->
        [0] لم يُعثر على شيء آخر.
       *[other] لا نتائج أخرى فيما فُحص.
    }
    [zero] لم يُعثر على شيء آخر.
    [one] نتيجة أخرى واحدة.
    [two] نتيجتان أخريان.
    [few] { $findings } نتائج أخرى.
    [many] { $findings } نتيجة أخرى.
   *[other] { $findings } نتيجة أخرى.
}
check-library-never = لم يُفحص بعد
check-library-today = { $part ->
    [0] فُحص اليوم
   *[other] فُحص جزء منها اليوم
}
check-library-days = { $part ->
    [0] { $count ->
        [zero] فُحص اليوم
        [one] فُحص أمس
        [two] فُحص قبل يومين
        [few] فُحص قبل { $count } أيام
        [many] فُحص قبل { $count } يومًا
       *[other] فُحص قبل { $count } يوم
    }
   *[other] { $count ->
        [zero] فُحص جزء منها اليوم
        [one] فُحص جزء منها أمس
        [two] فُحص جزء منها قبل يومين
        [few] فُحص جزء منها قبل { $count } أيام
        [many] فُحص جزء منها قبل { $count } يومًا
       *[other] فُحص جزء منها قبل { $count } يوم
    }
}
