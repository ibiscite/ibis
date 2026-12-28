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
reason-unknown-style = النمط الذي اخترته مفقود. أضف ملف .csl الخاص به في الإعدادات › الاستشهاد أو اختر نمطًا آخر.
reason-unknown-output = لا يوجد ناتج بهذا المعرّف.
reason-unknown-locale = لغة الاستشهاد هذه غير متاحة.
reason-duplicate-key = تعطي المكتبة مفتاح الاستشهاد هذا لأكثر من مدخل، لذا يتخطاها Ibis كلها. أعطِ كل مدخل مفتاحه الخاص.
reason-damaged-entry = في المكتبة مدخل بمفتاح الاستشهاد هذا، لكن تعذّر على Ibis قراءته، لذا يتخطاه.
    .app = أصلح المدخل في مكتبتك.
reason-ambiguous-key = تستخدم عدة مراجع مفتاح الاستشهاد هذا.
    .app = أعطِ كل واحد منها مفتاحه الخاص في مكتبتك.
reason-missing-key = لا مفتاح استشهاد لهذا المرجع.
    .app = اختر نمط استشهاد.
reason-reference-gone = لم يعد هذا المرجع في مكتبتك.
    .app = أضفه مجددًا للاستشهاد به.
reason-missing-file = نُقل ملف المكتبة أو أُعيدت تسميته أو أُزيل.
    .app = حدّد موقع ملف المكتبة.
reason-file-read-timeout = لم تكتمل قراءة ملف المكتبة في الوقت المحدد.
reason-online-only-file = الملف متاح عبر الإنترنت فقط.
    .app = نزّله إلى هذا الحاسوب، ثم حاول مجددًا.
reason-file-changing = ما زال ملف المكتبة قيد الحفظ.
    .app = حاول مجددًا بعد حفظه.
reason-pdf-changed = تغيّر ملف PDF منذ فتحته، لذا لم يحفظ Ibis شيئًا ولم ينسخ شيئًا. أغلقه ثم افتحه من جديد.
reason-project-name = يحمل مشروع آخر هذا الاسم، أو أن الاسم فارغ أو طويل جدًا. اختر اسمًا آخر.
reason-file-permission = لا يُسمح لـ Ibis بفتح ملف المكتبة.
    .app = تحقّق من أذونات الملف، ثم حاول مجددًا.
reason-link-refused = لا يستطيع Ibis استخدام ما يؤدي إليه هذا الرابط.
    .app = اختر الملف نفسه.
reason-app-missing = لم يُعثر على تطبيق Ibis.
reason-not-ibis = البرنامج المحدد كتطبيق Ibis ليس Ibis.
reason-no-answer = بدأ تطبيق Ibis لكنه لم يُجب.
reason-not-taken = لم يُدرج. لم يستجب التطبيق.
reason-online-actions-off = الإجراءات عبر الإنترنت معطّلة. فعّلها في الإعدادات › { settings-libraries }.
reason-online-service-off = الخدمة عبر الإنترنت التي يحتاجها هذا معطّلة. فعّلها في الإعدادات › { settings-libraries } › { settings-online-services }.
reason-lab-catalogue-missing = اضبط فهرس المختبر أولًا. استخدم الأمر ibis settings set lab_catalogue في الطرفية مع كائن JSON يتضمن name وstandard وaddress.
reason-unpaywall-email-missing = يحتاج Unpaywall إلى عنوان بريدك الإلكتروني. أضفه في الإعدادات › { settings-libraries } › { settings-online-services }.
reason-online-service = تعذّر على الخدمة عبر الإنترنت الإجابة. حاول مجددًا لاحقًا.
reason-online-offline = تعذّر على Ibis الوصول إلى الإنترنت. تحقّق من اتصالك، ثم حاول مجددًا.
reason-online-limited = طلبت الخدمة عبر الإنترنت من Ibis الإبطاء. انتظر دقيقة، ثم حاول مجددًا.
reason-online-doi-registry = لا يدعم Ibis جهة تسجيل معرّف DOI هذا. جرّب البحث بالعنوان.
reason-online-not-found = تعذّر على Ibis العثور على مرجع لهذا البحث.
reason-online-input = أدخل رابطًا عامًا، أو معرّفًا أو استشهادًا قانونيًا مدعومًا، أو عنوانًا، أو عبارة بحث، أو مرجعًا واحدًا بصيغة BibTeX أو RIS أو CSL-JSON.
reason-online-path = يبدو هذا كمسار ملف، ولا يرسل Ibis أي مسار عبر الإنترنت أبدًا. إن كان عنوانًا، فاكتبه من دون شرطات مائلة.
reason-online-pdf = تعذّر على Ibis قراءة ملف PDF المحلي هذا. تحقّق من أنه منزَّل ويمكن فتحه.
reason-online-zotero = تعذّر على Zotero حفظ المرجع. افتح Zotero وحاول مجددًا.
reason-ai-adding-disabled = إضافة المراجع معطّلة لتطبيق الذكاء الاصطناعي هذا في إعدادات Ibis.
reason-addition-duplicate = يوجد مرجع مطابق في المكتبة بالفعل أو ينتظر التأكيد.
reason-addition-changed = تغيّر المرجع أو المكتبة قبل أن يُنهي Ibis.
reason-zotero-add-authorization = لا يملك Ibis إذنًا لإضافة مراجع إلى Zotero. افتح Zotero 10 وحاول مجددًا واختر «السماح دائمًا».
reason-online-bib = تعذّر على Ibis تغيير ملف BibTeX ذلك. اختر ملف ‎.bib قابلًا للكتابة وتحقّق من أن المدخل لم يتغيّر.
reason-settings-read-timeout = انتهت مهلة قراءة إعدادات مكتبة تطبيق Ibis.
reason-shortcuts-permission = هذه المكتبة أو هذا المرجع غير متاح للاختصارات. في Ibis، انتقل إلى الإعدادات › { settings-libraries } وفعّل الاختصارات للمكتبة.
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
reason-page-images-unavailable = لا يستطيع Ibis رسم صفحات PDF هنا. على Mac أو Windows، ثبّت تطبيق Ibis. وعلى Linux، ثبّت Poppler.
reason-destination-exists = يوجد شيء بهذا الاسم هناك بالفعل. اختر اسمًا أو مكانًا آخر؛ لا يستبدله Ibis أبدًا.
reason-destination-changed = غيّر أحدهم هذا الملف أو كتبه إصدار أقدم من Ibis، فتركه Ibis كما هو. انقله أو اختر اسمًا آخر.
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
refusal-folder-changed = تغيّر مجلد PDF أو قائمة مراجعه أثناء حفظ Ibis لملفات PDF. شغّل الأمر مجددًا.
refusal-key-taken = يستخدم مدخل آخر مفتاح الاستشهاد هذا الآن؛ لم يُكتب شيء.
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
refusal-not-put-back = لم يتغيّر ملف المكتبة، لكن ملفات PDF هذه لم تعد تحمل الأسماء التي يستخدمها: { $files }
    .app = أغلق أي تطبيق يفتحها ثم شغّل Ibis من جديد، أو أعد تسميتها بنفسك.
refusal-not-downloaded = تعذّر تنزيل أيٍّ من ملفات PDF المجانية؛ لم يتغيّر شيء.
    .app = قد تعرض المواقع ملف PDF في صفحتها فقط. افتح رابط المرجع لتحفظه بنفسك.
refusal-adding-disabled = { reason-ai-adding-disabled }
refusal-zotero-authorization = { reason-zotero-add-authorization }
refusal-zotero-write = { reason-online-zotero }
refusal-lookup-off = الإجراءات عبر الإنترنت معطّلة، لذا لا يستطيع Ibis البحث عن هذا المعرّف.
    .app = فعّل الإجراءات عبر الإنترنت في الإعدادات › { settings-libraries }، أو قدّم عنوانًا.
refusal-lookup-not-found = لا يطابق أي سجل فهرسة هذا المعرّف.
refusal-lookup-unavailable = { reason-online-service }
refusal-zotero-read-only = مجموعة Zotero هذه للقراءة فقط بالنسبة لك. اختر «مكتبتي» أو مجموعة يمكنك تعديلها.
refusal-link-moved = نُقل الملف الذي اخترته أو أصبح خلف رابط، لذا لم يُكتب شيء.
    .app = اختر الملف مجددًا. إن كان لمشروع، فافعل ذلك في الإعدادات › { settings-projects }.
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

## Shortcuts and Siri

intent-authors = المؤلفون
intent-year = السنة
intent-phrase-open = افتح منتقي { $applicationName }
intent-phrase-search = ابحث في مراجع { $applicationName }

## The picker

picker-attachment-read = اقرأ
picker-reading-title = عرض القراءة
picker-reading-text-only = النص فقط. افتح الملف الأصلي للاطّلاع على التنسيق والصور وأي محتوى لم يظهر هنا.
picker-reading-position = الجزء { $part } من { $count }
picker-reading-previous = الجزء السابق
picker-reading-next = الجزء التالي
picker-reading-open = افتح الملف الأصلي
picker-reading-changed = نُقل هذا الملف أو تغيّر. اختره مجددًا من المرفقات.
picker-reading-empty = لم يجد Ibis نصًا في هذا الملف.
picker-reading-too-large = هذا الملف كبير جدًا ولا يمكن قراءته هنا.
picker-reading-unavailable = تعذّر على Ibis قراءة نص هذا الملف.
picker-search-label = ابحث في المراجع
picker-first-return = اضغط على Return للاستشهاد أو Shift+Return لإضافة مرجع آخر
picker-first-enter = اضغط على Enter للاستشهاد أو Shift+Enter لإضافة مرجع آخر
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
picker-cited-heading = الاستشهادات في هذا المستند
picker-cited-now = الآن
picker-cited-works =
    { $count ->
        [zero] { $title }
        [one] { $title }، ومرجع آخر
        [two] { $title }، ومرجعان آخران
        [few] { $title }، و{ $count } مراجع أخرى
        [many] { $title }، و{ $count } مرجعًا آخر
       *[other] { $title }، و{ $count } مرجعًا آخر
    }
picker-cited-minutes =
    { $count ->
        [zero] الآن
        [one] قبل دقيقة
        [two] قبل دقيقتين
        [few] قبل { $count } دقائق
        [many] قبل { $count } دقيقة
       *[other] قبل { $count } دقيقة
    }
picker-cited-hours =
    { $count ->
        [zero] قبل أقل من ساعة
        [one] قبل ساعة
        [two] قبل ساعتين
        [few] قبل { $count } ساعات
        [many] قبل { $count } ساعة
       *[other] قبل { $count } ساعة
    }
picker-cited-days =
    { $count ->
        [zero] اليوم
        [one] قبل يوم
        [two] قبل يومين
        [few] قبل { $count } أيام
        [many] قبل { $count } يومًا
       *[other] قبل { $count } يومًا
    }
picker-best-matches = أفضل التطابقات
picker-closest-matches = أقرب التطابقات
picker-references = المراجع
picker-undo = تراجع
picker-native-open = افتح Ibis
picker-native-quit = أنهِ Ibis
picker-native-panel = Ibis، منتقي الاستشهادات

picker-native-settings-paste-access = إذن اللصق
picker-native-settings-give-back = استعد الحافظة بعد اللصق
picker-native-settings-give-back-description = بعد ثانية من اللصق، يعيد Ibis ما كنت قد نسخته{ $platform ->
        [macos] ، حين يسمح macOS لـ Ibis بقراءة الحافظة دون أن يسأل.
       *[other] .
    } لا تُعاد كلمات المرور، ولا ما يعدّه تطبيقٌ نسخًا خاصًا، ولا النص المنسوخ داخل Ibis. قد يحصل تطبيقٌ بطيء في قراءة اللصق على نسختك السابقة بدلًا منه.
picker-native-settings-give-back-words = الحافظة استعادة سابق السجل مدير clipboard restore
picker-native-settings-library-description = اختر المكتبة التي يبحث فيها Ibis.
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
picker-open-zotero = افتح Zotero
picker-apply = طبّق
picker-tip-page = في المرة القادمة، اضغط { $key } لتعديل الصفحة.
picker-tip-add = في المرة القادمة، اضغط { $key } لإضافة مرجع.
picker-tip-actions = في المرة القادمة، اضغط { $key } لفتح { -commands-name }.
picker-tip-card-commands = اكتب ما تريد فعله، مثل «الإعدادات». تظهر الأوامر أسفل مراجعك.
picker-tip-card-peek = تعرض «نظرة» تفاصيل المرجع وملف PDF بجانب المنتقي.
picker-tip-card-details = انقر الاستشهاد لإضافة صفحة أو كلمات حوله.
picker-tip-card-lookup = الصق DOI أو رابطًا لإضافة مرجع ليس لديك.
picker-tip-card-drag = اسحب المنقار بجانب الاستشهاد إلى مستندك.
picker-tip-card-bibliography = «انسخ قائمة المراجع» في الأوامر تنسخ قائمة المراجع.
picker-tip-card-verify = «{ verify-command }» تفحص الاستشهادات المنسوخة مقابل مكتبتك.
picker-tip-card-fields = اكتب a:Vale أو y:2021 للبحث عن مؤلف واحد أو سنة واحدة.
picker-key-formats = تنسيقات المفاتيح
picker-formatted-styles = أنماط الاستشهاد
picker-format-active-project = المشروع · { $name }
picker-share-formats = شارك المراجع
picker-formats-more = المزيد
picker-format-remembered = محفوظ لـ { $app }.
picker-format-suggested = مقترح لـ { $app }.
picker-format-held = يُطبَّق { $format } على هذا اللصق فقط.
picker-pick-heading-default = التنسيق الافتراضي
picker-citation-details = تفاصيل الاستشهاد
picker-details = التفاصيل
picker-dismiss = تجاهل
picker-details-add = أضف مرجعًا
picker-search-results = نتائج البحث
picker-results = النتائج
picker-native-read-date = قُرئ في { $date }
picker-add-named = أضف { $name } إلى الاستشهاد
picker-remove-named = أزل { $name } من الاستشهاد
picker-pasted-list = القائمة الملصقة
picker-bar-send = أرسل إلى المحرر
picker-bar-several =
    { $count ->
        [zero] { $action }: لا مراجع
        [one] { $action }: مرجع واحد
        [two] { $action }: مرجعان
        [few] { $action }: { $count } مراجع
        [many] { $action }: { $count } مرجعًا
       *[other] { $action }: { $count } مرجع
    }
picker-closest-match = أقرب تطابق
picker-clue = «{ $clue }»
picker-clue-list = { $before }، { $clue }
picker-clues-matched = يطابق { $clues }
picker-clues-missing = لا يتضمن { $clues }
picker-spelling-match = تطابق إملائي
picker-no-matches = لا مراجع مطابقة
picker-no-matches-for = لا تطابقات لـ «{ $query }»
picker-no-matches-in-library = لا توجد نتائج مطابقة في «{ $name }». ابحث على الإنترنت أو جرّب كلمات أقل.
picker-no-matches-sends = لا توجد نتائج مطابقة في «{ $name }». { picker-online-sends }
picker-use-style-order = استخدام ترتيب النمط
picker-keep-my-order = حافظ على ترتيبي
picker-keep-open = أبقِ النافذة مفتوحة
picker-change-format = غيّر التنسيق…
picker-library-region = المكتبة
picker-reload-library = أعد تحميل المكتبة
picker-try-again = حاول مجددًا
picker-choose-library-menu = اختر مكتبة…
picker-format-label = تنسيق الاستشهاد
picker-group-library = المجموعة { $id }
# Names inside these sentences arrive isolated (⁨…⁩), so a right-to-left name keeps its place.
picker-project-undo = تراجع عن إلحاق قائمة المراجع لـ { $project }
picker-project-undone = استُعيدت قائمة المراجع لـ { $project }.
picker-project-missing =
    { $count ->
        [zero] لم يُضف «{ $title }» بعد إلى قائمة المراجع لـ { $project }.
        [one] لم يُضف بعد «{ $title }» ومرجع آخر إلى قائمة المراجع لـ { $project }.
        [two] لم يُضف بعد «{ $title }» ومرجعان آخران إلى قائمة المراجع لـ { $project }.
        [few] لم يُضف بعد «{ $title }» و{ $count } مراجع أخرى إلى قائمة المراجع لـ { $project }.
        [many] لم يُضف بعد «{ $title }» و{ $count } مرجعًا آخر إلى قائمة المراجع لـ { $project }.
       *[other] لم يُضف بعد «{ $title }» و{ $count } مرجع آخر إلى قائمة المراجع لـ { $project }.
    }
picker-project-unconfirmed =
    { $count ->
        [zero] تعذّر على Ibis التأكد من وصول الاستشهاد، لذلك لم يُضف «{ $title }» إلى قائمة المراجع لـ { $project }.
        [one] تعذّر على Ibis التأكد من وصول الاستشهاد، لذلك لم يُضف «{ $title }» ومرجع آخر إلى قائمة المراجع لـ { $project }.
        [two] تعذّر على Ibis التأكد من وصول الاستشهاد، لذلك لم يُضف «{ $title }» ومرجعان آخران إلى قائمة المراجع لـ { $project }.
        [few] تعذّر على Ibis التأكد من وصول الاستشهاد، لذلك لم يُضف «{ $title }» و{ $count } مراجع أخرى إلى قائمة المراجع لـ { $project }.
        [many] تعذّر على Ibis التأكد من وصول الاستشهاد، لذلك لم يُضف «{ $title }» و{ $count } مرجعًا آخر إلى قائمة المراجع لـ { $project }.
       *[other] تعذّر على Ibis التأكد من وصول الاستشهاد، لذلك لم يُضف «{ $title }» و{ $count } مرجع آخر إلى قائمة المراجع لـ { $project }.
    }
picker-project-added =
    { $count ->
        [zero] أُضيف «{ $title }» إلى قائمة المراجع لـ { $project }.
        [one] أُضيف «{ $title }» ومرجع آخر إلى قائمة المراجع لـ { $project }.
        [two] أُضيف «{ $title }» ومرجعان آخران إلى قائمة المراجع لـ { $project }.
        [few] أُضيف «{ $title }» و{ $count } مراجع أخرى إلى قائمة المراجع لـ { $project }.
        [many] أُضيف «{ $title }» و{ $count } مرجعًا آخر إلى قائمة المراجع لـ { $project }.
       *[other] أُضيف «{ $title }» و{ $count } مرجع آخر إلى قائمة المراجع لـ { $project }.
    }
