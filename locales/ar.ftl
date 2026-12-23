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

-proposal-ask-again = اطلب من التطبيق الذي أنشأه أن يقترح التغيير مجددًا.
reason-unknown-style = لا يوجد نمط بهذا الاسم.
reason-unknown-output = لا يوجد ناتج بهذا المعرّف.
reason-unknown-locale = لغة الاستشهاد هذه غير متاحة.
reason-duplicate-key = تعطي المكتبة مفتاح الاستشهاد هذا لأكثر من مدخل، لذا يتخطاها Ibis كلها. أعطِ كل مدخل مفتاحه الخاص.
reason-damaged-entry = في المكتبة مدخل بمفتاح الاستشهاد هذا، لكن تعذّر على Ibis قراءته، لذا يتخطاه.
    .app = أصلح المدخل في مكتبتك.
reason-ambiguous-key = تستخدم عدة مراجع مفتاح الاستشهاد هذا.
    .app = أعطِ كل واحد منها مفتاحه الخاص في مكتبتك.
reason-missing-key = لا مفتاح استشهاد لهذا المرجع.
    .app = اختر نمط استشهاد.
reason-missing-file = نُقل ملف المكتبة أو أُعيدت تسميته أو أُزيل.
    .app = حدّد موقع ملف المكتبة.
reason-file-read-timeout = لم تكتمل قراءة ملف المكتبة في الوقت المحدد.
reason-online-only-file = الملف متاح عبر الإنترنت فقط.
    .app = نزّله إلى هذا الحاسوب، ثم حاول مجددًا.
reason-file-changing = ما زال ملف المكتبة قيد الحفظ.
    .app = حاول مجددًا بعد حفظه.
reason-file-permission = لا يُسمح لـ Ibis بفتح ملف المكتبة.
    .app = تحقّق من أذونات الملف، ثم حاول مجددًا.
reason-app-missing = لم يُعثر على تطبيق Ibis.
reason-not-ibis = البرنامج المحدد كتطبيق Ibis ليس Ibis.
reason-no-answer = بدأ تطبيق Ibis لكنه لم يُجب.
reason-online-actions-off = الإجراءات عبر الإنترنت معطّلة. فعّلها في الإعدادات ← { settings-libraries }.
reason-online-service-off = الخدمة عبر الإنترنت التي يحتاجها هذا معطّلة. فعّلها في الإعدادات ← { settings-libraries } ← { settings-online-services }.
reason-unpaywall-email-missing = يحتاج Unpaywall إلى عنوان بريدك الإلكتروني. أضفه في الإعدادات ← { settings-libraries } ← { settings-online-services }.
reason-online-service = تعذّر على الخدمة عبر الإنترنت الإجابة. حاول مجددًا لاحقًا.
reason-online-offline = تعذّر على Ibis الوصول إلى الإنترنت. تحقّق من اتصالك، ثم حاول مجددًا.
reason-online-limited = طلبت الخدمة عبر الإنترنت من Ibis الإبطاء. انتظر دقيقة، ثم حاول مجددًا.
reason-online-not-found = تعذّر على Ibis العثور على مرجع لهذا البحث.
reason-online-input = أدخل رابطًا عامًا، أو معرّفًا أو استشهادًا قانونيًا مدعومًا، أو عنوانًا، أو عبارة بحث، أو مرجعًا واحدًا بصيغة BibTeX أو RIS أو CSL-JSON.
reason-online-pdf = تعذّر على Ibis قراءة ملف PDF المحلي هذا. تحقّق من أنه منزَّل ويمكن فتحه.
reason-online-zotero = تعذّر على Zotero حفظ المرجع. افتح Zotero وحاول مجددًا.
reason-ai-adding-disabled = إضافة المراجع معطّلة لتطبيق الذكاء الاصطناعي هذا في إعدادات Ibis.
reason-addition-duplicate = يوجد مرجع مطابق في المكتبة بالفعل أو ينتظر التأكيد.
reason-addition-changed = تغيّر المرجع أو المكتبة قبل أن يُنهي Ibis.
reason-zotero-add-authorization = افتح Zotero 10 واسمح لـ Ibis في الإعدادات › تطبيقات الذكاء الاصطناعي. اختر «السماح دائمًا» في Zotero لتفعيل الإضافات.
reason-online-bib = تعذّر على Ibis تغيير ملف BibTeX ذلك. اختر ملف ‎.bib قابلًا للكتابة وتحقّق من أن المدخل لم يتغيّر.
reason-settings-read-timeout = انتهت مهلة قراءة إعدادات مكتبة تطبيق Ibis.
reason-no-library-chosen = لم تُختر مكتبة في Ibis على هذا الحاسوب.
    .app = اختر مكتبة.
reason-zotero-update-needed = حدّث Zotero إلى الإصدار 10 لاستخدام مكتبتك في Ibis.
reason-zotero-sharing-off = Zotero مفتوح لكنه لا يشارك مكتبتك مع التطبيقات الأخرى.
reason-zotero-profile-needed = Zotero مغلق، ويحتاج Ibis إلى معرفة أي ملفاته الشخصية يقرأ.
    .app = افتح Zotero، أو اختر ملفًا شخصيًا.
reason-zotero-needs-opening = لا يمكن قراءة مكتبة Zotero وZotero مغلق.
reason-zotero-not-found = لم يُعثر على مكتبة Zotero على هذا الحاسوب.
reason-zotero-no-space = لا توجد مساحة حرة كافية لقراءة Zotero وهو مغلق.
    .app = وفّر بعض المساحة، أو افتح Zotero.
reason-zotero-reference-needed = اختر مرجعًا من مكتبة Zotero.
reason-zotero-pdf-missing = تعذّر على Ibis العثور على ملف PDF لهذا المرجع.
reason-zotero-pdf-choice-needed = لهذا المرجع عدة ملفات PDF. اختر واحدًا بمفتاح مرفقه.
reason-csv-template = لا يطابق الصف الأول في ملف CSV هذا قالب Ibis: يجب أن يسمّي عمود نوع وعمود عنوان، وألا يضم إلا الأعمدة التي يسردها القالب.
    .app = أعد تسمية الأعمدة في صفه الأول؛ يسردها قالب CSV في دليل التوافق الخاص بـ Ibis.
reason-library-cut-short = لا يحمل أي مرجع هذا المفتاح فيما قرأه Ibis، لكن المكتبة أكبر من أن تُقرأ كاملة (يتوقف Ibis عند 200000 مدخل)، لذا قد يكون المفتاح في الجزء الذي لم يقرأه.
    .app = قسّم المكتبة إلى ملفات أصغر.
reason-unknown-format = هذا الملف ليس بتنسيق يقرؤه Ibis: { -library-formats }.
    .app = اختر ملفًا آخر.
reason-duplicate-record = لسجلّين مرسلين مع الطلب المعرّف نفسه، مع عدّ 1 و"1" واحدًا، لذا لا يستطيع Ibis معرفة المقصود.
reason-rejected-record = سجل مرسل مع الطلب ليس CSL-JSON صالحًا، لذا لا يستشهد Ibis بأي سجل بدلًا من إسقاطه.
reason-no-attachment-text = لا يستطيع Ibis قراءة نص هذا المرفق: لم يفهرسه Zotero، أو أنه رابط، أو أن ملفه مفقود أو تالف أو لا يستطيع Ibis قراءته.
reason-no-pdf-text = لا نص في ملف PDF هذا للبحث فيه؛ ربما هو مسح ضوئي يحتاج إلى التعرّف الضوئي على الحروف.
reason-pdf-indexing = يجهّز Ibis نص ملف PDF هذا. تحقّق من حالة فهرسة PDF، ثم افتح المرفق مجددًا.
reason-import-format = اختر ملف BibTeX أو RIS أو EndNote XML.
reason-no-such-pages = لا نص في هذا المرفق لتلك الصفحات، أو أن بداية صفحاته غير معروفة.
reason-quote-not-found = لم يُعثر على هذه الكلمات معًا في صفحة PDF. تحقّق من الصياغة أو ابحث في PDF عن عبارة أقصر.
reason-quote-needs-pdf = اختر مرفق PDF للاقتباس منه.
reason-quote-multiple-pages = تظهر هذه الكلمات في أكثر من صفحة PDF. اختر صفحة PDF أو قدّم جزءًا أكبر من الاقتباس.
reason-page-images-unavailable = صور الصفحات غير متاحة هنا. لا يرسم Ibis صفحات PDF إلا على Mac مثبّت عليه تطبيق Ibis.
reason-destination-exists = يوجد شيء بهذا الاسم هناك بالفعل. اختر اسمًا أو مكانًا آخر؛ لا يستبدله Ibis أبدًا.
reason-destination-unwritable = تعذّر على Ibis الكتابة هناك. اختر مجلدًا موجودًا يمكنك الكتابة فيه، وفي قرصه مساحة متبقية.
reason-document-citations = تعذّر على Ibis قراءة كل مفاتيح الاستشهاد وحسمها. شغّل ibis check على المخطوطة للتفاصيل.
reason-no-document-citations = لم يجد Ibis علامات استشهاد بمفاتيح. أضف استشهادًا مثل [@key, p. 12] في Markdown أو Quarto، أو اسرد المفاتيح لمشاركتها.
reason-source-not-found = تعذّر على Ibis تشغيل محوّل مصدر بهذا الاسم.
reason-source-manager-closed = مدير المراجع غير مفتوح، ولا يقرؤه هذا المصدر إلا وهو مفتوح.
reason-source-library-needed = عدة مكتبات من مدير المراجع مفتوحة، لذا يحتاج Ibis إلى معرفة أيها يقرأ.
reason-source-library-not-found = لا تحمل أي من مكتبات مدير المراجع المفتوحة هذا الاسم.
reason-source-permission = لم يسمح نظام التشغيل لـ Ibis بأن يطلب من مدير المراجع مكتبته.
reason-source-failed = لم يقرأ محوّل المصدر المكتبة: لم يستطع، أو توقف، أو استغرق وقتًا طويلًا، أو أجاب بطريقة لا يقبلها Ibis.
reason-strict-citation = يتطلب الوضع الصارم استشهادًا كاملًا بلا خسائر أو مشكلات في المصدر.
    .app = تحقّق من المصدر وخيارات الاستشهاد قبل إعادة المحاولة.
refusal-unknown-proposal = لا يوجد اقتراح بهذا المعرّف.
    .app = افتح «أضافه الذكاء الاصطناعي» في الإعدادات لتحديث القائمة.
refusal-proposal-unreadable = تعذّرت قراءة ملف هذا الاقتراح.
    .app = { -proposal-ask-again }
refusal-store-unreadable = تعذّر على Ibis قراءة مجلد الاقتراحات. تحقّق من أن Ibis يستطيع قراءته، ثم حاول مجددًا.
refusal-not-saved = تعذّر حفظ الاقتراح بجانب إعدادات Ibis. تحقّق من أن Ibis يستطيع الكتابة هناك، ثم حاول مجددًا.
refusal-too-many = الاقتراحات المنتظرة بالفعل: { $count }.
    .app = أكّد إضافة منتظرة أو ارفضها لإفساح المجال.
refusal-too-large = يحمل الاقتراح { $kib } كيبيبايت كحد أقصى.
refusal-decided = طُبّق هذا الاقتراح أو رُفض بالفعل.
refusal-cancelled = { home-cancelled }
refusal-invalid = لا يمكن استخدام حقل في هذا الاقتراح.
refusal-invalid-field = لا يمكن استخدام `{ $field }` في اقتراح.
refusal-no-target = اختر مكتبة للإضافة إليها.
refusal-unknown-library = المكتبة المسمّاة غير مفتوحة.
refusal-unknown-reference = المرجع ليس في مكتبة مفتوحة؛ ابحث مجددًا.
refusal-library-kind = اختر مكتبة BibTeX أو Zotero لإضافة المراجع.
    .app = اختر مكتبة BibTeX أو Zotero للمرجع الجديد.
refusal-already-in-library = { reason-addition-duplicate }
refusal-not-open = المكتبة غير مفتوحة في Ibis.
    .app = افتح مكتبة الاقتراح في Ibis، ثم حاول مجددًا.
refusal-changed = { reason-addition-changed }
    .app = { -proposal-ask-again }
refusal-folder-changed = تغيّر مجلد PDF أو قائمة مراجعه أثناء حفظ Ibis لملفات PDF. شغّل الأمر مجددًا.
refusal-key-taken = يستخدم مدخل آخر مفتاح الاستشهاد هذا الآن؛ لم يُكتب شيء.
    .app = { -proposal-ask-again }
refusal-no-free-key = كل مفاتيح الاستشهاد المرشحة مستخدمة في هذه المكتبة.
refusal-damaged = تعذّرت قراءة مدخل ما في الملف، لذا يترك Ibis الملف دون تغيير.
    .app = تحقّق من المكتبة بحثًا عن مدخلات مشوّهة.
refusal-string-conflict = يعرّف الملفان @string نفسه بشكل مختلف، لذا لا يدمجهما Ibis.
    .app = اجعل التعريفين متطابقين، ثم ادمج مجددًا.
refusal-repeated = لمدخلين في الملف مفتاح الاستشهاد هذا.
    .app = أعطِ كل مدخل مفتاحًا فريدًا في ملف المكتبة.
refusal-unreadable = لا يمكن قراءة ملف المكتبة كنص.
    .app = تحقّق من أن ملف المكتبة ما زال في مكانه وقابلًا للقراءة.
refusal-backup-failed = تعذّرت كتابة نسخة احتياطية من الملف؛ لم يتغيّر شيء.
    .app = تحقّق من أن Ibis يستطيع الكتابة في مجلد إعداداته وأن في القرص مساحة حرة، ثم حاول مجددًا.
refusal-not-written = تعذّرت كتابة الملف؛ لم يتغيّر شيء.
    .app = تحقّق من أن ملف المكتبة قابل للكتابة وأن في القرص مساحة حرة، ثم حاول مجددًا.
refusal-not-downloaded = تعذّر تنزيل أيٍّ من ملفات PDF المجانية؛ لم يتغيّر شيء.
    .app = قد تعرض المواقع ملف PDF في صفحتها فقط. افتح رابط المرجع لتحفظه بنفسك.
refusal-adding-disabled = { reason-ai-adding-disabled }
refusal-zotero-authorization = { reason-zotero-add-authorization }
refusal-zotero-write = { reason-online-zotero }
refusal-lookup-off = الإجراءات عبر الإنترنت معطّلة، لذا لا يستطيع Ibis البحث عن هذا المعرّف.
    .app = فعّل الإجراءات عبر الإنترنت في الإعدادات ← { settings-libraries }، أو قدّم عنوانًا.
refusal-lookup-not-found = لا يطابق أي سجل فهرسة هذا المعرّف.
refusal-lookup-unavailable = { reason-online-service }
refusal-zotero-read-only = مجموعة Zotero هذه للقراءة فقط بالنسبة لك. اختر «مكتبتي» أو مجموعة يمكنك تعديلها.
refusal-kept-by-better-bibtex = يعيد Better BibTeX كتابة هذا الملف من Zotero، لذا لا يغيّره Ibis.
    .app = أجرِ التغيير في Zotero، أو اختر ملف ‎.bib لا يكتبه إلا Ibis.
cause-not-closed = لا يُغلق أبدًا
cause-no-key = لا مفتاح استشهاد له
cause-missing-value = حقل بلا قيمة
    .field = { $field } بلا قيمة
cause-unbalanced = أقواس حقل أو علامات تنصيصه غير متزاوجة
    .field = الأقواس أو علامات التنصيص في { $field } غير متزاوجة
cause-unexpected-text = فيه نص حيث يجب أن يكون حقل
    .field = في { $field } نص لا يستطيع Ibis قراءته
cause-unknown-type = نوعه ليس مما يعرفه Ibis
cause-conflicting = فيه قيم حقول مكررة أو متعارضة
    .field = { $field } معطى أكثر من مرة
cause-wrong-cells = فيه خلايا أكثر أو أقل من الصف الأول
cause-missing-field = حقل مطلوب فارغ
    .field = { $field } فارغ
cause-no-start = تأتي حقوله قبل أي سطر TY
cause-string-definition = تعذّرت قراءة تعريف @string
cause-unreadable = تعذّرت قراءته
cause-abbreviation = يستخدم حقل اختصارًا غير معرّف أو لا يمكن توسيعه
    .field = يستخدم { $field } اختصارًا غير معرّف أو لا يمكن توسيعه
cause-date = تعذّرت قراءة تاريخ كاملًا
    .field = تعذّرت قراءة { $field } كاملًا كتاريخ
cause-names = تعذّرت قراءة قائمة أسماء
    .field = تعذّرت قراءة الأسماء في { $field }
cause-role = لدور ما لا مقابل في CSL، لذا تُعدّ تلك الأسماء مساهمين
    .field = لا مقابل لـ { $field } في CSL، لذا تُعدّ تلك الأسماء مساهمين
cause-link = رابط خاص أو ليس عنوان ويب، لذا أُسقط
    .field = { $field } خاص أو ليس عنوان ويب، لذا أُسقط
cause-inheritance = إحالة مرجعية مفقودة أو دائرية
    .field = يسمّي { $field } مدخلًا مفقودًا أو دائريًا
cause-inheritance-limit = بلغ Ibis حدّه في قراءة المدخلات المرتبطة
    .field = يبلغ { $field } حدّ Ibis في قراءة المدخلات المرتبطة
cause-too-large = حقل أكبر من أن يُقرأ
    .field = { $field } أكبر من أن يُقرأ
cause-identifier = معرّف غير صالح
    .field = { $field } ليس معرّفًا صالحًا
cause-language = لغته ليست مما يتعرّف عليه Ibis
    .field = يسمّي { $field } لغة لا يتعرّف عليها Ibis
cause-tex-command = يستخدم أمر TeX لا يفهمه Ibis، فأُبقي كما كُتب
cause-unknown-field = حقل ليس من حقول التنسيق، لذا أُسقط
    .field = { $field } ليس من حقول التنسيق، لذا أُسقط
cause-value = تعذّرت قراءة قيمة كما كُتبت
    .field = تعذّرت قراءة { $field } كما كُتب
operation-failures-recent-history = تعذّر نسيان الاستشهادات الأخيرة. حاول مجددًا.
operation-failures-project = تعذّر تغيير ملف ‎.bib الذي يُتحقق مقابله. حاول مجددًا.
operation-failures-row-context = تعذّر فتح قائمة الصف. ينسخ Enter، ويضيف Shift+Enter.
operation-failures-status = تعذّر على Ibis التحقق من مكتبتك. اختر الملف مجددًا.
operation-failures-shortcut = تعذّر التحقق من الاختصار. افتح Ibis من شريط القوائم أو علبة النظام.
operation-failures-choose = لم يُفتح منتقي الملفات. حاول مجددًا.
operation-failures-drop-refused = أفلت ملفًا واحدًا بتنسيق { -library-formats } في كل مرة.
operation-failures-zotero = تعذّر على Ibis بدء قراءة Zotero. حاول مجددًا.
operation-failures-samples = تعذّر على Ibis تغيير المكتبة النموذجية. حاول مجددًا.
operation-failures-zotero-groups = تعذّر على Ibis سرد مجموعات Zotero. تحقّق من أن Zotero مفتوح، ثم حاول مجددًا.
operation-failures-reload = تعذّر على Ibis إعادة تحميل مكتبتك. اختر الملف مجددًا.
operation-failures-hide = تعذّر على Ibis إخفاء هذه النافذة. حاول مجددًا.
operation-failures-pin = تعذّر على Ibis تغيير التثبيت. حاول مجددًا.
operation-failures-preferences = تعذّر حفظ اختياراتك في المنتقي. تُطبَّق حتى إعادة التشغيل.
operation-failures-window-size = تعذّر على Ibis حفظ حجم النافذة. سيُحتفظ به حتى تُنهي البرنامج.
operation-failures-quit = تعذّر إنهاء Ibis. حاول مجددًا.
operation-failures-update-events = تقدّم التحديث غير متاح.
operation-failures-picker-events = تعذّر على Ibis التركيز على مربع البحث. أعد تشغيل Ibis لتحاول مجددًا.
operation-failures-library-events = قد لا تتحدّث مكتبتك تلقائيًا. استخدم «أعد التحميل»، أو أعد تشغيل Ibis.
operation-failures-find-sources = تعذّر على Ibis البحث عن المكتبات هنا. اختر ملفًا بدلًا من ذلك.
operation-failures-open-found = تعذّر فتح ذلك الملف. اختره مجددًا من القائمة الجديدة.
operation-failures-settings = تعذّر فتح الإعدادات. حاول مجددًا.
operation-failures-app-choices = تلفت اختيارات التطبيقات. اختر «الصق» أو «انسخ فقط» مجددًا.
operation-failures-app-read = تعذّر على Ibis معرفة هذا التطبيق. يُطبَّق الافتراضي.
operation-failures-app-choice = تعذّر على Ibis حفظ الاختيار لهذا التطبيق. حاول مجددًا.
operation-failures-app-delivery = حفظ Ibis التنسيق لكن ليس «الصق» أو «انسخ فقط». اختره مجددًا.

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
picker-checked-documents = الاستشهادات بهذا المرجع في المستندات المفحوصة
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
picker-tip-actions = في المرة القادمة، اضغط { $key } لفتح { -commands-name }.
picker-tip-commands = اكتب > للعثور على أمر.
picker-tip-card-title = هل تعلم؟
picker-tip-card-commands = اكتب > في البحث لتشغيل أي أمر.
picker-tip-card-peek = تعرض «نظرة» تفاصيل المرجع وملف PDF بجانب المنتقي.
picker-tip-card-details = انقر الاستشهاد لإضافة صفحة أو كلمات حوله.
picker-tip-card-lookup = الصق DOI أو رابطًا لإضافة مرجع ليس لديك.
picker-tip-card-drag = اسحب المنقار بجانب الاستشهاد إلى مستندك.
picker-tip-card-bibliography = «انسخ قائمة المراجع» في الأوامر تنسخ قائمة المراجع.
picker-tip-card-verify = «{ verify-command }» تفحص الاستشهادات المنسوخة مقابل مكتبتك.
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
picker-no-matches-in-library = لا توجد نتائج مطابقة في «{ $name }». ابحث على الإنترنت أو جرّب كلمات أقل.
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
        [ctrl-held] { picker-delivery-ctrl-held }
        [v-held] { picker-delivery-v-held }
        [ctrl-and-v-held] { picker-delivery-ctrl-and-v-held }
        [word-field] { picker-word-field-unconfirmed }
       *[partial-input] تعذّر على Ibis إكمال إرسال اللصق. { picker-delivery-check }
    }
picker-delivery-sent-copy-failed = أُدرج الاستشهاد في التطبيق. تعذّر على Ibis نسخ الاستشهاد.
picker-delivery-app-unconfirmed = أُرسل الاستشهاد. { picker-delivery-check }
picker-delivery-app-unconfirmed-copy-failed = أُرسل الاستشهاد. تحقّق من مستندك. تعذّر على Ibis نسخ الاستشهاد.
picker-delivery-app-unconfirmed-generic = أُرسل الاستشهاد. تحقّق من مستندك قبل إعادة المحاولة.
picker-delivery-app-confirmed-generic = أُدرج الاستشهاد في التطبيق.
picker-delivery-partial-input = تعذّر على Ibis إكمال اللصق. تحقّق من مستندك قبل إعادة المحاولة.
picker-delivery-ctrl-held = أرسل Ibis اللصق. اضغط Ctrl وحرّره قبل الكتابة.
picker-delivery-v-held = أرسل Ibis اللصق. اضغط V وحرّره، ثم احذف حرف v الذي يكتبه.
picker-delivery-ctrl-and-v-held = أرسل Ibis اللصق. اضغط Ctrl وحرّره، ثم V، واحذف حرف v الذي يكتبه.
picker-delivery-write-failed = لم تقبل الحافظة الاستشهاد. حاول مجددًا.
picker-word-insert-editable = أدرج استشهادًا قابلًا للتعديل
picker-word-inserted = أُدرج استشهاد قابل للتعديل في Word.
picker-word-pasted-text = تعذّر على Word إدراج استشهاد قابل للتعديل. تحقّق من النص الملصق في Word. لن يتحدّث تلقائيًا.
picker-word-copied-text = نُسخ الاستشهاد كنص ثابت لتعذّر إدراج استشهاد قابل للتعديل في Word. الصقه أو أعد فتح المنتقي لإعادة المحاولة.
picker-word-paste-uncertain = تعذّر على Word إدراج استشهاد قابل للتعديل. تحقّق من وجود استشهاد كنص ثابت في المستند قبل إعادة المحاولة.
picker-word-insert-failed = تعذّر على Word إدراج الاستشهاد القابل للتعديل. أعد فتح المنتقي واختر «نسخ» لاستخدام نص عادي.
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
picker-format-back-to-references = عُد إلى المراجع
# Native macOS picker and menu bar.
picker-native-app = Ibis
picker-native-reset-position = أعد ضبط موضع المنتقي
picker-native-allow-paste = اسمح باللصق…
picker-native-use-references = استخدم المراجع
picker-native-check-document = تحقّق من { $name }…
picker-native-bibliography-copied = نُسخت قائمة المراجع.
picker-native-bibliography-saved = حُفظت قائمة المراجع.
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
picker-key-next-control = أضف المراجع المعلّقة إن وُجدت، وإلا فانتقل إلى عنصر التحكم التالي
picker-key-previous-control = عنصر التحكم السابق
picker-key-close = أغلق أو امسح
picker-key-remove-last = أزل آخر مرجع
picker-key-deliver-by-number = سلّم بالرقم
picker-key-move-token = تنقّل بين المراجع
picker-reopen-last = غيّر آخر استشهاد
picker-row-menu = إجراءات المرجع
picker-row-files = الملفات
picker-peek-named = ألقِ نظرة على { $name }
picker-format-current = التنسيق الحالي
picker-row-copy-doi = انسخ DOI
picker-row-copy-bibtex = انسخ BibTeX
picker-row-copy-link = انسخ الرابط
picker-row-copy-ris = انسخ RIS
picker-row-copy-csl-json = انسخ CSL-JSON
picker-row-open-link = افتح الرابط
picker-row-open-pdf = افتح PDF
picker-row-open-pdf-in-zotero = افتح PDF في Zotero
picker-row-reveal-pdf = اعرض PDF في Finder
picker-row-reveal-pdf-windows = اعرض PDF في مستكشف الملفات
picker-row-reveal-pdf-linux = اعرض PDF في المجلد
picker-row-copy-pdf-path = انسخ مسار PDF
picker-row-save-pdf-copy = احفظ PDF باسم…
picker-row-pdf-copy-saved = حُفظت نسخة من PDF.
picker-row-show-in-bibdesk = اعرض في BibDesk
picker-row-quick-look-pdf = نظرة سريعة على PDF
picker-row-no-local-pdf = لا يوجد لهذا المرجع ملف PDF محلي لمعاينته.
picker-row-no-local-pdf-open = لا يوجد لهذا المرجع ملف PDF محلي لفتحه.
picker-deliver-entry = سلّم مدخل قائمة المراجع
picker-tray-recent-citations = الاستشهادات الأخيرة
picker-tray-recent-bibliography = انسخ مدخل قائمة المراجع · { $citation }
picker-tray-last-ai-request = آخر طلب للذكاء الاصطناعي { $time }
picker-command-palette = لوحة أوامر PowerToys
picker-command-palette-help = اختر المكتبات التي يمكن للوحة الأوامر البحث فيها على هذا الكمبيوتر. تعرض النتائج العناوين والمؤلفين والسنوات.
picker-desktop-search-library = عرض المراجع من { $name } في بحث سطح المكتب
picker-spotlight-library = اعرض المراجع في Spotlight
picker-spotlight-named-library = اعرض { $name } في Spotlight
picker-spotlight-explanation = يمكن لـ Spotlight العثور على هذه العناوين خارج Ibis على هذا الـ Mac.
picker-larger-picker = منتقٍ أكبر
picker-sort = رتّب النتائج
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
local-library = مكتبة Ibis
local-start = افتح Ibis لإضافة مرجعك الأول.
local-key = مفتاح الاستشهاد
local-venue = المنشور
local-merge = دمج المراجع
local-keep = الاحتفاظ بهذا المرجع وتوجيه الاستشهادات إليه
local-preview = معاينة التغييرات
local-origin = المصدر
local-disconnected = المصدر غير متصل. أعد توصيله لتحديث هذه المراجع.
picker-native-choose-hint = أضف مراجع في Ibis أو اربط مصدرًا.
picker-native-choose-to-search = اختر مكتبة للبحث فيها
picker-native-use-previous-zotero = استخدم Zotero من الإصدار الليلي السابق
picker-native-previous-zotero-unreadable = تعذّر على Ibis قراءة إعدادات المكتبة من الإصدار الليلي السابق. اختر مكتبة للبحث فيها.
picker-native-settings-read-failed = تعذّر على Ibis قراءة إعداداتك.
picker-native-settings-replace-library = استبدل المكتبة…
picker-native-settings-paste-ready = مسموح
picker-native-settings-paste-access-needed = غير مسموح · ينسخ Ibis بدلًا من ذلك
picker-native-library-loading = يُفتح { $name }…
picker-native-library-loading-hint = قد تستغرق المكتبة الكبيرة دقيقة لتُفتح أول مرة.
picker-native-library-missing = تعذّر العثور على { $name }
picker-native-library-missing-hint = ربما نُقل أو أُعيدت تسميته.
picker-library-gone = نُقل ملف المكتبة أو حُذف. لا يزال بإمكانك الاستشهاد بمراجعه.
picker-zotero-closed = أُغلق Zotero، لذا يعرض Ibis مراجعك كما كانت حين كان مفتوحًا.
picker-native-library-unreadable = تعذّرت قراءة { $name }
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
picker-native-ocr-identity = يحتاج Windows إلى إصدار Ibis المُحزّم لقراءة الصور. اكتب ما تريد البحث عنه.
picker-native-ocr-language = ثبّت التعرّف على النصوص للغتك في إعدادات Windows أو اكتب ما تريد البحث عنه.
picker-native-ocr-unavailable = تعذّرت على Windows قراءة هذه الصورة. اكتب ما تريد البحث عنه.
picker-native-suggest-clipboard = البحث عن مرجع من الحافظة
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
picker-word-automation-denied = في الخصوصية والأمن ← الأتمتة، فعّل Microsoft Word تحت Ibis. يمكنك أيضًا إعادة فتح المنتقي واختيار «نسخ» لاستخدام نص عادي.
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
picker-native-editor-delivery-unconfirmed = تعذّر على Ibis التأكّد من وصول الاستشهاد إلى المحرّر.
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
picker-assistant-output-more = اقترح { $app } { $title } وعناصر أخرى عددها { $count }.
picker-assistant-insert = راجع الاستشهاد
picker-assistant-export = احفظ التصدير…
picker-assistant-export-done = حُفظ التصدير المقترح.

shortcuts-open = افتح Ibis
shortcuts-description = انقر الاختصار، ثم اكتب اختصارًا جديدًا. يلغي Esc.
shortcuts-record = اكتب اختصارًا…
shortcuts-use-default = استخدم الافتراضي
shortcuts-change = غيّر…
shortcuts-not-assigned = غير معيّن
shortcuts-awaiting-approval = ينتظر الاختصار الموافقة في نافذة سطح المكتب.
shortcuts-open-from-launcher = افتح Ibis من مشغّل التطبيقات لإعداد الاختصار.
shortcuts-parent-unavailable = تعذّر على Ibis فتح نافذة اختصارات سطح المكتب.
shortcuts-configure-failed = تعذّر على سطح المكتب فتح إعدادات الاختصارات. حاول مجددًا.
shortcuts-failed = تعذّر على Ibis تغيير الاختصار. حاول مجددًا.
shortcuts-read-failed = تعذّر على Ibis التحقق من الاختصار. جرّب إعادة فتح الإعدادات.
shortcuts-refusal-invalid = لا يستطيع Ibis استخدام تركيبة المفاتيح هذه. جرّب اختصارًا آخر.
shortcuts-refusal-needs-modifier = أدرج Control أو Alt أو Command. لا يكفي Shift وحده.
shortcuts-refusal-app-shortcut = يُستخدم هذا الاختصار لأوامر التطبيق. أضف مفتاح تعديل آخر.
shortcuts-refusal-alt-gr = يُستخدم Ctrl+Alt مع مفتاح كتابة لـ AltGr في Windows. جرّب اختصارًا آخر.
shortcuts-refusal-in-use = قد يستخدم تطبيق آخر أو النظام هذا الاختصار. جرّب غيره.
shortcuts-refusal-unavailable =
    { $platform ->
        [windows] قد يستخدم تطبيق آخر هذا الاختصار. افتح Ibis من قائمة ابدأ.
       *[linux] الاختصارات العامة غير متاحة على سطح المكتب هذا. افتح Ibis من مشغّل التطبيقات.
    }
shortcuts-refusal-not-saved = يعمل الاختصار الآن، لكن تعذّر على Ibis حفظه للمرة القادمة. حاول مجددًا.
shortcuts-command-format = غيّر التنسيق
shortcuts-command-pin = أبقِ النافذة مفتوحة
shortcuts-command-keys = اختصارات لوحة المفاتيح
shortcuts-command-more = المزيد
shortcuts-command-change-last = غيّر آخر استشهاد
shortcuts-command-source = افتح المصدر
shortcuts-command-settings = الإعدادات
shortcuts-command-quit = أنهِ Ibis
shortcuts-picker-conflict = يُستخدم هذا الاختصار لـ { $command }. جرّب اختصارًا آخر.
shortcuts-region-search = أثناء البحث
shortcuts-region-library = مكتبتك
shortcuts-region-picker = في أي مكان في Ibis
shortcuts-region-menu = في قائمة
shortcuts-region-system = افتح Ibis
shortcuts-region-citation = في الاستشهاد
shortcuts-action-change-last = عدّل الاستشهاد الذي لصقته للتو
shortcuts-action-source = افتح المصدر
shortcuts-action-choose-source = اختر مكتبة
shortcuts-action-reveal-source = اعرض المصدر في مجلده
shortcuts-action-open = من أي تطبيق
shortcuts-action-copy = الصق الاستشهاد أو انسخه
shortcuts-action-paste = الصق الاستشهاد
shortcuts-action-copy-only = انسخ الاستشهاد
shortcuts-action-add = أضف مرجعًا آخر
shortcuts-action-move = تنقّل بين النتائج
shortcuts-action-pick = الصق نتيجة أو انسخها برقمها
shortcuts-action-peek = ألقِ نظرة على المرجع المميّز
shortcuts-action-escape = عد خطوة أو أخفِ
shortcuts-action-format = غيّر التنسيق
shortcuts-action-more = إجراءات أخرى
shortcuts-action-pin = أبقِ النافذة مفتوحة
shortcuts-action-keys = اعرض اختصارات لوحة المفاتيح
shortcuts-action-settings = افتح الإعدادات
shortcuts-action-quit = أنهِ Ibis
shortcuts-action-undo = تراجع
shortcuts-action-text-size = كبّر النص أو صغّره
shortcuts-action-citation-move = تنقّل بين المراجع
shortcuts-action-citation-remove = أزل المرجع
shortcuts-action-citation-reorder = انقل المرجع
shortcuts-action-citation-open = اعرض تفاصيله
shortcuts-action-citation-focus = انتقل إلى الاستشهاد
shortcuts-action-inspector = اعرض تفاصيل الاستشهاد
shortcuts-action-send = أرسل إلى محررك
shortcuts-action-menu-move = تنقّل في القائمة
shortcuts-action-menu-ends = انتقل إلى العنصر الأول أو الأخير
shortcuts-action-menu-choose = اختر العنصر
shortcuts-action-menu-leave = غادر القائمة وعد إلى البحث
shortcuts-or = أو
shortcuts-filter = صفِّ الاختصارات
shortcuts-empty = لا إجراءات مطابقة
shortcuts-action-find-open = افتح PDF، أو اعرض العنصر
palette-back = رجوع
palette-run = نفّذ
palette-recent = الأخيرة
palette-citation = هذا الاستشهاد
palette-reference = هذا المرجع
palette-library = هذه المكتبة
palette-ibis = Ibis
palette-word = مستند Word هذا
palette-peek = ألقِ نظرة على المرجع
palette-actions-title = { -commands-name }
palette-search-actions = ابحث في الأوامر
palette-no-actions = لا إجراءات مطابقة
palette-running = { $action }…
palette-added = أُضيف المرجع.
palette-removed = أُزيل المرجع.
palette-style-order = يُستخدم ترتيب المراجع في التنسيق.
palette-your-order = يُحافظ على ترتيبك للمراجع.
palette-undone = أُلغي تعديل الاستشهاد.
palette-redone = أُعيد تعديل الاستشهاد.
palette-started-over = مُسح الاستشهاد.
palette-cleared = مُسح البحث.
palette-dismissed = تُجوهل الإشعار.
palette-open-reference = افتح المرجع
palette-open-at-page = افتح عند الصفحة
palette-reveal-in-zotero = اكشف في Zotero
palette-page-example = اختر مرجع PDF، ثم اكتب ‎>open at page 42.
palette-search-formats = ابحث في التنسيقات
palette-no-formats = لا تنسيقات مطابقة
palette-choose = اختر
palette-no-matches = لا تطابقات
palette-use-again = استخدم { $format } في { $app } مجددًا
palette-use-for-app = استخدمه لـ { $app }
palette-use-default = استخدمه في كل مكان
palette-use-this-paste = استخدمه لهذا اللصق
palette-style-unavailable = غير متاح الآن
palette-preview-example = مثلًا
palette-preview-key = ما يلصقه Ibis
palette-preview-more = و{ $count } أخرى
palette-preview-unavailable = لا معاينة لهذا التنسيق.
palette-words-source = افتح ملف مجلد مكتبة اعرض open file folder zotero show library
palette-words-reveal-source = مجلد ملف موقع finder explorer folder file location
palette-words-choose-source = مكتبة ملف افتح بدّل غيّر library file bib zotero open switch change
palette-words-project-entry = قائمة المراجع مدخل مفقود انسخ bibliography bib entry missing copy
palette-words-project-choose = قائمة المراجع تحقق مشروع bibliography bib check project
palette-words-project-stop = قائمة المراجع تحقق أوقف bibliography bib check stop
palette-words-format = نمط ناتج تنسيق مشاركة تصدير style output apa pandoc latex syntax share export bibtex doi json
palette-words-share = شارك صدّر أرسل انسخ المراجع share export send copy references
palette-words-peek = تفاصيل معاينة نظرة معلومات details preview quick look info
palette-words-change-last = عدّل استبدل الاستشهاد السابق مجددًا edit replace previous citation again
palette-words-reference-list = قائمة المراجع الأعمال المستشهد بها مدخلات الصق انسخ bibliography references works cited list paste copy
palette-words-citation-focus = تركيز مرجع استشهاد focus token reference citation
palette-words-citation-edit = عدّل صفحة محدد تفاصيل استشهاد edit page locator details citation
palette-words-citation-move-left = انقل أعد الترتيب السابق مرجع استشهاد move reorder previous reference citation
palette-words-citation-move-right = انقل أعد الترتيب التالي مرجع استشهاد move reorder next reference citation
palette-words-citation-remove = أزل احذف مرجع استشهاد remove delete token reference citation
palette-words-keep-order = ترتيب فرز تسلسل order sort sequence
palette-words-session-references = قائمة المراجع السجل المستشهد به bibliography history cited list references
palette-words-forget-recent = امسح السجل الخصوصية الأخيرة clear history privacy recents
palette-words-pin = ثبّت عائم ابقَ أبقِ مفتوحًا pin float stay keep open
palette-words-keys = لوحة المفاتيح اختصارات مفاتيح مساعدة keyboard shortcuts keys help hotkeys
palette-words-settings = التفضيلات الخيارات الإعداد preferences options configure
palette-words-quit = خروج إغلاق إيقاف exit close stop

## Settings

app-tray-settings = الإعدادات…
settings-about = حول Ibis
settings-list-search = بحث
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

settings-pages = صفحات الإعدادات
settings-general = عام
settings-shortcuts = الاختصارات
settings-shortcuts-line = غيّر مفاتيح الأوامر في المنتقي.
settings-startup = بدء التشغيل
settings-shortcut-line = يفتح Ibis من أي تطبيق.
settings-picker-keys = في المنتقي
settings-key-line = يعمل حين يكون المنتقي مفتوحًا.
settings-key-help = اضغط تركيبة مفاتيح جديدة لتغييره، أو أعِده إلى الافتراضي. يرفض Ibis تركيبة يستخدمها النظام أو مفتاح آخر في Ibis.
settings-key-words = اختصار مفتاح لوحة المفاتيح تركيبة ربط shortcut key keyboard hotkey
settings-key-notice-action = إجراء الإشعار
settings-key-deliver = الصق الاستشهاد أو انسخه
settings-key-unreadable = لا يستطيع Ibis استخدام هذا المفتاح. جرّب حرفًا أو رقمًا أو مفتاح وظيفة مع مفتاح تعديل.
settings-key-needs-modifier =
    { $platform ->
        [macos] أضف Control أو Option أو Command، لتبقى الكتابة في حقل البحث ممكنة.
       *[other] أضف Ctrl أو Alt، لتبقى الكتابة في حقل البحث ممكنة.
    }
settings-key-system = يستخدم النظام أو تحرير النص هذه التركيبة بالفعل.
settings-key-taken-open = يستخدم الاختصار الذي يفتح Ibis هذه التركيبة بالفعل.
settings-key-taken = يستخدم { $command } هذه التركيبة بالفعل.
settings-shortcut-edge-line = يفتح Ctrl+Shift+Y أيضًا مجموعات Edge؛ غيّره هنا إن كنت تستخدمها.
settings-shortcut-edge = يفتح Ctrl+Shift+Y أيضًا المجموعات في Microsoft Edge؛ يأخذه Ibis أثناء تشغيله. غيّره هنا إن كنت تستخدم المجموعات.
settings-library-ready =
    { $count ->
        [zero] جاهزة · لا مراجع
        [one] جاهزة · مرجع واحد
        [two] جاهزة · مرجعان
        [few] جاهزة · { $count } مراجع
        [many] جاهزة · { $count } مرجعًا
       *[other] جاهزة · { $count } مرجع
    }
settings-library-missing = تعذّر العثور على هذا الملف
settings-library-unreadable = تعذّرت قراءة هذه المكتبة
settings-library-sharing-off = لا يشاركها Zotero
settings-library-not-opened = تُفتح مع المنتقي
settings-online-actions = الإجراءات عبر الإنترنت
settings-projects = المشاريع
settings-projects-line = اختر تنسيق استشهاد وقائمة مراجع اختيارية لكل مشروع.
settings-project-add = أنشئ مشروعًا
settings-project-name = اسم المشروع
settings-project-format = تنسيق الاستشهاد
settings-project-bibliography = قائمة المراجع
settings-project-append-bibliography = أضف المراجع المستشهد بها إلى قائمة المراجع
settings-project-choose-bibliography = اختر ملف BibTeX…
settings-project-clear-bibliography = امسح قائمة المراجع
settings-project-remove = أزل المشروع
settings-project-save = احفظ المشروع
settings-project-none = لا مشروع
settings-online-actions-help = عندما تطلب البحث، يُرسل المعرّف أو الرابط أو عبارة البحث إلى الخدمات التي اخترتها فقط.
settings-online-actions-words = الخصوصية الإنترنت الشبكة سحب بحث تحقق الروابط أرشيف PubMed Crossref OpenAlex Wayback
settings-online-services = الخدمات عبر الإنترنت
settings-online-services-line = لا يُرسل شيء إلى أي خدمة حتى تفعّلها.
settings-online-services-words = الخصوصية الإنترنت الشبكة الخدمات أرشيف البريد الوصول المفتوح Crossref DataCite PubMed arXiv Open Library OpenAlex Wayback Unpaywall ORCID PyPI npm CRAN GitHub Zenodo YouTube Vimeo Spotify برامج بودكاست
settings-online-service-crossref = Crossref وDataCite
settings-online-service-crossref-line = يرسل DOI أو عنوانًا وسنة إلى doi.org وCrossref وDataCite للبحث أو التحقق أو التحقق من السحب.
settings-online-service-pubmed = PubMed
settings-online-service-pubmed-line = يرسل معرّف PMID أو PMCID إلى NCBI للبحث عن مقال.
settings-online-service-arxiv = arXiv
settings-online-service-arxiv-line = يرسل معرّف arXiv إلى arXiv للبحث عنه.
settings-online-service-open-library = Open Library
settings-online-service-open-library-line = يرسل ISBN إلى Open Library للبحث عنه.
settings-online-service-openalex = OpenAlex
settings-online-service-openalex-line = يرسل كلمات البحث إلى OpenAlex. عند البحث عن أعمال ذات صلة، يرسل معرّف DOI الذي تحدده.
settings-online-service-wikidata = ويكي بيانات
settings-online-service-wikidata-line = يرسل معرّف QID إلى ويكي بيانات للبحث عن العنصر وأسماء المؤلفين أو المنشورات المرتبطة به.
settings-online-service-clinical-trials = ClinicalTrials.gov
settings-online-service-clinical-trials-line = يرسل رقم NCT إلى ClinicalTrials.gov للبحث عن التجربة.
settings-online-service-federal-register = Federal Register
settings-online-service-federal-register-line = يرسل رقم المستند إلى Federal Register للبحث عنه.
settings-online-service-court-listener = CourtListener
settings-online-service-court-listener-line = يتحقق من المجلد ومجموعة الأحكام والصفحة عبر الإنترنت. يتطلب تعيين COURTLISTENER_API_TOKEN في بيئة المحرّك.
settings-online-service-wayback = أرشيف الإنترنت
settings-online-service-wayback-line = يرسل رابطًا إلى Wayback Machine للعثور على لقطة. لا يحفظ لقطة عامة إلا حين تطلب.
settings-online-service-websites = المواقع المرتبطة
settings-online-service-websites-line = يسأل الموقع الذي يشير إليه المرجع إن كان الرابط ما زال يعمل.
settings-online-service-unpaywall = Unpaywall
settings-online-service-unpaywall-line = يرسل DOI وبريدك الإلكتروني إلى Unpaywall للعثور على نسخة مجانية.
settings-online-service-orcid = ORCID
settings-online-service-orcid-line = يرسل DOI إلى ORCID للعثور على الأسماء التي سجّلها مؤلفوه.
settings-online-service-needs-email = يحتاج إلى بريدك الإلكتروني
settings-unpaywall-email = البريد الإلكتروني لـ Unpaywall
settings-unpaywall-email-line = يحتاج Unpaywall إلى عنوان بريد إلكتروني، لا يُرسل إلا إلى Unpaywall مع كل فحص.
settings-unpaywall-email-placeholder = you@example.org
settings-permissions = الخصوصية والأذونات
settings-permission-words = إذن تسهيلات الاستخدام الخصوصية الأمن السماح الوصول permission accessibility
settings-ai = الذكاء الاصطناعي والتكاملات
settings-word-title = Microsoft Word
settings-word-fields = استشهادات قابلة للتعديل في Word
settings-word-fields-line = يُدرج Enter استشهادات تتحدّث، كما في Zotero؛ وعند إيقافه يلصق نصًا عاديًا.
settings-word-fields-words = وورد حقول تحديث تلقائي قابل للتعديل نص عادي word microsoft office fields zotero docx
settings-word = لوحة Ibis في Word
settings-word-line = اختياري: لوحة بجانب مستندك تسرد استشهاداته.
settings-word-help = ينشئ Ibis شهادة لا يستخدمها إلا هذا الحاسوب، ويطلب منك الوثوق بها، ويضيف لوحة Ibis إلى Word. تُحفظ الاستشهادات بتنسيق Zotero نفسه، لذا يستطيع Zotero تحديثها أيضًا.
settings-word-words = وورد إضافة لوحة مكوّن قائمة المراجع حقول word microsoft office add-in pane zotero docx
settings-word-ready = جاهز · في Word، انقر على Ibis في علامة التبويب «الصفحة الرئيسية». إذا لم يظهر عند بدء Word، فافتح Ibis مرة من «الوظائف الإضافية» › «وظائف المطوّرين الإضافية».
settings-word-needed = غير مُعدّة
settings-word-working = يجري الإعداد · أكّد نافذة الأمان، وقد تكون خلف هذه النافذة
settings-word-removing = تجري الإزالة · أكّد نافذة الأمان، وقد تكون خلف هذه النافذة
settings-word-missing = Word غير موجود على هذا الحاسوب
settings-word-set-up = أعِدّ Word…
settings-word-remove = أزل
settings-word-stopped = متوقفة · لا تستطيع لوحة Ibis في Word الوصول إلى Ibis
settings-word-restart = أعد التشغيل
settings-word-port-busy = برنامج آخر يستخدم المنفذ 37477 الذي تحتاجه لوحة Ibis · أنهِه، ثم حاول مجددًا
settings-word-try-again = حاول مجددًا
settings-word-expired = شهادة اللوحة توشك على الانتهاء · جدّدها وأكّد نافذة الأمان
settings-word-renew = جدّد…
settings-word-outdated = في Word لوحة Ibis أقدم
settings-word-update = حدّث
settings-updates = التحديثات
settings-updates-words = تحديث ترقية إصدار جديد ليلي update upgrade version release nightly
settings-updates-check = ابحث عن تحديثات
settings-updates-check-description = يبحث Ibis عن إصدار أحدث على GitHub بضع مرات يوميًا.
# $value is a time the app shows, such as 10:14.
settings-updates-checked = آخر فحص { $value }
settings-updates-never = لم يُفحص بعد
settings-updates-checking = يجري الفحص…
# $value is the new version, such as 0.5.
settings-updates-available = Ibis { $value } متاح
# $value is the new version, such as 0.5.
settings-updates-downloading = يجري تنزيل Ibis { $value }…
settings-updates-failed = تعذّر الفحص. سيحاول Ibis مجددًا لاحقًا.
# $value is the new version, such as 0.5.
settings-updates-ready = Ibis { $value } جاهز
settings-updates-check-now = افحص الآن
settings-updates-restart = أعد التشغيل للتحديث
settings-updates-install = ثبّت وأعد التشغيل
settings-updates-automatic = أبقِ Ibis محدّثًا
settings-updates-automatic-line = يثبّت إصدارًا جديدًا حين لا تستخدم Ibis.
settings-updates-automatic-description = يثبّت إصدارًا جديدًا حين لا تستخدم Ibis. حين يكون هذا معطّلًا، ينتظر الإصدار الجديد حتى تختار «أعد التشغيل للتحديث».
settings-paste-access-line =
    { $platform ->
        [macos] يتيح لـ Ibis ضغط ⌘V في التطبيق الذي أتيت منه.
       *[other] يتيح لـ Ibis ضغط Ctrl+V في التطبيق الذي أتيت منه.
    }
settings-text-size-words = حجم النص الخط أكبر أصغر تكبير text size font zoom
settings-row-authors = اعرض المؤلفين
settings-row-authors-line = تذكر كل نتيجة من كتبها تحت عنوانها.
settings-row-year = اعرض السنة
settings-row-year-line = تعرض كل نتيجة تاريخها في نهاية صفّها.
settings-row-venue = اعرض المجلة أو الموقع
settings-row-venue-line = تذكر كل نتيجة أين نُشرت، كمجلتها أو موقعها.
settings-doi-words = معرّف الكائن الرقمي digital object identifier DOI
settings-tags-words = كلمات مفتاحية وسوم تفاصيل الصف keywords tags
settings-row-details-words = تفاصيل الصف المؤلفون السنة التاريخ المجلة الموقع إظهار إخفاء row details authors year journal
settings-preview-panel = افتح النظرة الخاطفة بجانب المنتقي
settings-preview-panel-line = يعرض استشهاد المرجع المميّز ومدخله في قائمة المراجع أثناء البحث.
settings-preview-panel-words = لوحة معاينة استشهاد قائمة المراجع نظرة خاطفة preview peek quick look
settings-file = ملف الإعدادات
settings-file-line = كل إعداد موجود في ملف نصي واحد يمكنك تعديله.
settings-file-open = افتح ملف الإعدادات
settings-file-unreadable = لا يستطيع Ibis استخدام هذا الملف حتى يُصلح: { $reason }
settings-file-unknown = لا يستخدم Ibis هذه الإعدادات، لذا يتركها كما هي: { $names }.
settings-file-words = ملف الإعدادات نص تعديل محرر تهيئة متقدم settings file json config
settings-reset-all = أعد ضبط كل الإعدادات
settings-reset-all-line = يعيد كل إعداد كما جاء به Ibis، عدا مكتبتك.
settings-reset-all-button = أعد ضبط كل الإعدادات
settings-reset-all-confirm = أتعيد ضبط كل الإعدادات؟
settings-reset-all-confirm-line = ستعود تفضيلاتك إلى قيمها الافتراضية. يمكنك التراجع عن إعادة الضبط خلال ثماني ثوانٍ.
settings-reset-all-confirm-button = أعد الضبط
settings-reset-all-done = أُعيد ضبط كل الإعدادات.
settings-reset-all-words = إعادة ضبط الافتراضي استعادة مسح البدء من جديد reset defaults restore
settings-density-words = الصفوف التباعد مضغوط مريح القائمة الحجم rows spacing compact density
settings-about-description = الإصدار والتحديثات ومن أين يأتي Ibis.
settings-sidebar-using = استخدام Ibis
settings-sidebar-connections = الاتصالات
settings-sidebar-control = التحكم
settings-citing = الاستشهاد
settings-integrations = التكاملات
settings-online = عبر الإنترنت
settings-more = خيارات أخرى
settings-library-source = المصدر
settings-library-reload = أعد تحميل المكتبة
settings-reload = أعد التحميل
settings-library-reload-line = اقرأ أحدث المراجع من مكتبتك.
settings-zotero-profile = ملف Zotero الشخصي
settings-zotero-profile-line = اختر المكتبة التي يقرأها Ibis حين يكون Zotero مغلقًا.
settings-zotero-profile-default = اسأل عند الحاجة
settings-zotero-groups = مكتبات Zotero ومجموعاته
settings-zotero-groups-line = اختر مكتبات Zotero التي يُبحث فيها.
settings-zotero-personal = مكتبتي
settings-zotero-group = مجموعة
settings-zotero-groups-unavailable = افتح Zotero لرؤية المجموعات المتاحة.
settings-zotero-better-bibtex = استخدم مفاتيح Better BibTeX
settings-zotero-better-bibtex-line = استخدم مفاتيح Better BibTeX حين لا يكون لـ Zotero مفتاح خاص. أعد تحميل المكتبة بعد تغيير هذا الخيار.
settings-zotero-auto-export = أبقِ ملف ‎.bib محدّثًا
settings-zotero-auto-export-how = كيف
settings-zotero-auto-export-missing = Better BibTeX غير مثبّت
settings-zotero-auto-export-missing-line = لـ LaTeX أو Pandoc أو Overleaf، يستطيع مكوّن Zotero الإضافي Better BibTeX إبقاء ملف ‎.bib محدّثًا. ثبّته في Zotero من الأدوات › المكونات الإضافية.
settings-zotero-auto-export-none = لا تصدير تلقائي بعد
settings-zotero-auto-export-none-line = في Zotero، صدّر مكتبتك أو مجموعة بتنسيق Better BibLaTeX أو Better BibTeX وحدّد «أبقِه محدّثًا».
settings-zotero-auto-export-on = يبقيه Better BibTeX محدّثًا
settings-zotero-auto-export-on-line = يحدّث Better BibTeX { $files } من Zotero. يقرأها Ibis ولا يغيّرها أبدًا.
settings-library-kept = يديره Better BibTeX
settings-library-kept-line = يعيد Better BibTeX كتابة هذا الملف من Zotero، لذا يقرأه Ibis ولا يغيّره أبدًا. أضف المراجع في Zotero.
settings-citing-formats = التنسيقات
settings-default-format = تنسيق الاستشهاد وقائمة المراجع الافتراضي
settings-default-format-line = اضبط النمط المعتاد للاستشهادات وقوائم المراجع في المستندات.
settings-format-default = التنسيق المقترح
settings-app-formats = تنسيقات التطبيقات
settings-app-formats-line = أدِر التنسيقات التي تذكّرتها لتطبيقات ومواقع بعينها.
settings-edit-app-formats = أدِر التنسيقات
settings-app-formats-empty = لم تُحفظ تنسيقات لأي تطبيق أو موقع بعد.
settings-citation-locale = لغة الاستشهاد
settings-citation-locale-line = استخدم هذه اللغة للمصطلحات والتواريخ وعلامات الترقيم في الاستشهادات المنسّقة.
settings-citation-style-default = استخدم لغة النمط
settings-picker-appearance = المظهر
settings-picker-row-fields = تفاصيل النتائج
settings-picker-behaviour = السلوك
settings-double-click = أرسل بالنقر المزدوج
settings-double-click-line = انقر نقرًا مزدوجًا على مرجع مختار لتنفيذ الإجراء نفسه الذي ينفّذه Return.
settings-double-click-words = الفأرة نقر لصق نسخ استشهاد mouse click paste copy
settings-commands-in-search = افتح الأوامر بـ >
settings-commands-in-search-line = ابدأ البحث بـ > للعثور على أوامر المنتقي.
settings-commands-in-search-words = علامة أكبر من لوحة الأوامر إجراءات command palette actions
settings-item-type = اعرض نوع العنصر
settings-item-type-line = اعرض أيقونة لنوع كل مرجع بجانب عنوانه.
settings-item-type-words = أيقونة كتاب مقال نوع حقول الصف icon book article type
settings-picker-size = حجم المنتقي
settings-picker-size-line = اختر المساحة التي يشغلها المنتقي على الشاشة.
settings-picker-size-words = نافذة عرض ارتفاع مضغوط كبير window width height compact large
settings-picker-compact = مضغوط
settings-picker-standard = قياسي
settings-picker-large = كبير
settings-search-icon = أيقونة البحث
settings-search-icon-line = اختر الرمز بجانب حقل البحث في المنتقي.
settings-search-icon-words = طائر عدسة مكبرة شعار بلا ترويسة bird magnifier logo none
settings-search-icon-bird = طائر أبو منجل
settings-search-icon-magnifier = عدسة مكبرة
settings-search-icon-none = بلا
settings-remember-search = تذكّر آخر بحث
settings-remember-search-line = أعد استخدام آخر بحث أثناء تشغيل Ibis.
settings-remember-search-words = إعادة فتح الاستعلام السابق السجل history query
settings-editor-title = المحررات
settings-keys-opening = فتح Ibis
settings-keys-citing = الاستشهاد
settings-keys-navigation = التنقل
settings-keys-library = المكتبة
settings-keys-view = العرض
settings-keys-help = المساعدة والأوامر
settings-reset-picker-keys = أعد ضبط كل مفاتيح المنتقي
settings-reset-picker-keys-line = استعد المفاتيح الافتراضية لكل أوامر المنتقي على هذا الحاسوب.
settings-reset-keys-button = أعد ضبط مفاتيح المنتقي
settings-permission-portal = الاختصار العام
settings-permission-portal-line = يتيح لسطح المكتب فتح Ibis من أي تطبيق.
settings-permission-portal-ready = الاختصار مسجّل
settings-permission-portal-needed = يلزم موافقة سطح المكتب
settings-permission-shortcuts = راجع الاختصار
settings-permission-ai-line = يتيح لتطبيقات الذكاء الاصطناعي المتصلة إرسال طلبات إلى Ibis على هذا الحاسوب.
settings-permission-ai-ready = تطبيق ذكاء اصطناعي متصل
settings-permission-ai-needed = لا تطبيقات ذكاء اصطناعي متصلة
settings-permission-connections = أدِر الاتصالات
settings-permission-online-line = يسمح لعمليات بحث مختارة بإرسال معرّف أو عبارة بحثك.
settings-permission-online = راجع الإعدادات عبر الإنترنت
settings-permission-editor-line = يتيح للمحررات المحلية طلب استشهاد عبر Ibis.
settings-permission-editor-ready = يستمع للطلبات المحلية
settings-permission-editor-unavailable = مفعّل · المستمع غير متاح
settings-permission-citing = راجع اللصق
settings-permission-on = مسموح
settings-permission-off = معطّل
settings-reset-page = أعد ضبط هذه الصفحة
settings-reset-page-line = استعد القيم الافتراضية لإعدادات هذه الصفحة.
settings-page-reset-done = أُعيد ضبط الصفحة.
settings-reset-row = أعد إلى الافتراضي
settings-library-switched = بُدّلت المكتبة.
settings-changed = متغيّر عن الافتراضي
settings-settings-files = ملفات الإعدادات
settings-troubleshooting = استكشاف الأخطاء وإصلاحها
settings-import = استورد الإعدادات
settings-import-line = طبّق الخيارات القابلة للنقل من نسخة احتياطية لإعدادات Ibis.
settings-import-button = استورد…
settings-import-confirm = أتستورد الإعدادات؟
settings-import-confirm-line = يطبّق هذا الخيارات الموجودة في النسخة الاحتياطية المختارة على Ibis.
settings-import-done = استُوردت الإعدادات.
settings-export = صدّر الإعدادات
settings-export-line = احفظ نسخة احتياطية من إعداداتك القابلة للنقل.
settings-export-button = صدّر…
settings-export-done = صُدّرت الإعدادات.
settings-diagnostics = التشخيص
settings-diagnostics-line = انسخ تقريرًا دون اتصال عن مشكلة تريد مشاركتها.
settings-choose = اختر…
settings-about-title = حول
settings-about-app-name = Ibis
settings-about-creator = أنشأه Diyanko Bhowmik
settings-about-licence = ترخيص Ibis
settings-about-licence-line = اقرأ رخصة GNU Affero العمومية العامة، الإصدار 3 أو أحدث.
settings-view-licence = اعرض الترخيص
settings-about-open-source = تراخيص المصادر المفتوحة
settings-about-open-source-line = تصفّح الحزم المضمّنة في هذا الإصدار وتراخيصها.
settings-view-licences = اعرض تراخيص المصادر المفتوحة
settings-licences-search = ابحث في التراخيص
settings-licences-empty = لا تراخيص مطابقة.
settings-about-links-line = اعثر على معلومات المشروع وأبلغ عن مشكلة.
settings-about-links-button = اعرض الروابط
settings-about-changelog = سجل التغييرات
settings-about-privacy = الخصوصية
settings-about-trademarks = العلامات التجارية
settings-about-stable = مستقر
settings-about-nightly = ليلي
settings-about-development = قيد التطوير

settings-about-version-line = الإصدار { $version } · { $channel }
settings-about-build = البنية { $build }
settings-about-commit = الإيداع { $commit }
settings-welcome-file = افتح ملف مكتبة…
settings-welcome-change = غيّر…
settings-welcome-done = تم
settings-welcome-setup = مكتبتك جاهزة على هذا الكمبيوتر
settings-welcome-start = اختصارك
settings-welcome-shortcut-card-done = عُرضت بطاقة الاختصار
settings-practice-done = اكتمل التمرين
settings-advanced-title = متقدم
settings-reset-words = إعادة ضبط افتراضي استعادة استخدام الافتراضي reset default restore
# Settings window pages and visual choices.
settings-look = المظهر
settings-citations = الاستشهادات
settings-results = نتائج البحث
settings-results-count = { $count ->
    [zero] لا نتائج
    [one] نتيجة واحدة
    [two] نتيجتان
    [few] { $count } نتائج
    [many] { $count } نتيجة
   *[other] { $count } نتيجة
    }
settings-read-failed = تعذّر على Ibis قراءة إعداداتك؛ أعد فتح الإعدادات لتحاول مجددًا.
settings-forget-failed = تعذّر على Ibis نسيان تنسيق التطبيق؛ يظهر الخيار المحفوظ.
settings-open-failed = تعذّر على Ibis فتح ملف الإعدادات.
settings-choice-failed = تعذّر على Ibis حفظ هذا الخيار؛ تظهر القيمة المحفوظة.
settings-startup-words = بدء التشغيل الإطلاق إعادة التشغيل تسجيل الدخول startup launch login
settings-windows-startup-disabled-by-user = Ibis معطّل في Windows. فعّله في الإعدادات > التطبيقات > بدء التشغيل.
settings-windows-startup-disabled-by-policy = تمنع سياسة Windows بدء Ibis عند تسجيل الدخول.
settings-windows-startup-enabled-by-policy = تُبقي سياسة Windows برنامج Ibis مفعّلًا عند تسجيل الدخول.
settings-windows-startup-read-failed = تعذّر على Ibis قراءة إعداد بدء التشغيل في Windows.
settings-windows-startup-change-failed = لم يغيّر Windows ما إذا كان Ibis يبدأ عند تسجيل الدخول.
settings-paste-words = لصق نسخ الحافظة إدخال paste copy clipboard Enter
settings-app-delivery = التسليم لكل تطبيق
settings-app-delivery-line = اختر ما يفعله Enter في كل تطبيق.
settings-app-delivery-help = اختر ما يفعله Enter في كل تطبيق. يزيل «انسَ» الخيار المحفوظ للتطبيق.
settings-app-delivery-copy-only = انسخ فقط
settings-app-delivery-forget = انسَ
settings-app-delivery-empty = تظهر التطبيقات هنا بعد أن تسلّم استشهادًا.
settings-app-delivery-unknown = تطبيق غير معروف
settings-appearance-words = الوضع الداكن الفاتح السمة النظام dark light theme system
settings-shortcut-restored = استُعيد الاختصار الافتراضي
settings-newer-title = من Ibis أحدث
settings-newer-description = هذا الإعداد للقراءة فقط في هذا الإصدار من Ibis.
settings-read-only = ملف الإعدادات للقراءة فقط؛ تظهر القيمة المحفوظة.
settings-surprises-words = مفاجأة متعة بيضة عيد الفصح delight easter egg fun
settings-tips-words = هل تعلم تلميح مساعدة تعلّم tip hint help
settings-copied-text-words = إيصال منسوخ الحافظة تأكيد receipt copied clipboard
settings-open-file = افتح ملف الإعدادات
settings-open = افتح
settings-file-description = تُطبَّق التعديلات على settings.json أثناء تشغيل Ibis.
settings-obsidian = Obsidian
settings-obsidian-footer = يضع Ibis مكوّنه الإضافي في الخزائن التي تفعّلها ويبقيه محدّثًا.
settings-obsidian-vault-off = غير مثبّت
settings-obsidian-vault-on = مثبّت ومفعّل
settings-obsidian-vault-outdated = مثبّت · يوجد تحديث معلّق
settings-obsidian-vault-disabled = مثبّت · معطّل في المكونات الإضافية المجتمعية في Obsidian
settings-obsidian-reopen = أعد فتح الخزنة في Obsidian. إن سأل Obsidian، فعّل المكونات الإضافية المجتمعية.
settings-obsidian-failed = تعذّر على Ibis تغيير مكوّنه الإضافي في هذه الخزنة. تأكّد من أنك تستطيع حفظ الملفات في مجلد الخزنة، ثم أعد المحاولة.
settings-obsidian-update = حدّث
settings-welcome-obsidian-more = توجد خزائن أخرى في الإعدادات › { settings-editor-title }.
settings-welcome-office-button = أضف إلى Office
settings-welcome-recommended = موصى به
settings-welcome-get-started = ابدأ
settings-welcome-zotero-found = موجود على هذا الـ Mac
settings-welcome-file-line = ملف ‎.bib أو RIS أو EndNote من مدير المراجع لديك
settings-welcome-create-line = أنشئ ملفًا جديدًا فارغًا وأضف الأوراق بالـ DOI أو العنوان
settings-welcome-sample-line = استكشف Ibis بأوراق شهيرة من شانون إلى داروين
settings-welcome-shortcut-change = غيّره هنا الآن، أو في الإعدادات في أي وقت.
settings-welcome-library-line = ابدأ من «مكتبتي» أو افتح ملفًا أو جرّب المراجع النموذجية. يمكنك إعادة فتح هذا الدليل من قائمة المساعدة.
settings-welcome-library-footer = يمكنك تغيير هذا لاحقًا في الإعدادات.
settings-welcome-office-footer = يطلب جهاز Mac كلمة مرورك مرة واحدة. ثم أعد فتح Word أو PowerPoint أو Excel واختر Ibis في علامة التبويب «الصفحة الرئيسية».
settings-welcome-paste-sentence = غيّرت الدراسة طريقة قياسنا للمعلومات
settings-welcome-writing-title = أين تكتب؟
settings-welcome-writing-line = اختر ما ينطبق عليك. سيصبح أول تنسيق تختاره لمفاتيح الاستشهاد هو التنسيق الافتراضي.
settings-welcome-writing-footer = يبقى كل ما عدا ذلك على بُعد مفتاح واحد في الإعدادات، فلا شيء مقيّد.
settings-welcome-writing-latex = LaTeX
settings-welcome-writing-markdown = Markdown أو Pandoc
settings-welcome-writing-word = Word
settings-welcome-writing-word-line = مع وظيفة Ibis الإضافية
settings-welcome-writing-google-docs = مستندات Google
settings-welcome-writing-anywhere = في أي مكان آخر
settings-welcome-writing-anywhere-line = يتكيّف Ibis مع كل تطبيق
settings-privacy = الخصوصية
settings-monochrome-menu-bar = أيقونة أحادية اللون في شريط القوائم
settings-monochrome-menu-bar-line = يعرض أيقونة Ibis بلون واحد، مثل أيقونات النظام.
settings-monochrome-menu-bar-words = شريط القوائم أيقونة لون أحادي أسود أبيض menu bar tray icon monochrome
# Per-setting reset actions name their setting for assistive technology.
settings-use-default = استخدم الافتراضي لـ { $setting }
settings-default-restored = استُعيد الافتراضي لـ { $setting }
settings-undo-default = استعد الافتراضي لـ { $setting }
settings-details = التفاصيل…

settings-shortcut-words = لوحة المفاتيح اختصار ربط المفاتيح keyboard hotkey keybinding
settings-backup-no-settings = لا توجد إعدادات على هذا الحاسوب بعد؛ افتح Ibis واختر بعضها أولًا.
settings-backup-current-newer = { $reason }؛ حدّث Ibis قبل إعادة المحاولة.
settings-backup-current-repair = { $reason }؛ افتح Ibis لإصلاحها.
settings-backup-exists = هذا الملف موجود بالفعل؛ اختر اسمًا آخر، أو أضف ‎--force لاستبداله.
settings-backup-not-saved = تعذّرت كتابة النسخة الاحتياطية هناك.
settings-backup-not-downloaded = لم تُنزَّل النسخة الاحتياطية إلى هذا الحاسوب بعد؛ افتحها في { $platform ->
        [macos] Finder
        [windows] مستكشف الملفات
       *[other] الملفات
    } لتُنزَّل، ثم حاول مجددًا.
settings-backup-no-file = لا يوجد ملف نسخة احتياطية في ذلك المسار.
settings-backup-unreadable = تعذّرت قراءة ملف النسخة الاحتياطية.
settings-backup-not-a-backup = هذا الملف ليس نسخة احتياطية لإعدادات Ibis.
settings-backup-settings-file = هذا ملف إعدادات Ibis، وليس نسخة احتياطية؛ أنشئ نسخة احتياطية بالأمر: ibis settings export FILE
settings-backup-invalid = النسخة الاحتياطية غير صالحة: { $reason }.
settings-backup-changed = تغيّرت الإعدادات أثناء الاستعادة؛ لم يُستعد شيء. حاول مجددًا.
settings-backup-newer = أُنشئت النسخة الاحتياطية بإصدار أحدث من Ibis؛ حدّث Ibis لاستعادتها.
settings-backup-zotero-entry = النسخة الاحتياطية غير صالحة: مدخل مكتبة Zotero رقم { $position } فيها خاطئ.
settings-backup-settings-invalid = الإعدادات في النسخة الاحتياطية غير صالحة.
settings-backup-unchanged = لم يتغيّر شيء.
settings-error-changed = تغيّر settings.json أثناء الحفظ؛ حاول مجددًا
settings-error-busy = نسخة أخرى من Ibis تحفظ الإعدادات
settings-error-busy-retry = نسخة أخرى من Ibis تحفظ الإعدادات؛ انتظر حتى تنتهي، ثم حاول مجددًا
settings-error-unreadable = تعذّرت قراءة settings.json
settings-error-invalid = settings.json غير صالح
settings-error-zotero-entry = في settings.json مدخل مكتبة Zotero غير صالح
settings-error-zotero-entry-at = settings.json غير صالح: يجب أن يكون مدخل مكتبة Zotero رقم { $position } إما "user" أو { "{" }"group": <non-negative integer ID>{ "}" }
settings-error-newer = كتب إصدار أحدث من Ibis الملف settings.json
settings-error-backup-newer = كتب إصدار أحدث من Ibis الملف settings.json.bak
settings-error-backup-invalid = settings.json.bak غير صالح
settings-error-backup-unreadable = تعذّرت قراءة settings.json.bak
# Settings and ibis agents share these app connections.
settings-ai-apps = تطبيقات الذكاء الاصطناعي
# Settings navigation and preferences
settings-libraries = المكتبات
settings-connections = الاتصالات
settings-connection-writing = تطبيقات الكتابة
settings-connection-services = المساعدون والخدمات عبر الإنترنت
settings-connection-open = افتح التفاصيل
settings-google-docs = مستندات Google
settings-google-docs-line = أدرج الاستشهادات وحدّثها من شريط Ibis الجانبي في مستندات Google.
settings-google-docs-add = أضف إلى مستندات Google
settings-google-docs-connected = متصل.
settings-google-docs-off = غير متصل.
google-docs-pair = تطلب مستندات Google استخدام مكتبتك. هل تسمح؟
google-docs-allow = اسمح
google-docs-connect = اتصل بـ Ibis
google-docs-import-word = تحميل بيانات الاستشهادات من Word
google-docs-return-word = حفظ بيانات الاستشهادات لاستخدامها في Word
google-docs-pairing = اسمح بالوصول في Ibis لاستخدام مكتبتك هنا.
google-docs-caret = ضع المؤشر في فقرة خارج أي استشهاد.
google-docs-storage = يحتوي هذا المستند على بيانات استشهاد كثيرة جدًا. جرّب مستندًا أقصر.
google-docs-missing = بيانات أحد الاستشهادات مفقودة. تحقق من المستند الأصلي.
google-docs-bibl = توجد قائمة مراجع في علامة التبويب هذه. حدّثها لتحديث مدخلاتها.
google-docs-kept = أُبقي كما عُدّل
google-docs-origin-help = أصل HTTPS الدقيق للشريط الجانبي أو الجسر المنشور
google-docs-language-help = وسم لغة الواجهة للشريط الجانبي
google-docs-service = شغّل خدمة شريط مستندات Google الجانبي على هذا الحاسوب
google-docs-start-failed = تعذّر على Ibis بدء الاتصال بمستندات Google. تحقق من أصل الشريط الجانبي والمنفذ 37478.
settings-libreoffice = LibreOffice
settings-libreoffice-line = استشهادات قابلة للتحديث في Writer عبر المنتقي وقائمة Ibis.
settings-doi = البحث بـ DOI وPubMed
settings-doi-line = يبحث عن DOI أو معرّف PubMed حين تطلب.
settings-retractions = Crossref
settings-retractions-line = يتحقق من السحب في Crossref حين تطلب.
settings-links = فحص الروابط وWayback Machine
settings-links-line = يفحص رابطًا أو يطلب من Wayback Machine نسخة مؤرشفة حين تطلب.
settings-accent = لون التمييز
settings-accent-line = اختر لون التمييز في المنتقي.
settings-accent-ibis = Ibis
settings-interface-language = لغة الواجهة
language-preview = نسخة تجريبية مترجمة آليًا.
language-preview-name = { $name } (ترجمة آلية تجريبية)
settings-interface-language-line = { $review ->
    [machine] { language-preview } اختر لغة قوائم Ibis ورسائله.
   *[reviewed] اختر لغة قوائم Ibis ورسائله.
}
settings-interface-language-system-line = { $review ->
    [machine] { language-preview } اختر لغة Ibis ضمن «اللغة والمنطقة» › «التطبيقات» في «إعدادات النظام».
   *[reviewed] اختر لغة Ibis ضمن «اللغة والمنطقة» › «التطبيقات» في «إعدادات النظام».
}
settings-interface-language-open = افتح «إعدادات النظام»
settings-bibliography-format = تنسيق قائمة المراجع
settings-bibliography-format-line = اختر كيف ينسخ Ibis مدخلات قائمة المراجع من المنتقي.
settings-bibliography-rich-text = نص منسّق
settings-bibliography-plain-text = نص عادي
settings-row-citekey = اعرض مفتاح الاستشهاد
settings-row-citekey-line = اعرض مفتاح استشهاد كل مرجع في النتائج.
settings-row-doi = اعرض DOI
settings-row-doi-line = اعرض DOI حين يكون للمرجع واحد.
settings-row-tags = اعرض الوسوم
settings-row-tags-line = اعرض الوسوم المحفوظة مع كل مرجع.
settings-pinned-styles = التنسيقات المثبّتة
settings-pinned-styles-line = أبقِ التنسيقات المفضلة قرب أعلى قائمة التنسيق في المنتقي.
settings-custom-styles = أنماط CSL مخصّصة
settings-custom-styles-line = حمّل ملف ‎.csl مستقلًا لاستخدامه في المنتقي وتثبيته كمفضّل.
settings-custom-style-load = حمّل نمطًا…
settings-custom-style-folder = ملفات الأنماط المثبّتة
settings-open-folder = افتح المجلد
settings-recent-citations = سجل الاستشهادات
settings-recent-citations-line = تذكّر المراجع المستشهد بها مؤخرًا على هذا الحاسوب.
settings-clear-history = امسح سجل الاستشهادات
settings-clear-history-line = أزل المراجع الأخيرة التي حفظها Ibis.
settings-learn-search = تعلّم مما أستشهد به
settings-learn-search-line = استخدم الاستشهادات على هذا الحاسوب لترتيب نتائج البحث المتساوية في الصلة.
settings-clear-search-history = امسح سجل البحث
settings-clear-search-history-line = أزل ما تعلّمه Ibis من استشهاداتك.
settings-clear-button = امسح
settings-screen-access = قراءة الشاشة
settings-screen-access-line = يسمح لـ Ibis بقراءة النص من لقطة شاشة تلتقطها.
settings-permission-review = راجع الوصول
settings-ai-access = وصول الذكاء الاصطناعي
ai-apps-success = نجح الطلب
ai-apps-failure = فشل الطلب
ai-apps-test = اختبار البحث
ai-apps-test-help = انسخ الطلب والصقه في محادثة جديدة في هذا التطبيق.
ai-apps-test-prompt = استخدم Ibis للبحث عن عنوان في مكتبتي. اسألني عن العنوان الذي أريد البحث عنه.
ai-add-reviewed = تمت مراجعة كل الإضافات
settings-pause-ai = أوقف كل وصول الذكاء الاصطناعي مؤقتًا
settings-resume-ai = استأنف وصول الذكاء الاصطناعي
settings-pause-paste = أوقف اللصق مؤقتًا
settings-resume-paste = استأنف اللصق
settings-pause-ai-line = أوقف طلبات المساعدين في Ibis كله حتى تستأنف الوصول.
settings-ai-paused = وصول الذكاء الاصطناعي متوقف مؤقتًا في Ibis.
settings-install-cli = ثبّت أداة سطر الأوامر
settings-install-cli-line = اختر مجلدًا في PATH للأمر ibis.
settings-install-cli-windows = أضف المجلد الذي يحتوي ibis.exe إلى PATH الخاص بك.
settings-install-cli-linux = اربط الأمر ibis في ‎~/.local/bin دون تغيير إعدادات النظام.
settings-tool-path-installed = ثُبّتت أداة سطر الأوامر. افتح طرفية جديدة لاستخدامها.
settings-install-cli-button = ثبّت…
settings-copy-key = انسخ مفتاح الإعداد
settings-cancel = إلغاء
settings-reset-page-confirm = أتعيد ضبط هذه الصفحة إلى قيمها الافتراضية؟
settings-licence-no-text = لم يُرفق نص ترخيص مع هذه الحزمة.
settings-licence-see-notices = انظر إشعارات الترخيص المرفقة.
settings-welcome-create = ابدأ من جديد…
settings-welcome-practice-prompt = ابحث عن «shannon»
settings-welcome-filename = references.bib
settings-tool-installed = ثُبّتت أداة سطر الأوامر.
settings-install-cli-failed = تعذّر على Ibis إنشاء الرابط. اختر مجلدًا قابلًا للكتابة لا يحتوي على أمر ibis.
settings-app-remembered-format = { $value }، محفوظ لهذا التطبيق أو الموقع.
settings-permission-screen-open = افتح إعدادات تسجيل الشاشة
settings-library-path = المسار
settings-library-details = تفاصيل المكتبة
settings-remembered = التطبيقات والمواقع المحفوظة
settings-remembered-line = راجع أو انسَ الخيارات التي حفظتها لتطبيقات ومواقع بعينها.
settings-remembered-empty = لم يُحفظ أي تطبيق أو موقع بعد.
settings-detail-select = اختر
settings-detail-selected = مختار
settings-detail-no-results = لا إعدادات مطابقة.
settings-detail-refresh = حدّث
settings-about-links = الروابط
settings-about-copy-version = انسخ الإصدار
settings-doi-field = DOI
settings-doi-lookup = ابحث
settings-doi-enable = اسمح بالبحث عبر الإنترنت في الإعدادات للاستشهاد بالـ DOI.
settings-project-append = اسمح بالإضافة إلى قائمة مراجع هذا المشروع
settings-library-include = أدرجها في بحث المنتقي
settings-library-include-line = ابحث في هذه المكتبة المحفوظة عند فتح Ibis.