picker-project-clash = في { $file }، قائمة المراجع لـ { $project }، يشير { $key } في نصك الآن إلى «{ $other }» وليس إلى «{ $title }». لم يُضف شيء. امنح «{ $title }» مفتاح استشهاد آخر، ثم استبدل الاستشهاد الموجود في نصك.
picker-project-unreadable = تتعذّر على Ibis قراءة { $file }. تحقّق من أنه ما زال في مكانه وقابلًا للقراءة.
picker-project-unwritable = تعذّرت على Ibis الكتابة في { $file }. تحقّق من أن الملف قابل للكتابة وأن في القرص مساحة حرة.
picker-project-moved =
    { $count ->
        [zero] لم يعد { $project } يستخدم قائمة المراجع التي كانت له عندما استشهدت بـ «{ $title }»، لذلك لم يُضف.
        [one] لم يعد { $project } يستخدم قائمة المراجع التي كانت له عندما استشهدت بـ «{ $title }» ومرجع آخر، لذلك لم يُضافا.
        [two] لم يعد { $project } يستخدم قائمة المراجع التي كانت له عندما استشهدت بـ «{ $title }» ومرجعين آخرين، لذلك لم تُضف.
        [few] لم يعد { $project } يستخدم قائمة المراجع التي كانت له عندما استشهدت بـ «{ $title }» و{ $count } مراجع أخرى، لذلك لم تُضف.
        [many] لم يعد { $project } يستخدم قائمة المراجع التي كانت له عندما استشهدت بـ «{ $title }» و{ $count } مرجعًا آخر، لذلك لم تُضف.
       *[other] لم يعد { $project } يستخدم قائمة المراجع التي كانت له عندما استشهدت بـ «{ $title }» و{ $count } مرجع آخر، لذلك لم تُضف.
    }
picker-editor-waiting = يُستشهد لمحررك بتنسيق { $format }. يلغي Esc.
picker-delivery-editor = المحرر
picker-open-library = افتح المكتبة
picker-matched-in =
    { $field ->
        [author] تطابق في أسماء المؤلفين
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
picker-matched-highlight =
    { $found ->
        [no-page] تطابق في تمييز
        [one-page] تمييز، ص. { $pages }
       *[pages] تمييز، ص. { $pages }
    }
picker-sentence-place =
    { $field ->
        [abstract] في الملخص
        [note] في ملاحظة
        [highlight] تمييز
        [page] تمييز، ص. { $page }
       *[attachment] في ملف PDF
    }
picker-add-page = إضافة صفحة
picker-add-page-description = إضافة صفحة إلى هذا الاستشهاد
picker-recent-heading =
    { $state ->
        [cited] استُشهد به هنا مؤخرًا
       *[added] أُضيف مؤخرًا
    }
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
        [no-answer] { picker-delivery-no-answer }
       *[partial-input] تعذّر على Ibis إكمال إرسال اللصق. { picker-delivery-check }
    }
picker-delivery-sent-copy-failed = أُدرج الاستشهاد في التطبيق. تعذّر على Ibis نسخ الاستشهاد.
picker-delivery-app-unconfirmed-copy-failed = أُرسل الاستشهاد. تحقّق من مستندك. تعذّر على Ibis نسخ الاستشهاد.
picker-delivery-app-unconfirmed-generic = أُرسل الاستشهاد. تحقّق من مستندك قبل إعادة المحاولة.
picker-delivery-app-confirmed-generic = أُدرج الاستشهاد في التطبيق.
picker-delivery-partial-input = تعذّر على Ibis إكمال اللصق. تحقّق من مستندك قبل إعادة المحاولة.
picker-delivery-no-answer = لا يستطيع Ibis تحديد ما إذا كان الاستشهاد قد أُدرج. تحقّق من المستند.
picker-delivery-ctrl-held = أرسل Ibis اللصق. اضغط Ctrl وحرّره قبل الكتابة.
picker-delivery-v-held = أرسل Ibis اللصق. اضغط V وحرّره، ثم احذف حرف v الذي يكتبه.
picker-delivery-ctrl-and-v-held = أرسل Ibis اللصق. اضغط Ctrl وحرّره، ثم V، واحذف حرف v الذي يكتبه.
picker-delivery-write-failed = لم تقبل الحافظة الاستشهاد. حاول مجددًا.
picker-delivery-not-taken = لم يُدرج. لم يستجب { $app }. ما زال الاستشهاد في المنتقي.
picker-delivery-waiting = بانتظار { $app }…
picker-word-inserted = أُدرج استشهاد قابل للتعديل في Word.
picker-word-insert-failed = لم يُدرج. تعذّر على Word إضافة الاستشهاد. ما زال في المنتقي.
picker-damaged-kept = تعذّرت قراءة الاقتباس { $position } «{ $text }» فبقي كما هو — راجعه قبل التحديث.
picker-insert-unknown = تعذّر تأكيد الإدراج — راجع المستند قبل إعادة المحاولة.
picker-writer-damaged = تعذّرت على Ibis قراءة الاقتباس { $position } «{ $text }» — أصلحه في Writer ثم أعد المحاولة.
picker-damaged-citation = تعذّرت على Ibis قراءة الاقتباس { $position } «{ $text }» — أصلحه باستخدام «بدّل» في جزء Word ثم أعد المحاولة.
picker-word-refused =
    { $reason ->
        [automation] لم يُدرج. لا يسمح macOS بعد لـ Ibis بالتحكم في Word. في الخصوصية والأمن › الأتمتة، فعّل Microsoft Word تحت Ibis.
        [not-in-front] لم يُدرج. لم يعد Word في المقدمة. انقر داخل المستند وحاول مجددًا.
        [no-answer] لم يُدرج. لم يستجب Word. انتظر لحظة وحاول مجددًا.
        [no-document] لم يُدرج. لا يوجد مستند مفتوح في Word.
        [changed] لم يُدرج. تغيّر المستند أثناء عمل Ibis. حاول مجددًا.
        [selection] لم يُدرج. لا يستطيع Ibis إضافة استشهاد هنا. انقر داخل النص الأساسي وحاول مجددًا.
        [protected] لم يُدرج. هذا المستند محمي أو للقراءة فقط. اسمح بالتعديل في Word وحاول مجددًا.
        [zotero] لم يُدرج. يدير Zotero الاستشهادات في هذا المستند. للتبديل إلى Ibis، أنشئ نسخة من المستند واختر فيها «حدّث الاستشهادات». ما زال استشهادك في المنتقي.
        [unreadable] لم يُدرج. تعذّر على Ibis قراءة الاستشهادات الموجودة في هذا المستند.
        [reference] لم يُدرج. تعذّر على Ibis العثور على مرجع في مكتبتك.
        [another-work] لم يُدرج. { word-pane-refusal-another-work }
        [citation] لم يُدرج. لا يستطيع نمط الاستشهاد في المستند تنسيق هذا الاستشهاد.
        [locator] لم يُدرج. لا يستطيع نمط الاستشهاد في المستند عرض الصفحة أو القسم الذي أدخلته.
        [style] لم يُدرج. أضف ملف .csl في «الإعدادات» › «الاستشهاد» أو اختر نمطًا آخر.
        [too-large] لم يُدرج. { word-pane-refusal-too-large }
       *[failed] { picker-word-insert-failed }
    }
picker-word-inserted-edited =
    { picker-word-inserted } { $count ->
        [zero] لم تتغيّر استشهادات أخرى.
        [one] يحتفظ استشهاد آخر بالنص الذي كتبته.
        [two] يحتفظ استشهادان آخران بالنص الذي كتبته.
        [few] تحتفظ { $count } استشهادات أخرى بالنص الذي كتبته.
        [many] يحتفظ { $count } استشهادًا آخر بالنص الذي كتبته.
       *[other] يحتفظ { $count } استشهاد آخر بالنص الذي كتبته.
    }
picker-word-field-unconfirmed = لم يؤكد Word الإدراج. تحقّق من وجود الاستشهاد في المستند قبل إعادة المحاولة.
picker-format-suggestion = مقترح إلى أن تختار تنسيقًا.
picker-native-cite = استشهد…
picker-native-review-additions = راجع…
picker-online-lookup = ابحث على الإنترنت
picker-online-enable-lookup = فعّل وابحث
picker-online-confirm-lookup = أتفعّل الإجراءات عبر الإنترنت لإضافة المراجع؟ يرسل البحث عبر الإنترنت المعرّف أو الرابط أو نص البحث المُرسَل. يقرأ Ibis الاستشهادات القانونية الملصقة على هذا الجهاز.
picker-online-sends = يرسل البحث على الإنترنت «{ $query }» إلى { $to }.
picker-online-confirm-sends = أتفعّل الإجراءات عبر الإنترنت لإضافة المراجع؟ يرسل هذا البحث «{ $query }» إلى { $to }.
picker-online-confirm-pdf = أتبحث على الإنترنت عن { $query }؟ يرسل Ibis المعرّف الموجود في ملف PDF إلى { $to }.
picker-online-longer = { $start }… وعدد الأحرف الإضافية: { $count }
picker-online-save-to-stage = احفظ هذا المرجع لإضافته إلى مسودة.
picker-flag-unfinished = مرجع غير مكتمل
picker-flag-needs-title = يحتاج هذا المرجع إلى عنوان.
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
picker-format-pin = ثبّت التنسيق
picker-format-unpin = ألغِ تثبيت التنسيق
picker-format-remember-app = اجعله الافتراضي لهذا التطبيق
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
picker-native-paste-copy-mode = ينسخ Ibis الاستشهادات. اضغط { general-paste-key } للصق.
picker-native-open-library = افتح المكتبة
picker-native-shortcut-unavailable = اختصار Ibis غير متاح.
picker-native-shortcut-not-saved = تعذّر على Ibis التأكد من حفظ الاختصار.
picker-native-start-over = ابدأ من جديد
picker-native-resumed-now = من حيث توقفت، قبل لحظات
picker-native-format = التنسيق
picker-native-cite-highlight = استشهد بهذه الصفحة
picker-missing-style = النمط مفقود
picker-native-format-value = التنسيق، { $format }
picker-native-search-hint = ابحث بأي شيء في مكتبتك.
picker-native-resumed-other-app = مسودتك مفتوحة في تطبيق آخر.
picker-citation-missing =
    { $count ->
        [zero] لا توجد مراجع غائبة عن المكتبة المفتوحة.
        [one] مرجع واحد غير موجود في المكتبة المفتوحة.
        [two] مرجعان غير موجودين في المكتبة المفتوحة.
        [few] { $count } مراجع غير موجودة في المكتبة المفتوحة.
        [many] { $count } مرجعًا غير موجود في المكتبة المفتوحة.
       *[other] { $count } مرجع غير موجود في المكتبة المفتوحة.
    }
picker-chosen-references = المراجع المختارة
picker-keyboard-help = اختصارات لوحة المفاتيح
picker-key-move = حرّك التمييز
picker-key-run-action = نفّذ الأمر
picker-key-next-control = عنصر التحكم التالي
picker-key-previous-control = عنصر التحكم السابق
picker-key-close = مسح البحث أو الإغلاق
picker-key-remove-last = أزل آخر مرجع
picker-key-deliver-by-number = سلّم بالرقم
picker-key-move-token = تنقّل بين المراجع
picker-reopen-last = أعد استخدام آخر استشهاد
picker-row-menu = إجراءات المرجع
picker-row-files = الملفات
picker-peek-named = ألقِ نظرة على { $name }
picker-format-current = التنسيق الحالي
picker-row-copy-doi = انسخ DOI
picker-row-copy-bibtex = انسخ BibTeX
picker-row-copy-link = انسخ الرابط
picker-row-copy-at-timestamp = انسخ الرابط عند { $time }
picker-row-copy-selection = انسخ بصيغة { $name }
picker-selection-unavailable = لم يُنسخ شيء. تحقّق من الحقول التي يتطلّبها قالبك لهذا المرجع.
picker-row-copy-ris = انسخ RIS
picker-row-copy-csl-json = انسخ CSL-JSON
picker-row-open-link = افتح الرابط
picker-row-open-at-timestamp = افتح عند { $time }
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
picker-shortcuts-library = اسمح للاختصارات باستخدام هذه المراجع
picker-shortcuts-named-library = اسمح للاختصارات باستخدام { $name }
picker-shortcuts-explanation = يمكن للاختصارات على هذا الـ Mac البحث في هذه المراجع والاستشهاد بها والتحقق باستخدامها. عند إيقاف ذلك، لا يمكن لأي اختصار استخدامها.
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
picker-sample-card-line = اكتب { $words }، ثم اضغط Enter.
picker-sample-card-line-mac = اكتب { $words }، ثم اضغط Return.
picker-sample-card-more = اضغط Enter للاستشهاد به، أو اكتب darwin لإضافة مرجع آخر.
picker-sample-card-more-mac = اضغط Return للاستشهاد به، أو اكتب darwin لإضافة مرجع آخر.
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
local-key = مفتاح الاستشهاد
local-venue = المنشور
local-origin = المصدر
picker-native-choose-hint = تبقى حيث تحفظها.
picker-native-choose-to-search = اختر مكتبة للبحث فيها
picker-native-use-previous-zotero = استخدم Zotero من الإصدار الليلي السابق
picker-native-previous-zotero-unreadable = تعذّر على Ibis قراءة إعدادات المكتبة من الإصدار الليلي السابق. اختر مكتبة للبحث فيها.
picker-native-settings-read-failed = تعذّر على Ibis قراءة إعداداتك.
picker-native-settings-replace-library = استبدل المكتبة…
picker-native-settings-paste-ready = مسموح
picker-native-settings-paste-access-needed = غير مسموح · ينسخ Ibis بدلًا من ذلك
picker-native-settings-paste-limited = التطبيقات المحددة فقط · ينسخ Ibis في غيرها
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
picker-native-no-draft = لا يوجد ما يُبدأ من جديد.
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
picker-native-density = حجم الصفوف
# macOS and Windows: search the library for text recognized on screen.
picker-native-read-page-photo = قراءة صفحة كتاب من صورة
picker-native-photo-check = تحقّق من رقم الصفحة المقترح أو أدخل الرقم الظاهر في الصورة. صحّح النص ثم حدّد الكلمات التي تريد اقتباسها.
picker-native-photo-page = الصفحة المطبوعة
picker-native-photo-copy = نسخ التحديد مع رقم الصفحة
picker-native-photo-invalid = أدخل رقم صفحة واحدة وحدّد الكلمات التي تريد نسخها.
picker-native-photo-unreadable = تعذّرت على Ibis قراءة هذه الصفحة. اختر صورة واضحة لصفحة واحدة بتنسيق JPEG أو PNG.
picker-native-photo-reader = لقراءة صفحة من صورة، ثبّت Tesseract (حزمة tesseract-ocr) وبيانات اللغة الإنجليزية الخاصة به.
picker-native-photo-language = ثبّت ميزة التعرّف على النص بلغتك في إعدادات Windows، ثم أعد المحاولة.
picker-native-photo-prefix = ص.
picker-native-search-from-screen = ابحث من الشاشة
picker-native-snip-no-text = لم يُعثر على نص في تلك المنطقة.
# Windows: the snipping overlay would not open.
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
picker-settings-unreadable = تعذّر على Ibis قراءة ملف إعداداته
picker-settings-unreadable-hint = افتح الإعدادات لمعرفة الخطأ أو لإعادة ضبطها. لم تتغيّر مكتبتك.
picker-native-copied-screenshot = من لقطة الشاشة التي نسختها.
picker-native-reading-screen-text = تجري القراءة…
picker-allow-paste = فعّل اللصق…
picker-native-secure-input-shortcut = إدخال لوحة المفاتيح الآمن مفعّل. قد لا يعمل الاختصار.
picker-native-access-title = اسمح لـ { $app } باللصق
picker-native-access-why = يحتاج { $app } إلى إذن تسهيلات الاستخدام ليضغط ⌘V في التطبيق الذي أتيت منه. لا يقرأ أبدًا ما تكتبه.
picker-native-access-override = يتحقق { $app } من النافذة النشطة ويضغط على ⌘V. في إعدادات النظام، افتح الخصوصية والأمن ← تجاوز حماية النظام والتطبيقات وراجع التطبيقات التي يمكنه التحكم فيها. يمكنك أيضًا اللصق يدويًا بالضغط على ⌘V.
picker-native-access-readd = إذا كان { $app } مفعّلًا بالفعل، فحدّده في القائمة وانقر على زر الطرح (−)، ثم أضفه من جديد.
picker-native-move-earlier = انقل إلى الأمام
picker-native-main-menu = القائمة الرئيسية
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
picker-native-engine-launch = تعذّر على Ibis تشغيل محركه المحلي.
picker-native-engine-changed = تغيّر الاستشهاد. راجعه قبل إعادة المحاولة.
picker-native-request-failed = تعذّر على Ibis إكمال هذا الطلب. حاول مجددًا.
picker-native-before-example = انظر
picker-native-after-example = التشديد مضاف
picker-native-form-narrative = الاسم في المتن
picker-native-copy-citation = انسخ الاستشهاد
picker-native-copy-key = انسخ مفتاح الاستشهاد
picker-native-window-share = المشاركة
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
picker-peek-no-entry = يترك هذا التنسيق قائمة المراجع لتطبيق الكتابة لديك.
picker-peek-numbered = يوفّر المستند رقم الاستشهاد في المتن.
picker-peek-unavailable = تعذّر تجهيز المعاينة.
picker-native-paste-short = الصق
picker-native-linux-paste-destination = التطبيق السابق
picker-native-format-project = المشروع: { $name }
picker-native-use-usual = استخدم { $format } مجددًا
picker-native-forget-format = انسَ التنسيق لـ { $app }
picker-assistant-output = اقترح { $app } { $title }.
picker-assistant-output-more = اقترح { $app } { $title } وعناصر أخرى عددها { $count }.
picker-assistant-insert = راجع الاستشهاد
picker-assistant-export = احفظ التصدير…
picker-assistant-export-done = حُفظ التصدير المقترح.