setup-sources-title = أين توجد مراجعك؟
setup-sources-line =
    { $platform ->
        [linux] يجد Ibis المرجع وينسخ استشهاده لتلصقه حيث تكتب. إنه يقرأ مكتبتك فقط، ولا يغيّرها أبدًا.
       *[other] يجد Ibis المرجع ويلصق استشهاده حيث تكتب. إنه يقرأ مكتبتك فقط، ولا يغيّرها أبدًا.
    }
setup-return-hint = بعد ذلك، افتح Ibis من أي تطبيق بـ { $shortcut }.
setup-shortcut-unavailable = الاختصار غير متاح. افتح Ibis من شريط القوائم أو علبة النظام.
setup-no-shortcut = لم يُعيَّن اختصار.
setup-open-without-shortcut = افتح Ibis من شريط القوائم أو علبة النظام.
setup-opening-line = تجري قراءة مكتبتك. يمكن أن يبقى Zotero مغلقًا.
setup-samples = جرّب مراجع نموذجية
setup-sample-label = نموذج
setup-sample-title = مراجع نموذجية
setup-own-library = استخدم مكتبتك
setup-own-library-help = اختر Zotero أو ملف مكتبة بدلًا من النماذج
setup-empty-line = أضف إليها مراجع، أو اختر مكتبة أخرى.
setup-zotero = Zotero
setup-find-libraries = ابحث عنها على هذا الحاسوب
setup-found-in = عُثر عليها في { $folder }
setup-choose-found = اختر مكتبة عُثر عليها
setup-found-title = المكتبات الموجودة على هذا الحاسوب
setup-find-help = Zotero وملفات ‎.bib القريبة
setup-look-again = ابحث مجددًا
setup-looking = يجري البحث عن Zotero وملفات ‎.bib…
setup-cut-short = بعض المجلدات أكبر من أن يُبحث فيها كاملة. اختر الملف بنفسك إن لم يكن مدرجًا.
setup-nothing-found = لم يُعثر على Zotero ولا على ملفات ‎.bib قريبة. اختر الملف بنفسك.
setup-missing-title = تعذّر العثور على { $name }
setup-missing-line = ربما نُقل، أو أن قرصه غير متصل.
setup-find = ابحث عن { $name }
setup-find-file-help = اختر مكانه الحالي
setup-unreadable-title = تعذّرت قراءة { $name }
setup-zotero-closed-title = افتح Zotero لقراءة مكتبتك
setup-zotero-closed-line = يقرؤها Ibis عادةً وZotero مغلق، لكن ليس هذه المرة.
setup-zotero-missing-title = تعذّر على Ibis العثور على مكتبة Zotero
setup-zotero-missing-line = إن لم يكن Zotero مثبّتًا، ثبّته وافتحه مرة واحدة. سيتابع Ibis من تلقاء نفسه.
setup-zotero-access-off-title = لا يشارك Zotero مكتبتك
setup-zotero-access-off-waiting = سيتابع Ibis من تلقاء نفسه بعد تفعيله.
setup-open-zotero-help = يتابع Ibis من تلقاء نفسه بعد فتحه
setup-open-file-help = اعرض الملف في تطبيقه
setup-add-references-help = أضف المراجع هناك
setup-zotero-profiles-title = أي ملف شخصي في Zotero؟
setup-zotero-profiles-line = Zotero مغلق. اختر الملف الشخصي الذي يُقرأ.
setup-zotero-profiles-failed = تعذّر على Ibis سرد ملفاتك الشخصية في Zotero. افتح Zotero وسيتابع Ibis من تلقاء نفسه.
setup-zotero-saved-copy = اختر ملفًا شخصيًا للبحث في مكتبته الشخصية المحفوظة.
setup-other-title = تعذّر فتح { $name }
setup-the-library = المكتبة
setup-try-again = حاول مجددًا
setup-try-again-help = اقرأ المكتبة مجددًا
setup-another = استخدم مكتبة أخرى
setup-another-help = Zotero أو ملف مكتبة آخر
setup-found-on =
    { $platform ->
        [macos] موجود على هذا الـ Mac
        [windows] موجود على هذا الحاسوب
       *[other] موجود على هذا الحاسوب
    }
setup-zotero-access-off = لقراءة مراجعك، فعّل في Zotero › الإعدادات › متقدم الخيار «السماح للتطبيقات الأخرى على هذا الحاسوب بالتواصل مع Zotero».
setup-zotero-open = Zotero مفتوح.
setup-zotero-installed = Zotero موجود على هذا الحاسوب.
setup-bib-found =
    { $count ->
        [zero] لم يُعثر على ملفات ‎.bib.
        [one] عُثر على ملف ‎.bib واحد.
        [two] عُثر على ملفي ‎.bib.
        [few] عُثر على { $count } ملفات ‎.bib.
        [many] عُثر على { $count } ملفًا ‎.bib.
       *[other] عُثر على { $count } ملف ‎.bib.
    }
general-login-description = يُبقي الاختصار جاهزًا بعد إعادة التشغيل.
general-login-when =
    { $platform ->
        [windows] تسجيل الدخول
       *[other] تسجيل الدخول
    }
general-login-unsupported = لا يستطيع هذا النظام تشغيل { $name } عند { general-login-when }. يمكنك إضافته في { general-login-place }.
general-login-needs-approval = ينتظر macOS موافقتك. فعّل { $name } في { general-login-place }.
general-login-refused = لم يسمح النظام لـ { $name } بتغيير هذا. يمكنك تغييره في { general-login-place }.
general-login-unreadable = تعذّر على { $name } التحقق مما إذا كان يبدأ عند { general-login-when }. انظر في { general-login-place }.
general-menu-bar-label = اعرض في شريط القوائم
general-placement = أين يُفتح Ibis
general-placement-description = على الشاشة التي تعمل عليها، ما لم تنقل Ibis إلى هناك.
general-placement-words = موضع شاشة عرض زاوية وسط يُفتح position screen display corner center
general-placement-centre = الوسط
general-placement-top-left = أعلى اليسار
general-placement-top-right = أعلى اليمين
general-placement-bottom-left = أسفل اليسار
general-placement-bottom-right = أسفل اليمين
general-menu-bar-description = إن كان مخفيًا، افتح Ibis من التطبيقات للعودة إلى هنا.
general-paste-title = اللصق
general-behavior-title = السلوك
general-paste-label = الصق في التطبيق الذي أتيت منه
general-paste-key =
    { $platform ->
        [macos] ⌘V
       *[other] Ctrl+V
    }
general-paste-description = وإلا فإن Ibis ينسخ وتضغط أنت { general-paste-key }.
# $list is the system’s permission-list name, not an interface message code.
general-paste-allowed = مسموح في الخصوصية والأمن › { $list }
general-paste-allowed-note = يضغط Ibis ⌘V مرة واحدة، وفقط في التطبيق الذي فتحته منه.
general-paste-guide-title = اسمح لـ Ibis باللصق نيابةً عنك
general-paste-guide-why =
    { $platform ->
        [macos] للصق بأمان، يحتاج Ibis إلى إذن تسهيلات الاستخدام ليعرف أي نافذة تستقبل لوحة المفاتيح، وإلى إذن بضغط ⌘V. لا يقرأ أبدًا ما تكتبه.
       *[other] للصق مباشرة، يتحقق Ibis من النافذة التي تستقبل لوحة المفاتيح ويضغط Ctrl+V. لا يقرأ أبدًا ما تكتبه.
    }
general-paste-step-open = انقر «افتح إعدادات النظام».
general-paste-step-allow = في الخصوصية والأمن › { $list }، فعّل { $name }.
general-paste-step-return = عد إلى مستندك وافتح Ibis مجددًا. اضغط Enter لتحاول مجددًا.
general-paste-pane = الخصوصية والأمن › { $list }
general-paste-drag = اسحب { $name } إلى { $list }
general-paste-drag-keyboard = اضغط لفتح إعدادات النظام.
general-paste-drag-fallback = إن لم يكن Ibis في القائمة، اسحبه إليها.
general-paste-drag-failed = تعذّر سحب هذه النسخة من Ibis. استخدم زر + في إعدادات النظام لإضافتها.
general-paste-waiting = في انتظار موافقتك…
general-paste-unreadable = تعذّر على Ibis قراءة هذا الإذن، لذا يبقى اللصق معطّلًا حتى يتمكن من ذلك.
general-paste-granted = اللصق مفعّل.
general-paste-return-failed = تعذّرت العودة إلى استشهادك. افتح Ibis باختصارك للمتابعة.
general-paste-stale = مفعّل بالفعل، لكنه ما زال ينتظر؟ في إعدادات النظام، أزل { $name } من القائمة، وأضف هذه النسخة مجددًا، ثم فعّلها.
general-rows = الصفوف
general-rows-description = تعرض الصفوف المريحة سطرين لكل مرجع؛ وتعرض الصفوف المضغوطة سطرًا واحدًا، فيتسع المزيد.
general-density-compact = مضغوطة
general-density-comfortable = مريحة
general-small-surprises-label = مفاجآت صغيرة
general-small-surprises-description = اعرض ملاحظة قصيرة حين تبلغ إنجازًا.
general-show-tips-label = اعرض النصائح
general-show-tips-description = نصيحة «هل تعلم؟» واحدة يوميًا في المنتقي.
general-show-copy-receipt-label = اعرض تأكيد النسخ
general-show-copy-receipt-description = يؤكد إيصال قصير كل استشهاد ينسخه Ibis.
general-show-copied-text-label = اعرض النص المنسوخ
general-show-copied-text-description = يعرض إيصال النسخ الاستشهاد الذي نسخه.
# The Welcome window on first run and in the Help menu. $value is the step's number and $count how many there are.
onboarding-title = مرحبًا بك في Ibis
onboarding-progress = الخطوة { $value } من { $count }
onboarding-back = رجوع
onboarding-next = متابعة
onboarding-done = تم
onboarding-paste-title =
    { $platform ->
        [macos] دع Ibis يلصق نيابةً عنك
        [windows] يلصق Ibis نيابةً عنك
        [linux] دع Ibis يلصق نيابةً عنك
       *[other] تلصق أنت بـ Ctrl+V
    }
onboarding-paste-line =
    { $platform ->
        [macos] يطلب منك macOS السماح بذلك مرة واحدة. وحتى ذلك الحين، أو مع إيقاف اللصق، ينسخ Ibis الاستشهاد وتضغط أنت ⌘V.
        [windows] يلصق Enter الاستشهاد في التطبيق الذي أتيت منه. وينسخه Alt+Enter بدلًا من ذلك.
        [linux] في Wayland، يطلب منك سطح المكتب السماح بذلك مرة واحدة. وحتى ذلك الحين، أو مع إيقاف اللصق، ينسخ Ibis الاستشهاد وتضغط أنت Ctrl+V.
       *[other] ينسخ Ibis الاستشهاد، وتضغط أنت Ctrl+V حيث تكتب.
    }
onboarding-shortcut-title = افتح Ibis من أي تطبيق
onboarding-shortcut-line =
    { $platform ->
        [linux] اضغط الاختصار أينما تكتب. يمكن لإعدادات نظامك تغييره.
       *[other] اضغط الاختصار أينما تكتب. اختر غيره إن كان تطبيق ما يستخدمه بالفعل.
    }
onboarding-try-title =
    { $platform ->
        [macos] جرّبه حيث تكتب
       *[other] جرّبه
    }
onboarding-try-shortcut = اضغط { $value } في أي تطبيق.
onboarding-try-line =
    { $platform ->
        [macos] انتقل إلى التطبيق الذي تكتب فيه. تعرض لك بطاقة عائمة المفاتيح التي تفتح Ibis هناك.
       *[other] اكتب بضع كلمات من عنوان أو اسم مؤلف، ثم اضغط Enter.
    }
onboarding-try-label = ابحث في مكتبتك
onboarding-try-help = يفتح المنتقي لتجرّب البحث.
onboarding-card-title = اضغط { $value } لفتح Ibis
onboarding-card-line = تُغلق هذه البطاقة حين يُفتح Ibis.
onboarding-card-taken = يستخدم تطبيق آخر { $value }.
onboarding-card-change = غيّر الاختصار
onboarding-card-close = أغلق
look-text-size-line = حجم الكلمات في المنتقي وفي الإعدادات.
look-appearance-description = اتبع النظام، أو اختر فاتحًا أو داكنًا لـ Ibis.
look-accent = لون التمييز
look-accent-description = لون التحديد والأزرار: لون تمييز الـ Mac، أو قرمزي Ibis.
look-accent-system =
    { $platform ->
        [macos] اتبع الـ Mac
       *[other] اتبع النظام
    }
look-accent-ibis = قرمزي Ibis
look-accent-words = لون قرمزي أحمر colour color scarlet red
look-window-size = حجم النافذة
look-window-size-description = الحجم الذي يُفتح به المنتقي.
look-window-small = صغير
look-window-medium = متوسط
look-window-large = كبير
look-window-custom = مخصّص
look-window-custom-note = اسحب حافة المنتقي لضبط حجمك الخاص. يتذكره Ibis لكل شاشة.
look-text-size = حجم النص
look-text-size-description =
    { $platform ->
        [macos] حجم الكلمات في Ibis وفي الإعدادات، بمعزل عن حجم نص الـ Mac نفسه.
       *[other] حجم الكلمات في Ibis وفي الإعدادات، بمعزل عن حجم نص النظام نفسه.
    }
look-text-smaller = أصغر
look-default-text = افتراضي
look-larger-text = أكبر
about-automatic = ابحث عن التحديثات تلقائيًا
about-automatic-description = يقرأ ملف تحديث صغيرًا من GitHub بضع مرات يوميًا.
about-check = ابحث عن تحديثات
about-check-label = ابحث عن تحديثات
about-check-description = اعرف ما إذا كان إصدار أحدث من Ibis جاهزًا للتثبيت.
about-checking = يجري البحث…
about-check-failed = تعذّر على Ibis البحث عن التحديثات. حاول مجددًا.
about-check-newest = لديك أحدث إصدار.
about-check-busy = يبحث Ibis بالفعل، أو أن تحديثًا ينتظر إجابتك.
about-copied = نُسخ
about-copy-version = انسخ الإصدار
about-version-copied = نُسخ الإصدار.
about-copy-failed = تعذّر نسخ الإصدار.
about-mission = اختصار واحد للاستشهاد من مكتبتك في أي تطبيق.
about-fact-thoth = في مصر القديمة كان أبو منجل رمزًا لتحوت، إله الكتابة.
about-fact-scarlet = يكتسب أبو منجل القرمزي لونه من الروبيان والسرطانات التي يأكلها.
about-fact-bill = يجد أبو منجل طعامه باللمس، إذ يسبر الطين بمنقاره الطويل المعقوف.
about-fact-flight = يطير أبو منجل في تشكيل على هيئة حرف V، ويتناوب على المقدمة.
about-fact-label = معلومة عن أبي منجل
about-updates = التحديثات
about-links = الروابط
about-website = الموقع الإلكتروني
about-source = الشيفرة المصدرية
about-problem = أبلغ عن مشكلة
about-licences = التراخيص
about-free = برمجيات حرة بموجب AGPL 3.0
about-unavailable = لا تحدّث هذه النسخة نفسها. تأتي التحديثات من حيث ثبّتها، مثل Microsoft Store.

## The Word pane and Obsidian

word-pane-views = لوحة مهام Ibis
word-pane-cite = استشهد
word-pane-document = المستند
word-pane-clues = العناصر النائبة
word-pane-waiting = في انتظار Office.
word-pane-desktop = يحتاج Ibis إلى Word أو PowerPoint أو Excel لسطح المكتب على Mac أو Windows. حدّث Office إن كنت تستخدم تطبيق سطح المكتب بالفعل.
word-pane-shortcut = يعيد { $keys } فتح Ibis والبحث جاهز.
word-pane-plain-text = الاستشهادات هنا نص عادي. يحفظ Ibis ما يستشهد به هذا الملف لقائمة مراجعه.
word-pane-reference-list = أدرج قائمة المراجع
word-pane-nowhere = انقر حيث يذهب الاستشهاد، في نص شريحة أو في خلية، ثم حاول مجددًا.
word-pane-unsaved = أُدرج الاستشهاد، لكن تعذّر على Ibis تسجيله لقائمة المراجع.
word-pane-search-library = ابحث في مكتبتك
word-pane-search-replacement = ابحث عن بديل
word-pane-clear-search = امسح البحث
word-pane-dismiss = تجاهل الرسالة
word-pane-references = المراجع
word-pane-start-title = استشهد أثناء الكتابة
word-pane-start-search = ابحث في مكتبتك بالمؤلف أو العنوان أو السنة. أضف بعده صفحة أو فصلًا، مثل Vale 2024 p. 41.
word-pane-start-insert = يُدرج { $key } الاستشهاد.
word-pane-start-add = يضيف { $key } مرجعًا آخر إليه.
word-pane-cited-here = مُستشهد به في هذا المستند
word-pane-cited-in-file = مُستشهد به في هذا الملف
word-pane-export-cited = انسخ الأعمال المستشهد بها
word-pane-find-in-pdf = ابحث في PDF
word-pane-pdf-words = الكلمات المطلوبة
word-pane-back-to-results = عد إلى النتائج
word-pane-pdf-nothing = هذه الكلمات ليست في ملف PDF هذا.
word-pane-pdf-page = صفحة PDF { $page }
word-pane-printed-page = ص. { $page }
word-pane-quote = اقتبس
word-pane-show-page = اعرض الصفحة
word-pane-hide-page = أخفِ الصفحة
word-pane-zoom-page = انقر للتكبير أو التصغير
word-pane-reading-list = قائمة القراءة
word-pane-untitled-heading = عنوان بلا اسم
word-pane-not-copied = لم يسمح Word بالنسخ. حاول مجددًا.
word-pane-nothing-cited = لا يستشهد هذا المستند بشيء بعد.
word-pane-cite-again = ابحث عن { $title }
word-pane-locator = المحدِّد
word-pane-locator-for = المحدِّد لـ { $title }
word-pane-untitled = مرجع بلا عنوان
word-pane-style = نمط الاستشهاد
word-pane-style-for-new = نمط الاستشهاد
word-pane-restyled = يستخدم المستند الآن { $title }.
word-pane-insert = أدرج الاستشهاد
word-pane-add = أضف
word-pane-add-tip = أضف مرجعًا آخر إلى هذا الاستشهاد ({ $key }+Enter)
word-pane-more = المزيد
word-pane-prefix = نص قبله
word-pane-suffix = نص بعده
word-pane-omit-author = احذف المؤلف
word-pane-author-omitted = المؤلف محذوف
word-pane-in-citation = في هذا الاستشهاد
word-pane-remove = أزل { $title }
word-pane-citations = الاستشهادات
word-pane-no-citations = لا استشهادات بعد.
word-pane-empty-citation = استشهاد فارغ
word-pane-manual = معدّل يدويًا
word-pane-missing = تفاصيل المرجع مفقودة
word-pane-locked = مقفل في Zotero
word-pane-keep = احتفظ
word-pane-restore = استعد
word-pane-citation-copied = نُسخ الاستشهاد.
word-pane-pdf-open-failed = تعذّر على Ibis فتح ملف PDF هذا.
word-pane-update-citation = حدّث الاستشهاد
word-pane-swap = بدّل
word-pane-cancel = إلغاء
word-pane-save = احفظ
word-pane-bibliography = أدرج قائمة المراجع
word-pane-refresh-library = تحديث من المكتبة الحالية
word-pane-delay-updates = تأجيل التغييرات الأخرى حتى التحديث
word-pane-embedded-kept = تعذّرت مطابقة بعض المراجع. احتفظنا ببياناتها المحفوظة.
word-pane-edit-bibliography = تحرير قائمة المراجع
word-pane-entry-text = نص المدخل البديل
word-pane-omit-entry = استبعاد المدخل
word-pane-restore-entry = استعادة المدخل
word-pane-refresh = حدّث كل الاستشهادات
word-pane-language = لغة الاستشهاد
word-pane-style-language = لغة النمط
word-pane-unlink = افصل الاستشهادات
word-pane-unlink-title = أتفصل الاستشهادات؟
word-pane-unlink-body = يصبح كل استشهاد وقائمة المراجع نصًا عاديًا. لن يستطيع Ibis ولا Zotero تحديثها بعد ذلك. يعيدها أمر التراجع في Word.
word-pane-unlink-confirm = افصل
word-pane-unlinked = أصبحت الاستشهادات وقائمة المراجع نصًا عاديًا الآن.
word-pane-clue-help = أثناء الكتابة، اكتب عنصرًا نائبًا مثل { $example }. يعرض «ابحث عن العناصر النائبة» ما يطابقه كل منها، ويحوّلها «استشهد بالكل» إلى استشهادات.
word-pane-find = ابحث عن العناصر النائبة
word-pane-pick = اختر تطابقًا آخر
word-pane-hide-matches = أخفِ التطابقات
word-pane-include = أدرج { $clue } في «استشهد بالكل»
word-pane-no-match = لم يُعثر على تطابق
word-pane-cite-all = استشهد بالكل
word-pane-no-clues = لم يُعثر على عناصر نائبة.
word-pane-invalid-clue-empty-reference = يحتاج كل جزء من العنصر النائب إلى مرجع.
word-pane-invalid-clue-too-long = هذا العنصر النائب طويل جدًا.
word-pane-invalid-clue-too-many-references = في هذا العنصر النائب مراجع كثيرة جدًا.
word-pane-changed = تغيّرت بعض الاستشهادات في Word. حدّث القائمة وحاول مجددًا.
word-pane-unavailable = تعذّر على Ibis الإجابة. افتح Ibis، ثم حاول مجددًا.
word-pane-no-library = اختر مكتبة في Ibis، ثم حاول مجددًا.
word-pane-word-error = تعذّر على Word إكمال هذا الإجراء.
word-pane-did-not-finish = تعذّر على Ibis تحديث الاستشهادات.
word-pane-empty-left = { $message } قد يبقى استشهاد فارغ أو قائمة مراجع فارغة في المستند.
word-pane-action-engine-unavailable = تعذّر الاتصال بـ Ibis.
word-pane-action-engine-invalid-reply = أعاد Ibis ردًا غير صالح.
word-pane-action-engine-failed = أخفق Ibis: { $reason }
word-pane-action-fields-refused = رفض Ibis الطلب: { $reason }
word-pane-action-document-changed = تغيّر المستند أثناء عمل Ibis. أعد المحاولة.
word-pane-action-citation-changed = تغيّر الاستشهاد المحدد. أعد قراءة الاستشهادات.
word-pane-action-placeholder-changed = تغيّر المستند بعد إدراج الحقل الجديد. أعد المحاولة.
word-pane-action-style-placement = اختر نمطًا يبقي الاستشهادات في موضعها، سواء في المتن أو في الحواشي.
word-pane-action-choose-language = اختر لغة من القائمة.
word-pane-action-clues-changed = تغيّر المستند. ابحث عن العناصر النائبة مرة أخرى.
word-pane-action-field-missing = لم يحتفظ Word بالحقل الجديد.
word-pane-action-clues-not-formatted = تعذّر على Ibis تنسيق جميع العناصر النائبة المحددة.
word-pane-refusal-no-style = اختر نمط استشهاد لهذا المستند.
word-pane-refusal-unknown-style = لا يتعرّف Ibis على نمط الاستشهاد هذا.
word-pane-refusal-unreadable-prefs = تعذّر على Ibis قراءة تفضيلات الاستشهاد في هذا المستند.
word-pane-refusal-unreadable-field = تعذّر على Ibis قراءة استشهاد. تحقّق من وجود مرجع مفقود وجرّب «بدّل».
word-pane-refusal-same-id = تعذّر على Ibis التمييز بين استشهادين. حدّث القائمة وحاول مجددًا.
word-pane-refusal-reference = تعذّر على Ibis العثور على مرجع في مكتبتك.
word-pane-refusal-citation = لا يستطيع نمط الاستشهاد هذا تنسيق أحد المراجع كما طُلب.
word-pane-refusal-locator-not-printed = لا يستطيع نمط الاستشهاد هذا عرض الصفحة أو القسم الذي أدخلته.
word-pane-refusal-style-cannot-write = لا يستطيع نمط الاستشهاد هذا تنسيق استشهادات المستند.
# How many of the placeholders found are ready to cite.
word-pane-clues-ready = { $count } من { $total } جاهزة
word-pane-clues-cited =
    { $count ->
        [zero] لم يُستشهد بأي عنصر نائب.
        [one] استُشهد بعنصر نائب واحد.
        [two] استُشهد بعنصرين نائبين.
        [few] استُشهد بـ { $count } عناصر نائبة.
        [many] استُشهد بـ { $count } عنصرًا نائبًا.
       *[other] استُشهد بـ { $count } عنصر نائب.
    }
word-pane-updates-made =
    { $count ->
        [zero] لم يُجرَ أي تحديث في Word.
        [one] أُجري تحديث واحد في Word.
        [two] أُجري تحديثان في Word.
        [few] أُجريت { $count } تحديثات في Word.
        [many] أُجري { $count } تحديثًا في Word.
       *[other] أُجري { $count } تحديث في Word.
    }
word-pane-no-updates = لا حاجة إلى تحديثات.
# Citations whose text the writer edited by hand, which a refresh left alone.
word-pane-kept-edited = { $count } أُبقيت كما عُدّلت.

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
obsidian-byline-pair = { $first } و{ $second }
obsidian-byline-others = { $first } { row-et-al }
obsidian-picked-count = { $count ->
    [zero] لا مراجع
    [one] مرجع واحد
    [two] مرجعان
    [few] { $count } مراجع
    [many] { $count } مرجعًا
   *[other] { $count } مرجع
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

obsidian-no-matches = لا مراجع مطابقة
obsidian-type-to-search = اكتب للبحث في مراجعك
obsidian-too-long = هذه الملاحظة أطول مما تقرؤه اللوحة دفعة واحدة (64 كيلوبايت)، لذا لا تُسرد استشهاداتها.
obsidian-update-ibis = Ibis: يحتاج هذا إلى أمر ibis أحدث. حدّث Ibis، ثم حاول مجددًا.
obsidian-not-installed = Ibis: لم يُعثر على الأمر ibis. ثبّت Ibis من ibiscite.org، أو اضبط مسار الأمر في إعدادات هذا المكوّن الإضافي.
obsidian-failed = Ibis: { $reason }
obsidian-no-citation = Ibis: لا استشهاد لهذا المرجع
obsidian-untitled = بلا عنوان
obsidian-paragraph-too-long = Ibis: هذه الفقرة أطول من أن تُقرأ دفعة واحدة.
obsidian-paragraph-unreadable = تعذّر على Ibis قراءة استشهادات هذه الفقرة.
obsidian-not-in-libraries = Ibis: { $key } ليس في مكتباتك.
obsidian-not-in-libraries-to-edit = Ibis: { $key } ليس في مكتباتك، لذا لا يمكن تعديل هذا الاستشهاد هنا.
obsidian-put-cursor = Ibis: ضع المؤشر داخل استشهاد مثل [@key, p. 4] لتعديله.
obsidian-no-note-at = Ibis: لا ملاحظة في { $path }.
obsidian-search-placeholder = ابحث بالمؤلف أو العنوان أو السنة أو المفتاح؛ أضف صفحة مثل p 12
obsidian-edit-placeholder = أضف مرجعًا، أو اضغط Enter لتحديث الاستشهاد
obsidian-key-insert = أدرج
obsidian-key-update = حدّث
obsidian-key-add = أضف آخر
obsidian-key-narrative = المؤلف في الجملة
obsidian-key-link = اربط ملاحظته
obsidian-key-cancel = إلغاء
obsidian-chip = { $title }. انقر لتغيير صفحته أو صياغته.
obsidian-remove = أزل
obsidian-page-or-place = الصفحة أو الموضع
obsidian-before = قبله
obsidian-before-example = انظر
obsidian-after = بعده
obsidian-after-example = التشديد مضاف
obsidian-narrative = المؤلف في الجملة
obsidian-suppress = احذف المؤلف
obsidian-insert-row = أدرج { $citation }
obsidian-update-row = حدّث إلى { $citation }
obsidian-inserts = يُدرج { $citation }
obsidian-updates = يحدّث إلى { $citation }
obsidian-no-key-to-cite = Ibis: لا مفتاح استشهاد لهذا المرجع للاستشهاد به.
obsidian-missing-details = Ibis: تنقص هذه النتيجة تفاصيل الاستشهاد. ابحث مجددًا.
obsidian-no-key = لا مفتاح استشهاد
obsidian-author-left-out = المؤلف محذوف
obsidian-chosen = مختار
obsidian-in-this-note = في هذه الملاحظة
obsidian-recent = حديث
obsidian-note-changed = Ibis: تغيّرت الملاحظة أثناء الاستشهاد، لذا لم يُدرج شيء. حاول مجددًا.
obsidian-missing = ليس في مكتباتك.
obsidian-missing-keys = ليس في مكتباتك: { $keys }.
obsidian-no-note-named = لا ملاحظة باسم { $links }.
obsidian-zotero-failed = Ibis: تعذّر على Zotero فتح { $key }.
obsidian-view = المراجع
obsidian-open-a-note = افتح ملاحظة لترى ما تستشهد به.
obsidian-note-unreadable = تعذّر على Ibis قراءة استشهادات هذه الملاحظة: { $reason }
obsidian-cites-nothing-yet = لا تستشهد هذه الملاحظة بشيء بعد.
obsidian-cites-nothing = Ibis: لا تستشهد هذه الملاحظة بشيء من مكتباتك بعد.
obsidian-note-cites-nothing = لا تستشهد هذه الملاحظة بشيء من مكتباتك بعد.
obsidian-notes-cite-nothing = لا تستشهد هذه الملاحظات بشيء من مكتباتك بعد.
obsidian-notes-heading = ملاحظات
obsidian-copy-list = انسخ قائمة المراجع
obsidian-list-copied = Ibis: نُسخت قائمة المراجع.
obsidian-insert-list-text = أدرج قائمة المراجع كنص
obsidian-written-in-full = مكتوب كاملًا.
obsidian-partly-read = الملاحظة أطول مما يقرؤه Ibis دفعة واحدة؛ لا تُسرد الاستشهادات اللاحقة.
obsidian-note-link = ملاحظة
obsidian-template-not-found = Ibis: لم يُعثر على القالب { $path }.
obsidian-folder-not-note = Ibis: { $path } مجلد، وليس ملاحظة.
obsidian-open-note-placeholder = افتح ملاحظة مرجع: ابحث بالمؤلف أو العنوان أو السنة أو المفتاح
obsidian-no-key-to-name = Ibis: لا مفتاح استشهاد لهذا المرجع لتسمية ملاحظته.
obsidian-library-files = ملفات المكتبة
obsidian-library-files-about = ملف ‎.bib أو CSL-JSON أو RIS للبحث فيه، مسار واحد في كل سطر: مسار كامل، أو مسار يبدأ بـ ~/، أو ملف في هذا المخزن مثل References/library.bib. اتركه فارغًا لاستخدام المكتبات المختارة في تطبيق Ibis.
obsidian-zotero-about = ابحث أيضًا في مكتبة Zotero المحلية، مفتوحة كانت أو مغلقة.
obsidian-command = أمر ibis
obsidian-command-about = اتركه فارغًا لاستخدام أمر تطبيق Ibis نفسه، أو للعثور عليه في PATH أو حيث يثبّته Ibis وHomebrew. يُحفظ على هذا الحاسوب فقط.
obsidian-citations = الاستشهادات
obsidian-suggest = اقترح المراجع أثناء الكتابة
obsidian-suggest-about = كتابة المحفّز في ملاحظة تسرد المراجع المطابقة، الأكثر استشهادًا مؤخرًا أولًا؛ يكتب Enter الرمز @ ومفتاح الاستشهاد. اختر [@ أو @@ إن كان مكوّن إضافي آخر يستجيب أيضًا لـ @.
obsidian-trigger-brackets = [@ داخل أقواس
obsidian-style = نمط الاستشهاد
obsidian-style-about = كيف تعرض الملاحظات الاستشهادات، وكيف تكتبها قائمة لوحة المراجع و«أدرج قائمة المراجع». تحلّ خاصيتا csl وlang في الملاحظة نفسها، كما يقرؤهما Pandoc، محلّه في تلك الملاحظة.
obsidian-render = اعرض الاستشهادات بالنمط
obsidian-render-about = في عرض القراءة والمعاينة الحية، اعرض كل استشهاد كما يطبعه النمط في الملاحظة، مثل (Vale, 2024a, p. 4) أو رقم حاشية. يظهر المصدر حين يدخله المؤشر.
obsidian-reference-notes = ملاحظات المراجع
obsidian-folder = المجلد
obsidian-folder-about = حيث يحفظ «افتح ملاحظة المرجع» ملاحظة واحدة لكل مرجع، مسمّاة بمفتاح استشهاده.
obsidian-template = القالب
obsidian-template-about = ملاحظة في هذه الخزنة تبدأ منها كل ملاحظة مرجع، باستخدام أيٍّ من { $fields }. اتركه فارغًا لقالب Ibis نفسه.
obsidian-references-base = قاعدة المراجع
obsidian-references-base-about = قاعدة في المجلد أعلاه تسرد ملاحظات مراجعك حسب السنة، مع عرض مجمّع حسب النوع. تُنشأ أول مرة تفتحها.
obsidian-open-base = افتح القاعدة
obsidian-insert-citation = أدرج استشهادًا
obsidian-edit-citation-at-cursor = عدّل الاستشهاد عند المؤشر
obsidian-insert-live-list = أدرج قائمة مراجع حية
obsidian-insert-list = أدرج قائمة المراجع
obsidian-open-reference-note = افتح ملاحظة المرجع
obsidian-open-references-base = افتح قاعدة المراجع
# The base of reference notes: its file name, its views and the name column.
obsidian-base-name = المراجع
obsidian-base-all = كل المراجع
obsidian-base-by-type = حسب النوع
obsidian-base-key = المفتاح
obsidian-show-references = اعرض المراجع في هذه الملاحظة
obsidian-edit-citation = عدّل الاستشهاد
obsidian-open-note-for = افتح ملاحظة { $key }
# A picker row for a DOI, arXiv ID or ISBN that no library has.
obsidian-look-up = ابحث عن { $id } عبر الإنترنت
obsidian-look-up-about = ليس في مكتباتك. يعرض Ibis المدخل قبل إضافته.
obsidian-online-off = Ibis: البحث عن المراجع عبر الإنترنت معطّل. فعّل الإجراءات عبر الإنترنت في Ibis › الإعدادات › المكتبات، ثم حاول مجددًا.
obsidian-unwritten = لا يستطيع Ibis كتابة هذا المرجع بهذا النمط. قد يكون سجله ناقصًا، كقائمة مؤلفين تنتهي بـ «وآخرون».
obsidian-library-not-found = Ibis: لم يُعثر على { $path }، لذا استُبعد. راجع «ملفات المكتبة» في إعدادات هذه الإضافة.
obsidian-no-library = لم يُعثر على أي ملف مكتبة: { $path }. راجع «ملفات المكتبة» في إعدادات هذه الإضافة.
obsidian-library-gone = Ibis: لم يُعثر على أحد ملفات المكتبة. راجع «ملفات المكتبة» في إعدادات هذه الإضافة.
obsidian-stopped-because = توقف Ibis: { $reason }
obsidian-stopped-unexpectedly = توقف Ibis على نحو غير متوقع. حاول مجددًا، أو حدّث Ibis.
obsidian-service-off = Ibis: الخدمة عبر الإنترنت التي يحتاجها هذا البحث معطّلة. فعّلها في Ibis › الإعدادات › المكتبات › الخدمات عبر الإنترنت، ثم حاول مجددًا.
obsidian-add-where = Ibis: لإضافة مرجع، سمِّ ملف ‎.bib تحت «ملفات المكتبة»، أو فعّل Zotero، في إعدادات هذا المكوّن الإضافي.
obsidian-add-to = أضف إلى { $library }
obsidian-cancel = إلغاء

obsidian-choose-style = اختر نمط الاستشهاد لهذه الملاحظة
obsidian-browse-styles = تصفّح كل الأنماط
obsidian-style-placeholder = ابحث عن أنماط الاستشهاد بالاسم أو المجال أو اسم المجلة
obsidian-style-default = استخدم النمط الافتراضي ({ $style })
obsidian-in-use = قيد الاستخدام
obsidian-style-set = Ibis: تستخدم هذه الملاحظة الآن نمط { $style } للاستشهاد.
obsidian-copy-note = انسخ الملاحظة باستشهاداتها المنسّقة
obsidian-note-copied = Ibis: نُسخت الملاحظة باستشهاداتها ومراجعها بنمط { $style }.
obsidian-references-heading = المراجع
obsidian-read-on-computer = افتح هذه الملاحظة مرةً على حاسوب عليه Ibis لتظهر مراجعها هنا أيضًا.
obsidian-no-library-chosen = Ibis: لم تُختر مكتبة بعد. اختر مكتبة في تطبيق Ibis، أو حدّد ملف مكتبة أو فعّل Zotero في إعدادات هذا المكوّن الإضافي.
obsidian-ready = Ibis جاهز. اكتب @ في ملاحظة لإدراج استشهاد.
obsidian-did-you-mean = هل تقصد { $keys }؟
obsidian-use-key = استخدم { $key }
obsidian-key-changed = استُبدل { $old } بـ { $new } في هذه الملاحظة.
obsidian-undo = تراجع
obsidian-added = أُضيف { $key } إلى { $library }.
obsidian-add-undone = أُزيل { $key } مجددًا.
obsidian-flatpak-no-host = Ibis: لا يمكن لنسخة Obsidian من Flathub الوصول إلى الأمر ibis. اسمح لـ Obsidian في Flatseal بالتواصل مع org.freedesktop.Flatpak، أو شغّل الأمر `⁦flatpak override --user --talk-name=org.freedesktop.Flatpak md.obsidian.Obsidian⁩`. ثم أعد تشغيل Obsidian.
# Quoting a reference's PDF, with the page the quotation is printed on.
obsidian-quote-from-pdf = اقتبس من ملف PDF لمرجع
obsidian-quote-reference-placeholder = ابحث عن المرجع الذي تقتبس منه
obsidian-quote-placeholder = اكتب كلمات من ملف PDF الخاص بـ { $key }
obsidian-quote-type-words = اكتب ثلاثة أحرف أو أكثر من الكلمات التي تقتبسها
obsidian-quote-no-pdf = Ibis: لا يوجد لـ { $key } ملف PDF يستطيع Ibis قراءة نصه.
obsidian-quote-page = ص. { $page }
obsidian-quote-pdf-page = صفحة PDF { $page }
obsidian-quoted = «{ $quote }»
obsidian-quote-page-unknown = Ibis: لا يذكر ملف PDF هذا الصفحة المطبوعة التي يقع فيها الاقتباس، لذا لا يذكر الاستشهاد أي صفحة. أضف الصفحة يدويًا.
# A reference note's section in the References view: the notes that cite it.
obsidian-cited-in =
    { $count ->
        [zero] لم يُستشهد به في أي ملاحظة
        [one] مُستشهد به في ملاحظة واحدة
        [two] مُستشهد به في ملاحظتين
        [few] مُستشهد به في { $count } ملاحظات
        [many] مُستشهد به في { $count } ملاحظة
       *[other] مُستشهد به في { $count } ملاحظة
    }
obsidian-cited-in-none = لا ملاحظة في هذه الخزنة تستشهد بـ { $key } بعد.

## The Ibis window

home-open = افتح نافذة Ibis
home-share-references = شارك هذه المراجع
home-document = هذا المستند
home-cited = المُستشهد به
home-choose-document = اختر مستندًا…
home-drop-document = أفلت هنا ملف Word أو OpenDocument أو Markdown أو LaTeX أو Quarto.
home-report-changed = هذا التقرير قديم. تحقّق من المستند مرة أخرى.
home-check-document-help = تحقّق من الاستشهادات وابحث عن مشكلات في هذا المستند.
home-reveal-file-help = حدّد المستند في مجلده.
home-open-link-help = افتح الرابط في متصفحك.
home-fix-rename-help = استبدل { $from } بـ { $to } في السطر المعروض.
home-check-library-help = تحقّق من المعرّفات والأسماء والنسخ المجانية في هذه المكتبة.
home-review-help = راجِع التغييرات قبل كتابتها في الملف.
home-check-document = تحقّق من المستند
home-finish-document = أنهِ المستند…
home-export-references = صدّر المراجع
home-export-bibtex = صدّر BibTeX…
home-export-ris = صدّر RIS…
home-export-csl-json = صدّر CSL-JSON…
home-export-csv = صدّر CSV…
home-export-cff = صدّر CITATION.cff…
home-export-html = HTML…
home-export-markdown = Markdown…
home-export-text = نص عادي…
home-export-rich-text = نص منسّق…
home-save-bibliography = احفظ قائمة المراجع
home-history = السجل
home-history-all = السجل كله
home-history-since-opening = منذ الفتح
home-citation-style = نمط الاستشهاد
home-review-pack = راجع الحزمة
home-change-selection = غيّر التحديد
home-open-with = افتح باستخدام…
home-continue-without-files = تابع من دون الملفات
home-pack-total = { $summary } · عدد الملفات { $files } · { $bytes } بايت
home-pack-unresolved = استُبعد استشهاد لم يُعثر عليه — { $key }
home-pack-excluded = استُبعد من { $file } — { $title }
home-pack-no-files = لا تتوفر مرفقات — { $title }
home-pack-some-files = بعض المرفقات غير متاحة — { $title }
home-edit-pack = حرّر الحزمة
home-pack-format = تنسيق الحزمة
home-pack-folder = مجلد
home-pack-zip = ZIP
home-share-pack = حزمة المشاركة
home-archive-snapshot = ابحث عن لقطة مؤرشفة
home-finding-snapshot = يجري البحث عن لقطة مؤرشفة…
home-no-snapshot = لا توجد في Wayback لقطة لهذا الرابط.
online-archive-requested = قبلت Wayback الطلب. رابط اللقطة غير متاح بعد.
home-open-document = افتح المستند
home-reveal-file = اكشف الملف
home-copy-file = انسخ الملف
home-file-copied = نُسخت الحزمة. الصقها في Mail أو Messages أو مجلد في Finder.
home-copy-pack = انسخ
home-list-copied = نُسخت قائمة القراءة. الصقها في أي محادثة أو رسالة بريد.
home-include-reference-files = ملفات المراجع (‎.bib وRIS وCSL-JSON وCSV)
home-copy-hint-text = ينسخ Return قائمة القراءة كنص، لأي محادثة أو رسالة بريد.
home-copy-hint-files = ينسخ Return الحزمة كملف واحد. الصقها في Mail أو Messages أو مجلد في Finder.
home-recopy = انسخ الاستشهاد
home-open-reference = افتح المرجع
home-refresh = حدّث
home-pack-summary = { $references ->
    [zero] 0 مراجع
    [one] مرجع واحد
    [two] مرجعان
    [few] { $references } مراجع
    [many] { $references } مرجعًا
   *[other] { $references } مرجع
    } · { $attachments ->
    [zero] 0 مرفقات
    [one] مرفق واحد
    [two] مرفقان
    [few] { $attachments } مرفقات
    [many] { $attachments } مرفقًا
   *[other] { $attachments } مرفق
    }
home-current-draft = المسودة الحالية
home-chosen-references = المراجع المختارة
home-choose-references = اختر في المنتقي
home-save-pack = احفظ الحزمة…
home-start-references = ابدأ ملف مراجع…
home-paste-to-add = الصق للإضافة…
home-reference-input = أدخل معرّفًا أو مرجعًا أو عنوانًا.
home-add-reference = أضف مرجعًا
home-references-filename = المراجع
home-finished-suffix = نهائي
home-cancel = إلغاء
home-opening = يجري الفتح…
home-loading-library = تجري قراءة المكتبة…
home-reading-history = تجري قراءة الاستشهادات الأخيرة…
home-checking = يجري التحقق من الاستشهادات…
home-checking-online = يجري فحص الروابط ومعرّفات DOI عبر الإنترنت…
home-exporting = يجري تصدير المراجع…
home-finishing = تجري صناعة نسخة ثابتة…
home-copying = يجري تجهيز الاستشهاد…
home-packing = يجري بناء حزمة المشاركة…
home-saving = يجري الحفظ…
home-cancelling = يجري الإلغاء…
home-cancelled = أُلغي.
home-done = تم.
home-unsupported-document = اختر مستند Word أو OpenDocument أو Markdown أو Quarto أو R Markdown أو LaTeX أو Typst.
home-unreadable-document = تعذّر على Ibis قراءة هذا المستند.
# The Ibis window's subtitle for a checked document.
home-checked =
    { $citations ->
        [zero] لا استشهادات
        [one] استشهاد واحد
        [two] استشهادان
        [few] { $citations } استشهادات
        [many] { $citations } استشهادًا
       *[other] { $citations } استشهاد
    }{ $findings ->
        [0] {""}
        [zero] {""}
        [one] {" · "}واحد يحتاج إلى انتباه
        [two] {" · "}اثنان يحتاجان إلى انتباه
        [few] {" · "}{ $findings } تحتاج إلى انتباه
        [many] {" · "}{ $findings } تحتاج إلى انتباه
       *[other] {" · "}{ $findings } تحتاج إلى انتباه
    }
home-local-check = تحقّق دون اتصال. فعّل الإجراءات عبر الإنترنت لفحص الروابط ومعرّفات DOI أيضًا.
home-incomplete-check = تعذّر التحقق من جزء من المستند.
home-check-marker = علامة استشهاد غير مقروءة
home-check-missing = { $key } ليس في مكتبتك
home-check-ambiguous = { $key } يطابق أكثر من مرجع
home-check-damaged = تعذّرت قراءة مدخل { $key }
home-check-renamed = أصبح { $key } الآن { $current }
home-check-everything = يستشهد بقائمة المراجع كلها
home-check-quote-page = اقتباس بلا رقم صفحة
home-check-review = تحقّق من الاستشهاد لـ { $key }
home-check-doi = DOI غير صالح لـ { $key }
home-check-doi-not-found = لا يوجد في Crossref سجل لـ { $doi }
home-check-doi-unavailable = تعذّر التحقق من { $doi } في Crossref
home-check-doi-update = يذكر Crossref تحديثًا لـ { $doi }: { $update }
home-update-retracted = سحب
home-update-partial = سحب جزئي
home-update-withdrawn = استبعاد
home-update-corrected = تصحيح
home-update-concern = تعبير عن قلق
home-update-reinstated = إعادة اعتماد
home-added-by-ai = أضافه الذكاء الاصطناعي
home-documents = المستندات
home-needs-attention = يحتاج إلى انتباه
home-citations = الاستشهادات
home-document-no-citations = لا استشهادات في هذا المستند بعد.
home-share-action = شارك…
# Where a citation is. Word and OpenDocument count paragraphs; text files count lines.
home-place-paragraph = الفقرة { $line }
home-place-line = السطر { $line }
home-review-changes = راجع التغييرات
home-tidy-file = رتّب ملف المراجع…
home-show-diff = اعرض الفروق
home-change-added = مُضاف
home-change-removed = مُزال
home-change-changed = متغيّر
home-change-moved = منقول
home-applied = طُبّقت التغييرات.
home-check-link-dead = رابط معطّل: { $url }
home-check-link-unavailable = تعذّر فحص هذا الرابط: { $url }
home-check-link-refused = لا تسمح قواعد الروابط عبر الإنترنت بهذا الرابط
home-exported = حُفظت المراجع المستشهد بها.
home-export-partial = حُفظت المراجع التي تمكّن Ibis من تصديرها. بعض الاستشهادات تحتاج إلى انتباه.
home-export-empty = لا مراجع محسومة لتصديرها.
home-finished =
    حُفظت نسخة ثابتة فيها { $citations ->
        [zero] لا استشهادات
        [one] استشهاد واحد
        [two] استشهادان
        [few] { $citations } استشهادات
        [many] { $citations } استشهادًا
       *[other] { $citations } استشهاد
    } و{ $references ->
        [zero] لا مراجع.
        [one] مرجع واحد.
        [two] مرجعان.
        [few] { $references } مراجع.
        [many] { $references } مرجعًا.
       *[other] { $references } مرجع.
    }
home-finish-left = راجع العلامات المتروكة خارج متن المستند.
home-finish-markers = راجع الاستشهادات المعلّمة قبل صناعة نسخة ثابتة.
home-finish-no-markers = لا علامات استشهاد في هذا المستند لإنهائها.
home-finish-style = تعذّر على هذا النمط كتابة نسخة ثابتة من هذه الاستشهادات.
home-finish-destination = اختر ملفًا جديدًا من نوع المستند الأصلي نفسه.
home-no-citations = ستظهر الاستشهادات الأخيرة هنا بعد أن تستشهد.
home-history-off = سجل الاستشهادات الأخيرة معطّل.
home-cited-group = { $document } · { $app }
home-no-reference-link = تعذّر على Ibis العثور على ملف أو رابط لفتح هذا المرجع.
home-copied = نُسخ الاستشهاد.
home-no-draft = ابدأ استشهادًا في المنتقي، ثم اختر «شارك هذه المراجع».
home-library-created = أُنشئ ملف مراجع.
home-reference-library = اختر اسم ملف ‎.bib لمراجعك.

library-live-updates-off = التحديثات المباشرة غير متاحة. أعد تحميل المكتبة بعد تعديلها.
library-opening = يُفتح { $name }…
library-opening-unnamed = تُفتح المكتبة…
library-reloading = يُعاد تحميل { $name }…
library-reloading-unnamed = يُعاد تحميل المكتبة…
library-reloaded = أُعيد تحميل { $name }
library-zotero-not-read = تعذّرت قراءة { $name }. { $reason }
library-open-zotero-then-reload = افتح Zotero، ثم أعد التحميل.
library-file-not-opened = تعذّر فتح المكتبة: { $name }. { $reason } اخترها مجددًا أو أعد توصيل القرص.
library-the-chosen-file = الملف المختار
library-empty-title = لا مراجع في { $name }
library-empty-title-unnamed = لا مراجع في هذه المكتبة
library-checking = يجري التحقق من المكتبة…
library-details-unavailable = تفاصيل المكتبة غير متاحة
library-none-chosen = مكتبة Ibis
library-not-opened = لم تُفتح
library-moved = نُقلت
library-not-updated = لم تُحدَّث
library-no-references = لا مراجع
library-references =
    { $count ->
        [zero] لا مراجع
        [one] مرجع واحد
        [two] مرجعان
        [few] { $count } مراجع
        [many] { $count } مرجعًا
       *[other] { $count } مرجع
    }
library-skipped =
    { $count ->
        [zero] لم يُتخطَّ أي مدخل
        [one] تُخطّي مدخل واحد
        [two] تُخطّي مدخلان
        [few] تُخطّيت { $count } مدخلات
        [many] تُخطّي { $count } مدخلًا
       *[other] تُخطّي { $count } مدخل
    }
library-to-check = { $count } للتحقق
library-age-opening = يجري الفتح…
library-age-reloading = يُعاد التحميل…
library-updated = حُدّثت { $ago }
library-checked-at = فُحصت { $ago }، { $time }
library-last-read-at = آخر قراءة { $ago }، { $time }
library-zotero-unreachable = تعذّر الوصول إلى Zotero
library-file-unreadable = تعذّرت قراءة الملف
library-where = ({ $lines })
library-key-users = { $count } تستخدم المفتاح { $key }
library-others-share =
    { $count ->
        [zero] لا يشارك أي مدخل آخر مفتاحًا
        [one] مدخل آخر يشارك مفتاحًا
        [two] مدخلان آخران يشاركان مفتاحًا
        [few] { $count } مدخلات أخرى تشارك مفتاحًا
        [many] { $count } مدخلًا آخر يشارك مفتاحًا
       *[other] { $count } مدخل آخر يشارك مفتاحًا
    }
library-could-not-read =
    { $skipped ->
        [zero] تعذّرت قراءة { $count }
        [one] تعذّرت قراءته
        [two] تعذّرت قراءة { $count }
        [few] تعذّرت قراءة { $count }
        [many] تعذّرت قراءة { $count }
       *[other] تعذّرت قراءة { $count }
    }
library-skipped-because =
    { $skipped ->
        [zero] لم يُتخطَّ أي مدخل: { $reasons }.
        [one] تُخطّي مدخل واحد: { $reasons }.
        [two] تُخطّي مدخلان: { $reasons }.
        [few] تُخطّيت { $skipped } مدخلات: { $reasons }.
        [many] تُخطّي { $skipped } مدخلًا: { $reasons }.
       *[other] تُخطّي { $skipped } مدخل: { $reasons }.
    }
library-check = تحقّق من { $lines }.
library-check-library = تحقّق من المكتبة.
library-line = السطر { $line }
library-line-why = السطر { $line }: { $why }
library-and-more = و{ $count } أخرى
library-lines = الأسطر { $lines } و{ $last }
library-lines-and-others = الأسطر { $lines } و{ $last }، وغيرها
library-work-limit = المكتبة أكبر من أن تُقرأ كاملة.
library-cloud-synced = إنها في مجلد متزامن مع السحابة، لذا قد تصل التغييرات متأخرة.
library-zotero-newer = Zotero أحدث من الإصدار الذي اختُبر معه Ibis هذا. تبدو النتائج صحيحة، لكن حدّث Ibis حين تستطيع.
library-keys-unavailable = تعذّرت قراءة مفاتيح Better BibTeX، لذا لا مفتاح للعناصر التي ليس لها حقل Citation Key في Zotero.
library-entries-to-check =
    { $count ->
        [zero] لا مدخلات للتحقق
        [one] مدخل واحد للتحقق
        [two] مدخلان للتحقق
        [few] { $count } مدخلات للتحقق
        [many] { $count } مدخلًا للتحقق
       *[other] { $count } مدخل للتحقق
    }
library-more-not-listed =
    { $count ->
        [zero] لا شيء آخر غير مدرج.
        [one] واحد آخر غير مدرج.
        [two] اثنان آخران غير مدرجين.
        [few] { $count } أخرى غير مدرجة.
        [many] { $count } أخرى غير مدرجة.
       *[other] { $count } أخرى غير مدرجة.
    }
# Native macOS Library window.
locator-act = فصل مسرحي
locator-appendix = ملحق
locator-article-locator = مادة
locator-book = كتاب
locator-canon = قانون كنسي
locator-chapter = فصل
locator-column = عمود
locator-elocation = موقع
locator-equation = معادلة
locator-figure = شكل
locator-folio = ورقة
locator-issue = عدد
locator-line = سطر
locator-note = حاشية
locator-opus = عمل
locator-page = صفحة
locator-paragraph = فقرة
locator-part = جزء
locator-rule = قاعدة
locator-scene = مشهد
locator-section = قسم
locator-sub-verbo = تحت مادة
locator-supplement = تكملة
locator-table = جدول
locator-timestamp = الوقت
locator-title-locator = عنوان
locator-verse = آية
locator-version = إصدار
locator-volume = مجلد
locator-short-page = ص.
locator-short-chapter = ف.
locator-short-section = §
locator-short-paragraph = ¶
locator-short-line = س.
locator-short-verse = آ.
locator-short-volume = مج.
locator-short-book = ك.
locator-short-part = ج.
locator-short-figure = شكل
locator-short-table = جدول
locator-short-note = ح.
locator-short-appendix = ملحق
locator-short-article-locator = م.
locator-short-canon = ق.
locator-short-column = عمود
locator-short-elocation = موقع
locator-short-equation = معادلة
locator-short-folio = ورقة
locator-short-issue = ع.
locator-short-opus = عمل
locator-short-rule = قاعدة
locator-short-scene = مشهد
locator-short-sub-verbo = تحت مادة
locator-short-supplement = تكملة
locator-short-timestamp = عند
locator-short-title-locator = عنوان
locator-short-version = إصدار
locator-short-act = فصل
reader-show = اعرض PDF
reader-hide = أخفِ PDF
reader-cite = استشهد بهذه الصفحة
reader-page-in-view = الصفحة المعروضة
reader-thumbnails = الصفحات
reader-pages = صفحات ملف PDF
reader-region = صفحات { $title }
reader-unknown = صفحة PDF { $index } من { $count } · بلا رقم صفحة مطبوع
reader-ask = ما الرقم المطبوع على صفحة PDF { $index }؟
reader-use-nearby = استخدمه للصفحات المجاورة
# The PDF reader beside the picker. $index and $count are numbers.
reader-page-of = صفحة PDF { $index } من { $count }
reader-page-unavailable = صفحة PDF { $index } غير متاحة.
reader-find = ابحث في PDF
reader-find-tip = ابحث في PDF (⌘F)
reader-quick-look = نظرة سريعة
reader-printed-page = الصفحة المطبوعة
reader-printed = مطبوع
reader-printed-tip = أدخل الرقم المطبوع على الصفحة
reader-quote = اقتبس مع الاستشهاد
reader-quote-tip = انسخ التحديد مع استشهاده
reader-quote-needs = حدّد نصًا في صفحة عليها رقم مطبوع
reader-quote-copied = نُسخ الاقتباس مع الاستشهاد.
reader-quote-failed = تعذّر نسخ الاقتباس.
reader-no-matches = لا تطابقات
reader-match = { $index } من { $count }
reader-previous-match = التطابق السابق
reader-next-match = التطابق التالي
reader-close-find = أغلق البحث
reader-close-find-tip = أغلق البحث (Esc)
reader-page-thumbnails = مصغّرات الصفحات
reader-recently-cited = استُشهد به مؤخرًا في
reader-open-in-zotero = افتح في Zotero
reader-open-in-zotero-tip = افتح هذه الصفحة في Zotero
# Names inside these sentences arrive isolated (⁨…⁩), so a right-to-left name keeps its place.
reader-indicator = ص. { $printed } · صفحة PDF { $index } من { $count }
reader-pdf-page = PDF { $index }
verify-command = تحقّق من الاستشهادات
verify-unsupported-file = اختر ملف مخطوطة مدعومًا.
verify-in-library = موجود في المكتبة
verify-online = موجود عبر الإنترنت، خارج المكتبة
verify-not-found = غير موجود
verify-mismatch = عدم تطابق
verify-fix = أصلح
verify-fixed = أُصلح
verify-add = أضف
verify-added = أُضيف
verify-copy-original = انسخ النص الأصلي
verify-copy-corrected = انسخ النص المصحّح ({ $count })
verify-copied = نُسخ
verify-ambiguous = تتطابق عدة مراجع
verify-year = السنة مختلفة
verify-doi = DOI مختلف
verify-title = العنوان مختلف
verify-page = الصفحة خارج نطاق المرجع
verify-number = لا يوجد مرجع فريد بهذا الرقم
verify-online-unavailable = تعذّر التحقق من هذا عبر الإنترنت
verify-references = المراجع المدرجة في OpenAlex
verify-cited-by = الأعمال التي تستشهد بهذا العمل وفقًا لـ OpenAlex
verify-empty = لم يُعثر على استشهادات
verify-empty-clipboard = لا نص في الحافظة للتحقق منه
verify-incomplete = تعذّرت قراءة بعض الاستشهادات أو التحقق منها
writing-title = المشاريع
writing-loading = تُحمَّل المشاريع…
writing-saving = يُحفظ المشروع…
writing-menu = مشروع جديد…
writing-about = يجمع المشروع تنسيق استشهاده وقائمة مراجعه الاختيارية معًا. يُحفظ اختيارك لهذا التطبيق؛ وتُطبَّق التغييرات أينما تستخدم هذا المشروع. لا يحدّد Ibis هوية المستند.
writing-session-only = تعذّر على Ibis تحديد التطبيق، لذا يُطبَّق هذا المشروع فقط حتى يُنهى Ibis.
writing-close = أغلق
writing-none = لا مشروع
writing-empty = لا مشاريع بعد. يُطبَّق تنسيق تطبيقك حتى تختار واحدًا.
writing-use = استخدم { $name }
writing-selected = المشروع المختار
writing-selected-label = مختار
writing-format = التنسيق: { $name }
writing-bibliography = قائمة المراجع: { $name }
writing-no-bibliography = لم تُختر قائمة مراجع.
writing-choose-bibliography = اختر قائمة المراجع…
writing-remove-bibliography = أزل قائمة المراجع
writing-create = مشروع جديد…
writing-confirm-create = أنشئ المشروع
writing-starts-with = يبدأ بـ { $format }. غيّره في قائمة التنسيق بعد إنشاء المشروع.
writing-name = اسم المشروع
writing-rename = أعد تسمية المشروع…
writing-save-name = احفظ الاسم
writing-remove = أزل المشروع…
writing-confirm-remove = أزل المشروع
writing-cancel = إلغاء
writing-unsupported = لا يستطيع إصدار هذا التطبيق استخدام تنسيق هذا المشروع.
writing-not-read = تعذّرت قراءة المشاريع. أغلق هذه الورقة، ثم حاول مجددًا.
writing-not-saved = تعذّر حفظ المشروع. ما زال اختيارك السابق مطبّقًا. حاول مجددًا.
writing-bibliography-not-saved = تعذّر حفظ اختيار قائمة المراجع. حاول مجددًا.
writing-pick = يغيّر اختيارك تنسيق هذا المشروع.
writing-remove-question = أتزيل { $name } من Ibis؟ يبقى ملف قائمة مراجعه في مكانه.
writing-remembered = حُفظ لـ { $name }.
citations-default = التنسيق الافتراضي
citations-default-description = يُستخدم في معالجات النصوص والبريد والمتصفحات حين لا يكون للتطبيق تنسيق محفوظ.
citations-recent = الاستشهادات الأخيرة
citations-recent-description = يعرض ما استشهدت به مؤخرًا في كل تطبيق. إيقافه ينساها.
citations-recent-words = السجل الأخيرة المستشهد به هنا انسَ الخصوصية history recents forget privacy
citations-editor = استشهد من محررك
citations-editor-line = يتيح لمحرر مُعدّ فتح Ibis واستلام الاستشهاد الذي تختاره.
citations-editor-description = يتيح لمحرر على هذا الحاسوب فتح المنتقي واستلام الاستشهاد الذي تختاره، عبر خاصية Cite as You Write في Better BibTeX. لا تستطيع صفحات الويب استخدامه، ولا يغادر شيء هذا الحاسوب.
citations-editor-words = محرر منفذ عنوان cayw cite as you write vs code vscode better bibtex zotero endpoint port url editor
citations-editor-address = العنوان لمحررك
citations-editor-address-description = الصق هذا في إعداد عنوان Cite as You Write في المحرر. يستطيع أي شخص يملكه فتح المنتقي على هذا الحاسوب؛ وإيقافه ثم تشغيله ينشئ عنوانًا جديدًا.
citations-editor-copy = انسخ العنوان
citations-editor-copied = نُسخ
citations-editor-port-in-use = تعذّر على Ibis فتح منفذ المحرر، لذا المفتاح معطّل.
citations-editor-bad-setting = لا يمكن استخدام نقطة النهاية المحفوظة. أوقفها ثم شغّلها لإنشاء عنوان جديد.
citations-editor-unavailable = عنوان المحرر غير متاح. جرّب فتح Ibis مجددًا.
citations-editor-not-saved = تعذّر تغيير نقطة النهاية. حاول مجددًا.
citations-key-formats = مفاتيح الاستشهاد
citations-style-formats = أنماط الاستشهاد
citations-filter-formats = صفِّ التنسيقات
citations-documents = في Word وLibreOffice والمستندات الأخرى
citations-keys = في LaTeX وMarkdown وObsidian
citations-keys-description = يُستخدم حيث تكتب مفاتيح الاستشهاد، وفي التطبيقات التي لا يعرفها Ibis.
citations-apps = التنسيقات المحفوظة للتطبيقات
citations-forget = انسَ
citations-writings = المشاريع
citations-unlisted = تنسيق مخصّص
macos-usage-apple-events = يضع Ibis الاستشهادات في مستند Word كحقول تتحدّث، كما يفعل Zotero.
macos-usage-screen-capture = يقرأ Ibis النص في المنطقة التي ترسمها ليبحث في مكتبتك على هذا الجهاز.
macos-service-cite = استشهد باستخدام Ibis
macos-service-doi = ابحث عن DOI باستخدام Ibis
intent-open-ibis = افتح Ibis
intent-open-picker = افتح منتقي Ibis
intent-open-picker-summary = افتح Ibis باحثًا عن { $query }
intent-control-about = ابحث في مكتبتك واستشهد بمرجع.
intent-search-references = ابحث في المراجع
intent-search-references-summary = ابحث في المراجع عن { $query }
intent-cite = استشهد بالمراجع
intent-cite-summary = استشهد بـ { $references } بتنسيق { $format }
intent-cite-rich-text = استشهد بالمراجع كنص منسّق
intent-cite-rich-text-short = استشهد كنص منسّق
intent-cite-rich-text-summary = استشهد بـ { $references } كنص منسّق بتنسيق { $format }
intent-bibliography = قائمة مراجع لمراجع
intent-bibliography-summary = أنشئ قائمة مراجع لـ { $references } بنمط { $style }
intent-document-bibliography = قائمة مراجع لمستند
intent-document-bibliography-summary = أنشئ قائمة مراجع لـ { $document } بنمط { $style }
intent-look-up = ابحث عن DOI أو معرّف arXiv أو ISBN
intent-look-up-short = ابحث عن معرّف
intent-look-up-summary = ابحث عن { $identifier }
intent-add-to-library = أضف إلى المكتبة
intent-add-to-library-about = راجع مدخل BibTeX واحدًا أو معرّفًا في Ibis قبل إضافته.
intent-add-to-library-summary = أضف { $reference } إلى المكتبة
intent-check-document = تحقّق من المستند
intent-check-document-summary = تحقّق من الاستشهادات في { $document }
intent-check-citations = تحقّق من الاستشهادات
intent-check-citations-summary = تحقّق من الاستشهادات في { $text }
intent-copy-mcp-setup = انسخ إعداد MCP
intent-copy-mcp-setup-summary = انسخ إعداد MCP لـ { $app }
intent-search = البحث
intent-references = المراجع
intent-format = التنسيق
intent-style = النمط
intent-document = المستند
intent-identifier = المعرّف
intent-entry-or-identifier = مدخل BibTeX أو معرّف
intent-text = النص
intent-ai-app = تطبيق الذكاء الاصطناعي
intent-reference = المرجع
intent-title = العنوان
intent-citation-format = تنسيق الاستشهاد
intent-bibliography-style = نمط قائمة المراجع
intent-phrase-cite = استشهد بالمراجع باستخدام { $applicationName }
intent-phrase-cite-rich-text = استشهد كنص منسّق باستخدام { $applicationName }
intent-phrase-bibliography = أنشئ قائمة مراجع باستخدام { $applicationName }
intent-phrase-document-bibliography = أنشئ قائمة مراجع لمستند باستخدام { $applicationName }
intent-phrase-look-up = ابحث عن معرّف باستخدام { $applicationName }
intent-phrase-add = أضف مرجعًا إلى { $applicationName }
intent-phrase-check = تحقّق من مستند باستخدام { $applicationName }
intent-phrase-mcp = انسخ إعداد MCP لـ { $applicationName }
# Keys named by a word, as the system's own menus and keyboards write them.
key-enter = Enter
key-escape = Esc
key-home = Home
key-end = End
key-tab = Tab
key-space = مسافة
key-backspace = Backspace
key-delete = Delete
key-plus = زائد
key-minus = ناقص
key-ctrl = Ctrl
key-alt = Alt
key-shift = Shift
key-super = Super
key-click = نقرة
# After the keys held while clicking: ⌘-click, Ctrl+click.
key-click-held = نقرة
key-source-bibtex = ملف BibTeX
key-source-csl-json = ملف CSL-JSON
key-source-zotero = حقل مفتاح الاستشهاد في Zotero
key-source-zotero-extra = حقل Extra في Zotero
key-source-better-bibtex = Better BibTeX
key-move-left = انقل يسارًا
key-move-right = انقل يمينًا
key-edit-citation = اعرض تفاصيل الاستشهاد
key-go-to-citation = انتقل إلى الاستشهاد
picker-order-style = الترتيب حسب النمط
key-title = اختصارات لوحة المفاتيح
key-close = أغلق
key-footer = المفاتيح
key-copy = انسخ
key-copy-as = انسخ بتنسيق { $format }
key-copy-several-as = انسخ { $count } بتنسيق { $format }
key-add-to-citation = أضف إلى الاستشهاد
key-remove-from-citation = أزل من الاستشهاد
key-close-menu = أغلق القائمة
key-clear-search = امسح البحث
key-hide = أخفِ Ibis
key-copy-entries =
    { $count ->
        [zero] انسخ مدخلات { $style }
        [one] انسخ مدخل { $style }
        [two] انسخ مدخلَي { $style }
        [few] انسخ { $count } مدخلات { $style }
        [many] انسخ { $count } مدخلًا { $style }
       *[other] انسخ { $count } مدخل { $style }
    }
# Quiet feedback, counted on this device only.
delight-ibis = Ibis
delight-tip = يُبقي { $keys } برنامج Ibis مفتوحًا بين الاستشهادات.
delight-library100 = 100 مرجع. بداية جيدة.
delight-library1000 = 1000 مرجع. مكتبة متينة.
delight-library10000 = 10000 مرجع. مكتبة لافتة.
delight-empty = اختر مرجعًا للصقه.
delight-loading = ما زالت مكتبتك تُفتح.
delight-no-library = افتح مكتبة للصق مرجع.
delight-zoom = { $percent }٪
delight-citation = { $count ->
    [1] أول استشهاد
   *[other] الاستشهاد رقم { $count }
    }
delight-anniversary = عام مع Ibis اليوم.
delight-about-words = أبو منجل الإصدار حول تحوت ibis version about thoth
delight-name = سُمّي على اسم الطائر الذي ربطه المصريون القدماء بتحوت، إله الكتابة وحافظ السجلات.
delight-fact-touch = يجد أبو منجل الأبيض طعامه باللمس وهو يسبر الطين.
delight-fact-scarlet = يكتسب أبو منجل القرمزي لونه من أصباغ المحار الذي يأكله.
delight-fact-mummies = حنّط المصريون القدماء طيور أبي منجل قرابين لتحوت.
delight-fact-national = أبو منجل القرمزي طائر وطني لترينيداد وتوباغو.
delight-fact-flight = يتناوب أبو منجل الأصلع الشمالي على قيادة تشكيله على هيئة حرف V.

ai-apps-group = التطبيقات على هذا الحاسوب
ai-apps-command-line = سطر الأوامر
ai-apps-description = اربط Ibis بتطبيقات الذكاء الاصطناعي على هذا الحاسوب.
ai-apps-words = وكلاء ذكاء اصطناعي ربط فصل إزالة إعداد يدوي agents MCP Claude Codex Cursor VS Code Copilot Gemini Windsurf LM Studio ChatGPT AI apps connect disconnect remove manual setup
ai-apps-checking = يجري التحقق من تطبيقات الذكاء الاصطناعي…
ai-apps-empty = لم يُعثر على تطبيقات ذكاء اصطناعي مدعومة على هذا الحاسوب.
ai-apps-refresh = حدّث
ai-apps-not-connected = غير متصل
ai-apps-connected = متصل. ابدأ جلسة جديدة في التطبيق لاستخدام Ibis.
ai-apps-stale = نُقل الأمر ibis أو أنه مفقود.
ai-apps-different = لهذا التطبيق اتصال مختلف بـ Ibis. راجع البديل أدناه. يحفظ Ibis نسخة احتياطية حين تستبدله.
ai-apps-plugin = متصل عبر مكوّن Ibis الإضافي.
ai-apps-connect = اربط
ai-apps-disconnect = افصل
ai-apps-repair = أصلح
ai-apps-replace = استبدل الاتصال
ai-apps-command-needed = ثبّت Ibis في موقع دائم وأعد فتحه لربط هذا التطبيق.
ai-apps-claude-connected = متصل. تعذّر على Ibis العثور على الملف التنفيذي لـ Claude Code لإزالة هذا الاتصال.
ai-apps-claude-command-missing = تعذّر على Ibis العثور على الملف التنفيذي لـ Claude Code. ثبّت Claude Code وحدّث لإدارة هذا الاتصال.
ai-apps-claude-replace = لـ Claude Code اتصال مختلف بـ Ibis. راجع البديل أدناه.
ai-apps-changed = تغيّرت إعدادات التطبيق. راجع الاتصال المحدّث وحاول مجددًا.
ai-apps-action-unavailable = لم يعد هذا الإجراء متاحًا لهذا الاتصال.
ai-apps-connected-outcome = Ibis متصل بـ { $app }.
ai-apps-connected-unrecorded = Ibis متصل بـ { $app }، لكن تعذّر عليه تسجيل ذلك في إعداداته، لذا لا يستطيع عرض من سمح بالاتصال. افصل ثم اربط مجددًا لتسجيله.
ai-apps-permissions-off = ما زال { $app } متصلًا، لكن تعذّر على Ibis استعادة أذوناته هنا، لذا هي معطّلة. فعّلها مجددًا أدناه.
ai-apps-unrecorded = تعذّر على Ibis تحديث إعداداته، لذا بقي { $app } متصلًا. تحقّق من أن مجلد إعدادات Ibis قابل للكتابة، ثم حاول مجددًا.
ai-apps-removed-outcome = أُزيل اتصال Ibis من { $app }.
ai-apps-copy = انسخ الإعداد اليدوي
ai-apps-manual-setup = الإعداد اليدوي
ai-apps-setup-description = الصق مدخل خادم Ibis في إعدادات تطبيق MCP آخر.
ai-apps-setup-unavailable = ثبّت Ibis في موقع دائم وأعد فتحه لنسخ الإعداد.
ai-apps-copied = نُسخ الإعداد.
ai-apps-copy-failed = تعذّر نسخ الإعداد. حاول مجددًا.
ai-apps-read-failed = تعذّر التحقق من اتصالات تطبيقات الذكاء الاصطناعي. حدّث لتحاول مجددًا.
ai-apps-change-failed = تعذّر تأكيد تغيير الاتصال.
ai-apps-failed-detail = تعذّر تغيير اتصال تطبيق الذكاء الاصطناعي. { $detail }
ai-apps-previous-restored = تعذّر استبدال اتصال Ibis في { $app }، لذا أعاد Ibis الاتصال السابق. { $detail }
ai-apps-previous-lost = تعذّر استبدال اتصال Ibis في { $app }، وتعذّر على Ibis إعادة الاتصال السابق. حُفظت نسخة في { $copy }. لإعادة إضافته، شغّل { $command } في طرفية. { $detail }
# Short reasons inside a connection failure. They never quote a file.
ai-apps-cause-permission = رُفض الإذن
ai-apps-cause-read-only = الملف للقراءة فقط
ai-apps-cause-read-only-disk = القرص للقراءة فقط
ai-apps-cause-in-use = برنامج آخر يستخدمه
ai-apps-cause-full = القرص ممتلئ
ai-apps-cause-unsafe-disk = لا يستطيع هذا القرص حفظه بأمان
ai-apps-cause-system = خطأ في النظام { $code }
ai-apps-kept = تُحفظ الخوادم والإعدادات الأخرى. تُحفظ نسخة احتياطية بجانب كل ملف متغيّر، كما يفعل ibis agents في الطرفية.
ai-apps-reveal-config = اكشف ملف التهيئة
ai-apps-search-and-cite = البحث والاستشهاد
ai-add-setting = إضافة المراجع
ai-add-setting-line = يطلب Ibis تأكيدك قبل إضافة كل مرجع.
ai-add-verified = وجد الفهرس مرجعًا يطابق هذا المعرّف.
ai-add-manual = أضف المراجع من التطبيقات المُعدّة يدويًا
ai-add-review = أضافه الذكاء الاصطناعي
ai-add-review-count =
    { $count ->
        [zero] لا إضافات من الذكاء الاصطناعي للمراجعة
        [one] إضافة واحدة من الذكاء الاصطناعي للمراجعة
        [two] إضافتان من الذكاء الاصطناعي للمراجعة
        [few] { $count } إضافات من الذكاء الاصطناعي للمراجعة
        [many] { $count } إضافة من الذكاء الاصطناعي للمراجعة
       *[other] { $count } إضافة من الذكاء الاصطناعي للمراجعة
    }
ai-add-keep = أبقِ
ai-add-remove = أزل
ai-add-keep-all = أبقِ كل الإضافات الموثّقة
ai-add-review-previous = السابق
ai-add-review-next = التالي
ai-add-confirm-title = يريد { $app } إضافة مرجع
ai-add-confirm-message = أتضيف «{ $reference }» إلى { $library }؟ { $reason }
ai-add-confirm-yes = أضف
ai-add-confirm-no = لا تضف
ai-add-no-identifier = لا يتضمن الطلب معرّف فهرسة معروفًا.
ai-add-online-off = الإجراءات عبر الإنترنت معطّلة، لذا تعذّر على Ibis التحقق من هذا المرجع.
ai-add-no-match = تعذّر على Ibis العثور على سجل فهرسة مطابق.
ai-add-lookup-unavailable = تعذّر على Ibis التحقق من هذا المرجع مع الفهرس.
ai-add-conflicting-title = أعاد الفهرس عنوانًا مختلفًا عن العنوان المقدَّم.
ai-add-receipt = أضاف { $app } { $reference }
ai-add-zotero-authorize = اسمح بالإضافات إلى Zotero…
ai-apps-online = البحث عبر الإنترنت
ai-apps-allow-once = اسمح مرة واحدة
ai-apps-remember = تذكّر
ai-apps-recent = الطلبات الأخيرة
ai-apps-log-queries = أدرج نص الاستعلام في سجل النشاط
ai-apps-connect-for-controls = أعد ربط هذا التطبيق لضبط أذوناته على حدة.
ai-apps-use-default = استخدم الافتراضي
ai-apps-granted-settings = سمحت بهذا في إعدادات Ibis
ai-apps-granted-cli = سمحت بهذا من سطر الأوامر
ai-apps-propose-outputs = اقتراح الإدراجات والتصديرات
ai-apps-propose-outputs-line = راجع الاستشهادات المقترحة واختر مكان حفظ التصديرات في المنتقي.

## Menus, notices and errors

-library-formats = BibTeX أو BibLaTeX أو CSL-JSON أو RIS أو CSV أو EndNote XML
# The list of every command (Cmd+K or Ctrl+K, and >): one name wherever it is mentioned.
-commands-name = الأوامر
ai-apps-failed = تعذّر تغيير اتصال تطبيق الذكاء الاصطناعي. تحقّق من إعدادات التطبيق وأذونات المجلد، ثم حاول مجددًا.
app-share-page-title = قائمة القراءة
app-share-page-import = يحمّل References.bib هذه المراجع إلى Zotero أو EndNote أو أي مدير مراجع آخر.
app-share-page-ris = يحمّلها References.ris إلى مدير مراجع يقرأ RIS.
app-file-dialog-title = اختر مكتبة
app-file-dialog-formats = { -library-formats }
app-window-picker = منتقي Ibis
app-window-settings = إعدادات Ibis
# Read by screen readers; never the citation.
app-window-notice = إشعار Ibis
app-open-link-title = افتح الرابط
app-open-link-copied = تعذّر على Ibis فتح متصفحك. نُسخ الرابط: الصقه في متصفحك.
# The link follows on its own line.
app-open-link-failed = تعذّر على Ibis فتح متصفحك. افتح هذا الرابط في متصفحك:
# The list in System Settings › Privacy & Security that holds the switch, as macOS names it.
app-paste-list-before-27 = تسهيلات الاستخدام
app-paste-list-since-27 = التحكم في الجهاز والوصول إلى البيانات
# The updater's dialogs. $version and $current are version numbers.
app-update-question-title = أتريد البحث عن التحديثات تلقائيًا؟
app-update-question = يستطيع Ibis البحث في GitHub عن إصدار أحدث بضع مرات يوميًا. يطلب من GitHub ملفًا صغيرًا واحدًا؛ ويرى GitHub عنوان IP الخاص بك وإصدار Ibis. لا يُرسل شيء من مكتبتك، ولا تُثبَّت التحديثات إلا بموافقتك.
app-update-check-automatically = ابحث تلقائيًا
app-update-not-now = ليس الآن
app-update-offer-title = يتوفر تحديث
app-update-offer = يتوفر Ibis { $version }؛ ولديك { $current }.
app-update-offer-steps = سينزّله Ibis، ويتحقق من توقيعه، ويثبّته، ثم يعيد التشغيل.
app-update-offer-question = أتثبّت هذا التحديث وتعيد تشغيل Ibis؟
app-update-later = لاحقًا
app-update-install = ثبّت وأعد التشغيل
app-update-cancel = إلغاء
app-update-install-failed = تعذّر تثبيت التحديث. حاول مجددًا لاحقًا. إن لم يعد Ibis يُفتح، نزّل أحدث إصدار من GitHub وأعد تثبيته.
app-updates-title = التحديثات
app-loss = لا يستطيع هذا الناتج عرض { $what } كاملًا.
    .named = لا يستطيع هذا الناتج عرض { $what } كاملًا لـ { $reference }.
app-project-warning =
    { $state ->
        [missing] { $key } مفقود من { $name }.
        [repeated] يظهر { $key } أكثر من مرة في { $name }.
        [may-name-another] قد يشير { $key } إلى مرجع آخر في { $name }.
       *[could-not-check] تعذّر التحقق من { $key } مقابل { $name }.
    }
app-tray-open = افتح Ibis
app-tray-open-shortcut = افتح Ibis ({ $shortcut })
# The Mac's modifier keys by name, where a menu cannot draw its symbols.
app-key-control = Control
app-key-option = Option
app-key-shift = Shift
app-key-command = Command
app-tray-choose = اختر ملفًا…
app-tray-zotero = Zotero
app-tray-retry = حاول مجددًا
app-tray-update = ابحث عن تحديثات…
app-tray-help = المساعدة
app-tray-quit = أنهِ { $name }
app-tray-shortcuts = اختصارات لوحة المفاتيح
app-tray-whats-new = ما الجديد
app-tray-problem = أبلغ عن مشكلة…
app-tray-idea = اقترح فكرة…
app-tray-reset = أعد ضبط موضع النافذة
app-tray-fix-library = أصلح في Ibis…
app-tray-open-file = افتح { $name }
app-service-needs-passage = حدّد مقطعًا قصيرًا للبحث عن المراجع.
app-service-needs-doi = حدّد معرّف DOI واحدًا للبحث عنه.
app-tray-library = المكتبة
app-tray-no-library = لا مكتبة بعد
app-tray-opening = يُفتح { $name }…
app-tray-reading = تُقرأ { $name }…
app-tray-count = { $name } · المراجع: { $count }
app-tray-count-one = { $name } · مرجع واحد
app-tray-zotero-newer = يحتاج Zotero إلى إصدار أحدث من Ibis
app-tray-file-missing = نُقل { $name } أو أنه غير متاح
app-tray-file-unreadable = تعذّرت قراءة { $name }
app-tray-file-format = { $name } ليس ملف مكتبة مدعومًا
app-tray-file-csv = يحتاج { $name } إلى قالب CSV الخاص بـ Ibis
app-tray-file-too-large = حجم { $name } أكبر من 64 ميبيبايت
app-tray-file-invalid = لا يحتوي { $name } على مراجع صالحة
app-tray-zotero-sharing = لا يشارك Zotero مكتبتك
app-tray-zotero-profile = اختر ملف Zotero الشخصي الذي يُقرأ
app-tray-zotero-missing = لم يُعثر على مكتبة Zotero
app-tray-zotero-closed = افتح Zotero لقراءة مكتبتك
app-tray-zotero-no-space = وفّر بعض المساحة أو افتح Zotero لقراءة مكتبتك
app-tray-zotero-group-missing = تعذّر العثور على مكتبة مجموعة Zotero مختارة
app-tray-zotero-work-limit = استغرقت قراءة Zotero وقتًا طويلًا جدًا
app-tray-not-updated = تعذّر تحديث { $name }
app-tray-not-opened = تعذّر فتح { $name }
app-tray-version-copy-failed = تعذّر نسخ الإصدار. حاول مجددًا.
app-tray-fix-problem = أصلح مشكلة واحدة…
app-tray-fix-problems = أصلح المشكلات ({ $count })…
app-tray-fix-failed = تعذّر فتح المكتبة للتعديل. افتحها من المنتقي لتحاول مجددًا.
app-tray-spoken-reading = Ibis، يقرأ { $name }
app-tray-spoken-problem = Ibis، { $problem }
app-tray-spoken-empty = Ibis، لا مكتبة بعد
app-tray-spoken-ready = Ibis، جاهز
app-saved-title = احفظ المراجع المستشهد بها منذ الفتح
app-saved-file = المستشهد به منذ الفتح
app-saved-page = المراجع المستشهد بها منذ الفتح
app-library-file-unavailable = تعذّرت قراءة ملف المكتبة
app-library-file-online-only = ملف المكتبة متاح عبر الإنترنت فقط؛ نزّله إلى هذا الحاسوب أولًا
app-library-file-changing = ما زال ملف المكتبة قيد الحفظ؛ حاول مجددًا بعد حفظه
app-library-file-permission = لا يُسمح لـ Ibis بفتح ملف المكتبة؛ تحقّق من أذوناته
app-library-file-moved = نُقل ملف المكتبة أو أُعيدت تسميته أو أُزيل
app-library-file-timed-out = لم تكتمل قراءة ملف المكتبة في الوقت المحدد
app-library-file-invalid = لا يحتوي ملف المكتبة على بيانات مراجع صالحة
app-library-file-too-large = حجم ملف المكتبة أكبر من 64 ميبيبايت؛ قسّمه إلى ملفات أصغر، أو احفظ المكتبة في Zotero
app-library-file-unfinished = يحتوي ملف المكتبة على مدخل غير مكتمل
app-library-work-limit = تجاوزت المكتبة حدّ عمل التحميل؛ قسّمها إلى ملفات أصغر، أو احفظ المكتبة في Zotero
app-library-file-not-utf8 = ملف المكتبة ليس نصًا بترميز UTF-8؛ احفظه بترميز UTF-8
app-library-zotero-sharing-off = Zotero مفتوح لكنه لا يشارك مكتبتك مع التطبيقات الأخرى
app-library-zotero-profile-needed = اختر ملف Zotero الشخصي الذي يُقرأ
app-library-zotero-closed = لا يمكن قراءة مكتبة Zotero وهو مغلق
app-library-zotero-not-found = لم يُعثر على مكتبة Zotero على هذا الحاسوب
app-library-zotero-no-space = لا توجد مساحة حرة كافية لقراءة Zotero وهو مغلق؛ وفّر بعض المساحة أو افتح Zotero
app-library-zotero-cancelled = أُلغيت قراءة Zotero
app-library-zotero-work-limit = تجاوزت قراءة Zotero حدّ عملها
app-library-zotero-newer = قاعدة بيانات Zotero هذه أحدث مما يستطيع Ibis قراءته
app-library-zotero-group-not-found = لم يُعثر على مكتبة مجموعة Zotero مختارة؛ تحقّق من أنك ما زلت عضوًا فيها
app-library-zotero-try-again = تعذّرت قراءة Zotero للتو؛ حاول مجددًا
app-library-not-local = الملف المختار ليس على هذا الحاسوب
app-library-stopped = توقف تحميل المكتبة بشكل غير متوقع
# $error is one of the sentences above.
app-library-kept = { $error }؛ تُبقى آخر المراجع المحمّلة
# $name is the library’s name; $error is one of the sentences above.
app-library-retained-not-updated = تعذّر تحديث المكتبة المحفوظة { $name }: { $error }
app-library-not-refreshed = تعذّر تحديث المكتبة؛ تُبقى آخر المراجع المحمّلة.
app-library-retained-not-refreshed = تعذّر تحديث المكتبة المحفوظة؛ تُبقى آخر المراجع المحمّلة.
app-library-not-saved = فُتحت المكتبة لكن تعذّر حفظها للمرة القادمة: { $error }
app-command-snapshot-changed = تغيّرت المكتبة. ابحث مجددًا.
app-command-library-loading = المكتبة قيد التحميل
app-command-cancelled = أُلغي
app-command-shared-citation-key = مفتاح الاستشهاد `{ $key }` يخص أكثر من مرجع
app-command-citation-too-large = في هذا الاستشهاد نص كثير جدًا. اختصر حقوله أو أزل بعض المراجع.
app-command-not-prepared = تعذّر تجهيز الاستشهاد. حاول مجددًا.
app-command-source-not-opened = تعذّر فتح المصدر. حاول مجددًا.
app-newer-installed = نسخة أحدث من Ibis مثبّتة. أنهِ Ibis وأعد فتحه لاستخدامها.
app-failure-cli-status = تعذّرت قراءة إعداد سطر الأوامر.
app-failure-set-cli-installed = تعذّر تغيير إعداد سطر الأوامر.
app-failure-copy-cli-profile = تعذّر نسخ إعداد الصدفة.
app-failure-hide-picker = تعذّر إغلاق المنتقي.
app-failure-copy-editor-endpoint = تعذّر نسخ عنوان المحرر.
app-failure-copy-version = تعذّر نسخ الإصدار.
app-failure-set-window-size = تعذّر حفظ حجم النافذة.
app-failure-undo-window-position = تعذّرت استعادة موضع النافذة.
app-failure-copy-project-entry = تعذّر نسخ مدخل المرجع.
app-failure-finish-paste-guide = تعذّر إكمال إعداد اللصق.
app-failure-row-context = تعذّرت قراءة تفاصيل المرجع.
app-failure-find-zotero = تعذّر التحقق من Zotero.
app-failure-find-sources = تعذّر العثور على المكتبات.
app-failure-open-found-library = تعذّر فتح هذه المكتبة.
app-failure-configure-shortcuts = تعذّر فتح إعداد اختصارات لوحة المفاتيح.
app-failure-use-sample-library = تعذّر فتح المراجع النموذجية.
app-failure-use-zotero-libraries = اختر مكتبة Zotero واحدة على الأقل، دون تكرار.
app-failure-recent-references = تعذّرت قراءة المراجع الأخيرة.
app-failure-search = تعذّر إكمال البحث.
app-failure-drag-paste-app = تعذّر سحب تطبيق Ibis.
app-command-no-library = اختر مكتبة للبحث فيها.
app-project-error-invalid-name = أعطِ المشروع اسمًا من 1 إلى 80 حرفًا، دون محارف تحكم.
app-project-error-duplicate-name = يحمل مشروع آخر هذا الاسم بالفعل. اختر اسمًا آخر.
app-project-error-not-found = لم يعد ذلك المشروع متاحًا. اختر مشروعًا مجددًا.
app-project-error-too-many = يستطيع Ibis تذكّر 64 مشروعًا كحد أقصى. أزل مشروعًا قبل إضافة آخر.
app-project-error-invalid = تعريفات المشاريع غير صالحة. تحقّق من الإعدادات.
app-project-error-changed = تغيّر المشروع أو الوجهة. افتح قائمة التنسيق مجددًا.
app-project-error-editor = يختار طلب المحرر هذا ناتجه بنفسه. أنهِه قبل تغيير المشاريع.
app-project-error-output = تنسيق هذا المشروع غير متاح في المنتقي. اختر تنسيقًا آخر.
app-settings-error-unreadable = تعذّرت قراءة ملف الإعدادات أو حفظه.
app-settings-error-newer = كتب إصدار أحدث من Ibis الإعدادات. حدّث Ibis قبل تغييرها.
app-settings-error-read-only = الإعدادات للقراءة فقط. اجعل ملف الإعدادات قابلًا للكتابة قبل إعادة المحاولة.
app-command-output-not-saved = تعذّر حفظ اختيار التنسيق.
app-command-delivery-not-saved = حُفظ التنسيق، لكن تعذّر حفظ اختيار اللصق.
app-command-page-missing = المرجع { $number }: يحتاج { $label } إلى صفحة أو نطاق. أدخل واحدًا بعد التسمية، أو امسح { $label }.
app-command-page-invalid = المرجع { $number }: يحتاج { $label } إلى صفحة أو نطاق صالح بعد تسميته. صحّحه، أو امسح { $label }.
app-command-locator-missing = المرجع { $number }: يحتاج { $label } إلى قيمة. أدخل واحدة بعد التسمية، أو امسح المحدِّد.
app-command-locator-invalid = المرجع { $number }: يحتاج { $label } إلى قيمة صالحة. صحّحها، أو امسح المحدِّد.
app-reference-number = المرجع { $number }
app-command-locator-conflict = المرجع { $number }: لا يمكن الجمع بين محدِّد مكتوب ومحدِّد ملتقط.
app-command-bibliography-unsupported = لا يستطيع هذا النمط كتابة هذه المراجع: { $references }. أزلها من هذه القائمة للمتابعة.
app-bibliography-unavailable = تعذّر تجهيز قائمة المراجع. حاول مجددًا.
app-bibliography-not-saved = تعذّر حفظ قائمة المراجع. حاول مجددًا.
app-bibliography-name-taken = يوجد ملف بهذا الاسم هناك بالفعل. اختر اسمًا آخر.
app-bibliography-format = احفظها بصيغة ‎.rtf أو ‎.html أو ‎.txt.
app-clipboard-unavailable = تعذّرت الكتابة في الحافظة. حاول مجددًا.
app-recent-history-not-saved = تعذّر نسيان الاستشهادات الأخيرة. حاول مجددًا.
app-project-citation-conflict = مفاتيح الاستشهاد { $keys } تحدّد أعمالًا مختلفة في قائمة المراجع. تحقّق من قائمة المراجع قبل النسخ.
app-settings-error-changed = تغيّرت الإعدادات أثناء الحفظ. حاول مجددًا.
app-settings-error-busy = نسخة أخرى من Ibis تحفظ الإعدادات. انتظر حتى تنتهي، ثم حاول مجددًا.
app-settings-error-still-saving = ما زالت الإعدادات قيد الحفظ. تحقّق مجددًا بعد لحظة.
app-settings-error-document-format = اختر نمطًا للمستندات.
app-settings-error-key-format = اختر تنسيق مفاتيح لـ LaTeX وMarkdown وObsidian.
app-project-error-context-unavailable = تعذّرت قراءة قائمة مراجع المستند ونمط استشهاده. حاول مجددًا.
app-project-error-invalid-context = سمِّ قائمة مراجع واحدة ونمط CSL واحدًا كقيم عادية في المستند.
app-project-error-ambiguous-context = يطابق أكثر من مشروع قائمة المراجع ونمط الاستشهاد هذين. اختر مشروعًا باسمه.
app-failure-open-settings-file = تعذّر فتح ملف الإعدادات. حاول مجددًا.
app-failure-agent-apps = { ai-apps-failed }
app-failure-connect-agent-app = { ai-apps-failed }
app-failure-disconnect-agent-app = { ai-apps-failed }
session-menu = المُستشهد به منذ الفتح…
session-title = المُستشهد به منذ الفتح
session-about = ما نسخته بـ Ibis منذ فُتح، أو منذ أعدت ضبط هذه القائمة، في كل التطبيقات. لا يرى Ibis مستندك، لذا قارن هذا به.
session-empty = لا شيء بعد. تظهر هنا المراجع التي تنسخها.
session-close = رجوع
session-remove = أزل
session-reset = أعد ضبط القائمة
session-undo-reset = تراجع عن إعادة ضبط القائمة
session-full = هذه القائمة ممتلئة، لذا لم تُضف المراجع اللاحقة.
session-copy = انسخ قائمة المراجع
session-save = احفظ…
session-copied = نُسخت قائمة المراجع.
session-changed = تغيّرت القائمة. راجعها، ثم حاول مجددًا.
session-not-read = تعذّرت قراءة المراجع. حاول مجددًا.
session-not-formatted = تعذّرت كتابة هذه المراجع كقائمة مراجع. جرّب نمطًا آخر.
session-not-copied = تعذّر نسخ قائمة المراجع. حاول مجددًا.
session-not-saved = تعذّر حفظ قائمة المراجع. حاول مجددًا.
session-remove-named = أزل { $name }
session-undo-remove = تراجع عن الإزالة
session-undo-remove-named = تراجع عن إزالة { $name }
session-absent =
    { $count ->
        [zero] كل المراجع في المكتبة المفتوحة.
        [one] مرجع واحد ليس في المكتبة المفتوحة، لذا أُسقط.
        [two] مرجعان ليسا في المكتبة المفتوحة، لذا أُسقطا.
        [few] { $count } مراجع ليست في المكتبة المفتوحة، لذا أُسقطت.
        [many] { $count } مرجعًا ليست في المكتبة المفتوحة، لذا أُسقطت.
       *[other] { $count } مرجع ليست في المكتبة المفتوحة، لذا أُسقطت.
    }
session-left-out = أُسقطت لأن هذا النمط لا يستطيع كتابتها: { $names }.
session-bibliography-in = قائمة المراجع بنمط { $style }
session-saved = حُفظ { $name }.
problem-empty-selection = لا يوجد ما يُستشهد به.
problem-too-many-items = يحمل الاستشهاد { $count } مرجعًا كحد أقصى.
problem-invalid-locator = صحّح الصفحة أو الموضع لهذا المرجع.
    .named = الصفحة أو الموضع لـ { $reference } فارغ أو يحتوي على محارف تحكم.
problem-invalid-rich-text = صحّح النص قبل هذا المرجع أو بعده.
    .named = في النص قبل { $reference } أو بعده محارف لا يستطيع Ibis كتابتها.
problem-output-too-large = الاستشهاد أكبر من أن يُكتب.
problem-unsupported-form = لا يستطيع هذا الناتج كتابة شكل الاستشهاد المختار.
    .app-named = { $reference }: لا يمكن التعبير عن { $form } في هذا الناتج أو هذه المجموعة.
    .named = لا يستطيع { $output } كتابة { $reference } بهذا الشكل أو بهذه الخيارات.
    .app = اختر «الاسم بين قوسين»، أو استشهد به وحده، أو اختر ناتجًا آخر.
    .bibliography = أزل من هذه القائمة المراجع التي لا يستطيع هذا النمط كتابتها.
problem-missing-item = أُزيل هذا المرجع أثناء الاستشهاد.
    .named = تغيّر { $reference } أو أُزيل أثناء الاستشهاد.
    .app = ابحث مجددًا.
problem-changed-item = تغيّر هذا المرجع أثناء الاستشهاد.
    .named = تغيّر { $reference } أثناء الاستشهاد.
    .app = ابحث مجددًا.
problem-missing-key = لا مفتاح استشهاد لهذا المرجع.
    .named = لا مفتاح استشهاد لـ { $reference }.
    .app = أعطه مفتاحًا في مكتبتك (في Zotero، حقل Citation Key أو Better BibTeX)، أو اختر نمطًا.
problem-missing-details = لا تفاصيل لهذا المرجع للاستشهاد بها بعد. أضفها في مكتبته.
    .named = لا تفاصيل لـ { $reference } للاستشهاد بها بعد.
    .app = أضف إليه عنوانًا أو مؤلفًا في مكتبته.
problem-ambiguous-key = تتشارك عدة مراجع مفتاح الاستشهاد هذا.
    .named = تتشارك عدة مراجع مفتاح استشهاد { $reference }.
    .app = أعطِ كل واحد منها مفتاحه الخاص في مكتبتك.
problem-conflicting-key = لهذا المرجع مفاتيح استشهاد متعارضة.
    .named = لـ { $reference } أكثر من مفتاح استشهاد في مكتبته.
    .app = أبقِ واحدًا في مكتبتك، أو اختر نمطًا.
problem-invalid-key = لا يستطيع هذا الناتج كتابة مفتاح استشهاد المرجع.
    .named = في مفتاح استشهاد { $reference } محارف لا يستطيع { $output } كتابتها.
problem-unsupported-output = ناتج الاستشهاد هذا غير متاح.
    .named = لا يوجد نمط { $output }.
problem-unsupported-timestamp = لا يستطيع تنسيق الاستشهاد هذا تضمين طابع زمني. اختر تنسيقًا آخر.
problem-invalid-locale = لغة الاستشهاد هذه غير متاحة.
    .named = لغة الاستشهاد تلك غير متاحة.
problem-cancelled = أُلغي الاستشهاد.
problem-formatter-unavailable = تعذّرت كتابة الاستشهاد الآن.
    .named = تعذّرت كتابة الاستشهاد الآن. حاول مجددًا.
problem-annotation-mismatch = هذا التعليق التوضيحي يخص مرجعًا آخر.
    .named = التعليق التوضيحي المعطى لـ { $reference } يخص مرجعًا آخر.
problem-not-citable = لا يمكن الاستشهاد بهذا العنصر كمرجع.
    .named = { $reference } ليس مرجعًا، كأن يكون ملاحظة، لذا لا يمكن الاستشهاد به.
problem-not-from-zotero = لم يُقرأ هذا المرجع من Zotero.
    .named = لم يُقرأ { $reference } من مكتبة Zotero، لذا لا يستطيع Zotero العثور عليه.
    .app = استشهد به من مكتبة Zotero، أو اختر ناتجًا آخر.
problem-missing-doi = لا DOI صالح للاستخدام لمرجع مختار.
    .named = لا DOI صالح للاستخدام لـ { $reference }.
    .app = اختر BibTeX في قائمة تنسيق الاستشهاد.
citation-details-locator-type = نوع المحدِّد
citation-details-add-prefix = نص قبله
citation-details-add-suffix = نص بعده
citation-token-remove = أزل { $reference }
citation-details-locator-filter = ابحث عن نوع
citation-details-locator-placeholder = أضف قيمة
citation-details-prefix = نص قبله
citation-details-suffix = نص بعده
citation-details-none = بلا
citation-details-page-placeholder = أضف صفحة
citation-details-page-hint = صفحة أو نطاق أو عدة صفحات، كما هي مطبوعة
citation-details-form = اعرض كـ
citation-details-examples-unavailable = الأمثلة غير متاحة
# Why a citation form is left out of the Show as menu.
citation-details-unavailable-entries = لا أشكال أسماء لمدخلات المراجع. اختر نمطًا آخر.
citation-details-unavailable-keys-only = لا أشكال أسماء لـ «المفاتيح فقط». اختر ناتجًا آخر.
citation-details-unavailable-textcite = ليس مع \textcite
citation-details-unavailable-cited-alone = فقط عند الاستشهاد به وحده
citation-details-unavailable-output = ليس في هذا الناتج
citation-details-edit = عدّل { $reference }
citation-details-details = تفاصيل الاستشهاد لـ { $reference }
# Output names and descriptions that are words, not proper names; English repeats the engine's own.
output-name-pandoc-bare = Pandoc بلا أقواس
output-name-keys = المفاتيح فقط
output-name-doi-links = روابط DOI
output-name-scannable-cite = Zotero RTF/ODF Scan
output-name-chicago-author-date = Chicago (مؤلف-تاريخ)
output-name-chicago-notes-bibliography = Chicago (حواشٍ)
output-name-gb-numeric = GB/T 7714 (رقمي)
output-name-gb-author-date = GB/T 7714 (مؤلف-تاريخ)
output-name-gb-note = GB/T 7714 (حواشٍ)
output-description-apa = APA (الطبعة السابعة)
output-description-chicago-notes-bibliography = Chicago (حواشٍ وقائمة مراجع)
output-description-mla = MLA (الطبعة التاسعة)
output-description-gb-numeric = GB/T 7714-2025 (رقمي)
output-description-gb-author-date = GB/T 7714-2025 (مؤلف-تاريخ)
output-description-gb-note = GB/T 7714-2025 (حواشٍ)
# The desktop's bundled command. Never execute another program to check its version.
command-install = ثبّت الأمر ibis
command-install-button = ثبّت
command-install-description = ابحث واستشهد من الطرفية بالمكتبة والإعدادات نفسها.
command-remove = أزل الأمر
command-checking = يجري التحقق من الأمر ibis…
command-missing = غير مثبّت
command-matching = ibis { $version } — يطابق هذا التطبيق
command-different = ibis { $version } — إصدار مختلف عن هذا التطبيق
command-foreign = يُستخدم ibis آخر: { $path }. الإصدار غير متاح.
command-profile = أضف هذا السطر إلى ملف تعريف الصدفة، ثم أعد فتح الطرفية. يتحقق Ibis من PATH المتاح للتطبيق.
command-copy = انسخ
command-copied = نُسخ
command-failed = تعذّر تغيير الأمر ibis. تحقّق من أذونات المجلد وحاول مجددًا.
command-words = سطر الأوامر الطرفية الصدفة وكلاء command line terminal shell PATH agents MCP
import-preflight-title = افحص ملف الاستيراد
import-preflight-help = اعرف أي المدخلات يستطيع Ibis استيرادها من ملف BibTeX أو RIS أو EndNote XML.
import-preflight-choose = اختر ملف الاستيراد
import-preflight-count = { $accepted } مقبول · { $rejected } مرفوض
import-preflight-more = مدخلات مرفوضة أخرى: { $count }
import-preflight-incomplete = بلغ القارئ حدّه. ما زالت بعض المدخلات بحاجة إلى فحص.
import-preflight-line = السطر { $line }
import-preflight-entry = مدخل بلا اسم
import-preflight-duplicate = مفتاح الاستشهاد هذا أو هوية السجل مكررة
import-preflight-placeholder = مفتاح الاستشهاد هذا عنصر نائب
import-preflight-too-large = هذا المدخل أكبر من أن يُقرأ
# Lines of `ibis retraction-check`, after adding a reference and on flagged search results. $updates lists the updates.
online-doi-no-updates = { $doi } — لا يذكر Crossref أي سحب أو تصحيح.
online-doi-not-found = { $doi } — لا سجل لهذا DOI في Crossref.
online-doi-unavailable = { $doi } — تعذّر على Ibis التحقق من هذا DOI في Crossref.
online-doi-invalid = { $doi } — هذا ليس DOI صالحًا.
online-doi-updates = { $doi } — يذكر Crossref: { $updates }. اقرأ إشعار الناشر قبل الاستشهاد به.
online-update-notice = إشعار { $update }
online-update-related = { $update } ({ $doi })
# Lines of `ibis open-access`. $version is Unpaywall's word for the copy, such as acceptedVersion.
online-oa-free = { $doi } — نسخة مجانية ({ $version }): { $url } تحقّق من أن النص الكامل هو النسخة التي تستشهد بها.
online-oa-closed = { $doi } — يعرف Unpaywall هذا العمل لكنه لم يجد نسخة مجانية.
online-oa-not-found = { $doi } — لا سجل لهذا DOI في Unpaywall.
online-oa-unavailable = { $doi } — تعذّر على Ibis التحقق من هذا DOI في Unpaywall.
# Lines of `ibis check-identifiers` and `ibis suggest-names`. $key is a citation key; $value a DOI, ISBN or names.
review-invalid-doi = { $key } — DOI { $value } غير صالح.
review-invalid-isbn = { $key } — يفشل ISBN { $value } في رقم التحقق.
review-doi-not-found = { $key } — لا يتعرّف doi.org على معرّف DOI { $value }.
review-doi-tidied = { $key } — اكتب DOI هكذا: { $value }.
review-doi-found = { $key } — في Crossref عمل بالعنوان والسنة نفسيهما تمامًا: DOI { $value }.
review-names = { $key } — يعطي ORCID أسماء أكمل: { $value }.
review-nothing = لا شيء للتغيير.
review-offline = تحقّق هنا فقط. فعّل الإجراءات عبر الإنترنت وCrossref للتحقق في doi.org وCrossref.
review-not-checked = { $count ->
    [zero] جرى التحقق من كل الأعمال عبر الإنترنت.
    [one] عمل واحد لم يُتحقق منه عبر الإنترنت. شغّل الفحص مجددًا لاحقًا.
    [two] عملان لم يُتحقق منهما عبر الإنترنت. شغّل الفحص مجددًا لاحقًا.
    [few] { $count } أعمال لم يُتحقق منها عبر الإنترنت. شغّل الفحص مجددًا لاحقًا.
    [many] { $count } عملًا لم يُتحقق منها عبر الإنترنت. شغّل الفحص مجددًا لاحقًا.
   *[other] { $count } عمل لم يُتحقق منها عبر الإنترنت. شغّل الفحص مجددًا لاحقًا.
}
# Source status and reading warnings; separate from citation warnings.
source-warning-zotero-newer-than-tested = Zotero أحدث من الإصدار الذي اختُبر معه Ibis هذا. تبدو النتائج صحيحة، لكن حدّث Ibis حين تستطيع.
source-warning-cloud-synced-directory = المكتبة في مجلد متزامن مع السحابة، لذا قد تتأخر التغييرات.
source-warning-citation-keys-unavailable = تعذّرت قراءة مفاتيح Better BibTeX، لذا لا مفتاح للعناصر التي ليس لها حقل Citation Key في Zotero.
source-warning-syntax = تعذّرت قراءة مدخل، لذا يتخطاه Ibis.
source-warning-duplicate-key = يستخدم أكثر من مدخل المفتاح أو المعرّف نفسه، لذا يتخطاها Ibis كلها.
source-warning-field = تعذّر تحويل حقل كاملًا؛ تحقّق من هذا المدخل.
source-warning-work-limit = المكتبة أكبر من أن تُقرأ كاملة.
source-warning-invalid-attachment = رابط مرفق غير صالح.
source-warning-pdfs-not-kept = في هذا المجلد ملفات PDF لم يحفظها Ibis بعد.
attachment-text-title = نص المرفقات
attachment-text-label = اسمح لتطبيقات الذكاء الاصطناعي بقراءة نص المرفقات
attachment-text-words = مرفق نص كامل attachment full text PDF
attachment-text-empty = لا مكتبة مفتوحة.
attachment-text-loading = تجري قراءة اختيارات المكتبة…
restore-label = استعد الإعدادات
restore-description = استخدم إعدادات نسخة احتياطية هنا. يعرض Ibis ما سيتغيّر أولًا ويحفظ الإعدادات الحالية باسم settings.json.bak.
restore-button = استعد…
restore-from = نسخة احتياطية من { $system }، أنشأها Ibis { $version }
restore-same = في هذا الحاسوب هذه الإعدادات بالفعل.
restore-confirm = استعد وأعد التشغيل
restore-cancel = إلغاء
restore-restarting = يُعاد تشغيل Ibis بالإعدادات المستعادة…
choice-use-zotero = استخدم Zotero
choice-zotero-help = مكتبتك في Zotero، مفتوحًا كان أو مغلقًا
choice-library-file = اختر ملف مكتبة…
choice-library-file-help = { -library-formats }
choice-drop-file = أو اسحب ملفًا بتنسيق { -library-formats } إلى هذه النافذة.
choice-use-file = استخدم { $name }
choice-back = اختر مصدرًا آخر
copied-notice-title = نُسخ
copied-notice-plugin-note = إن كان هذا المستند يستخدم مكوّنًا إضافيًا لمدير مراجع (Zotero أو Mendeley أو EndNote أو Citavi أو Paperpile وغيرها)، فأدرج بذلك المكوّن.
copied-notice-source = Ibis
copied-notice-notice-failed = تعذّر عرض إشعار النسخ.
copied-notice-suggested = لُصق بتنسيق { $format }
copied-notice-suggestion = المقترح { $format }
copied-notice-change = غيّر
bib-change-apply = { $count ->
        [zero] لا تغييرات للتطبيق
        [one] طبّق تغييرًا واحدًا
        [two] طبّق تغييرين
        [few] طبّق { $count } تغييرات
        [many] طبّق { $count } تغييرًا
       *[other] طبّق { $count } تغيير
    }
bib-change-changed = { $count ->
        [zero] لم يتغيّر أي مدخل
        [one] تغيّر مدخل واحد
        [two] تغيّر مدخلان
        [few] تغيّرت { $count } مدخلات
        [many] تغيّر { $count } مدخلًا
       *[other] تغيّر { $count } مدخل
    }
bib-change-added = { $count ->
        [zero] لم يُضف أي مدخل
        [one] أُضيف مدخل واحد
        [two] أُضيف مدخلان
        [few] أُضيفت { $count } مدخلات
        [many] أُضيف { $count } مدخلًا
       *[other] أُضيف { $count } مدخل
    }
bib-change-removed = { $count ->
        [zero] لم يُزل أي مدخل
        [one] أُزيل مدخل واحد
        [two] أُزيل مدخلان
        [few] أُزيلت { $count } مدخلات
        [many] أُزيل { $count } مدخلًا
       *[other] أُزيل { $count } مدخل
    }
bib-change-moved = { $count ->
        [zero] لم يُنقل أي مدخل
        [one] نُقل مدخل واحد
        [two] نُقل مدخلان
        [few] نُقلت { $count } مدخلات
        [many] نُقل { $count } مدخلًا
       *[other] نُقل { $count } مدخل
    }
bib-change-outside = يتغيّر نص خارج المدخلات.
bib-change-none = لا تغييرات.
loss-locator = الصفحة أو الموضع
loss-prefix = النص قبله
loss-suffix = النص بعده
loss-author-suppression = المؤلف المحذوف
loss-rich-text = تنسيق النص
loss-order = ترتيب المراجع
form-normal = الاسم بين قوسين
form-narrative = الاسم في الجملة
form-author-only = الاسم فقط
form-year-only = السنة فقط
form-full = المرجع كاملًا
form-bibliography-only = قائمة المراجع
notice-needs-document-context = يرقّم هذا النمط الاستشهادات أو يضع الحواشي عبر المستند كله، وهو ما لا يراه Ibis. تحقّق من النتيجة في مستندك.
notice-reference-entry = هذا هو مدخل المرجع كاملًا.
notice-full-first-note = هذا هو الشكل الكامل الذي تستخدمه الحاشية الأولى؛ والحواشي اللاحقة للعمل نفسه أقصر عادةً.
notice-year-suffix-withheld = يتشارك اثنان من هذه الأعمال المؤلف والسنة. أضف حروف السنة (مثل 2026a و2026b) في مستندك، لأنها تعتمد على قائمة مراجعه كاملة.
notice-input-language-unsupported = لا يتعرّف Ibis على كلمات المحدِّد بهذه اللغة. اكتب الصفحة أو الموضع بالإنجليزية، مثل «p. 12».
undo-action = تراجع عن { $action }
undo-remove = إزالة { $reference }
undo-reset-window = إعادة ضبط موضع النافذة
undo-shortcut = استعادة الاختصار الافتراضي
undo-removed = أُزيل { $reference }
peek-label = تفاصيل { $title }
peek-container = نُشر في
peek-year = السنة
peek-type = النوع
peek-key = مفتاح الاستشهاد
error-usage = الأمر غير صالح.
error-bad-input = المُدخل غير صالح.
error-timed-out = لم يردّ Ibis في الوقت المحدد.
error-already-delivered = أرسل Ibis هذا الاستشهاد للإدراج بالفعل. تحقّق من المستند قبل إرساله مجددًا.
error-resource-limit = الطلب أو نتيجته أكبر من اللازم.
error-newer-format = كتب إصدار أحدث من Ibis هذه البيانات. حدّث Ibis.
update-title = يجري تحديث Ibis
update-downloading = يجري التنزيل
update-installing = يجري التحقق والتثبيت
update-failed = لم يُثبَّت التحديث. استخدم «ابحث عن تحديثات» في الإعدادات › حول.
quote-found-printed-page = عُثر عليه في صفحة PDF { $page }، الصفحة المطبوعة { $label }.
quote-found-unknown-page = عُثر عليه في صفحة PDF { $page }. تحقّق من الصفحة المطبوعة قبل الاستشهاد.
quote-found-supplied-page = عُثر عليه في صفحة PDF { $page }. الصفحة المطبوعة غير معروفة. يُستشهد بالصفحة { $label } كما قُدّمت.
quote-found-across-pages = عُثر عليه عبر صفحتي PDF { $page } و{ $next }، الصفحات المطبوعة { $label }.
canvas-hovered = تحت المؤشر
canvas-pressed = مضغوط
canvas-focused = تركيز لوحة المفاتيح
keys-title = اختصارات لوحة المفاتيح
keys-close = رجوع
keys-action = الإجراء
time-just-now = قبل لحظات
time-on = في { $date }
time-short =
    { $unit ->
        [now] الآن
        [minute] { $n } د
        [hour] { $n } س
       *[day] { $n } ي
    }
pdf-index-queued = ملفات PDF · { $queued } في الانتظار، و{ $known } في الانتظار أو مفهرسة بالفعل، و{ $unavailable } غير متاحة.
pdf-index-status = فهرسة PDF · { $waiting } تنتظر، و{ $ready } جاهزة، و{ $failed } فشلت.
pdf-index-ocr = تُعرّف على { $page } من { $total } صفحة في ملف PDF الحالي.
warning-source-field = تعذّر تحويل حقل من حقول { $reference } كاملًا. تحقّق منه في مكتبتك.
warning-sentence-case-expected = يتوقع APA حالة الجملة لعنوان { $reference }. أُبقيت أحرفه الكبيرة كما خُزّنت، لذا تحقّق منها في مستندك.
project-check-retry = حاول مجددًا
project-check-locate = حدّد موقع قائمة المراجع…
# Short word for a CSL item type, read by screen readers; other types say none.
row-item-type =
    { $type ->
        [article] مقال
        [article-journal] مقال
        [article-magazine] مقال
        [article-newspaper] مقال
        [book] كتاب
        [chapter] فصل
        [dataset] مجموعة بيانات
        [entry-dictionary] مدخل
        [entry-encyclopedia] مدخل
        [manuscript] مخطوطة
        [paper-conference] ورقة
        [patent] براءة اختراع
        [post] منشور
        [post-weblog] منشور
        [report] تقرير
        [review] مراجعة
        [review-book] مراجعة
        [software] برمجية
        [speech] محاضرة
        [standard] معيار
        [thesis] أطروحة
        [webpage] صفحة ويب
       *[other] {""}
    }
backup-words = نسخ احتياطي استعادة تصدير استيراد نقل حاسوب جديد مزامنة backup restore export import migrate sync iCloud OneDrive
backup-label = انسخ الإعدادات احتياطيًا
backup-description =
    { $platform ->
        [linux] ملف للاستعادة على حاسوب آخر. تبقى مواضع النوافذ على هذا الحاسوب.
       *[other] ملف للاستعادة على حاسوب آخر. تبقى التطبيقات التي سمحت لـ Ibis باللصق فيها، ومواضع النوافذ، على هذا الحاسوب.
    }
backup-button = انسخ احتياطيًا…
backup-saved = حُفظ في { $file }.
backup-change = { $setting }: { $from } ← { $to }
backup-note-library = قائمة مراجع النسخة الاحتياطية ليست على هذا الحاسوب. تُحفظ، ويجدها Ibis حين يصل الملف.
backup-note-shortcut = لا اختصار فتح لهذا النظام في النسخة الاحتياطية، لذا يبقى اختصار هذا الحاسوب.
backup-note-repairs = ملف الإعدادات على هذا الحاسوب تالف أو مفقود. تعيد الاستعادة كتابته، وتحفظ أي ملف تالف بجانبه.
backup-setting-library = المكتبة
backup-setting-shortcut = اختصار الفتح على { $system }
backup-value-default = الافتراضي
backup-value-on = مفعّل
backup-value-off = معطّل
backup-value-zotero = Zotero، مكتبتي
backup-value-zotero-many = مكتبات Zotero: { $count }
backup-value-zotero-group = مجموعة Zotero { $id }
backup-problem-not-downloaded = لم تُنزَّل النسخة الاحتياطية إلى هذا الحاسوب بعد. دع مجلد السحابة ينزّلها، ثم حاول مجددًا.
backup-problem-unreadable = تعذّر على Ibis قراءة ذلك الملف. لم يتغيّر شيء.
backup-problem-not-a-backup = ذلك الملف ليس نسخة احتياطية لإعدادات Ibis. لم يتغيّر شيء.
backup-problem-settings-file = هذا ملف إعدادات Ibis نفسه، وليس نسخة احتياطية. اختر ملف نسخة احتياطية بدلًا منه.
backup-problem-newer = تلك النسخة الاحتياطية من إصدار أحدث من Ibis. حدّث Ibis، ثم حاول مجددًا.
backup-problem-invalid = تلك النسخة الاحتياطية تالفة. لم يتغيّر شيء.
backup-problem-settings-unusable = لا يستطيع Ibis استخدام ملف إعداداته كما هو. لم يتغيّر شيء.
backup-problem-busy = نسخة أخرى من Ibis تحفظ الإعدادات. انتظر حتى تنتهي، ثم حاول مجددًا. لم يتغيّر شيء.
backup-problem-changed = تغيّرت الإعدادات بعد عرض النسخة الاحتياطية. اخترها مجددًا.
backup-problem-not-saved = تعذّر على Ibis الحفظ. لم يتغيّر شيء.

## The Demo's way in. Its scenes follow once the Demo settles.

demo-title = عرض Ibis التوضيحي
demo-line = جرّب Ibis على مراجع نموذجية. لا يغيّر شيء هنا مكتبتك أو إعداداتك.
reason-zotero-web-key-needed = أضف مفتاح API الخاص بك من zotero.org في الإعدادات › المكتبات.
reason-zotero-web-key-refused = لم يقبل zotero.org مفتاح API الخاص بك. ربما كُتب خطأً أو حُذف أو لم يعد مسموحًا له بقراءة هذه المكتبة. أضف مفتاحًا جديدًا في الإعدادات › المكتبات.
reason-store-locked = مخزن كلمات السر مقفل. افتحه أو استبدل المفتاح المحفوظ.
reason-store-denied = رُفض الوصول إلى مخزن كلمات السر. تحقّق من أذونات التطبيق.
reason-store-unavailable = مخزن كلمات السر في النظام غير متاح. تحقّق من تشغيله.
reason-store-ambiguous = لهذا الحساب عدة مفاتيح. أزلها ثم أضف مفتاحًا واحدًا.
reason-store-failed = تعذر على مخزن كلمات السر إكمال الطلب. تحقّق من الحساب قبل المحاولة مجددًا.
reason-zotero-web-unfinished = لم تكتمل المزامنة مع zotero.org. سيستأنفها Ibis عند المزامنة التالية.
app-library-zotero-web-key-needed = أضف مفتاح API الخاص بك من zotero.org في الإعدادات › المكتبات
app-library-zotero-web-key-refused = لم يقبل zotero.org مفتاح API الخاص بك؛ ربما كُتب خطأً أو حُذف أو لم يعد مسموحًا له بقراءة هذه المكتبة
app-library-zotero-web-unfinished = المزامنة مع zotero.org غير مكتملة. سيستأنفها Ibis عند المزامنة التالية
app-library-zotero-web-offline = تعذّر الوصول إلى zotero.org؛ تحقّق من اتصالك
app-library-zotero-web-busy = طلب zotero.org من Ibis الانتظار قبل المزامنة مجددًا
app-library-zotero-web-not-found = لا توجد هذه المكتبة في zotero.org، أو لا يستطيع مفتاحك رؤيتها
app-library-zotero-web-try-again = تعذّرت قراءة zotero.org للتو؛ حاول مجددًا
picker-native-zotero-web = zotero.org
settings-zotero-web-my-library = مكتبتي
settings-zotero-web = zotero.org
settings-zotero-web-line = استخدم مكتبات zotero.org دون تطبيق Zotero. يقرأها Ibis بمفتاحك ويحتفظ بنسخة على هذا الحاسوب لاستخدامها دون اتصال. للقراءة فقط.
settings-zotero-web-key = مفتاح API
settings-zotero-web-key-line = يحفظ Ibis المفتاح في مخزن كلمات المرور في هذا الحاسوب، وليس في ملف إعداداته أبدًا. يكفي مفتاح للقراءة فقط.
settings-zotero-web-key-saved = محفوظ على هذا الحاسوب
settings-zotero-web-key-none = غير مضاف
account-identity = { $name } · معرّف المفتاح { $id }
account-uploads = حسابات الرفع
account-zenodo = Zenodo (الإنتاج)
account-zenodo-sandbox = بيئة Zenodo التجريبية
account-gist = GitHub Gist
account-manage = إدارة رموز الوصول
account-sandbox-help = استخدم رمز وصول تجريبيًا بصلاحية deposit:write فقط. تُحفظ رموز البيئة الفعلية بشكل منفصل.
account-gist-help = استخدم رمز وصول GitHub بصلاحية gist فقط. يمكن لأي شخص لديه الرابط قراءة Gist سرّي.
settings-zotero-web-key-placeholder = الصق مفتاحك
settings-zotero-web-key-add = إضافة مفتاح
settings-zotero-web-key-replace = استبدال المفتاح
settings-zotero-web-get-key = أنشئ مفتاحًا في zotero.org
settings-zotero-web-get-key-button = فتح zotero.org
settings-zotero-web-forget = إزالة المفتاح
settings-zotero-web-forget-line = يزيل المفتاح من هذا الحاسوب. تبقى مكتباتك في zotero.org كما هي.
settings-zotero-web-forget-button = إزالة
settings-zotero-web-libraries = المكتبات
settings-zotero-web-libraries-line = فعّل المكتبات التي تريد البحث فيها والاقتباس منها. أول مكتبة تحل محل المكتبة التي تستخدمها الآن، مع إمكانية التراجع.
settings-zotero-web-unreachable = تعذّر عرض مكتباتك
settings-zotero-web-sync = آخر مزامنة
settings-zotero-web-sync-line = يسأل Ibis موقع zotero.org عن التغييرات كل بضع دقائق ويجلب ما تغيّر فقط. حرّر مراجعك في Zotero أو في zotero.org.
settings-zotero-web-sync-button = مزامنة الآن
settings-zotero-web-syncing = تجري المزامنة مع zotero.org…
settings-zotero-web-never = لم تُزامَن بعد
settings-zotero-web-row-line = استخدم مكتبتك على zotero.org دون تطبيق Zotero.
settings-zotero-web-set-up = إعداد…
settings-zotero-web-welcome = استخدم zotero.org…
settings-zotero-web-welcome-line = مكتبة Zotero الخاصة بك عبر الإنترنت دون تطبيق Zotero
choice-use-zotero-web = استخدم zotero.org…

-proposal-choose-library = استخدم `additions` لعرض المكتبات المفتوحة القابلة للكتابة، أو اطلب من المستخدم فتح إحداها.
-proposal-edit-input = عدّل الاقتراح وحاول مرة أخرى.
-cli-name-library = حدّد مكتبة باستخدام --file PATH أو --zotero أو --zotero-group ID
about-idea = اقترح فكرة
ai-add-mcp-pending = بانتظار تأكيد المستخدم في Ibis.
ai-add-mcp-writing = يتحقق Ibis من إضافة المرجع إلى المكتبة.
ai-add-mcp-added = أضاف Ibis المرجع.
ai-add-mcp-rejected = أُغلق الطلب دون إضافة المرجع.
ai-add-mcp-removed = أزال المستخدم المرجع المضاف في Ibis.
ai-apps-attachments = اقرأ الملفات
ai-apps-attachment-defaults = الوصول الافتراضي إلى الملفات
app-share-page-pdfs = توجد الملفات المرفقة في مجلد Attachments.
app-tray-update-ready = حدّث إلى Ibis { $value }…
attachment-text-outside-label = قراءة المرفقات خارج مجلدات المكتبات
attachment-text-outside-description = اقرأ المرفقات التي تحددها المكتبة واجمعها في حزمة أينما كانت على هذا الحاسوب، حتى خارج مجلدات المكتبة وZotero. يمكن أيضًا لتطبيقات الذكاء الاصطناعي التي تسمح لها بالوصول قراءتها. يمكنك دائمًا فتح الملف أو إظهار موقعه بنفسك. اترك هذا الخيار معطّلًا عند استخدام ملفات ‎.bib من الآخرين.
language-name-en-US = English
language-name-ar = العربية
language-name-zh-Hans = 简体中文
language-name-es = Español
language-name-ja = 日本語
libreoffice-addon-document = حدّد ملف ‎.odt موجودًا باستخدام ‎--document.
libreoffice-addon-position = استخدم ‎--at مع رقم فقرة موجب والأمر insert أو bibliography.
libreoffice-addon-program = يلزم إصدار من LibreOffice يتضمن Python. اضبط LIBREOFFICE_PROGRAM على مجلد البرنامج.
libreoffice-addon-close = تعذّر إغلاق جلسة أتمتة Writer بشكل سليم.
libreoffice-addon-reply = انتهت أتمتة Writer دون رد.
libreoffice-addon-format = هذا الملف ليس مستندًا نصيًا من Writer.
libreoffice-addon-start = لم تبدأ جلسة LibreOffice الخاصة.
libreoffice-addon-open = تعذّر على Writer فتح المستند.
libreoffice-addon-read-only = فتح Writer المستند للقراءة فقط. أغلقه في التطبيقات الأخرى وتحقق من الأذونات.
libreoffice-addon-paragraph = لا توجد فقرة في متن المستند في الموضع المطلوب.
libreoffice-addon-field-changed = تغيّر أحد حقول Writer قبل حفظه.
libreoffice-addon-no-citation = لم يصل الاستشهاد من منتقي Ibis في الوقت المحدد. اختره مجددًا.
libreoffice-addon-unfinished = لم يكمل LibreOffice التغيير. راجع المستند ثم حاول مجددًا.
libreoffice-addon-open-first = افتح مستند Writer أولًا.
libreoffice-addon-automation = فشلت أتمتة Writer ‏({ $kind }).
libreoffice-addon-add-citation = أضف استشهادًا…
libreoffice-addon-add-bibliography = أضف قائمة المراجع
libreoffice-addon-refresh = حدّث الاستشهادات
libreoffice-addon-restyle = غيّر نمط المستند…
libreoffice-addon-locator = عدّل الاستشهاد…
libreoffice-addon-step-insert = أضف استشهادًا
libreoffice-addon-step-bibliography = أضف قائمة المراجع
libreoffice-addon-step-refresh = حدّث الاستشهادات
libreoffice-addon-step-locator = عدّل الاستشهاد
libreoffice-addon-not-writer = تُدرج استشهادات Ibis في مستندات Writer. الاستشهاد في الحافظة.
libreoffice-addon-no-ibis = لم يُثبّت Ibis أو تعذّر على الإضافة العثور عليه. ثبّت Ibis من ibiscite.org ثم حاول مجددًا.
libreoffice-addon-no-picker = تعذّر على Ibis فتح المنتقي. افتح Ibis ثم اضغط اختصاره.
libreoffice-addon-failed = تعذّر على Ibis إكمال العملية. لم يتغيّر شيء.
libreoffice-addon-selection = ضع المؤشر في المتن أو في حاشية سفلية ثم حاول مجددًا.
libreoffice-addon-on-clipboard = الاستشهاد في الحافظة، لذا يمكنك لصقه بدلًا من ذلك.

home-check-library = افحص المكتبة
home-pack-numbered = مرقّم
home-share-link = شارك كرابط
home-share-link-help = يحفظ Ibis الحزمة في هذا المجلد السحابي ويفتح قائمة المشاركة. تنشئ الخدمة السحابية رابطًا يتيح لكل من يملكه فتح الحزمة بما فيها ملفات PDF.
home-include-pdfs = تضمين المرفقات
home-checking-identifiers = جارٍ فحص معرّفات DOI وISBN…
home-checking-names = جارٍ طلب أسماء أكمل من ORCID…
home-checking-free-copies = جارٍ البحث عن نسخ مجانية…
home-free-copy = نسخة مجانية من «{ $title }»
home-uploading = جارٍ رفع الحزمة…
home-uploaded-gist = أُنشئ Gist سرّي يضم { $files } من الملفات. لا يظهر في القوائم العامة، لكن بإمكان كل من يملك الرابط قراءته.
home-upload-draft = إنشاء مسودة على { $account }
home-upload-gist = إنشاء Gist سرّي
home-review-gist = سيتلقى { $account } الملفات النصية أدناه. لا يمكن تضمين ملفات PDF في Gist. يمكن لأي شخص لديه الرابط قراءة هذا الـ Gist غير المدرج.
home-review-draft = سيتلقى { $account } مسودة غير منشورة. لن يراها سواك حتى تنشرها. أدرج فقط الملفات المسموح لك بمشاركتها.
home-upload-setup = أضف رمز وصول في الإعدادات ← المكتبات ← الخدمات عبر الإنترنت.
home-upload-open = فتح في الخدمة
home-upload-unknown = تعذر على Ibis تأكيد الرفع. راجع مسوداتك أو ملفات Gist قبل بدء رفع آخر. لن يعيد Ibis المحاولة تلقائيًا.
home-upload-partial = أنشأ Zenodo المسودة، لكن تعذر على Ibis تأكيد كل الملفات. افتح المسودة وراجع محتواها قبل المتابعة.
home-upload-changed = تغيّر الحساب أو الحزمة. راجع الحزمة مجددًا قبل الرفع.
home-upload-limit = تتجاوز هذه الحزمة حدود الخدمة. راجع حزمة أصغر.
home-zenodo-token-help = أنشئ رمز Zenodo بنطاق deposit:write فقط
home-uploaded-zenodo = أُنشئت مسودة في Zenodo تضم { $files } من الملفات. لا يراها سواك. افتحها وأضف المؤلفين، وعندما تصبح جاهزة اضغط «نشر» في Zenodo.
home-check-near = هل تقصد { $keys }؟
home-check-candidate = ربما تقصد { $work }.
home-fix-add = أضف إلى { $file }
home-fix-rename = استخدم { $key }
home-fix-renamed = يستشهد { $document } الآن بـ { $key }.
home-check-trial = قد ينقص رقم التجربة { $number } رقم واحد. يتكون الرقم في هذا السجل من { $digits } خانات
home-rename-files = أعد تسمية المرفقات…
home-free-pdfs = احصل على ملفات PDF مجانية…
home-pack-omissions = استُبعدت بعض المرفقات، أو تعذّرت كتابة بعض المراجع بكل التنسيقات.
home-library-kind-zotero = مكتبة Zotero
home-library-kind-file = ملف المكتبة
home-library-checked-never = لم يُفحص بعد
home-library-checked-today = فُحص اليوم
home-library-references = { $count ->
    [zero] لا مراجع
    [one] مرجع واحد
    [two] مرجعان
    [few] { $count } مراجع
    [many] { $count } مرجعًا
   *[other] { $count } مرجع
}
home-library-checked-days = { $count ->
    [zero] فُحص اليوم
    [one] فُحص أمس
    [two] فُحص قبل يومين
    [few] فُحص قبل { $count } أيام
    [many] فُحص قبل { $count } يومًا
   *[other] فُحص قبل { $count } يوم
}
maintenance-repair-title = هل تريد إصلاح Ibis؟
maintenance-repair-line = سينفّذ Ibis ما يلي:
maintenance-repair-button = أصلح
maintenance-repair-nothing = لا شيء يحتاج إلى إصلاح
maintenance-repair-nothing-line = كل ما أضافه Ibis إلى التطبيقات الأخرى مُعدّ ومحدّث.
maintenance-repair-done = تم إصلاح Ibis
maintenance-remove-title = هل تريد إزالة Ibis؟
maintenance-remove-line = سيُجري Ibis التغييرات التالية ثم يُغلق. ستبقى مكتباتك ومستنداتك وإعداداتك.
maintenance-remove-button = أزل
maintenance-remove-done = أُزيل Ibis من تطبيقاتك الأخرى
maintenance-remove-done-line-macos = سيُغلق Ibis ويظهر في فايندر. انقله إلى سلة المهملات لإتمام الإزالة.
maintenance-remove-done-line-windows = سيُغلق Ibis ويفتح «التطبيقات المثبتة». اختر Ibis ثم «إلغاء التثبيت».
maintenance-remove-done-line-linux = سيُغلق Ibis. أزل تطبيق Ibis من مدير البرمجيات لإتمام العملية.
maintenance-ok = موافق
maintenance-failed = لم تكتمل بعض الخطوات
maintenance-step-installation-remove = إزالة التطبيق والمشغّل والأمر لهذا المستخدم
maintenance-step-installation-repair = استعادة المشغّل والأمر لهذا المستخدم
maintenance-remove-done-line-user = سيُغلق Ibis. أُزيل تثبيت هذا المستخدم.
maintenance-step-word-remove = أزل وظيفة Ibis الإضافية وشهادتها من Word
maintenance-step-word-repair = أعد إعداد جزء Ibis في Word
maintenance-step-libreoffice-remove = أزل إضافة Ibis من LibreOffice Writer
maintenance-step-obsidian-remove = أزل إضافة Ibis من الخزنة { $target }
maintenance-step-obsidian-repair = حدّث إضافة Ibis في الخزنة { $target }
maintenance-step-ai-remove = أزل Ibis من { $target }
maintenance-step-ai-repair = حدّث Ibis في { $target }
maintenance-step-cache-remove = احذف البيانات المنزّلة التي يمكن لـ Ibis جلبها مجددًا
maintenance-step-failed = { $step }: لم تكتمل الخطوة. { $detail }
onboarding-part-set-up = الإعداد
onboarding-part-practice = التدريب
onboarding-part-yours = التخصيص
picker-flag-zotero-line = يصنّف Zotero هذا العمل على أنه مسحوب. اقرأ الإشعار قبل الاستشهاد به.
picker-online-free-copy = ابحث عن نسخة مجانية
picker-online-held = موجود في { $library }
picker-online-held-unnamed = موجود في مكتبتك
picker-online-not-held = ليس في مكتباتك بعد
picker-word-done = اكتمل في Word.
picker-word-not-done = لم ينفّذ Word العملية.
picker-native-cite-selection = استشهد بالتحديد
picker-row-drag-file = اسحب الملف
picker-sort-by-relevance = رتّب حسب الصلة
picker-sort-by-year = رتّب حسب السنة
picker-sort-by-date-added = رتّب حسب تاريخ الإضافة
picker-sorted-by = الترتيب حسب { $order }
picker-native-screen-capture-unavailable = لم تسمح بيئة سطح المكتب لـ Ibis بالتقاط الشاشة. انسخ النص والصقه في حقل البحث.
picker-native-screen-reader-missing = لقراءة النص على الشاشة، ثبّت Tesseract (حزمة tesseract-ocr) ثم حاول مجددًا.
picker-native-screen-area = اسحب فوق النص المراد قراءته. اضغط Esc للإلغاء.
picker-native-repeat-reference = استشهد بهذا المرجع مجددًا
picker-reference-already-added = هذا العمل موجود بالفعل في الاستشهاد. اختر «{ picker-native-repeat-reference }» لإضافته مرة أخرى.
picker-native-paste-reference-bibtex = الصق BibTeX للمراجع المستشهد بها
picker-native-copy-reference-bibtex = انسخ BibTeX للمراجع المستشهد بها
picker-delivery-sent-to-app = { $named ->
    [yes] أُدرج الاستشهاد في { $app }.
   *[no] أُدرج الاستشهاد في التطبيق.
}
picker-suggestion-zotero-selection = { $count ->
    [zero] لم يُحدّد أي مرجع في Zotero
    [one] حُدّد مرجع واحد في Zotero
    [two] حُدّد مرجعان في Zotero
    [few] حُدّدت { $count } مراجع في Zotero
    [many] حُدّد { $count } مرجعًا في Zotero
   *[other] حُدّد { $count } مرجع في Zotero
}
picker-native-reference-bibtex-detail = { $count ->
    [zero] BibTeX لملف ‎.bib الخاص بك. عدد المراجع التي استشهدت بها في { $app } منذ فتح Ibis هو { $count }
    [one] BibTeX لملف ‎.bib الخاص بك. عدد المراجع التي استشهدت بها في { $app } منذ فتح Ibis هو { $count }
    [two] BibTeX لملف ‎.bib الخاص بك. عدد المراجع التي استشهدت بها في { $app } منذ فتح Ibis هو { $count }
    [few] BibTeX لملف ‎.bib الخاص بك. عدد المراجع التي استشهدت بها في { $app } منذ فتح Ibis هو { $count }
    [many] BibTeX لملف ‎.bib الخاص بك. عدد المراجع التي استشهدت بها في { $app } منذ فتح Ibis هو { $count }
   *[other] BibTeX لملف ‎.bib الخاص بك. عدد المراجع التي استشهدت بها في { $app } منذ فتح Ibis هو { $count }
}
reason-upload-sign-in = رفضت الخدمة رمز تسجيل الدخول. أنشئ رمزًا جديدًا بالنطاق الذي يحدده Ibis ثم أضفه مجددًا.
reason-attachment-outside-library = هذا المرفق خارج مجلدات المكتبة وZotero. لقراءته أو ضمّه إلى حزمة، فعّل «قراءة المرفقات خارج مجلدات المكتبات» في إعدادات Ibis › المكتبات. لا يزال بإمكانك فتحه بنفسك.
reason-settings-invalid = تعذّر على Ibis قراءة ملف الإعدادات. افتح الإعدادات لمعرفة المشكلة أو لإعادة ضبطها. لم تتغيّر مكتبتك.
recommended-title = الإعدادات الموصى بها
recommended-line = تناسب معظم المستخدمين. غيّر ما تشاء الآن أو لاحقًا في الإعدادات.
recommended-extras = لا يحتاج إليها معظم المستخدمين
recommended-why-online = يبحث فقط عن المعرّف أو العنوان الذي تضيفه ويتحقق من سحب العمل عند إضافة DOI جديد.
recommended-why-recent = يعرض ما تستشهد به كثيرًا أولًا. تُحفظ البيانات على هذا الحاسوب.
recommended-why-learn = يتعلّم من عمليات البحث لترتيب النتائج. لا يُرسل أي شيء.
recommended-why-login = يعمل اختصارك فور تسجيل الدخول.
recommended-why-services = تحتاج Unpaywall إلى بريدك الإلكتروني، ويتصل فحص الروابط بكل موقع مرتبط، وتنشر Wayback الرابط.
recommended-why-rows = يعرض تفاصيل أكثر لكل نتيجة فتزدحم الصفوف.
recommended-why-remember = يفتح بآخر بحث أجريته بدلًا من مربع فارغ.
recommended-why-preview = منتقٍ أعرض يعرض كل مرجع بجوار القائمة.
shortcuts-hyprland = الصق هذا السطر في إعدادات Lua في Hyprland لفتح Ibis باستخدام Super+I.
    { $binding }
shortcuts-hyprland-copy = نسخ اختصار Hyprland
shortcuts-hyprland-manual = الضبط في Hyprland
updates-available-title = يتوفر Ibis { $value }
updates-available-body = افتح الإعدادات لتثبيته.
verify-not-checked = لم يُفحص
verify-author = المؤلف الأول مختلف
verify-limit = لم يُفحص لبلوغ حد الاستعلامات عبر الإنترنت لهذا الطلب
verify-retracted = مسحوب
verify-concern = صدر بشأنه بيان قلق
word-pane-go-to-bibliography = انتقل إلى قائمة المراجع
word-pane-document-preferences = تفضيلات المستند
word-pane-more-actions = المزيد من الإجراءات
word-pane-adopt-zotero = هل تريد السماح لـ Ibis بإدارة استشهادات Zotero وقائمة المراجع في هذا المستند وتحديثها؟
word-pane-adopt-confirm = استخدام Ibis
word-pane-refusal-zotero-confirmation = يدير Zotero هذه الاستشهادات. اختر تحديث الاستشهادات في Ibis للتبديل.
word-pane-tracked-title = تعقّب التغييرات قيد التشغيل
word-pane-tracked-body = سيحدّث Ibis استشهادات هذا المستند، وسيسجّل Word كل تحديث كتغيير متعقّب.
word-pane-tracked-confirm = حدّث على أي حال
word-pane-include-paginated-urls = تضمين روابط المقالات ذات الصفحات المرقّمة في المراجع
word-pane-use-medline-abbreviations = استخدام اختصارات الدوريات في MEDLINE
word-pane-reconnected = أُعيد تشغيل Ibis فأُعيد تحميل الجزء. حاول مجددًا.
word-pane-action-automation-failed = { word-pane-word-error }
word-pane-action-automation-code = تعذّر على Word إكمال هذا الإجراء (الخطأ { $code }).
word-pane-action-need-key = حدّد المرجع باستخدام ‎--key.
word-pane-action-need-field = استخدم ‎--field لاختيار استشهاد من قائمة read.
word-pane-action-unknown-command = أمر غير معروف: { $command }
word-pane-action-unknown-field = لا يوجد حقل بهذا المعرّف: { $id }
word-pane-action-document-switched = ظهر مستند آخر في المقدمة، فتوقّف Ibis عن إجراء التغييرات.
word-pane-other-citations = { $count ->
    [zero] يبقى عدد من الاستشهادات من { $app } دون تغيير ({ $count }). حدّثها في { $app }.
    [one] يبقى عدد من الاستشهادات من { $app } دون تغيير ({ $count }). حدّثها في { $app }.
    [two] يبقى عدد من الاستشهادات من { $app } دون تغيير ({ $count }). حدّثها في { $app }.
    [few] يبقى عدد من الاستشهادات من { $app } دون تغيير ({ $count }). حدّثها في { $app }.
    [many] يبقى عدد من الاستشهادات من { $app } دون تغيير ({ $count }). حدّثها في { $app }.
   *[other] يبقى عدد من الاستشهادات من { $app } دون تغيير ({ $count }). حدّثها في { $app }.
}
home-library-checked = { $changes ->
    [0] لا تغييرات مقترحة
    [zero] لا تغييرات مقترحة
    [one] تغيير واحد للمراجعة
    [two] تغييران للمراجعة
    [few] { $changes } تغييرات للمراجعة
    [many] { $changes } تغييرًا للمراجعة
   *[other] { $changes } تغيير للمراجعة
}، { $findings ->
    [0] لم يُعثر على شيء آخر.
    [zero] لم يُعثر على شيء آخر.
    [one] نتيجة أخرى واحدة.
    [two] نتيجتان أخريان.
    [few] { $findings } نتائج أخرى.
    [many] { $findings } نتيجة أخرى.
   *[other] { $findings } نتيجة أخرى.
}

settings-library-details-description = محتوى كل مكتبة وكيفية إصلاح أي مكتبة يتعذّر على Ibis قراءتها.
settings-online-services-help = لا يُرسل شيء إلى أي خدمة حتى تفعّلها. عند تفعيل الإجراءات عبر الإنترنت، يُبحث عن روابط البرامج والوسائط في مصدرها: PyPI أو npm أو CRAN أو GitHub أو Zenodo أو YouTube أو Vimeo أو Spotify أو Apple Podcasts.
settings-permissions-access = الوصول
settings-permissions-history = السجل
settings-word-refresh-blocked = يلزم تحديث وظيفة Word الإضافية · يمنع macOS وصول Ibis إلى مجلد Word. يفتح «إظهار الملفات» كلا المجلدين. اسحب ملف ibis-word.xml الجديد فوق القديم، واختر «استبدال»، ثم أعد تشغيل Word.
settings-word-show-files = إظهار الملفات
settings-updates-managed = يتولى { $value } تحديث Ibis. حدّث Ibis كما تحدّث حزم { $value } الأخرى.
settings-updates-damaged = لم يطابق التنزيل بيانات الإصدار، فأزاله Ibis. حاول لاحقًا.
settings-updates-folder-locked = يتعذّر على Ibis الكتابة في مجلده. احصل على الإصدار الجديد من صفحة الإصدارات.
settings-updates-io = تعذّر حفظ التحديث. تحقق من المساحة المتاحة ثم حاول مجددًا.
settings-updates-whats-new = الجديد
settings-updates-channel = مصدر التحديثات
settings-updates-channel-line = توفّر القناة المستقرة إصدارات مختبَرة، والليلية أحدث التغييرات.
settings-updates-channel-description = توفّر القناة المستقرة إصدارات مختبَرة، والليلية أحدث التغييرات. عند التحويل إلى المستقرة يبقى إصدارك حتى صدور إصدار مستقر أحدث.
settings-updates-channel-stable = مستقرة
settings-updates-channel-nightly = ليلية
settings-file-sync-copies = أنشأت خدمة المزامنة نسخة من هذا الملف: { $names }. يستخدم Ibis ملف settings.json فقط. راجع النسخة وخذ منها التغييرات التي تريدها ثم احذفها.
settings-repair-ibis = إصلاح Ibis
settings-repair-ibis-line = يعيد إعداد ما أضافه Ibis إلى Word وObsidian وتطبيقات الذكاء الاصطناعي إذا توقف شيء عن العمل.
settings-repair-ibis-button = أصلح…
settings-repair-ibis-words = إصلاح عطل إعادة تثبيت Word Obsidian وظيفة إضافية إضافة
settings-remove-ibis = إزالة Ibis
settings-remove-ibis-line = يزيل Ibis من Word وWriter وObsidian وتطبيقات الذكاء الاصطناعي ويُبقي مكتباتك وإعداداتك.
settings-remove-ibis-button = أزل…
settings-remove-ibis-words = إزالة إلغاء التثبيت حذف تنظيف
settings-default-key-format = تنسيق مفتاح الاستشهاد الافتراضي
settings-default-key-format-line = حدّد الطريقة المعتادة لإدراج مفاتيح الاستشهاد في LaTeX وMarkdown ومحررات النصوص الأخرى.
settings-keys-word = Word
settings-keys-more-footer = تجد الأوامر التي بلا اختصار دائمًا في «{ -commands-name }». عيّن اختصارًا لما تستخدمه كثيرًا.
settings-state-on = مفعّل
settings-state-off = معطّل
settings-state-paused = متوقف مؤقتًا
settings-state-customised = مخصّص
settings-backup = نسخ الإعدادات الاحتياطية
settings-source-status = حالة المصدر الذي يبحث فيه Ibis.
settings-library-sync = مزامنة المكتبة
settings-library-sync-line = تحقق من مجلد خاص وراجع ما يمكن للأجهزة الأخرى قراءته.
sync-alert-title = تحتاج مزامنة المكتبة إلى مراجعة
sync-alert-body = افتح Ibis لمراجعة الخطوة التالية.
sync-pending = التغييرات المعلقة
sync-uploads = ملفات بانتظار الرفع
sync-zotero = بانتظار Zotero
sync-conflicts = مراجعة التعارضات
sync-authors = مؤلفو { $item }
sync-local-version = هذا الحاسوب
sync-use-authors = استخدام قائمة المؤلفين هذه
sync-download = تنزيل
sync-unknown = لم تُفحص النسخة المحلية. نزّل الملف للتحقق منه قبل فتحه.
sync-retention = ينقل الحذف هنا العنصر إلى سلة المهملات. قد تحتفظ الأجهزة الأخرى بنسخها حتى تطبّق التغيير. وقد تبقى الإصدارات السابقة وملفات PDF في السجل المشترك والنسخ الاحتياطية.
sync-unsent = تغييرات لم تُرسل
sync-working = بانتظار النتيجة…
sync-choose-local = اختيار نسخة محلية…
sync-review-folder = مراجعة المجلد…
sync-history = استخدم مجلدًا خاصًا يشاركه مزود واحد أو Syncthing. يستطيع كل من يمكنه الوصول قراءة السجل وتغييره، بما في ذلك التعديلات السابقة والعناصر المحذوفة وملفات PDF المشتركة. قد تبقى نسخ قديمة على أجهزة أخرى وفي النسخ الاحتياطية.
sync-offline = مراجعة المجلد فقط. لا يتيح هذا الإصدار إقران الأجهزة. لن تتم مشاركة ملفات.
sync-separate = اختر مجلدًا منفصلًا لمزامنة المكتبة. احتفظ بنسخ الإعدادات الاحتياطية وبيانات التطبيق الخاصة خارجه.
sync-local-copy = تعذّر على Ibis فحص هذا المجلد. وفّر نسخة محلية وحاول مجددًا.
sync-folder-available = المجلد متاح. تأكد من حفظ الملفات للاستخدام دون اتصال.
sync-local = الحفظ المحلي
sync-written = آخر كتابة في المجلد
sync-confirmed = تأكيد الأجهزة الأخرى
sync-no-commit = لم يُتحقق من الحفظ
sync-no-write = لم يُتحقق من الكتابة
sync-no-confirmation = لا يوجد تأكيد استلام موثّق
sync-confirmation-from = تأكيد من { $device }
sync-unconfirmed-since = لم يصل تأكيد من { $device } منذ
sync-stalled-since = توقفت المزامنة منذ
sync-rejoin = إعادة الانضمام إلى هذه المكتبة
sync-rejoin-review = يفتقد هذا الجهاز جزءًا من السجل بعد ضغطه. راجع التغييرات غير المرسلة قبل إعادة الانضمام إلى المكتبة الحالية.
settings-backup-folder = مجلد النسخ الاحتياطي
settings-backup-folder-line = يحفظ نسخة من إعداداتك في مجلد تختاره، مثل مجلد في iCloud Drive أو Dropbox أو OneDrive. تعرضها عليك حواسيبك الأخرى ولا يتغيّر شيء قبل موافقتك.
settings-backup-folder-short = احفظ إعداداتك في مجلد متزامن يمكن لحواسيبك الأخرى استخدامه.
settings-backup-folder-none = غير محدد
settings-backup-folder-waiting = إعدادات أحدث في الانتظار
settings-backup-folder-choose = اختر مجلدًا…
settings-backup-folder-change = غيّر المجلد…
settings-backup-folder-stop = أوقف
settings-backup-folder-button = إعداد…
settings-backup-folder-slow = مجلد النسخ الاحتياطي لا يستجيب. سيحاول Ibis لاحقًا.
settings-backup-folder-words = مزامنة سحابة iCloud Dropbox OneDrive حاسوب آخر نسخة
settings-backup-from-macos = إعدادات أحدث من جهاز Mac
settings-backup-from-windows = إعدادات أحدث من حاسوب Windows
settings-backup-from-linux = إعدادات أحدث من حاسوب Linux
settings-backup-from-other = إعدادات أحدث من حاسوب آخر
settings-backup-change = { $from } → { $to }
settings-backup-default = افتراضي
settings-backup-on = مفعّل
settings-backup-off = معطّل
settings-backup-review = هل تريد استخدام هذه الإعدادات هنا؟
settings-backup-review-line = يمكنك التراجع فورًا. اختر «الاحتفاظ بإعداداتي» لترك هذا الحاسوب كما هو.
settings-backup-review-body = افتح الإعدادات لمراجعتها. لن يتغيّر شيء حتى تختار.
settings-backup-apply = طبّق
settings-backup-keep-mine = الاحتفاظ بإعداداتي
settings-kept-bib = الاحتفاظ بملف ‎.bib لمكتباتك
settings-kept-bib-line = ملف ‎.bib واحد تقرؤه محررات Zettlr وTypst وLaTeX، ويُعاد إنشاؤه عند تغيّر مكتباتك.
settings-kept-bib-help = يكتب Ibis كل مرجع له مفتاح استشهاد مرتّبًا حسب المفتاح، ويعيد كتابة الملف عند تغيّر مكتباتك. تعرض التطبيقات التي تقرأ ‎.bib مثل Zettlr وTypst وVS Code وNeovim المراجع نفسها التي يعرضها المنتقي.
settings-kept-bib-none = لم يُحدّد ملف
settings-kept-bib-choose = اختر ملفًا…
settings-kept-bib-change = غيّر…
settings-kept-bib-waiting = سيكتبه Ibis عند فتح المنتقي في المرة القادمة.
settings-kept-bib-not-ours = لم يُكتب الملف لأن Ibis لم ينشئ ملف ‎.bib هذا. اختر ملفًا جديدًا.
settings-kept-bib-open-zotero = بانتظار Zotero. كتب Better BibTeX هذا الملف، فافتح Zotero لتحديثه.
settings-kept-bib-unwritable = لم يُكتب الملف. يتعذّر على Ibis الكتابة في هذا المجلد.
settings-kept-bib-failed = لم يُكتب الملف. سيحاول Ibis مجددًا عند تغيّر مكتباتك.
settings-kept-bib-stop = أوقف التحديث
settings-kept-bib-stop-line = يبقى الملف في مكانه ويتوقف Ibis عن إعادة كتابته.
settings-obsidian-help = فعّل الخزنة لتثبيت إضافة Ibis وتشغيلها فيها، ثم أعد فتحها في Obsidian. يزيل التعطيل الإضافة ويُبقي إعداداتها. يفحص Ibis الخزائن التي يسردها Obsidian فقط.
settings-obsidian-words = Obsidian خزنة إضافة Markdown ملاحظات إضافات المجتمع
settings-obsidian-none = لم يجد Ibis خزنة يمكنه فتحها. افتح خزنة أو أنشئها في Obsidian ثم عُد إلى هنا وفعّل Ibis لها.
settings-welcome-zotero-found-here = موجود على هذا الحاسوب
settings-welcome-zotero-opening = جارٍ فتح مكتبة Zotero…
settings-found-in = افتح في { $app }
settings-manager-endnote = EndNote
settings-manager-jabref = JabRef
settings-manager-mendeley = Mendeley
settings-use-found = استخدم
settings-found-title = الموجود على هذا الحاسوب
settings-welcome-hello-found = عثر Ibis على مكتبة Zotero الخاصة بك.
settings-welcome-try-title = جرّب استشهادك الأول
settings-welcome-try-line = ابحث عن «Shannon». اضغط على Tab لإضافة بحث آخر، ثم اضغط على Enter لإدراج الاستشهاد هنا. لن يغيّر التدريب الحافظة أو مستنداتك.
settings-welcome-try-again = حاول مجددًا
settings-welcome-tip-several = استشهد بعدة مراجع
settings-welcome-tip-several-line = اكتب ثم اضغط Tab لإضافة البحث المظلّل. تابع الكتابة للبحث عن التالي.
settings-welcome-tip-peek = معاينة سريعة
settings-welcome-tip-peek-line = اعرض المرجع كاملًا وافتح ملف PDF الخاص به.
settings-welcome-tip-format = غيّر التنسيق
settings-welcome-tip-format-line = APA وChicago ومفاتيح LaTeX وغيرها مع مثال يتحدّث فورًا.
settings-welcome-tip-again = استشهد مجددًا
settings-welcome-tip-again-line = استعد آخر استشهاد لتعديله.
settings-welcome-tip-commands = الأوامر
settings-welcome-tip-commands-line = ابحث بالاسم عن أي وظيفة أخرى في Ibis.
settings-welcome-home-mac = يبقى Ibis في شريط القائمة. اضغط اختصارك في أي تطبيق أو انقر على الطائر.
settings-welcome-home-windows = يبقى Ibis في منطقة الإعلام. اضغط اختصارك في أي تطبيق أو انقر على الطائر.
settings-welcome-home-linux = يبقى Ibis في الخلفية. اضغط اختصارك في أي تطبيق أو افتح Ibis من «الأنشطة».
settings-welcome-finish = ابدأ الاستشهاد
settings-welcome-fact-library = مكتبتك كما هي
settings-welcome-fact-library-line = أضف المراجع في Ibis واستشهد بها دون اتصال. يمكنك أيضًا ربط Zotero أو ملف مكتبة.
settings-welcome-fact-anywhere = اختصار واحد لأي تطبيق
settings-welcome-fact-anywhere-line = Word أو LaTeX أو Markdown أو متصفح أو أي حقل نصي.
settings-welcome-fact-local = تبقى البيانات على حاسوبك
settings-welcome-fact-local-line = لا تغادر مكتبتك حاسوبك أبدًا. يقتصر البحث عبر الإنترنت على إرسال ما تبحث عنه.
settings-welcome-try-step-open = اضغط { $value }
settings-welcome-try-open = اللصق هنا للتجربة
settings-welcome-try-step-button = انقر على «جرّب»
settings-welcome-try-step-type = اكتب «shannon»
settings-welcome-try-step-return = اضغط Return للاستشهاد
settings-welcome-skip-practice = تخطَّ التدريب
settings-welcome-moves-title = بعض الخطوات الإضافية
settings-welcome-moves-line = جرّبها في منتقي التدريب. تعمل بالطريقة نفسها في مكتبتك.
settings-welcome-settings-title = إعداداتك
settings-welcome-settings-line = مفتاح واحد يضبط ما يناسب معظم المستخدمين، ولكل إعداد شرح لفائدته. تجد الباقي في الإعدادات.
settings-welcome-ready-title = أنت جاهز
settings-welcome-ready-line = يكفي أن تتذكّر ثلاثة مفاتيح.
settings-welcome-ready-help = يمكنك فتح شاشة الترحيب مجددًا من «مساعدة».
settings-libreoffice-help = يفتح «أضف إلى LibreOffice» إضافة Ibis في LibreOffice الذي يطلب موافقتك قبل التثبيت. أعد تشغيل LibreOffice بعد ذلك. في Writer يدرج المنتقي استشهادات قابلة للتحديث، وتضيف قائمة Ibis قائمة المراجع وتحدّث جميع الاستشهادات. تُحفظ الاستشهادات بطريقة Zotero.
settings-libreoffice-words = LibreOffice Writer ODT إضافة امتداد استشهادات قائمة المراجع Zotero
settings-libreoffice-ready = تمت الإضافة. افتح المنتقي في Writer أو استخدم قائمة Ibis.
settings-libreoffice-needed = لم تُضف بعد
settings-libreoffice-outdated = يتوفر تحديث للإضافة
settings-libreoffice-missing = لم يُثبّت LibreOffice على هذا الحاسوب.
settings-libreoffice-python = دعم Python في LibreOffice غير مثبّت. على Ubuntu وDebian، ثبّت libreoffice-script-provider-python ثم أعد تشغيل LibreOffice.
settings-libreoffice-add = أضف إلى LibreOffice
settings-libreoffice-update = حدّث الإضافة
settings-backup-on-system = { $setting } على { $system ->
    [macos] Mac
    [windows] Windows
   *[linux] Linux
}
settings-kept-bib-written = { $references ->
    [zero] لا مراجع
    [one] مرجع واحد
    [two] مرجعان
    [few] { $references } مراجع
    [many] { $references } مرجعًا
   *[other] { $references } مرجع
}{ $left ->
    [0] {""}
    [zero] {" "}· لم تُستبعد مراجع
    [one] {" "}· استُبعد مرجع بلا مفتاح استشهاد
    [two] {" "}· استُبعد مرجعان بلا مفتاح استشهاد
    [few] {" "}· استُبعدت { $left } مراجع بلا مفاتيح استشهاد
    [many] {" "}· استُبعد { $left } مرجعًا بلا مفتاح استشهاد
   *[other] {" "}· استُبعد { $left } مرجع بلا مفتاح استشهاد
}

demo-cite = استشهد…
demo-end = أنه العرض التجريبي
demo-present = ابدأ العرض
demo-end-presentation = أنه العرض
demo-presenter-notes = ملاحظات المقدّم
demo-replay-scene = أعد المشهد
demo-scene = المشهد
demo-previous-scene = المشهد السابق
demo-next-scene = المشهد التالي
demo-library-copy = نسخة مكتبة للعرض
demo-choose-library-copy = استورد نسخة مكتبة…
demo-library-import-failed = تعذّر على Ibis إنشاء نسخة تجريبية من المكتبة. اختر ملف BibTeX أو CSL-JSON مُصدّرًا يتضمن مراجع.
demo-word-unavailable = ثبّت Microsoft Word لفتح المستند التجريبي القابل للتحرير.
demo-markdown-unavailable = ثبّت Pandoc لمعاينة نموذج Markdown.
demo-latex-unavailable = ثبّت latexmk وpdfLaTeX لتجميع الفصل التجريبي.
demo-external-failed = تعذّر على Ibis فتح ناتج العرض. تحقق من الأداة المختارة ثم حاول مجددًا.
demo-open-word = افتح في Word…
demo-render-markdown = عاين Markdown
demo-compile-latex = جمّع PDF
demo-tab-latex = chapter.tex
demo-tab-markdown = notes.md
demo-tab-word = مقالة
demo-tab-check = افحص المسودة
demo-tab-share = حزمة القراءة
demo-tab-ai = تطبيق ذكاء اصطناعي
demo-cue-latex = استشهد بمرجعين معًا. أضف رقم صفحة لتوضيح كيف يكتب Ibis أوامر الاستشهاد في LaTeX.
demo-cue-markdown = أدرج استشهاد Markdown ثم اختر تنسيقًا آخر لعرض المرجع نفسه بنمط مختلف.
demo-cue-word = افتح المقالة في Word، وضع المؤشر بعد آخر كلمة، ثم استخدم اختصار Ibis لإدراج استشهاد قابل للتحرير.
demo-cue-check = افحص مسودة فيها استشهاد صحيح ومرجع مفقود. وضّح كيف يكتشف Ibis المشكلة قبل إرسالها.
demo-cue-share = جهّز حزمة يفتحها المتعاون بأدواته. اعرض قائمة القراءة وملفات المكتبة المرافقة.
demo-check-action = افحص الاستشهادات
demo-share-action = عاين حزمة القراءة
demo-example-continue = نفّذ الخطوة التالية
demo-share-manuscript = قراءات للمشاركة [{ $citations }].
demo-intro-title = استشهادك التالي بضغطة اختصار
demo-intro-line = يبحث Ibis في مكتبتك ويدرج الاستشهاد حيث تكتب. مجاني ويعمل دون إنترنت ولا يحتاج إلى حساب.
demo-outro-title = جرّب Ibis
demo-outro-line = مجاني مع Zotero أو مكتبة BibTeX. احصل عليه من ibiscite.org.
demo-slide-latex = المرجع نفسه في LaTeX
demo-slide-latex-line = يتذكر Ibis تنسيق كل تطبيق. هنا يستخدم أمر الاستشهاد الخاص بـ LaTeX.
demo-slide-markdown = استشهد دون مغادرة الجملة
demo-slide-markdown-line = اضغط الاختصار واكتب اسم المؤلف والصفحة ليظهر الاستشهاد حيث تكتب. ينسّقه Pandoc مع قائمة المراجع.
demo-slide-word = استشهادات قابلة للتحرير في Word
demo-slide-word-line = يدرج Ibis حقل استشهاد يمكن لـ Word تحديثه ومدخله في قائمة المراجع.
demo-slide-check = اكتشف المصادر المفقودة قبل الإرسال
demo-slide-check-line = يقارن Ibis كل استشهاد في المسودة بمكتبتك على جهاز Mac.
demo-slide-share = شارك ما تستشهد به
demo-slide-share-line = قائمة قراءة وملفات مكتبة يفتحها المتعاون بأدواته.
demo-slide-ai = تطبيق الذكاء الاصطناعي يسأل مكتبتك
demo-slide-ai-line = يبحث تطبيق الذكاء الاصطناعي ويستشهد ويتحقق عبر أدوات MCP في Ibis لضمان أن المرجع حقيقي.
demo-explain-how = كيف يعمل Ibis
demo-explain-how-line = يقرأ Ibis مكتبتك في مكانها ويكتب كل استشهاد بالصيغة التي يتوقعها المحرر.
demo-explain-library = مكتبتك
demo-explain-library-line = Zotero أو ملف BibTeX أو CSL JSON
demo-explain-ibis = Ibis
demo-explain-ibis-line = البحث والتنسيق على جهاز Mac
demo-explain-editors = حيث تكتب
demo-explain-editors-line = LaTeX وMarkdown وWord وغيرها
demo-explain-ai = كيف يستعلم تطبيق الذكاء الاصطناعي من مكتبتك
demo-explain-ai-line = يسأل تطبيق الذكاء الاصطناعي Ibis فيجيب من مكتبتك، فيكون كل استشهاد بمرجع لديك بالفعل.
demo-explain-ai-app = تطبيق الذكاء الاصطناعي لديك
demo-explain-ai-app-line = أي تطبيق يتصل بأدوات MCP
demo-explain-ibis-tools = Ibis
demo-explain-ibis-tools-line = البحث والاستشهاد والتحقق
demo-explain-library-local = مكتبتك
demo-explain-library-local-line = تُقرأ على جهاز Mac ولا يصل إلى التطبيق إلا الجواب
demo-explain-word = طريقتان للاستشهاد في Word
demo-explain-word-line = استشهاد سريع بالاختصار أو استشهادات قابلة للتحرير من الجزء.
demo-explain-word-shortcut = الاختصار
demo-explain-word-shortcut-line = اختر مرجعًا في Word لإدراج استشهاد قابل للتعديل. على Mac، افتح جزء Ibis أولًا.
demo-explain-word-pane = جزء Ibis
demo-explain-word-pane-line = افتح Ibis من علامة التبويب «الصفحة الرئيسية» في Word لتعديل الاستشهادات وإدراج قائمة المراجع.
demo-explain-fit = ما يفعله Ibis وما لا يفعله
demo-explain-fit-line = يستشهد Ibis من مكتبتك الحالية دون إنشاء مستودع جديد للمراجع.
demo-explain-fit-library = مكتبتك تبقى لك
demo-explain-fit-library-line = يقرأ Ibis بيانات Zotero أو BibTeX أو CSL JSON في مكانها
demo-explain-fit-offline = دون إنترنت على جهاز Mac
demo-explain-fit-offline-line = يعمل البحث والتنسيق دون إنترنت أو حساب أو جمع بيانات الاستخدام
demo-explain-fit-online = اتصال بالإنترنت عند طلبك فقط
demo-explain-fit-online-line = لا يرسل البحث أو الفحص أو الأرشفة إلا المعرّف أو الرابط الذي تطلبه
demo-cue-ai = استعرض كيف يجد تطبيق الذكاء الاصطناعي مرجعًا ويستشهد به ويتحقق منه عبر Ibis.
demo-text-word = لا تعتمد القرارات في ظل المخاطر على القيمة المتوقعة وحدها، فالناس يعطون الخسارة وزنًا أكبر من مكسب مساوٍ لها
demo-tour-title = جولة
demo-tour-progress = اكتمل { $value } من { $count }
demo-tour-done = جرّبت الأساسيات. تابع الاستكشاف أو ابدأ من جديد.
demo-reset = ابدأ من جديد
demo-reset-line = يمسح المستند ويعيد ضبط الجولة.
demo-step-cite = استشهد بمرجع
demo-step-cite-hint = افتح Ibis في المستند واكتب turing ثم اضغط Return.
demo-step-add = استشهد بمرجعين معًا
demo-step-add-hint = أضف مرجعًا بهذا المفتاح، ثم اختر آخر واضغط Return.
demo-step-locator = استشهد بصفحة
demo-step-locator-hint = اكتب الصفحة بعد فاصلة، مثل turing, 433.
demo-step-format = غيّر التنسيق
demo-step-format-hint = اختر تنسيقًا آخر وسيتذكّره Ibis لعلامة التبويب هذه.
demo-step-peek = عاين مرجعًا
demo-step-peek-hint = اطّلع على المرجع كاملًا قبل الاستشهاد به.
demo-step-bibliography = الصق مدخلًا من قائمة المراجع
demo-step-bibliography-hint = اضغط هذا المفتاح بدلًا من Return.
demo-step-commands = افتح الأوامر
demo-step-commands-hint = كل الإجراءات في قائمة واحدة قابلة للبحث.
demo-example = مثال
demo-example-line = حوار افتراضي يطلب فيه تطبيق ذكاء اصطناعي مراجع من Ibis عبر أدوات MCP.
demo-ai-ask = ما البحث الذي قدّم Transformer؟ استشهد به بنمط APA لملاحظاتي.
demo-ai-search = بحث «transformer attention» ← مرجع واحد: Attention Is All You Need (2017)
demo-ai-cite = نمط APA ← (Vaswani et al., 2017)
demo-ai-answer = ظهر Transformer في «Attention Is All You Need» (Vaswani et al., 2017). الاستشهاد من مكتبتك لذا يطابق سجلاتك.
demo-ai-check = هل استشهادي بعمل Turing في المسودة صحيح؟
demo-ai-verify = النص «(Turing, 1950)» ← يطابق Computing Machinery and Intelligence، ‏Mind 59
demo-ai-verified = نعم، يطابق (Turing, 1950) العمل «Computing Machinery and Intelligence» في مكتبتك.
demo-check-manuscript = ابدأ بهذا المرجع [@{ $known }].
    لا يزال ادعاء آخر بحاجة إلى مصدر [@{ $missing }].
demo-text-latex = \section{"{"}بدايات الحوسبة{"}"}
    طُرح سؤال قدرة الآلة على التفكير أولًا على شكل لعبة أسئلة وأجوبة~
demo-text-markdown = # ملاحظات عن المعلومات
    يمكن قياس المعلومات بالبت، وهي فكرة بُنيت عليها كل الشبكات منذ ذلك الحين

mcp-strict-help = ارفض عند فقدان بيانات أو وجود حالات رفض أو مشكلات بالمصادر.
mcp-citation-hidden = يحتوي الاستشهاد على أحرف مخفية ولا يمكن إرجاعه كما هو. اطلب من المستخدم إصلاح المصدر أو اختيار ناتج آخر.
mcp-citation-source-failed = تعذّر تحديث مصدر، فيستخدم الاستشهاد آخر نسخة سليمة. يسجّل الإيصال آخر قراءة ناجحة.
mcp-citation-source-warnings = هناك تحذيرات بشأن مصدر مستشهد به، والإيصال يبيّن عددها.
mcp-add-instructions = استخدم add_reference لاقتراح مرجع جديد. تتطلب كل إضافة تأكيد المستخدم في Ibis.
mcp-add-description = اقترح مرجعًا جديدًا باستخدام DOI أو معرّف arXiv أو ISBN أو معرّف PubMed أو حقول CSL-JSON. حتى عند وجود تطابق في الفهرس، تنتظر الإضافة تأكيد المستخدم في Ibis. لا تتغير المراجع الموجودة.
mcp-append-description = اقترح مرجعًا لإلحاقه بملف .bib لمشروع محفوظ يسمح بالإلحاق. استخدم اسم المشروع الدقيق وقيمة ref من نتائج البحث. يؤكد المستخدم الإضافة في Ibis.
mcp-duplicate-id = معرّف الطلب مكرّر
mcp-cite-description = استشهد بقيم ref من البحث بالترتيب، مع محددات موضع اختيارية. استخدم النص كما أُعيد وأبلغ المستخدم بالتنبيهات والفقد والتحذيرات.
mcp-error-arguments = يجب أن تكون arguments كائنًا.
mcp-error-query = اكتب في query كلمات قليلة مثل اسم عائلة المؤلف أو كلمات من العنوان أو سنة أو مفتاح.
mcp-error-search-filter = حدّد اسمًا أو مفتاحًا لـ { $name }.
mcp-error-shorthand = يجب أن تكون قيمة shorthand إما true أو false.
mcp-error-reference = يجب أن يكون ref نصًا لقيمة ref من البحث.
mcp-error-items = يجب أن تكون items قائمة كائنات يتضمن كل منها ref من البحث.
mcp-error-app = يجب أن تكون for_app معرّف حزمة macOS أو اسم ملف تنفيذي في Windows.
mcp-error-output-choice = حدّد format أو style فقط دون الجمع بينهما.
mcp-error-style = يجب أن تكون style معرّف نمط نصيًا.
mcp-error-locale = يجب أن تكون locale وسم لغة نصيًا مثل de-DE.
mcp-error-key-locale = تخص locale النمط فقط. عند استخدام صيغة المفاتيح يحدّد معالج المستند اللغة.
mcp-error-form = اختر قيمة form من مخطط إدخال هذه الأداة.
mcp-error-records-or-items = حدّد records أو items فقط. تتطلب for_app وجود items.
mcp-error-records-order = تتطلب keep_order وجود items ولا تعمل مع records.
mcp-error-records = يجب أن تكون records قائمة كائنات CSL-JSON لكل منها id وtype.
mcp-error-manuscript-kind = استخدم kind مع text فقط، وحدّد markdown أو quarto أو latex أو typst.
mcp-error-quotation-locator = يتطلب الاقتباس صفحة أو موضعًا آخر. اسأل عن موضعه في المصدر ثم أرسله في locator.
mcp-error-manuscript-path = أرسل المخطوط كنص مع kind أو أرسل المسار المطلق للملف المحفوظ.
mcp-error-bib-path = أرسل المسار المطلق لملف ‎.bib محفوظ.
mcp-error-set = يجب أن تكون set قائمة كائنات CSL-JSON تمثّل سجلات مجموعة مراجع.
mcp-error-item = يجب أن يكون كل عنصر كائنًا يتضمن ref من البحث.
mcp-error-locator = تعذّرت قراءة الموضع. اكتبه مثل «p. 12» أو «ch. 3» أو «12-14».
mcp-error-empty-output = لم ينتج نص لهذه العناصر. جرّب صيغة أو تنسيقًا أو نمطًا آخر.
mcp-error-limit = يجب أن تكون limit عددًا صحيحًا موجبًا. الحد الأقصى للنتائج هو { $limit }.
mcp-error-unknown-argument = لا تقبل { $tool } الوسيطة «{ $name }». الوسيطات المقبولة: { $names }.
mcp-error-format = اختر قيمة format من الآتي: { $formats }.
mcp-error-text = يجب أن تكون { $name } نصًا.
mcp-error-affix = تتجاوز { $name } ألف حرف. اختصرها إلى كلمات قليلة.
mcp-error-quotation-lost = العنصر { $number } اقتباس ولا يُظهر هذا التنسيق أو النمط موضعه. اختر ما يعرض الصفحات.
mcp-error-number-minimum = يجب أن تكون { $name } عددًا صحيحًا غير سالب.
mcp-error-stale-reference = تغيّر المرجع بعد ظهوره في البحث. ابحث مجددًا وتأكد أنه المقصود.
mcp-error-attachment-text = قراءة الملفات متوقفة لهذه المكتبة. راجع إذن قراءة الملفات لهذا التطبيق والمكتبة في الإعدادات ← تطبيقات الذكاء الاصطناعي.
mcp-error-no-library = لا توجد مكتبة مفتوحة. اطلب من المستخدم اختيار مكتبة في Ibis أو تشغيل `ibis mcp` مع ‎--file أو ‎--zotero ثم بدء جلسة جديدة.
mcp-error-writes = { reason-ai-adding-disabled }
mcp-error-strict = { mcp-strict-help }
mcp-error-hidden-citation = { mcp-citation-hidden }
mcp-item-error = العنصر { $number }: { $reason }
mcp-item-name = العنصر { $number }
mcp-output-name = هذا الناتج
mcp-tool-error = خطأ: { $code }. { $reason }
mcp-error-busy = Ibis مشغول. أعد استدعاء الأداة بعد قليل.
mcp-startup-failed = تعذّر فتح المكتبة عند بدء الجلسة. { $error } عالج المشكلة ثم ابدأ جلسة MCP جديدة.
mcp-error-citation-format = يصدّر هذا التنسيق سجلات أو علامات Zotero. اختر تنسيق استشهاد.
mcp-proposed-output = ينتظر الاقتراح المراجعة في منتقي Ibis.
mcp-paused = وصول الذكاء الاصطناعي متوقف مؤقتًا. استأنفه في إعدادات Ibis.
mcp-search-disabled = البحث والاستشهاد معطّلان لهذا المساعد.
mcp-error-paused = وصول الذكاء الاصطناعي متوقف مؤقتًا. استأنفه في إعدادات Ibis.
mcp-error-search-disabled = البحث والاستشهاد معطّلان لهذا المساعد.
mcp-error-keep-order = يجب أن تكون قيمة keep_order إما true أو false.
mcp-error-quotation = يجب أن تكون قيمة quotation إما true أو false.
mcp-error-omit-author = يجب أن تكون قيمة omit_author إما true أو false.

cli-together-refused = لا يمكن لـ { $output } كتابة هذه المراجع معًا كما طُلب. استشهد بكل منها على حدة لتحديد موضع الفشل.
cli-loss-left-out = تعذّر على { $output } عرض { $what }{ $target } فحُذف من الناتج.
cli-loss-flattened = كتب { $output } ‏{ $what }{ $target } كنص عادي.
cli-writing-without-bibliography = لا يوجد ملف ‎.bib
cli-loss-unknown = غيّر { $output } ‏{ $what }{ $target } بطريقة يتعذّر على هذا الإصدار من Ibis وصفها. راجع الاستشهاد.
cli-loss-something = جزء من الاستشهاد
cli-doctor-about = افحص المكتبات والإعدادات دون اتصال ودون كتابة أو إرسال أي شيء
cli-feedback-about = أبلغ عن مشكلة أو اقترح فكرة في صفحة المشكلات العامة
cli-feedback-idea = اقترح فكرة بدلًا من الإبلاغ عن مشكلة
cli-doctor-summary = Ibis { $version } · العقد { $contract } · أساليب المحرك: { $methods }، مخرجات المفاتيح: { $outputs }، أنماط الاستشهاد: { $styles }
cli-spelling-match = (تطابق إملائي)
cli-no-references = لا مراجع في المكتبات المفتوحة. أضف مراجع أو افتح مكتبة أخرى باستخدام ‎--file أو ‎--zotero أو ‎--zotero-web. يجب أن يكون الملف بتنسيق { -library-formats }. استخدم قالب Ibis لملفات CSV.
cli-related-help = مع --online ومعرّف DOI واحد، اطلب من OpenAlex ما يصل إلى 25 مرجعًا أو عملًا يستشهد بهذا العمل
cli-file-help = افتح ملف { -library-formats } أو مجلد ملفات PDF حفظها Ibis. كرّر لفتح عدة مكتبات
cli-folder-not-kept = لم يحفظ Ibis ملفات PDF في هذا المجلد بعد. شغّل أولًا ibis sources keep --file FOLDER.
cli-file-unreadable = تتعذّر قراءته أو ليس مكتبة بتنسيق { -library-formats }. تحقق من الأذونات والمحتوى.
cli-strict-help = ارفض الاستشهادات عند فقدان بيانات أو وجود حالات رفض أو مشكلات بالمصادر
cli-ambiguous-suggestion = المفتاح ملتبس. اختر معرّف نتيجة من هذا البحث ثم استخدم ibis show --id ID_JSON مع المكتبات نفسها.
cli-ambiguous-search-keys = ملاحظة: استُبعدت نتائج بمفاتيح ملتبسة عددها { $count }. ابحث باستخدام ‎--json واستخدم معرّف النتيجة.
cli-key-suggestions = هل تقصد { $keys }؟
cli-keys-unreadable = تعذّرت قراءة قائمة المفاتيح. قدّم نص UTF-8 بمفتاح في كل سطر.
cli-keys-too-large = تتجاوز قائمة المفاتيح 1 MiB. أرسل مفاتيح أقل كل مرة.
cli-keys-not-utf8 = يجب أن تكون القائمة نص UTF-8 بمفتاح لكل سطر.
cli-keys-empty = قائمة المفاتيح فارغة. حدّد مفتاح استشهاد واحدًا على الأقل.
cli-key-file-unavailable = ملف المفاتيح مفقود أو غير قابل للقراءة أو ليس ملفًا عاديًا. تحقق من المسار أو استخدم - للإدخال القياسي.
cli-key-file-unopened = تعذّر فتح ملف المفاتيح. تحقق من المسار والأذونات.
cli-key-file-not-regular = يتطلب ‎--keys-from ملفًا عاديًا أو - للإدخال القياسي.
cli-key-file-timeout = انتهت مهلة قراءة ملف المفاتيح. حاول مجددًا.
cli-toggle-unprepared = تعذّر إعداد التبديل. تحقق من إمكانية الكتابة في المجلد المؤقت ثم حاول مجددًا.
cli-app-libraries-unavailable = الخيار ‎--app-libraries غير متاح هنا. حدّد المكتبات المطلوب قراءتها.
cli-records-with-libraries = يستشهد ‎--records بسجلات الإدخال القياسي فقط. احذف خيارات المكتبة.
cli-search-words-needed = اكتب كلمات للبحث مثل مؤلف أو كلمات من العنوان أو سنة أو مفتاح.
cli-search-words-too-long = نص البحث طويل جدًا. استخدم كلمات أقل.
cli-id-not-found = لا تحتوي أي مكتبة مفتوحة على المرجع المحدّد بـ ‎--id.
cli-attachment-not-found = المرفق غير موجود في المكتبات المفتوحة أو تغيّر مرجعه. شغّل ibis attachments مجددًا لمعرّف جديد.
cli-find-in-words = اكتب نص البحث في 200 حرف كحد أقصى.
cli-records-too-large = تتجاوز سجلات الإدخال القياسي 1 MiB. أرسل سجلات أقل كل مرة.
cli-bibliography-needs-style = يتطلب ‎--bibliography نمطًا. حدّده باستخدام ‎--style أو ‎--format بقيمة نمط.
cli-project-too-many-keys = يمكن فحص 1000 مفتاح كحد أقصى في المرة الواحدة.
cli-styles-limit = يجب أن تكون قيمة ‎--limit بين 1 و20000.
cli-request-help = يجب أن يتضمن الإدخال القياسي كائن JSON واحدًا من نوع CitationRequest. راجع ibis schema cite
cli-request-app-output = احذف output من طلب JSON عند اختيار التنسيق بـ ‎--for-app.
cli-records-help = يجب أن يتضمن الإدخال القياسي مصفوفة JSON واحدة من سجلات CSL-JSON. راجع ibis schema records
cli-id-help = يجب أن يكون ‎--id معرّف مرجع بصيغة JSON كما يعرضه ibis search --json.
cli-key-option-owner = ضع ‎--{ $flag } بعد المفتاح المعني.
cli-key-option-repeated = تكرّر ‎--{ $flag } للمفتاح «{ $key }».
cli-locator-unreadable = تعذّرت قراءة ‎--locator «{ $locator }». استخدم مثلًا «p. 12» أو «ch. 3» أو «12-14».
cli-method-unknown = لا توجد طريقة «{ $method }». اختر من: { $names }
cli-style-unknown = لا يوجد نمط «{ $style }». لعرض الأنماط: ibis styles
cli-verify-not-text = «{ $path }» ليس ملفًا نصيًا. لفحص مخطوط Word أو OpenDocument استخدم ibis check { $path }
cli-style-unknown-close = لا يوجد نمط «{ $style }». هل تقصد { $choices }؟ للمزيد: ibis styles { $style }
cli-locale-unknown = لا يوجد إعداد محلي «{ $locale }». لعرض القائمة: ibis styles --locales
cli-params-help = يجب أن يتضمن ‎--params معلمات { $method } بصيغة JSON. راجع ibis schema { $method }
cli-source-findings = ملاحظة: توجد تحذيرات لمكتبة أو تعذّر تحديثها. راجع ibis libraries{ $libraries }{ $json }
cli-keys-waiting = بانتظار المفاتيح، مفتاح في كل سطر. أنهِ بـ Ctrl-D.
cli-search-narrow = ملاحظة: تُعرض أول { $count } نتيجة. استخدم كلمات أدق
cli-file-name-invalid = تعذّر فتح { $path } لأن الاسم ليس نصًا صالحًا. غيّره.
cli-app-settings-timeout = انتهت مهلة قراءة إعدادات Ibis. حاول مجددًا أو { -cli-name-library }.
cli-chosen-library-unopened = تعذّر فتح المكتبة المختارة في { $app }: { $reason } أعد اختيارها هناك أو { -cli-name-library }.
cli-chosen-library-saved = المكتبة المختارة في { $app } تحتاج إلى مراجعة، وقد لا تكون هذه النتيجة محدّثة. { $reason }
cli-app-settings-missing = لم تُحدّد مكتبة ولا توجد إعدادات لتطبيق Ibis هنا. { -cli-name-library }.
cli-app-formats-unreadable = تعذّرت قراءة التنسيقات المختارة في { $app }: { $reason }. افتح { $app } لإصلاح الإعدادات.
cli-app-libraries-unreadable = تعذّرت قراءة المكتبات المختارة في { $app }: { $reason }. { $fix } أو { -cli-name-library }.
cli-app-library-unchosen = لم تُحدّد مكتبة في { $app } بعد. اختر واحدة هناك أو { -cli-name-library }.
cli-app-library-relative = مسار المكتبة المختارة في { $app } غير كامل. أعد اختيارها هناك أو { -cli-name-library }.
cli-app-settings-changed = تغيّرت الإعدادات أثناء الحفظ. حاول مجددًا
cli-app-settings-permission = لا يملك البرنامج إذن قراءة ملف إعداداته. اسمح له أو شغّله خارج بيئة العزل
cli-app-settings-file-missing = ملف الإعدادات مفقود
cli-app-settings-unreadable = تعذّرت قراءة ملف الإعدادات
cli-app-settings-invalid = ملف الإعدادات غير صالح
cli-app-settings-backup-unused = { $reason }، ولا يستخدم Ibis النسخة الاحتياطية هنا
cli-app-settings-update = حدّث أمر ibis هذا ليتوافق مع { $app }
cli-app-settings-repair = افتح { $app } لإصلاح الإعدادات
cli-app-settings-zotero-invalid = ملف الإعدادات غير صالح (مدخل مكتبة Zotero رقم { $position })
cli-app-settings-newer = كتب الإعدادات إصدار أحدث من Ibis (التنسيق { $version })
cli-settings-no-folder = لا يوجد مجلد لإعدادات التطبيقات على هذا الحاسوب (لم يُضبط HOME أو APPDATA).
cli-settings-action-needed = اختر export أو import. راجع ibis settings --help
cli-settings-backup-needed = حدّد ملف النسخة الاحتياطية المراد استعادته.
cli-settings-folder-timeout = انتهت مهلة استجابة مجلد الإعدادات. حاول مجددًا.
cli-settings-backup-made = نسخة احتياطية أنشأها Ibis { $version } على { $system }
cli-settings-unchanged = يحتوي { $app } بالفعل على إعدادات { $backup }. لم يتغيّر شيء.
cli-settings-would-restore = ستغيّر استعادة { $backup } إعدادات { $app }:
cli-settings-restored = استُعيدت { $backup } في { $app }:
cli-settings-library-not-found = ملاحظة: ملف المراجع في النسخة الاحتياطية غير موجود هنا. يُحفظ مساره ويعثر عليه Ibis عند توفره.
cli-settings-shortcut-kept = ملاحظة: لا تتضمن النسخة اختصار فتح لهذا النظام، لذا يبقى اختصار هذا الحاسوب.
cli-settings-repairs-settings = ملاحظة: ملف الإعدادات هنا تالف أو مفقود. تعيد الاستعادة كتابته وتُبقي الملف التالف بجانبه.
cli-settings-dry-run = لم يتغيّر شيء. أعد التشغيل دون ‎--dry-run للاستعادة.
cli-settings-replaced-backup = حُفظت الإعدادات السابقة في settings.json.bak.
cli-writing-style-unavailable = نمط الاستشهاد غير متاح. لعرض الأنماط: ibis styles
cli-writing-output-unavailable = الناتج غير متاح. لعرض المخرجات: ibis outputs
cli-writing-bibliography-needed = اختر ملف مراجع BibTeX أو BibLaTeX بامتداد ‎.bib.
cli-writing-folder-unavailable = المجلد الحالي غير متاح. حدّد المسار الكامل لملف المراجع.
cli-writing-action-needed = اختر list أو create أو rename أو update أو remove.
cli-writings-empty = لا مشاريع بعد. أنشئ مشروعًا باستخدام ibis projects create NAME --format pandoc
cli-writing-format-needed = اختر ‎--format أو ‎--style.
cli-writing-citation-unavailable = استشهاد المشروع غير متاح.
cli-no-library = لا توجد مكتبة مفتوحة. أضف ‎--file <library> أو ‎--zotero.
cli-search-no-match-terminal = لا مراجع مطابقة. جرّب بحثًا أقصر.
cli-search-no-match = لم يُعثر على مراجع.
cli-libraries-empty = لم تُحمّل مكتبات. افتح واحدة باستخدام ‎--file <library>.
cli-styles-no-match = لا نمط يطابق هذه الكلمات.
cli-share-not-in-list = أغفلت قائمة القراءة ما تعذّرت كتابته بهذا النمط: { $keys }
cli-share-not-in-bibtex = أُغفلت من References.bib المراجع بلا مفتاح صالح: { $keys }
cli-share-not-in-ris = تعذّر تصدير هذه المدخلات بأمان بصيغة RIS: { $keys }
cli-share-not-in-set = تستبعد مجموعة المراجع هذه المدخلات: { $keys }
cli-share-not-in-csv = أُغفلت من CSV هذه المدخلات التي تحتاج إلى نوع وعنوان: { $keys }
cli-share-without-pdf = تعذّرت إضافة أي مرفق داخل المكتبة لهذه المراجع: { $keys }
cli-share-files-left-out = استُبعدت مرفقات مفقودة أو خارج مجلدات المكتبة أو غير موجودة على هذا الحاسوب للمراجع: { $keys }
cli-export-bib-unchanged = { $path } محدّث بالفعل.
cli-export-bib-left-out = استُبعدت لغياب مفتاح صالح أو لتكراره: { $keys }
cli-outline-none = لا مرفقات لهذا المرجع.
cli-highlights-none = ليس لهذا المرجع تظليلات أو ملاحظات.
cli-highlights-more = المعروض { $shown } من { $total }. أعد التشغيل مع ‎--from { $next } للمزيد.
cli-outline-pages = نص، عدد الصفحات { $count }
cli-outline-printed-pages = نص، عدد الصفحات المرقّمة طباعةً { $count }
cli-outline-text = نص، عدد الصفحات مجهول
cli-outline-not-indexed = لا نص: لم يفهرسه Zotero بعد
cli-outline-no-file = لا نص: رابط بلا ملف
cli-outline-too-large = لا نص: يتجاوز حد القراءة في Ibis
cli-outline-not-yet = لا نص: لا يستطيع Ibis قراءة الملف بعد
cli-outline-missing = لا نص: لا ملف في الموضع المحدّد في المكتبة
cli-outline-not-local = لا نص: ليس ملفًا محليًا عاديًا، فقد يكون رابطًا أو ملفًا على الإنترنت فقط
cli-outline-cloud-only = لا نص: الملف متاح عبر الإنترنت فقط. نزّله هنا ثم حاول مجددًا
cli-outline-not-downloaded = لا نص: لم ينزّل Zotero الملف. افتحه مرة في Zotero ثم حاول مجددًا
cli-outline-not-pdf = لا نص: الملف ليس PDF
cli-outline-damaged = لا نص: ملف PDF تالف
cli-outline-locked = لا نص: يتطلب فتح PDF كلمة سر
cli-outline-timed-out = لا نص: انتهت مهلة قراءة PDF
cli-outline-outside-library = لا نص: الملف خارج مجلدات المكتبة. اسمح به في الإعدادات › المكتبات
cli-read-page = [صفحة الملف { $page }]
cli-read-printed-page = [صفحة الملف { $page }، الصفحة المطبوعة { $label }]
cli-read-more = مزيد من النص: { $command }
cli-find-in-none = لا مقطع يحتوي هذه الكلمات.
cli-find-in-more = أول { $count } مقطع. أضف كلمات لتضييق البحث.
cli-entry-no-original = لا مدخل BibTeX أصلي لهذا المرجع هنا. تحتفظ به مكتبات ‎.bib فقط دون Zotero وCSL-JSON وRIS وCSV. شغّل ibis cite KEY --format bibtex لإنشائه من الحقول، أو صدّره من مدير المراجع بصيغة مشروعك مع إبقاء مفتاحه.
cli-entry-changed = تغيّر ملف المكتبة أو تعذّرت قراءته. أعد تحميله وحاول مجددًا.
cli-entry-repeated = المفتاح مكرر في ملف المكتبة ولا يستطيع Ibis تحديد المدخل المطلوب.
cli-entry-dependency = يعتمد المدخل على crossref أو xdata أو ‎@string يتعذر إرفاقه. صدّره من مدير المراجع مع إبقاء المفتاح.
cli-library-refresh-failed = ملاحظة: تعذّر تحديث المكتبة. تُعرض آخر قراءة ناجحة
cli-library-not-watched = ملاحظة: لا تُرصد التغييرات تلقائيًا
cli-warning-unknown-field = تخطّى Ibis حقلًا غير معروف واحتفظ بالمرجع
cli-warning-unknown-type = نوع المدخل غير مدعوم فتخطّاه Ibis
cli-warning-duplicate-key = عدة مدخلات لها المفتاح أو المعرّف نفسه، فتُتخطّى كلها
cli-warning-syntax-entry = تعذّرت قراءة المدخل فتخطّاه Ibis
cli-warning-entry-too-large = المدخل أكبر من حد القراءة فتخطّاه Ibis
cli-warning-library-incomplete = تعذّر على Ibis قراءة المكتبة كاملة، وقد تنقص بعض المراجع
cli-warning-attachment-skipped = رابط مرفق غير صالح فتخطّاه Ibis
cli-warning-syntax = تعذّرت قراءة المدخل فتخطّاه Ibis
cli-warning-field = لم يكتمل تحويل حقل. راجع المدخل
cli-warning-work-limit = المكتبة أكبر من أن تُقرأ كاملة
cli-warning-invalid-attachment = رابط المرفق غير صالح
cli-warning-pdfs-not-kept = يحتوي المجلد على ملفات PDF لم يحفظها Ibis بعد. شغّل ibis sources keep --file FOLDER
cli-warning-cloud-directory = المكتبة في مجلد متزامن مع السحابة وقد تتأخر التغييرات
cli-warning-keys-unavailable = تعذّرت قراءة مفاتيح Better BibTeX فبقيت عناصر Zotero التي تفتقر إلى حقل مفتاح الاستشهاد بلا مفتاح
cli-warning-unknown = هناك ما يحتاج إلى مراجعة في المكتبة
cli-output-disk-full = القرص ممتلئ. تعذّرت كتابة الناتج. وفّر مساحة وحاول مجددًا.
cli-output-unwritten = تعذّرت كتابة الناتج. تحقق من وجهته وحاول مجددًا.
cli-file-busy = الكتابة جارية أو القراءة متعذّرة الآن. حاول بعد قليل.
cli-file-too-large = حجم الملف أكبر مما يستطيع Ibis قراءته أو هناك ملفات كثيرة مفتوحة في الوقت نفسه. قسّم المكتبة أو افتح ملفات أقل.
cli-file-missing = لا ملف في هذا المسار. تحقق من الكتابة أو حدّد المسار الكامل.
cli-file-is-folder = هذا مجلد. حدّد ملف المكتبة داخله.
cli-file-permission = البرنامج غير مخوّل بالقراءة. تحقق من الأذونات أو شغّله خارج بيئة العزل.
cli-zotero-unavailable = لم يُعثر على مكتبة Zotero محلية أو تعذّرت قراءتها. تأكد من تثبيت Zotero وفتحه مرة أو استخدم ‎--file.
cli-zotero-damaged = تعذّر تفسير البيانات. افتح Zotero مرة لإصلاح قاعدة البيانات.
cli-zotero-newer = كتبه إصدار أحدث من Zotero. حدّث Ibis.
cli-zotero-too-large = يتجاوز ما يقرؤه Ibis دفعة واحدة.
cli-key-empty = لا يمكن ترك مفتاح الاستشهاد فارغًا.
cli-styles-showing = المعروض { $shown } من { $total } نمط. للتضييق: ibis styles WORDS
cli-project-unreadable = تعذّرت قراءة { $name }: { $reason }.
cli-project-appended = أُضيفت مدخلات إلى { $name } عددها { $count }. رمز التراجع: { $undo }
cli-project-undone = استُعيد { $name } إلى حالته قبل الإضافة.
cli-project-damaged = تعذّرت قراءة { $name } بالكامل. تحقق من السطر { $lines }.
cli-warning-text-kept = تعذّر تحويل { $subject } بالكامل. يستخدم Ibis النص الأصلي
cli-warning-date = تعذّر تحويل { $subject } بالكامل. حُفظ المرجع، فتحقق من التاريخ قبل الاستشهاد
cli-warning-link = { $subject } خاص أو ليس عنوان ويب. تخطّاه Ibis
cli-warning-names = تعذّرت قراءة { $subject } كاملة. يستخدم Ibis الأسماء المقروءة
cli-warning-fields-kept = تعذّر تحويل { $subject } بالكامل. احتفظ Ibis بالمرجع وحقوله المقروءة
cli-warning-syntax-field = تعذّرت قراءة { $subject } فتخطّى Ibis المدخل
cli-warning-duplicate-key-named = تستخدم عدة مدخلات «{ $key }» مفتاحًا أو معرّفًا، فتُتخطّى كلها
cli-search-stale-at = ملاحظة: تعذّر تحديث { $name }. تُعرض نتائج { $time }
cli-search-stale = ملاحظة: تعذّر تحديث { $name }. تُعرض آخر قراءة ناجحة
cli-file-unopened = تعذّر فتح { $path }: { $reason }
cli-zotero-unreadable-profiles = تعذّرت قراءة مكتبة Zotero: { $reason } ملفات التعريف: { $profiles }.
cli-zotero-unreadable = تعذّرت قراءة مكتبة Zotero: { $reason }
cli-key-duplicate = تستخدم عدة مدخلات مفتاح الاستشهاد «{ $key }»{ $at } فتخطّاها Ibis كلها. أعطِ كل مدخل مفتاحًا فريدًا.
cli-key-damaged = تعذّرت قراءة المدخل «{ $key }»{ $at } فتخطّاه Ibis‏{ $reason }. أصلحه في مكتبتك.
cli-key-library-incomplete = لم يُعثر على «{ $key }»: { $reason }
cli-key-ambiguous = تستخدم عدة مراجع المفتاح «{ $key }». عيّن لكل منها مفتاحًا فريدًا في المكتبة.
cli-key-ambiguous-libraries = تستخدم مراجع مختلفة المفتاح «{ $key }» في المكتبات التالية: { $libraries }. افتح مكتبة الاستشهاد وحدها.
cli-key-without-library = تعذّر البحث عن «{ $key }» لعدم وجود مكتبة مفتوحة. أضف ‎--file <library> أو ‎--zotero.
cli-key-not-found-search = لا مرجع بالمفتاح «{ $key }». للعثور على المفتاح الصحيح: ibis search <words>
cli-key-too-long = مفتاح الاستشهاد «{ $key }…» طويل جدًا.
cli-project-unavailable = الملف مفقود أو لم يصل إلى هذا الحاسوب بعد
cli-project-not-file = ليس ملفًا
cli-project-too-large = يتجاوز الملف 64 MiB
cli-project-not-utf8 = الملف ليس نص UTF-8
cli-project-changing = الملف لا يزال يتغيّر
cli-project-not-bibtex = يجب أن يكون ملف المراجع بصيغة BibTeX أو BibLaTeX
cli-project-fields-differ = يختلف هذا المدخل عمّا في المكتبة
cli-project-case-differs = لا يختلف المفتاح إلا في حالة الأحرف
cli-project-alias = اسم بديل لمدخل آخر
cli-project-helper = يخص مدخل ‎@xdata لا يمكن الاستشهاد به
cli-project-commented = داخل ‎@comment ما زالت بعض الأدوات تقرؤه
cli-project-key-doubt = قد يشير المفتاح إلى مرجع آخر (السطر { $line }): { $reason }
cli-destination-paste = ملاحظة: يلصق Ibis في { $name }.
cli-destination-unsupported = ملاحظة: ينسخ Ibis هنا لأنه لا يدعم اللصق على هذا النظام بعد.
cli-destination-terminal = ملاحظة: ينسخ Ibis لـ { $name } لأن اللصق فيه يُنفّذ ككتابة.
cli-destination-remote = ملاحظة: ينسخ Ibis لـ { $name } لأن ضغطات المفاتيح تصل إلى نظام آخر.
cli-destination-shortcut = ملاحظة: ينسخ Ibis لـ { $name } لأن مفتاح اللصق يؤدي وظيفة أخرى.
cli-destination-copy = ملاحظة: ينسخ Ibis لـ { $name }.
cli-doctor-all-good = كل شيء سليم.
cli-doctor-one-finding = عنصر واحد للمراجعة.
cli-doctor-findings = عدد العناصر للمراجعة: { $count }.
cli-doctor-last-read = آخر قراءة ناجحة: { $age }.
cli-doctor-check-failed = فشل الفحص.
cli-search-shorthand = الاستشهاد: { $cited }، البحث: { $words }
cli-project-key-in = في { $name } (السطر { $line })
cli-project-key-missing = مفقود من { $name }
cli-project-key-unchecked = تعذّر فحص { $name }
cli-project-key-repeated = المفتاح مكرّر (الأسطر { $lines })
cli-check-summary = الاستشهادات المقروءة: { $citations }. المفاتيح: { $keys }. المشكلات: { $problems }.
cli-check-markers-pandoc = اقرأ علامات استشهاد Pandoc مثل ‎[@key, p. 12].
cli-check-markers-latex = اقرأ أوامر استشهاد LaTeX مثل ‎\cite.
cli-check-markers-typst = اقرأ علامات استشهاد Typst مثل ‎@key.
cli-check-incomplete = لم يُقرأ جزء من المخطوط فلم يجتز الفحص.
cli-check-document-unreadable = تعذّرت قراءة المخطوط: { $reason }.
cli-check-set-unreadable = تعذّرت قراءة مجموعة المراجع: { $reason }.
cli-check-file-missing = لا شيء في هذا المسار
cli-check-file-not-local = ليس ملفًا عاديًا على هذا الحاسوب
cli-check-file-timed-out = انتهت مهلة القراءة
cli-check-file-unsupported = يقرأ Ibis مخطوطات Markdown وQuarto وR Markdown وLaTeX وTypst وWord وOpenDocument ومجموعات المراجع بصيغة CSL-JSON
cli-check-file-too-large = الملف أكبر من حد القراءة
cli-check-file-not-text = الملف ليس نص UTF-8
cli-check-file-damaged = الملف غير صالح لنوعه
cli-check-file-unavailable = تعذّر بدء قارئ المستندات
cli-check-unclosed = يبدأ استشهاد هنا دون إغلاق فلم تُقرأ بقية الفقرة
cli-check-without-key = جزء من الاستشهاد بلا مفتاح
cli-check-two-keys = مفتاحان دون فاصل ; بينهما
cli-check-locator = ما بين القوسين المعقوفين ليس محدّد موضع
cli-check-scan = معرّف العنصر أو ملحقه في علامة Zotero Scan غير صالح
cli-check-too-long = توقفت القراءة هنا لكبر النص أو تعقيده
cli-check-missing = لا توجد مكتبة مفتوحة تحوي هذا المفتاح
cli-authorities-cases = السوابق القضائية
cli-authorities-statutes = القوانين
cli-authorities-other = مراجع قانونية أخرى
cli-authorities-rules = القواعد
cli-authorities-treatises = المؤلفات القانونية
cli-authorities-regulations = اللوائح
cli-authorities-constitution = الأحكام الدستورية
cli-authorities-passim = passim
cli-authorities-none = لم يُعثر على مراجع قانونية.
cli-authorities-untraced = السطر { $line }: لا يحدّد { $text } مرجعًا سابقًا بعينه. أضفه إلى الجدول يدويًا.
cli-authorities-untraced-paragraph = الفقرة { $line }: لا يحدّد { $text } مرجعًا سابقًا بعينه فبقي بلا علامة. أضفه إلى الجدول يدويًا.
cli-authorities-marked = حُفظت نسخة بمدخلات لجدول المراجع القانونية عددها { $marks } كما تكتبها ميزة «وضع علامة للاقتباس» في Word.
cli-authorities-marked-table = يقع الجدول عند ‎[table of authorities] في المذكرة. في Word حدّد الكل واضغط F9 لترقيم الصفحات.
cli-authorities-marked-insert = في Word ضع المؤشر في موضع الجدول واختر مراجع > إدراج جدول المراجع القانونية.
cli-authorities-not-word = لم تُكتب نسخة: حقول الجدول خاصة بـ Word، لذا يجب أن تكون المذكرة والنسخة بصيغة ‎.docx.
cli-authorities-already-marked = لم تُكتب نسخة: تحتوي المذكرة على مدخلات للجدول. حدّثه في Word.
cli-authorities-nothing-to-mark = لم تُكتب نسخة: لم يُعثر على مرجع قانوني لوضع علامة عليه.
cli-authorities-unreadable = لم تُكتب نسخة: تعذّرت إعادة قراءة المذكرة كما كتبها Word.
cli-authorities-same-file = لم تُكتب نسخة: يجب أن تكون النسخة ملفًا جديدًا غير المذكرة الأصلية.
cli-authorities-output-exists = لم تُكتب نسخة: الملف موجود. اختر اسمًا جديدًا.
cli-authorities-output-unwritable = لم تُكتب نسخة: تعذّرت الكتابة في المجلد.
cli-trials-none = لم يُعثر على أرقام تسجيل تجارب.
cli-trials-line = السطر { $places }
cli-trials-lines = الأسطر { $places }
cli-trials-paragraph = الفقرة { $places }
cli-trials-paragraphs = الفقرات { $places }
cli-trials-wrong-length = يتكون الرقم في هذا السجل من { $digits } خانات. تحقّق منه في السجل
cli-check-near = هل تقصد { $keys }؟
cli-check-candidate = ربما: { $work }
cli-check-add = لإضافة { $source } بالمفتاح المستشهد به: ibis bib add REFS.bib { $key }={ $source }
cli-check-ambiguous = عدة مراجع بهذا المفتاح
cli-check-duplicate = المفتاح مكرر مرتين في المكتبة فلا يستخدم Ibis أيًا منهما
cli-check-damaged = تعذّرت قراءة مدخل المكتبة
cli-check-cut-short = تعذّرت قراءة مكتبة كاملة لكبرها وقد يكون المفتاح فيها
cli-check-invalid = لا يستطيع Ibis البحث عن هذا المفتاح
cli-check-not-in-set = لا سجل لهذا المفتاح في مجموعة المراجع
cli-check-changed = تغيّر السجل بعد كتابة مجموعة المراجع
cli-check-twice-in-set = المفتاح مكرر مرتين في مجموعة المراجع
cli-check-uncompared = تعذّرت مقارنة السجل بمجموعة المراجع
cli-check-renamed = مفتاح قديم. مفتاح المرجع الآن في المكتبة هو { $current }
cli-set-saved = حُفظ في مجموعة المراجع: { $key }.
cli-set-forgotten = أُزيل { $key } من مجموعة المراجع.
cli-set-key-changed = يحتاج المفتاح { $key } في المجموعة إلى مراجعة. أزله قبل حفظ المرجع مجددًا.
cli-set-offer-mint = أضف { $key } إلى المجموعة باستخدام ibis reference-set SET_FILE --mint { $key }.
cli-set-offer-mint-item = يحتاج المرجع المستشهد به { $item } إلى مفتاح مشروع. مرّر معرّف العنصر من search --json إلى ibis reference-set SET_FILE --id ID_JSON.
cli-set-offer-forget = أزل { $key } باستخدام ibis reference-set SET_FILE --forget { $key }.
cli-check-cites-everything = يستشهد ‎\nocite{"{"}*{"}"} بقائمة المراجع كاملة. فُحصت المفاتيح المذكورة بالاسم فقط.
cli-check-quote-not-found = الاقتباس غير موجود في نص المرجع المستشهد به
cli-check-quote-on-other-page = الاقتباس ليس في الصفحة المذكورة، بل في { $pages }
cli-check-quote-page-unknown = الاقتباس موجود في المرجع لكن ترقيمه المطبوع مجهول فلم تُفحص الصفحة المذكورة
cli-check-quote-unchecked = لا يوجد في المرجع مرفق أمكن قراءة نصه
cli-check-quote-without-locator = الاقتباس بلا صفحة أو محدّد موضع آخر
cli-citation-language = ملاحظة: كُتب باللغة { $language }.
cli-library-stale-note = (آخر قراءة ناجحة، فشل التحديث)
cli-library-watch-note = (لا تُرصد التغييرات تلقائيًا)
cli-greeting = يعثر Ibis { $version } على المراجع ويستشهد بها في أي مكان.
cli-settings-key-unknown = لا يوجد إعداد باسم { $key } في Ibis. استخدم المفتاح الوارد في مساعدة الإعداد مثل row_year.
cli-settings-value-invalid = لا يمكن ضبط { $key } على { $value }. اختر قيمة متاحة مثل true أو false أو null.
cli-engine-stopped = توقّف محرك Ibis في الخلفية قبل الرد، لذا لا يُعرف هل اكتمل الأمر. تحقق من النتيجة ثم أعد تشغيله.
cli-bib-clean = لم يُعثر على مشكلات.
cli-bib-needs = يتطلب bib { $action } الخيار { $option }. راجع ibis bib --help
cli-bib-pattern-invalid = لا يدعم Ibis التعبير النمطي في ‎--find. ضع شرطة مائلة عكسية قبل رموز مثل ‎( [ . لمطابقتها حرفيًا.
cli-bib-preview = لم يُكتب شيء. أعد التشغيل مع ‎--yes لكتابة التغيير.
cli-bib-ask = هل تريد كتابة التغيير في { $name }؟ ‎[y/N]
cli-bib-not-written = لم يُكتب شيء.
cli-bib-applied = كُتب { $name }. للتراجع: ibis bib undo { $name } { $undo }
cli-bib-undone = عاد الملف إلى حالته قبل التغيير.
cli-bib-renamed = سيصبح { $key } هو { $new }.
cli-bib-renamed-cited = سيصبح { $key } هو { $new }. عدّل الاستشهادات في { $documents }.
cli-bib-file-renamed = سيتغيّر الملف { $from } إلى { $to }.
cli-bib-free-pdf = { $key }: حُفظ ملف PDF المجاني ({ $version }) من { $url } باسم { $to }.
cli-bib-not-saved = { $key }: تعذّر تنزيل ملف PDF المجاني. افتح رابط المرجع لحفظه بنفسك.
cli-bib-kept = يبقى المفتاح { $key } لأن مجموعة في كتلة ‎@comment تذكره.
cli-bib-duplicate = استُبعد { $key } لأن العمل موجود في الملف بالمفتاح { $existing }.
cli-bib-missing = ورد الاستشهاد بـ { $key } ولا مدخل له في الملف.
cli-bib-skipped = تعذّرت قراءة المدخل في السطر { $line } من { $name } فاستُبعد.
cli-bib-damaged-at = تعذّرت قراءة مدخل السطر { $line } فترك Ibis الملف كما هو. أصلحه وأعد تشغيل الأمر. يعرض ibis bib check كل المشكلات.
cli-feedback-link = افتح الصفحة للكتابة. لا يُملأ تلقائيًا إلا إصدار Ibis ونظامك، ولا يُرسل شيء قبل الإرسال.
    { $url }
cli-key-not-found = لا مرجع بالمفتاح «{ $key }»{ $choices }
    جرّب: { $command }{ $route }
cli-settings-exported = نُسخت إعدادات { $app } احتياطيًا إلى { $name }.
    تبقى أذونات اللصق ومواضع النوافذ على هذا الحاسوب.
cli-settings-restored-next = تبقى أذونات اللصق ومواضع النوافذ كما هي.
    يستخدم Ibis الإعدادات المستعادة عند فتحه مجددًا. أغلقه وأعد فتحه إذا كان يعمل.
cli-search-partial = لا مرجع يطابق كل الكلمات. أقرب النتائج:
    { $rows }
cli-folder-kept = { $folder }: حُفظ في ibis-references.bib ما يلي: { $kept ->
    [zero] لا ملفات PDF
    [one] ملف PDF واحد
    [two] ملفّا PDF
    [few] { $kept } ملفات PDF
    [many] { $kept } ملف PDF
   *[other] { $kept } ملف PDF
} (عدد الملفات التي تعذّر على Ibis قراءة تفاصيلها: { $unread }). لإعادة المحاولة لاحقًا: { $retry }
cli-search-keyless = { $plural ->
    [zero] ملاحظة: عدد النتائج بلا مفتاح استشهاد هو { $count }. راجع ibis search { $query }{ $libraries } --json
    [one] ملاحظة: عدد النتائج بلا مفتاح استشهاد هو { $count }. راجع ibis search { $query }{ $libraries } --json
    [two] ملاحظة: عدد النتائج بلا مفتاح استشهاد هو { $count }. راجع ibis search { $query }{ $libraries } --json
    [few] ملاحظة: عدد النتائج بلا مفتاح استشهاد هو { $count }. راجع ibis search { $query }{ $libraries } --json
    [many] ملاحظة: عدد النتائج بلا مفتاح استشهاد هو { $count }. راجع ibis search { $query }{ $libraries } --json
   *[other] ملاحظة: عدد النتائج بلا مفتاح استشهاد هو { $count }. راجع ibis search { $query }{ $libraries } --json
}
cli-search-more = { $plural ->
    [zero] ملاحظة: عدد النتائج الأولى المعروضة هو { $count }. للمزيد استخدم ‎--limit { $next }
    [one] ملاحظة: عدد النتائج الأولى المعروضة هو { $count }. للمزيد استخدم ‎--limit { $next }
    [two] ملاحظة: عدد النتائج الأولى المعروضة هو { $count }. للمزيد استخدم ‎--limit { $next }
    [few] ملاحظة: عدد النتائج الأولى المعروضة هو { $count }. للمزيد استخدم ‎--limit { $next }
    [many] ملاحظة: عدد النتائج الأولى المعروضة هو { $count }. للمزيد استخدم ‎--limit { $next }
   *[other] ملاحظة: عدد النتائج الأولى المعروضة هو { $count }. للمزيد استخدم ‎--limit { $next }
}
cli-writing-saved = { $action ->
    [create] أُنشئ المشروع { $name }.
    [rename] أُعيدت تسمية المشروع إلى { $name }.
    [remove] أُزيل المشروع { $name } وحُفظ ملف مراجعه.
   *[update] حُدّث المشروع { $name }.
}
cli-share-written = { $count ->
    [zero] حُفظت الملفات في { $path }. العدد: { $count }، الحجم: { $size }.
    [one] حُفظت الملفات في { $path }. العدد: { $count }، الحجم: { $size }.
    [two] حُفظت الملفات في { $path }. العدد: { $count }، الحجم: { $size }.
    [few] حُفظت الملفات في { $path }. العدد: { $count }، الحجم: { $size }.
    [many] حُفظت الملفات في { $path }. العدد: { $count }، الحجم: { $size }.
   *[other] حُفظت الملفات في { $path }. العدد: { $count }، الحجم: { $size }.
}
cli-share-preview = { $count ->
    [zero] عدد الملفات: { $count }، الحجم: { $size }. أضف ‎--to PATH لكتابة الحزمة.
    [one] عدد الملفات: { $count }، الحجم: { $size }. أضف ‎--to PATH لكتابة الحزمة.
    [two] عدد الملفات: { $count }، الحجم: { $size }. أضف ‎--to PATH لكتابة الحزمة.
    [few] عدد الملفات: { $count }، الحجم: { $size }. أضف ‎--to PATH لكتابة الحزمة.
    [many] عدد الملفات: { $count }، الحجم: { $size }. أضف ‎--to PATH لكتابة الحزمة.
   *[other] عدد الملفات: { $count }، الحجم: { $size }. أضف ‎--to PATH لكتابة الحزمة.
}
cli-export-bib-written = { $count ->
    [zero] حُفظت المدخلات في { $path }. العدد: { $count }.
    [one] حُفظت المدخلات في { $path }. العدد: { $count }.
    [two] حُفظت المدخلات في { $path }. العدد: { $count }.
    [few] حُفظت المدخلات في { $path }. العدد: { $count }.
    [many] حُفظت المدخلات في { $path }. العدد: { $count }.
   *[other] حُفظت المدخلات في { $path }. العدد: { $count }.
}


preview-window = معاينة
preview-open = افتح المعاينة
open-preview = افتح المعاينة
preview-open-window = افتح المعاينة
preview-recent = افتح المعاينة…
preview-contents = جدول المحتويات
preview-pages = الصفحات
preview-sidebar = إظهار الشريط الجانبي أو إخفاؤه
preview-back = رجوع
preview-forward = تقدّم
preview-find = بحث
preview-matches = النتائج
preview-previous-match = النتيجة السابقة
preview-next-match = النتيجة التالية
preview-previous-page = الصفحة السابقة
preview-next-page = الصفحة التالية
preview-find-count = { $index } من { $count }
preview-match-count = { $index } من { $count }
preview-no-matches = لا توجد نتائج
preview-no-text = هذه الصفحة صورة بلا نص
preview-page-text = نص الصفحة
preview-fit-width = ملاءمة العرض
preview-actual-size = الحجم الفعلي
preview-zoom-in = تكبير
preview-zoom-out = تصغير
preview-zoom-reset = إعادة ضبط التكبير
preview-go-to-page = انتقل إلى صفحة
preview-link = ربط بمرجع
preview-link-search = ابحث في المراجع
preview-link-create = إنشاء مرجع جديد في Ibis من «{ $title }»
preview-link-confirm = ربط
preview-link-create-confirm = إنشاء وربط
preview-link-cancel = إلغاء
preview-link-empty = لا توجد مراجع مطابقة
preview-link-missing = كان ملف PDF هذا مرتبطًا بمرجع «{ $title }» الذي لم يعد Ibis يعثر عليه.
preview-link-changed = كان ملف PDF هذا مرتبطًا بمرجع «{ $title }» الذي تغيّرت بياناته.
preview-link-unavailable = المكتبة المحددة غير متاحة. لا يزال بإمكانك استخدام المراجع المحفوظة في Ibis.
preview-link-id = المعرّف مطابق
preview-link-title = العنوان مطابق
preview-link-local = مكتبة Ibis
preview-cite = استشهد
preview-cite-page = استشهد بهذه الصفحة
preview-cite-through-page = استشهد حتى هذه الصفحة
preview-cite-selection = استشهد بالتحديد
preview-copy-selection = نسخ
preview-copy = نسخ
preview-copy-with-citation = انسخ مع الاستشهاد
preview-review-scan = مراجعة النص المتعرّف عليه
preview-highlight = حفظ التمييز
preview-note = ملاحظة (اختيارية)
preview-passages = المقتطفات
preview-export-passages = تصدير المقتطفات…
preview-empty-passages = لا توجد مقتطفات محفوظة لهذه النسخة من ملف PDF
preview-recognized = نص متعرّف عليه
preview-error-print = تعذّرت طباعة ملف PDF هذا
preview-error-scan = تعذّر التعرّف على النص في هذه الصفحة
preview-share = مشاركة
preview-open-in = افتح في…
preview-open-original = افتح في…
preview-open-zotero = افتح في Zotero
preview-save-as = احفظ باسم…
preview-try-again = حاول مجددًا
preview-retry = حاول مجددًا
preview-loading = جارٍ فتح ملف PDF…
preview-page-loading = جارٍ رسم الصفحة…
preview-page-failed = تعذّر رسم هذه الصفحة
preview-page-thumbnail = صورة مصغّرة للصفحة
preview-print = طباعة…
preview-print-page = ما الرقم المطبوع على الصفحة { $page } من ملف PDF؟
preview-enter-printed-page = ما الرقم المطبوع على الصفحة { $page } من ملف PDF؟
preview-use-printed-page = استخدم للصفحات المجاورة
preview-use-page = استخدم للصفحات المجاورة
preview-page-indicator = ص. { $label } · صفحة PDF رقم { $page } من { $count }
preview-page-unknown = صفحة PDF رقم { $page } من { $count } · بلا رقم مطبوع
preview-page-not-citable = يتكوّن رقم الصفحة من 16 حرفًا أو رقمًا أو شرطة أو نقطة على الأكثر، مثل 12 أو xii أو A-3.
preview-page-uncitable = صفحة PDF رقم { $page } من { $count } · «{ $label }» · بلا رقم مطبوع
preview-page-duplicate = { " · " }أيضًا في صفحة PDF رقم { $page }
preview-page-pdf-label = من تسميات صفحات PDF
preview-page-confirmed-label = من رقم صفحة مطبوع أكّدته
preview-error-no-pdf = لا يوجد ملف PDF لهذا المرجع
preview-error-missing = تعذّر العثور على ملف PDF هذا
preview-error-cloud = ملف PDF هذا غير موجود على هذا الحاسوب
preview-error-password = ملف PDF هذا محمي بكلمة سر
preview-error-damaged = ملف PDF هذا تالف
preview-error-large = ملف PDF هذا أكبر من أن يُفتح في Ibis
preview-error-slow = استغرق فتح ملف PDF هذا وقتًا طويلًا جدًا
preview-error-unavailable = تعذّر على Ibis فتح ملف PDF هذا
preview-error-page = تعذّر رسم هذه الصفحة
preview-error-image = جزء من هذه الصفحة أكبر من أن يُرسم
preview-inferred = مستنتج
preview-choose-file = اختر ملف PDF…
preview-copied = تم النسخ
preview-no-printed-page = لا توجد صفحة تحمل الرقم المطبوع { $page } في ملف PDF هذا
preview-go-to-pdf-page = انتقل إلى الصفحة { $page } من ملف PDF
preview-shortcuts = في المعاينة
preview-zoom = التكبير والتصغير
preview-pdf-page = صفحة PDF رقم { $page }
preview-printed-not-found = لا توجد صفحة تحمل الرقم المطبوع { $page } في ملف PDF هذا

home-my-library = مكتبتي
home-local-save = حفظ
home-local-edit = عدّل المرجع
home-local-title = العنوان
home-local-author = المؤلف
home-local-year = السنة
home-local-notes = الملاحظات
home-local-cite = انسخ الاستشهاد
home-local-trash = سلة المحذوفات
home-local-move-to-trash = انقل إلى سلة المحذوفات
home-local-restore = استعد المرجع
home-local-collections = المجموعات
home-local-new-collection = مجموعة جديدة
home-local-add-to-collection = أضف إلى مجموعة
home-local-saved-searches = عمليات البحث المحفوظة
home-local-save-search = احفظ البحث
home-local-name = الاسم
home-local-all = الكل
home-local-filter = تصفية
home-local-sort = الفرز
home-local-date-added = تاريخ الإضافة
home-local-relevance = الصلة بالبحث
home-local-with-pdf = مع ملف PDF
home-local-without-pdf = بدون ملف PDF
home-local-import = استورد ملفات…
home-local-back = رجوع
home-local-ready = مكتبتك جاهزة
home-local-trash-empty = سلة المحذوفات فارغة
home-local-no-matches = لا توجد مراجع مطابقة
home-local-unavailable-filter = يستخدم هذا البحث المحفوظ مجموعة غير متاحة.
home-local-clear-filters = مسح عوامل التصفية
home-local-select-all = تحديد الكل (حتى ١٠٠٠)
home-local-remove-from-collection = إزالة من المجموعة
home-local-rename-collection = إعادة تسمية المجموعة
home-local-delete-collection = حذف المجموعة
home-local-delete-permanently = حذف نهائي
home-local-confirm-delete = هل تريد حذف المراجع المحددة نهائيًا؟ لا يمكن التراجع عن هذا الإجراء.
home-local-apply-venue = تغيير المنشور
home-local-changed = التغييرات المطبّقة: { $count }
home-local-pdf = PDF

collection-preview = معاينة المجموعة في { $library }
collection-preview-help = تحقّق من المراجع المستشهد بها الموجودة في { $library } قبل إنشاء المجموعة.
collection-create = إنشاء مجموعة في { $library }
collection-create-help = أضِف المراجع المدرجة إلى مجموعة جديدة في { $library }. تبقى المجموعات الحالية كما هي.
collection-review = راجِع «{ $name }» في { $library }.
collection-existing = توجد مجموعة باسم «{ $name }» في { $library }. لم تُضَف أي مراجع.
collection-empty = تعذّرت إضافة أي مرجع مستشهد به إلى «{ $name }» في { $library }.
collection-saved = أُنشئت «{ $name }» في { $library }.
collection-partial = «{ $name }» موجودة في { $library }. راجِع المراجع في Zotero، فلم تتأكد إضافة بعضها.
collection-unknown = ابحث عن «{ $name }» في { $library } في Zotero. تعذّر على Ibis تأكيد إنشائها.
collection-receipt = المجموعة { $key } · تأكدت إضافة { $added } من { $total }
collection-members = المراجع المحددة · { $keys }
collection-duplicates = الاستشهادات المكررة، احتُسبت مرة واحدة · { $keys }
collection-unresolved = استشهادات تعذّر تحديد مراجعها فتجاوزناها · { $keys }
cli-set-path = مجموعة CSL-JSON للمشروع أو مخطوطة عند استخدام ‎--collection
cli-set-collection = عاين مجموعة باسم المخطوطة في المكتبة التي يعرضها أمر ibis libraries
cli-set-confirm = أنشئ المجموعة باستخدام رمز المعاينة

settings-welcome-try-citation = تجربة استشهاد
settings-welcome-connect = ربط مصدر…
settings-welcome-library-button = الانتقال إلى المكتبة
settings-sync = المزامنة
settings-matching = الإعدادات المطابقة لعبارة «{ $value }»
settings-clear-query = مسح البحث
shortcuts-configure = إعداد الاختصار…
home-review-next = راجع التالي
home-previous-evidence = الدليل السابق
home-next-evidence = الدليل التالي
home-recheck = أعد الفحص
home-cited-all = كل المراجع المُستشهد بها

record-journal = مقالة في دورية
record-conference = ورقة مؤتمر
record-web = صفحة ويب
record-other = أخرى
record-date = التاريخ
record-publisher = الناشر
record-isbn = ISBN
record-url = URL
record-abstract = الملخص
record-editor = المحرر
record-translator = المترجم
record-people = الأشخاص
record-person = شخص
record-organization = مؤسسة
record-role = الدور
record-family = اسم العائلة
record-given = الاسم الأول
record-longer = الملاحظات والملخص
record-add-person = إضافة شخص
record-up = نقل لأعلى
record-down = نقل لأسفل
record-save = حفظ التغييرات
record-aliases = مفاتيح الاستشهاد السابقة
record-kept = يحتفظ Ibis أيضًا بهذه الحقول دون تغيير. { $fields }
record-empty-name = أدخل اسمًا أو أزل هذا الصف.
record-empty-title = أدخل عنوانًا.
record-invalid-date = أدخل سنة أو تاريخًا مثل 2026-05 أو 2026-05-21 أو نصًا مثل «قيد النشر».
record-invalid-doi = أدخل معرّف DOI كاملًا مثل 10.1234/river.
record-invalid-key = أدخل مفتاح استشهاد صالحًا.
record-duplicate-key = يستخدم مرجع آخر هذا المفتاح. اختر مفتاحًا مختلفًا.
record-length = اختصر النص وأزل أي محارف فارغة.