shortcuts-description = انقر الاختصار، ثم اكتب اختصارًا جديدًا. يلغي Esc.
shortcuts-record = اكتب اختصارًا…
shortcuts-use-default = استخدم الافتراضي
shortcuts-not-assigned = غير معيّن
shortcuts-awaiting-approval = ينتظر الاختصار الموافقة في نافذة سطح المكتب.
shortcuts-open-from-launcher = افتح Ibis من مشغّل التطبيقات لإعداد الاختصار.
shortcuts-parent-unavailable = تعذّر على Ibis فتح نافذة اختصارات سطح المكتب.
shortcuts-configure-failed = تعذّر على سطح المكتب فتح إعدادات الاختصارات. حاول مجددًا.
shortcuts-failed = تعذّر على Ibis تغيير الاختصار. حاول مجددًا.
shortcuts-refusal-invalid = لا يستطيع Ibis استخدام تركيبة المفاتيح هذه. جرّب اختصارًا آخر.
shortcuts-refusal-app-shortcut = يُستخدم هذا الاختصار لأوامر التطبيق. أضف مفتاح تعديل آخر.
shortcuts-refusal-alt-gr = يُستخدم Ctrl+Alt مع مفتاح كتابة لـ AltGr في Windows. جرّب اختصارًا آخر.
shortcuts-refusal-in-use = قد يستخدم تطبيق آخر أو النظام هذا الاختصار. جرّب غيره.
shortcuts-refusal-unavailable =
    { $platform ->
        [windows] قد يستخدم تطبيق آخر هذا الاختصار. افتح Ibis من قائمة ابدأ.
       *[linux] الاختصارات العامة غير متاحة على سطح المكتب هذا. افتح Ibis من مشغّل التطبيقات.
    }
shortcuts-command-settings = الإعدادات
shortcuts-action-text-size = كبّر النص أو صغّره
palette-recent = الأخيرة
palette-citation = هذا الاستشهاد
palette-reference = هذا المرجع
palette-library = هذه المكتبة
palette-ibis = Ibis
palette-word = مستند Word هذا
palette-peek = ألقِ نظرة على المرجع
palette-actions-title = { -commands-name }
palette-search-actions = ابحث في الأوامر
palette-no-actions = لا أوامر مطابقة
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
palette-page-example = اختر مرجع PDF، ثم اكتب open at page 42.
palette-search-formats = ابحث في التنسيقات
palette-no-formats = لا تنسيقات مطابقة
palette-words-peek = تفاصيل معاينة نظرة معلومات details preview quick look info
palette-words-settings = التفضيلات الخيارات الإعداد preferences options configure

## Settings

app-tray-settings = الإعدادات…
settings-about = حول Ibis
settings-list-search = بحث
settings-search = ابحث في الإعدادات
settings-no-results = لا إعدادات تطابق ‘{ $query }’
general-login-place =
    { $platform ->
        [macos] إعدادات النظام › عام › عناصر تسجيل الدخول
        [windows] الإعدادات › التطبيقات › بدء التشغيل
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

settings-general = عام
settings-shortcuts = الاختصارات
settings-startup = بدء التشغيل
settings-shortcut-line = يفتح Ibis من أي تطبيق.
settings-key-line = يعمل حين يكون المنتقي مفتوحًا.
settings-key-none = بلا مفتاح
settings-key-reader-line = يعمل حين يكون ملف PDF مفتوحًا في Ibis.
settings-key-window-line = يعمل في نافذة Ibis.
settings-keys-window = نافذة Ibis
settings-key-help = اضغط تركيبة مفاتيح جديدة لتغييره، أو اضغط Backspace لإزالة المفتاح، أو أعِده إلى الافتراضي. يرفض Ibis تركيبة يستخدمها النظام أو مفتاح آخر في Ibis.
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
settings-project = المشروع
settings-project-add = أنشئ مشروعًا
settings-project-name = اسم المشروع
settings-project-format = تنسيق الاستشهاد
settings-project-bibliography = قائمة المراجع
settings-project-append-bibliography = أضف المراجع إلى قائمة المراجع
settings-project-choose-bibliography = اختر ملف BibTeX…
settings-project-clear-bibliography = امسح قائمة المراجع
settings-project-remove = أزل المشروع
settings-project-save = احفظ المشروع
settings-project-none = لا مشروع
settings-online-actions-help = عندما تطلب البحث، يُرسل المعرّف أو الرابط أو عبارة البحث إلى الخدمات التي اخترتها فقط.
settings-online-actions-words = الخصوصية الإنترنت الشبكة سحب بحث تحقق الروابط أرشيف PubMed Crossref OpenAlex Wayback
settings-online = عبر الإنترنت
university-title = مكتبة الجامعة
university-domain = نطاق البريد الجامعي
university-help = يستخدم Ibis إعداد OpenURL المحلي في Zotero أو نطاقًا تُدخله هنا. أدخل الجزء بعد @ فقط. يبحث Ibis في قائمة قصيرة على هذا الجهاز.
university-entry = نطاق البريد فقط
university-suggest = اقتراح مكتبة
university-clear = استخدام إعدادات Zotero
university-unknown = لا توجد مطابقة لهذا النطاق. جرّب نطاقًا آخر أو اضبط OpenURL في Zotero.
university-ask = هل تريد عرض روابط هذه المكتبة عند عدم توفر نسخة مجانية؟ لا يرسل المتصفح معرّف DOI إلا عند فتح الرابط.
university-use = استخدام هذه المكتبة
university-skip = عدم استخدام مكتبة
university-off = روابط مكتبة الجامعة معطّلة.
university-change = الاختيار مجددًا
university-confirmed = روابط المكتبة مفعّلة. لا يرسل المتصفح معرّف DOI إلا عند فتح الرابط.
university-offer = هل تريد استخدام { $name }؟ اختر من الإعدادات › { settings-libraries } › { settings-online-services }.
university-setup = اختر مكتبة الجامعة من الإعدادات › { settings-libraries } › { settings-online-services }.
university-find = البحث عن { $doi } في { $name }
university-worldcat = البحث عن { $doi } في WorldCat
settings-online-services = الخدمات عبر الإنترنت
settings-online-services-line = لا يرسل Ibis بيانات إلا إلى الخدمات المفعّلة.
settings-online-services-words = الخصوصية الإنترنت الشبكة الخدمات أرشيف البريد الوصول المفتوح Crossref DataCite PubMed arXiv Open Library OpenAlex Wayback Unpaywall ORCID PyPI npm CRAN GitHub Zenodo YouTube Vimeo Spotify برامج بودكاست
settings-online-service-crossref = Crossref وDataCite
settings-online-service-crossref-line = يرسل DOI أو عنوانًا وسنة إلى doi.org وCrossref وDataCite للبحث أو التحقق أو التحقق من السحب.
settings-online-service-pubmed = PubMed
settings-online-service-pubmed-line = يرسل معرّف PMID أو PMCID إلى NCBI للبحث عن مقال.
settings-online-service-arxiv = arXiv
settings-online-service-arxiv-line = يرسل معرّف arXiv إلى arXiv للبحث عنه.
settings-online-service-open-library = Open Library
settings-online-service-open-library-line = يرسل ISBN إلى Open Library للبحث عنه.
settings-online-service-dnb = المكتبة الوطنية الألمانية (DNB)
settings-online-service-dnb-line = يرسل فقط كلمات البحث التي تكتبها بعد «dnb:».
settings-online-service-bnf = المكتبة الوطنية الفرنسية (BnF)
settings-online-service-bnf-line = يرسل فقط الكلمات بعد «bnf:». لتغيير العنوان، شغّل ibis settings set bnf_endpoint متبوعًا بعنوان HTTPS على bnf.fr أو نطاق فرعي منه.
settings-online-service-swisscovery = swisscovery
settings-online-service-swisscovery-line = يرسل فقط كلمات البحث التي تكتبها بعد «swisscovery:».
settings-online-service-canada = بوابة الحكومة المفتوحة الكندية
settings-online-service-canada-line = يرسل فقط كلمات البحث التي تكتبها بعد «canada:».
settings-online-service-lab = فهرس المختبر
settings-online-service-lab-line = يرسل فقط الكلمات بعد «lab:» بالأحرف الصغيرة. استخدم الأمر ibis settings set lab_catalogue في الطرفية مع كائن JSON يتضمن name وstandard (sru أو ckan) وaddress (HTTPS).
settings-online-service-openalex = OpenAlex
settings-online-service-openalex-line = يرسل كلمات البحث إلى OpenAlex. ويرسل أيضًا معرّف DOI عند البحث عن أعمال ذات صلة أو عندما لا يدعم Ibis جهة تسجيل المعرّف. وعند البحث عن أعمال حديثة ذات صلة، يرسل معرّفات DOI لمراجع المستند إلى OpenAlex.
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
settings-online-service-needs-address = يتطلّب عنوان HTTPS عامًا
settings-online-service-needs-email = يحتاج إلى بريدك الإلكتروني
settings-unpaywall-email = البريد الإلكتروني لـ Unpaywall
settings-unpaywall-email-line = يحتاج Unpaywall إلى عنوان بريد إلكتروني، لا يُرسل إلا إلى Unpaywall مع كل فحص.
settings-unpaywall-email-placeholder = you@example.org
settings-permission-words = إذن تسهيلات الاستخدام الخصوصية الأمن السماح الوصول permission accessibility
settings-word-title = Microsoft Word
settings-word-fields = استشهادات قابلة للتعديل في Word
settings-word-fields-line = عند تفعيل اللصق، يُدرج المنتقي حقولًا قابلة للتحرير دون الحاجة إلى اللوحة.
settings-word-fields-words = وورد حقول تحديث تلقائي قابل للتعديل نص عادي word microsoft office fields zotero docx
settings-word = لوحة Ibis في Word
settings-word-line = عند إعداد اللوحة الاختيارية، سيُطلب منك الوثوق بشهادة خاصة بهذا الحاسوب.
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
welcome-paste-permission = عند الانتهاء قد يطلب macOS السماح لـ Ibis بالتحكم في التطبيقات أو جهاز Mac بالكامل. أوقف هذا الخيار للنسخ فقط.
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
settings-row-details-words = تفاصيل الصف المؤلفون السنة التاريخ المجلة الموقع إظهار إخفاء row details authors year journal
settings-preview-panel = افتح النظرة الخاطفة بجانب المنتقي
settings-preview-panel-line = يعرض استشهاد المرجع المميّز ومدخله في قائمة المراجع أثناء البحث.
settings-preview-panel-words = لوحة معاينة استشهاد قائمة المراجع نظرة خاطفة preview peek quick look
settings-file = ملف الإعدادات
settings-file-line = كل إعداد موجود في ملف نصي واحد يمكنك تعديله.
settings-file-open = افتح ملف الإعدادات
settings-file-unreadable = لا يستطيع Ibis استخدام هذا الملف حتى يُصلح: { $reason }
settings-file-unknown = لا يستخدم Ibis هذه الإعدادات، لذا يتركها كما هي: { $names }.
settings-reset-all = أعد ضبط كل الإعدادات
settings-reset-all-line = يعيد كل إعداد كما جاء به Ibis، عدا مكتبتك.
settings-reset-all-button = أعد ضبط كل الإعدادات
settings-reset-all-confirm = أتعيد ضبط كل الإعدادات؟
settings-reset-all-confirm-line = ستعود تفضيلاتك إلى قيمها الافتراضية. يمكنك التراجع عن إعادة الضبط خلال ثماني ثوانٍ.
settings-reset-all-confirm-button = أعد الضبط
settings-reset-all-done = أُعيد ضبط كل الإعدادات.
settings-density-words = الصفوف صغيرة متوسطة كبيرة الحجم التباعد القائمة rows size spacing compact
settings-citing = الاستشهاد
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
settings-citation-locale = لغة الاستشهاد
settings-citation-locale-line = استخدم هذه اللغة للمصطلحات والتواريخ وعلامات الترقيم في الاستشهادات المنسّقة.
settings-citation-style-default = استخدم لغة النمط
settings-picker-appearance = المظهر
settings-picker-row-fields = تفاصيل النتائج
settings-picker-behaviour = السلوك
settings-double-click = أرسل بالنقر المزدوج
settings-double-click-line = انقر نقرًا مزدوجًا على مرجع مختار لتنفيذ الإجراء نفسه الذي ينفّذه Return.
settings-double-click-words = الفأرة نقر لصق نسخ استشهاد mouse click paste copy
settings-commands-in-search = إظهار الأوامر أثناء البحث
settings-commands-in-search-line = اكتب اسم أمر، مثل «الإعدادات»، فيظهر أسفل مراجعك.
settings-commands-in-search-words = لوحة الأوامر إجراءات command palette actions
settings-always-add-page = عرض «إضافة صفحة» دائمًا
settings-always-add-page-line = عند إيقافه، يظهر فقط حين يُرجَّح أن تلزم الصفحة، كما في النص المقتبس.
settings-always-add-page-words = رقم الصفحة موضع اقتباس page number
settings-item-type = اعرض نوع العنصر
settings-item-type-line = اعرض في كل صف ما إذا كان المرجع مقالة أو كتابًا أو شيئًا آخر.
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
settings-keys-citing = الاستشهاد
settings-keys-navigation = التنقل
settings-keys-library = المكتبة
settings-keys-view = العرض
settings-keys-help = المساعدة والأوامر
settings-reset-picker-keys = أعد ضبط كل المفاتيح
settings-reset-picker-keys-line = استعد المفتاح الافتراضي لكل أمر على هذا الحاسوب.
settings-reset-keys-button = أعد ضبط مفاتيح المنتقي
settings-permission-portal = الاختصار العام
settings-permission-portal-line = يتيح لسطح المكتب فتح Ibis من أي تطبيق.
settings-permission-portal-ready = الاختصار مسجّل
settings-permission-portal-needed = يلزم موافقة سطح المكتب
settings-permission-shortcuts = راجع الاختصار
settings-permission-ai-line = يتيح لتطبيقات الذكاء الاصطناعي المتصلة إرسال طلبات إلى Ibis على هذا الحاسوب.
settings-permission-ai-needed = لا تطبيقات ذكاء اصطناعي متصلة
settings-permission-online-line = يسمح لعمليات بحث مختارة بإرسال معرّف أو عبارة بحثك.
settings-permission-online = راجع الإعدادات عبر الإنترنت
settings-permission-editor-line = يتيح للمحررات المحلية طلب استشهاد عبر Ibis.
settings-permission-on = مسموح
settings-permission-off = معطّل
settings-reset-page = أعد ضبط هذه الصفحة
settings-page-reset-done = أُعيد ضبط الصفحة.
settings-reset-row = أعد إلى الافتراضي
settings-library-switched = بُدّلت المكتبة.
settings-changed = متغيّر عن الافتراضي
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
# Settings window pages and visual choices.
settings-results = نتائج البحث
settings-read-failed = تعذّر على Ibis قراءة إعداداتك؛ أعد فتح الإعدادات لتحاول مجددًا.
settings-open-failed = تعذّر على Ibis فتح ملف الإعدادات.
settings-choice-failed = تعذّر على Ibis حفظ هذا الخيار؛ تظهر القيمة المحفوظة.
settings-startup-words = بدء التشغيل الإطلاق إعادة التشغيل تسجيل الدخول startup launch login
settings-windows-startup-disabled-by-user = Ibis معطّل في Windows. فعّله في الإعدادات › التطبيقات › بدء التشغيل.
settings-windows-startup-disabled-by-policy = تمنع سياسة Windows بدء Ibis عند تسجيل الدخول.
settings-windows-startup-enabled-by-policy = تُبقي سياسة Windows برنامج Ibis مفعّلًا عند تسجيل الدخول.
settings-windows-startup-read-failed = تعذّر على Ibis قراءة إعداد بدء التشغيل في Windows.
settings-windows-startup-change-failed = لم يغيّر Windows ما إذا كان Ibis يبدأ عند تسجيل الدخول.
settings-paste-words = لصق نسخ الحافظة إدخال paste copy clipboard Enter
settings-app-delivery = التسليم لكل تطبيق
settings-app-delivery-line = اختر ما يفعله Enter في كل تطبيق.
settings-app-delivery-copy-only = انسخ فقط
settings-app-delivery-forget = انسَ
settings-app-forget = انسَ هذا التطبيق
settings-app-delivery-unknown = تطبيق غير معروف
settings-appearance-words = الوضع الداكن الفاتح السمة النظام dark light theme system
settings-surprises-words = مفاجأة متعة بيضة عيد الفصح delight easter egg fun
settings-tips-words = هل تعلم تلميح مساعدة تعلّم tip hint help
settings-copied-text-words = إيصال منسوخ الحافظة تأكيد receipt copied clipboard
settings-obsidian = Obsidian
settings-obsidian-footer = يضع Ibis مكوّنه الإضافي في الخزائن التي تفعّلها ويبقيه محدّثًا.
settings-obsidian-vault-off = غير مثبّت
settings-obsidian-vault-on = مثبّت ومفعّل
settings-obsidian-vault-outdated = مثبّت · يوجد تحديث معلّق
settings-obsidian-vault-disabled = مثبّت · معطّل في المكونات الإضافية المجتمعية في Obsidian
settings-obsidian-reopen = أعد فتح الخزنة في Obsidian. إن سأل Obsidian، فعّل المكونات الإضافية المجتمعية.
settings-obsidian-failed = تعذّر على Ibis تغيير مكوّنه الإضافي في هذه الخزنة. تأكّد من أنك تستطيع حفظ الملفات في مجلد الخزنة، ثم أعد المحاولة.
settings-obsidian-update = حدّث
settings-welcome-paste-sentence = غيّرت الدراسة طريقة قياسنا للمعلومات { $value }.
settings-welcome-writing-title = أين تكتب؟
settings-welcome-writing-set-up = إعداد
settings-welcome-writing-latex = LaTeX أو Overleaf
settings-welcome-writing-markdown = Markdown أو Obsidian
settings-welcome-writing-word = Word
settings-welcome-writing-word-line = لإدراج استشهادات قابلة للتحرير دون اللوحة، فعّل اللصق والاستشهادات القابلة للتحرير في Word. على Mac، اسمح لـ Ibis بالتحكم في Word.
settings-welcome-writing-writer = LibreOffice Writer
settings-welcome-writing-writer-line = ثبّت إضافة Ibis وأعد تشغيل LibreOffice لإدراج استشهادات قابلة للتحرير.
settings-welcome-writing-google-docs = مستندات Google
settings-welcome-writing-anywhere = في أي مكان آخر
settings-welcome-writing-anywhere-line = نص جاهز بنمطك في أي تطبيق. ويبقى كما أدرجته.
settings-privacy = الخصوصية
settings-monochrome-menu-bar = أيقونة أحادية اللون في شريط القوائم
settings-monochrome-menu-bar-line = يعرض أيقونة Ibis بلون واحد، مثل أيقونات النظام.
settings-monochrome-menu-bar-words = شريط القوائم أيقونة لون أحادي أسود أبيض menu bar tray icon monochrome
# Per-setting reset actions name their setting for assistive technology.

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
settings-libreoffice-line = في Writer، استخدم قائمة Ibis لتحديث الاستشهادات وإضافة قائمة مراجع.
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
settings-recent-citations-line = تذكّر الاستشهادات والصفحات والإصدارات والتواريخ ومعرّفات DOI والمكتبات التي اخترتها لمخطوطاتك على هذا الحاسوب.
settings-clear-history = امسح سجل الاستشهادات
settings-clear-history-line = احذف الاستشهادات الأخيرة وانسَ المكتبات التي اخترتها لمخطوطاتك.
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
ai-add-reviewed = تمت مراجعة كل الطلبات
ai-add-to-confirm = { $count ->
    [zero] لا طلبات من تطبيقات الذكاء الاصطناعي بانتظار ردك
    [one] طلب واحد من تطبيق ذكاء اصطناعي بانتظار ردك
    [two] طلبان من تطبيقات الذكاء الاصطناعي بانتظار ردك
    [few] { $count } طلبات من تطبيقات الذكاء الاصطناعي بانتظار ردك
    [many] { $count } طلبًا من تطبيقات الذكاء الاصطناعي بانتظار ردك
   *[other] { $count } طلب من تطبيقات الذكاء الاصطناعي بانتظار ردك
}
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
settings-tool-installed = ثُبّتت أداة سطر الأوامر.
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
settings-library-include = أدرجها في بحث المنتقي
settings-library-include-line = ابحث في هذه المكتبة المحفوظة عند فتح Ibis.

setup-samples = جرّب مراجع نموذجية
setup-sample-title = مراجع نموذجية
setup-own-library = استخدم مكتبتك
setup-empty-line = أضف إليها مراجع، أو اختر مكتبة أخرى.
setup-open-file-help = اعرض الملف في تطبيقه
setup-try-again = حاول مجددًا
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
general-placement = أين يُفتح Ibis
general-placement-description = في الوسط عندما لا يُظهر التطبيق لـ Ibis الجملة التي تكتبها.
general-placement-words = موضع شاشة عرض زاوية وسط يُفتح position screen display corner center جملة جانب
general-placement-sentence = تحت جملتك
general-placement-centre = الوسط
general-placement-side = الجانب
general-placement-top-left = أعلى اليسار
general-placement-top-right = أعلى اليمين
general-placement-bottom-left = أسفل اليسار
general-placement-bottom-right = أسفل اليمين
general-paste-title = اللصق
general-paste-label = الصق في التطبيق الذي أتيت منه
general-paste-key =
    { $platform ->
        [macos] ⌘V
       *[other] Ctrl+V
    }
general-paste-description = وإلا فإن Ibis ينسخ وتضغط أنت { general-paste-key }.
# $list is the system’s permission-list name, not an interface message code.
general-paste-guide-why =
    { $platform ->
        [macos] للصق بأمان، يحتاج Ibis إلى إذن تسهيلات الاستخدام ليعرف أي نافذة تستقبل لوحة المفاتيح، وإلى إذن بضغط ⌘V. لا يقرأ أبدًا ما تكتبه.
       *[other] للصق مباشرة، يتحقق Ibis من النافذة التي تستقبل لوحة المفاتيح ويضغط Ctrl+V. لا يقرأ أبدًا ما تكتبه.
    }
general-rows-description = تعرض الصفوف الصغيرة سطرًا واحدًا، والمتوسطة سطرين، وتضيف الكبيرة جملة من البحث.
general-density-small = صغيرة
general-density-medium = متوسطة
general-density-large = كبيرة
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
onboarding-back = رجوع
onboarding-next = متابعة
onboarding-card-change = غيّر الاختصار
onboarding-card-close = أغلق
look-text-size-line = حجم الكلمات في المنتقي وفي الإعدادات.
look-appearance-description = اتبع النظام، أو اختر فاتحًا أو داكنًا لـ Ibis.
look-text-size = حجم النص
look-text-size-description =
    { $platform ->
        [macos] حجم الكلمات في Ibis وفي الإعدادات، بمعزل عن حجم نص الـ Mac نفسه.
       *[other] حجم الكلمات في Ibis وفي الإعدادات، بمعزل عن حجم نص النظام نفسه.
    }
look-text-smaller = أصغر
look-default-text = افتراضي
look-larger-text = أكبر
about-copy-version = انسخ الإصدار
about-version-copied = نُسخ الإصدار.
about-mission = اختصار واحد للاستشهاد من مكتبتك في أي تطبيق.
about-fact-thoth = في مصر القديمة كان أبو منجل رمزًا لتحوت، إله الكتابة.
about-fact-scarlet = يكتسب أبو منجل القرمزي لونه من الروبيان والسرطانات التي يأكلها.
about-fact-bill = يجد أبو منجل طعامه باللمس، إذ يسبر الطين بمنقاره الطويل المعقوف.
about-fact-flight = يطير أبو منجل في تشكيل على هيئة حرف V، ويتناوب على المقدمة.
about-fact-label = معلومة عن أبي منجل
about-website = الموقع الإلكتروني
about-source = الشيفرة المصدرية
about-problem = أبلغ عن مشكلة
about-licences = التراخيص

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
word-pane-already-added = هذا المرجع موجود بالفعل في الاستشهاد بتفاصيل أخرى. أزله من هناك لإضافته مجددًا.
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
word-pane-restyled-tracked = يستخدم المستند الآن { $title }. لا يُظهر تعقّب التغييرات ذلك.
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
word-pane-citations-lost = إذا كان هذا المستند يتضمن استشهادات، فقد حفظها LibreOffice نصًا عاديًا. افتح المستند الأصلي في Writer واختر Ibis ‏› احفظ نسخة لـ Word.
word-pane-empty-citation = استشهاد فارغ
word-pane-manual = معدّل يدويًا
word-pane-list-edited = حُرّرت قائمة المراجع يدويًا، لذا لم يعد Ibis يحدّثها. يستبدل «استعد» تلك التعديلات ويضيف الأعمال الجديدة.
word-pane-missing = تفاصيل المرجع مفقودة
word-pane-held = يحتوي على تغيير متعقَّب ينتظر القبول أو الرفض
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
word-pane-delay-updates = أجّل التغييرات الأخرى حتى تختار «حدّث الاستشهادات»
word-pane-edit-bibliography = تحرير قائمة المراجع
word-pane-entry-text = نص المدخل البديل
word-pane-omit-entry = استبعاد المدخل
word-pane-restore-entry = استعادة المدخل
word-pane-refresh = حدّث الاستشهادات
word-pane-language = لغة الاستشهاد
word-pane-style-language = لغة النمط
word-pane-unlink = افصل الاستشهادات
word-pane-unlink-title = أتفصل الاستشهادات؟
word-pane-unlink-body = يصبح كل استشهاد وقائمة المراجع نصًا عاديًا. لن يستطيع Ibis ولا Zotero تحديثها بعد ذلك. يعيدها أمر التراجع في Word.
word-pane-unlink-tracked = تعقّب التغييرات قيد التشغيل، لكنه لن يُظهر هذا التغيير للمراجع.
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
word-pane-unavailable = تعذّر على Ibis الإجابة. افتح Ibis، ثم حاول مجددًا.
word-pane-nothing-added = لم يُضَف شيء. نفد الوقت المتاح لـ Ibis، وقد يحدث هذا في مستند طويل. حاول مجددًا.
word-pane-no-library = اختر مكتبة في Ibis، ثم حاول مجددًا.
word-pane-word-error = تعذّر على Word إكمال هذا الإجراء.
word-pane-did-not-finish = تعذّر على Ibis تحديث الاستشهادات.
word-pane-empty-left = { $message } قد يبقى استشهاد فارغ أو قائمة مراجع فارغة في المستند.
word-pane-action-engine-unavailable = تعذّر الاتصال بـ Ibis.
word-pane-action-engine-invalid-reply = أعاد Ibis ردًا غير صالح.
word-pane-action-engine-failed = أخفق Ibis: { $reason }
word-pane-action-fields-refused = رفض Ibis الطلب: { $reason }
word-pane-action-document-changed = تغيّر المستند أثناء عمل Ibis. أعد المحاولة.
word-pane-action-selection = لا يستطيع Ibis الإضافة هنا. انقر داخل النص الأساسي ثم حاول مجددًا.
word-pane-action-protected = هذا المستند محمي أو للقراءة فقط. اسمح بالتعديل في Word ثم حاول مجددًا.
word-pane-action-halfway = توقف Word قبل إكمال التغيير. اختر «تراجع» حتى يعود المستند إلى ما كان عليه، ثم أعد المحاولة.
word-pane-action-citation-changed = تغيّر الاستشهاد المحدد. أعد قراءة الاستشهادات.
word-pane-action-placeholder-changed = تغيّر المستند بعد إدراج الحقل الجديد. أعد المحاولة.
word-pane-action-style-placement = اختر نمطًا يبقي الاستشهادات في موضعها، سواء في المتن أو في الحواشي.
word-pane-action-clues-changed = تغيّر المستند. ابحث عن العناصر النائبة مرة أخرى.
word-pane-action-field-missing = لم يحتفظ Word بالحقل الجديد.
word-pane-action-clues-not-formatted = تعذّر على Ibis تنسيق جميع العناصر النائبة المحددة.
word-pane-refusal-no-style = اختر نمط استشهاد لهذا المستند.
word-pane-refusal-unknown-style = نمط الاستشهاد غير متاح. أضف ملف .csl في «الإعدادات» › «الاستشهاد» أو اختر نمطًا آخر.
word-pane-refusal-unreadable-prefs = تعذّر على Ibis قراءة تفضيلات الاستشهاد في هذا المستند.
word-pane-refusal-unreadable-field = تعذّر على Ibis قراءة استشهاد. تحقّق من وجود مرجع مفقود وجرّب «بدّل».
word-pane-refusal-second-bibliography = يحتوي هذا المستند على قائمة مراجع. حدّثها لتحديث مدخلاتها.
word-pane-refusal-same-id = تعذّر على Ibis التمييز بين استشهادين. حدّث القائمة وحاول مجددًا.
word-pane-refusal-named = { $message } الاستشهاد: { $citation }
word-pane-refusal-reference = تعذّر على Ibis العثور على مرجع في مكتبتك.
word-pane-refusal-another-work = يستشهد هذا المستند بالفعل بعمل آخر كان يحمل مفتاح الاستشهاد هذا. امنح المرجع الجديد مفتاحًا خاصًا به في مكتبتك، ثم استشهد به مجددًا.
word-pane-refusal-citation = لا يستطيع نمط الاستشهاد هذا تنسيق أحد المراجع كما طُلب.
word-pane-refusal-locator-not-printed = لا يستطيع نمط الاستشهاد هذا عرض الصفحة أو القسم الذي أدخلته.
word-pane-refusal-style-cannot-write = لا يستطيع نمط الاستشهاد هذا تنسيق استشهادات المستند.
word-pane-refusal-stalled = توقف Ibis لأن كتابة الاستشهادات لم تتقدم طوال 30 ثانية. راجع المستند ثم حاول مجددًا.
word-pane-refusal-too-large = يحتوي هذا المستند على استشهادات أكثر مما يستطيع Ibis كتابته دفعة واحدة.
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
word-pane-kept-held = تُرك { $count } كما هو لوجود تغيير متعقَّب بداخله. اقبله أو ارفضه، ثم حدّث.
word-pane-unprinted = لا يعرض هذا النمط الصفحات التي أدخلتها. يحتفظ بها Ibis لنمط يعرضها.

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
obsidian-update-ibis = Ibis: يحتاج هذا إلى أمر ibis أحدث. حدّث Ibis، ثم حاول مجددًا.
obsidian-not-installed = Ibis: لم يُعثر على الأمر ibis. ثبّت Ibis من ibiscite.org، أو اضبط مسار الأمر في إعدادات هذا المكوّن الإضافي.
obsidian-failed = Ibis: { $reason }
obsidian-no-citation = Ibis: لا استشهاد لهذا المرجع
obsidian-untitled = بلا عنوان
obsidian-paragraph-unreadable = تعذّر على Ibis قراءة استشهادات هذه الفقرة.
obsidian-not-in-libraries = Ibis: { $key } ليس في مكتباتك.
obsidian-not-in-libraries-to-edit = Ibis: { $key } ليس في مكتباتك، لذا لا يمكن تعديل هذا الاستشهاد هنا.
obsidian-shared-key = Ibis: تستخدم عدة مراجع لديك { $key }، لذا لا يمكن تعديل هذا الاستشهاد هنا.
obsidian-put-cursor = Ibis: ضع المؤشر داخل استشهاد مثل [@key, p. 4] لتعديله.
obsidian-no-note-at = Ibis: لا ملاحظة في { $path }.
obsidian-search-placeholder = ابحث بالمؤلف أو العنوان أو السنة أو المفتاح؛ أضف صفحة مثل p 12
obsidian-edit-placeholder = أضف مرجعًا، أو اضغط Enter لتحديث الاستشهاد
obsidian-key-insert = أدرج
obsidian-key-update = حدّث
obsidian-key-add = أضف آخر
obsidian-key-open = افتح الورقة
obsidian-key-differently = استشهد بطريقة مختلفة
obsidian-link-note = اربط بملاحظته
obsidian-key-keep = احتفظ وواصل البحث
obsidian-key-back = العودة إلى البحث
obsidian-key-cancel = إلغاء
obsidian-chip = { $title }. انقر لتغيير صفحته أو صياغته.
obsidian-remove = أزل
obsidian-page-or-place = الصفحة أو الموضع
obsidian-before = قبله
obsidian-before-example = انظر
obsidian-after = بعده
obsidian-after-example = التشديد مضاف
obsidian-place-kind = نوع الموضع
obsidian-author = المؤلف
obsidian-author-brackets = بين قوسين
obsidian-author-sentence = في الجملة
obsidian-author-none = محذوف
obsidian-add-another = أضف آخر
obsidian-insert = أدرج
obsidian-update = حدّث
obsidian-insert-row = أدرج { $citation }
obsidian-update-row = حدّث إلى { $citation }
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
obsidian-left-out = Ibis: لا يمكن لصيغة الاستشهاد هذه إظهار الصفحة أو الكلمات المحيطة بالاستشهاد، لذا حُذفت.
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
drop-one-file = أفلت ملفًا واحدًا في كل مرة.
drop-unsupported = لا يستطيع Ibis استخدام هذا الملف. أفلت مستندًا أو ملف PDF أو ملف مكتبة: { -library-formats }.
drop-on-library = لإضافة هذه المراجع، افتح المكتبة وأفلت الملف هناك.
home-report-changed = هذا التقرير قديم. تحقّق من المستند مرة أخرى.
home-bib-damaged-at = تعذّرت قراءة مدخل السطر { $line } فترك Ibis الملف كما هو. أصلحه ثم أعد المحاولة.
home-check-document-help = تحقّق من الاستشهادات في مستند أو في تعليقات Python وRust.
home-reveal-file-help = حدّد المستند في مجلده.
home-open-link-help = افتح الرابط في متصفحك.
home-fix-rename-help = استبدل { $from } بـ { $to } في السطر المعروض.
home-check-library-help = قارن الإصدارات التي استشهدت بها مؤخرًا وتحقّق من المعرّفات والأسماء والنسخ المجانية في هذه المكتبة.
home-review-help = راجِع التغييرات قبل كتابتها في الملف.
home-check-document = تحقّق من المستند
reply-compare = تحقّق من الرد على المراجعين…
reply-compare-help = اختر ردًا بصيغة نص عادي أو Markdown لمقارنة الجمل بين علامتي اقتباس مزدوجتين وأرقام الأسطر بهذه المخطوطة.
reply-choose = اختر «تحقّق من الرد على المراجعين» لمقارنة الاقتباسات بهذا الملف النصي.
reply-reveal = أظهر الرد في المجلد
reply-copy = انسخ النص البديل
reply-copy-help = انسخ الصياغة المقترحة وأرقام الأسطر في المصدر. لن يتغير أي من الملفين.
reply-copied = نُسخت الصياغة وأرقام الأسطر.
reply-lines = الأسطر { $first }–{ $last }
reply-location = السطر { $line } من الرد
reply-empty = لم يُعثر على اقتباسات. ضع الجمل المقتبسة بين علامتي اقتباس مزدوجتين.
reply-current = تتطابق جميع الاقتباسات وأرقام أسطرها مع المخطوطة.
reply-review = راجع هذه الاقتباسات بالرجوع إلى المخطوطة. يبدأ ترقيم الأسطر من أول سطر في الملف الأصلي.
reply-lines-unverified = تعذّر التحقق من رقم السطر. راجع أسطر المصدر المعروضة.
reply-unchanged = الصياغة مطابقة
reply-moved = تغيّر رقم السطر
reply-edited = ربما تغيّرت الصياغة
reply-edited-moved = تغيّر رقم السطر وربما تغيّرت الصياغة
reply-ambiguous = يتطابق أكثر من مقطع. راجع المخطوطة.
reply-missing = لم يُعثر على مقطع مطابق. راجع المخطوطة.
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
home-citation-style = نمط الاستشهاد
home-review-pack = راجع الحزمة
home-change-selection = غيّر التحديد
home-open-with = افتح باستخدام…
home-continue-without-files = تابع من دون الملفات
home-pack-total = { $summary } · عدد الملفات { $files } · { $bytes } بايت
home-pack-unresolved = استُبعد استشهاد لم يُعثر عليه — { $key }
pack-withheld = استبعد Ibis { $what } من { $reference } لتجنّب إدراج مسار خاص في الحزمة.
home-pack-excluded = استُبعد من { $file } — { $title }
home-pack-no-files = لا تتوفر مرفقات — { $title }
home-pack-some-files = بعض المرفقات غير متاحة — { $title }
home-edit-pack = حرّر الحزمة
home-pack-format = تنسيق الحزمة
home-pack-folder = مجلد
home-pack-zip = ZIP
home-share-pack = شارك
home-archive-snapshot = ابحث عن لقطة مؤرشفة
home-finding-snapshot = يجري البحث عن لقطة مؤرشفة…
home-no-snapshot = لا توجد في Wayback لقطة لهذا الرابط.
online-archive-requested = قبلت Wayback الطلب. رابط اللقطة غير متاح بعد.
home-open-document = افتح المستند
home-reveal-file = اكشف الملف
home-edit-there = عدّل هذا المرجع في { $library }.
home-copy-file = انسخ الملف
home-file-copied = نُسخت الحزمة. الصقها في رسالة بريد أو محادثة أو مجلد.
home-copy-pack = انسخ
home-list-copied = نُسخت قائمة القراءة. الصقها في أي محادثة أو رسالة بريد.
home-include-reference-files = ملفات المراجع (‎.bib وRIS وCSL-JSON وCSV)
home-copy-hint-text = ينسخ Return قائمة القراءة كنص، لأي محادثة أو رسالة بريد.
home-copy-hint-files = ينسخ Return الحزمة كملف واحد. الصقها في Mail أو Messages أو مجلد في Finder.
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
home-checking = يجري التحقق من الاستشهادات…
home-checking-online = يجري فحص معرّفات DOI عبر الإنترنت…
home-exporting = يجري تصدير المراجع…
home-finishing = تجري صناعة نسخة ثابتة…
home-copying = يجري تجهيز الاستشهاد…
home-packing = يجري بناء حزمة المشاركة…
home-saving = يجري الحفظ…
home-cancelling = يجري الإلغاء…
home-cancelled = أُلغي.
home-done = تم.
home-unsupported-document = اختر ملف نص عادي أو مستند Word أو OpenDocument أو Markdown أو Quarto أو R Markdown أو LaTeX أو Typst، أو ملف شفرة مصدرية بلغة Python أو Rust.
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
home-local-check = تحقّق دون اتصال. فعّل الإجراءات عبر الإنترنت لفحص معرّفات DOI أيضًا.
home-local-first = تحقّق دون اتصال. اختر «{ home-check-document }» لفحص معرّفات DOI أيضًا.
home-incomplete-check = تعذّر التحقق من جزء من المستند.
home-check-marker = علامة استشهاد غير مقروءة
home-check-field = استشهاد بياناته تالفة. أدرجه من جديد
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
home-added-by-ai = طلبات الذكاء الاصطناعي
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
home-exported = حُفظت المراجع.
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
home-finish-live = يحدّث Word أو Writer استشهادات هذا المستند بالفعل. أضف قائمة المراجع هناك. النسخة المنشأة هنا ستُسقط تلك الاستشهادات من القائمة.
home-finish-style = تعذّر على هذا النمط كتابة نسخة ثابتة من هذه الاستشهادات.
home-finish-destination = اختر ملفًا جديدًا من نوع المستند الأصلي نفسه.
home-pages-review = راجع تغييرات أرقام الصفحات…
home-pages-review-help = ابحث عن كل اقتباس في الملفات المرفقة واختر أرقام الصفحات التي تريد تصحيحها في الاستشهادات. سيبقى المستند كما هو.
home-pages-title = الصفحات المطلوب تصحيحها
home-pages-found =
    { $corrections ->
        [0] لا يمكن تصحيح أي صفحة بيقين.
        [zero] لا يمكن تصحيح أي صفحة بيقين.
        [one] يمكن تصحيح صفحة واحدة.
        [two] يمكن تصحيح صفحتين.
        [few] يمكن تصحيح { $corrections } صفحات.
        [many] يمكن تصحيح { $corrections } صفحةً.
       *[other] يمكن تصحيح { $corrections } صفحة.
    } { $unresolved ->
        [0] لم تبقَ أي صفحة مستشهَد بها لتراجعها بنفسك.
        [zero] لم تبقَ أي صفحة مستشهَد بها لتراجعها بنفسك.
        [one] بقي استشهاد واحد لتراجعه بنفسك.
        [two] بقي استشهادان لتراجعهما بنفسك.
        [few] بقيت { $unresolved } استشهادات لتراجعها بنفسك.
        [many] بقي { $unresolved } استشهادًا لتراجعها بنفسك.
       *[other] بقي { $unresolved } استشهاد لتراجعها بنفسك.
    }
home-pages-save = احفظ نسخة بالصفحات المختارة…
home-pages-save-help = قارن كل اقتباس بمصدره ثم اختر الصفحات التي تريد تصحيحها. سيبقى المستند الأصلي كما هو.
home-pages-suffix = صفحات
home-pages-saved =
    { $changed ->
        [zero] حُفظت نسخة دون تصحيح أي صفحة.
        [one] حُفظت نسخة صُحّحت فيها صفحة واحدة.
        [two] حُفظت نسخة صُحّحت فيها صفحتان.
        [few] حُفظت نسخة صُحّحت فيها { $changed } صفحات.
        [many] حُفظت نسخة صُحّحت فيها { $changed } صفحةً.
       *[other] حُفظت نسخة صُحّحت فيها { $changed } صفحة.
    } { $left ->
        [0] صُحّحت كل الصفحات التي عُثر عليها.
        [zero] صُحّحت كل الصفحات التي عُثر عليها.
        [one] بقيت صفحة واحدة لم تخترها كما هي.
        [two] بقيت صفحتان لم تخترهما كما هما.
        [few] بقيت { $left } صفحات لم تخترها كما هي.
        [many] بقيت { $left } صفحةً لم تخترها كما هي.
       *[other] بقيت { $left } صفحة لم تخترها كما هي.
    } { $unresolved ->
        [0] لم تبقَ أي صفحة مستشهَد بها لتراجعها بنفسك.
        [zero] لم تبقَ أي صفحة مستشهَد بها لتراجعها بنفسك.
        [one] بقي استشهاد واحد لتراجعه بنفسك.
        [two] بقي استشهادان لتراجعهما بنفسك.
        [few] بقيت { $unresolved } استشهادات لتراجعها بنفسك.
        [many] بقي { $unresolved } استشهادًا لتراجعها بنفسك.
       *[other] بقي { $unresolved } استشهاد لتراجعها بنفسك.
    }
home-pages-changed = تغيّر المستند أو المكتبة أو أحد الملفات المرفقة منذ المراجعة، لذا لم يُحفظ شيء. راجع الصفحات من جديد.
home-pages-apply = لحفظ نسخة، شغّل الأمر مجددًا مع --apply ومعرّف كل صفحة راجعتها، وحدّد ملفًا جديدًا باستخدام --to.
home-pages-limits = لا يمكن مطابقة الاقتباس إلا إذا كان بجوار الاستشهاد به، وفقط في ملف مرفق يحمل أرقام صفحات مطبوعة. أرفق النسخة البديلة وحدها بالمرجع. يمكنك هنا مراجعة ملفات Word وOpenDocument، لكن لا يمكنك تصحيحها هنا. لا تشمل المراجعة الملفات التي يُضمّنها المستند. احفظ النسخة في مجلد المستند الأصلي نفسه لتعمل روابطها إلى الملفات الأخرى.
home-pages-unresolved = { $key }، الصفحة { $page }: { $why }
home-pages-unresolved-found = { $key }، الصفحة { $page }: { $why } الصفحات التي عُثر فيها على الاقتباس: { $pages }.
home-pages-no-quotation = لا يوجد اقتباس بجوار هذا الاستشهاد لمطابقته.
home-pages-several-references = يشير هذا الاستشهاد إلى عدة مراجع.
home-pages-reference = لا يحدّد المفتاح مرجعًا واحدًا بعينه في المكتبة.
home-pages-not-found = لم يُعثر على الاقتباس في الملفات المرفقة.
home-pages-similar = لم يُعثر إلا على كلمات مشابهة أو بداية الاقتباس.
home-pages-unread = تعذّرت قراءة بعض الصفحات أو الملفات، لذا قد يرد الاقتباس في موضع آخر أيضًا.
home-pages-unknown = لا يبيّن الملف المرفق رقم الصفحة المطبوع في موضع الاقتباس.
home-pages-several-places = يظهر الاقتباس أو رقم صفحته في أكثر من موضع.
home-pages-shortened = الاقتباس مختصر أو معدّل أو أقصر من أن يُطابَق بيقين.
home-pages-unwritable = كُتب رقم الصفحة بطريقة لا يستطيع Ibis تغييرها بأمان.
home-pages-document-kind = صحّح رقم هذه الصفحة بنفسك في المستند.
home-no-citations = ستظهر الاستشهادات الأخيرة هنا بعد أن تستشهد.
home-history-off = سجل الاستشهادات الأخيرة معطّل.
home-cited-group = { $document } · { $app }
home-no-reference-link = تعذّر على Ibis العثور على ملف أو رابط لفتح هذا المرجع.
home-copied = نُسخ الاستشهاد.
home-no-draft = ابدأ استشهادًا في المنتقي، ثم اختر «شارك هذه المراجع».

library-reloading-unnamed = يُعاد تحميل المكتبة…
library-reloaded = أُعيد تحميل { $name }
library-empty-title = لا مراجع في { $name }
library-checking = يجري التحقق من المكتبة…
library-none-chosen = لم تُختر مكتبة
library-references =
    { $count ->
        [zero] لا مراجع
        [one] مرجع واحد
        [two] مرجعان
        [few] { $count } مراجع
        [many] { $count } مرجعًا
       *[other] { $count } مرجع
    }
library-entries-to-check =
    { $count ->
        [zero] لا مدخلات للتحقق
        [one] مدخل واحد للتحقق
        [two] مدخلان للتحقق
        [few] { $count } مدخلات للتحقق
        [many] { $count } مدخلًا للتحقق
       *[other] { $count } مدخل للتحقق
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
reader-page-in-view = الصفحة المعروضة
reader-thumbnails = الصفحات
reader-selection = تم تحديد النص
reader-region = صفحات { $title }
# The PDF reader beside the picker. $index and $count are numbers.
reader-page-of = صفحة PDF { $index } من { $count }
reader-page-unavailable = صفحة PDF { $index } غير متاحة.
reader-printed-page = الصفحة المطبوعة
reader-printed-tip = أدخل الرقم المطبوع على الصفحة
reader-no-matches = لا تطابقات
reader-previous-match = التطابق السابق
reader-next-match = التطابق التالي
reader-close-find = أغلق البحث
reader-recently-cited = استُشهد به مؤخرًا في
reader-open-in-zotero = افتح في Zotero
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
writing-cancel = إلغاء
citations-editor = استشهد من محررك
citations-editor-description = يتيح لمحرر على هذا الحاسوب فتح المنتقي واستلام الاستشهاد الذي تختاره، عبر خاصية Cite as You Write في Better BibTeX. لا تستطيع صفحات الويب استخدامه، ولا يغادر شيء هذا الحاسوب.
citations-editor-words = محرر منفذ عنوان cayw cite as you write vs code vscode better bibtex zotero endpoint port url editor
citations-editor-address = العنوان لمحررك
citations-editor-address-description = الصق هذا في إعداد عنوان Cite as You Write في المحرر. يستطيع أي شخص يملكه فتح المنتقي على هذا الحاسوب؛ وإيقافه ثم تشغيله ينشئ عنوانًا جديدًا.
citations-editor-copy = انسخ العنوان
citations-editor-copied = نُسخ
citations-editor-port-in-use = تعذّر على Ibis فتح منفذ المحرر، لذا المفتاح معطّل.
citations-editor-bad-setting = لا يمكن استخدام نقطة النهاية المحفوظة. أوقفها ثم شغّلها لإنشاء عنوان جديد.
citations-editor-unavailable = عنوان المحرر غير متاح. جرّب فتح Ibis مجددًا.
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
# After the keys held while clicking: ⌘-click, Ctrl+click.
key-source-bibtex = ملف BibTeX
key-source-csl-json = ملف CSL-JSON
key-source-zotero = حقل مفتاح الاستشهاد في Zotero
key-source-zotero-extra = حقل Extra في Zotero
key-source-better-bibtex = Better BibTeX
picker-order-style = الترتيب حسب النمط
key-copy = انسخ
key-add-to-citation = أضف إلى الاستشهاد
key-remove-from-citation = أزل من الاستشهاد
# Quiet feedback, counted on this device only.
delight-library100 = 100 مرجع. بداية جيدة.
delight-library1000 = 1000 مرجع. مكتبة متينة.
delight-library10000 = 10000 مرجع. مكتبة لافتة.
delight-loading = ما زالت مكتبتك تُفتح.
delight-citation = { $count ->
    [1] أول استشهاد
   *[other] الاستشهاد رقم { $count }
    }

ai-apps-group = التطبيقات على هذا الحاسوب
ai-apps-description = اربط Ibis بتطبيقات الذكاء الاصطناعي على هذا الحاسوب.
ai-apps-words = وكلاء ذكاء اصطناعي ربط فصل إزالة إعداد يدوي agents MCP Claude Codex Cursor VS Code Copilot Gemini Antigravity Devin Windsurf LM Studio Zed Cline ChatGPT AI apps connect disconnect remove manual setup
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
ai-apps-failed-detail = تعذّر تغيير اتصال تطبيق الذكاء الاصطناعي. { $detail }
ai-apps-previous-restored = تعذّر استبدال اتصال Ibis في { $app }، لذا أعاد Ibis الاتصال السابق. { $detail }
ai-apps-previous-lost = تعذّر استبدال اتصال Ibis في { $app }، وتعذّر على Ibis إعادة الاتصال السابق. حُفظت نسخة في { $copy }. لإعادة إضافته، شغّل { $command } في طرفية. { $detail }
# Short reasons inside a connection failure. They never quote a file.
ai-apps-cause-permission = رُفض الإذن
ai-apps-cause-read-only = الملف للقراءة فقط
ai-apps-cause-read-only-disk = القرص للقراءة فقط
ai-apps-cause-in-use = برنامج آخر يستخدمه
ai-apps-cause-full = القرص ممتلئ
ai-apps-cause-system = خطأ في النظام { $code }
ai-apps-reveal-config = اكشف ملف التهيئة
ai-apps-search-and-cite = البحث والاستشهاد
refusal-edits-disabled = لا يمكن لهذا التطبيق اقتراح تعديلات على هذه المكتبة. تحقّق من أذوناته في تطبيقات الذكاء الاصطناعي.
recovered-undo-done = اكتمل التراجع في { $file }.
recovered-undo-ready = توقف التراجع قبل تغيير { $file }. يمكنك المحاولة مرة أخرى.
recovered-undo-changed = تغيّرت المكتبة بعد بدء التراجع. راجع المُدخل في { $file }. لن يحاول Ibis التراجع مرة أخرى.
ai-edit-setting = اقتراح تعديلات على هذه المكتبة
ai-edit-setting-line = راجع تغييرات العنوان والسنة في طلبات الذكاء الاصطناعي. يمكنك وحدك تطبيقها.
ai-edit-title = يقترح { $app } تغييرًا على { $key }
ai-edit-applied = طبّقت تغييرًا اقترحه { $app } على { $key }
ai-edit-message = { $library } · { $field }
    قبل التعديل: { $before }
    بعد التعديل: { $after }
ai-edit-apply = تطبيق التعديل
ai-edit-decline = رفض
ai-add-setting = إضافة المراجع
ai-add-setting-line = يطلب Ibis تأكيدك قبل إضافة كل مرجع.
ai-add-verified = وجد الفهرس مرجعًا يطابق هذا المعرّف.
ai-add-manual = أضف المراجع من التطبيقات المُعدّة يدويًا
ai-add-review = طلبات الذكاء الاصطناعي
ai-add-review-count =
    { $count ->
        [zero] لا طلبات من الذكاء الاصطناعي للمراجعة
        [one] طلب واحد من الذكاء الاصطناعي للمراجعة
        [two] طلبان من الذكاء الاصطناعي للمراجعة
        [few] { $count } طلبات من الذكاء الاصطناعي للمراجعة
        [many] { $count } طلب من الذكاء الاصطناعي للمراجعة
       *[other] { $count } طلب من الذكاء الاصطناعي للمراجعة
    }
ai-add-keep = أبقِ
ai-add-remove = أزل
ai-add-keep-all = أبقِ كل الإضافات الموثّقة
ai-add-review-previous = السابق
ai-add-review-next = التالي
ai-add-confirm-title = يريد { $app } إضافة مرجع
ai-add-confirm-message = لم يغيّر هذا الطلب { $library }.
    باختيار «أضف» يُنشأ مدخل جديد للمرجع «{ $reference }».
    { $reason }
ai-add-confirm-yes = أضف
ai-add-confirm-no = لا تضف
ai-add-no-identifier = لم يقدّم التطبيق رقم DOI أو ISBN أو غيرهما، فلم يتمكن Ibis من التحقق من هذا المرجع.
ai-add-online-off = الإجراءات عبر الإنترنت معطّلة، لذا تعذّر على Ibis التحقق من هذا المرجع.
ai-add-no-match = تعذّر على Ibis العثور على سجل فهرسة مطابق.
ai-add-lookup-unavailable = تعذّر على Ibis التحقق من هذا المرجع مع الفهرس.
ai-add-conflicting-title = أعاد الفهرس عنوانًا مختلفًا عن العنوان المقدَّم.
ai-add-receipt = أضاف { $app } { $reference }
ai-add-zotero-authorize = اسأل Zotero
ai-add-zotero-authorized = يمكن لـ Ibis إضافة مراجع إلى Zotero.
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
app-window-picker = منتقي Ibis
app-window-settings = إعدادات Ibis
# Read by screen readers; never the citation.
app-open-link-title = افتح الرابط
# The link follows on its own line.
# The list in System Settings › Privacy & Security that holds the switch, as macOS names it.
# The updater's dialogs. $version and $current are version numbers.
app-update-offer-title = يتوفر تحديث
app-loss = لا يستطيع هذا الناتج عرض { $what } كاملًا.
    .named = لا يستطيع هذا الناتج عرض { $what } كاملًا لـ { $reference }.
app-tray-open = افتح Ibis
app-tray-open-shortcut = افتح Ibis ({ $shortcut })
# The Mac's modifier keys by name, where a menu cannot draw its symbols.
app-tray-retry = حاول مجددًا
app-tray-update = ابحث عن تحديثات…
app-tray-help = المساعدة
app-tray-shortcuts = اختصارات لوحة المفاتيح
app-tray-whats-new = ما الجديد
app-tray-problem = أبلغ عن مشكلة…
app-tray-idea = اقترح فكرة…
app-tray-open-file = افتح { $name }
app-service-needs-passage = حدّد مقطعًا قصيرًا للبحث عن المراجع.
app-service-needs-doi = حدّد معرّف DOI واحدًا للبحث عنه.
app-tray-library = المكتبة
app-tray-version-copy-failed = تعذّر نسخ الإصدار. حاول مجددًا.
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
app-library-zotero-online-only = ملف مكتبة Zotero متاح عبر الإنترنت فقط؛ نزّله إلى هذا الحاسوب أو افتح Zotero
app-library-zotero-cancelled = أُلغيت قراءة Zotero
app-library-zotero-work-limit = تجاوزت قراءة Zotero حدّ عملها
app-library-zotero-newer = قاعدة بيانات Zotero هذه أحدث مما يستطيع Ibis قراءته
app-library-zotero-group-not-found = لم يُعثر على مكتبة مجموعة Zotero مختارة؛ تحقّق من أنك ما زلت عضوًا فيها
app-library-zotero-try-again = تعذّرت قراءة Zotero للتو؛ حاول مجددًا
# $error is one of the sentences above.
# $name is the library’s name; $error is one of the sentences above.
app-library-not-refreshed = تعذّر تحديث المكتبة؛ تُبقى آخر المراجع المحمّلة.
app-command-shared-citation-key = مفتاح الاستشهاد `{ $key }` يخص أكثر من مرجع
app-command-citation-too-large = في هذا الاستشهاد نص كثير جدًا. اختصر حقوله أو أزل بعض المراجع.
app-failure-find-zotero = تعذّر التحقق من Zotero.
app-project-error-invalid-name = أعطِ المشروع اسمًا من 1 إلى 80 حرفًا، دون محارف تحكم.
app-project-error-duplicate-name = يحمل مشروع آخر هذا الاسم بالفعل. اختر اسمًا آخر.
app-project-error-not-found = لم يعد ذلك المشروع متاحًا. اختر مشروعًا مجددًا.
app-project-error-too-many = يستطيع Ibis تذكّر 64 مشروعًا كحد أقصى. أزل مشروعًا قبل إضافة آخر.
app-project-error-invalid = تعريفات المشاريع غير صالحة. تحقّق من الإعدادات.
app-settings-error-unreadable = تعذّرت قراءة ملف الإعدادات أو حفظه.
app-settings-error-newer = كتب إصدار أحدث من Ibis الإعدادات. حدّث Ibis قبل تغييرها.
app-settings-error-read-only = الإعدادات للقراءة فقط. اجعل ملف الإعدادات قابلًا للكتابة قبل إعادة المحاولة.
app-reference-number = المرجع { $number }
app-settings-error-changed = تغيّرت الإعدادات أثناء الحفظ. حاول مجددًا.
app-settings-error-busy = نسخة أخرى من Ibis تحفظ الإعدادات. انتظر حتى تنتهي، ثم حاول مجددًا.
app-settings-error-document-format = اختر نمطًا للمستندات.
app-settings-error-key-format = اختر تنسيق مفاتيح لـ LaTeX وMarkdown وObsidian.
app-project-error-context-unavailable = تعذّرت قراءة قائمة مراجع المستند ونمط استشهاده. حاول مجددًا.
app-project-error-invalid-context = سمِّ قائمة مراجع واحدة ونمط CSL واحدًا كقيم عادية في المستند.
app-project-error-ambiguous-context = يطابق أكثر من مشروع قائمة المراجع ونمط الاستشهاد هذين. اختر مشروعًا باسمه.
session-remove = أزل
session-copy = انسخ قائمة المراجع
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
problem-ris-name = لا يمكن لصيغة RIS تمثيل اسم في هذا المرجع دون تقسيمه عند الفاصلة.
    .named = لا يمكن لصيغة RIS تمثيل اسم في { $reference } دون تقسيمه عند الفاصلة.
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
citation-details-prefix = نص قبله
citation-details-suffix = نص بعده
citation-details-form = اعرض كـ
# Why a citation form is left out of the Show as menu.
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
# The desktop's bundled command. Never execute another program to check its version.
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
online-catalogue-choices = اختر سجلًا من { $source }. احفظ نتائج البحث باستخدام --json ثم استخدم المعرّف الكامل في الأمر ibis add --choice ID --bib refs.bib < results.json.
    { $works }
online-lookup-choices = هذه الأعمال تطابق كلماتك. ابحث عن العمل الذي تقصده بمعرّفه:
    { $works }
online-doi-not-found = { $doi } — لا سجل لهذا DOI في Crossref.
online-doi-unavailable = { $doi } — تعذّر على Ibis التحقق من هذا DOI في Crossref.
online-doi-invalid = { $doi } — هذا ليس DOI صالحًا.
online-doi-updates = { $doi } — يذكر Crossref: { $updates }. اقرأ إشعار الناشر قبل الاستشهاد به.
online-update-notice = إشعار { $update }
online-update-related = { $update } ({ $doi })
later-citation = يستشهد البحث { $doi } المنشور بتاريخ { $published } بالعمل { $cited }. وفقًا لـ Retraction Watch، سُحب هذا العمل بتاريخ { $withdrawn }. تحقّق من كيفية استخدامه في البحث.
later-citation-direct = { $finding } يستشهد مستندك أيضًا بالعمل { $cited } مباشرةً.
later-citation-indirect = { $finding } لم يجد Ibis في مستندك استشهادًا بالعمل { $cited }.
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
review-held-back = { $count ->
    [zero] لم يُحجب أي عنوان.
    [one] لم يُرسل عنوان واحد لأنه يبدو كمسار ملف.
    [two] لم يُرسل عنوانان لأنهما يبدوان كمساري ملفين.
    [few] لم تُرسل { $count } عناوين لأنها تبدو كمسارات ملفات.
    [many] لم يُرسل { $count } عنوانًا لأنها تبدو كمسارات ملفات.
   *[other] لم يُرسل { $count } عنوان لأنها تبدو كمسارات ملفات.
}
# Source status and reading warnings; separate from citation warnings.
source-warning-zotero-newer-than-tested = Zotero أحدث من الإصدار الذي اختُبر معه Ibis هذا. تبدو النتائج صحيحة، لكن حدّث Ibis حين تستطيع.
source-warning-cloud-synced-directory = المكتبة في مجلد متزامن مع السحابة، لذا قد تتأخر التغييرات.
source-warning-citation-keys-unavailable = تعذّرت قراءة مفاتيح Better BibTeX، لذا لا مفتاح للعناصر التي ليس لها حقل Citation Key في Zotero.
source-warning-syntax = تعذّرت قراءة مدخل، لذا يتخطاه Ibis.
source-warning-duplicate-key = يستخدم أكثر من مدخل المفتاح أو المعرّف نفسه، لذا يتخطاها Ibis كلها.
source-warning-repeated-key = يستخدم مدخل سابق المفتاح نفسه، لذا يعتمد Ibis ذلك المدخل كما يفعل LaTeX.
source-warning-field = تعذّر تحويل حقل كاملًا؛ تحقّق من هذا المدخل.
source-warning-work-limit = المكتبة أكبر من أن تُقرأ كاملة.
source-warning-invalid-attachment = رابط مرفق غير صالح.
source-warning-pdfs-not-kept = في هذا المجلد ملفات PDF لم يحفظها Ibis بعد.
choice-use-zotero = استخدم Zotero
choice-library-file = اختر ملف مكتبة…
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
loss-publisher = الناشر
loss-original-publisher = الناشر الأصلي
loss-event = الفعالية
loss-title = العنوان
loss-name = اسم أحد المساهمين
loss-order = ترتيب المراجع
form-normal = الاسم بين قوسين
form-narrative = الاسم في المتن
form-author-only = الاسم فقط
form-year-only = السنة فقط
form-full = المرجع كاملًا
form-bibliography-only = قائمة المراجع
notice-needs-document-context = يرقّم هذا النمط الاستشهادات أو يضع الحواشي عبر المستند كله، وهو ما لا يراه Ibis. تحقّق من النتيجة في مستندك.
notice-reference-entry = هذا هو مدخل المرجع كاملًا.
notice-full-first-note = هذا هو الشكل الكامل الذي تستخدمه الحاشية الأولى؛ والحواشي اللاحقة للعمل نفسه أقصر عادةً.
notice-year-suffix-withheld = يتشارك اثنان من هذه الأعمال المؤلف والسنة. أضف حروف السنة (مثل 2026a و2026b) في مستندك، لأنها تعتمد على قائمة مراجعه كاملة.
notice-input-language-unsupported = لا يتعرّف Ibis على كلمات المحدِّد بهذه اللغة. اكتب الصفحة أو الموضع بالإنجليزية، مثل «p. 12».
undo-removed = أُزيل { $reference }
peek-type = النوع
error-usage = الأمر غير صالح.
error-bad-input = المُدخل غير صالح.
error-timed-out = لم يردّ Ibis في الوقت المحدد.
error-already-delivered = أرسل Ibis هذا الاستشهاد للإدراج بالفعل. تحقّق من المستند قبل إرساله مجددًا.
error-resource-limit = الطلب أو نتيجته أكبر من اللازم.
error-newer-format = كتب إصدار أحدث من Ibis هذه البيانات. حدّث Ibis.
quote-found-printed-page = عُثر عليه في صفحة PDF { $page }، الصفحة المطبوعة { $label }.
quote-found-unknown-page = عُثر عليه في صفحة PDF { $page }. لا يذكر ملف PDF هذا رقم الصفحة المطبوعة، لذا أضفه يدويًا.
quote-found-supplied-page = عُثر عليه في صفحة PDF { $page }. الصفحة المطبوعة غير معروفة. يُستشهد بالصفحة { $label } كما قُدّمت.
quote-found-across-pages = عُثر عليه عبر صفحتي PDF { $page } و{ $next }، الصفحات المطبوعة { $label }.
pdf-index-queued = ملفات PDF · { $queued } في الانتظار، و{ $known } في الانتظار أو مفهرسة بالفعل، و{ $unavailable } غير متاحة.
pdf-index-status = فهرسة PDF · { $waiting } تنتظر، و{ $ready } جاهزة، و{ $failed } فشلت.
pdf-index-ocr = تُعرّف على { $page } من { $total } صفحة في ملف PDF الحالي.
warning-source-field = تعذّر تحويل حقل من حقول { $reference } كاملًا. تحقّق منه في مكتبتك.
warning-sentence-case-expected = يتوقع APA حالة الجملة لعنوان { $reference }. أُبقيت أحرفه الكبيرة كما خُزّنت، لذا تحقّق منها في مستندك.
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
choice-use-zotero-web = استخدم zotero.org…

-proposal-choose-library = استخدم `libraries` لعرض المكتبات المفتوحة القابلة للكتابة، أو اطلب من المستخدم فتح إحداها.
-proposal-edit-input = عدّل الاقتراح وحاول مرة أخرى.
-cli-name-library = حدّد مكتبة باستخدام --file PATH أو --zotero أو --zotero-group ID
about-idea = اقترح فكرة
ai-add-mcp-pending = بانتظار تأكيد المستخدم في Ibis.
ai-add-mcp-writing = يتحقق Ibis من إضافة المرجع إلى المكتبة.
ai-add-mcp-added = أضاف Ibis المرجع.
ai-add-mcp-rejected = أُغلق الطلب دون إضافة المرجع.
ai-add-mcp-removed = أزال المستخدم المرجع المضاف في Ibis.
ai-apps-attachments = اقرأ الملفات
ai-apps-highlights = قراءة تظليلاتك وتعليقاتك
ai-apps-highlights-line = ما ظلّلته وكتبته في ملفات PDF في Zotero. يعمل فقط في المكتبات التي فُعّل فيها خيار «اقرأ الملفات».
ai-apps-highlights-manual = السماح للتطبيقات المُعدّة يدويًا بقراءة تظليلاتك وتعليقاتك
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
libreoffice-addon-change = عدّل الاستشهاد…
libreoffice-addon-save-for-word = احفظ نسخة لـ Word…
libreoffice-addon-step-insert = أضف استشهادًا
libreoffice-addon-step-bibliography = أضف قائمة المراجع
libreoffice-addon-step-refresh = حدّث الاستشهادات
libreoffice-addon-step-change = عدّل الاستشهاد
libreoffice-addon-no-ibis = لم يُثبّت Ibis أو تعذّر على الإضافة العثور عليه. ثبّت Ibis من ibiscite.org ثم حاول مجددًا.
libreoffice-addon-no-picker = تعذّر على Ibis فتح المنتقي. افتح Ibis ثم اضغط اختصاره.
libreoffice-addon-failed = تعذّر على Ibis إكمال العملية. لم يتغيّر شيء.
libreoffice-addon-selection = ضع المؤشر في المتن أو في حاشية سفلية ثم حاول مجددًا.
libreoffice-addon-not-in-citation = ضع المؤشر داخل استشهاد ثم حاول مجددًا.
libreoffice-addon-kept-edited = غيّرت استشهادًا أو قائمة المراجع يدويًا، لذا تركها Ibis كما هي. ليكتبها Ibis من جديد، اختر «حدّث الاستشهادات».
libreoffice-addon-restore-edited = غيّرت استشهادًا أو قائمة المراجع يدويًا، لذا تركها Ibis كما هي. هل تريد استبدال تغييراتك بما يكتبه Ibis؟
libreoffice-addon-kept-held = ترك Ibis استشهادًا أو قائمة المراجع كما هي لأن نصها يحتوي على تغيير ينتظر القبول أو الرفض أو على حاشية أو صورة. عالِج ذلك أولًا، ثم اختر «حدّث الاستشهادات».
libreoffice-addon-copied = يوجد نص يشبه استشهادًا لكنه غير قابل للتحديث، لذا تركه Ibis كما هو. يلصق LibreOffice الاستشهاد المنسوخ نصًا عاديًا. حيث تريده قابلًا للتحديث، استشهد بالمرجع من جديد.
libreoffice-addon-file-kept = لم يتمكن Ibis من جعل الاستشهادات في هذا الملف قابلة للتحديث في Writer. اختر «حدّث الاستشهادات» قبل حفظه بتنسيق آخر.
libreoffice-addon-word-plain = الاستشهادات في ملف Word نص عادي لأن Ibis لم يتمكن من إبقائها قابلة للتحديث. احفظ المستند مجددًا قبل إغلاقه. إذا لم يُجدِ ذلك، فاحفظه بتنسيق ‎.odt الذي يبقيها قابلة للتحديث.
libreoffice-addon-word-beside = الملف السابق لهذا الحفظ ما زالت استشهاداته قابلة للتحديث. احتفظ به Ibis بجانب هذا الملف:
libreoffice-addon-word-held = في ملف Word، أحد الاستشهادات أو قائمة المراجع نص عادي لأنه يحتوي على حاشية أو صورة أو حقل. ما زال قابلًا للتحديث في المستند المفتوح. لإبقائه كذلك، احفظ المستند أيضًا بتنسيق ‎.odt.
libreoffice-addon-format-plain = لا يدعم تنسيق الملف هذا الاستشهادات القابلة للتحديث، لذا فهي نص عادي في الملف. لإبقائها قابلة للتحديث، احفظ المستند أيضًا بتنسيق ‎.odt أو ‎.docx.

home-check-library = افحص المكتبة
home-pack-numbered = مرقّم
home-share-link = شارك كرابط
home-share-link-help = يحفظ Ibis الحزمة في هذا المجلد السحابي ويفتح قائمة المشاركة. تنشئ الخدمة السحابية رابطًا يتيح لكل من يملكه فتح الحزمة بما فيها ملفات PDF.
home-include-pdfs = تضمين المرفقات
home-checking-identifiers = جارٍ فحص معرّفات DOI وISBN…
home-checking-names = جارٍ طلب أسماء أكمل من ORCID…
home-checking-free-copies = جارٍ البحث عن نسخ مجانية…
home-free-copy = نسخة مجانية من «{ $title }»
home-twice = «{ $title }» موجود أكثر من مرة في هذه المكتبة
home-twice-keys = «{ $title }» موجود أكثر من مرة في هذه المكتبة: { $keys }
home-uploading = جارٍ رفع الحزمة…
home-uploaded-gist = أُنشئ Gist سرّي يضم { $files } من الملفات. لا يظهر في القوائم العامة، لكن بإمكان كل من يملك الرابط قراءته.
home-upload-draft = إنشاء مسودة على { $account }
home-upload-gist = إنشاء Gist سرّي
home-review-gist = سيتلقى { $account } الملفات النصية أدناه. لا يمكن تضمين ملفات PDF في Gist. يمكن لأي شخص لديه الرابط قراءة هذا الـ Gist غير المدرج.
home-review-draft = سيتلقى { $account } مسودة غير منشورة. لن يراها سواك حتى تنشرها. أدرج فقط الملفات المسموح لك بمشاركتها.
home-upload-setup = أضف رمز وصول في الإعدادات › المكتبات › الخدمات عبر الإنترنت.
home-upload-open = فتح في الخدمة
home-upload-unknown = تعذر على Ibis تأكيد الرفع. راجع مسوداتك أو ملفات Gist قبل بدء رفع آخر. لن يعيد Ibis المحاولة تلقائيًا.
home-upload-partial = أنشأ Zenodo المسودة، لكن تعذر على Ibis تأكيد كل الملفات. افتح المسودة وراجع محتواها قبل المتابعة.
home-upload-changed = تغيّر الحساب أو الحزمة. راجع الحزمة مجددًا قبل الرفع.
home-upload-limit = تتجاوز هذه الحزمة حدود الخدمة. راجع حزمة أصغر.
home-zenodo-token-help = أنشئ رمز Zenodo بنطاق deposit:write فقط
home-uploaded-zenodo = أُنشئت مسودة في Zenodo تضم { $files } من الملفات. لا يراها سواك. افتحها وأضف المؤلفين، وعندما تصبح جاهزة اضغط «نشر» في Zenodo.
home-check-hint = { $finding }. { $hint }
home-check-near = هل تقصد { $keys }؟
home-check-candidate = ربما تقصد { $work }.
home-fix-add = أضف إلى { $file }
home-fix-rename = استخدم { $key }
home-fix-renamed = يستشهد { $document } الآن بـ { $key }.
home-check-trial = قد ينقص رقم التجربة { $number } رقم واحد. يتكون الرقم في هذا السجل من { $digits } خانات
home-rename-files = أعد تسمية المرفقات…
home-free-pdfs = احصل على ملفات PDF مجانية…
home-library-kind-zotero = مكتبة Zotero
home-library = المكتبة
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
home-library-unread = { $count ->
    [zero] كل المدخلات مقروءة
    [one] تعذّرت قراءة مدخل واحد
    [two] تعذّرت قراءة مدخلين
    [few] تعذّرت قراءة { $count } مدخلات
    [many] تعذّرت قراءة { $count } مدخلًا
   *[other] تعذّرت قراءة { $count } مدخل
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
picker-flag-zotero-line = يصنّف Zotero هذا العمل على أنه مسحوب. اقرأ الإشعار قبل الاستشهاد به.
picker-online-free-copy = ابحث عن نسخة مجانية
picker-online-held = موجود في { $library }
picker-online-held-unnamed = موجود في مكتبتك
picker-online-not-held = ليس في مكتباتك بعد
picker-online-choose = نتائج من الإنترنت. اختر المرجع الذي تقصده.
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
reason-settings-unavailable = تعذّر على Ibis قراءة الإعدادات أو حفظها الآن. لم يتغيّر شيء. حاول مجددًا.
shortcuts-hyprland = الصق هذا السطر في إعدادات Lua في Hyprland لفتح Ibis باستخدام Super+I.
    { $binding }
shortcuts-hyprland-copy = نسخ اختصار Hyprland
shortcuts-hyprland-manual = الضبط في Hyprland
updates-available-body = افتح الإعدادات لتثبيته.
verify-not-checked = لم يُفحص
verify-author = المؤلف الأول مختلف
verify-limit = لم يُفحص لبلوغ حد الاستعلامات عبر الإنترنت لهذا الطلب
verify-path = لم يُفحص عبر الإنترنت لأن العنوان يبدو كمسار ملف
verify-retracted = مسحوب
verify-concern = صدر بشأنه بيان قلق
word-pane-go-to-bibliography = انتقل إلى قائمة المراجع
word-pane-document-preferences = تفضيلات المستند
word-pane-more-actions = المزيد من الإجراءات
word-pane-adopt-zotero = هل تريد السماح لـ Ibis بإدارة استشهادات Zotero وقائمة المراجع في هذا المستند وتحديثها؟
word-pane-adopt-confirm = استخدام Ibis
word-pane-refusal-zotero-confirmation = يدير Zotero هذه الاستشهادات. اختر «حدّث الاستشهادات» في Ibis للتبديل.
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
settings-online-services-help = لا يرسل Ibis بيانات إلا إلى الخدمات المفعّلة، وفقط عند البحث عن مرجع أو التحقق منه أو إضافته. عند تفعيل الإجراءات عبر الإنترنت، يُبحث عن روابط البرامج والوسائط في مصدرها: PyPI أو npm أو CRAN أو GitHub أو Zenodo أو YouTube أو Vimeo أو Spotify أو Apple Podcasts.
settings-permissions-access = الوصول
settings-word-refresh-blocked = يلزم تحديث وظيفة Word الإضافية · يمنع macOS وصول Ibis إلى مجلد Word. يفتح «إظهار الملفات» كلا المجلدين. اسحب ملف ibis-word.xml الجديد فوق القديم، واختر «استبدال»، ثم أعد تشغيل Word.
settings-word-show-files = إظهار الملفات
settings-updates-managed = يتولى { $value } تحديث Ibis. حدّث Ibis كما تحدّث حزم { $value } الأخرى.
settings-updates-damaged = لم يطابق التنزيل بيانات الإصدار، فأزاله Ibis. حاول لاحقًا.
settings-updates-folder-locked = يتعذّر على Ibis الكتابة في مجلده. احصل على الإصدار الجديد من صفحة الإصدارات.
settings-updates-held = كان { $value } يستخدم ملفات Ibis، فتعذّر تثبيت التحديث. حاول مجددًا.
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
settings-keys-more-footer = تجد الأوامر التي بلا اختصار دائمًا في «{ -commands-name }». عيّن اختصارًا لما تستخدمه كثيرًا. ولإزالة اختصار، اضغط Backspace أثناء تعيينه.
settings-state-on = مفعّل
settings-state-paused = متوقف مؤقتًا
settings-backup = نسخ الإعدادات الاحتياطية
settings-source-status = حالة المصدر الذي يبحث فيه Ibis.
settings-backup-folder = مجلد النسخ الاحتياطي
settings-backup-folder-line = يحفظ نسخة من إعداداتك في مجلد تختاره، مثل مجلد في iCloud Drive أو Dropbox أو OneDrive. تعرضها عليك حواسيبك الأخرى ولا يتغيّر شيء قبل موافقتك.
settings-backup-folder-short = احفظ إعداداتك في مجلد متزامن يمكن لحواسيبك الأخرى استخدامه.
settings-backup-folder-none = غير محدد
settings-backup-folder-waiting = إعدادات أحدث في الانتظار
settings-backup-folder-choose = اختر مجلدًا…
settings-backup-folder-change = غيّر المجلد…
settings-backup-folder-stop = أوقف
settings-backup-folder-missing = مجلد النسخ الاحتياطي مفقود. يُستأنف النسخ عند عودته أو اختيار مجلد آخر.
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
settings-kept-bib-failed = لم يُكتب الملف. سيحاول Ibis مجددًا أثناء استخدامك أداة الاختيار.
settings-kept-bib-changed = لم يُكتب الملف لأنه تغيّر خارج Ibis أو كتبه إصدار أقدم من Ibis.
settings-kept-bib-review = ما الذي يغيّره استبدال الملف
settings-kept-bib-replace = استبدل الملف
settings-kept-bib-replace-line = يكتب Ibis نسخته من جديد، ويبقى الملف الحالي بجانبها باسم آخر.
settings-kept-bib-stop = أوقف التحديث
settings-kept-bib-stop-line = يبقى الملف في مكانه ويتوقف Ibis عن إعادة كتابته.
settings-obsidian-help = فعّل الخزنة لتثبيت إضافة Ibis وتشغيلها فيها، ثم أعد فتحها في Obsidian. يزيل التعطيل الإضافة ويُبقي إعداداتها. يفحص Ibis الخزائن التي يسردها Obsidian فقط.
settings-obsidian-words = Obsidian خزنة إضافة Markdown ملاحظات إضافات المجتمع
settings-obsidian-none = لم يجد Ibis خزنة يمكنه فتحها. افتح خزنة أو أنشئها في Obsidian ثم عُد إلى هنا وفعّل Ibis لها.
settings-found-in = افتح في { $app }
settings-manager-endnote = EndNote
settings-manager-jabref = JabRef
settings-manager-mendeley = Mendeley
settings-use-found = استخدم
settings-found-title = الموجود على هذا الحاسوب
settings-welcome-try-again = حاول مجددًا
settings-welcome-tip-several = استشهد بعدة مراجع
settings-welcome-tip-several-line = يضيف الورقة المحددة لتبحث عن التالية.
settings-welcome-tip-peek = معاينة سريعة
settings-welcome-tip-peek-line = اعرض المرجع كاملًا وافتح ملف PDF الخاص به.
settings-welcome-tip-format = غيّر التنسيق
settings-welcome-tip-format-line = APA وChicago ومفاتيح LaTeX وغيرها مع مثال يتحدّث فورًا.
settings-welcome-tip-commands = الأوامر
settings-welcome-tip-commands-line = ابحث بالاسم عن أي وظيفة أخرى في Ibis.
settings-welcome-home-mac = يبقى Ibis في شريط القائمة. اضغط اختصارك في أي تطبيق أو انقر على الطائر.
settings-welcome-home-windows = يبقى Ibis في منطقة الإعلام. اضغط اختصارك في أي تطبيق أو انقر على الطائر.
settings-welcome-home-linux = يبقى Ibis في الخلفية. اضغط اختصارك في أي تطبيق أو افتح Ibis من «الأنشطة».
settings-welcome-finish = تم
settings-welcome-try-open = جرّب
settings-welcome-library-title = مراجعك
settings-welcome-library-none = لم يُختر شيء بعد
settings-welcome-library-later = يمكنك تجربة استشهاد أولًا والاختيار لاحقًا.
settings-welcome-choices-title = أين مراجعك؟
choice-previous-zotero-line = مكتبة Zotero التي استخدمتها مع Ibis سابقًا
choice-zotero-line = تبقى مراجعك في Zotero، مفتوحًا كان أو مغلقًا
choice-zotero-found-line = عُثر عليه على هذا الحاسوب. تبقى مراجعك في Zotero.
choice-zotero-web-line = تُقرأ عبر الإنترنت دون تطبيق Zotero
choice-file-line = ‏BibTeX أو RIS أو EndNote. يبقى الملف في مكانه. وفي مجلد ملفات PDF، يضيف Ibis ملف ‎.bib يسردها.
choice-new-file-line = ملف ‎.bib جديد في مجلد تختاره. يمكن لأي برنامج لإدارة المراجع فتحه.
choice-manager-line = أتريد جمع الأوراق وتنظيمها؟ استخدم برنامجًا لإدارة المراجع مثل Zotero، وهو مجاني. يعمل Ibis معه.
choice-manager-link = الحصول على Zotero
settings-welcome-try-done = ويعمل بالطريقة نفسها في مستنداتك.
settings-welcome-try-done-title = أنشأت استشهادك الأول
settings-welcome-try-step-open = اختر { settings-welcome-try-open }
settings-welcome-try-step-type = اكتب «Shannon» للعثور على ورقة
settings-welcome-try-step-cite = اضغط على { $value } للاستشهاد بها
settings-welcome-moves-title = ماذا يمكنني أن أفعل أيضًا؟
settings-welcome-preview-title = هكذا يبدو استشهادك
settings-welcome-writing-latex-line = يحتوي مستندك على مفتاح الورقة. وينشئ LaTeX الاستشهاد منه عند كل تجميع.
settings-welcome-writing-markdown-line = يحتوي مستندك على مفتاح الورقة. وينشئ Pandoc الاستشهاد منه عند التصدير.
settings-welcome-writing-google-docs-line = مع شريط Ibis الجانبي يمكن تحديث الاستشهادات لاحقًا. وبدونه تكون نصًا عاديًا.
settings-welcome-cite = ضع المؤشر في مستندك واضغط على { $value }.
settings-welcome-cite-unset = أعدّ الاختصار، ثم اضغط عليه والمؤشر في مستندك.
settings-welcome-choose = اختر مراجعك
recommended-title = الإعدادات الموصى بها
recommended-all-on = كلها مفعّلة
recommended-except = كلها مفعّلة، عدا: { $value }
recommended-turns-on = يفعّل: { $value }
recommended-why-online = يبحث فقط عن المعرّف أو العنوان الذي تطلبه، ويتحقق من سحب الأوراق الجديدة.
recommended-why-recent = يعيد ما استشهدت به مؤخرًا. ويُحفظ على هذا الكمبيوتر.
recommended-why-learn = يقدّم الأوراق التي تستشهد بها كثيرًا. ولا يُرسل شيء.
recommended-why-login = يعمل الاختصار فور تسجيل الدخول.
settings-libreoffice-help = يفتح «أضف إلى LibreOffice» إضافة Ibis في LibreOffice الذي يطلب موافقتك قبل التثبيت. أعد تشغيل LibreOffice بعد ذلك. في Writer يدرج المنتقي استشهادات قابلة للتحديث، وتضيف قائمة Ibis قائمة المراجع وتحدّث جميع الاستشهادات. لمشاركة مستند مع من يستخدم Word، اختر «احفظ نسخة لـ Word» من تلك القائمة. تُحفظ الاستشهادات بطريقة Zotero.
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
demo-explain-word-line = يمكنك إدراج استشهادات قابلة للتحرير من المنتقي أو اللوحة الاختيارية.
demo-explain-word-shortcut = الاختصار
demo-explain-word-shortcut-line = فعّل اللصق والاستشهادات القابلة للتحرير في Word. على Mac، اسمح لـ Ibis بالتحكم في Word.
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
demo-step-bibliography-hint = اضغط هذا المفتاح، ثم اختره من القائمة.
demo-step-commands = افتح الأوامر
demo-step-commands-hint = كل الأوامر في قائمة واحدة قابلة للبحث.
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
mcp-add-instructions = استخدم add_reference لاقتراح مرجع جديد. تتطلب كل إضافة تأكيد المستخدم في Ibis.
mcp-add-description = اقترح مرجعًا جديدًا باستخدام DOI أو معرّف arXiv أو ISBN أو معرّف PubMed أو حقول CSL-JSON. حتى عند وجود تطابق في الفهرس، تنتظر الإضافة تأكيد المستخدم في Ibis. لا تتغير المراجع الموجودة.
mcp-append-description = اقترح مرجعًا لملف .bib لمشروع محفوظ، ما لم يوقف صاحبه الإضافات. استخدم اسم المشروع الدقيق وقيمة ref من نتائج البحث. يؤكد المستخدم الإضافة في Ibis.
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
mcp-error-locator = تعذّرت قراءة الموضع. اكتبه مثل «p. 12» أو «12-14» أو «section 7.1.5».
mcp-error-empty-output = لم ينتج نص لهذه العناصر. جرّب صيغة أو تنسيقًا أو نمطًا آخر.
mcp-error-limit = يجب أن تكون limit عددًا صحيحًا موجبًا. الحد الأقصى للنتائج هو { $limit }.
mcp-error-unknown-argument = لا تقبل { $tool } الوسيطة «{ $name }». الوسيطات المقبولة: { $names }.
mcp-error-format = اختر قيمة format من الآتي: { $formats }.
mcp-error-text = يجب أن تكون { $name } نصًا.
mcp-error-affix = تتجاوز { $name } ألف حرف. اختصرها إلى كلمات قليلة.
mcp-error-quotation-lost = العنصر { $number } اقتباس ولا يُظهر هذا التنسيق أو النمط موضعه. اختر ما يعرض الصفحات.
mcp-error-number-minimum = يجب أن تكون { $name } عددًا صحيحًا غير سالب.
mcp-error-stale-reference = تغيّر المرجع بعد ظهوره في البحث. ابحث مجددًا وتأكد أنه المقصود.
mcp-error-attachment-text = قراءة الملفات متوقفة لهذه المكتبة. راجع إذن قراءة الملفات لهذا التطبيق والمكتبة في الإعدادات › تطبيقات الذكاء الاصطناعي.
mcp-error-highlights = قراءة تظليلات المستخدم وتعليقاته متوقفة. راجع الإعدادات › تطبيقات الذكاء الاصطناعي › قراءة تظليلاتك وتعليقاتك لهذا التطبيق.
mcp-error-disconnected = تم قطع اتصال هذا التطبيق بـ Ibis. أخبر المستخدم أنه يمكنه إعادة توصيله من الإعدادات › تطبيقات الذكاء الاصطناعي في Ibis. حتى ذلك الحين، لا تقتبس من الذاكرة أو من رسائل سابقة في المحادثة.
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
mcp-error-outputs-disabled = «اقتراح الإدراجات والتصديرات» معطّل لتطبيق الذكاء الاصطناعي هذا في إعدادات Ibis.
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
cli-evidence-help = يتطلب ‎--evidence إدخالات الجدول بصيغة JSON، مع حقول attachment وpdf_page وquote في كل إدخال.
cli-evidence-row = لم يُعثر على إدخال واحد مطابق. حدّد رقمه باستخدام ‎--row N. يجب أن يكون لكل إدخال رقم صف فريد.
cli-find-in-words = اكتب نص البحث في 200 حرف كحد أقصى.
cli-records-too-large = تتجاوز سجلات الإدخال القياسي 1 MiB. أرسل سجلات أقل كل مرة.
cli-bibliography-needs-style = يتطلب ‎--bibliography نمطًا. حدّده باستخدام ‎--style أو ‎--format بقيمة نمط.
cli-styles-limit = يجب أن تكون قيمة ‎--limit بين 1 و20000.
cli-request-help = يجب أن يتضمن الإدخال القياسي كائن JSON واحدًا من نوع CitationRequest. راجع ibis schema cite
cli-request-app-output = احذف output من طلب JSON عند اختيار التنسيق بـ ‎--for-app.
cli-records-help = يجب أن يتضمن الإدخال القياسي مصفوفة JSON واحدة من سجلات CSL-JSON. راجع ibis schema records
cli-recording-time = استخدم توقيتًا واحدًا مثل ‎12:34 أو ‎1:02:03 لتسجيل له رابط مدعوم على YouTube أو Vimeo.
cli-location-page = استخدم مرجعًا له رابط HTTPS عام مباشر إلى ملف ‎.pdf بلا استعلام. عدّ الصفحات من بداية الملف.
cli-location-text = استخدم مقتطفًا قصيرًا من صفحة ويب لها عنوان HTTPS عام بلا استعلام أو جزء مرجعي.
cli-id-help = يجب أن يكون ‎--id معرّف مرجع بصيغة JSON كما يعرضه ibis search --json.
cli-key-option-owner = ضع ‎--{ $flag } بعد المفتاح المعني.
cli-key-option-repeated = تكرّر ‎--{ $flag } للمفتاح «{ $key }».
cli-locator-unreadable = تعذّرت قراءة ‎--locator «{ $locator }». استخدم مثلًا «p. 12» أو «12-14» أو «section 7.1.5».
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
cli-warning-repeated-key = يستخدم مدخل سابق «{ $key }» بالفعل، لذا يعتمد Ibis ذلك المدخل كما يفعل LaTeX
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
document-unmatched =
    { $more ->
        [0] تعذّرت مطابقة هذه المراجع. احتفظنا ببياناتها المحفوظة: { $titles }.
       *[other] تعذّرت مطابقة هذه المراجع. احتفظنا ببياناتها المحفوظة: { $titles } و{ $more } غيرها.
    }
home-check-page-range = تقع الصفحة المستشهد بها خارج نطاق الصفحات المسجّل للمرجع { $key }.
check-comment-markers = اقتصر التحقّق على الاستشهادات بين معقوفين مثل ‎[@key, p. 12] في التعليقات.
cli-check-markers-pandoc = اقرأ علامات استشهاد Pandoc مثل ‎[@key, p. 12].
cli-check-markers-office = اقرأ الاستشهادات الحية وعلامات استشهاد Pandoc مثل ‎[@key, p. 12].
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
cli-check-field = بيانات استشهاد يحدّثه Word أو Writer تالفة. أدرجه من جديد
cli-check-too-long = توقفت القراءة هنا لكبر النص أو تعقيده
cli-check-missing = لا توجد مكتبة مفتوحة تحوي هذا المرجع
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
cli-authorities-marked-insert = في Word ضع المؤشر في موضع الجدول واختر مراجع › إدراج جدول المراجع القانونية.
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
cli-check-quote-unchecked = لم يُتحقق من الاقتباس. تعذّرت قراءة نص المرفق. شغّل ibis attachments لهذا المرجع لمعرفة ما إذا كانت هناك ملفات خارج مجلد المكتبة.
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
preview-open = افتح PDF
preview-passage-missing = لم يعثر Ibis على الصفحة التي فيها كلماتك. تحقق من الصفحة قبل الاستشهاد بها.
preview-passage-partly = هذا الملف طويل، لذلك لم يفحص Ibis كل صفحاته. قد ترد كلماتك في صفحة أخرى أيضًا.
preview-passage-several = ترد كلماتك في عدة صفحات ({ $count }). تأكد من أن هذه هي الصفحة التي تريدها.
preview-passage-unplaced = لم يعثر Ibis على الصفحة التي فيها كلماتك. أدخل الصفحة التي تريد الاستشهاد بها.
preview-recent = افتح PDF…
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
preview-find-incomplete = البحث غير مكتمل
preview-no-matches = لا توجد نتائج
preview-no-text = هذه الصفحة صورة بلا نص
preview-page-text = نص الصفحة
preview-fit-width = ملاءمة العرض
preview-actual-size = الحجم الفعلي
preview-zoom-in = تكبير
preview-zoom-out = تصغير
preview-zoom-reset = إعادة ضبط التكبير
preview-go-to-page = انتقل إلى صفحة
preview-unlinked = اختر المرجع لملف PDF هذا.
preview-link = ربط بمرجع
preview-link-search = ابحث في المراجع
preview-link-create = إضافة مرجع جديد من «{ $title }»
preview-link-confirm = ربط
preview-link-create-confirm = إنشاء وربط
preview-link-cancel = إلغاء
preview-link-empty = لا توجد مراجع مطابقة
preview-link-missing = كان ملف PDF هذا مرتبطًا بمرجع «{ $title }» الذي لم يعد Ibis يعثر عليه.
preview-link-changed = كان ملف PDF هذا مرتبطًا بمرجع «{ $title }» الذي تغيّرت بياناته.
preview-link-unavailable = يتعذّر على Ibis فتح مكتبتك الآن، لذلك هذه القائمة فارغة.
preview-link-file = لديه ملف PDF هذا
preview-link-id = المعرّف مطابق
preview-link-title = العنوان مطابق
preview-cite = استشهد
preview-cite-page = استشهد بهذه الصفحة
preview-cite-range = استشهد بالصفحات { $label }
preview-cite-through-page = استشهد حتى هذه الصفحة
preview-since-cited = من آخر استشهاد لك حتى هذه الصفحة
preview-cite-selection = استشهد بالتحديد
preview-copy-selection = نسخ
preview-copy = نسخ
preview-two-languages = لغتان
preview-use-original = استخدام كنص أصلي
preview-compare-translation = مقارنة الترجمة بالأصل
preview-original = الأصل
preview-translation = الترجمة
preview-show-original = عرض الأصل
preview-show-translation = عرض الترجمة
preview-original-ready = أبقِ هذه الكلمات محددة. حدّد الترجمة في ملف PDF آخر واختر «{ preview-compare-translation }».
preview-original-needed = حدّد المقطع الأصلي في ملف PDF آخر واختر «{ preview-use-original }».
preview-different-pdf = اختر الترجمة من ملف PDF مختلف.
preview-copy-with-citation = نسخ الاقتباس
preview-review-scan = مراجعة النص المتعرّف عليه
preview-recognized = نص متعرّف عليه
preview-error-print = تعذّرت طباعة ملف PDF هذا
preview-error-scan = تعذّر التعرّف على النص في هذه الصفحة
preview-share = مشاركة
preview-open-in = افتح في…
preview-open-elsewhere = فتح في تطبيق آخر
preview-open-library-file = فتح ملف المكتبة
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
preview-page-indicator = ص. { $label } · صفحة PDF رقم { $page } من { $count }
preview-page-unknown = صفحة PDF رقم { $page } من { $count } · بلا رقم مطبوع
preview-page-not-citable = أدخل صفحة أو نطاقًا، مثل 12 أو 12–15 أو xii.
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
preview-error-evidence = لم يعد هذا الصف يطابق مقطعًا واحدًا. ربما تغيّرت المكتبة أو ملف PDF. تحقّق من المصدر مجددًا.
preview-error-page = تعذّر رسم هذه الصفحة
preview-error-image = جزء من هذه الصفحة أكبر من أن يُرسم
preview-inferred = فهرس مستخرج من العناوين
preview-choose-file = اختر ملف PDF…
preview-copied = تم النسخ
preview-no-printed-page = لا توجد صفحة تحمل الرقم المطبوع { $page } في ملف PDF هذا
preview-several-printed-pages = تحمل عدة صفحات الرقم المطبوع { $page }
preview-go-to-pdf-page = انتقل إلى الصفحة { $page } من ملف PDF
preview-shortcuts = في المعاينة
preview-zoom = التكبير والتصغير
preview-pdf-page = صفحة PDF رقم { $page }

home-local-save = حفظ
home-local-title = العنوان
home-local-author = المؤلف
home-local-year = السنة
home-local-notes = الملاحظات
home-local-cite = انسخ الاستشهاد
home-local-undo = تراجع عن { $action }
home-local-name = الاسم
home-local-all = الكل
home-local-filter = التصفية والفرز
home-library-selection = المحدّد { $selected } من { $total }
home-library-by = حسب { $field }
home-local-sort = الفرز
reading-week-title = أسبوع من القراءة
reading-week-filter = العلامات التي تحتوي على تعليقات فقط
reading-week-empty = لا يوجد تمييز أو تسطير مطابق في ملفات PDF خلال الأيام السبعة الماضية.
reading-week-limited = لم تظهر كل العلامات. يعرض Ibis أحدث 100 علامة مطابقة كحد أقصى.
home-local-date-added = تاريخ الإضافة
home-local-relevance = الصلة بالبحث
home-local-with-pdf = مع ملف PDF
home-local-without-pdf = بدون ملف PDF
home-local-import = استورد ملفات…
home-local-back = رجوع
home-local-empty = لا توجد مراجع هنا بعد
home-local-no-matches = لا توجد مراجع مطابقة
home-local-clear-filters = مسح عوامل التصفية
home-local-select-all = تحديد الكل (حتى ١٠٠٠)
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
cli-set-cited = قارن KEY بالاستشهادات الأخيرة على هذا الحاسوب. استخدم ملف CSL-JSON جديدًا لإصدار المكتبة
cli-set-confirm = استخدم رمز المعاينة لإنشاء المجموعة أو حفظ المرجع الذي راجعته

settings-matching = الإعدادات المطابقة لعبارة «{ $value }»
settings-clear-query = مسح البحث
shortcuts-configure = إعداد الاختصار…
home-review-next = راجع التالي
home-previous-evidence = الدليل السابق
home-next-evidence = الدليل التالي
home-recheck = أعد الفحص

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
record-aliases = مفاتيح الاستشهاد السابقة
record-empty-name = أدخل اسمًا أو أزل هذا الصف.
record-empty-title = أدخل عنوانًا.
record-invalid-date = أدخل سنة أو تاريخًا مثل 2026-05 أو 2026-05-21 أو نصًا مثل «قيد النشر».
record-invalid-doi = أدخل معرّف DOI كاملًا مثل 10.1234/river.
record-invalid-key = أدخل مفتاح استشهاد صالحًا.
record-duplicate-key = يستخدم مرجع آخر هذا المفتاح. اختر مفتاحًا مختلفًا.
record-length = اختصر النص وأزل أي محارف فارغة.

intake-review = مراجعة المراجع
intake-folder = اختيار مجلد…
intake-changed = تغيّر ملف أو مكتبتك. أعاد إيبيس القراءة. راجع القائمة المحدّثة قبل الحفظ.
intake-pending = لم يُبحث عنه بعد
intake-no-title = هذا المرجع بلا عنوان.
intake-folder-empty = لم يعثر إيبيس في هذا المجلد على مراجع أو ملفات PDF يمكن قراءتها.
intake-unreadable = تعذّرت قراءة هذا الإدخال. تحقّق من التنسيق وعلامات الترقيم.
intake-limit = تعذّرت قراءة كل المحتوى. جرّب ملفات أقل أو أصغر حجمًا.
intake-repeat = يظهر مرتين في هذه القائمة بتفاصيل مختلفة
intake-key = يستخدم مرجع آخر مفتاح الاستشهاد نفسه، لذا سيحصل هذا المرجع على مفتاح جديد
intake-unread = تعذّرت قراءتها
intake-more = مراجع أخرى
intake-decisions = بحاجة إلى مراجعة
intake-incoming = المرجع الوارد
intake-save-count = حفظ { $count }
intake-count-review = للمراجعة: { $count }
intake-count-new = الجديدة: { $count }
intake-count-held = الموجودة في مكتبتك: { $count }
intake-count-unread = تعذّرت قراءتها: { $count }
intake-no-pdf = ملفات PDF التي تعذّر فتحها: { $count }.
intake-existing = موجود في مكتبتك
intake-alike = يشبه مرجعًا موجودًا لديك
intake-guess = عُثر عليه بكلماته. تأكد من أنه المرجع الصحيح
intake-new = الجديدة
intake-rest = { $count ->
    [zero] لا مراجع أخرى
    [one] مرجع واحد آخر
    [two] مرجعان آخران
    [few] { $count } مراجع أخرى
    [many] { $count } مرجعًا آخر
   *[other] { $count } مرجع آخر
 }
intake-rest-reason = { $saves ->
    [0] لن يُحفظ أي منها.
   *[other] سيُحفظ منها: { $saves }.
 }{ $left ->
    [0] {""}
   *[other] { " " }المتروك منها لأنه موجود في مكتبتك أو يحتاج إلى قرارك: { $left }. استورد الملف مجددًا لتظهر هذه أولًا
 }
intake-saved = المراجع المحفوظة: { $count }
intake-save-to = احفظ في { $library }
intake-zotero-limit = يحفظ Ibis في Zotero ما يصل إلى { $count } من المراجع في المرة الواحدة. اختر عددًا أقل.
intake-skipped = تخطّى إيبيس الملفات أو المجلدات التي تعذّرت قراءتها محليًا.

search-unread-still-reading = { $count } من ملفات PDF (القراءة جارية)
search-unread-too-large = { $count } من ملفات PDF (الحجم كبير جدًا)
search-unread-could-not-open = { $count } من ملفات PDF (تعذّر فتحها)
search-unread-outside-library = { $count } من ملفات PDF (خارج مجلد المكتبة)
search-unread-switched-off = { $count } من ملفات PDF (القراءة متوقفة)
search-unread-line = لم يبحث Ibis في { $reasons }.
search-no-matches-reading = لا نتائج حتى الآن. { $coverage }
search-no-matches-partial = لا نتائج في المحتوى الذي شمله البحث. { $coverage }

home-check-bib-case-duplicate = تختلف مفاتيح المراجع في حالة الأحرف فقط ({ $key } و{ $current })
home-check-bib-not-closed = يوجد في السطر { $line } من قائمة المراجع مدخل غير مغلق
cli-check-bib-case-duplicate = تختلف مفاتيح المراجع في حالة الأحرف فقط ({ $key } و{ $current })
cli-check-bib-not-closed = يوجد في السطر { $line } من قائمة المراجع مدخل غير مغلق
bib-export-untitled = مرجع بلا عنوان

document-style-back = للرجوع، اختر { $style } مرة أخرى.

home-pack-ris-date-shortened = اختصر ملف References.ris تاريخ نشر «{ $title }» أو حذفه.

cli-share-ris-dates-shortened = اختصر RIS تاريخ نشر { $keys } أو حذفه.

home-check-open-library = تم التحقق بالرجوع إلى المكتبة المفتوحة.

home-check-bibliography = تم التحقق بالرجوع إلى { $files }.
check-unread-files = { $count ->
    [zero] لم تُقرأ ملفات مضمّنة: { $files }.
    [one] لم يُقرأ الملف المضمّن: { $files }.
    [two] لم يُقرأ الملفان المضمّنان: { $files }.
    [few] لم تُقرأ الملفات المضمّنة التالية: { $files }.
    [many] لم تُقرأ الملفات المضمّنة التالية: { $files }.
   *[other] لم تُقرأ الملفات المضمّنة التالية: { $files }.
}

loss-publication-date = تاريخ النشر

source-warning-key-case = يختلف مفتاحا الاقتباس في حالة الأحرف فقط. احتفظ Ibis بالمرجعين.

home-export-short-dates = { $count ->
    [zero] لم يتغير أي تاريخ نشر.
    [one] اختصر RIS تاريخ نشر واحدًا أو حذفه.
    [two] اختصر RIS تاريخَي نشر أو حذفهما.
    [few] اختصر RIS تواريخ النشر أو حذفها في { $count } مراجع.
    [many] اختصر RIS تواريخ النشر أو حذفها في { $count } مرجعًا.
   *[other] اختصر RIS تواريخ النشر أو حذفها في { $count } مرجع.
}

home-check-changed = تغيّر { $key } منذ حفظ المراجع
home-check-key-changed = قد يشير { $key } الآن إلى مرجع آخر
home-check-not-in-set = لا يوجد { $key } في المراجع المحفوظة
home-check-keyless-not-in-set = أحد المراجع المستشهد بها غير موجود في المراجع المحفوظة
home-check-twice-in-set = يرد { $key } مرتين في المراجع المحفوظة
home-check-uncompared = تعذّرت مقارنة { $key } بالمراجع المحفوظة
revision-entry = { $key } · { $detail }
revision-saved = عند الحفظ: { $saved }.
revision-empty = لم يُحفظ الإصدار أو التاريخ أو معرّف DOI.
revision-unavailable = تعذّر تحديد نسخة محفوظة واحدة قابلة للقراءة لهذا المفتاح.
revision-not-cited = لم يُستشهد بهذا المفتاح في المستند.
revision-recent = { $title } ({ $key }) · استشهدت مؤخرًا بـ { $cited }. وفي مكتبتك الآن { $current }.
revision-save = احفظ إصدار المكتبة في مجموعة جديدة…
revision-save-help = احفظ هذا المرجع وحده في ملف CSL-JSON جديد. تبقى استشهاداتك ومجموعاتك الحالية كما هي.
revision-filename = المرجع المنقّح
revision-saved-new = حُفظ إصدار المكتبة في مجموعة مراجع جديدة.
revision-unavailable-now = لا يوجد استشهاد حديث مطابق أو تغيّر المرجع. افحص المكتبة مجددًا.
revision-changed = عند الحفظ: { $saved }. في مكتبتك الآن: { $current }.
revision-version = الإصدار { $value }
revision-no-version = بلا إصدار
revision-date = بتاريخ { $value }
revision-no-date = بلا تاريخ
revision-doi = DOI { $value }
revision-no-doi = بلا DOI
home-compare-set = قارن مع { $file }
home-compare-set-help = اعرف أي المراجع المستشهد بها تغيّرت منذ حفظ { $file }. لن تتغيّر ملفاتك.
home-compared-set = تمت المقارنة مع { $file }. لم تتغيّر ملفاتك.
home-set-unreadable = تعذّر على Ibis قراءة المراجع المحفوظة. صدّرها مجددًا أو اختر «تحقّق من المستند».
home-check-free-copy = التحقّق باستخدام نسخة مجانية…
home-check-free-copy-help = راجع ما سيُرسل إلى Unpaywall قبل التحقّق من الاقتباس.
home-free-copy-submit = إرسال معرّف DOI والبريد الإلكتروني
home-back-to-check = العودة إلى فحص المستند
home-back-to-check-help = افحص المستند مجددًا على هذا الكمبيوتر.
free-copy-disclosure = سيرسل Ibis معرّف DOI ‏{ $doi } وعنوان بريدك الإلكتروني { $email } إلى Unpaywall. إذا توفّر ملف PDF مجاني، فسيطلبه Ibis من الموقع المضيف ويتحقّق من الاقتباس على هذا الكمبيوتر ثم يتخلّص من الملف. يبقى الاقتباس على هذا الكمبيوتر.
free-copy-unchecked = لم يُفحص الاقتباس. تعذّر على Ibis الحصول على النسخة المجانية أو قراءة ما يكفي منها.
free-copy-unavailable = لم يُفحص الاقتباس. لا يتوفّر في Unpaywall ملف PDF مجاني لهذا المعرّف.
free-copy-inconclusive = وجد Ibis صياغة مشابهة في النسخة المجانية، لكنّه لم يتمكّن من التحقّق من الاقتباس كاملًا. قارنه بالنسخة التي تستشهد بها.
free-copy-not-found = لم يجد Ibis هذه الصياغة في النسخة المجانية. راجع النسخة التي تستشهد بها.
free-copy-multiple = يظهر الاقتباس في عدة صفحات من النسخة المجانية. راجع المقطع والنسخة التي تستشهد بها.
free-copy-unknown-page = وجد Ibis الاقتباس في النسخة المجانية، لكن تعذّر التحقّق من رقم الصفحة المطبوع. راجع النسخة التي تستشهد بها.
free-copy-found = وجد Ibis الاقتباس في النسخة المجانية (ص. { $pages }). تحقّق من أرقام الصفحات في النسخة التي تستشهد بها.
cli-free-copy-confirm = للموافقة، كرّر الأمر بالاقتباس نفسه وأضف --confirm-free-copy { $token }
home-key-pages = أظهر صفحة
