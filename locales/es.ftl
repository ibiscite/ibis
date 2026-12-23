## Ibis en español. Traducción automática aún sin revisar por una persona
## que domine el idioma (decisión 0080). Los mensajes que faltan se muestran
## en inglés. es.from.json registra el texto en inglés del que se tradujo
## cada mensaje. `node scripts/translations.mjs stale es` enumera aquellos
## cuyo texto en inglés ha cambiado desde entonces.

# Ibis’s words, for the command line, agents (MCP) and the app (#1675).
# The engine returns codes; each code has one sentence here, which every front
# end shows. A `.cli`, `.agent` or `.app` attribute says what to do next in that
# front end. Ids come from the codes’ wire names, and a test fails on a code
# without words or words without a code. People’s words, not the engine’s
# (design principle 12), and typographic apostrophes.

-library-formats = BibTeX, BibLaTeX, CSL-JSON, RIS, CSV o EndNote XML
# The list of every command (Cmd+K or Ctrl+K, and >): one name wherever it is mentioned.
-commands-name = Comandos

## Engine errors: what went wrong, by code.

error-usage = El comando no es válido.
error-bad-input = La entrada no es válida.
error-timed-out = Ibis no respondió a tiempo.
error-already-delivered = Ibis ya envió esta cita para insertarla. Comprueba el documento antes de volver a enviarla.
error-not-found = No se encontraron coincidencias.
error-source-unavailable = No se ha podido leer una biblioteca.
    .app = Inténtalo de nuevo.
error-resource-limit = La solicitud o el resultado superan el tamaño máximo.
error-newer-format = Estos datos proceden de una versión más reciente de Ibis. Actualiza Ibis.
error-internal = Ibis no pudo completar la operación.
    .app = Inténtalo de nuevo.
error-cancelled = Se canceló la solicitud.

## Why, when the code alone cannot say.

reason-unknown-style = No hay ningún estilo con ese nombre.
reason-unknown-output = Ningún formato de salida tiene ese identificador.
reason-unknown-locale = Ese idioma para las citas no está disponible.
reason-duplicate-key = Más de una entrada de la biblioteca usa esta clave de cita. Ibis omite todas esas entradas. Asigna una clave distinta a cada una.
reason-damaged-entry = Ibis no pudo leer la entrada que usa esta clave de cita en la biblioteca y la omitió.
    .app = Corrige la entrada en tu biblioteca.
reason-ambiguous-key = Varias referencias utilizan esta clave de cita.
    .app = Asigna una clave distinta a cada referencia en tu biblioteca.
reason-missing-key = Esta referencia no tiene clave de cita.
    .app = Elige un estilo de cita.
reason-missing-file = El archivo de la biblioteca se movió, cambió de nombre o se eliminó.
    .app = Localiza el archivo de la biblioteca.
reason-file-read-timeout = Se agotó el tiempo para leer el archivo de la biblioteca.
reason-online-only-file = El archivo solo está disponible en línea.
    .app = Descárgalo en este equipo e inténtalo de nuevo.
reason-file-changing = El archivo de la biblioteca aún se está guardando.
    .app = Vuelve a intentarlo cuando termine de guardarse el archivo.
reason-file-permission = Ibis no tiene permiso para abrir el archivo de la biblioteca.
    .app = Comprueba los permisos del archivo y vuelve a intentarlo.
reason-app-missing = No se encontró la app Ibis.
reason-not-ibis = El programa que has indicado no es la app Ibis.
reason-no-answer = La app Ibis se inició pero no respondió.
reason-online-actions-off = Las acciones en línea están desactivadas. Activa «{ settings-online-actions }» en Ajustes → { settings-libraries }.
reason-online-service-off = El servicio en línea necesario está desactivado. Actívalo en Ajustes → { settings-libraries } → { settings-online-services }.
reason-unpaywall-email-missing = Unpaywall necesita tu dirección de correo electrónico. Añádela en Ajustes → { settings-libraries } → { settings-online-services }.
reason-online-service = El servicio en línea no pudo responder. Vuelve a intentarlo más tarde.
reason-online-offline = Ibis no pudo acceder a Internet. Comprueba tu conexión y vuelve a intentarlo.
reason-online-limited = El servicio en línea limitó las consultas de Ibis. Espera un minuto e inténtalo de nuevo.
reason-online-not-found = Ibis no pudo encontrar una referencia para esa búsqueda.
reason-online-input = Introduce una URL pública, un identificador admitido o una cita jurídica, un título, una frase de búsqueda o una referencia BibTeX, RIS o CSL-JSON.
reason-online-pdf = Ibis no pudo leer este PDF local. Comprueba que esté descargado y se pueda abrir.
reason-online-zotero = Zotero no pudo guardar la referencia. Abre Zotero e inténtalo de nuevo.
reason-ai-adding-disabled = Añadir referencias está desactivado para esta app de IA en los ajustes de Ibis.
reason-addition-duplicate = Ya hay una referencia que coincide en la biblioteca o pendiente de confirmación.
reason-addition-changed = La referencia o la biblioteca ha cambiado antes de que Ibis pudiera terminar.
reason-zotero-add-authorization = Abre Zotero 10 y autoriza Ibis en Ajustes › Apps de IA. Elige “Permitir siempre” en Zotero para poder añadir referencias.
reason-online-bib = Ibis no pudo modificar ese archivo BibTeX. Elige un archivo .bib en el que puedas escribir y comprueba que la entrada siga igual.
reason-settings-read-timeout = Se agotó el tiempo de espera al leer los ajustes de la biblioteca en Ibis.
reason-no-library-chosen = Aún no has elegido una biblioteca en Ibis en este equipo.
    .app = Elige una biblioteca.
reason-zotero-update-needed = Actualiza Zotero a la versión 10 para usar tu biblioteca en Ibis.
reason-zotero-sharing-off = Zotero está abierto pero no comparte tu biblioteca con otras apps.
reason-zotero-profile-needed = Zotero está cerrado e Ibis necesita saber cuál de sus perfiles leer.
    .app = Abre Zotero o elige un perfil.
reason-zotero-needs-opening = Tu biblioteca de Zotero no se puede leer mientras Zotero esté cerrado.
reason-zotero-not-found = No se ha encontrado ninguna biblioteca de Zotero en este equipo.
reason-zotero-no-space = No hay suficiente espacio libre para leer la biblioteca de Zotero con Zotero cerrado.
    .app = Libera algo de espacio o abre Zotero.
reason-zotero-reference-needed = Elige una referencia de una biblioteca de Zotero.
reason-zotero-pdf-missing = Ibis no pudo encontrar el PDF de esta referencia.
reason-zotero-pdf-choice-needed = Esta referencia tiene varios PDF. Elige uno por su clave de adjunto.
reason-csv-template = La primera fila de este archivo CSV no coincide con la plantilla de Ibis. Debe indicar una columna para el tipo y otra para el título. Las demás columnas deben figurar en la plantilla.
    .app = Cambia los nombres de las columnas en la primera fila. La plantilla CSV de la guía de compatibilidad de Ibis muestra cómo se llaman.
reason-library-cut-short = La clave no está entre las entradas que leyó Ibis. La biblioteca supera el límite de 200 000 entradas, así que la clave podría estar en la parte que quedó por leer.
    .app = Divide la biblioteca en archivos más pequeños.
reason-unknown-format = Ibis no puede leer el formato de este archivo. Los formatos compatibles son { -library-formats }.
    .app = Elige otro archivo.
reason-duplicate-record = Dos registros de la solicitud tienen el mismo identificador. Ibis considera que 1 y “1” son el mismo identificador y no sabe a cuál te refieres.
reason-rejected-record = Uno de los registros de la solicitud no es válido en CSL-JSON. Ibis no citará ninguno para evitar dejar ese registro fuera.
reason-no-attachment-text = Ibis no puede leer el texto del adjunto. Puede ser un enlace, un archivo sin indexar en Zotero o un archivo dañado, ausente o incompatible.
reason-no-pdf-text = Este PDF no contiene texto en el que buscar. Puede ser un documento escaneado que necesite reconocimiento óptico de caracteres (OCR).
reason-pdf-indexing = Ibis está preparando el texto de este PDF. Comprueba el estado de la indexación y vuelve a abrir el adjunto.
reason-import-format = Elige un archivo BibTeX, RIS o EndNote XML.
reason-no-such-pages = El adjunto no contiene texto para esas páginas o Ibis no sabe dónde empiezan.
reason-quote-not-found = No se han encontrado esas palabras juntas en una página del PDF. Comprueba el texto o busca un fragmento más corto.
reason-quote-needs-pdf = Elige un PDF adjunto del que quieras citar un fragmento.
reason-quote-multiple-pages = Estas palabras aparecen en varias páginas del PDF. Elige una página o introduce un fragmento más largo.
reason-page-images-unavailable = Aquí no se pueden mostrar imágenes de las páginas. Ibis solo genera imágenes de páginas de PDF en un Mac con Ibis instalado.
reason-destination-exists = Ya hay algo con ese nombre. Elige otro nombre o lugar. Ibis nunca lo reemplaza.
reason-destination-unwritable = Ibis no pudo escribir en esa ubicación. Elige una carpeta que exista, en la que tengas permiso de escritura y cuyo disco tenga espacio disponible.
reason-document-citations = Ibis no pudo leer y resolver todas las claves de cita. Ejecuta ibis check en el manuscrito para ver los detalles.
reason-no-document-citations = Ibis no encontró marcadores de cita con clave. Añade una cita como [@key, p. 12] en Markdown o Quarto, o indica qué claves quieres compartir.
reason-source-not-found = Ibis no pudo iniciar un adaptador de fuente con ese nombre.
reason-source-manager-closed = El gestor de referencias está cerrado. Esta fuente necesita que esté abierto para leer la biblioteca.
reason-source-library-needed = Varias de las bibliotecas del gestor de referencias están abiertas, por lo que Ibis necesita saber cuál leer.
reason-source-library-not-found = Ninguna de las bibliotecas abiertas del gestor de referencias tiene ese nombre.
reason-source-permission = El sistema operativo no permitió que Ibis solicitara su biblioteca al gestor de referencias.
reason-source-failed = El adaptador de la fuente no pudo leer la biblioteca. Es posible que haya fallado, se haya detenido, haya tardado demasiado o haya devuelto una respuesta incompatible con Ibis.

## The reading list page in a pack of references (#1953).
app-share-page-title = Lista de lectura
app-share-page-import = Importa References.bib en Zotero, EndNote u otro gestor de referencias para cargar estas referencias.
app-share-page-ris = Importa References.ris en un gestor de referencias compatible con RIS.

## What a citation could not say in full.

warning-source-field = No se pudo convertir completamente un campo de { $reference }. Compruébalo en tu biblioteca.
warning-sentence-case-expected = En APA, el título de { $reference } debe usar las mayúsculas de una oración normal. Ibis ha respetado las mayúsculas de tu biblioteca. Revísalas en el documento.
loss-locator = la página o ubicación
loss-prefix = el texto anterior a la cita
loss-suffix = el texto posterior a la cita
loss-author-suppression = el autor omitido
loss-rich-text = el formato del texto
loss-order = el orden de las referencias
notice-needs-document-context = Este estilo numera las citas o añade notas a lo largo de todo el documento. Ibis no tiene acceso al documento completo. Comprueba el resultado en tu documento.
notice-reference-entry = Esta es la referencia bibliográfica completa.
notice-full-first-note = Esta es la forma completa de la primera nota. Las notas posteriores sobre la misma obra suelen ser más breves.
notice-year-suffix-withheld = Dos de estas obras coinciden en autor y año. Añade las letras al año en tu documento, como 2026a y 2026b, ya que dependen de la lista de referencias completa.
notice-input-language-unsupported = Ibis no reconoce los localizadores en este idioma. Indica la página o la ubicación en inglés, por ejemplo, “p. 12”.

## Citation forms, by their one name.

form-normal = Nombre entre paréntesis
form-narrative = Nombre en la frase
form-author-only = Solo el nombre
form-year-only = Solo el año
form-full = Referencia completa
form-bibliography-only = Lista de referencias

## Why a library skipped a record or asks for a field to be checked. `.field`
## is used when the source names the field.

cause-not-closed = nunca se cierra
cause-no-key = no tiene clave de cita
cause-missing-value = un campo no tiene valor
    .field = { $field } no tiene valor
cause-unbalanced = faltan llaves o comillas de apertura o cierre en un campo
    .field = faltan llaves o comillas de apertura o cierre en { $field }
cause-unexpected-text = tiene texto donde debería estar un campo
    .field = { $field } tiene texto que Ibis no puede leer
cause-unknown-type = Ibis no reconoce el tipo de entrada
cause-conflicting = tiene valores de campo repetidos o contradictorios
    .field = { $field } aparece más de una vez
cause-wrong-cells = tiene más o menos celdas que la primera fila
cause-missing-field = un campo obligatorio está vacío
    .field = { $field } está vacío
cause-no-start = hay campos antes de la primera línea TY
cause-string-definition = una definición @string no se puede leer
cause-unreadable = no se puede leer
cause-abbreviation = un campo contiene una abreviatura que no está definida o que no se puede desarrollar
    .field = { $field } contiene una abreviatura que no está definida o que no se puede desarrollar
cause-date = una fecha no se puede leer en su totalidad
    .field = no se ha podido leer { $field } como una fecha completa
cause-names = no se puede leer una lista de nombres
    .field = los nombres en { $field } no se pueden leer
cause-role = una función no tiene equivalente en CSL, por lo que se ha registrado a esas personas como colaboradoras
    .field = { $field } no tiene equivalente en CSL, por lo que se ha registrado a esas personas como colaboradoras
cause-link = un enlace es privado o no es una dirección web, por lo que queda fuera
    .field = { $field } es privado o no es una dirección web, por lo que se omite
cause-inheritance = falta una referencia cruzada o se ha producido un ciclo de referencias
    .field = { $field } apunta a una entrada que falta o forma un ciclo de referencias
cause-inheritance-limit = Ibis alcanzó su límite de lectura de entradas vinculadas
    .field = { $field } alcanza el límite de Ibis para leer entradas vinculadas
cause-too-large = un campo es demasiado grande para leer
    .field = { $field } es demasiado grande para leer
cause-identifier = un identificador no es válido
    .field = { $field } no es un identificador válido
cause-language = Ibis no reconoce el idioma
    .field = { $field } nombra un idioma que Ibis no reconoce
cause-tex-command = usa un comando TeX que Ibis no reconoce y conserva tal como está escrito
cause-unknown-field = el formato no admite uno de los campos y se ha omitido
    .field = el formato no admite { $field } y se ha omitido
cause-value = un valor no se puede leer tal como está escrito
    .field = { $field } no se puede leer como está escrito

## The command line’s own sentences about a refusal.

app-file-dialog-title = Elige una biblioteca
app-file-dialog-formats = { -library-formats }

## The app’s native windows and dialogs, and its words about other apps.

app-window-picker = Selector de Ibis
app-window-settings = Ajustes de Ibis
picker-native-settings-libraries = Bibliotecas
picker-native-settings-paste-access = Permiso para pegar
picker-native-settings-give-back = Restaurar el portapapeles después de pegar
picker-native-settings-give-back-description = Un segundo después de pegar, Ibis restaura lo que habías copiado si macOS le permite leer el portapapeles sin preguntar. Se excluyen las contraseñas, el contenido que otras apps marcan como privado y el texto copiado en Ibis. Si una app tarda en leer el portapapeles, podría recibir el contenido anterior.
picker-native-settings-give-back-words = portapapeles restaurar contenido anterior historial gestor
picker-native-settings-library-description = Elige en qué biblioteca busca Ibis.
picker-native-settings-picker = Selector
picker-native-edit-menu = Edición
picker-native-redo = Rehacer
picker-native-cut = Cortar
picker-native-copy = Copiar
picker-native-paste = Pegar
picker-native-select-all = Seleccionar todo
picker-native-login-item-remove = Eliminar ítem de inicio
picker-native-window-menu = Ventana
picker-native-close-window = Cerrar ventana
picker-native-help-menu = Ayuda
picker-native-paste-step-return = Vuelve a tu documento y abre Ibis de nuevo. Pulsa Retorno para intentarlo otra vez.
picker-native-shortcut-needs-modifier =
    { $platform ->
        [windows] Incluye Ctrl o Alt. Mayús por sí sola no basta.
       *[other] Incluye Control, Opción o Comando. La tecla Mayúsculas por sí sola no basta.
    }
picker-native-copy-diagnostics = Copiar diagnóstico
picker-native-diagnostics-copied = Se ha copiado el diagnóstico. No contiene títulos, claves ni rutas de archivos.
# Read by screen readers; never the citation.
app-window-notice = Aviso de Ibis
app-open-link-title = Abrir enlace
app-open-link-copied = Ibis no pudo abrir el navegador. Se copió el enlace. Pégalo en tu navegador.
# The link follows on its own line.
app-open-link-failed = Ibis no pudo abrir el navegador. Abre este enlace en el navegador:
# The list in System Settings › Privacy & Security that holds the switch, as macOS names it.
app-paste-list-before-27 = Accesibilidad
app-paste-list-since-27 = Control de dispositivos y acceso a datos
# A change an AI app proposes for the library. $title and $label name the reference.
# Why an addition was refused. $field names a field. $count and $kib are numbers.
-proposal-ask-again = Pídele a la app que creó la propuesta que vuelva a proponer el cambio.
-proposal-choose-library = Usa `additions` para ver en qué bibliotecas abiertas se puede escribir o pide al usuario que abra una.
-proposal-edit-input = Revisa la propuesta y vuelve a intentarlo.
refusal-unknown-proposal = Ninguna propuesta tiene este identificador.
    .app = Abre «Añadido por IA» en Ajustes para actualizar la lista.
refusal-proposal-unreadable = El archivo de esta propuesta no se puede leer.
    .app = { -proposal-ask-again }
refusal-store-unreadable = Ibis no pudo leer la carpeta de propuestas. Comprueba que Ibis tenga permiso para leerla y vuelve a intentarlo.
refusal-not-saved = La propuesta no se pudo guardar junto a los ajustes de Ibis. Comprueba que Ibis pueda escribir allí y vuelve a intentarlo.
refusal-too-many = Ya hay { $count } propuestas pendientes.
    .app = Confirma o rechaza una propuesta pendiente para poder recibir otra.
refusal-too-large = El tamaño máximo de una propuesta es de { $kib } KiB.
refusal-decided = Esta propuesta ya se ha aplicado o rechazado.
refusal-cancelled = { home-cancelled }
refusal-invalid = La propuesta contiene un campo que no se puede usar.
refusal-invalid-field = `{ $field }` no se puede utilizar en una propuesta.
refusal-no-target = Elige a qué biblioteca quieres añadir la referencia.
refusal-unknown-library = La biblioteca indicada no está abierta.
refusal-unknown-reference = La referencia no está en ninguna biblioteca abierta. Vuelve a buscarla.
refusal-library-kind = Elige una biblioteca BibTeX o Zotero para añadir referencias.
    .app = Elige una biblioteca BibTeX o Zotero para la nueva referencia.
refusal-already-in-library = { reason-addition-duplicate }
refusal-not-open = La biblioteca no está abierta en Ibis.
    .app = Abre la biblioteca de la propuesta en Ibis y vuelve a intentarlo.
refusal-changed = { reason-addition-changed }
    .app = { -proposal-ask-again }
refusal-folder-changed = La carpeta de PDF o su bibliografía han cambiado mientras Ibis registraba los PDF. Vuelve a ejecutar el comando.
refusal-key-taken = Otra entrada ya usa esta clave de cita. No se han guardado cambios.
    .app = { -proposal-ask-again }
refusal-no-free-key = Todas las claves de cita propuestas ya se usan en esta biblioteca.
refusal-damaged = Ibis conserva el archivo intacto porque no puede leer alguna de sus entradas.
    .app = Consulta la biblioteca en busca de entradas con formato incorrecto.
refusal-string-conflict = Ambos archivos definen la misma @string de manera diferente, por lo que Ibis no los fusiona.
    .app = Corrige las definiciones para que coincidan y vuelve a fusionar los archivos.
refusal-repeated = Dos entradas del archivo tienen esta clave de cita.
    .app = Asigna a cada entrada una clave única en el archivo de la biblioteca.
refusal-unreadable = El archivo de la biblioteca no se puede leer como texto.
    .app = Comprueba que el archivo de la biblioteca todavía esté en su lugar y sea legible.
refusal-backup-failed = No se pudo escribir una copia de seguridad del archivo. No se cambió nada.
    .app = Comprueba que Ibis pueda escribir en su carpeta de ajustes y que haya espacio libre en el disco. Después, vuelve a intentarlo.
refusal-not-written = No se pudo escribir el archivo. No se cambió nada.
    .app = Comprueba que se pueda escribir en el archivo de la biblioteca y que haya espacio libre en el disco y vuelve a intentarlo.
refusal-not-downloaded = No se pudo descargar ninguno de los PDF gratuitos. No se cambió nada.
    .app = Puede que los sitios muestren el PDF solo en su página web. Abre el enlace de la referencia para guardarlo tú.
refusal-adding-disabled = { reason-ai-adding-disabled }
refusal-zotero-authorization = { reason-zotero-add-authorization }
refusal-zotero-write = { reason-online-zotero }
refusal-lookup-off = Las acciones en línea están desactivadas, por lo que Ibis no puede buscar este identificador.
    .app = Activa «Acciones en línea» en Ajustes → { settings-libraries } o indica un título.
refusal-lookup-not-found = Ningún registro de catálogo coincide con este identificador.
refusal-lookup-unavailable = { reason-online-service }
refusal-zotero-read-only = Solo tienes permiso de lectura en este grupo de Zotero. Elige «Mi biblioteca» o un grupo que puedas editar.
refusal-kept-by-better-bibtex = Better BibTeX reescribe este archivo de Zotero, por lo que Ibis no lo cambia.
    .app = Haz el cambio en Zotero o elige un archivo .bib en el que solo escriba Ibis.

# The updater's dialogs. $version and $current are version numbers.
app-update-question-title = ¿Buscar actualizaciones automáticamente?
app-update-question = Ibis puede buscar versiones nuevas en GitHub varias veces al día. Solo solicita un archivo pequeño. GitHub recibe tu dirección IP y la versión de Ibis. Ibis no envía datos de tu biblioteca e instala las actualizaciones únicamente con tu permiso.
app-update-check-automatically = Buscar automáticamente
app-update-not-now = Ahora no
app-update-offer-title = Hay una actualización disponible
app-update-offer = Ibis { $version } está disponible. Tienes la versión { $current }.
app-update-offer-steps = Ibis descargará la actualización, verificará su firma, la instalará y se reiniciará.
app-update-offer-question = ¿Instalar esta actualización y reiniciar Ibis?
app-update-later = Más tarde
app-update-install = Instalar y reiniciar
app-update-cancel = Cancelar
app-update-install-failed = No se pudo instalar la actualización. Inténtalo más tarde. Si Ibis ya no se abre, descarga la última versión de GitHub y vuelve a instalarla.
app-updates-title = Actualizaciones

## The app’s own sentence about a citation.

app-loss = Este formato no admite todo lo siguiente: { $what }.
    .named = Este formato no admite todo lo siguiente en { $reference }: { $what }.
app-project-warning =
    { $state ->
        [missing] { $key } falta en { $name }.
        [repeated] { $key } aparece más de una vez en { $name }.
        [may-name-another] Puede que { $key } corresponda a otra referencia en { $name }.
       *[could-not-check] No se pudo comparar { $key } con { $name }.
    }
app-tray-open = Abrir Ibis
app-tray-open-shortcut = Abrir Ibis ({ $shortcut })
# The Mac's modifier keys by name, where a menu cannot draw its symbols.
app-key-control = Control
app-key-option = Opción
app-key-shift = Mayúsculas
app-key-command = Comando
app-tray-choose = Elegir archivo…
app-tray-zotero = Zotero
app-tray-retry = Volver a intentar
app-tray-settings = Ajustes…
app-tray-update = Buscar actualizaciones…
app-tray-help = Ayuda
app-tray-quit = Salir de { $name }
app-tray-shortcuts = Atajos de teclado
app-tray-whats-new = Novedades
app-tray-problem = Informar de un problema…
app-tray-idea = Sugerir una idea…
app-tray-reset = Restablecer posición de la ventana
app-tray-fix-library = Resolver en Ibis…
app-tray-open-file = Abrir { $name }
app-service-needs-passage = Selecciona un pasaje breve para buscar referencias.
app-service-needs-doi = Selecciona un DOI para consultarlo.
app-tray-library = Biblioteca
app-tray-no-library = Aún no hay biblioteca
app-tray-opening = Abriendo { $name }…
app-tray-reading = Leyendo { $name }…
app-tray-count = { $name } · { $count } referencias
app-tray-count-one = { $name } · 1 referencia
app-tray-zotero-newer = Zotero requiere una versión más reciente de Ibis
app-tray-file-missing = { $name } se ha trasladado o no está disponible
app-tray-file-unreadable = { $name } no se pudo leer
app-tray-file-format = { $name } no es un archivo de biblioteca compatible
app-tray-file-csv = Para abrir { $name }, usa la plantilla CSV de Ibis
app-tray-file-too-large = { $name } ocupa más de 64 MiB
app-tray-file-invalid = { $name } no contiene referencias válidas
app-tray-zotero-sharing = Zotero no comparte tu biblioteca
app-tray-zotero-profile = Elige qué perfil de Zotero leer
app-tray-zotero-missing = No se ha encontrado ninguna biblioteca de Zotero
app-tray-zotero-closed = Abre Zotero para leer tu biblioteca
app-tray-zotero-no-space = Libera espacio o abre Zotero para leer tu biblioteca
app-tray-zotero-group-missing = No se ha encontrado una de las bibliotecas de grupo de Zotero seleccionadas
app-tray-zotero-work-limit = Se ha agotado el tiempo de espera al leer la biblioteca de Zotero
app-tray-not-updated = { $name } no se pudo actualizar
app-tray-not-opened = { $name } no se pudo abrir
app-tray-version-copy-failed = No se pudo copiar la versión. Inténtalo de nuevo.
app-tray-fix-problem = Resolver 1 problema…
app-tray-fix-problems = Resolver { $count } problemas…
app-tray-fix-failed = No se pudo abrir la biblioteca para editarla. Vuelve a intentarlo desde el selector.
app-tray-spoken-reading = Ibis, leyendo { $name }
app-tray-spoken-problem = Ibis, { $problem }
app-tray-spoken-empty = Ibis, aún sin biblioteca
app-tray-spoken-ready = Ibis, listo
app-saved-title = Guardar las referencias citadas desde que se abrió Ibis
app-saved-file = Referencias citadas desde el inicio
app-saved-page = Referencias citadas desde que se abrió Ibis

## What macOS shows from the app's Info.plist in each language: why Ibis asks
## for a permission, and its items in the Services menu. Keep each English
## text the same as native/macos/Info.plist.
macos-usage-apple-events = Ibis inserta citas en tu documento de Word como campos que se pueden actualizar, igual que Zotero.
macos-usage-screen-capture = Ibis lee el texto de la zona que delimites y busca en tu biblioteca en este dispositivo.
macos-service-cite = Citar con Ibis
macos-service-doi = Consultar DOI con Ibis

## What macOS shows for Ibis outside its windows: Shortcuts, Spotlight, Siri
## and the Control Center control. macOS reads these from the app's strings
## files, which `node scripts/gen.mjs` writes. A message with variables is
## keyed by its English text, as macOS keys phrases and summaries; keep each
## variable, and `{ $applicationName }` in every phrase.
intent-open-ibis = Abrir Ibis
intent-open-picker = Abrir el selector de Ibis
intent-open-picker-summary = Abrir Ibis y buscar { $query }
intent-control-about = Busca en tu biblioteca y cita una referencia.
intent-search-references = Buscar referencias
intent-search-references-summary = Buscar { $query } entre las referencias
intent-cite = Citar referencias
intent-cite-summary = Citar { $references } en { $format }
intent-cite-rich-text = Citar referencias como texto enriquecido
intent-cite-rich-text-short = Citar como texto enriquecido
intent-cite-rich-text-summary = Citar { $references } como texto enriquecido en { $format }
intent-bibliography = Bibliografía de referencias
intent-bibliography-summary = Crear una bibliografía de { $references } con el estilo { $style }
intent-document-bibliography = Bibliografía de un documento
intent-document-bibliography-summary = Crear una bibliografía de { $document } con el estilo { $style }
intent-look-up = Consultar un DOI, un identificador de arXiv o un ISBN
intent-look-up-short = Consultar identificador
intent-look-up-summary = Consultar { $identifier }
intent-add-to-library = Añadir a la biblioteca
intent-add-to-library-about = Revisa una entrada de BibTeX o un identificador en Ibis antes de añadirlo.
intent-add-to-library-summary = Añadir { $reference } a la biblioteca
intent-check-document = Comprobar documento
intent-check-document-summary = Comprobar las citas de { $document }
intent-check-citations = Comprobar citas
intent-check-citations-summary = Comprobar las citas de { $text }
intent-copy-mcp-setup = Copiar configuración de MCP
intent-copy-mcp-setup-summary = Copiar la configuración de MCP para { $app }
intent-search = Buscar
intent-references = Referencias
intent-format = Formato
intent-style = Estilo
intent-document = Documento
intent-identifier = Identificador
intent-entry-or-identifier = Entrada BibTeX o identificador
intent-text = Texto
intent-ai-app = App de IA
intent-reference = Referencia
intent-title = Título
intent-authors = Autores
intent-year = Año
intent-citation-format = Formato de cita
intent-bibliography-style = Estilo de bibliografía
intent-phrase-open = Abrir el selector de { $applicationName }
intent-phrase-search = Buscar referencias en { $applicationName }
intent-phrase-cite = Citar referencias con { $applicationName }
intent-phrase-cite-rich-text = Citar como texto enriquecido con { $applicationName }
intent-phrase-bibliography = Crear una bibliografía con { $applicationName }
intent-phrase-document-bibliography = Crear la bibliografía de un documento con { $applicationName }
intent-phrase-look-up = Consultar un identificador con { $applicationName }
intent-phrase-add = Añadir una referencia a { $applicationName }
intent-phrase-check = Comprobar un documento con { $applicationName }
intent-phrase-mcp = Copiar la configuración de MCP de { $applicationName }

## The app’s own words when a library cannot be read or a command fails.
# Most are joined into a longer line, so they start in lower case.

app-library-file-unavailable = no se pudo leer el archivo de la biblioteca
app-library-file-online-only = el archivo de la biblioteca solo está disponible en línea. Descárgalo en este equipo antes de abrirlo
app-library-file-changing = el archivo de la biblioteca se está guardando. Vuelve a intentarlo cuando termine de guardarse
app-library-file-permission = Ibis no tiene permiso para abrir el archivo de la biblioteca. Comprueba sus permisos
app-library-file-moved = el archivo de la biblioteca se movió, cambió de nombre o se eliminó
app-library-file-timed-out = se agotó el tiempo para leer el archivo de la biblioteca
app-library-file-invalid = el archivo de la biblioteca no contiene datos de referencia válidos
app-library-file-too-large = el archivo de la biblioteca ocupa más de 64 MiB. Divídelo en archivos más pequeños o guarda la biblioteca en Zotero
app-library-file-unfinished = el archivo de la biblioteca contiene una entrada sin terminar
app-library-work-limit = la biblioteca supera el límite de procesamiento. Divídela en archivos más pequeños o guarda la biblioteca en Zotero
app-library-file-not-utf8 = el archivo de la biblioteca no es texto UTF-8. Guárdalo como UTF-8
app-library-zotero-sharing-off = Zotero está abierto, pero no comparte tu biblioteca con otras apps
app-library-zotero-profile-needed = elige qué perfil de Zotero leer
app-library-zotero-closed = no se puede leer la biblioteca mientras Zotero esté cerrado
app-library-zotero-not-found = no se encontró ninguna biblioteca de Zotero en este equipo
app-library-zotero-no-space = no hay espacio suficiente para leer la biblioteca de Zotero con Zotero cerrado. Libera espacio o abre Zotero
app-library-zotero-cancelled = se ha cancelado la lectura de la biblioteca de Zotero
app-library-zotero-work-limit = la lectura de la biblioteca de Zotero ha superado el límite de procesamiento
app-library-zotero-newer = esta base de datos de Zotero requiere una versión más reciente de Ibis
app-library-zotero-group-not-found = no se ha encontrado una biblioteca de grupo de Zotero seleccionada. Comprueba que sigues en el grupo
app-library-zotero-try-again = no se pudo leer Zotero en este momento. Inténtalo de nuevo
app-library-not-local = el archivo elegido no está en este equipo
app-library-stopped = la carga de la biblioteca se ha detenido inesperadamente
# $error is one of the sentences above.
app-library-kept = { $error }. Se conservan las últimas referencias cargadas
# $name is the library’s name; $error is one of the sentences above.
app-library-retained-not-updated = no se ha podido actualizar la biblioteca { $name } que Ibis conservaba: { $error }
app-library-not-refreshed = No se pudo actualizar la biblioteca. Se conservan las últimas referencias cargadas.
app-library-retained-not-refreshed = No se ha podido actualizar la biblioteca que Ibis conservaba. Se mantienen las últimas referencias cargadas.
app-library-not-saved = la biblioteca se abrió pero no se pudo guardar para la próxima vez: { $error }
app-command-snapshot-changed = La biblioteca cambió. Vuelve a buscar.
app-command-library-loading = cargando la biblioteca
app-command-cancelled = cancelado
app-command-shared-citation-key = la clave de cita `{ $key }` pertenece a más de una referencia
app-command-citation-too-large = Esta cita tiene demasiado texto. Acorta sus campos o elimina referencias.
app-command-not-prepared = No se pudo preparar la cita. Inténtalo de nuevo.
app-command-source-not-opened = No se pudo abrir la fuente. Inténtalo de nuevo.

## The app’s interface.

# Citation language and text direction have separate owners.
# Settings interface copy; native guidance and key notation keep their owners.
settings-pages = Páginas de ajustes
settings-general = General
settings-shortcuts = Atajos
settings-shortcuts-line = Cambia las teclas de los comandos del selector.
settings-startup = Inicio
settings-shortcut-line = Abre Ibis desde cualquier app.
settings-picker-keys = En el selector
settings-key-line = Funciona mientras el selector está abierto.
settings-key-help = Pulsa una combinación de teclas para cambiar el atajo o restablece el valor por omisión. Ibis no acepta combinaciones que ya usa el sistema u otro atajo de Ibis.
settings-key-words = atajo teclas teclado tecla rápida combinación asignación
settings-key-notice-action = Acción del aviso
settings-key-deliver = Pegar o copiar cita
settings-key-unreadable = Ibis no puede usar esa tecla. Prueba una letra, un número o una tecla de función con un modificador.
settings-key-needs-modifier =
    { $platform ->
        [macos] Añade Control, Opción o Comando para poder seguir escribiendo en el campo de búsqueda.
       *[other] Añade Ctrl o Alt para poder seguir escribiendo en el campo de búsqueda.
    }
settings-key-system = El sistema o los comandos de edición de texto ya usan esa combinación.
settings-key-taken-open = El atajo que abre Ibis ya usa esa combinación.
settings-key-taken = { $command } ya usa esa combinación.
settings-shortcut-edge-line = Ctrl+Shift+Y también abre Colecciones de Edge. Cambia el atajo aquí si las usas.
settings-shortcut-edge = Ctrl+Shift+Y también abre Colecciones en Microsoft Edge. Ibis usa el atajo mientras está abierto. Cámbialo aquí si usas Colecciones.
settings-library-ready =
    { $count ->
        [one] Listo · { $count } referencia
        [many] Listo · { $count } referencias
       *[other] Listo · { $count } referencias
    }
settings-library-missing = No se encuentra este archivo
settings-library-unreadable = No se puede leer esta biblioteca
settings-library-sharing-off = Zotero no comparte esta biblioteca
settings-library-not-opened = Se abre con el selector.
settings-online-actions = Acciones en línea
settings-projects = Proyectos
settings-projects-line = Elige un formato de cita y una bibliografía opcional para cada proyecto.
settings-project-add = Crear proyecto
settings-project-name = Nombre del proyecto
settings-project-format = Formato de cita
settings-project-bibliography = Bibliografía
settings-project-append-bibliography = Añadir las referencias citadas a la bibliografía
settings-project-choose-bibliography = Elegir archivo BibTeX…
settings-project-clear-bibliography = Quitar la bibliografía
settings-project-remove = Quitar proyecto
settings-project-save = Guardar proyecto
settings-project-none = Sin proyecto
settings-online-actions-help = Cuando solicitas una consulta, solo los servicios que has seleccionado reciben un identificador, un enlace o una frase de búsqueda.
settings-online-actions-words = privacidad internet red PubMed Crossref OpenAlex Wayback retractación buscar comprobar enlaces archivar
settings-online-services = Servicios en línea
settings-online-services-line = Ibis solo envía datos a los servicios que actives.
settings-online-services-words = privacidad internet red servicios Crossref DataCite PubMed arXiv Open Library OpenAlex Internet Archive Wayback Unpaywall ORCID acceso abierto correo electrónico PyPI npm CRAN GitHub Zenodo YouTube Vimeo Spotify software pódcast
settings-online-service-crossref = Crossref y DataCite
settings-online-service-crossref-line = Envía un DOI o un título y un año a doi.org, Crossref y DataCite para buscar o verificar referencias y comprobar si se han retractado.
settings-online-service-pubmed = PubMed
settings-online-service-pubmed-line = Envía un PMID o PMCID al NCBI para buscar un artículo.
settings-online-service-arxiv = arXiv
settings-online-service-arxiv-line = Envía un identificador a arXiv para consultarlo.
settings-online-service-open-library = Open Library
settings-online-service-open-library-line = Envía un ISBN a Open Library para buscarlo.
settings-online-service-openalex = OpenAlex
settings-online-service-openalex-line = Envía tus términos de búsqueda a OpenAlex. Si buscas obras relacionadas, envía el DOI que indiques.
settings-online-service-wikidata = Wikidata
settings-online-service-wikidata-line = Envía un QID a Wikidata para buscar ese elemento y los nombres de autores o publicaciones vinculados.
settings-online-service-clinical-trials = ClinicalTrials.gov
settings-online-service-clinical-trials-line = Envía un número NCT a ClinicalTrials.gov para buscar el ensayo.
settings-online-service-federal-register = Federal Register
settings-online-service-federal-register-line = Envía un número de documento al Federal Register para buscarlo.
settings-online-service-court-listener = CourtListener
settings-online-service-court-listener-line = Verifica en línea el volumen, el repertorio y la página. Requiere COURTLISTENER_API_TOKEN en el entorno del motor.
settings-online-service-wayback = Internet Archive
settings-online-service-wayback-line = Envía un enlace a Wayback Machine para buscar una instantánea. Guarda una instantánea pública solo cuando la solicitas.
settings-online-service-websites = Sitios web vinculados
settings-online-service-websites-line = Comprueba si el enlace de una referencia sigue funcionando consultando el sitio web.
settings-online-service-unpaywall = Unpaywall
settings-online-service-unpaywall-line = Envía un DOI y tu dirección de correo electrónico a Unpaywall para buscar una copia gratuita.
settings-online-service-orcid = ORCID
settings-online-service-orcid-line = Envía un DOI a ORCID para encontrar los nombres que registraron sus autores.
settings-online-service-needs-email = Necesita tu correo electrónico
settings-unpaywall-email = Correo electrónico para Unpaywall
settings-unpaywall-email-line = Unpaywall necesita una dirección de correo electrónico. Con cada consulta, Ibis solo envía esta dirección a Unpaywall.
settings-unpaywall-email-placeholder = you@example.org
settings-permissions = Privacidad y permisos
settings-permission-words = permiso accesibilidad privacidad seguridad permitir acceso
settings-ai = IA e integraciones
settings-word-title = Microsoft Word
settings-word-fields = Citas editables en Word
settings-word-fields-line = Pulsa Retorno para insertar citas que puedes actualizar, igual que en Zotero. Si desactivas esta opción, se pegan como texto sin formato.
settings-word-fields-words = word microsoft office campos actualización en vivo texto sin formato editable zotero docx
settings-word = Panel de Ibis en Word
settings-word-line = Puedes añadir un panel junto a tu documento para ver la lista de tus citas.
settings-word-help = Ibis crea un certificado exclusivo de este equipo, te pide que confíes en él y añade el panel de Ibis a Word. Las citas se guardan en el formato de Zotero para que Zotero también pueda actualizarlas.
settings-word-words = Word Microsoft Office complemento panel campos bibliografía Zotero DOCX
settings-word-ready = Listo · En Word, haz clic en Ibis en la pestaña Inicio. Si no aparece al iniciar Word, abre Ibis una vez desde Complementos › Complementos de desarrollador.
settings-word-needed = Sin configurar
settings-word-working = Configurando · Confirma el aviso de seguridad, que podría estar detrás de esta ventana
settings-word-removing = Eliminando · Confirma el aviso de seguridad, que podría estar detrás de esta ventana
settings-word-missing = Word no está instalado en este equipo
settings-word-set-up = Configurar Word…
settings-word-remove = Quitar
settings-word-stopped = Detenido · El panel de Ibis en Word no puede conectarse a Ibis
settings-word-restart = Reanudar
settings-word-port-busy = Otro programa está usando el puerto 37477, que necesita el panel de Ibis. Ciérralo e inténtalo de nuevo.
settings-word-try-again = Volver a intentar
settings-word-expired = El certificado del panel está a punto de caducar · Renuévalo y confirma el aviso de seguridad
settings-word-renew = Renovar…
settings-word-outdated = Word tiene una versión anterior del panel de Ibis
settings-word-update = Actualizar
settings-updates = Actualizaciones
settings-updates-words = actualizar actualización versión nueva lanzamiento Nightly compilación nocturna
settings-updates-check = Buscar actualizaciones
settings-updates-check-description = Ibis busca una versión más nueva en GitHub varias veces al día.
# $value is a time the app shows, such as 10:14.
settings-updates-checked = Última comprobación: { $value }
settings-updates-never = Aún no se han buscado actualizaciones
settings-updates-checking = Buscando actualizaciones…
# $value is the new version, such as 0.5.
settings-updates-available = Ibis { $value } está disponible
# $value is the new version, such as 0.5.
settings-updates-downloading = Descargando Ibis { $value }…
settings-updates-failed = No se han podido buscar actualizaciones. Ibis volverá a intentarlo más tarde.
# $value is the new version, such as 0.5.
settings-updates-ready = Ibis { $value } está listo
settings-updates-check-now = Buscar ahora
settings-updates-restart = Reiniciar para actualizar
settings-updates-install = Instalar y volver a abrir
settings-updates-automatic = Mantener Ibis actualizado
settings-updates-automatic-line = Instala una nueva versión mientras no estás usando Ibis.
settings-updates-automatic-description = Instala las versiones nuevas mientras no usas Ibis. Si desactivas esta opción, la versión quedará pendiente hasta que elijas «Reiniciar para actualizar».
settings-paste-access-line =
    { $platform ->
        [macos] Permite a Ibis pulsar ⌘V en la app anterior.
       *[other] Permite a Ibis pulsar Ctrl+V en la app anterior.
    }
picker-native-settings-give-back-line = Recupera el contenido anterior del portapapeles un segundo después de pegar.
look-text-size-line = El tamaño del texto en el selector y en Ajustes.
settings-text-size-words = tamaño texto letra fuente ampliar reducir zoom
settings-row-authors = Mostrar autores
settings-row-authors-line = El nombre de los autores aparece debajo del título de cada resultado.
settings-row-year = Mostrar año
settings-row-year-line = La fecha aparece al final de la fila de cada resultado.
settings-row-venue = Mostrar revista o sitio
settings-row-venue-line = Cada resultado indica dónde se publicó, por ejemplo, en qué revista o sitio web.
settings-doi-words = identificador de objeto digital DOI
settings-tags-words = etiquetas palabras clave detalles fila
settings-row-details-words = detalles fila autor autores año fecha revista publicación sitio web mostrar ocultar
settings-preview-panel = Abrir la vista rápida junto al selector
settings-preview-panel-line = Al buscar, muestra la cita y la entrada bibliográfica de la referencia resaltada.
settings-preview-panel-words = vista previa panel cita bibliografía vista rápida
settings-file = Archivo de ajustes
settings-file-line = Todos los ajustes se guardan en un archivo de texto que puedes editar.
settings-file-open = Abrir archivo de ajustes
settings-file-unreadable = Ibis no puede utilizar este archivo hasta que se repare: { $reason }
settings-file-unknown = Ibis no utiliza estos ajustes y los conserva tal como están: { $names }.
settings-file-words = ajustes archivo JSON texto edición editor configuración avanzada
settings-reset-all = Restablecer todos los ajustes
settings-reset-all-line = Restaura los ajustes que tenía Ibis al instalarse y conserva tu biblioteca.
settings-reset-all-button = Restablecer todos los ajustes
settings-reset-all-confirm = ¿Restablecer todos los ajustes?
settings-reset-all-confirm-line = Se restaurarán los valores por omisión. Puedes deshacer el cambio durante ocho segundos.
settings-reset-all-confirm-button = Restablecer
settings-reset-all-done = Se han restablecido todos los ajustes.
settings-reset-all-words = restablecer valores por omisión predeterminados restaurar borrar empezar de nuevo
settings-density-words = espacio entre filas tamaño de lista compacto y cómodo
settings-about = Acerca de Ibis
settings-about-description = Consulta la versión de Ibis, las actualizaciones y el código fuente.

settings-sidebar-using = Uso de Ibis
settings-sidebar-connections = Conexiones
settings-sidebar-control = Control
settings-citing = Citas
settings-integrations = Integraciones
settings-online = En línea
settings-more = Más opciones
settings-library-source = Fuente
settings-library-reload = Volver a cargar la biblioteca
settings-reload = Volver a cargar
settings-library-reload-line = Lee las últimas referencias de tu biblioteca.
settings-zotero-profile = Perfil de Zotero
settings-zotero-profile-line = Elige qué biblioteca lee Ibis cuando Zotero está cerrado.
settings-zotero-profile-default = Preguntar cuando haga falta
settings-zotero-groups = Bibliotecas y grupos de Zotero
settings-zotero-groups-line = Elige en qué bibliotecas de Zotero quieres buscar.
settings-zotero-personal = Mi biblioteca
settings-zotero-group = Grupo
settings-zotero-groups-unavailable = Abre Zotero para ver los grupos disponibles.
settings-zotero-better-bibtex = Usar las claves de Better BibTeX
settings-zotero-better-bibtex-line = Usa claves de Better BibTeX cuando Zotero no tenga clave propia. Vuelve a cargar la biblioteca después de cambiar esta opción.
settings-zotero-auto-export = Mantener actualizado un archivo .bib
settings-zotero-auto-export-how = Cómo
settings-zotero-auto-export-missing = Better BibTeX no está instalado
settings-zotero-auto-export-missing-line = Para LaTeX, Pandoc u Overleaf, el complemento Better BibTeX de Zotero puede mantener un archivo .bib al día. Instálalo en Zotero desde Herramientas › Complementos.
settings-zotero-auto-export-none = Aún no hay exportación automática
settings-zotero-auto-export-none-line = En Zotero, exporta tu biblioteca o una colección como Better BibLaTeX o Better BibTeX y marca “Mantener actualizado”.
settings-zotero-auto-export-on = Better BibTeX lo mantiene actualizado
settings-zotero-auto-export-on-line = Better BibTeX actualiza { $files } desde Zotero. Ibis lee esos archivos sin modificarlos.
settings-library-kept = Actualizado por Better BibTeX
settings-library-kept-line = Better BibTeX vuelve a generar este archivo desde Zotero. Ibis puede leerlo sin modificarlo. Añade las referencias en Zotero.
settings-citing-formats = Formatos
settings-default-format = Formato por omisión de las citas y la bibliografía
settings-default-format-line = Establece el estilo habitual para citas y bibliografías en documentos.
settings-format-default = Formato sugerido
settings-app-formats = Formatos de apps
settings-app-formats-line = Gestiona los formatos que has guardado para cada app o sitio web.
settings-edit-app-formats = Gestionar formatos
settings-app-formats-empty = Aún no se ha guardado ningún formato para una app o sitio web.
settings-citation-locale = Idioma de las citas
settings-citation-locale-line = Usa este idioma para los términos, las fechas y la puntuación de las citas con formato.
settings-citation-style-default = Usar el idioma del estilo
settings-picker-appearance = Aspecto
settings-picker-row-fields = Detalles del resultado
settings-picker-behaviour = Comportamiento
settings-double-click = Enviar al hacer doble clic
settings-double-click-line = Haz doble clic en una referencia seleccionada para hacer lo mismo que al pulsar Retorno.
settings-double-click-words = ratón clic pegar copiar cita
settings-commands-in-search = Abrir comandos con >
settings-commands-in-search-line = Empieza la búsqueda con > para encontrar comandos del selector.
settings-commands-in-search-words = signo mayor que comandos paleta acciones
settings-item-type = Mostrar tipo de elemento
settings-item-type-line = Muestra un icono junto al título para identificar el tipo de referencia.
settings-item-type-words = icono libro artículo tipo fila campos
settings-picker-size = Tamaño del selector
settings-picker-size-line = Elige cuánto espacio ocupa el selector en la pantalla.
settings-picker-size-words = ventana ancho alto compacto grande
settings-picker-compact = Compacto
settings-picker-standard = Estándar
settings-picker-large = Grande
settings-search-icon = Icono de búsqueda
settings-search-icon-line = Elige el símbolo al lado del campo de búsqueda del selector.
settings-search-icon-words = icono símbolo ibis lupa ninguno cabecera
settings-search-icon-bird = Ave de Ibis
settings-search-icon-magnifier = Lupa
settings-search-icon-none = Ninguno
settings-remember-search = Recordar la última búsqueda
settings-remember-search-line = Recupera la última búsqueda mientras Ibis siga abierto.
settings-remember-search-words = reabrir el historial de consultas anterior
settings-editor-title = Editores
settings-keys-opening = Abrir Ibis
settings-keys-citing = Citar
settings-keys-navigation = Navegación
settings-keys-library = Biblioteca
settings-keys-view = Vista
settings-keys-help = Ayuda y comandos
settings-reset-picker-keys = Restablecer todos los atajos del selector
settings-reset-picker-keys-line = Restaura los atajos por omisión de todos los comandos del selector en este equipo.
settings-reset-keys-button = Restablecer atajos del selector
settings-permission-portal = Atajo global
settings-permission-portal-line = Permite que el escritorio abra Ibis desde cualquier app.
settings-permission-portal-ready = Atajo registrado
settings-permission-portal-needed = Se requiere la aprobación del escritorio
settings-permission-shortcuts = Revisar atajo
settings-permission-ai-line = Permite que las apps de IA conectadas realicen solicitudes a Ibis en este equipo.
settings-permission-ai-ready = Una app de IA está conectada
settings-permission-ai-needed = No hay apps de IA conectadas
settings-permission-connections = Administrar conexiones
settings-permission-online-line = Permite enviar un identificador o las palabras que buscas cuando haces determinadas consultas.
settings-permission-online = Revisar los ajustes de las acciones en línea
settings-permission-editor-line = Permite a los editores locales solicitar una cita a través de Ibis.
settings-permission-editor-ready = Recibiendo solicitudes locales
settings-permission-editor-unavailable = Activado · No se pueden recibir solicitudes
settings-permission-citing = Revisar permisos para pegar
settings-permission-on = Permitido
settings-permission-off = Desactivado
settings-reset-page = Restablecer esta página
settings-reset-page-line = Restaura los valores por omisión de los ajustes de esta página.
settings-page-reset-done = Se han restablecido los ajustes de la página.
settings-reset-row = Restablecer el valor por omisión
settings-library-switched = Biblioteca cambiada.
settings-changed = Se ha cambiado el valor por omisión
settings-settings-files = Archivos de ajustes
settings-troubleshooting = Solución de problemas
settings-import = Importar ajustes
settings-import-line = Aplica los ajustes transferibles de una copia de seguridad de Ibis.
settings-import-button = Importar…
settings-import-confirm = ¿Importar los ajustes?
settings-import-confirm-line = Los ajustes de la copia de seguridad seleccionada se aplicarán a Ibis.
settings-import-done = Ajustes importados.
settings-export = Exportar ajustes
settings-export-line = Guarda una copia de seguridad de los ajustes que puedes usar en otro equipo.
settings-export-button = Exportar…
settings-export-done = Ajustes exportados.
settings-diagnostics = Diagnóstico
settings-diagnostics-line = Copia un informe generado sin conexión para compartir los detalles de un problema.
settings-choose = Elegir…
settings-about-title = Acerca de
settings-about-app-name = Ibis
settings-about-creator = Creado por Diyanko Bhowmik
settings-about-licence = Licencia de Ibis
settings-about-licence-line = Lee la Licencia pública general GNU Affero, versión 3 o posterior.
settings-view-licence = Ver licencia
settings-about-open-source = Licencias de código abierto
settings-about-open-source-line = Consulta los paquetes incluidos en esta versión y sus licencias.
settings-view-licences = Ver licencias de código abierto
settings-licences-search = Buscar licencias
settings-licences-empty = No hay licencias coincidentes.
settings-about-links-line = Consulta la información del proyecto o informa de un problema.
settings-about-links-button = Ver enlaces
settings-about-changelog = Historial de cambios
settings-about-privacy = Privacidad
settings-about-trademarks = Marcas registradas
settings-about-stable = Estable
settings-about-nightly = Nightly
settings-about-development = Desarrollo
settings-about-version-line = Versión { $version } · { $channel }
settings-about-build = Compilación { $build }
settings-about-commit = Commit { $commit }
settings-welcome-file = Abrir un archivo de biblioteca…
settings-welcome-change = Cambiar…
settings-welcome-done = Listo
settings-welcome-setup = Tu biblioteca está lista en este equipo
settings-welcome-start = Tu atajo
settings-welcome-shortcut-card-done = Tarjeta de atajo mostrada
settings-practice-done = Práctica completada

general-login-label =
    { $platform ->
        [macos] Abrir al iniciar sesión
        [windows] Abrir Ibis al iniciar sesión
       *[linux] Abrir al iniciar sesión
    }
general-login-description = Mantiene el atajo listo después de reiniciar.
general-login-place =
    { $platform ->
        [macos] Ajustes del Sistema > General > Ítems de inicio y extensiones
        [windows] Configuración > Aplicaciones > Inicio
       *[linux] los ajustes de aplicaciones de inicio del escritorio
    }
general-login-when =
    { $platform ->
        [windows] inicias sesión
       *[other] inicias sesión
    }
general-login-unsupported = El sistema no puede abrir { $name } cuando { general-login-when }. Puedes añadirlo en { general-login-place }.
general-login-needs-approval = macOS está esperando tu aprobación. Activa { $name } en { general-login-place }.
general-login-refused = El sistema no permitió que { $name } cambiara esto. Puedes cambiarlo en { general-login-place }.
general-login-unreadable = { $name } no pudo comprobar si se abre cuando { general-login-when }. Consulta { general-login-place }.

general-menu-bar-label = Mostrar en la barra de menús
general-placement = Dónde se abre Ibis
general-placement-description = En la pantalla que uses, salvo que hayas movido Ibis a otra.
general-placement-words = posición pantalla ventana esquina centro abrir
general-placement-centre = Centro
general-placement-top-left = Arriba a la izquierda
general-placement-top-right = Arriba a la derecha
general-placement-bottom-left = Abajo a la izquierda
general-placement-bottom-right = Abajo a la derecha
general-menu-bar-description = Si está oculto, abre Ibis desde Aplicaciones para volver aquí.
general-paste-title = Pegar
general-behavior-title = Comportamiento
general-paste-label = Pegar en la app anterior
general-paste-key =
    { $platform ->
        [macos] ⌘V
       *[other] Ctrl+V
    }
general-paste-description = Si está desactivado, Ibis copia la cita y tú pulsas { general-paste-key }.
# $list is the system’s permission-list name, not an interface message code.
general-paste-allowed = Permitido en Privacidad y seguridad › { $list }
general-paste-allowed-note = Ibis pulsa ⌘V una sola vez, en la app desde la que lo abriste.
general-paste-guide-title = Permite que Ibis pegue por ti
general-paste-guide-why =
    { $platform ->
        [macos] Para pegar de forma segura, Ibis necesita acceso a Accesibilidad para comprobar qué ventana recibe las pulsaciones del teclado y permiso para pulsar ⌘V. Ibis nunca lee lo que escribes.
       *[other] Para pegar directamente, Ibis comprueba qué ventana recibe las pulsaciones del teclado y pulsa Ctrl+V. Ibis nunca lee lo que escribes.
    }
general-paste-step-open = Haz clic en “Abrir Ajustes del Sistema”.
general-paste-step-allow = En Privacidad y seguridad › { $list }, activa { $name }.
general-paste-step-return = Vuelve a tu documento y abre Ibis de nuevo. Pulsa Intro para volver a intentarlo.
general-paste-pane = Privacidad y seguridad › { $list }
general-paste-open = Abrir Ajustes del Sistema
general-paste-drag = Arrastra { $name } a { $list }
general-paste-drag-keyboard = Pulsa para abrir Ajustes del Sistema.
general-paste-drag-fallback = Si Ibis no está en la lista, arrástralo allí.
general-paste-drag-failed = No se pudo arrastrar esta copia de Ibis. Usa el botón + de Ajustes del Sistema para añadirla.
general-paste-waiting = Esperando tu aprobación…
general-paste-unreadable = Ibis no ha podido comprobar si tiene permiso para pegar. Podrá pegar cuando consiga verificarlo.
general-paste-granted = El pegado está activado.
general-paste-return-failed = No se pudo volver a tu cita. Abre Ibis con tu atajo para continuar.
general-paste-stale = ¿Ya está activado, pero Ibis sigue esperando? En Ajustes del Sistema, quita { $name } de la lista, añade esta copia de nuevo y actívala.

general-rows = Filas
general-rows-description = La vista cómoda muestra dos líneas por referencia. La vista compacta muestra una sola línea para que quepan más referencias.
general-density-compact = Compacto
general-density-comfortable = Cómodo

shortcuts-open = Abrir Ibis
shortcuts-description = Haz clic en el atajo y pulsa la nueva combinación. Pulsa Esc para cancelar.
shortcuts-record = Pulsa las teclas del atajo…
shortcuts-use-default = Usar valor por omisión
shortcuts-change = Cambiar…
shortcuts-not-assigned = Sin asignar
shortcuts-awaiting-approval = Confirma el atajo en la ventana de tu escritorio.
shortcuts-open-from-launcher = Abre Ibis desde el lanzador de aplicaciones para configurar el atajo.
shortcuts-parent-unavailable = Ibis no pudo abrir la ventana de ajustes de atajos del escritorio.
shortcuts-configure-failed = El escritorio no ha podido abrir sus ajustes de atajos. Inténtalo de nuevo.
shortcuts-failed = Ibis no pudo cambiar el atajo. Inténtalo de nuevo.
shortcuts-read-failed = Ibis no ha podido comprobar el atajo. Vuelve a abrir Ajustes.
shortcuts-refusal-invalid = Ibis no puede utilizar esa combinación de teclas. Prueba con otro atajo.
shortcuts-refusal-needs-modifier = Incluye Control, Alt o Comando. La tecla Mayúsculas por sí sola no basta.
shortcuts-refusal-app-shortcut = Ese atajo se usa para los comandos de la app. Añade otro modificador.
shortcuts-refusal-alt-gr = Windows interpreta Ctrl+Alt junto con una tecla de escritura como AltGr. Prueba con otro atajo.
shortcuts-refusal-in-use = Es posible que otra app o el sistema esté usando ese atajo. Prueba con otro.
shortcuts-refusal-unavailable =
    { $platform ->
        [windows] Es posible que otra aplicación esté usando este atajo. Abre Ibis desde el menú Inicio.
       *[linux] Los atajos globales no están disponibles en este escritorio. Abre Ibis desde el lanzador de aplicaciones.
    }
shortcuts-refusal-not-saved = El atajo funciona ahora, pero Ibis no pudo guardarlo para la próxima vez. Inténtalo de nuevo.
shortcuts-command-format = Cambiar formato
shortcuts-command-pin = Mantener la ventana abierta
shortcuts-command-keys = Atajos de teclado
shortcuts-command-more = Más
shortcuts-command-change-last = Cambiar la última cita
shortcuts-command-source = Abrir la fuente
shortcuts-command-settings = Ajustes
shortcuts-command-quit = Salir de Ibis
shortcuts-picker-conflict = Ese atajo se usa para { $command }. Prueba con otro atajo.
shortcuts-region-search = Durante la búsqueda
shortcuts-region-library = Tu biblioteca
shortcuts-region-picker = En cualquier parte de Ibis
shortcuts-region-menu = En un menú
shortcuts-region-system = Abrir Ibis
shortcuts-region-citation = En la cita
shortcuts-action-change-last = Editar la cita que acabas de pegar
shortcuts-action-source = Abrir la fuente
shortcuts-action-choose-source = Elegir una biblioteca
shortcuts-action-reveal-source = Mostrar la fuente en su carpeta
shortcuts-action-open = Desde cualquier app
shortcuts-action-copy = Pegar o copiar la cita
shortcuts-action-paste = Pegar la cita
shortcuts-action-copy-only = Copiar la cita
shortcuts-action-add = Añadir otra referencia
shortcuts-action-move = Moverse por los resultados
shortcuts-action-pick = Pegar o copiar un resultado por su número
shortcuts-action-peek = Mostrar la vista rápida de la referencia resaltada
shortcuts-action-escape = Volver atrás u ocultar el selector
shortcuts-action-format = Cambiar el formato
shortcuts-action-more = Más acciones
shortcuts-action-pin = Mantener la ventana abierta
shortcuts-action-keys = Mostrar atajos de teclado
shortcuts-action-settings = Abrir Ajustes
shortcuts-action-quit = Salir de Ibis
shortcuts-action-undo = Deshacer
shortcuts-action-text-size = Agrandar o reducir el texto
shortcuts-action-citation-move = Moverse entre referencias
shortcuts-action-citation-remove = Eliminar la referencia
shortcuts-action-citation-reorder = Mover la referencia
shortcuts-action-citation-open = Mostrar sus detalles
shortcuts-action-citation-focus = Ir a la cita
shortcuts-action-inspector = Mostrar detalles de la cita
shortcuts-action-send = Enviar a tu editor
shortcuts-action-menu-move = Moverse por el menú
shortcuts-action-menu-ends = Ir al primer o último elemento
shortcuts-action-menu-choose = Elegir la opción
shortcuts-action-menu-leave = Salir del menú y volver a la búsqueda
shortcuts-or = o
# Keys named by a word, as the system's own menus and keyboards write them.
key-enter = Intro
key-escape = Esc
key-home = Inicio
key-end = Fin
key-tab = Tabulador
key-space = Barra espaciadora
key-backspace = Retroceso
key-delete = Supr
key-plus = Más
key-minus = Menos
key-ctrl = Ctrl
key-alt = Alt
key-shift = Mayúsculas
key-super = Super
key-click = Clic
# After the keys held while clicking: ⌘-click, Ctrl+click.
key-click-held = clic

about-automatic = Buscar actualizaciones automáticamente
about-automatic-description = Consulta un pequeño archivo de GitHub varias veces al día para buscar actualizaciones.
about-check = Buscar actualizaciones
about-check-label = Buscar actualizaciones
about-check-description = Comprueba si hay una versión más reciente de Ibis lista para instalar.
settings-advanced-title = Avanzado
settings-reset-words = restablecer restaurar usar valores por omisión predeterminados
about-checking = Buscando actualizaciones…
about-check-failed = Ibis no pudo buscar actualizaciones. Inténtalo de nuevo.
about-check-newest = Tienes la versión más nueva.
about-check-busy = Ibis ya está buscando actualizaciones o hay una actualización pendiente de tu respuesta.
about-copied = Copiado
about-copy-version = Copiar versión
about-version-copied = Versión copiada.
about-copy-failed = No se pudo copiar la versión.
about-version = Versión { $version }
about-mission = Un atajo para citar desde tu biblioteca en cualquier app.
about-fact-thoth = En el antiguo Egipto, el ibis representaba a Thoth, el dios de la escritura.
about-fact-scarlet = El ibis escarlata debe su color a los camarones y cangrejos que come.
about-fact-bill = El ibis busca alimento al tacto: tantea el barro con su pico largo y curvo.
about-fact-flight = Los ibis vuelan en formación de V y se turnan para ir delante.
about-fact-label = Curiosidad sobre el ibis
about-updates = Actualizaciones
about-links = Enlaces
about-website = Sitio web
about-source = Código fuente
about-problem = Informar de un problema
about-licences = Licencias
about-free = Software libre bajo la AGPL 3.0
about-unavailable = Esta copia no se actualiza por sí sola. Actualízala desde el lugar donde la instalaste, como Microsoft Store.


# Settings window pages and visual choices.
settings-look = Aspecto
settings-citations = Citas
attachment-text-title = Texto de los adjuntos
attachment-text-label = Permitir que las apps de IA lean el texto de los adjuntos
attachment-text-words = adjunto texto completo PDF
attachment-text-empty = Ninguna biblioteca está abierta.
attachment-text-loading = Leyendo las opciones de la biblioteca…
settings-list-search = Buscar
settings-search = Buscar en Ajustes
settings-no-results = Ningún ajuste coincide con «{ $query }»
settings-results = Resultados de búsqueda
settings-results-count = { $count ->
    [one] 1 resultado
    [many] { $count } resultados
   *[other] { $count } resultados
    }
settings-read-failed = Ibis no pudo leer tus ajustes. Vuelve a abrir Ajustes para intentarlo de nuevo.
settings-forget-failed = Ibis no pudo borrar el formato de la app. Se muestra el formato guardado.
settings-open-failed = Ibis no pudo abrir el archivo de ajustes.
settings-choice-failed = Ibis no pudo guardar esta opción. Se muestra el valor guardado.
settings-startup-words = inicio iniciar reiniciar iniciar sesión
settings-windows-startup-disabled-by-user = Ibis está desactivado en Windows. Actívalo en Configuración > Aplicaciones > Inicio.
settings-windows-startup-disabled-by-policy = Una directiva de Windows impide que Ibis se abra al iniciar sesión.
settings-windows-startup-enabled-by-policy = Una directiva de Windows mantiene Ibis activado al iniciar sesión.
settings-windows-startup-read-failed = Ibis no pudo leer el ajuste de inicio de Windows.
settings-windows-startup-change-failed = Windows no ha cambiado el ajuste que determina si Ibis se abre al iniciar sesión.
settings-paste-words = pegar copiar portapapeles Intro Retorno
settings-app-delivery = Acción por app
settings-app-delivery-line = Elige qué hace la tecla Intro en cada app.
settings-app-delivery-help = Elige qué hace la tecla Intro en cada app. Pulsa «Olvidar» para borrar la opción guardada de esa app.
settings-app-delivery-copy-only = Solo copiar
settings-app-delivery-forget = Olvidar
settings-app-delivery-empty = Las apps aparecen aquí después de que pegues o copies una cita.
settings-app-delivery-unknown = App desconocida
settings-appearance-words = aspecto tema sistema claro oscuro modo
look-appearance = Aspecto
look-appearance-description = Sigue el ajuste del sistema o elige el modo claro u oscuro para Ibis.
look-system = Sistema
look-light = Claro
look-dark = Oscuro
look-accent = Color de resaltado
look-accent-description = Define el color de la selección y los botones. Usa el color de resaltado del Mac o el rojo escarlata de Ibis.
look-accent-system =
    { $platform ->
        [macos] Usar el del Mac
       *[other] Usar el del sistema
    }
look-accent-ibis = Rojo escarlata de Ibis
look-accent-words = color contraste resaltado rojo escarlata
look-window-size = Tamaño de ventana
look-window-size-description = El tamaño con el que se abre el selector.
look-window-small = Pequeño
look-window-medium = Mediano
look-window-large = Grande
look-window-custom = Personalizado
look-window-custom-note = Arrastra un borde del selector para cambiar su tamaño. Ibis lo recordará la próxima vez que lo abras.
look-text-size = Tamaño del texto
look-text-size-description =
    { $platform ->
        [macos] El tamaño del texto en Ibis y en Ajustes, independientemente del tamaño de texto del Mac.
       *[other] El tamaño del texto en Ibis y en Ajustes, independientemente del tamaño de texto del sistema.
    }
look-text-smaller = Más pequeño
look-default-text = Por omisión
look-larger-text = Más grande
citations-default = Formato por omisión

citations-default-description = Se usa en procesadores de texto, apps de correo y navegadores que no tengan un formato guardado.
citations-recent = Citas recientes
citations-recent-description = Muestra las referencias que has citado hace poco en cada app. Si desactivas la opción, se borra ese historial.
citations-recent-words = historial recientes citas citado aquí olvidar privacidad
citations-editor = Citar desde tu editor
citations-editor-line = Permite que un editor configurado abra Ibis y reciba la cita que elijas.
citations-editor-description = Permite que un editor de este equipo abra el selector y reciba la cita que elijas mediante Cite as You Write de Better BibTeX. Las páginas web no tienen acceso y todo se queda en este equipo.
citations-editor-words = CAYW Cite as You Write citar mientras escribes VS Code VSCode Better BibTeX URL editor puerto conexión Zotero
citations-editor-address = Dirección de tu editor
citations-editor-address-description = Pega esta dirección en el ajuste de URL de Cite as You Write del editor. Cualquiera con esa dirección puede abrir el selector en este equipo. Desactiva la opción y vuelve a activarla para generar una dirección nueva.
citations-editor-copy = Copiar dirección
citations-editor-copied = Copiado
citations-editor-port-in-use = Ibis no pudo abrir el puerto del editor. La opción sigue desactivada.
citations-editor-bad-setting = La dirección guardada para el editor no se puede usar. Desactiva la opción y vuelve a activarla para generar una dirección nueva.
citations-editor-unavailable = La dirección del editor no está disponible. Intenta abrir Ibis de nuevo.
citations-editor-not-saved = No se pudo cambiar la dirección del editor. Inténtalo de nuevo.

settings-shortcut-restored = Se ha restaurado el atajo por omisión


settings-newer-title = De una versión más reciente de Ibis
settings-newer-description = Este ajuste es de solo lectura en esta versión de Ibis.
settings-read-only = El archivo de ajustes es de solo lectura. Se muestra el valor guardado.

citations-key-formats = Claves de cita
citations-style-formats = Estilos de cita
# Output names and descriptions that are words, not proper names; English repeats the engine's own.
output-name-pandoc-bare = Pandoc sin corchetes
output-name-keys = Solo las claves
output-name-doi-links = Enlaces DOI
output-name-scannable-cite = Zotero RTF/ODF Scan
output-name-chicago-author-date = Chicago (autor-fecha)
output-name-chicago-notes-bibliography = Chicago (notas)
output-name-gb-numeric = GB/T 7714 (numérico)
output-name-gb-author-date = GB/T 7714 (autor-fecha)
output-name-gb-note = GB/T 7714 (notas)
output-description-apa = APA (7.ª edición)
output-description-chicago-notes-bibliography = Chicago (notas y bibliografía)
output-description-mla = MLA (9.ª edición)
output-description-gb-numeric = GB/T 7714-2025 (numérico)
output-description-gb-author-date = GB/T 7714-2025 (autor-fecha)
output-description-gb-note = GB/T 7714-2025 (notas)
citations-filter-formats = Filtrar formatos

# Quiet feedback, counted on this device only.
delight-ibis = Ibis
delight-tip = { $keys } mantiene Ibis abierto entre citas.
delight-library100 = 100 referencias. Un buen comienzo.
delight-library1000 = 1000 referencias. Una biblioteca sólida.
delight-library10000 = 10 000 referencias. Una biblioteca notable.
delight-empty = Elige una referencia para pegar.
delight-loading = Tu biblioteca sigue abierta.
delight-no-library = Abre una biblioteca para pegar una referencia.
delight-zoom = { $percent }%
delight-citation = { $count ->
    [1] Primera cita
    [one] Cita { $count }
    [many] Cita { $count }
   *[other] Cita { $count }
    }
delight-anniversary = Hoy hace un año que usas Ibis.
delight-about-words = versión ibis sobre thoth
canvas-hovered = Puntero encima
canvas-pressed = Pulsado
canvas-focused = Foco del teclado

general-small-surprises-label = Pequeñas sorpresas
general-small-surprises-description = Muestra una nota breve cuando alcances un hito.
settings-surprises-words = sorpresa hito divertido
general-show-tips-label = Mostrar consejos
general-show-tips-description = El selector muestra un consejo al día.
settings-tips-words = consejo pista ayuda aprender sabías
general-show-copy-receipt-label = Mostrar confirmación de copia
general-show-copy-receipt-description = Un aviso breve confirma que Ibis ha copiado la cita.
general-show-copied-text-label = Mostrar texto copiado
general-show-copied-text-description = El aviso de copia muestra la cita copiada.
settings-copied-text-words = aviso copia confirmación portapapeles
delight-name = Llamado así por el pájaro que los antiguos egipcios vinculaban con Thoth, dios de la escritura y guardián de los registros.
delight-fact-touch = Los ibis blancos encuentran comida al tacto mientras exploran el barro.
delight-fact-scarlet = Los ibis escarlata obtienen su color de los pigmentos de los mariscos que comen.
delight-fact-mummies = Los antiguos egipcios momificaban ibis como ofrenda a Thoth.
delight-fact-national = El ibis escarlata es un ave nacional de Trinidad y Tobago.
delight-fact-flight = Los ibis calvos del norte se turnan para liderar su formación en V.
undo-action = Deshacer { $action }
undo-remove = Quitar { $reference }
undo-reset-window = Restablecer posición de la ventana
undo-shortcut = Restaurar el atajo por omisión

undo-removed = Eliminado { $reference }

choice-use-zotero = Usar Zotero
choice-zotero-help = Tu biblioteca de Zotero, tanto si Zotero está abierto como si está cerrado
choice-library-file = Elegir archivo de biblioteca…
choice-library-file-help = { -library-formats }
choice-drop-file = También puedes arrastrar a esta ventana un archivo en uno de estos formatos: { -library-formats }.
keys-title = Atajos de teclado
keys-close = Atrás
keys-action = Acción
keys-shortcut = Atajo
shortcuts-filter = Filtrar atajos
shortcuts-empty = No hay acciones coincidentes

choice-use-file = Usar { $name }
choice-back = Elegir otra fuente

backup-words = copia seguridad restaurar exportar importar trasladar migrar nuevo equipo sincronizar iCloud OneDrive
backup-label = Hacer una copia de seguridad de los ajustes
backup-description =
    { $platform ->
        [linux] Guarda los ajustes en un archivo que puedes restaurar en otro equipo. La posición de las ventanas se conserva en este equipo.
       *[other] Guarda los ajustes en un archivo que puedes restaurar en otro equipo. Las apps en las que permites que Ibis pegue y la posición de las ventanas se conservan en este equipo.
    }
backup-button = Hacer copia de seguridad…
backup-saved = Guardado en { $file }.
restore-label = Restaurar ajustes
restore-description = Aplica los ajustes de una copia de seguridad. Ibis te muestra primero qué cambiará y guarda los ajustes actuales en settings.json.bak.
restore-button = Restaurar…
restore-from = Copia de seguridad de { $system }, realizada por Ibis { $version }
restore-same = Este equipo ya tiene esos ajustes.
restore-confirm = Restaurar y reiniciar
restore-cancel = Cancelar
restore-restarting = Reiniciando Ibis con los ajustes restaurados…
backup-change = { $setting }: { $from } → { $to }
backup-note-library = El archivo de biblioteca de la copia de seguridad no está en este equipo. Ibis conserva su ubicación y lo encontrará cuando esté disponible.
backup-note-shortcut = La copia de seguridad no incluye un atajo de apertura para este sistema. Se conserva el del equipo.
backup-note-repairs = El archivo de ajustes de este equipo no existe o está dañado. Al restaurar, Ibis escribe otro archivo y conserva el archivo dañado junto a él.
backup-setting-library = Biblioteca
backup-setting-shortcut = Atajo para abrir Ibis en { $system }
backup-value-default = Por omisión
backup-value-on = Activado
backup-value-off = Desactivado
backup-value-zotero = Zotero, Mi biblioteca
backup-value-zotero-many = { $count } bibliotecas de Zotero
backup-value-zotero-group = Grupo de Zotero { $id }
backup-problem-not-downloaded = La copia de seguridad aún no está en este equipo. Espera a que se descargue de la nube e inténtalo de nuevo.
backup-problem-unreadable = Ibis no pudo leer ese archivo. Nada cambió.
backup-problem-not-a-backup = Ese archivo no es una copia de seguridad de los ajustes de Ibis. Nada cambió.
backup-problem-settings-file = Este es el archivo de ajustes de Ibis. Elige el archivo de copia de seguridad.
backup-problem-newer = Esa copia de seguridad es de una versión más nueva de Ibis. Actualiza Ibis y vuelve a intentarlo.
backup-problem-invalid = Esa copia de seguridad está dañada. Nada cambió.
backup-problem-settings-unusable = Ibis no puede usar su archivo de ajustes en su estado actual. No se ha cambiado nada.
backup-problem-busy = Otra instancia de Ibis está guardando los ajustes. Espera a que termine y vuelve a intentarlo. No se ha cambiado nada.
backup-problem-changed = Los ajustes han cambiado desde que se mostró la copia de seguridad. Vuelve a elegirla.
backup-problem-not-saved = Ibis no pudo guardar los ajustes. No se ha cambiado nada.

## The picker, setup, menus, notices and receipts.

reader-show = Mostrar PDF
reader-hide = Ocultar PDF
reader-cite = Citar esta página
reader-page-in-view = Página visible
reader-thumbnails = Páginas
reader-pages = Páginas del PDF
reader-region = Páginas de { $title }
reader-unknown = Página { $index } de { $count } del PDF · sin número impreso
reader-ask = ¿Qué número aparece impreso en la página { $index } del PDF?
reader-use-nearby = Usar para páginas cercanas
# The PDF reader beside the picker. $index and $count are numbers.
reader-page-of = Página { $index } de { $count } del PDF
reader-page-unavailable = La página { $index } del PDF no está disponible.
reader-find = Buscar en el PDF
reader-find-tip = Buscar en el PDF (⌘F)
reader-quick-look = Vista rápida
reader-printed-page = Número de página impreso
reader-printed = Número impreso
reader-printed-tip = Introduce el número impreso en la página
reader-quote = Copiar fragmento con cita
reader-quote-tip = Copia la selección con su cita.
reader-quote-needs = Selecciona texto en una página con un número impreso
reader-quote-copied = Se copió el fragmento con su cita.
reader-quote-failed = No se pudo copiar el fragmento con su cita.
reader-no-matches = No hay coincidencias
reader-match = { $index } de { $count }
reader-previous-match = Coincidencia anterior
reader-next-match = Siguiente coincidencia
reader-close-find = Cerrar búsqueda
reader-close-find-tip = Cerrar búsqueda (Esc)
reader-page-thumbnails = Miniaturas de página
reader-recently-cited = Citado recientemente en
reader-open-in-zotero = Abrir en Zotero
reader-open-in-zotero-tip = Abre esta página en Zotero
peek-label = Detalles de { $title }
peek-container = Publicado en
peek-year = Año
peek-type = Tipo
peek-key = Clave de cita
key-source-bibtex = Archivo BibTeX
key-source-csl-json = Archivo CSL-JSON
key-source-zotero = Campo de clave de cita de Zotero
key-source-zotero-extra = Campo Extra de Zotero
key-source-better-bibtex = Better BibTeX
picker-key-origin = { $key } · { $sources }
picker-checked-documents = Citado en documentos revisados
locator-act = Acto
locator-appendix = Apéndice
locator-article-locator = Artículo
locator-book = Libro
locator-canon = Canon
locator-chapter = Capítulo
locator-column = Columna
locator-elocation = Ubicación
locator-equation = Ecuación
locator-figure = Figura
locator-folio = fol.
locator-issue = Número
locator-line = Línea
locator-note = Nota
locator-opus = Opus
locator-page = Página
locator-paragraph = Párrafo
locator-part = Parte
locator-rule = Regla
locator-scene = Escena
locator-section = Sección
locator-sub-verbo = Sub verbo
locator-supplement = Suplemento
locator-table = Tabla
locator-timestamp = Marca de tiempo
locator-title-locator = Título
locator-verse = Versículo
locator-version = Versión
locator-volume = Volumen
citation-details-locator-type = Tipo de localizador
locator-short-page = p.
locator-short-chapter = cap.
locator-short-section = §
locator-short-paragraph = ¶
locator-short-line = lín.
locator-short-verse = v.
locator-short-volume = vol.
locator-short-book = lib.
locator-short-part = pt.
locator-short-figure = fig.
locator-short-table = tabla
locator-short-note = n.
locator-short-appendix = apénd.
locator-short-article-locator = art.
locator-short-canon = can.
locator-short-column = col.
locator-short-elocation = loc.
locator-short-equation = ec.
locator-short-folio = fol.
locator-short-issue = n.º
locator-short-opus = op.
locator-short-rule = r.
locator-short-scene = esc.
locator-short-sub-verbo = s.v.
locator-short-supplement = supl.
locator-short-timestamp = en
locator-short-title-locator = tít.
locator-short-version = ver.
locator-short-act = acto
citation-details-add-prefix = Texto anterior a la cita
citation-details-add-suffix = Texto posterior a la cita
citation-token-remove = Quitar { $reference }
citation-details-locator-filter = Buscar un tipo de localizador
citation-details-locator-placeholder = Añadir un valor
key-move-left = Mover a la izquierda
key-move-right = Mover a la derecha
key-edit-citation = Mostrar detalles de la cita
key-go-to-citation = Ir a la cita
picker-order-style = En el orden del estilo
picker-order-kept = Se conserva tu orden
picker-your-order = tu orden
citation-details-prefix = Texto anterior a la cita
citation-details-suffix = Texto posterior a la cita
citation-details-none = Ninguno
citation-details-page-placeholder = Añadir página
citation-details-page-hint = Una página, un intervalo o varios, tal como aparecen impresos
citation-details-form = Mostrar como
citation-details-examples-unavailable = Los ejemplos no están disponibles
# Why a citation form is left out of the Show as menu.
citation-details-unavailable-entries = La referencia bibliográfica no tiene variantes para mostrar el nombre. Elige otro estilo.
citation-details-unavailable-keys-only = El formato «Solo las claves» no tiene variantes para mostrar el nombre. Elige otro formato.
citation-details-unavailable-textcite = No con \textcite
citation-details-unavailable-cited-alone = Solo si citas esta referencia por separado
citation-details-unavailable-output = Este formato no admite esta opción
citation-details-edit = Editar { $reference }
citation-details-details = Detalles de la cita para { $reference }
operation-failures-recent-history = No se ha podido borrar el historial de citas recientes. Inténtalo de nuevo.
operation-failures-project = No se pudo cambiar el archivo .bib con el que se comprueban las referencias. Inténtalo de nuevo.
operation-failures-row-context = No se pudo abrir el menú de la fila. Pulsa Intro para copiar la cita o Mayús+Intro para añadir la referencia.
operation-failures-status = Ibis no pudo consultar tu biblioteca. Elige el archivo de nuevo.
operation-failures-shortcut = No se pudo comprobar el atajo. Abre Ibis desde la barra de menús o la bandeja del sistema.
operation-failures-choose = El selector de archivos no se abrió. Inténtalo de nuevo.
operation-failures-drop-refused = Suelta un solo archivo a la vez. Formatos admitidos: { -library-formats }.
operation-failures-zotero = Ibis no pudo empezar a leer la biblioteca de Zotero. Inténtalo de nuevo.
operation-failures-samples = Ibis no pudo cambiar la biblioteca de ejemplo. Inténtalo de nuevo.
operation-failures-zotero-groups = Ibis no pudo enumerar tus grupos de Zotero. Comprueba que Zotero esté abierto y vuelve a intentarlo.
operation-failures-reload = Ibis no pudo volver a cargar la biblioteca. Elige de nuevo el archivo.
operation-failures-hide = Ibis no pudo ocultar esta ventana. Inténtalo de nuevo.
operation-failures-pin = Ibis no pudo cambiar el ajuste que mantiene abierta la ventana. Inténtalo de nuevo.
operation-failures-preferences = No se pudieron guardar tus opciones del selector. Se aplicarán hasta que reinicies Ibis.
operation-failures-window-size = Ibis no pudo guardar el tamaño de la ventana. Se conservará hasta que cierres Ibis.
operation-failures-quit = No se pudo salir de Ibis. Inténtalo de nuevo.
operation-failures-update-events = El progreso de la actualización no está disponible.
operation-failures-picker-events = Ibis no pudo activar el campo de búsqueda. Reinicia Ibis para volver a intentarlo.
operation-failures-library-events = Es posible que tu biblioteca no se actualice automáticamente. Vuelve a cargarla o reinicia Ibis.
operation-failures-find-sources = Ibis no pudo buscar bibliotecas aquí. Elige un archivo en su lugar.
operation-failures-open-found = Ese archivo no se pudo abrir. Vuelve a elegirlo en la lista actualizada.
operation-failures-settings = No se pudieron abrir los ajustes. Inténtalo de nuevo.
operation-failures-app-choices = Las opciones de la app estaban dañadas. Vuelve a elegir «Pegar» o «Solo copiar».
operation-failures-app-read = Ibis no ha podido identificar la app. Se aplicará tu opción por omisión.
operation-failures-app-choice = Ibis no pudo guardar la elección para esta app. Inténtalo de nuevo.
operation-failures-app-delivery = Ibis guardó el formato, pero no pudo guardar la opción «Pegar» o «Solo copiar». Vuelve a elegirla.
setup-sources-title = ¿Dónde están tus referencias?
setup-sources-line =
    { $platform ->
        [linux] Ibis encuentra una referencia y copia la cita para que la pegues donde estés escribiendo. Solo lee tu biblioteca.
       *[other] Ibis encuentra una referencia y pega la cita donde estés escribiendo. Solo lee tu biblioteca.
    }
setup-return-hint = Después de esto, abre Ibis desde cualquier app con { $shortcut }.
setup-shortcut-unavailable = El atajo no está disponible. Abre Ibis desde la barra de menús o la bandeja del sistema.
setup-no-shortcut = No se ha establecido ningún atajo.
setup-open-without-shortcut = Abre Ibis desde la barra de menús o la bandeja del sistema.
setup-opening-line = Leyendo tu biblioteca. Zotero puede permanecer cerrado.
setup-samples = Probar con referencias de muestra
setup-sample-label = Ejemplo
setup-sample-title = Referencias de muestra
# The Welcome window on first run and in the Help menu. $value is the step's number and $count how many there are.
onboarding-title = Te damos la bienvenida a Ibis
onboarding-progress = Paso { $value } de { $count }
onboarding-back = Atrás
onboarding-next = Continuar
onboarding-done = Listo
onboarding-paste-title =
    { $platform ->
        [macos] Permite que Ibis pegue por ti
        [windows] Ibis pega por ti
        [linux] Permite que Ibis pegue por ti
       *[other] Pega con Ctrl+V
    }
onboarding-paste-line =
    { $platform ->
        [macos] macOS te pide permiso una vez. Mientras tanto, o si desactivas el pegado, Ibis copia la cita y tú la pegas con ⌘V.
        [windows] Pulsa Intro para pegar la cita en la app anterior o Alt+Intro para copiarla.
        [linux] En Wayland, el escritorio te pide permiso una vez. Mientras tanto, o si desactivas el pegado, Ibis copia la cita y tú la pegas con Ctrl+V.
       *[other] Ibis copia la cita. Pulsa Ctrl+V donde estés escribiendo para pegarla.
    }
onboarding-shortcut-title = Abre Ibis desde cualquier app
onboarding-shortcut-line =
    { $platform ->
        [linux] Pulsa el atajo en la app donde escribas. Puedes cambiarlo en los ajustes del sistema.
       *[other] Pulsa el atajo dondequiera que escribas. Elige otro si una app ya lo usa.
    }
onboarding-try-title =
    { $platform ->
        [macos] Pruébalo donde escribes
       *[other] Pruébalo
    }
onboarding-try-shortcut = Pulsa { $value } en cualquier app.
onboarding-try-line =
    { $platform ->
        [macos] Cambia a la app en la que escribes. Una tarjeta flotante te muestra qué teclas abren Ibis en esa app.
       *[other] Escribe algunas palabras del título o del nombre del autor y pulsa Intro.
    }
onboarding-try-label = Busca en tu biblioteca
onboarding-try-help = Abre el selector para que pruebes una búsqueda.
onboarding-card-title = Pulsa { $value } para abrir Ibis
onboarding-card-line = Esta tarjeta se cierra cuando se abre Ibis.
onboarding-card-taken = Otra app está usando { $value }.
onboarding-card-change = Cambiar atajo
onboarding-card-close = Cerrar
# The Demo window: the real picker over sample references, pasting into a pretend document.
# Nothing in it changes the person's own library, settings or apps.
demo-title = Demostración de Ibis
demo-line = Prueba Ibis con referencias de muestra. La demostración no cambia tu biblioteca ni tus ajustes.
# Present mode's slides: each scene opens on one, before the live window.
# Each tab's starting text; the citation goes in where the cursor is.
# $value is how many steps are done and $count how many there are.
setup-own-library = Usar tu propia biblioteca
setup-own-library-help = Elige Zotero o un archivo de biblioteca para usar tus propias referencias
setup-empty-line = Añade referencias o elige otra biblioteca.
setup-zotero = Zotero
setup-find-libraries = Buscar bibliotecas en este equipo
setup-found-in = Encontrado en { $folder }
setup-choose-found = Elegir una de las bibliotecas encontradas
setup-found-title = Bibliotecas encontradas en este equipo
setup-find-help = Bibliotecas de Zotero y archivos .bib en este equipo
setup-look-again = Volver a buscar
setup-looking = Buscando bibliotecas de Zotero y archivos .bib…
setup-cut-short = Algunas carpetas eran demasiado grandes para buscarlas por completo. Si el archivo no aparece en la lista, elígelo directamente.
setup-nothing-found = No se encontraron bibliotecas de Zotero ni archivos .bib. Elige un archivo.
setup-missing-title = No se encuentra { $name }
setup-missing-line = Es posible que se haya movido o que su unidad esté desconectada.
setup-find = Localizar { $name }
setup-find-file-help = Elige su ubicación actual
setup-unreadable-title = No se puede leer { $name }
setup-zotero-closed-title = Abre Zotero para leer tu biblioteca
setup-zotero-closed-line = Ibis normalmente puede leer tu biblioteca con Zotero cerrado, pero esta vez no ha podido.
setup-zotero-missing-title = Ibis no encuentra la biblioteca de Zotero
setup-zotero-missing-line = Si Zotero no está instalado, instálalo y ábrelo una vez. Ibis continuará automáticamente.
setup-zotero-access-off-title = Zotero no comparte tu biblioteca
setup-zotero-access-off-waiting = Ibis continuará automáticamente cuando actives el acceso.
setup-open-zotero-help = Ibis continuará automáticamente cuando se abra Zotero
setup-open-file-help = Ver el archivo en su app
setup-add-references-help = Añadir referencias allí
setup-zotero-profiles-title = ¿Qué perfil de Zotero?
setup-zotero-profiles-line = Zotero está cerrado. Elige el perfil a leer.
setup-zotero-profiles-failed = Ibis no pudo enumerar tus perfiles de Zotero. Abre Zotero e Ibis continuará automáticamente.
setup-zotero-saved-copy = Elige un perfil para buscar en su biblioteca personal guardada.
setup-other-title = No se puede abrir { $name }
setup-the-library = la biblioteca
setup-try-again = Volver a intentar
setup-try-again-help = Leer la biblioteca de nuevo
setup-another = Usar otra biblioteca
setup-another-help = Zotero u otro archivo de biblioteca
session-menu = Referencias citadas desde que se abrió Ibis…
session-title = Referencias citadas desde que se abrió Ibis
session-about = Aquí verás lo que has copiado con Ibis en cada app desde que abriste Ibis o desde que restableciste la lista. Ibis no puede ver tu documento. Comprueba que la lista coincida con las citas del documento.
session-empty = Aún no hay referencias. Aquí aparecerán las que copies.
session-close = Atrás
session-remove = Quitar
session-reset = Restablecer lista
session-undo-reset = Deshacer el restablecimiento de la lista
session-full = La lista ha llegado a su límite y no se han añadido las referencias posteriores.
session-copy = Copiar bibliografía
session-save = Guardar…
session-copied = Se ha copiado la bibliografía.
session-changed = La lista ha cambiado. Revísala y vuelve a intentarlo.
session-not-read = No se pudieron leer las referencias. Inténtalo de nuevo.
session-not-formatted = No se pudo generar una bibliografía con estas referencias. Prueba con otro estilo.
session-not-copied = No se pudo copiar la bibliografía. Inténtalo de nuevo.
session-not-saved = No se pudo guardar la bibliografía. Inténtalo de nuevo.
writing-title = Proyectos
writing-loading = Cargando proyectos…
writing-saving = Guardando proyecto…
writing-menu = Nuevo proyecto…
writing-about = Un proyecto agrupa un formato de cita y una bibliografía opcional. Ibis guarda tu elección para esta app. Los cambios se aplican dondequiera que uses el proyecto. Ibis no identifica el documento.
writing-session-only = Ibis no puede identificar la app. Este proyecto se usará hasta que salgas de Ibis.
writing-close = Cerrar
writing-none = Sin proyecto
writing-empty = Aún no hay proyectos. El formato de tu app se aplica hasta que elijas uno.
writing-use = Usar { $name }
writing-selected = Proyecto seleccionado
writing-selected-label = Seleccionado
writing-format = Formato: { $name }
writing-bibliography = Bibliografía: { $name }
writing-no-bibliography = No se seleccionó bibliografía.
writing-choose-bibliography = Elegir bibliografía…
writing-remove-bibliography = Eliminar bibliografía
writing-create = Nuevo proyecto…
writing-confirm-create = Crear proyecto
writing-starts-with = Comienza con { $format }. Cámbialo en el menú de formato después de crear el proyecto.
writing-name = Nombre del proyecto
writing-rename = Cambiar nombre del proyecto…
writing-save-name = Guardar nombre
writing-remove = Quitar proyecto…
writing-confirm-remove = Quitar proyecto
writing-cancel = Cancelar
writing-unsupported = Esta versión de la app no puede utilizar el formato de este proyecto.
writing-not-read = No se pudieron leer los proyectos. Cierra este cuadro de diálogo y vuelve a intentarlo.
writing-not-saved = No se pudo guardar el proyecto. Tu elección anterior aún se aplica. Inténtalo de nuevo.
writing-bibliography-not-saved = No se pudo guardar la elección de bibliografía. Inténtalo de nuevo.
writing-pick = Tu elección cambia el formato de este proyecto.
project-check-retry = Volver a intentar
project-check-locate = Localizar bibliografía…
picker-choose-project = Comparar con un archivo .bib…
picker-choose-other-project = Comparar con otra bibliografía…
picker-open-zotero = Abrir Zotero
picker-show-in-zotero = Mostrar en Zotero
picker-source-changed = La biblioteca cambió. Selecciona la referencia de nuevo.
picker-search-label = Buscar referencias
picker-search-placeholder = Buscar referencias…
picker-drag-search-bar = Arrastra el borde de la barra de búsqueda para mover el selector
picker-search-error = Ibis no pudo buscar en tu biblioteca. Vuelve a cargarla e inténtalo de nuevo.
picker-copy-error = No se copió nada. Inténtalo de nuevo o vuelve a cargar la biblioteca.
picker-snapshot-changed = La biblioteca cambió. Busca de nuevo y vuelve a seleccionar las referencias antes de copiar.
picker-shared-key = Varias referencias tienen la clave { $key }. Para citar por clave, asígnales claves distintas en Zotero o en tu archivo .bib.
picker-using-shorthand = Se está usando { $value }
picker-apply = Aplicar
# $word: a word that finds the person’s own cited reference, never a sample one.
picker-shorthand-hint = Escribe “{ $word } 417” para añadir una página o “ver { $word }” para añadir “ver”.
picker-tip-page = La próxima vez, pulsa { $key } para editar la página.
picker-tip-add = La próxima vez, pulsa { $key } para añadir una referencia.
picker-tip-actions = La próxima vez, pulsa { $key } para abrir { -commands-name }.
picker-tip-commands = Escribe > para buscar un comando.
picker-tip-card-title = ¿Sabías que…?
picker-tip-card-commands = Escribe > en la búsqueda para ejecutar cualquier comando.
picker-tip-card-peek = La vista rápida muestra los detalles de la referencia y el PDF junto al selector.
picker-tip-card-details = Haz clic en la cita para añadir una página o texto antes o después.
picker-tip-card-lookup = Pega un DOI o un enlace para añadir una referencia que no tienes.
picker-tip-card-drag = Arrastra el pico junto a la cita hasta tu documento.
picker-tip-card-bibliography = En Comandos, elige “Copiar bibliografía” para copiar la lista de referencias.
picker-tip-card-verify = Usa «{ verify-command }» para contrastar las citas copiadas con tu biblioteca.
picker-tip-card-fields = Escribe a:Vale o y:2021 para buscar un autor o un año.
picker-kept-words = Ibis ha interpretado la consulta como texto. Separa la página con una coma, como en «room, 22».
picker-practice-offer = Pulsa Intro para probar a pegar aquí.
# $citation: exactly what Enter would paste.
picker-practice-pasted = Se ha pegado aquí { $citation }. La próxima vez, Intro pegará la cita en tu app.
picker-search-as-typed = Buscar tal como lo has escrito
picker-apply-locator = Aplicar localizador a { $key }
picker-copied = Copiado
picker-key-formats = Formatos de clave
picker-formatted-styles = Estilos de cita
picker-format-active-project = Proyecto · { $name }
picker-share-formats = Compartir referencias
picker-formats-more = Más
picker-filter-formats = Filtrar formatos
picker-format-for-app = { $format } · { $app }
picker-format-this-paste = { $format } · Solo esta vez
picker-format-remembered = Guardado para { $app }.
picker-format-suggested = Sugerido para { $app }.
picker-format-app-default = No hay ningún formato guardado para { $app }. Se usará el formato por omisión.
picker-format-no-app = Ibis no ha podido identificar la app. Se usará el formato por omisión.
picker-format-held = Se usará { $format } solo esta vez.
picker-pick-replaces = El formato que elijas sustituirá al actual.
picker-pick-remembered = Ibis guardará el formato que elijas para esta app.
picker-pick-default = El formato que elijas será el formato por omisión.
picker-pick-this-paste = Tu elección se aplica solo esta vez.
picker-pick-to-remember = Elige el formato que quieras guardar para esta app.
picker-pick-to-set-default = Elige un formato por omisión.
picker-for-app = Para { $app }
picker-pick-heading-default = Formato por omisión
picker-pick-heading-this-paste = Solo esta vez
picker-paste-from-now-on = Pegar en { $app } de ahora en adelante
picker-copy-only = Solo copiar
picker-preview = Vista previa
picker-citation-details = Detalles de la cita
picker-details = Detalles
picker-citation-warnings = Advertencias de cita
picker-window-reset = Se ha restablecido la posición de la ventana.
picker-undo = Deshacer
picker-notices = Avisos
picker-undo-failed = No se pudo deshacer. Inténtalo de nuevo.
picker-preview-pending = Aplicando el formato…
picker-preview-error = No se pudo aplicar el formato a esta cita. Elige otro estilo o copia las claves de cita.
picker-preview-refused = Esta cita no se pudo preparar. Cierra y vuelve a abrir Ibis para volver a intentarlo.
picker-preview-style-error = No se pudo aplicar el estilo { $style }. Elige otro estilo o copia las claves de cita.
picker-entry-only = La numeración en el estilo { $style } depende de todo el documento. Ibis copia la referencia bibliográfica completa.
picker-entry-only-short = Referencia bibliográfica
picker-first-note = Las notas posteriores de una misma obra se abrevian. Como la primera nota depende del orden de las citas en todo el documento, Ibis copia la primera nota completa.
picker-first-note-short = Primera nota completa
picker-shelf-stale = La biblioteca ha cambiado. Volviendo a leerla…
picker-dismiss = Cerrar
picker-dismiss-warnings = Descartar advertencias de copia
picker-copy-warnings = Copiar advertencias
picker-citation-selection = Selección de citas
picker-selected-references = Referencias seleccionadas
picker-references = Referencias
# In citation details: back to the search to add another reference to this citation.
picker-details-add = Añadir referencia
picker-search-results = Resultados de búsqueda
picker-results = Resultados
picker-no-date = sin fecha
picker-native-read-date = leído el { $date }
picker-added-to-citation = Se ha añadido a la cita
picker-add-named = Añadir { $name } a la cita
picker-remove-named = Eliminar { $name } de la cita
picker-best-matches = Mejores coincidencias
picker-pasted-list = lista pegada
picker-paste-into = Pegar en { $app } · { $output }
# The delivery bar's one action: what Enter does, naming where the citation goes and never its format.
picker-bar-paste = Pegar en { $app }
picker-bar-paste-entries =
    { $count ->
        [one] Pegar entrada en { $app }
        [many] Pegar { $count } entradas en { $app }
       *[other] Pegar { $count } entradas en { $app }
    }
picker-bar-copy =
    { $count ->
        [one] Copiar
        [many] Copiar { $count } citas
       *[other] Copiar { $count } citas
    }
picker-bar-copy-entries =
    { $count ->
        [one] Copiar entrada
        [many] Copiar { $count } entradas
       *[other] Copiar { $count } entradas
    }
picker-bar-send = Enviar al editor
picker-bar-change = Cambiar cita
# The first screen's practice: Enter pastes into Ibis itself, to try it.
picker-bar-practice = Pegar aquí para probar
# Said to a screen reader when Enter is pressed on a refused citation. $reason: why, in the engine's words.
picker-bar-refused = No se ha pegado ni copiado. { $reason }
picker-last-outcome = Último resultado: { $outcome }
picker-closest-matches = Coincidencias más cercanas
picker-closest-match = Coincidencia más cercana
picker-spelling-match = coincidencia ortográfica
picker-closest-match-warning = “{ $title }” es la coincidencia más cercana: solo coinciden algunas palabras de búsqueda.
picker-no-matches = No hay referencias coincidentes
picker-no-matches-for = No hay coincidencias para “{ $query }”
picker-no-matches-in-library = No hay coincidencias en «{ $name }». Busca en línea o prueba con menos palabras.
picker-filter-obstacle = No hay coincidencias con este filtro
picker-filter-obstacle-hint = No hay resultados con la etiqueta, el año o el campo que has indicado.
picker-scope-obstacle-hint = Algunas de tus bibliotecas de Zotero quedan fuera de esta búsqueda.
picker-not-in-libraries = No está en tus bibliotecas
picker-not-in-libraries-hint = Añádelo a tu biblioteca y luego busca de nuevo.
picker-clear-search = Borrar búsqueda
picker-search-all-libraries = Buscar en todas las bibliotecas de Zotero
picker-more = Más
picker-keep-my-order = Respetar mi orden
picker-change-last-citation = Cambiar la última cita
picker-paste-reference-list = Pegar lista de referencias
picker-copy-reference-list = Copiar lista de referencias
picker-reference-list-title = Lista de referencias
# $app: the app's own name. The list holds this app's citations from this run of Ibis.
picker-reference-list-help =
    { $count ->
        [one] La referencia que has citado en { $app } desde que abriste Ibis
        [many] Las { $count } referencias que has citado en { $app } desde que abriste Ibis
       *[other] Las { $count } referencias que has citado en { $app } desde que abriste Ibis
    }
picker-forget-recent = Borrar el historial de citas recientes
picker-change-citation = Cambiar cita · { $format }
picker-keep-open = Mantener la ventana abierta
picker-keep-open-menu = Mantener la ventana abierta
picker-change-format = Cambiar formato…
picker-drag-citation = Arrastra la cita a cualquier app
picker-more-title = Más acciones ({ $keys })
picker-use-zotero = Usar Zotero
picker-library-region = Biblioteca
picker-picker-actions = Acciones del selector
picker-library-status = Estado de la biblioteca
picker-reload-library = Volver a cargar la biblioteca
picker-try-again = Volver a intentar
picker-choose-zotero-profile = Elegir perfil de Zotero…
picker-zotero-profile = Perfil de Zotero
picker-choose-library-menu = Elegir biblioteca…
picker-format-label = Formato de cita
picker-quit-label = Salir de Ibis
picker-settings = Ajustes…
picker-zotero-libraries = Bibliotecas de Zotero
picker-search-in = Buscar en
picker-all-libraries = Todas las bibliotecas
picker-my-library = Mi biblioteca
picker-group-library = Grupo { $id }
picker-keep-one-library = Mantén activada al menos una biblioteca de Zotero.
key-title = Atajos de teclado
key-close = Cerrar
key-footer = Teclas
key-copy = Copiar
key-copy-as = Copiar como { $format }
key-copy-several-as = Copiar { $count } como { $format }
key-add-to-citation = Añadir a la cita
key-remove-from-citation = Eliminar de la cita
key-close-menu = Cerrar menú
key-clear-search = Borrar búsqueda
key-hide = Ocultar Ibis
library-live-updates-off = La biblioteca no se puede actualizar al instante. Vuelve a cargarla después de editarla.
row-et-al = et al.
copied-notice-title = Copiado
copied-notice-plugin-note = Si el documento usa un complemento de un gestor de referencias (Zotero, Mendeley, EndNote, Citavi, Paperpile u otro), inserta la cita con ese complemento.
copied-notice-source = Ibis
copied-notice-notice-failed = No se ha podido mostrar la confirmación de copia.
# Names inside these sentences arrive isolated (⁨…⁩), so a right-to-left name keeps its place.
reader-indicator = Pág. { $printed } · Página { $index } de { $count } del PDF
reader-pdf-page = Página { $index } del PDF
setup-found-on =
    { $platform ->
        [macos] Encontrado en este Mac
        [windows] Encontrado en este PC
       *[other] Encontrado en este equipo
    }
setup-zotero-access-off = Para leer tus referencias, ve a Zotero › Ajustes › Avanzado y activa “Permitir que otras aplicaciones de este equipo se comuniquen con Zotero”.
setup-zotero-open = Zotero está abierto.
setup-zotero-installed = Zotero está en este equipo.
setup-bib-found =
    { $count ->
        [one] 1 archivo .bib encontrado.
        [many] Se han encontrado { $count } archivos .bib.
       *[other] Se han encontrado { $count } archivos .bib.
    }
session-remove-named = Quitar { $name }
session-undo-remove = Deshacer eliminación
session-undo-remove-named = Deshacer la eliminación de { $name }
session-absent =
    { $count ->
        [one] 1 referencia no está en la biblioteca abierta, por lo que se omite.
        [many] Se omiten { $count } referencias porque no están en la biblioteca abierta.
       *[other] Se omiten { $count } referencias porque no están en la biblioteca abierta.
    }
session-left-out = Este estilo no admite las siguientes referencias y se han omitido: { $names }.
session-bibliography-in = Bibliografía con el estilo { $style }
session-saved = Se ha guardado { $name }.
writing-remove-question = ¿Quitar { $name } de Ibis? Su archivo de bibliografía permanece donde está.
writing-remembered = Guardado para { $name }.
picker-project-state =
    { $state ->
        [in] En { $name }
        [missing] Falta en { $name }
        [could-not-check] No se ha podido consultar { $name }
        [repeated] La clave aparece más de una vez
       *[may-name-another] Puede que la clave corresponda a otra referencia
    }
picker-project-lines =
    { $count ->
        [one] línea { $lines }
        [many] líneas { $lines }
       *[other] líneas { $lines }
    }
picker-project-reading = Leyendo { $name }
picker-project-undo = Deshacer la incorporación de referencias a la bibliografía de { $project }
picker-project-undone = Se restauró la bibliografía de { $project }.
picker-project-damaged = No se pudo leer todo el archivo { $name }. Ibis no puede determinar si falta alguna referencia.
picker-project-failed = No se pudo leer { $name }.
# Why a project bibliography could not be read, after picker-project-failed.
picker-project-problem-unavailable = El archivo no está en esa ubicación o aún no se ha descargado en este equipo.
picker-project-problem-not-a-file = No es un archivo.
picker-project-problem-too-large = Ocupa más de 64 MiB.
picker-project-problem-not-utf8 = No es texto UTF-8.
picker-project-problem-changing = El archivo aún está cambiando.
picker-project-problem-not-bibtex = Debe ser un archivo BibTeX o BibLaTeX.
picker-project-checking = Comparando con { $name }
picker-project-check-lines =
    { $count ->
        [one] Comprueba la línea { $lines }.
        [many] Comprueba las líneas { $lines }.
       *[other] Comprueba las líneas { $lines }.
    }
picker-stop-project = Dejar de comprobar { $name }
picker-copy-project-entry = Copiar entrada para { $name }
picker-project-entry =
    { $outcome ->
        [copied] Se ha copiado la entrada de { $key } tal como figura en el archivo, incluidos los campos de archivo o de notas. Revísala y añádela a { $name }.
        [no-original] Esta referencia no tiene aquí una entrada BibTeX original. Expórtala desde tu gestor de referencias en la variante de BibTeX del proyecto y conserva la clave de cita.
        [changed] La biblioteca o la bibliografía cambiaron. Busca de nuevo y vuelve a intentarlo.
        [repeated] El archivo de la biblioteca repite esta clave, por lo que Ibis no puede saber qué entrada copiar.
       *[dependency] Esta entrada depende de una referencia cruzada, xdata o @string que no se puede copiar junto con ella. Expórtala desde tu gestor de referencias y conserva la clave de cita.
    }
picker-editor-waiting = Preparando la cita para tu editor en { $format }. Pulsa Esc para cancelar.
# The header names the format an editor asked for; this line says only who asked.
picker-editor-asking = Preparando la cita para tu editor. Pulsa Esc para cancelar.
picker-send = Enviar · { $format }
picker-delivery-editor = Editor
picker-delivery-clipboard = Portapapeles
picker-delivery-paste = Pegado automático
picker-find-source = Localizar { $name }…
picker-find-source-unnamed = Localizar…
picker-show-source-folder =
    { $platform ->
        [macos] Mostrar en el Finder
       *[other] Mostrar en la carpeta
    }
picker-open-source = Abrir { $name }
picker-open-library = Abrir biblioteca
picker-source-open-failed =
    { $source ->
        [zotero] No se pudo abrir Zotero. Inténtalo de nuevo.
       *[file] El archivo fuente no se pudo abrir. Inténtalo de nuevo.
    }
picker-warning-count =
    { $count ->
        [one] 1 advertencia
        [many] { $count } advertencias
       *[other] { $count } advertencias
    }
picker-copy-citations =
    { $count ->
        [one] Copiar 1 cita
        [many] Copiar { $count } citas
       *[other] Copiar { $count } citas
    }
picker-entry-output =
    { $count ->
        [one] Una entrada con el estilo { $style }
        [many] { $count } entradas con el estilo { $style }
       *[other] { $count } entradas con el estilo { $style }
    }
picker-missing-citations = Faltan en tu biblioteca: { $keys }
picker-matched-in =
    { $field ->
        [doi] Coincidencia en el DOI
        [keyword] Coincidencia en las palabras clave
        [container] Coincidencia en la revista o el libro
        [abstract] Coincidencia en el resumen
        [identifier] Coincidencia en un identificador o URL
        [publisher] Coincidencia en la editorial
        [collection] Coincidencia en una colección
        [type] Coincidencia en el tipo de referencia
        [note] Coincidencia en una nota
        [attachment] Coincidencia en un adjunto
        [citekey] Coincidencia en la clave de cita
        [year] Coincidencia en el año
       *[other] Coincidencia en { $field }
    }
# The list's heading when it shows recent references; $state is cited or added.
picker-recent-heading =
    { $state ->
        [cited] Citadas aquí recientemente
       *[added] Añadidas recientemente
    }
# After a copied citation's excerpt: how many more references it holds.
picker-more-references = { $count } más
picker-result-count =
    { $count ->
        [one] 1 resultado
        [many] { $count } resultados
       *[other] { $count } resultados
    }
picker-selection-count =
    { $count ->
        [one] 1 referencia seleccionada para citar
        [many] { $count } referencias seleccionadas para citar
       *[other] { $count } referencias seleccionadas para citar
    }
picker-shortcut-not-used = No se ha aplicado tu ajuste de atajo: { $reason }
picker-shortcut-unavailable = El atajo { $shortcut } no está disponible: { $reason }
key-copy-entries =
    { $count ->
        [one] Copiar entrada con el estilo { $style }
        [many] Copiar { $count } entradas con el estilo { $style }
       *[other] Copiar { $count } entradas con el estilo { $style }
    }
library-opening = Abriendo { $name }…
library-opening-unnamed = Abriendo biblioteca…
library-reloading = Volviendo a cargar { $name }…
library-reloading-unnamed = Volviendo a cargar la biblioteca…
library-reloaded = Se ha vuelto a cargar { $name }
library-zotero-not-read = { $name } no se pudo leer. { $reason }
library-open-zotero-then-reload = Abre Zotero y vuelve a cargar la biblioteca.
library-file-not-opened = No se pudo abrir la biblioteca { $name }. { $reason } Vuelve a elegir el archivo o a conectar la unidad.
library-the-chosen-file = el archivo elegido
library-empty-title = No hay referencias en { $name }
library-empty-title-unnamed = No hay referencias en esta biblioteca.
library-checking = Revisando la biblioteca…
library-details-unavailable = Los detalles de la biblioteca no están disponibles
library-none-chosen = Biblioteca de Ibis
library-not-opened = sin abrir
library-moved = trasladado
library-not-updated = no actualizado
library-no-references = sin referencias
library-references =
    { $count ->
        [one] { $count } referencia
        [many] { $count } referencias
       *[other] { $count } referencias
    }
library-skipped =
    { $count ->
        [one] { $count } entrada omitida
        [many] { $count } entradas omitidas
       *[other] { $count } entradas omitidas
    }
library-to-check = { $count } para comprobar
library-age-opening = abriendo…
library-age-reloading = recargando…
library-updated = actualizado { $ago }
library-checked-at = comprobada { $ago }, { $time }
library-last-read-at = última lectura { $ago }, { $time }
library-zotero-unreachable = No se pudo localizar Zotero
library-file-unreadable = el archivo no se pudo leer
library-where = ({ $lines })
library-key-users = { $count } entradas usan la clave { $key }
library-others-share =
    { $count ->
        [one] 1 entrada más usa la misma clave
        [many] { $count } entradas más usan la misma clave
       *[other] { $count } entradas más usan la misma clave
    }
library-could-not-read =
    { $skipped ->
        [one] no se pudo leer
        [many] No se han podido leer { $count }
       *[other] No se han podido leer { $count }
    }
library-skipped-because =
    { $skipped ->
        [one] { $skipped } entrada omitida: { $reasons }.
        [many] { $skipped } entradas omitidas: { $reasons }.
       *[other] { $skipped } entradas omitidas: { $reasons }.
    }
library-check = Revisa { $lines }.
library-check-library = Revisa la biblioteca.
library-line = línea { $line }
library-line-why = línea { $line }: { $why }
library-and-more = y { $count } más
library-lines = líneas { $lines } y { $last }
library-lines-and-others = líneas { $lines } y { $last }, y otras
library-work-limit = La biblioteca es demasiado grande para leerla en su totalidad.
library-cloud-synced = La biblioteca está en una carpeta sincronizada con la nube. Los cambios pueden tardar en aparecer.
library-zotero-newer = Esta versión de Zotero es más reciente que la probada con Ibis. Los resultados parecen correctos. Actualiza Ibis cuando puedas.
library-keys-unavailable = No se pudieron leer las claves de Better BibTeX. Los elementos sin un campo de clave de cita en Zotero se quedan sin clave.
time-just-now = en este momento
time-on = el { $date }
time-short =
    { $unit ->
        [now] ahora
        [minute] { $n } min
        [hour] { $n } h
       *[day] { $n } d
    }
# Short word for a CSL item type, read by screen readers; other types say none.
row-item-type =
    { $type ->
        [article] Artículo
        [article-journal] Artículo
        [article-magazine] Artículo
        [article-newspaper] Artículo
        [book] Libro
        [chapter] Capítulo
        [dataset] Conjunto de datos
        [entry-dictionary] Entrada
        [entry-encyclopedia] Entrada
        [manuscript] Manuscrito
        [paper-conference] Ponencia
        [patent] Patente
        [post] Publicación
        [post-weblog] Publicación de blog
        [report] Informe
        [review] Reseña
        [review-book] Reseña de libro
        [software] Software
        [speech] Discurso
        [standard] Norma
        [thesis] Tesis
        [webpage] Página web
       *[other] {""}
    }
picker-paste-refusal =
    { $reason ->
        [paste-off] El pegado está desactivado en Ajustes.
        [unsupported-system] El pegado automático no está disponible aquí.
        [no-target] No hay ninguna app en la que se pueda pegar la cita.
        [copy-only] Para esta app está activada la opción «Solo copiar».
        [nonstandard-shortcut] Usa el comando de pegado propio de esta app.
        [target-changed] La app o ventana de destino cambió.
        [clipboard-changed] { picker-delivery-clipboard-changed }
        [paste-expired] Ha caducado la solicitud de pegado.
        [no-permission] Ibis necesita tu aprobación para pegar.
        [accessibility-required] Ibis necesita permiso de Accesibilidad para pegar de forma segura.
        [terminal] Pega tú la cita en la terminal.
        [remote-desktop] Pega tú la cita en el escritorio remoto.
        [virtual-machine] Pega tú la cita en la máquina virtual.
        [secure-field] Ibis no pega en los campos de contraseña.
        [secure-input] “Entrada de teclado segura” está activada.
        [elevated-app] { $named ->
            [yes] { $app } se ejecuta como administrador.
           *[no] La app se ejecuta como administrador.
        }
        [selection-not-shown] Ibis reemplaza solo el texto que te mostró.
        [citation-not-selected] Ibis solo reemplaza una cita si la seleccionas.
        [prior-paste] { picker-delivery-prior-paste }
       *[paste-unavailable] Ibis no pudo confirmar dónde iría el texto.
    }
picker-delivery-copied =
    { $reason ->
        [explicit-copy] Copiado. Pulsa { $key } para pegar.
        [clipboard-changed] { picker-paste-refusal }
        [nonstandard-shortcut] Copiado. { picker-paste-refusal }
        [terminal] Copiado. Usa el comando Pegar de la terminal.
        [citation-not-selected] Copiado. Selecciona la cita anterior y luego pulsa { $key }.
        [elevated-app] { $named ->
            [yes] Copiado. { $app } se ejecuta como administrador. Pulsa { $key } allí.
           *[no] Copiado. La app se ejecuta como administrador. Pulsa { $key } para pegar.
        }
        [prior-paste] Copiado. { picker-paste-refusal } { picker-delivery-check }
       *[refused] Copiado. { picker-paste-refusal } Pulsa { $key } para pegar.
    }
picker-delivery-paste-sent =
    { $named ->
        [yes] Se ha enviado el comando Pegar a { $app }.
       *[no] { picker-delivery-paste-sent-generic }
    }
picker-delivery-paste-sent-generic = Se ha enviado el comando Pegar.
picker-delivery-clipboard-changed = El portapapeles cambió. Copia la cita de nuevo.
picker-delivery-prior-paste = Es posible que Ibis ya haya enviado el comando Pegar.
picker-delivery-check =
    { $named ->
        [yes] Comprueba si la cita aparece en { $app }. Si falta, pulsa { $key } en esa app.
       *[no] Revisa tu documento y pulsa { $key } solo si falta la cita.
    }
picker-delivery-uncertain =
    { $reason ->
        [ctrl-held] { picker-delivery-ctrl-held }
        [v-held] { picker-delivery-v-held }
        [ctrl-and-v-held] { picker-delivery-ctrl-and-v-held }
        [word-field] { picker-word-field-unconfirmed }
       *[partial-input] Ibis no pudo enviar el comando Pegar por completo. { picker-delivery-check }
    }
picker-delivery-sent-copy-failed = Cita insertada en la aplicación. Ibis no pudo copiarla.
picker-delivery-app-unconfirmed = Cita enviada. { picker-delivery-check }
picker-delivery-app-unconfirmed-copy-failed = Cita enviada. Revisa el documento. Ibis no pudo copiar la cita.
picker-delivery-app-unconfirmed-generic = Cita enviada. Revisa el documento antes de volver a intentarlo.
picker-delivery-app-confirmed-generic = Cita insertada en la aplicación.
picker-delivery-partial-input = Ibis no pudo completar el pegado. Revisa el documento antes de volver a intentarlo.
picker-delivery-ctrl-held = Ibis ha enviado el comando Pegar. Pulsa y suelta Ctrl antes de escribir.
picker-delivery-v-held = Ibis ha enviado el comando Pegar. Pulsa y suelta V y borra la «v» que aparezca.
picker-delivery-ctrl-and-v-held = Ibis ha enviado el comando Pegar. Pulsa y suelta Ctrl y después V. Borra la «v» que aparezca.
picker-delivery-write-failed = El portapapeles no aceptó la cita. Inténtalo de nuevo.
picker-word-insert-editable = Insertar cita editable
picker-word-inserted = Se insertó una cita editable en Word.
picker-word-pasted-text = Word no pudo insertar una cita editable. Revisa el texto pegado en Word. No se actualizará.
picker-word-copied-text = La cita se copió como texto fijo porque Word no pudo insertar una cita editable. Pégala o vuelve a abrir el selector para intentarlo de nuevo.
picker-word-paste-uncertain = Word no pudo insertar una cita editable. Antes de volver a intentarlo, comprueba si ya hay una cita como texto fijo en el documento.
picker-word-insert-failed = Word no pudo insertar la cita editable. Vuelve a abrir el selector y elige Copiar para usar texto sin formato.
picker-word-field-unconfirmed = Word no ha confirmado la inserción. Comprueba si la cita está en el documento antes de volver a intentarlo.
update-title = Actualizando Ibis
app-newer-installed = Ya se ha instalado una versión más reciente de Ibis. Sal de Ibis y vuelve a abrirlo para usarla.
update-downloading = Descargando
update-installing = Comprobando e instalando
update-failed = No se ha instalado la actualización. Elige «Buscar actualizaciones» en Ajustes › Acerca de.
library-entries-to-check =
    { $count ->
        [one] 1 entrada para comprobar
        [many] { $count } entradas para comprobar
       *[other] { $count } entradas para comprobar
    }
library-more-not-listed =
    { $count ->
        [one] 1 más no aparece en la lista.
        [many] { $count } más no figuran en la lista.
       *[other] { $count } más no figuran en la lista.
    }

citations-documents = En Word, LibreOffice y otros documentos
citations-keys = En LaTeX, Markdown y Obsidian
citations-keys-description = Se usa al escribir claves de cita y en apps que Ibis no reconoce.
citations-apps = Formatos guardados para apps
citations-forget = Olvidar
citations-writings = Proyectos
settings-open-file = Abrir archivo de ajustes
settings-open = Abrir
settings-file-description = Los cambios en settings.json se aplican mientras Ibis está abierto.
picker-use-usual = Volver a usar { $format } en { $app }
picker-stop-writing = Dejar de usar { $name } en { $app }

copied-notice-suggested = Pegado en { $format }
copied-notice-suggestion = Formato sugerido: { $format }
copied-notice-change = Cambiar

picker-find-open = Abrir PDF o mostrar elemento en Zotero
shortcuts-action-find-open = Abrir PDF o mostrar elemento

citations-unlisted = Formato personalizado

picker-format-suggestion = Sugerido hasta que elijas un formato.
## The Ibis window

home-open = Abrir la ventana de Ibis
verify-command = Comprobar citas
verify-unsupported-file = Elige un archivo de manuscrito compatible.
verify-in-library = Encontrado en la biblioteca
verify-online = Encontrado en línea, fuera de la biblioteca
verify-not-found = No encontrado
verify-mismatch = No coincide
verify-fix = Corregir
verify-fixed = Corregido
verify-add = Añadir
verify-added = Añadido
verify-copy-original = Copiar texto original
verify-copy-corrected = Copiar texto corregido ({ $count })
verify-copied = Copiado
verify-ambiguous = Varias referencias coinciden.
verify-year = El año no coincide
verify-doi = El DOI no coincide
verify-title = El título no coincide
verify-page = La página está fuera del intervalo de páginas de la referencia.
verify-number = No hay una única referencia que corresponda a este número.
verify-online-unavailable = No se pudo comprobar en línea
verify-references = Referencias según OpenAlex
verify-cited-by = Obras que citan este trabajo según OpenAlex
verify-empty = No se encontraron citas
verify-empty-clipboard = El portapapeles no contiene texto que puedas comprobar.
verify-incomplete = Algunas citas no se pudieron leer ni verificar
pdf-index-queued = Archivos PDF · En cola: { $queued } · Ya en cola o indexados: { $known } · No disponibles: { $unavailable }.
pdf-index-status = Indexación de PDF · En espera: { $waiting } · Listos: { $ready } · Con errores: { $failed }.
pdf-index-ocr = Se ha reconocido el texto de { $page } de las { $total } páginas del PDF actual.
import-preflight-title = Comprobar el archivo que se va a importar
import-preflight-help = Comprueba qué entradas puede importar Ibis de un archivo BibTeX, RIS o EndNote XML.
import-preflight-choose = Elegir archivo para importar
import-preflight-count = Aceptadas: { $accepted } · Rechazadas: { $rejected }
import-preflight-more = { $count } entradas más rechazadas
import-preflight-incomplete = Se ha alcanzado el límite de lectura. Quedan entradas por revisar.
import-preflight-line = Línea { $line }
import-preflight-entry = Entrada sin nombre
import-preflight-duplicate = Esta clave de cita o identificador de registro está duplicado
import-preflight-placeholder = Esta clave de cita es un marcador de posición.
import-preflight-too-large = Esta entrada es demasiado grande para leerla.
home-share-references = Compartir estas referencias
home-document = Este documento
home-cited = Referencias citadas
home-choose-document = Elegir documento…
home-drop-document = Suelta aquí un archivo de Word, OpenDocument, Markdown, LaTeX o Quarto.
home-report-changed = Este informe está desactualizado. Vuelve a comprobar el documento.
home-check-document-help = Comprueba las citas y busca problemas en este documento.
home-reveal-file-help = Selecciona el documento en su carpeta.
home-open-link-help = Abre el enlace en el navegador.
home-fix-rename-help = Sustituye { $from } por { $to } en la línea que se muestra.
home-check-library-help = Comprueba los identificadores, los nombres y las copias gratuitas de esta biblioteca.
home-review-help = Revisa los cambios antes de guardarlos en el archivo.
home-check-document = Comprobar documento
home-finish-document = Finalizar documento…
home-export-references = Exportar referencias
home-export-bibtex = Exportar BibTeX…
home-export-ris = Exportar RIS…
home-export-csl-json = Exportar CSL-JSON…
home-export-csv = Exportar CSV…
home-export-cff = Exportar CITATION.cff…
home-export-html = HTML…
home-export-markdown = Markdown…
home-export-text = Texto sin formato…
home-export-rich-text = Texto enriquecido…
home-save-bibliography = Guardar bibliografía
home-history = Historial
home-history-all = Todo el historial
home-history-since-opening = Desde que se abrió Ibis
home-citation-style = Estilo de cita
home-review-pack = Revisar paquete
home-change-selection = Cambiar selección
home-open-with = Abrir con…
home-continue-without-files = Continuar sin los archivos
home-pack-total = { $summary } · { $files } archivos · { $bytes } bytes
home-pack-unresolved = Cita sin resolver omitida — { $key }
home-pack-excluded = Se omitió de { $file } — { $title }
home-pack-no-files = Sin adjuntos disponibles — { $title }
home-pack-some-files = Algunos adjuntos no están disponibles — { $title }
home-edit-pack = Editar paquete
home-pack-format = Formato del paquete
home-pack-folder = Carpeta
home-pack-zip = ZIP
home-share-pack = Compartir paquete
home-archive-snapshot = Buscar instantánea archivada
home-finding-snapshot = Buscando una instantánea archivada…
home-no-snapshot = Wayback no tiene una instantánea para este enlace.
online-archive-requested = Wayback aceptó la solicitud. La URL de la instantánea aún no está disponible.
home-open-document = Abrir documento
home-reveal-file = Mostrar archivo
home-copy-file = Copiar archivo
home-file-copied = Se ha copiado el paquete. Pégalo en Mail, Mensajes o una carpeta del Finder.
home-copy-pack = Copiar
home-list-copied = Se ha copiado la lista de lectura. Pégala en un chat o correo electrónico.
home-include-reference-files = Archivos de referencia (.bib, RIS, CSL-JSON, CSV)
home-copy-hint-text = Retorno copia la lista de lectura como texto para pegarla en un chat o correo.
home-copy-hint-files = Retorno copia el paquete como un solo archivo. Pégalo en Mail, Mensajes o una carpeta del Finder.
home-recopy = Copiar cita
home-open-reference = Abrir referencia
home-refresh = Actualizar
home-pack-summary = { $references ->
    [one] 1 referencia
    [many] { $references } referencias
   *[other] { $references } referencias
    } · { $attachments ->
    [one] 1 adjunto
    [many] { $attachments } adjuntos
   *[other] { $attachments } adjuntos
    }
home-current-draft = Borrador actual
home-chosen-references = Referencias elegidas
home-choose-references = Elegir en el selector
home-save-pack = Guardar paquete…
home-start-references = Iniciar un archivo de referencias…
home-paste-to-add = Pegar para añadir…
home-reference-input = Introduce un identificador, referencia o título.
home-add-reference = Añadir referencia
home-references-filename = Referencias
home-finished-suffix = finalizado
home-cancel = Cancelar
home-opening = Abriendo…
home-loading-library = Leyendo la biblioteca…
home-reading-history = Leyendo citas recientes…
home-checking = Comprobando citas…
home-checking-online = Comprobando enlaces y DOI en línea…
home-exporting = Exportando referencias…
home-finishing = Haciendo una copia estática…
home-copying = Preparando la cita…
home-packing = Preparando el paquete para compartir…
home-saving = Guardando…
home-cancelling = Cancelando…
home-cancelled = Cancelado.
home-done = Listo.
home-unsupported-document = Elige un documento de Word, OpenDocument, Markdown, Quarto, R Markdown, LaTeX o Typst.
home-unreadable-document = Ibis no pudo leer este documento.
# The Ibis window's subtitle for a checked document.
home-checked =
    { $citations ->
        [one] 1 cita
        [many] { $citations } citas
       *[other] { $citations } citas
    }{ $findings ->
        [0] {""}
        [one] {" · "}1 necesita atención
        [many] {" · "}{ $findings } requieren atención
       *[other] {" · "}{ $findings } requieren atención
    }
home-local-check = Comprobado sin conexión. Activa «Acciones en línea» para verificar también los enlaces y los DOI.
home-incomplete-check = No se pudo comprobar parte del documento.
home-check-marker = Marcador de cita ilegible
home-check-missing = { $key } no está en tu biblioteca
home-check-ambiguous = { $key } coincide con más de una referencia
home-check-damaged = La entrada para { $key } no se puede leer
home-check-renamed = { $key } ahora es { $current }
home-check-everything = Se cita toda la bibliografía.
home-check-quote-page = Cita textual sin número de página.
home-check-review = Revisa la cita de { $key }
home-check-doi = DOI no válido para { $key }
home-check-doi-not-found = Crossref no tiene registro de { $doi }
home-check-doi-unavailable = No se pudo verificar { $doi } con Crossref
home-check-doi-update = Crossref indica que hay una actualización de { $doi }: { $update }
home-update-retracted = retractación
home-update-partial = retractación parcial
home-update-withdrawn = retirada
home-update-corrected = corrección
home-update-concern = aviso de preocupación
home-update-reinstated = restablecimiento
## The Ibis window as a document inspector, and Review Changes.
home-added-by-ai = Añadido por IA
home-documents = Documentos
home-needs-attention = Requiere atención
home-citations = Citas
home-document-no-citations = Este documento aún no tiene citas.
home-share-action = Compartir…
# Where a citation is. Word and OpenDocument count paragraphs; text files count lines.
home-place-paragraph = Párrafo { $line }
home-place-line = Línea { $line }
home-review-changes = Revisar cambios
home-tidy-file = Ordenar archivo de referencias…
home-show-diff = Mostrar diferencias
home-change-added = Añadido
home-change-removed = Eliminado
home-change-changed = Modificado
home-change-moved = Trasladado
home-applied = Se aplicaron cambios.
bib-change-apply = { $count ->
        [one] Aplicar 1 cambio
        [many] Aplicar { $count } cambios
       *[other] Aplicar { $count } cambios
    }
## The Ibis plugin in each Obsidian vault, in Settings and Welcome.
settings-obsidian = Obsidian
settings-obsidian-footer = Ibis instala su complemento en las bóvedas en las que lo actives y lo mantiene actualizado.
settings-obsidian-vault-off = Sin instalar
settings-obsidian-vault-on = Instalado y activado
settings-obsidian-vault-outdated = Instalado · Hay una actualización pendiente
settings-obsidian-vault-disabled = Instalado · Desactivado en los complementos de la comunidad de Obsidian
settings-obsidian-reopen = Vuelve a abrir la bóveda en Obsidian. Si Obsidian lo solicita, activa los complementos de la comunidad.
settings-obsidian-failed = Ibis no pudo hacer el cambio en su complemento de esta bóveda. Comprueba que pueda guardar archivos en la carpeta de la bóveda y vuelve a intentarlo.
settings-obsidian-update = Actualizar
settings-welcome-obsidian-more = Encontrarás más bóvedas en Ajustes › { settings-editor-title }.
## Welcome: the menu bar and the Office step.
picker-native-cite = Citar…
picker-native-review-additions = Revisar…
settings-welcome-office-button = Añadir a Office
settings-welcome-recommended = Recomendado
settings-welcome-get-started = Empezar
settings-welcome-zotero-found = Encontrado en este Mac
settings-welcome-file-line = Un archivo .bib, RIS o EndNote de tu gestor de referencias
settings-welcome-create-line = Crea un archivo vacío y añade artículos por DOI o título
settings-welcome-sample-line = Explora Ibis con publicaciones conocidas, desde Shannon hasta Darwin
settings-welcome-shortcut-change = Cámbialo aquí ahora o en Ajustes en cualquier momento.
settings-welcome-library-line = Empieza en Mi biblioteca, abre un archivo o prueba las referencias de ejemplo. Puedes volver a abrir esta guía desde Ayuda.
settings-welcome-library-footer = Puedes cambiar tu elección más tarde en Ajustes.
settings-welcome-office-footer = El Mac te pide la contraseña una vez. Después, vuelve a abrir Word, PowerPoint o Excel y elige Ibis en la pestaña Inicio.
settings-welcome-paste-sentence = El estudio cambió nuestra forma de medir la información
settings-welcome-writing-title = ¿Dónde escribes?
settings-welcome-writing-line = Elige las opciones que correspondan. El primer formato de clave que elijas será el predeterminado.
settings-welcome-writing-footer = Puedes cambiar estas opciones en cualquier momento en Ajustes.
settings-welcome-writing-latex = LaTeX
settings-welcome-writing-markdown = Markdown o Pandoc
settings-welcome-writing-word = Word
settings-welcome-writing-word-line = Con el complemento de Ibis
settings-welcome-writing-google-docs = Documentos de Google
settings-welcome-writing-anywhere = En cualquier otro sitio
settings-welcome-writing-anywhere-line = Ibis adapta el formato a cada app
settings-privacy = Privacidad
settings-monochrome-menu-bar = Icono monocromo en la barra de menús
settings-monochrome-menu-bar-line = Muestra el icono de Ibis en un color, como los iconos del propio sistema.
settings-monochrome-menu-bar-words = barra de menús bandeja icono color monocromo negro blanco plantilla
# Lines of `ibis retraction-check`, after adding a reference and on flagged search results. $updates lists the updates.
online-doi-no-updates = { $doi } — Crossref no registra ninguna retractación ni corrección.
online-doi-not-found = { $doi } — Crossref no tiene registro de este DOI.
online-doi-unavailable = { $doi } — Ibis no pudo verificar este DOI con Crossref.
online-doi-invalid = { $doi } — Este no es un DOI válido.
online-doi-updates = { $doi } — Crossref registra los siguientes avisos: { $updates }. Consulta el aviso de la editorial antes de citar la obra.
online-update-notice = aviso de { $update }
online-update-related = { $update } ({ $doi })
# Lines of `ibis open-access`. $version is Unpaywall's word for the copy, such as acceptedVersion.
online-oa-free = { $doi } — Copia de acceso gratuito ({ $version }): { $url } Comprueba que el texto completo corresponda a la versión que citas.
online-oa-closed = { $doi } — Unpaywall tiene un registro de esta obra, pero no ha encontrado una copia gratuita.
online-oa-not-found = { $doi } — Unpaywall no tiene registro de este DOI.
online-oa-unavailable = { $doi } — Ibis no pudo verificar este DOI con Unpaywall.
# Lines of `ibis check-identifiers` and `ibis suggest-names`. $key is a citation key; $value a DOI, ISBN or names.
review-invalid-doi = { $key } — El DOI { $value } no es válido.
review-invalid-isbn = { $key } — El dígito de control del ISBN { $value } no coincide.
review-doi-not-found = { $key } — doi.org no tiene constancia del DOI { $value }.
review-doi-tidied = { $key } — Escribe el DOI como { $value }.
review-doi-found = { $key } — Crossref tiene un registro que coincide exactamente con el título y el año: DOI { $value }.
review-names = { $key } — ORCID proporciona nombres más completos: { $value }.
review-nothing = Nada que cambiar.
review-offline = Comprobado solo en este equipo. Activa «Acciones en línea» y Crossref para consultar doi.org y Crossref.
review-not-checked = { $count ->
    [one] No se ha comprobado una obra en línea. Vuelve a intentarlo más tarde.
    [many] No se han comprobado { $count } obras en línea. Vuelve a intentarlo más tarde.
   *[other] No se han comprobado { $count } obras en línea. Vuelve a intentarlo más tarde.
}
home-check-link-dead = Enlace roto: { $url }
home-check-link-unavailable = No se pudo comprobar este enlace: { $url }
home-check-link-refused = Este enlace no está permitido por las reglas de enlaces en línea.
home-exported = Se han guardado las referencias citadas.
home-export-partial = Se guardaron las referencias que Ibis podía exportar. Algunas citas necesitan atención.
home-export-empty = No hay referencias identificadas que se puedan exportar.
home-finished =
    Se guardó una copia estática con { $citations ->
        [one] una cita
        [many] { $citations } citas
       *[other] { $citations } citas
    } y { $references ->
        [one] una referencia.
        [many] { $references } referencias.
       *[other] { $references } referencias.
    }
home-finish-left = Revisa los marcadores que quedan fuera del cuerpo del documento.
home-finish-markers = Revisa las citas marcadas antes de realizar una copia estática.
home-finish-no-markers = El documento no contiene marcadores de cita que se puedan convertir.
home-finish-style = No se pudo crear una copia estática de estas citas con este estilo.
home-finish-destination = Elige un nuevo archivo del mismo tipo que el documento original.
home-no-citations = Cuando cites una referencia, aparecerá aquí.
home-history-off = El historial de citas recientes está desactivado.
home-cited-group = { $document } · { $app }
home-no-reference-link = Ibis no ha encontrado ningún archivo o enlace que pueda abrir para esta referencia.
home-copied = Cita copiada.
home-no-draft = Empieza una cita en el selector y elige «Compartir estas referencias».
home-library-created = Se ha creado un archivo de referencias.
home-reference-library = Elige un nombre de archivo .bib para tus referencias.

## The palette: the format chooser and More (ui/Palette).
palette-back = Atrás
palette-run = Ejecutar
palette-recent = Recientes
palette-citation = Esta cita
palette-reference = Esta referencia
palette-library = Esta biblioteca
palette-ibis = Ibis
palette-word = Este documento de Word
picker-online-lookup = Buscar en línea
picker-online-enable-lookup = Activar y buscar
picker-online-lookup-named = Buscar «{ $query }» en línea
picker-online-lookup-title = Buscar en línea
picker-online-confirm-lookup = ¿Quieres activar las acciones en línea para añadir referencias? Las consultas en línea envían el identificador, la URL o las palabras que introduzcas. Ibis interpreta en este equipo las citas jurídicas que pegues.
picker-online-confirm-pdf = ¿Buscar { $id } en línea? Ibis envía el identificador que ha leído en el PDF.
picker-online-save-to-stage = Guardar esta referencia para añadirla a un borrador
# A search result's flag from the last online check, shown as a card while the row is selected.
picker-flag-retracted = Retractado
picker-flag-withdrawn = Retirado
picker-flag-partial = Retractado parcialmente
picker-flag-concern = Aviso de preocupación
picker-flag-corrected = Corregido
picker-flag-update-line = Crossref indica que hay un aviso sobre esta obra. Léelo antes de citarla.
picker-flag-dead-link = Enlace roto
picker-flag-dead-link-line = El enlace no funcionaba la última vez que se comprobó.
picker-flag-archived-line = El enlace no funcionaba la última vez que se comprobó. Hay una copia archivada disponible.
picker-flag-open-notice = Abrir aviso
picker-flag-open-doi = Abrir DOI
picker-flag-open-archive = Abrir copia archivada
picker-online-retraction = Comprobar si ha habido una retractación o corrección
picker-online-dead-link = Ver enlace
picker-online-archive = Buscar una copia en Wayback Machine
picker-online-save = Solicitar una copia pública en Wayback Machine
picker-online-bibtex = Guardar en BibTeX
picker-online-zotero = Guardar en Zotero
picker-online-undo = Deshacer la incorporación de la referencia
picker-online-copy = Copiar resultado en línea
picker-online-open-pdf = Abrir PDF gratuito
picker-online-choose-bibtex = Elegir archivo .bib…
picker-online-attachment = PDF
picker-online-confirm-save = Guardar referencia
picker-online-cancel-save = Cancelar
picker-online-cite-existing = Citar la referencia existente
picker-online-saved-bibtex = Referencia guardada en BibTeX.
picker-online-saved-zotero = Referencia guardada en Zotero.
picker-online-saved-pdf = Referencia y PDF guardados en Zotero.
picker-online-pdf-failed = Referencia guardada en Zotero. Zotero no adjuntó el PDF.
picker-online-undone = Se ha deshecho la incorporación de la referencia.
palette-peek = Mostrar la vista rápida de la referencia
picker-word-bibliography = Insertar bibliografía
picker-word-refresh = Actualizar citas
picker-word-restyle = Cambiar el estilo del documento
picker-word-restyle-named = Cambiar el estilo del documento a { $format }
palette-actions-title = { -commands-name }
palette-search-actions = Buscar comandos
picker-add-reference = Añadir referencia…
picker-cited-since-opening = Referencias citadas desde que se abrió Ibis
picker-switch-library = Cambiar biblioteca…
picker-open-named-source = Abrir { $name }
picker-commands = Comandos
picker-keys-navigation = Navegación
picker-keys-search = Buscar
picker-keys-deliver = Pegar o copiar
palette-no-actions = No hay acciones coincidentes
palette-running = { $action }…
palette-added = Referencia añadida.
palette-removed = Referencia eliminada.
palette-style-order = Se usa el orden de referencias que determina el formato.
palette-your-order = Se respeta el orden en que has elegido las referencias.
palette-undone = Se ha deshecho el cambio en la cita.
palette-redone = Se ha rehecho el cambio en la cita.
palette-started-over = Cita borrada.
palette-cleared = Búsqueda borrada.
palette-dismissed = Se ha cerrado el aviso.
palette-open-reference = Abrir referencia
palette-open-at-page = Abrir en la página
palette-reveal-in-zotero = Mostrar en Zotero
palette-page-example = Selecciona una referencia de PDF y luego escribe >abrir en la página 42.
picker-format-title = Formato
palette-search-formats = Buscar formatos
palette-no-formats = No hay formatos coincidentes
picker-format-pin = Fijar formato
picker-format-unpin = Dejar de fijar el formato
picker-format-remember-app = Guardar para esta app
picker-format-menu-remembered = Formato guardado para esta app: { $format }
picker-format-options = Opciones de formato
picker-format-back-to-references = Volver a las referencias
palette-choose = Elegir
palette-no-matches = No hay coincidencias
palette-use-again = Volver a usar { $format } en { $app }
palette-use-for-app = Usar para { $app }
palette-use-default = Usar en todas partes
palette-use-this-paste = Usar solo esta vez
palette-style-unavailable = No disponible ahora mismo
palette-preview-example = Ejemplo
palette-preview-key = Lo que pega Ibis
palette-preview-more = y { $count } más
palette-preview-unavailable = No hay vista previa para este formato.
palette-words-source = abrir carpeta de archivos zotero mostrar biblioteca
palette-words-reveal-source = mostrar ubicación archivo carpeta Finder Explorador de archivos
palette-words-choose-source = biblioteca archivo bib Zotero abrir cambiar elegir
palette-words-project-entry = bibliografía bib entrada falta copiar
palette-words-project-choose = proyecto comprobar archivo bib bibliografía
palette-words-project-stop = dejar comprobar comparación bib bibliografía
palette-words-format = formato estilo APA Pandoc LaTeX sintaxis compartir exportar BibTeX DOI JSON
palette-words-share = compartir exportar enviar copiar referencias
palette-words-peek = detalles vista previa vista rápida información
palette-words-change-last = editar reemplazar cita anterior de nuevo
palette-words-reference-list = bibliografía referencias obras citadas lista entradas pegar copiar
palette-words-citation-focus = cita referencia ficha seleccionar foco
palette-words-citation-edit = editar detalles cita localizador página
palette-words-citation-move-left = mover reordenar anterior izquierda referencia cita
palette-words-citation-move-right = mover reordenar siguiente derecha referencia cita
palette-words-citation-remove = eliminar quitar referencia cita
palette-words-keep-order = conservar orden secuencia clasificación
palette-words-session-references = bibliografía historial lista citadas referencias
palette-words-forget-recent = borrar historial privacidad recientes
palette-words-pin = fijar flotar mantener ventana abierta
palette-words-keys = atajos teclado teclas ayuda combinación
palette-words-settings = ajustes opciones preferencias configurar
palette-words-quit = salir cerrar terminar
reason-strict-citation = El modo estricto requiere una cita completa sin pérdidas ni problemas de fuentes.
    .app = Comprueba las opciones de fuente y cita antes de volver a intentarlo.

# The desktop's bundled command. Never execute another program to check its version.
command-install = Instalar el comando ibis
command-install-button = Instalar
command-install-description = Busca y cita desde la terminal con la misma biblioteca y los mismos ajustes.
command-remove = Quitar comando
command-checking = Comprobando el comando ibis…
command-missing = Sin instalar
command-matching = ibis { $version } — coincide con esta app
command-different = ibis { $version } — versión distinta de la de esta app
command-foreign = Se está usando otro comando ibis: { $path }. No se puede consultar su versión.
command-profile = Añade esta línea al perfil de tu shell y vuelve a abrir la terminal. Ibis comprueba el PATH de la app.
command-copy = Copiar
command-copied = Copiado
command-failed = No se pudo cambiar el comando ibis. Comprueba los permisos de la carpeta e inténtalo de nuevo.

# Source status and reading warnings; separate from citation warnings.
source-warning-zotero-newer-than-tested = Esta versión de Zotero es más reciente que la que se probó con Ibis. Los resultados parecen correctos, pero actualiza Ibis cuando puedas.
source-warning-cloud-synced-directory = La biblioteca está en una carpeta sincronizada con la nube. Los cambios pueden tardar en aparecer.
source-warning-citation-keys-unavailable = No se pudieron leer las claves de Better BibTeX. Los elementos sin un campo de clave de cita en Zotero se quedan sin clave.
source-warning-syntax = No se pudo leer una entrada, por lo que Ibis la omite.
source-warning-duplicate-key = Varias entradas tienen la misma clave o el mismo identificador e Ibis las omite todas.
source-warning-field = No se pudo convertir un campo por completo. Revisa esta entrada.
source-warning-work-limit = La biblioteca es demasiado grande para leerla en su totalidad.
source-warning-invalid-attachment = El enlace de un adjunto no es válido.
source-warning-pdfs-not-kept = Esta carpeta contiene PDF que Ibis aún no ha registrado.

# Per-setting reset actions name their setting for assistive technology.
settings-use-default = Usar el valor por omisión para { $setting }
settings-default-restored = Se ha restaurado el valor por omisión de { $setting }
settings-undo-default = Restaurar el valor por omisión de { $setting }
settings-details = Detalles…
settings-shortcut-words = atajo teclado teclas combinación

## Citation diagnostics carried to clients before rendering.
problem-empty-selection = No hay nada que citar.
problem-too-many-items = Una cita puede contener como máximo { $count } referencias.
problem-invalid-locator = Corrige la página o ubicación de esta referencia.
    .named = La página o ubicación de { $reference } está vacía o tiene caracteres de control.
problem-invalid-rich-text = Corrige el texto anterior o posterior a esta referencia.
    .named = El texto anterior o posterior a { $reference } tiene caracteres que Ibis no puede escribir.
problem-output-too-large = La cita es demasiado grande para escribirla.
problem-unsupported-form = Este formato no admite la forma de cita elegida.
    .app-named = { $reference }: la forma { $form } no se puede usar en este formato o grupo.
    .named = { $output } no puede escribir { $reference } de esta forma o con estas opciones.
    .app = Elige “Nombre entre paréntesis”, cita la referencia por separado o elige otro formato.
    .bibliography = Quita de la lista las referencias que este estilo no admite.
problem-missing-item = La referencia se ha eliminado mientras se preparaba la cita.
    .named = La referencia { $reference } se ha modificado o eliminado mientras se preparaba la cita.
    .app = Vuelve a buscar.
problem-changed-item = La referencia ha cambiado mientras se preparaba la cita.
    .named = La referencia { $reference } ha cambiado mientras se preparaba la cita.
    .app = Vuelve a buscar.
problem-missing-key = Esta referencia no tiene clave de cita.
    .named = { $reference } no tiene clave de cita.
    .app = Asigna una clave en tu biblioteca (en Zotero, con el campo Citation Key o Better BibTeX) o elige un estilo.
problem-missing-details = Aún faltan datos para citar esta referencia. Añádelos en tu biblioteca.
    .named = Aún faltan datos para citar { $reference }.
    .app = Añade un título o un autor en tu biblioteca.

problem-ambiguous-key = Varias referencias comparten esta clave de cita.
    .named = Varias referencias comparten la clave de cita de { $reference }.
    .app = Asigna una clave distinta a cada referencia en tu biblioteca.
problem-conflicting-key = Esta referencia tiene claves de cita contradictorias.
    .named = { $reference } tiene más de una clave de cita en su biblioteca.
    .app = Conserva una sola clave en tu biblioteca o elige un estilo.
problem-invalid-key = Este formato no admite la clave de cita de esta referencia.
    .named = La clave de cita de { $reference } tiene caracteres que { $output } no puede escribir.
problem-unsupported-output = Este formato de cita no está disponible.
    .named = No existe un estilo con el nombre { $output }.
problem-unsupported-timestamp = Este formato de cita no puede incluir una marca de tiempo. Elige un formato diferente.
problem-invalid-locale = Este idioma para las citas no está disponible.
    .named = Ese idioma para las citas no está disponible.
problem-cancelled = Se ha cancelado la cita.
problem-formatter-unavailable = La cita no se pudo escribir en este momento.
    .named = La cita no se pudo escribir en este momento. Inténtalo de nuevo.
problem-annotation-mismatch = Esta anotación pertenece a otra referencia.
    .named = La anotación dada para { $reference } pertenece a otra referencia.
problem-not-citable = Este elemento no se puede citar como referencia.
    .named = { $reference } es un elemento que no se puede citar como referencia, como una nota.
problem-not-from-zotero = Ibis no ha leído esta referencia en una biblioteca de Zotero.
    .named = Ibis no ha leído { $reference } en una biblioteca de Zotero. Zotero no puede encontrar la referencia.
    .app = Cita la referencia desde tu biblioteca de Zotero o elige otro formato.
problem-missing-doi = Una referencia seleccionada no tiene DOI utilizable.
    .named = { $reference } no tiene DOI utilizable.
    .app = Elige BibTeX en el menú de formato de cita.

## Native command failures.
app-failure-cli-status = No se pudieron leer los ajustes de la herramienta de línea de comandos.
app-failure-set-cli-installed = No se pudieron cambiar los ajustes de la herramienta de línea de comandos.
app-failure-copy-cli-profile = No se pudo copiar la configuración del shell.
app-failure-hide-picker = No se pudo ocultar el selector.
app-failure-copy-editor-endpoint = No se pudo copiar la dirección del editor.
app-failure-copy-version = No se pudo copiar la versión.
app-failure-set-window-size = No se pudo guardar el tamaño de la ventana.
app-failure-undo-window-position = No se pudo restaurar la posición de la ventana.
app-failure-copy-project-entry = No se pudo copiar la entrada de la referencia.
app-failure-finish-paste-guide = No se pudo finalizar la configuración de pegado.
app-failure-row-context = No se pudieron leer los detalles de la referencia.
app-failure-find-zotero = No se pudo consultar el estado de Zotero.
app-failure-find-sources = No se pudieron encontrar bibliotecas.
app-failure-open-found-library = Esta biblioteca no se pudo abrir.
app-failure-configure-shortcuts = No se pudieron abrir los ajustes del atajo.
app-failure-use-sample-library = No se pudieron abrir las referencias de muestra.
app-failure-use-zotero-libraries = Elige al menos una biblioteca de Zotero, sin repeticiones.
app-failure-recent-references = No se pudieron leer las referencias recientes.
app-failure-search = No se pudo completar la búsqueda.
app-failure-drag-paste-app = No se pudo arrastrar la app Ibis.

app-command-no-library = Elige una biblioteca para buscar.
app-project-error-invalid-name = Asigna al proyecto un nombre de 1 a 80 caracteres, sin caracteres de control.
app-project-error-duplicate-name = Un proyecto ya tiene ese nombre. Elige otro nombre.
app-project-error-not-found = Ese proyecto ya no está disponible. Elige un proyecto de nuevo.
app-project-error-too-many = Ibis guarda un máximo de 64 proyectos. Quita uno antes de añadir otro.
app-project-error-invalid = La definición del proyecto no es válida. Comprueba los ajustes.
app-project-error-changed = El proyecto o destino cambió. Abre el menú de formato de nuevo.
app-project-error-editor = El editor ha indicado el formato para esta solicitud. Termínala antes de cambiar de proyecto.
app-project-error-output = El formato de este proyecto no está disponible en el selector. Elige otro formato.
app-settings-error-unreadable = No se pudo leer o guardar el archivo de ajustes.
app-settings-error-invalid = El archivo de ajustes no es válido. Abre Ajustes para revisarlo.
    .settings = settings.json no es válido. Ibis usa los últimos ajustes que pudo leer.
app-settings-error-newer = Los ajustes proceden de una versión más reciente de Ibis. Actualiza Ibis antes de cambiarlos.
app-settings-error-read-only = Los ajustes son de solo lectura. Cambia los permisos del archivo de ajustes para poder escribir en él y vuelve a intentarlo.
app-command-output-not-saved = No se pudo guardar la elección del formato.
app-command-delivery-not-saved = El formato se guardó, pero no se pudo guardar la opción de pegar.

app-command-page-missing = Referencia { $number }: { $label } necesita una página o un intervalo. Escríbelo después de la etiqueta o borra { $label }.
app-command-page-invalid = Referencia { $number }: después de la etiqueta { $label } debe haber una página o un intervalo válidos. Corrige el valor o borra { $label }.
app-command-locator-missing = Referencia { $number }: { $label } necesita un valor. Escríbelo después de la etiqueta o borra el localizador.
app-command-locator-invalid = Referencia { $number }: { $label } necesita un valor válido. Corrígelo o borra el localizador.
app-reference-number = Referencia { $number }
app-command-locator-conflict = Referencia { $number }: no se puede combinar un localizador introducido a mano con uno capturado.
app-command-bibliography-unsupported = Este estilo no admite las siguientes referencias: { $references }. Quítalas de la lista para continuar.

## MCP validation facts.
app-bibliography-unavailable = No se pudo preparar la bibliografía. Inténtalo de nuevo.
app-bibliography-not-saved = No se pudo guardar la bibliografía. Inténtalo de nuevo.
app-bibliography-name-taken = Ya existe un archivo con ese nombre. Elige otro nombre.
app-bibliography-format = Guárdalo como .rtf, .html o .txt.
app-clipboard-unavailable = No se pudo escribir en el portapapeles. Inténtalo de nuevo.

app-recent-history-not-saved = No se ha podido borrar el historial de citas recientes. Inténtalo de nuevo.
app-project-citation-conflict = Las claves de cita { $keys } identifican otras obras en la bibliografía. Revísala antes de copiar.

app-settings-error-changed = Los ajustes han cambiado mientras se guardaban. Inténtalo de nuevo.
app-settings-error-busy = Otra instancia de Ibis está guardando los ajustes. Espera a que termine y vuelve a intentarlo.
app-settings-error-still-saving = Los ajustes aún se están guardando. Vuelve a comprobarlo en un momento.
app-settings-error-document-format = Elige un estilo para los documentos.
app-settings-error-key-format = Elige un formato de clave para LaTeX, Markdown y Obsidian.
app-project-error-context-unavailable = No se pudo leer la bibliografía y el estilo de cita del documento. Inténtalo de nuevo.
app-project-error-invalid-context = Indica una bibliografía y un estilo CSL como valores simples en el documento.
app-project-error-ambiguous-context = Más de un proyecto tiene esta bibliografía y este estilo de cita. Elige el proyecto por su nombre.
app-failure-open-settings-file = No se pudo abrir el archivo de ajustes. Inténtalo de nuevo.

## Command-line requests, diagnostics and reports.

-cli-name-library = indica una biblioteca con --file PATH, --zotero o --zotero-group ID
settings-backup-no-settings = todavía no hay ajustes en este equipo. Abre Ibis y elige los tuyos.
settings-backup-current-newer = { $reason }. Actualiza Ibis antes de volver a intentarlo.
settings-backup-current-repair = { $reason }. Abre Ibis para repararlos.
settings-backup-exists = ese archivo ya existe. Elige otro nombre o añade --force para reemplazarlo.
settings-backup-not-saved = la copia de seguridad no se pudo escribir allí.
settings-backup-not-downloaded = la copia de seguridad aún no se ha descargado en este equipo. Ábrela en { $platform ->
        [macos] el Finder
        [windows] el Explorador de archivos
       *[other] Archivos
    } para descargarla y vuelve a intentarlo.
settings-backup-no-file = no hay ninguna copia de seguridad en esa ruta.
settings-backup-unreadable = el archivo de copia de seguridad no se pudo leer.
settings-backup-not-a-backup = ese archivo no es una copia de seguridad de los ajustes de Ibis.
settings-backup-settings-file = ese archivo contiene los ajustes de Ibis. Para crear una copia de seguridad, ejecuta ibis settings export FILE
settings-backup-invalid = la copia de seguridad no es válida: { $reason }.
settings-backup-changed = los ajustes han cambiado durante la restauración. No se ha restaurado nada. Inténtalo de nuevo.
settings-backup-newer = una versión más reciente de Ibis hizo la copia de seguridad. Actualiza Ibis para restaurarla.
settings-backup-zotero-entry = la copia de seguridad no es válida: la entrada { $position } de la biblioteca de Zotero es incorrecta.
settings-backup-settings-invalid = los ajustes de la copia de seguridad no son válidos.
settings-backup-unchanged = No se cambió nada.
settings-error-changed = settings.json ha cambiado mientras se guardaba. Inténtalo de nuevo
settings-error-busy = otra instancia de Ibis está guardando los ajustes.
settings-error-busy-retry = otra instancia de Ibis está guardando los ajustes. Espera a que termine y vuelve a intentarlo
settings-error-unreadable = settings.json no se pudo leer
settings-error-invalid = settings.json no es válido
settings-error-zotero-entry = settings.json contiene una entrada de biblioteca de Zotero no válida
settings-error-zotero-entry-at = settings.json no es válido: la entrada { $position } de la biblioteca de Zotero debe ser "user" o { "{" }"group": <ID entero no negativo>{ "}" }
settings-error-newer = settings.json fue escrito por una versión más nueva de Ibis
settings-error-backup-newer = settings.json.bak fue escrito por una versión más nueva de Ibis
settings-error-backup-invalid = settings.json.bak no es válido
settings-error-backup-unreadable = settings.json.bak no se pudo leer
quote-found-printed-page = El fragmento está en la página { $page } del PDF, con el número impreso { $label }.
quote-found-unknown-page = El fragmento está en la página { $page } del PDF. Comprueba el número impreso antes de citar.
quote-found-supplied-page = El fragmento está en la página { $page } del PDF. Ibis desconoce el número impreso y cita el que has indicado: { $label }.
quote-found-across-pages = El fragmento abarca las páginas { $page } y { $next } del PDF, con los números impresos { $label }.
# Settings and ibis agents share these app connections.
settings-ai-apps = Apps de IA
ai-apps-group = Apps en este equipo
ai-apps-command-line = línea de comandos
ai-apps-description = Conecta Ibis a las apps de IA de este equipo.
ai-apps-words = agentes MCP Claude Codex Cursor VS Code Copilot Gemini Windsurf LM Studio ChatGPT apps IA conectar desconectar quitar configuración manual
command-words = línea de comandos terminal shell PATH agentes MCP
ai-apps-checking = Comprobando apps de IA…
ai-apps-empty = No se encontraron apps de IA compatibles en este equipo.
ai-apps-refresh = Actualizar
ai-apps-not-connected = No conectado
ai-apps-connected = Conectado. Inicia una nueva sesión en la app para utilizar Ibis.
ai-apps-stale = El comando ibis se ha movido o falta.
ai-apps-different = Esta app tiene otra conexión con Ibis. Revisa la conexión que la sustituirá. Ibis guardará una copia de seguridad cuando la reemplaces.
ai-apps-plugin = Conectado mediante el complemento de Ibis.
ai-apps-connect = Conectar
ai-apps-disconnect = Desconectar
ai-apps-repair = Reparar
ai-apps-replace = Reemplazar conexión
ai-apps-command-needed = Instala Ibis en una ubicación permanente y vuelve a abrirlo para conectar esta app.
ai-apps-claude-connected = Conectado. Ibis no pudo encontrar el ejecutable de Claude Code para eliminar esta conexión.
ai-apps-claude-command-missing = Ibis no ha encontrado el ejecutable de Claude Code. Instala Claude Code y actualiza la lista para gestionar la conexión.
ai-apps-claude-replace = Claude Code tiene otra conexión con Ibis. Revisa la conexión que la sustituirá.
ai-apps-changed = Los ajustes de la app han cambiado. Revisa la conexión actualizada y vuelve a intentarlo.
ai-apps-action-unavailable = Esta acción ya no está disponible para la conexión.
ai-apps-connected-outcome = Ibis está conectado a { $app }.
ai-apps-connected-unrecorded = Ibis está conectado a { $app }, pero no pudo guardar la conexión en sus ajustes y no puede mostrar quién la autorizó. Desconecta la app y vuelve a conectarla para guardar la conexión.
ai-apps-permissions-off = { $app } sigue conectada. Ibis no pudo restaurar sus permisos y los ha desactivado. Vuelve a activarlos más abajo.
ai-apps-unrecorded =Ibis no pudo actualizar sus propios ajustes y { $app } sigue conectada. Comprueba que se pueda escribir en la carpeta de ajustes de Ibis y vuelve a intentarlo.
ai-apps-removed-outcome = Se ha eliminado la conexión de Ibis de { $app }.
ai-apps-copy = Copiar configuración manual
ai-apps-manual-setup = Configuración manual
ai-apps-setup-description = Pega la entrada del servidor de Ibis en los ajustes de otra app compatible con MCP.
ai-apps-setup-unavailable = Instala Ibis en una ubicación permanente y vuelve a abrirlo para copiar la configuración.
ai-apps-copied = Configuración copiada.
ai-apps-copy-failed = No se pudo copiar la configuración. Inténtalo de nuevo.
ai-apps-read-failed = No se pudieron comprobar las conexiones con las apps de IA. Actualiza la lista para volver a intentarlo.
ai-apps-change-failed = No se pudo confirmar el cambio de conexión.
ai-apps-failed = No se pudo cambiar la conexión con la app de IA. Comprueba los ajustes de la app y los permisos de la carpeta. Después, inténtalo de nuevo.
ai-apps-failed-detail = No se pudo cambiar la conexión con la app de IA. { $detail }
ai-apps-previous-restored = Ibis no pudo reemplazar su conexión en { $app } y restauró la anterior. { $detail }
ai-apps-previous-lost = Ibis no pudo reemplazar su conexión en { $app } ni restaurar la anterior. Hay una copia en { $copy }. Para volver a añadir la conexión, ejecuta { $command } en la terminal. { $detail }
# Short reasons inside a connection failure. They never quote a file.
ai-apps-cause-permission = permiso denegado
ai-apps-cause-read-only = el archivo es de solo lectura
ai-apps-cause-read-only-disk = el disco es de solo lectura
ai-apps-cause-in-use = otro programa lo está usando
ai-apps-cause-full = el disco está lleno
ai-apps-cause-unsafe-disk = este disco no puede guardarlo de forma segura
ai-apps-cause-system = error del sistema { $code }
ai-apps-kept = Los demás servidores y ajustes se conservan. Ibis guarda una copia de seguridad junto a cada archivo modificado, igual que el comando ibis agents.
app-failure-agent-apps = { ai-apps-failed }
app-failure-connect-agent-app = { ai-apps-failed }
app-failure-disconnect-agent-app = { ai-apps-failed }

# Native macOS picker and menu bar.
picker-native-app = Ibis
picker-native-panel = Ibis, selector de citas
picker-native-open = Abrir Ibis
picker-native-reset-position = Restablecer posición del selector
picker-native-quit = Salir de Ibis
picker-native-allow-paste = Permitir el pegado…
picker-native-use-references = Usar referencias
picker-native-check-document = Comprobar { $name }…
picker-native-bibliography-copied = Bibliografía copiada.
picker-native-bibliography-saved = Bibliografía guardada.
picker-native-paste-copy-mode = Ibis copia las citas. Pulsa ⌘V para pegarlas.
picker-native-open-library = Abrir biblioteca
picker-native-shortcut-unavailable = El atajo de Ibis no está disponible.
picker-native-shortcut-not-saved = Ibis no pudo confirmar que se guardó el atajo.
picker-native-start-over = Empezar de nuevo
picker-native-resumed-now = Donde lo dejaste, justo ahora
picker-native-resumed-minutes =
    { $count ->
        [one] Donde lo dejaste, hace 1 minuto
        [many] Donde lo dejaste, hace { $count } minutos
       *[other] Donde lo dejaste, hace { $count } minutos
    }
picker-native-format = Formato
picker-native-cite-highlight = Citar esta página
picker-native-format-value = Formato, { $format }
picker-native-search-hint = Busca en tu biblioteca por cualquier dato de la referencia.
picker-type-for-actions = Escribe > para buscar acciones
picker-native-resumed-other-app = Tu borrador está abierto en una app diferente.
picker-chosen-references = Referencias elegidas
picker-chosen-count = Selección: { $count }
picker-keyboard-help = Atajos de teclado
picker-key-move = Mover la selección
picker-key-run-action = Ejecutar acción
picker-key-next-control = Añadir las referencias pendientes o, si no hay ninguna, pasar al siguiente control
picker-key-previous-control = Control anterior
picker-key-close = Cerrar o borrar
picker-key-remove-last = Eliminar la última referencia
picker-key-deliver-by-number = Pegar o copiar por número
picker-key-move-token = Moverse entre fichas
picker-reopen-last = Cambiar la última cita
picker-row-menu = Acciones de la referencia
picker-row-files = Archivos
picker-peek-named = Mostrar la vista rápida de { $name }
picker-format-current = Formato actual
picker-row-copy-doi = Copiar DOI
picker-row-copy-bibtex = Copiar BibTeX
picker-row-copy-link = Copiar enlace
picker-row-copy-ris = Copiar RIS
picker-row-copy-csl-json = Copiar CSL-JSON
picker-row-open-link = Abrir enlace
picker-row-open-pdf = Abrir PDF
picker-row-open-pdf-in-zotero = Abrir PDF en Zotero
picker-row-reveal-pdf = Mostrar PDF en el Finder
picker-row-reveal-pdf-windows = Mostrar PDF en el Explorador de archivos
picker-row-reveal-pdf-linux = Mostrar PDF en la carpeta
picker-row-copy-pdf-path = Copiar ruta del PDF
picker-row-save-pdf-copy = Guardar PDF como…
picker-row-pdf-copy-saved = Se guardó una copia del PDF.
picker-row-show-in-bibdesk = Mostrar en BibDesk
picker-row-quick-look-pdf = Ver PDF en Vista rápida
picker-row-no-local-pdf = Esta referencia no tiene un PDF local que se pueda previsualizar.
picker-row-no-local-pdf-open = Esta referencia no tiene un PDF local para abrir.
picker-deliver-entry = Pegar o copiar entrada bibliográfica
picker-tray-recent-citations = Citas recientes
picker-tray-recent-bibliography = Copiar entrada bibliográfica · { $citation }
picker-tray-last-ai-request = Última solicitud de IA: { $time }
picker-command-palette = Paleta de comandos de PowerToys
picker-command-palette-help = Elige en qué bibliotecas puede buscar la Paleta de comandos en este equipo. Los resultados muestran títulos, autores y años.
picker-desktop-search-library = Mostrar referencias de { $name } en la búsqueda del escritorio
picker-spotlight-library = Mostrar referencias en Spotlight
picker-spotlight-named-library = Mostrar { $name } en Spotlight
picker-spotlight-explanation = Spotlight puede encontrar estos títulos en este Mac fuera de Ibis.
picker-larger-picker = Selector más grande
picker-sort = Ordenar resultados
picker-sort-relevance = Relevancia
picker-sort-year = Año
picker-sort-date-added = Fecha de incorporación
picker-remove-filter = Quitar { $filter }
picker-copy-instead = Copiar en vez de pegar
picker-copy-entry = Copiar entrada bibliográfica
picker-preview-note = Nota
picker-native-choose-title = Elige una biblioteca
picker-native-sample-intro = Prueba a citar aquí antes de elegir una biblioteca.
picker-sample-card-title = Prueba Ibis con referencias de muestra
picker-sample-card-line = Escribe shannon y pulsa Intro.
picker-sample-card-line-mac = Escribe shannon y pulsa Retorno.
picker-use-own-library = Usar tu propia biblioteca…
picker-native-practice-confirm = Cita de práctica
picker-native-practice-result = Tu cita de práctica
picker-native-login-offer = ¿Abrir Ibis al iniciar sesión?
picker-native-login-offer-turn-on = Activar
picker-native-login-offer-not-now = Ahora no
picker-native-notice-restart = Una actualización de Ibis está lista.
picker-native-notice-restart-action = Reiniciar para actualizar
picker-native-notice-crash = Ibis se cerró inesperadamente la última vez.
picker-native-notice-crash-action = Copiar informe
picker-native-notice-dismiss = Descartar aviso
picker-native-focus-footer = Llevar el foco al pie del selector
local-library = Biblioteca de Ibis
local-start = Abre Ibis para añadir tu primera referencia.
local-key = Clave de cita
local-venue = Publicación
local-merge = Fusionar referencias
local-keep = Conservar esta referencia y redirigir las citas a ella
local-preview = Vista previa de los cambios
local-origin = Fuente
local-disconnected = Fuente desconectada. Vuelve a conectarla para actualizar estas referencias.
picker-native-choose-hint = Añade referencias en Ibis o conecta una fuente.
picker-native-choose-to-search = Elige una biblioteca para buscar
picker-native-use-previous-zotero = Usar la biblioteca de Zotero de la versión Nightly anterior
picker-native-previous-zotero-unreadable = Ibis no pudo leer los ajustes de biblioteca de la versión Nightly anterior. Elige una biblioteca en la que buscar.
picker-native-settings-read-failed = Ibis no pudo leer tus ajustes.
picker-native-settings-replace-library = Reemplazar biblioteca…
picker-native-settings-paste-ready = Permitido
picker-native-settings-paste-access-needed = Sin permiso · Ibis copia la cita
picker-native-library-loading = Abriendo { $name }…
picker-native-library-loading-hint = Una biblioteca grande puede tardar un minuto en abrirse por primera vez.
picker-native-library-missing = No se encuentra { $name }
picker-native-library-missing-hint = Es posible que se haya movido o haya cambiado de nombre.
picker-library-gone = El archivo de la biblioteca se ha trasladado o eliminado. Aún puedes citar sus referencias.
picker-zotero-closed = Zotero se ha cerrado. Ibis muestra las referencias que leyó cuando Zotero estaba abierto.
picker-native-library-unreadable = No se puede leer { $name }
picker-native-locate-file = Buscar archivo…
# $reason is a complete explanation without its final period.
picker-native-library-unreadable-detail = { $reason }.
picker-native-library-unreadable-hint = Elige otro archivo de biblioteca o conecta Zotero.
picker-native-zotero-sharing-off = En Zotero, ve a Ajustes › Avanzado y activa “Permitir que otras aplicaciones de este equipo se comuniquen con Zotero”. Ibis volverá a intentarlo cada vez que se abra.
picker-native-select-reference = Selecciona una referencia primero.
picker-native-no-citation = Selecciona una referencia para citar.
picker-native-order-unavailable = Para conservar tu orden, añade al menos dos referencias y elige un estilo de cita.
picker-native-nothing-to-undo = No hay nada que deshacer.
picker-native-nothing-to-redo = No hay nada que rehacer.
picker-native-no-draft = No hay ninguna cita pendiente que puedas retomar.
picker-native-no-missing-file = No falta ningún archivo de biblioteca por localizar.
picker-native-text-limit = El texto del selector ya está en el límite de tamaño.
picker-native-no-notice = No hay ningún aviso que requiera una acción.
picker-native-no-search = El campo de búsqueda ya está vacío.
picker-native-citation-unavailable = Ibis no pudo preparar esta cita. Consulta las referencias y el formato seleccionados.
picker-native-find-library = Localizar { $name }…
picker-native-zotero = Zotero
picker-native-untitled = Sin título
picker-native-cited = En la cita
picker-native-journal-article = artículo de revista
picker-native-other-reference = Referencia
picker-native-author-others = { $author } { row-et-al }
picker-token-two-authors = { $first } & { $last }
picker-native-unmatched-segment = Elige una referencia para “{ $query }”.
picker-native-token = Cita: { $citation }
picker-native-locator-type = Tipo de localizador
picker-native-edit-page = Editar página o localizador
picker-native-return = Retorno
picker-native-open-source = Abrir la fuente
picker-native-text-larger = Texto más grande
picker-native-text-smaller = Texto más pequeño
picker-native-text-reset = Tamaño de texto por omisión
picker-native-density = Densidad de las filas
# macOS and Windows: search the library for text recognized on screen.
picker-native-search-from-screen = Buscar texto de la pantalla
picker-native-snip-no-text = No se encontró texto en esa área.
# Windows: the snipping overlay would not open.
picker-native-ocr-identity = Para leer imágenes, Windows necesita la versión empaquetada de Ibis. Escribe tu búsqueda.
picker-native-ocr-language = Instala el reconocimiento de texto para tu idioma en Configuración de Windows o escribe tu búsqueda.
picker-native-ocr-unavailable = Windows no pudo leer esta imagen. Escribe tu búsqueda.
picker-native-suggest-clipboard = Buscar una referencia en el portapapeles
picker-native-snip-unavailable = Windows no pudo abrir Recortes. Copia una captura con Impr Pant y elige «Usar captura de pantalla copiada».
picker-native-screen-recording-required = Para delimitar un área, autoriza a Ibis en «Grabación de pantalla y del audio del sistema» en Ajustes del Sistema. También puedes copiar una captura con Control+Mayúsculas+Comando+4, volver a elegir «Buscar texto de la pantalla» y seleccionar «Usar captura de pantalla copiada».
picker-allow-screen-recording = Abrir ajustes de grabación de pantalla
picker-use-copied-screenshot = Usar captura de pantalla copiada
# macOS: Screen Recording was just allowed; the system applies it only after Ibis restarts.
picker-native-screen-recording-restart = Después de autorizar a Ibis en «Grabación de pantalla y del audio del sistema», reinícialo para que macOS le permita ver la pantalla.
picker-native-restart-ibis = Reiniciar Ibis
# macOS: open Privacy & Security → Automation so Ibis may control Word.
picker-allow-automation = Abrir los ajustes de Automatización
# macOS: open Privacy & Security → Files and Folders so Ibis may read the library.
picker-allow-file-access = Abrir los ajustes de Archivos y carpetas
picker-word-automation-denied = En Privacidad y seguridad → Automatización, activa Microsoft Word en la sección de Ibis. También puedes volver a abrir el selector y elegir Copiar para usar texto sin formato.
picker-settings-unreadable = Ibis no pudo leer su archivo de ajustes
picker-settings-unreadable-hint = Abre Ajustes para revisar el problema o restablecer los ajustes. Tu biblioteca no ha cambiado.
picker-native-copied-screenshot = De la captura de pantalla que has copiado.
picker-native-reading-screen-text = Leyendo el texto de la pantalla…
picker-allow-paste = Activar el pegado…
picker-native-secure-input-shortcut = “Entrada de teclado segura” está activada. Es posible que el atajo no funcione.
picker-native-access-title = Permitir que { $app } pegue
picker-native-access-why = { $app } necesita permiso de Accesibilidad para pulsar ⌘V en la app desde la que lo abriste. Nunca lee lo que escribes.
picker-native-access-turn-on = Activa { $app } en la lista
picker-native-access-drag = Si no está en la lista, arrastra este icono hasta ella.
picker-native-move-earlier = Mover a una posición anterior
picker-native-move-later = Mover a una posición posterior
picker-native-reference-count = Selección: { $count }
picker-native-read-locator = { $term } { $value }
picker-native-read-prefix = Texto anterior a la cita: «{ $text }»
picker-native-read-more =
    { $count ->
        [one] luego 1 referencia más
        [many] luego { $count } referencias más
       *[other] luego { $count } referencias más
    }
picker-native-engine-disconnected = El motor de Ibis se ha detenido. Inténtalo de nuevo.
picker-native-engine-invalid = El motor de Ibis ha enviado una respuesta no válida.
picker-native-editor-delivery-unconfirmed = Ibis no pudo confirmar que el editor recibiera la cita.
picker-native-engine-peer = Ibis no pudo verificar su motor local.
picker-native-engine-newer = Hay una versión más reciente de Ibis en ejecución. Sal de esta versión y abre la más reciente.
picker-native-engine-launch = Ibis no pudo arrancar su motor local.
picker-native-engine-busy = Ibis ya está pegando o copiando otra cita.
picker-native-engine-changed = La cita ha cambiado. Revísala antes de volver a intentarlo.
picker-native-request-failed = Ibis no pudo finalizar esta solicitud. Inténtalo de nuevo.
picker-native-before-example = ver
picker-native-after-example = énfasis añadido
picker-native-form-narrative = Nombre en la frase
picker-native-copy-citation = Copiar cita
picker-native-copy-key = Copiar clave de cita
picker-native-window-document = Este documento
picker-native-window-document-empty = Suelta aquí un documento para comprobar las citas y exportar las referencias citadas.
picker-native-window-cited = Referencias citadas
picker-native-window-cited-empty = Las citas que hagas se muestran aquí, por documento y app.
picker-native-window-inbox = Bandeja de entrada
picker-native-window-inbox-empty = Revisa las referencias añadidas en los ajustes de Ibis en el Mac.
picker-native-window-share = Compartir
picker-native-window-share-empty = Crea un paquete de referencias, un archivo .bib y archivos PDF para compartir.
picker-native-copy-references = Copiar referencias
picker-native-paste-reference-list = Pegar lista de referencias
picker-native-copy-reference-list = Copiar lista de referencias
picker-native-reference-list-detail =
    { $count ->
        [one] La referencia que has citado en { $app } desde que abriste Ibis
        [many] Las { $count } referencias que has citado en { $app } desde que abriste Ibis
       *[other] Las { $count } referencias que has citado en { $app } desde que abriste Ibis
    }
picker-native-format-preview = Vista previa
picker-native-format-preview-unavailable = No hay vista previa disponible
picker-why-format = ¿Por qué este formato?
picker-why-documents = documentos
picker-why-keys = claves de cita
picker-why-this-app = esta app
picker-why-in-use = En uso
picker-why-alternative = Otro formato
picker-why-yours-label = Tu formato habitual para { $kind }
picker-why-suggested-label = Formato sugerido
picker-why-project = { $project } utiliza { $format } como formato.
picker-why-remembered = Ibis tiene guardado { $format } para { $app }.
picker-why-yours = { $format } es tu formato habitual para { $kind }.
picker-why-suggestion = Ibis sugiere { $format } para { $kind }.
picker-why-held = Elegiste { $format } para esta cita. { $reason }
picker-why-use-once = Usar una vez
picker-why-show-preview = Mostrar vista previa
picker-why-make-default = Usar por omisión
picker-why-make-default-for = Usar por omisión para { $app }
picker-peek-heading = Vista previa en { $format }
picker-sample-sentence = Los pueblos costeros siguieron usando sus propias tablas de mareas mucho después de que aparecieran los almanaques impresos
picker-sample-sentence-end = .
picker-sample-heading-references = Referencias
picker-sample-heading-bibliography = Bibliografía
picker-sample-heading-works-cited = Obras citadas
picker-peek-key = Clave
picker-peek-citation = Cita
picker-peek-entry = Entrada bibliográfica
picker-peek-choose-format = Elige un formato de cita para ver el resultado.
picker-peek-project = Comprueba la bibliografía del proyecto antes de previsualizar esta referencia.
picker-peek-no-entry = Con este formato, la app donde escribes genera la bibliografía.
picker-peek-numbered = El documento determina el número de la cita en el texto.
picker-peek-unavailable = No se pudo preparar la vista previa.
picker-native-paste-short = Pegar
picker-native-linux-paste-destination = la app anterior

picker-native-remember-format = Guardar formato para { $app }
picker-native-format-project = Proyecto: { $name }
picker-native-format-project-blocked = Abre { $name } en el selector de escritorio para comprobar la bibliografía antes de citar.
picker-native-use-usual = Volver a usar { $format }
picker-native-forget-format = Borrar el formato guardado para { $app }

# Settings navigation and preferences
settings-libraries = Bibliotecas
settings-connections = Conexiones
settings-connection-writing = Apps de escritura
settings-connection-services = Asistentes y servicios en línea
settings-connection-open = Abrir detalles
settings-google-docs = Google Docs
settings-google-docs-line = Inserta y actualiza citas desde la barra lateral de Ibis en Google Docs.
settings-google-docs-add = Añadir a Google Docs
settings-google-docs-connected = Conectado.
settings-google-docs-off = Sin conexión.
google-docs-pair = Google Docs quiere usar tu biblioteca. ¿Conceder acceso?
google-docs-allow = Permitir
google-docs-connect = Conectar con Ibis
google-docs-import-word = Cargar datos de citas de Word
google-docs-return-word = Guardar datos de citas para Word
google-docs-pairing = Permite el acceso en Ibis para usar tu biblioteca aquí.
google-docs-caret = Coloca el cursor en un párrafo fuera de una cita.
google-docs-storage = Este documento tiene demasiados datos de citas. Prueba con un documento más corto.
google-docs-missing = Faltan los datos de una cita. Comprueba el documento original.
google-docs-bibl = Esta pestaña ya tiene una bibliografía. Actualízala para poner al día las entradas.
google-docs-kept = Se conservaron las modificaciones
google-docs-origin-help = Origen HTTPS exacto de la barra lateral o del puente implementados
google-docs-language-help = Etiqueta de idioma de la interfaz de la barra lateral
google-docs-service = Servir la barra lateral de Google Docs en este equipo
google-docs-start-failed = Ibis no pudo iniciar la conexión con Google Docs. Comprueba el origen de la barra lateral y el puerto 37478.
settings-libreoffice = LibreOffice
settings-libreoffice-line = Citas actualizables en Writer desde el selector y el menú de Ibis.
settings-doi = Búsqueda de DOI y PubMed
settings-doi-line = Consulta un DOI o un identificador de PubMed cuando se lo pides.
settings-retractions = Crossref
settings-retractions-line = Busca retractaciones en Crossref cuando se lo pides.
settings-links = Comprobaciones de enlaces y Wayback Machine
settings-links-line = Comprueba un enlace o solicita una copia archivada a Wayback Machine cuando se lo pides.
settings-accent = Color de resaltado
settings-accent-line = Elige el color de resaltado del selector.
settings-accent-ibis = Ibis
settings-interface-language = Idioma de la interfaz
language-preview = Versión preliminar con traducción automática.
language-preview-name = { $name } (traducción automática preliminar)
settings-interface-language-line = { $review ->
    [machine] { language-preview } Elige el idioma de los menús y mensajes de Ibis.
   *[reviewed] Elige el idioma de los menús y mensajes de Ibis.
}
# The Mac's row, which opens System Settings. $review is "machine" while the
# language is a machine translation nobody fluent has reviewed yet.
settings-interface-language-system-line = { $review ->
    [machine] { language-preview } Elige el idioma de Ibis en Ajustes del Sistema › General › Idioma y región › Aplicaciones.
   *[reviewed] Elige el idioma de Ibis en Ajustes del Sistema › General › Idioma y región › Aplicaciones.
}
settings-interface-language-open = Abrir Ajustes del Sistema
settings-bibliography-format = Formato de bibliografía
settings-bibliography-format-line = Elige en qué formato se copian las entradas bibliográficas desde el selector.
settings-bibliography-rich-text = Texto enriquecido
settings-bibliography-plain-text = Texto sin formato
settings-row-citekey = Mostrar clave de cita
settings-row-citekey-line = Muestra la clave de cita de cada referencia en los resultados.
settings-row-doi = Mostrar DOI
settings-row-doi-line = Muestra el DOI de la referencia cuando está disponible.
settings-row-tags = Mostrar etiquetas
settings-row-tags-line = Muestra las etiquetas almacenadas con cada referencia.
settings-pinned-styles = Formatos fijados
settings-pinned-styles-line = Mantén los formatos favoritos cerca de la parte superior del menú Formato del selector.
settings-custom-styles = Estilos CSL personalizados
settings-custom-styles-line = Carga un archivo .csl independiente para usarlo en el selector y fijarlo como favorito.
settings-custom-style-load = Cargar estilo…
settings-custom-style-folder = Archivos de estilo instalados
settings-open-folder = Abrir carpeta
settings-recent-citations = Historial de citas
settings-recent-citations-line = Guarda un historial de las referencias citadas recientemente en este equipo.
settings-clear-history = Borrar historial de citas
settings-clear-history-line = Elimina las referencias recientes que Ibis ha guardado.
settings-learn-search = Aprender de mis citas
settings-learn-search-line = Usa tus citas en este equipo para ordenar los resultados de búsqueda que tengan la misma relevancia.
settings-clear-search-history = Borrar historial de búsqueda
settings-clear-search-history-line = Elimina lo que Ibis ha aprendido de tus citas.
settings-clear-button = Borrar
settings-screen-access = Lectura de pantalla
settings-screen-access-line = Permite a Ibis leer el texto de una captura de pantalla que hagas.
settings-permission-review = Revisar acceso
settings-ai-access = Acceso de la IA
ai-apps-success = Correcto
ai-apps-failure = Error
ai-apps-test = Probar búsqueda
ai-apps-test-help = Copia la solicitud y pégala en un chat nuevo de esta aplicación.
ai-apps-test-prompt = Usa Ibis para buscar un título en mi biblioteca. Pregúntame qué título buscar.
ai-add-reviewed = Se han revisado todas las referencias añadidas
settings-pause-ai = Pausar todo el acceso de las apps de IA a Ibis
settings-resume-ai = Reanudar el acceso de las apps de IA a Ibis
settings-pause-paste = Pausar el pegado
settings-resume-paste = Reanudar el pegado
settings-pause-ai-line = Detiene las solicitudes de asistentes hasta que vuelvas a permitir el acceso a Ibis.
settings-ai-paused = El acceso de las apps de IA a Ibis está en pausa.
settings-install-cli = Instalar la herramienta de línea de comandos
settings-install-cli-line = Elige una carpeta de tu PATH para el comando ibis.
settings-install-cli-windows = Añade la carpeta que contiene ibis.exe al PATH de tu usuario.
settings-install-cli-linux = Crea un enlace al comando ibis en ~/.local/bin sin cambiar los ajustes del sistema.
settings-tool-path-installed = Se ha instalado la herramienta de línea de comandos. Abre otra ventana de la terminal para usarla.
settings-install-cli-button = Instalar…
settings-copy-key = Copiar clave del ajuste
settings-cancel = Cancelar
settings-reset-page-confirm = ¿Restablecer los valores por omisión de esta página?
settings-licence-no-text = No se proporcionó ningún texto de licencia con este paquete.
settings-licence-see-notices = Consulta los avisos de licencia incluidos en el paquete.
settings-welcome-create = Crear una biblioteca…
settings-welcome-practice-prompt = Buscar “shannon”
settings-welcome-filename = references.bib
settings-tool-installed = Se instaló la herramienta de línea de comandos.
settings-install-cli-failed = Ibis no pudo crear el enlace. Elige una carpeta en la que tengas permiso de escritura y donde no exista el comando ibis.
settings-app-remembered-format = { $value }, guardado para esta app o sitio web.
settings-permission-screen-open = Abrir ajustes de grabación de pantalla
settings-library-path = Ruta
settings-library-details = Detalles de la biblioteca
settings-remembered = Apps y sitios con opciones guardadas
settings-remembered-line = Revisa o borra las opciones que has guardado para cada app o sitio web.
settings-remembered-empty = Aún no se han guardado opciones para ninguna app o sitio web.
settings-detail-select = Seleccionar
settings-detail-selected = Seleccionado
settings-detail-no-results = No se encontraron ajustes.
settings-detail-refresh = Actualizar
settings-about-links = Enlaces
settings-about-copy-version = Copiar versión
settings-doi-field = DOI
settings-doi-lookup = Buscar
settings-doi-enable = Activa las búsquedas en línea en Ajustes para citar por DOI.
ai-apps-reveal-config = Mostrar archivo de configuración
ai-apps-search-and-cite = Buscar y citar
settings-project-append = Permitir que se añadan referencias a la bibliografía de este proyecto
ai-add-setting = Añadir referencias
ai-add-setting-line = Ibis te pide confirmación antes de añadir cada referencia.
ai-add-verified = El catálogo encontró una coincidencia para este identificador.
ai-add-manual = Añadir referencias de apps configuradas manualmente
ai-add-review = Añadido por IA
ai-add-review-count =
    { $count ->
        [one] 1 referencia añadida por IA pendiente de revisión
        [many] { $count } referencias añadidas por IA pendientes de revisión
       *[other] { $count } referencias añadidas por IA pendientes de revisión
    }
ai-add-keep = Conservar
ai-add-remove = Quitar
ai-add-keep-all = Conservar todas las verificadas
ai-add-review-previous = Anterior
ai-add-review-next = Siguiente
ai-add-confirm-title = { $app } quiere añadir una referencia
ai-add-confirm-message = ¿Añadir “{ $reference }” a { $library }? { $reason }
ai-add-confirm-yes = Añadir
ai-add-confirm-no = No añadir
ai-add-no-identifier = La solicitud no incluye un identificador de catálogo reconocido.
ai-add-online-off = Las acciones en línea están desactivadas, por lo que Ibis no pudo verificar esta referencia.
ai-add-no-match = Ibis no pudo encontrar un registro de catálogo coincidente.
ai-add-lookup-unavailable = Ibis no pudo verificar esta referencia con el catálogo.
ai-add-conflicting-title = El título del catálogo no coincide con el que se ha indicado.
ai-add-receipt = { $app } ha añadido { $reference }
ai-add-zotero-authorize = Autorizar la incorporación de referencias a Zotero…
ai-apps-online = Buscar en línea
ai-apps-allow-once = Permitir una vez
ai-apps-remember = Recordar
ai-apps-recent = Solicitudes recientes
ai-apps-log-queries = Incluir texto de consulta en el registro de actividad
ai-apps-connect-for-controls = Vuelve a conectar esta app para configurar sus permisos por separado.
ai-apps-use-default = Usar valor por omisión
ai-apps-granted-settings = Has concedido este permiso en los ajustes de Ibis.
ai-apps-granted-cli = Has concedido este permiso desde la línea de comandos.
ai-apps-propose-outputs = Proponer inserciones y exportaciones
ai-apps-propose-outputs-line = En el selector, revisa las citas propuestas y elige dónde guardar las exportaciones.
picker-assistant-output = { $app } propuso { $title }.
picker-assistant-output-more = { $app } propuso { $title } y { $count } más.
picker-assistant-insert = Revisar cita
picker-assistant-export = Guardar exportación…
picker-assistant-export-done = Se guardó la exportación propuesta.
settings-library-include = Incluir en la búsqueda del selector
settings-library-include-line = Busca en esta biblioteca guardada al abrir Ibis.

## .bib tools: one line summing up a change before it is made.
bib-change-changed = { $count ->
        [one] 1 entrada cambiada
        [many] { $count } entradas cambiadas
       *[other] { $count } entradas cambiadas
    }
bib-change-added = { $count ->
        [one] 1 entrada añadida
        [many] { $count } entradas añadidas
       *[other] { $count } entradas añadidas
    }
bib-change-removed = { $count ->
        [one] 1 entrada eliminada
        [many] { $count } entradas eliminadas
       *[other] { $count } entradas eliminadas
    }
bib-change-moved = { $count ->
        [one] 1 entrada movida
        [many] { $count } entradas movidas
       *[other] { $count } entradas movidas
    }
bib-change-outside = Se modifica el texto que queda fuera de las entradas.
bib-change-none = Sin cambios.
## The Obsidian plugin. `node scripts/gen.mjs` writes these into
## plugins/obsidian/main.js, each by its name after `obsidian-` in camel case,
## in every language. The plugin fills in each variable as it is, so no
## translation may select on one, except `$count`: a message with it goes
## to the plugin as one text for each plural category, which the plugin
## picks by the number. Write the number as `{ $count }`, not as a word.

obsidian-no-matches = No hay referencias coincidentes
obsidian-type-to-search = Escribe para buscar tus referencias
obsidian-too-long = Esta nota es más larga de lo que el panel lee de una vez (64 KB), por lo que sus citas no figuran en la lista.
obsidian-update-ibis = Ibis: esta función necesita una versión más reciente del comando ibis. Actualiza Ibis y vuelve a intentarlo.
obsidian-not-installed = Ibis: no se ha encontrado el comando ibis. Instala Ibis desde ibiscite.org o indica la ruta del comando en los ajustes del complemento.
obsidian-failed = Ibis: { $reason }
obsidian-no-citation = Ibis: no hay cita para esta referencia
obsidian-untitled = Sin título
obsidian-paragraph-too-long = Ibis: este párrafo es demasiado largo para leerlo de una vez.
obsidian-paragraph-unreadable = Ibis no pudo leer las citas de este párrafo.
obsidian-not-in-libraries = Ibis: { $key } no está en tus bibliotecas.
obsidian-not-in-libraries-to-edit = Ibis: { $key } no está en tus bibliotecas, por lo que esta cita no se puede editar aquí.
obsidian-put-cursor = Ibis: coloca el cursor dentro de una cita como [@key, p. 4] para editarla.
obsidian-no-note-at = Ibis: no hay ninguna nota en { $path }.
obsidian-search-placeholder = Busca por autor, título, año o clave de cita. Para indicar una página, escribe, por ejemplo, p 12
obsidian-edit-placeholder = Añade una referencia o pulsa Intro para actualizar la cita
obsidian-key-insert = insertar
obsidian-key-update = actualizar
obsidian-key-add = añadir otra referencia
obsidian-key-narrative = nombre en la frase
obsidian-key-link = enlazar su nota
obsidian-key-cancel = cancelar
obsidian-chip = { $title }. Haz clic para cambiar la página o la forma de citar la referencia.
obsidian-remove = Quitar
obsidian-page-or-place = Página o ubicación
obsidian-before = Antes
obsidian-before-example = ver
obsidian-after = Después
obsidian-after-example = énfasis añadido
obsidian-narrative = Nombre en la frase
obsidian-suppress = Omitir autor
obsidian-insert-row = Insertar { $citation }
obsidian-update-row = Actualizar a { $citation }
obsidian-inserts = Inserta { $citation }
obsidian-updates = Cambia la cita a { $citation }
obsidian-no-key-to-cite = Ibis: esta referencia no tiene clave de cita y no se puede citar por clave.
obsidian-missing-details = Ibis: faltan datos de la cita en este resultado. Vuelve a buscar.
obsidian-no-key = sin clave de cita
obsidian-author-left-out = autor omitido
obsidian-chosen = seleccionada
obsidian-in-this-note = en esta nota
obsidian-recent = reciente
obsidian-note-changed = Ibis: la nota ha cambiado mientras se preparaba la cita. No se ha insertado nada. Inténtalo de nuevo.
obsidian-missing = No está en tus bibliotecas.
obsidian-missing-keys = Faltan en tus bibliotecas: { $keys }.
obsidian-no-note-named = Ninguna nota denominada { $links }.
obsidian-zotero-failed = Ibis: Zotero no pudo abrir { $key }.
obsidian-view = Referencias
obsidian-open-a-note = Abre una nota para ver qué referencias cita.
obsidian-note-unreadable = Ibis no pudo leer las citas de esta nota: { $reason }
obsidian-cites-nothing-yet = Esta nota todavía no tiene citas.
obsidian-cites-nothing = Ibis: esta nota aún no cita ninguna referencia de tus bibliotecas.
obsidian-note-cites-nothing = Esta nota aún no cita ninguna referencia de tus bibliotecas.
obsidian-notes-cite-nothing = Estas notas aún no citan ninguna referencia de tus bibliotecas.
obsidian-notes-heading = Notas
obsidian-copy-list = Copiar lista de referencias
obsidian-list-copied = Ibis: lista de referencias copiada.
obsidian-insert-list-text = Insertar lista de referencias como texto
obsidian-written-in-full = Se ha generado la lista completa.
obsidian-partly-read = La nota supera el tamaño que Ibis puede leer de una vez. La lista solo incluye las citas de la parte que se ha leído.
obsidian-note-link = nota
obsidian-template-not-found = Ibis: no se encontró la plantilla { $path }.
obsidian-folder-not-note = Ibis: { $path } es una carpeta, no una nota.
obsidian-open-note-placeholder = Busca por autor, título, año o clave de cita para abrir la nota de una referencia
obsidian-no-key-to-name = Ibis: esta referencia no tiene clave de cita que se pueda usar como nombre de la nota.
obsidian-library-files = Archivos de biblioteca
obsidian-library-files-about = Indica una ruta por línea para cada archivo .bib, CSL-JSON o RIS en el que quieras buscar. Usa una ruta absoluta, una que empiece por ~/ o una relativa a esta bóveda, como References/library.bib. Deja el campo vacío para usar las bibliotecas elegidas en Ibis.
obsidian-zotero-about = Incluye en la búsqueda la biblioteca local de Zotero, tanto si Zotero está abierto como si está cerrado.
obsidian-command = Comando ibis
obsidian-command-about = Deja el campo vacío para usar el comando que incluye la app de Ibis o para que se busque en PATH y en las ubicaciones donde lo instalan Ibis y Homebrew. El ajuste solo se guarda en este equipo.
obsidian-citations = Citas
obsidian-suggest = Sugerir referencias mientras escribes
obsidian-suggest-about = Al escribir la secuencia de activación en una nota, se muestran las referencias que coinciden, empezando por las más citadas últimamente. Pulsa Intro para insertar @ y la clave de cita. Elige [@ o @@ si otro complemento también usa @.
obsidian-trigger-brackets = [@ entre corchetes
obsidian-style = Estilo de cita
obsidian-style-about = Este estilo determina cómo se muestran las citas en las notas y cómo se genera la lista del panel de referencias y del comando «Insertar lista de referencias». Las propiedades csl y lang de cada nota, interpretadas según las reglas de Pandoc, tienen prioridad en esa nota.
obsidian-render = Mostrar las citas con el estilo elegido
obsidian-render-about = En la vista de lectura y en la vista previa en vivo, muestra las citas con el estilo de la nota, por ejemplo, (Vale, 2024a, p. 4) o el número de una nota al pie. El código de la cita se muestra al colocar el cursor dentro de ella.
obsidian-reference-notes = Notas de referencia
obsidian-folder = Carpeta
obsidian-folder-about = Carpeta en la que «Abrir nota de referencia» guarda una nota por referencia, con la clave de cita como nombre.
obsidian-template = Plantilla
obsidian-template-about = Elige una nota de esta bóveda como plantilla para las notas de referencia. Puedes usar cualquiera de estos campos: { $fields }. Deja el campo vacío para usar la plantilla de Ibis.
obsidian-references-base = Base de referencias
obsidian-references-base-about = Se crea al abrirla por primera vez en la carpeta indicada arriba. Muestra tus notas de referencia por año y ofrece una vista agrupada por tipo.
obsidian-open-base = Abrir base
obsidian-insert-citation = Insertar cita
obsidian-edit-citation-at-cursor = Editar cita en el cursor
obsidian-insert-live-list = Insertar lista de referencias que se actualiza automáticamente
obsidian-insert-list = Insertar lista de referencias
obsidian-open-reference-note = Abrir nota de referencia
obsidian-open-references-base = Abrir base de referencias
# The base of reference notes: its file name, its views and the name column.
obsidian-base-name = Referencias
obsidian-base-all = Todas las referencias
obsidian-base-by-type = Por tipo
obsidian-base-key = Clave
obsidian-show-references = Mostrar referencias en esta nota
obsidian-edit-citation = Editar cita
obsidian-open-note-for = Abrir la nota de { $key }
# How many works a note cites, in the References view and the status bar.
obsidian-byline-pair = { $first } y { $second }
obsidian-byline-others = { $first } { row-et-al }
obsidian-picked-count = { $count ->
    [one] { $count } referencia
    [many] { $count } referencias
   *[other] { $count } referencias
}
obsidian-cited-count = Referencias citadas: { $count }
# How many of a note's citations are not in the libraries, after the above.
obsidian-missing-count = Referencias que faltan: { $count }
# A reference note's section in the References view: the notes that cite it.
obsidian-cited-in =
    { $count ->
        [one] Citada en una nota
        [many] Citada en { $count } notas
       *[other] Citada en { $count } notas
    }
obsidian-cited-in-none = Ninguna nota de esta bóveda cita todavía { $key }.
# A picker row for a DOI, arXiv ID or ISBN that no library has.
obsidian-look-up = Buscar { $id } en línea
obsidian-look-up-about = La referencia no está en tus bibliotecas. Ibis te muestra la entrada antes de añadirla.
obsidian-online-off = Ibis: las búsquedas en línea están desactivadas. Activa «Acciones en línea» en Ibis › Ajustes › Bibliotecas y vuelve a intentarlo.
obsidian-service-off = Ibis: el servicio en línea que necesita esta consulta está desactivado. Actívalo en Ibis › Ajustes › Bibliotecas › Servicios en línea y vuelve a intentarlo.
# A citation whose reference Ibis has but cannot write in the chosen style.
obsidian-unwritten = Ibis no puede dar formato a esta referencia con el estilo elegido. Puede que falten datos, por ejemplo, si la lista de autores termina con «y otros».
# A library file named in the plugin's settings that is not on this computer.
obsidian-library-not-found = Ibis: se ha omitido { $path } porque no se ha encontrado. Revisa «Archivos de biblioteca» en los ajustes del complemento.
obsidian-no-library = No se ha encontrado el archivo de biblioteca { $path }. Revisa «Archivos de biblioteca» en los ajustes del complemento.
obsidian-library-gone = Ibis: no se ha encontrado un archivo de biblioteca. Revisa «Archivos de biblioteca» en los ajustes del complemento.
# The ibis command the plugin keeps running stopped by itself.
obsidian-stopped-because = Ibis se detuvo: { $reason }
obsidian-stopped-unexpectedly = Ibis se detuvo inesperadamente. Inténtalo de nuevo o actualiza Ibis.
obsidian-add-where = Ibis: para añadir una referencia, indica un archivo .bib en «Archivos de biblioteca» o activa Zotero en los ajustes del complemento.
obsidian-add-to = Añadir a { $library }
obsidian-cancel = Cancelar

obsidian-choose-style = Elegir el estilo de cita de esta nota
obsidian-browse-styles = Ver todos
obsidian-style-placeholder = Busca estilos de cita por nombre, disciplina o revista
obsidian-style-default = Usar el estilo predeterminado ({ $style })
obsidian-in-use = en uso
obsidian-style-set = Ibis: esta nota ahora usa el estilo { $style }.
obsidian-copy-note = Copiar nota con las citas formateadas
obsidian-note-copied = Ibis: se ha copiado la nota con las citas y las referencias en el estilo { $style }.
obsidian-references-heading = Referencias
obsidian-read-on-computer = Abre esta nota una vez en un ordenador con Ibis para ver aquí sus referencias.
obsidian-no-library-chosen = Ibis: aún no has elegido una biblioteca. Elige una en la aplicación Ibis, o indica un archivo de biblioteca o activa Zotero en los ajustes de este complemento.
obsidian-ready = Ibis está listo. Escribe @ en una nota para citar.
obsidian-did-you-mean = ¿Querías decir { $keys }?
obsidian-use-key = Usar { $key }
obsidian-key-changed = Se cambió { $old } por { $new } en esta nota.
obsidian-undo = Deshacer
obsidian-added = Se añadió { $key } a { $library }.
obsidian-add-undone = Se quitó { $key } de nuevo.
obsidian-flatpak-no-host = Ibis: Obsidian de Flathub no puede acceder al comando ibis. En Flatseal, permite que Obsidian se comunique con org.freedesktop.Flatpak, o ejecuta `flatpak override --user --talk-name=org.freedesktop.Flatpak md.obsidian.Obsidian`. Luego reinicia Obsidian.
# Quoting a reference's PDF, with the page the quotation is printed on.
obsidian-quote-from-pdf = Citar un fragmento del PDF de una referencia
obsidian-quote-reference-placeholder = Busca la referencia que quieres citar
obsidian-quote-placeholder = Escribe palabras del PDF de { $key }
obsidian-quote-type-words = Escribe al menos tres letras del fragmento que quieres citar.
obsidian-quote-no-pdf = Ibis: { $key } no tiene ningún PDF cuyo texto Ibis pueda leer.
obsidian-quote-page = Pág. { $page }
obsidian-quote-pdf-page = Página { $page } del PDF
obsidian-quoted = “{ $quote }”
obsidian-quote-page-unknown = Ibis: el PDF no indica el número impreso de la página donde está el fragmento. La cita no incluye el número de página. Añádelo a mano.

## The Word pane. `ibis word serve` hands the pane these in the app's
## interface language, each by its name after `word-pane-` in camel case,
## with the locator terms above. The pane fills in each variable as it is,
## so no translation may select on one, except `$count`, as for Obsidian.

word-pane-views = Panel de tareas de Ibis
word-pane-cite = Citar
word-pane-document = Documento
word-pane-clues = Marcadores de posición
word-pane-waiting = Esperando a Office.
word-pane-desktop = Ibis necesita Word, PowerPoint o Excel de escritorio en el Mac o en Windows. Si ya usas una de estas apps, actualiza Office.
word-pane-shortcut = Pulsa { $keys } para volver a Ibis con la búsqueda lista.
word-pane-plain-text = Aquí las citas se insertan como texto sin formato. Ibis guarda las referencias citadas en el archivo para generar su lista de referencias.
word-pane-reference-list = Insertar lista de referencias
word-pane-nowhere = Haz clic donde quieras insertar la cita, en el texto de una diapositiva o en una celda, y vuelve a intentarlo.
word-pane-unsaved = La cita está disponible, pero Ibis no pudo registrarla en la lista de referencias.
word-pane-search-library = Buscar en tu biblioteca
word-pane-search-replacement = Buscar otra referencia
word-pane-clear-search = Borrar búsqueda
word-pane-dismiss = Descartar mensaje
word-pane-references = Referencias
word-pane-start-title = Cita mientras escribes
word-pane-start-search = Busca en tu biblioteca por autor, título o año. Puedes añadir una página o un capítulo al final, como en “Vale 2024 p. 41”.
word-pane-start-insert = { $key } inserta la cita.
word-pane-start-add = Pulsa { $key } para añadir otra referencia a la misma cita.
word-pane-cited-here = Citado en este documento
word-pane-cited-in-file = Citado en este archivo
word-pane-export-cited = Copiar obras citadas
word-pane-find-in-pdf = Buscar en el PDF
word-pane-pdf-words = Palabras que quieres buscar
word-pane-back-to-results = Volver a los resultados
word-pane-pdf-nothing = Esas palabras no están en este PDF.
word-pane-pdf-page = Página { $page } del PDF
word-pane-printed-page = p. { $page }
word-pane-quote = Citar fragmento
word-pane-show-page = Mostrar página
word-pane-hide-page = Ocultar página
word-pane-zoom-page = Haz clic para acercar o alejar
word-pane-reading-list = Lista de lectura
word-pane-untitled-heading = Encabezado sin título
word-pane-not-copied = Word no ha permitido copiar el texto. Inténtalo de nuevo.
word-pane-nothing-cited = Este documento aún no tiene citas.
word-pane-cite-again = Buscar { $title }
word-pane-locator = Localizador
word-pane-locator-for = Localizador para { $title }
word-pane-untitled = Referencia sin título
word-pane-style = Estilo de cita
word-pane-style-for-new = Estilo de cita
word-pane-restyled = Ahora se usa { $title } en el documento.
word-pane-insert = Insertar cita
word-pane-add = Añadir
word-pane-add-tip = Añadir otra referencia a esta cita ({ $key }+Intro)
word-pane-more = Más
word-pane-prefix = Texto anterior a la cita
word-pane-suffix = Texto posterior a la cita
word-pane-omit-author = Omitir autor
word-pane-author-omitted = autor omitido
word-pane-in-citation = En esta cita
word-pane-remove = Quitar { $title }
word-pane-citations = Citas
word-pane-no-citations = Aún no hay citas.
word-pane-empty-citation = Cita vacía
word-pane-manual = Editada a mano
word-pane-missing = Faltan datos de la referencia
word-pane-locked = Vinculada a Zotero
word-pane-keep = Conservar
word-pane-restore = Restaurar
word-pane-citation-copied = Cita copiada.
word-pane-pdf-open-failed = Ibis no pudo abrir este PDF.
word-pane-update-citation = Actualizar cita
word-pane-swap = Sustituir
word-pane-cancel = Cancelar
word-pane-save = Guardar
word-pane-bibliography = Insertar bibliografía
word-pane-refresh-library = Actualizar desde la biblioteca actual
word-pane-delay-updates = Posponer los demás cambios hasta actualizar
word-pane-embedded-kept = No se encontraron algunas referencias. Se conservaron sus datos guardados.
word-pane-edit-bibliography = Editar bibliografía
word-pane-entry-text = Texto de reemplazo
word-pane-omit-entry = Omitir entrada
word-pane-restore-entry = Restaurar entrada
word-pane-refresh = Actualizar todas las citas
word-pane-language = Idioma de las citas
word-pane-style-language = Usar el idioma del estilo
word-pane-unlink = Desvincular citas
word-pane-unlink-title = ¿Desvincular citas?
word-pane-unlink-body = Las citas y la bibliografía pasarán a texto sin formato. Ibis y Zotero ya no podrán actualizarlas. Usa “Deshacer” en Word para recuperarlas.
word-pane-unlink-confirm = Desvincular
word-pane-unlinked = Las citas y la bibliografía ya están en texto sin formato.
word-pane-clue-help = Mientras escribes, añade un marcador de posición como { $example }. «Buscar marcadores de posición» muestra las coincidencias de cada uno. «Citar todo» los convierte en citas.
word-pane-find = Buscar marcadores de posición
word-pane-pick = Elegir otra coincidencia
word-pane-hide-matches = Ocultar coincidencias
word-pane-include = Incluir { $clue } al usar «Citar todo»
word-pane-no-match = No se encontró ninguna coincidencia
word-pane-cite-all = Citar todo
word-pane-no-clues = No se encontraron marcadores de posición.
word-pane-invalid-clue-empty-reference = Cada parte de un marcador de posición necesita una referencia.
word-pane-invalid-clue-too-long = Este marcador de posición es demasiado largo.
word-pane-invalid-clue-too-many-references = Hay demasiadas referencias en este marcador de posición.
word-pane-changed = Algunas citas cambiaron en Word. Actualiza la lista y vuelve a intentarlo.
word-pane-unavailable = Ibis no pudo responder. Abre Ibis y vuelve a intentarlo.
word-pane-no-library = Elige una biblioteca en Ibis y vuelve a intentarlo.
word-pane-word-error = Word no pudo finalizar esta acción.
word-pane-did-not-finish = Ibis no pudo actualizar las citas.
word-pane-empty-left = { $message } Es posible que en el documento quede una cita o una bibliografía vacía.
word-pane-action-engine-unavailable = No se pudo conectar con Ibis.
word-pane-action-engine-invalid-reply = Ibis devolvió una respuesta no válida.
word-pane-action-engine-failed = Ibis falló: { $reason }
word-pane-action-fields-refused = Ibis rechazó la solicitud: { $reason }
word-pane-action-document-changed = El documento cambió mientras Ibis trabajaba. Repite la acción.
word-pane-action-citation-changed = La cita seleccionada cambió. Vuelve a leer las citas.
word-pane-action-placeholder-changed = El documento cambió después de insertar el campo nuevo. Repite la acción.
word-pane-action-style-placement = Elige un estilo que mantenga las citas en el mismo lugar, en el texto o en las notas.
word-pane-action-choose-language = Elige un idioma de la lista.
word-pane-action-clues-changed = El documento cambió. Vuelve a buscar los marcadores de posición.
word-pane-action-field-missing = Word no conservó el campo nuevo.
word-pane-action-clues-not-formatted = Ibis no pudo dar formato a todos los marcadores de posición seleccionados.
word-pane-refusal-no-style = Elige un estilo de cita para este documento.
word-pane-refusal-unknown-style = Ibis no reconoce este estilo de cita.
word-pane-refusal-unreadable-prefs = Ibis no pudo leer los ajustes de las citas de este documento.
word-pane-refusal-unreadable-field = Ibis no pudo leer una cita. Comprueba si falta alguna referencia y prueba con «Sustituir».
word-pane-refusal-same-id = Ibis no pudo distinguir dos citas. Actualiza la lista y vuelve a intentarlo.
word-pane-refusal-reference = Ibis no pudo encontrar una referencia en tu biblioteca.
word-pane-refusal-citation = Este estilo no permite citar una de las referencias de la forma indicada.
word-pane-refusal-locator-not-printed = Este estilo no permite mostrar la página o sección que has introducido.
word-pane-refusal-style-cannot-write = Este estilo de cita no puede dar formato a las citas del documento.
# After a work's authors in the results, when the document cites it more than once.
word-pane-cited-times =
    { $count ->
        [one] citado { $count } vez
        [many] citado { $count } veces
       *[other] citado { $count } veces
    }
word-pane-copied =
    { $count ->
        [one] Se ha copiado { $count } obra en { $format }.
        [many] Se han copiado { $count } obras en { $format }.
       *[other] Se han copiado { $count } obras en { $format }.
    }
# How many of the placeholders found are ready to cite.
word-pane-clues-ready = Marcadores de posición listos: { $count } de { $total }
word-pane-clues-cited =
    { $count ->
        [one] { $count } marcador de posición citado.
        [many] { $count } marcadores de posición citados.
       *[other] { $count } marcadores de posición citados.
    }
word-pane-updates-made =
    { $count ->
        [one] { $count } actualización realizada en Word.
        [many] { $count } actualizaciones realizadas en Word.
       *[other] { $count } actualizaciones realizadas en Word.
    }
word-pane-no-updates = No se necesitan actualizaciones.
# Citations whose text the writer edited by hand, which a refresh left alone.
word-pane-kept-edited = Citas que conservan tus cambios manuales: { $count }.

## Each language's name in that language, for Settings' Language menu.
## Translations leave these out, so every reader finds their own language.
reason-zotero-web-key-needed = Añade tu clave de API de zotero.org en Ajustes › Bibliotecas.
reason-zotero-web-key-refused = zotero.org no aceptó tu clave de API. Puede estar mal escrita, eliminada o sin permiso para leer esta biblioteca. Añade una clave nueva en Ajustes › Bibliotecas.
reason-store-locked = El almacén de contraseñas está bloqueado. Desbloquéalo o sustituye la clave guardada.
reason-store-denied = Se denegó el acceso al almacén de contraseñas. Comprueba los permisos de la aplicación.
reason-store-unavailable = El almacén de contraseñas del sistema no está disponible. Comprueba que esté en ejecución.
reason-store-ambiguous = Hay varias claves para esta cuenta. Elimínalas y añade una sola clave.
reason-store-failed = El almacén de contraseñas no pudo completar la solicitud. Comprueba la cuenta antes de volver a intentarlo.
reason-zotero-web-unfinished = La sincronización con zotero.org está incompleta. Ibis la reanudará la próxima vez que sincronice.
app-library-zotero-web-key-needed = añade tu clave de API de zotero.org en Ajustes › Bibliotecas
app-library-zotero-web-key-refused = zotero.org no aceptó tu clave de API; puede estar mal escrita, eliminada o sin permiso para leer esta biblioteca
app-library-zotero-web-unfinished = la sincronización con zotero.org está incompleta. Ibis la reanudará la próxima vez que sincronice
app-library-zotero-web-offline = no se pudo conectar con zotero.org; comprueba tu conexión
app-library-zotero-web-busy = zotero.org pidió a Ibis que espere antes de volver a sincronizar
app-library-zotero-web-not-found = zotero.org no tiene esa biblioteca, o tu clave no puede verla
app-library-zotero-web-try-again = no se pudo leer zotero.org en este momento. Inténtalo de nuevo
picker-native-zotero-web = zotero.org
settings-zotero-web-my-library = Mi biblioteca
settings-zotero-web = zotero.org
settings-zotero-web-line = Usa tus bibliotecas de zotero.org sin la aplicación Zotero. Ibis las lee con tu clave y guarda una copia en este ordenador para usarlas sin conexión. Solo lectura.
settings-zotero-web-key = Clave de API
settings-zotero-web-key-line = Ibis guarda la clave en el almacén de contraseñas de este ordenador, nunca en su archivo de ajustes. Basta con una clave de solo lectura.
settings-zotero-web-key-saved = Guardada en este ordenador
settings-zotero-web-key-none = No añadida
account-identity = { $name } · ID de clave { $id }
account-uploads = Cuentas para subir archivos
account-zenodo = Zenodo (producción)
account-zenodo-sandbox = Zenodo Sandbox
account-gist = GitHub Gist
account-manage = Gestionar tokens
account-sandbox-help = Usa un token de prueba con solo el permiso deposit:write. Los tokens de producción se guardan por separado.
account-gist-help = Usa un token de GitHub solo con el permiso gist. Cualquiera con el enlace puede leer un Gist secreto.
settings-zotero-web-key-placeholder = Pega tu clave
settings-zotero-web-key-add = Añadir clave
settings-zotero-web-key-replace = Sustituir clave
settings-zotero-web-get-key = Crea una clave en zotero.org
settings-zotero-web-get-key-button = Abrir zotero.org
settings-zotero-web-forget = Quitar clave
settings-zotero-web-forget-line = Quita la clave de este ordenador. Tus bibliotecas en zotero.org no cambian.
settings-zotero-web-forget-button = Quitar
settings-zotero-web-libraries = Bibliotecas
settings-zotero-web-libraries-line = Activa las bibliotecas en las que buscar y citar. La primera sustituye a la biblioteca que usas ahora, con opción de deshacer.
settings-zotero-web-unreachable = No se pudieron listar tus bibliotecas
settings-zotero-web-sync = Última sincronización
settings-zotero-web-sync-line = Ibis pregunta a zotero.org por cambios cada pocos minutos y solo descarga lo que cambió. Edita tus referencias en Zotero o en zotero.org.
settings-zotero-web-sync-button = Sincronizar ahora
settings-zotero-web-syncing = Sincronizando con zotero.org…
settings-zotero-web-never = Aún sin sincronizar
settings-zotero-web-row-line = Usa tu biblioteca de zotero.org sin la aplicación Zotero.
settings-zotero-web-set-up = Configurar…
settings-zotero-web-welcome = Usar zotero.org…
settings-zotero-web-welcome-line = Tu biblioteca de Zotero en línea, sin la aplicación Zotero
choice-use-zotero-web = Usar zotero.org…

about-idea = Proponer una idea
ai-add-mcp-pending = Esperando la confirmación del usuario en Ibis.
ai-add-mcp-writing = Ibis está comprobando si la referencia se añadió a la biblioteca.
ai-add-mcp-added = Ibis añadió la referencia.
ai-add-mcp-rejected = Se cerró la solicitud sin añadir la referencia.
ai-add-mcp-removed = El usuario eliminó la referencia añadida en Ibis.
ai-apps-attachments = Leer archivos
ai-apps-attachment-defaults = Acceso predeterminado a archivos
app-share-page-pdfs = La carpeta Attachments contiene los archivos adjuntos.
app-tray-update-ready = Actualizar a Ibis { $value }…
attachment-text-outside-label = Leer adjuntos fuera de las carpetas de las bibliotecas
attachment-text-outside-description = Permite leer y empaquetar los adjuntos que indique una biblioteca en cualquier lugar del equipo, incluso fuera de sus carpetas y de las de Zotero. Las aplicaciones de IA que autorices también podrán leerlos. Siempre puedes abrir un archivo o mostrar su ubicación. Deja esta opción desactivada si usas archivos .bib de otras personas.
language-name-en-US = English
language-name-ar = العربية
language-name-zh-Hans = 简体中文
language-name-es = Español
language-name-ja = 日本語
libreoffice-addon-document = Indica un archivo .odt existente con --document.
libreoffice-addon-position = Usa --at con un número de párrafo positivo y el comando insert o bibliography.
libreoffice-addon-program = Se necesita LibreOffice con Python incluido. Asigna la ruta de la carpeta del programa a LIBREOFFICE_PROGRAM.
libreoffice-addon-close = No se pudo cerrar correctamente la automatización de Writer.
libreoffice-addon-reply = La automatización de Writer terminó sin responder.
libreoffice-addon-format = El archivo no es un documento de texto de Writer.
libreoffice-addon-start = No se inició la instancia privada de LibreOffice.
libreoffice-addon-open = Writer no pudo abrir el documento.
libreoffice-addon-read-only = Writer abrió el documento en modo de solo lectura. Ciérralo en las otras aplicaciones y comprueba los permisos.
libreoffice-addon-paragraph = No hay ningún párrafo de texto en la posición indicada.
libreoffice-addon-field-changed = Un campo de Writer cambió antes de poder guardarlo.
libreoffice-addon-no-citation = La cita del selector de Ibis no llegó a tiempo. Vuelve a elegirla.
libreoffice-addon-unfinished = LibreOffice no terminó el cambio. Revisa el documento y vuelve a intentarlo.
libreoffice-addon-open-first = Abre primero un documento de Writer.
libreoffice-addon-automation = Falló la automatización de Writer ({ $kind }).
libreoffice-addon-add-citation = Añadir cita…
libreoffice-addon-add-bibliography = Añadir bibliografía
libreoffice-addon-refresh = Actualizar citas
libreoffice-addon-restyle = Cambiar el estilo del documento…
libreoffice-addon-locator = Editar cita…
libreoffice-addon-step-insert = Añadir cita
libreoffice-addon-step-bibliography = Añadir bibliografía
libreoffice-addon-step-refresh = Actualizar citas
libreoffice-addon-step-locator = Editar cita
libreoffice-addon-not-writer = Las citas de Ibis se insertan en documentos de Writer. La cita está en el portapapeles.
libreoffice-addon-no-ibis = Ibis no está instalado o la extensión no lo encuentra. Instala Ibis desde ibiscite.org y vuelve a intentarlo.
libreoffice-addon-no-picker = Ibis no pudo abrir el selector. Abre Ibis y pulsa su atajo de teclado.
libreoffice-addon-failed = Ibis no pudo terminar. No se hizo ningún cambio.
libreoffice-addon-selection = Coloca el cursor en el texto principal o en una nota al pie y vuelve a intentarlo.
libreoffice-addon-on-clipboard = La cita está en el portapapeles. Puedes pegarla en su lugar.

home-check-library = Comprobar biblioteca
home-pack-numbered = Numerado
home-share-link = Compartir como enlace
home-share-link-help = Ibis guarda el paquete en esta carpeta de la nube y abre el menú para compartir. El servicio crea un enlace que permite a cualquiera que lo tenga abrir el paquete, incluidos los PDF.
home-include-pdfs = Incluir adjuntos
home-checking-identifiers = Comprobando DOI e ISBN…
home-checking-names = Consultando nombres más completos en ORCID…
home-checking-free-copies = Buscando copias gratuitas…
home-free-copy = Copia gratuita de «{ $title }»
home-uploading = Subiendo el paquete…
home-uploaded-gist = Se creó un Gist secreto con { $files } archivos. No aparece en las listas públicas, pero cualquiera que tenga el enlace puede leerlo.
home-upload-draft = Crear borrador en { $account }
home-upload-gist = Crear Gist secreto
home-review-gist = { $account } recibirá los archivos de texto que figuran a continuación. Los Gists no admiten PDF. Cualquiera con el enlace puede leer este Gist no listado.
home-review-draft = { $account } recibirá un borrador sin publicar. Solo tú puedes verlo hasta que lo publiques. Incluye solo archivos que tengas permiso para compartir.
home-upload-setup = Añade un token en Ajustes → Bibliotecas → Servicios en línea.
home-upload-open = Abrir en el servicio
home-upload-unknown = Ibis no pudo confirmar la subida. Revisa tus borradores o Gists antes de iniciar otra. Ibis no volverá a intentarlo.
home-upload-partial = Zenodo creó el borrador, pero Ibis no pudo confirmar todos los archivos. Ábrelo y revisa su contenido antes de continuar.
home-upload-changed = La cuenta o el paquete ha cambiado. Revisa el paquete de nuevo antes de subirlo.
home-upload-limit = Este paquete supera los límites del servicio. Revisa un paquete más pequeño.
home-zenodo-token-help = Crea un token de Zenodo solo con el permiso deposit:write
home-uploaded-zenodo = Se creó un borrador en Zenodo con { $files } archivos. Solo tú puedes verlo. Ábrelo, añade los autores y pulsa Publicar en Zenodo cuando esté listo.
home-check-near = ¿Querías decir { $keys }?
home-check-candidate = Puede que sea { $work }.
home-fix-add = Añadir a { $file }
home-fix-rename = Usar { $key }
home-fix-renamed = { $document } ahora cita { $key }.
home-check-trial = Puede faltar un dígito en el número de ensayo { $number }. Este registro usa { $digits } dígitos
home-rename-files = Cambiar nombre de los adjuntos…
home-free-pdfs = Obtener PDF gratuitos…
home-pack-omissions = Se omitieron adjuntos o no se pudieron guardar algunas referencias en todos los formatos.
home-library-kind-zotero = Biblioteca de Zotero
home-library-kind-file = Archivo de biblioteca
home-library-checked-never = Sin comprobar
home-library-checked-today = Comprobada hoy
home-library-references = { $count ->
    [one] Una referencia
    [many] { $count } referencias
   *[other] { $count } referencias
}
home-library-checked-days = { $count ->
    [one] Comprobada ayer
    [many] Comprobada hace { $count } días
   *[other] Comprobada hace { $count } días
}
maintenance-repair-title = ¿Reparar Ibis?
maintenance-repair-line = Ibis hará lo siguiente:
maintenance-repair-button = Reparar
maintenance-repair-nothing = No hay nada que reparar
maintenance-repair-nothing-line = Todo lo que Ibis añadió a otras aplicaciones está configurado y actualizado.
maintenance-repair-done = Ibis se ha reparado
maintenance-remove-title = ¿Eliminar Ibis?
maintenance-remove-line = Ibis hará los cambios que se indican a continuación y se cerrará. Se conservarán tus bibliotecas, documentos y ajustes.
maintenance-remove-button = Eliminar
maintenance-remove-done = Se quitó Ibis de las demás aplicaciones
maintenance-remove-done-line-macos = Ibis se cerrará y aparecerá en el Finder. Trasládalo a la papelera para terminar.
maintenance-remove-done-line-windows = Ibis se cerrará y abrirá Aplicaciones instaladas. Elige Ibis y luego Desinstalar.
maintenance-remove-done-line-linux = Ibis se cerrará. Elimínalo desde el gestor de software para terminar.
maintenance-ok = Aceptar
maintenance-failed = Algunos pasos no se completaron
maintenance-step-installation-remove = Eliminar la aplicación, el lanzador y el comando del usuario
maintenance-step-installation-repair = Restaurar el lanzador y el comando del usuario
maintenance-remove-done-line-user = Ibis se cerrará. Se ha eliminado la instalación del usuario.
maintenance-step-word-remove = Quitar de Word el complemento de Ibis y su certificado
maintenance-step-word-repair = Volver a configurar el panel de Ibis en Word
maintenance-step-libreoffice-remove = Quitar la extensión de Ibis de LibreOffice Writer
maintenance-step-obsidian-remove = Quitar el complemento de Ibis de la bóveda { $target }
maintenance-step-obsidian-repair = Actualizar el complemento de Ibis en la bóveda { $target }
maintenance-step-ai-remove = Quitar Ibis de { $target }
maintenance-step-ai-repair = Actualizar Ibis en { $target }
maintenance-step-cache-remove = Eliminar los datos descargados que Ibis puede volver a obtener
maintenance-step-failed = { $step } no se completó. { $detail }
onboarding-part-set-up = Configuración
onboarding-part-practice = Práctica
onboarding-part-yours = Personalización
picker-flag-zotero-line = Zotero indica que este trabajo se ha retractado. Lee el aviso antes de citarlo.
picker-online-free-copy = Buscar copia gratuita
picker-online-held = Ya está en { $library }
picker-online-held-unnamed = Ya está en tu biblioteca
picker-online-not-held = Aún no está en tus bibliotecas
picker-word-done = Listo en Word.
picker-word-not-done = Word no realizó la acción.
picker-native-cite-selection = Citar selección
picker-row-drag-file = Arrastrar archivo
picker-sort-by-relevance = Ordenar por relevancia
picker-sort-by-year = Ordenar por año
picker-sort-by-date-added = Ordenar por fecha de adición
picker-sorted-by = Ordenado por { $order }
picker-native-screen-capture-unavailable = El escritorio no permitió a Ibis hacer una captura de pantalla. Copia el texto y pégalo en Buscar.
picker-native-screen-reader-missing = Para leer texto en pantalla, instala Tesseract (paquete tesseract-ocr) y vuelve a intentarlo.
picker-native-screen-area = Arrastra sobre el texto que quieras leer. Pulsa Esc para cancelar.
picker-native-repeat-reference = Volver a citar esta referencia
picker-reference-already-added = Esta obra ya está en la cita. Elige «{ picker-native-repeat-reference }» para añadirla de nuevo.
picker-native-paste-reference-bibtex = Pegar BibTeX de las referencias citadas
picker-native-copy-reference-bibtex = Copiar BibTeX de las referencias citadas
picker-delivery-sent-to-app = { $named ->
    [yes] Cita insertada en { $app }.
   *[no] Cita insertada en la aplicación.
}
picker-suggestion-zotero-selection = { $count ->
    [one] 1 referencia seleccionada en Zotero
    [many] { $count } referencias seleccionadas en Zotero
   *[other] { $count } referencias seleccionadas en Zotero
}
picker-native-reference-bibtex-detail = { $count ->
    [one] BibTeX para tu archivo .bib de la referencia que citaste en { $app } desde que abriste Ibis
    [many] BibTeX para tu archivo .bib de las { $count } referencias que citaste en { $app } desde que abriste Ibis
   *[other] BibTeX para tu archivo .bib de las { $count } referencias que citaste en { $app } desde que abriste Ibis
}
reason-upload-sign-in = El servicio rechazó el token de acceso. Crea otro con los permisos que indica Ibis y vuelve a añadirlo.
reason-attachment-outside-library = Este adjunto está fuera de las carpetas de la biblioteca y de Zotero. Para leerlo o empaquetarlo, activa «Leer adjuntos fuera de las carpetas de las bibliotecas» en Ajustes de Ibis › Bibliotecas. Puedes abrirlo por tu cuenta.
reason-settings-invalid = Ibis no pudo leer el archivo de ajustes. Abre Ajustes para ver el problema o restablecerlos. La biblioteca no cambió.
recommended-title = Ajustes recomendados
recommended-line = Se adaptan a la mayoría de las personas. Cámbialos ahora o más tarde en Ajustes.
recommended-extras = La mayoría no los necesita
recommended-why-online = Solo consulta el identificador o título que añadas y comprueba si el trabajo del nuevo DOI se ha retractado.
recommended-why-recent = Muestra primero lo que citas a menudo. Los datos se guardan en este equipo.
recommended-why-learn = Aprende de tus búsquedas para ordenar los resultados. No se envía nada.
recommended-why-login = El atajo funciona en cuanto inicias sesión.
recommended-why-services = Unpaywall necesita tu correo, la comprobación de enlaces contacta con cada sitio y Wayback publica el enlace.
recommended-why-rows = Muestra más detalles en cada resultado y recarga las filas.
recommended-why-remember = Se abre con tu última búsqueda en lugar de un campo vacío.
recommended-why-preview = Un selector más ancho que muestra cada referencia junto a la lista.
shortcuts-hyprland = Pega esta línea en la configuración Lua de Hyprland para abrir Ibis con Super+I.
    { $binding }
shortcuts-hyprland-copy = Copiar el atajo de Hyprland
shortcuts-hyprland-manual = Configurar en Hyprland
updates-available-title = Ibis { $value } está disponible
updates-available-body = Abre Ajustes para instalarlo.
verify-not-checked = Sin comprobar
verify-author = El primer autor no coincide
verify-limit = Sin comprobar. Se alcanzó el límite de consultas en línea de esta solicitud
verify-retracted = Retractado
verify-concern = Hay una expresión de preocupación
word-pane-go-to-bibliography = Ir a la bibliografía
word-pane-document-preferences = Preferencias del documento
word-pane-more-actions = Más acciones
word-pane-adopt-zotero = ¿Quieres que Ibis gestione y actualice las citas de Zotero y la bibliografía de este documento?
word-pane-adopt-confirm = Usar Ibis
word-pane-refusal-zotero-confirmation = Zotero gestiona estas citas. Para cambiar, elige Actualizar citas en Ibis.
word-pane-tracked-title = Control de cambios activado
word-pane-tracked-body = Ibis actualizará las citas de este documento y Word registrará cada actualización como un cambio.
word-pane-tracked-confirm = Actualizar de todos modos
word-pane-include-paginated-urls = Incluir las URL de artículos paginados en las referencias
word-pane-use-medline-abbreviations = Usar abreviaturas de revistas de MEDLINE
word-pane-reconnected = Ibis se reinició y el panel se volvió a cargar. Inténtalo de nuevo.
word-pane-action-automation-failed = { word-pane-word-error }
word-pane-action-automation-code = Word no pudo completar la acción (error { $code }).
word-pane-action-need-key = Indica la referencia con --key.
word-pane-action-need-field = Elige con --field una cita de la lista de read.
word-pane-action-unknown-command = Comando desconocido: { $command }
word-pane-action-unknown-field = No existe el campo { $id }
word-pane-action-document-switched = Otro documento pasó al primer plano e Ibis dejó de hacer cambios.
word-pane-other-citations = { $count ->
    [one] Se conserva { $count } cita de { $app } sin cambios. Actualízala en { $app }.
    [many] Se conservan { $count } citas de { $app } sin cambios. Actualízalas en { $app }.
   *[other] Se conservan { $count } citas de { $app } sin cambios. Actualízalas en { $app }.
}
home-library-checked = { $changes ->
    [0] Sin cambios sugeridos
    [one] 1 cambio por revisar
    [many] { $changes } cambios por revisar
   *[other] { $changes } cambios por revisar
}, { $findings ->
    [0] no se encontró nada más.
    [one] 1 hallazgo más.
    [many] { $findings } hallazgos más.
   *[other] { $findings } hallazgos más.
}

settings-library-details-description = Qué contiene cada biblioteca y cómo reparar las que Ibis no puede leer.
settings-online-services-help = No se envía nada a un servicio hasta que lo actives. Con las acciones en línea activadas, los enlaces a software o contenido multimedia se consultan en el sitio de origen: PyPI, npm, CRAN, GitHub, Zenodo, YouTube, Vimeo, Spotify o Apple Podcasts.
settings-permissions-access = Acceso
settings-permissions-history = Historial
settings-word-refresh-blocked = Hay que actualizar el complemento de Word · macOS impide que Ibis acceda a la carpeta de Word. Pulsa Mostrar archivos para abrir ambas carpetas. Arrastra el nuevo ibis-word.xml sobre el anterior, elige Reemplazar y reinicia Word.
settings-word-show-files = Mostrar archivos
settings-updates-managed = { $value } mantiene Ibis al día. Actualiza Ibis como los demás paquetes de { $value }.
settings-updates-damaged = La descarga no coincidía con los datos de la versión e Ibis la eliminó. Inténtalo más tarde.
settings-updates-folder-locked = Ibis no puede escribir en su carpeta. Obtén la nueva versión en la página de versiones.
settings-updates-io = No se pudo guardar la actualización. Comprueba que haya espacio libre y vuelve a intentarlo.
settings-updates-whats-new = Novedades
settings-updates-channel = Canal de actualizaciones
settings-updates-channel-line = El canal estable ofrece versiones probadas y el nocturno incluye los últimos cambios.
settings-updates-channel-description = El canal estable ofrece versiones probadas y el nocturno incluye los últimos cambios. Al cambiar al estable, conservarás tu versión hasta que salga una versión estable más reciente.
settings-updates-channel-stable = Estable
settings-updates-channel-nightly = Nocturno
settings-file-sync-copies = Un servicio de sincronización creó una copia de este archivo: { $names }. Ibis solo usa settings.json. Revisa la copia, conserva los cambios que quieras y elimínala.
settings-repair-ibis = Reparar Ibis
settings-repair-ibis-line = Si algo deja de funcionar, vuelve a configurar lo que Ibis añadió a Word, Obsidian y las aplicaciones de IA.
settings-repair-ibis-button = Reparar…
settings-repair-ibis-words = reparar arreglar fallo reinstalar Word Obsidian complemento plugin
settings-remove-ibis = Eliminar Ibis
settings-remove-ibis-line = Quita Ibis de Word, Writer, Obsidian y las aplicaciones de IA y conserva tus bibliotecas y ajustes.
settings-remove-ibis-button = Eliminar…
settings-remove-ibis-words = quitar desinstalar eliminar limpiar
settings-default-key-format = Formato predeterminado de clave de cita
settings-default-key-format-line = Elige cómo insertar las claves de cita en LaTeX, Markdown y otros editores de texto.
settings-keys-word = Word
settings-keys-more-footer = Los comandos sin atajo siempre están en { -commands-name }. Asigna un atajo a los que uses a menudo.
settings-state-on = Activado
settings-state-off = Desactivado
settings-state-paused = En pausa
settings-state-customised = Personalizado
settings-backup = Copias de seguridad de ajustes
settings-source-status = Estado de la fuente en la que busca Ibis.
settings-library-sync = Sincronización de biblioteca
settings-library-sync-line = Comprueba una carpeta privada y revisa qué podrían leer otros dispositivos.
sync-alert-title = La sincronización necesita atención
sync-alert-body = Abre Ibis para revisar el siguiente paso.
sync-pending = Cambios pendientes
sync-uploads = Archivos pendientes de subir
sync-zotero = En espera de Zotero
sync-conflicts = Revisar conflictos
sync-authors = Autores de { $item }
sync-local-version = Este equipo
sync-use-authors = Usar esta lista de autores
sync-download = Descargar
sync-unknown = Copia local sin verificar. Descarga el archivo para verificarlo antes de abrirlo.
sync-retention = Al eliminar aquí, el elemento pasa a la papelera. Otros dispositivos pueden conservar sus copias hasta aplicar el cambio. Las versiones anteriores y los PDF pueden permanecer en el historial compartido y las copias de seguridad.
sync-unsent = Cambios sin enviar
sync-working = Esperando el resultado…
sync-choose-local = Elegir una copia local…
sync-review-folder = Revisar carpeta…
sync-history = Usa una carpeta privada compartida por un solo proveedor o por Syncthing. Quien tenga acceso podrá leer o cambiar el historial, incluidas ediciones anteriores, elementos eliminados y PDF compartidos. Pueden quedar copias antiguas en otros dispositivos y copias de seguridad.
sync-offline = Solo se revisa la carpeta. Esta versión no puede vincular dispositivos. No se compartirán archivos.
sync-separate = Elige otra carpeta para sincronizar la biblioteca. Guarda los ajustes y datos privados fuera de ella.
sync-local-copy = Ibis no puede comprobar esta carpeta. Habilita una copia local e inténtalo de nuevo.
sync-folder-available = La carpeta está disponible. Asegúrate de conservar los archivos sin conexión.
sync-local = Guardado local
sync-written = Última escritura en la carpeta
sync-confirmed = Confirmación de otros dispositivos
sync-no-commit = Sin guardado verificado
sync-no-write = Sin escritura verificada
sync-no-confirmation = Sin confirmación verificada
sync-confirmation-from = Confirmación de { $device }
sync-unconfirmed-since = Sin confirmación de { $device } desde
sync-stalled-since = Sin sincronizar desde
sync-rejoin = Volver a unirse a esta biblioteca
sync-rejoin-review = Tras la compactación, falta parte del historial en este dispositivo. Revisa los cambios sin enviar antes de volver a unirte.
settings-backup-folder = Carpeta de copias de seguridad
settings-backup-folder-line = Guarda una copia de tus ajustes en la carpeta que elijas, por ejemplo en iCloud Drive, Dropbox o OneDrive. Los otros equipos te ofrecerán usarla. Nada cambia hasta que lo confirmes.
settings-backup-folder-short = Guarda los ajustes en una carpeta sincronizada que puedan usar tus otros equipos.
settings-backup-folder-none = Sin configurar
settings-backup-folder-waiting = Hay ajustes más recientes pendientes
settings-backup-folder-choose = Elegir carpeta…
settings-backup-folder-change = Cambiar carpeta…
settings-backup-folder-stop = Detener
settings-backup-folder-button = Configurar…
settings-backup-folder-slow = La carpeta de copias no responde. Ibis lo intentará más tarde.
settings-backup-folder-words = sincronización nube iCloud Dropbox OneDrive otro equipo copia
settings-backup-from-macos = Ajustes más recientes de tu Mac
settings-backup-from-windows = Ajustes más recientes de tu PC con Windows
settings-backup-from-linux = Ajustes más recientes de tu equipo con Linux
settings-backup-from-other = Ajustes más recientes de otro equipo
settings-backup-change = { $from } → { $to }
settings-backup-default = Predeterminado
settings-backup-on = Activado
settings-backup-off = Desactivado
settings-backup-review = ¿Usar estos ajustes aquí?
settings-backup-review-line = Puedes deshacer la acción justo después. «Conservar mis ajustes» deja este equipo como está.
settings-backup-review-body = Abre Ajustes para revisarlos. Nada cambia hasta que elijas.
settings-backup-apply = Aplicar
settings-backup-keep-mine = Conservar mis ajustes
settings-kept-bib = Mantener un .bib de tus bibliotecas
settings-kept-bib-line = Un único .bib para Zettlr, Typst y editores de LaTeX que se actualiza al cambiar tus bibliotecas.
settings-kept-bib-help = Ibis escribe todas las referencias con clave de cita, ordenadas por clave, y reescribe el archivo al cambiar las bibliotecas. Las aplicaciones que leen .bib, como Zettlr, Typst, VS Code y Neovim, ven las mismas referencias que el selector.
settings-kept-bib-none = Ningún archivo seleccionado
settings-kept-bib-choose = Elegir archivo…
settings-kept-bib-change = Cambiar…
settings-kept-bib-waiting = Ibis lo escribirá la próxima vez que abras el selector.
settings-kept-bib-not-ours = No se escribió el archivo porque Ibis no creó este .bib. Elige otro archivo.
settings-kept-bib-open-zotero = Esperando a Zotero. Better BibTeX creó este archivo. Abre Zotero para actualizarlo.
settings-kept-bib-unwritable = No se guardó el archivo. Ibis no puede escribir en esta carpeta.
settings-kept-bib-failed = No se guardó el archivo. Ibis lo intentará de nuevo al cambiar tus bibliotecas.
settings-kept-bib-stop = Dejar de actualizar
settings-kept-bib-stop-line = El archivo se queda donde está e Ibis deja de reescribirlo.
settings-obsidian-help = Activa una bóveda para instalar y habilitar el complemento de Ibis y vuelve a abrirla en Obsidian. Al desactivarla se quita el complemento y se conservan sus ajustes. Ibis solo consulta las bóvedas que enumera Obsidian.
settings-obsidian-words = Obsidian bóveda complemento Markdown notas complementos de la comunidad
settings-obsidian-none = Ibis no encontró bóvedas que pueda abrir. Abre o crea una en Obsidian, vuelve aquí y activa Ibis para esa bóveda.
settings-welcome-zotero-found-here = Encontrada en este equipo
settings-welcome-zotero-opening = Abriendo tu biblioteca de Zotero…
settings-found-in = Abrir en { $app }
settings-manager-endnote = EndNote
settings-manager-jabref = JabRef
settings-manager-mendeley = Mendeley
settings-use-found = Usar
settings-found-title = Encontrado en este equipo
settings-welcome-hello-found = Ibis encontró tu biblioteca de Zotero.
settings-welcome-try-title = Prueba tu primera cita
settings-welcome-try-line = Busca «Shannon». Usa Tab para añadir otro artículo y pulsa Intro para citar aquí. La práctica no modifica el portapapeles ni tus documentos.
settings-welcome-try-again = Volver a intentar
settings-welcome-tip-several = Citar varias referencias
settings-welcome-tip-several-line = Escribe y pulsa Tab para añadir el artículo resaltado. Sigue escribiendo para buscar el siguiente.
settings-welcome-tip-peek = Vista rápida
settings-welcome-tip-peek-line = Consulta la referencia completa y abre su PDF.
settings-welcome-tip-format = Cambiar el formato
settings-welcome-tip-format-line = APA, Chicago, claves de LaTeX y mucho más, con un ejemplo en tiempo real.
settings-welcome-tip-again = Volver a citar
settings-welcome-tip-again-line = Recupera tu última cita para modificarla.
settings-welcome-tip-commands = Comandos
settings-welcome-tip-commands-line = Busca por nombre cualquier otra función de Ibis.
settings-welcome-home-mac = Ibis está en la barra de menús. Pulsa el atajo en cualquier aplicación o haz clic en el pájaro.
settings-welcome-home-windows = Ibis está en el área de notificación. Pulsa el atajo en cualquier aplicación o haz clic en el pájaro.
settings-welcome-home-linux = Ibis queda en segundo plano. Pulsa el atajo en cualquier aplicación o abre Ibis desde Actividades.
settings-welcome-finish = Empezar a citar
settings-welcome-fact-library = Tu biblioteca tal como está
settings-welcome-fact-library-line = Añade referencias en Ibis y cita sin conexión. También puedes conectar Zotero o un archivo de biblioteca.
settings-welcome-fact-anywhere = Un atajo para cualquier aplicación
settings-welcome-fact-anywhere-line = Word, LaTeX, Markdown, un navegador o cualquier campo de texto.
settings-welcome-fact-local = Todo queda en tu equipo
settings-welcome-fact-local-line = Tu biblioteca nunca sale del equipo. Las consultas en línea solo envían lo que buscas.
settings-welcome-try-step-open = Pulsa { $value }
settings-welcome-try-open = Pegar aquí para probar
settings-welcome-try-step-button = Haz clic en Probar
settings-welcome-try-step-type = Escribe «shannon»
settings-welcome-try-step-return = Pulsa Retorno para citar
settings-welcome-skip-practice = Omitir práctica
settings-welcome-moves-title = Algunos trucos más
settings-welcome-moves-line = Pruébalos en el selector de práctica. Funcionan igual en tu biblioteca.
settings-welcome-settings-title = Tus ajustes
settings-welcome-settings-line = Un interruptor activa los ajustes más usados y cada uno explica para qué sirve. El resto está en Ajustes.
settings-welcome-ready-title = Todo listo
settings-welcome-ready-line = Solo tienes que recordar tres teclas.
settings-welcome-ready-help = Puedes volver a ver la bienvenida desde Ayuda.
settings-libreoffice-help = «Añadir a LibreOffice» abre la extensión de Ibis en LibreOffice, que pide confirmación antes de instalarla. Reinicia LibreOffice. En Writer, el selector inserta citas actualizables y el menú de Ibis permite añadir una bibliografía y actualizar todas las citas. Se guardan igual que en Zotero.
settings-libreoffice-words = LibreOffice Writer ODT complemento extensión citas bibliografía Zotero
settings-libreoffice-ready = Extensión añadida. Abre el selector o usa el menú de Ibis en Writer.
settings-libreoffice-needed = Sin añadir
settings-libreoffice-outdated = Hay una actualización de la extensión
settings-libreoffice-missing = LibreOffice no está instalado en este equipo.
settings-libreoffice-python = Falta la compatibilidad con Python de LibreOffice. En Ubuntu y Debian, instala libreoffice-script-provider-python y reinicia LibreOffice.
settings-libreoffice-add = Añadir a LibreOffice
settings-libreoffice-update = Actualizar extensión
settings-backup-on-system = { $setting } en { $system ->
    [macos] Mac
    [windows] Windows
   *[linux] Linux
}
settings-kept-bib-written = { $references ->
    [one] 1 referencia
    [many] { $references } referencias
   *[other] { $references } referencias
}{ $left ->
    [0] {""}
    [one] {" "}· Se omitió 1 referencia sin clave de cita
    [many] {" "}· Se omitieron { $left } referencias sin clave de cita
   *[other] {" "}· Se omitieron { $left } referencias sin clave de cita
}

demo-cite = Citar…
demo-end = Finalizar demostración
demo-present = Presentar
demo-end-presentation = Finalizar presentación
demo-presenter-notes = Notas del presentador
demo-replay-scene = Repetir escena
demo-scene = Escena
demo-previous-scene = Escena anterior
demo-next-scene = Escena siguiente
demo-library-copy = Copia de biblioteca de demostración
demo-choose-library-copy = Importar copia de biblioteca…
demo-library-import-failed = Ibis no pudo crear una copia de demostración. Elige una exportación BibTeX o CSL-JSON que contenga referencias.
demo-word-unavailable = Instala Microsoft Word para abrir el documento de demostración editable.
demo-markdown-unavailable = Instala Pandoc para previsualizar el ejemplo de Markdown.
demo-latex-unavailable = Instala latexmk y pdfLaTeX para compilar el capítulo de ejemplo.
demo-external-failed = Ibis no pudo abrir el resultado de la demostración. Comprueba la herramienta elegida e inténtalo de nuevo.
demo-open-word = Abrir en Word…
demo-render-markdown = Previsualizar Markdown
demo-compile-latex = Compilar PDF
demo-tab-latex = chapter.tex
demo-tab-markdown = notes.md
demo-tab-word = Ensayo
demo-tab-check = Comprobar borrador
demo-tab-share = Paquete de lectura
demo-tab-ai = Aplicación de IA
demo-cue-latex = Cita dos referencias juntas. Añade una página para mostrar cómo Ibis escribe los comandos de cita de LaTeX.
demo-cue-markdown = Inserta una cita de Markdown y elige otro formato para mostrar la misma referencia con otro estilo.
demo-cue-word = Abre el ensayo en Word, pon el cursor tras la última palabra e inserta una cita editable con el atajo de Ibis.
demo-cue-check = Revisa un borrador con una cita válida y una referencia ausente. Muestra cómo Ibis detecta el problema antes del envío.
demo-cue-share = Prepara un paquete que otra persona pueda abrir con sus herramientas. Muestra la lista de lectura y los archivos de biblioteca incluidos.
demo-check-action = Comprobar citas
demo-share-action = Previsualizar paquete de lectura
demo-example-continue = Ejecutar paso siguiente
demo-share-manuscript = Lecturas para compartir [{ $citations }].
demo-intro-title = Tu próxima cita, a un atajo de distancia
demo-intro-line = Ibis busca en tu biblioteca e inserta la cita donde escribes. Es gratis, funciona sin conexión y no requiere cuenta.
demo-outro-title = Probar Ibis
demo-outro-line = Gratis con Zotero o una biblioteca BibTeX. Descárgalo en ibiscite.org.
demo-slide-latex = La misma referencia en LaTeX
demo-slide-latex-line = Ibis recuerda el formato de cada aplicación. Aquí usa el comando de cita de LaTeX.
demo-slide-markdown = Cita sin salir de la frase
demo-slide-markdown-line = Pulsa el atajo y escribe un autor y una página para insertar la cita donde escribías. Pandoc le da formato junto con la bibliografía.
demo-slide-word = Citas editables en Word
demo-slide-word-line = Ibis inserta un campo de cita que Word puede actualizar y su entrada en la bibliografía.
demo-slide-check = Detecta fuentes ausentes antes de enviar
demo-slide-check-line = Ibis comprueba cada cita del borrador con tu biblioteca en el Mac.
demo-slide-share = Comparte lo que citas
demo-slide-share-line = Una lista de lectura y archivos de biblioteca que tus colaboradores pueden abrir con sus herramientas.
demo-slide-ai = Tu aplicación de IA consulta tu biblioteca
demo-slide-ai-line = La aplicación de IA busca, cita y verifica con las herramientas MCP de Ibis para usar referencias reales.
demo-explain-how = Cómo funciona Ibis
demo-explain-how-line = Ibis lee la biblioteca donde está y escribe cada cita en el formato que espera tu editor.
demo-explain-library = Tu biblioteca
demo-explain-library-line = Zotero, un archivo BibTeX o CSL JSON
demo-explain-ibis = Ibis
demo-explain-ibis-line = Busca y da formato en tu Mac
demo-explain-editors = Donde escribes
demo-explain-editors-line = LaTeX, Markdown, Word y más
demo-explain-ai = Cómo consulta tu biblioteca una aplicación de IA
demo-explain-ai-line = La aplicación de IA pregunta a Ibis y este responde con tu biblioteca, así que cada cita corresponde a una referencia que tienes.
demo-explain-ai-app = Tu aplicación de IA
demo-explain-ai-app-line = Cualquier aplicación que se conecte a herramientas MCP
demo-explain-ibis-tools = Ibis
demo-explain-ibis-tools-line = Busca, cita y verifica
demo-explain-library-local = Tu biblioteca
demo-explain-library-local-line = Se lee en tu Mac y la aplicación solo recibe las respuestas
demo-explain-word = Dos formas de citar en Word
demo-explain-word-line = Una cita rápida con el atajo o citas editables desde el panel.
demo-explain-word-shortcut = El atajo
demo-explain-word-shortcut-line = Elige una referencia en Word para insertar una cita editable. En el Mac, abre antes el panel de Ibis.
demo-explain-word-pane = El panel de Ibis
demo-explain-word-pane-line = Abre Ibis en la pestaña Inicio de Word para editar citas e insertar una bibliografía.
demo-explain-fit = Qué es Ibis y para qué sirve
demo-explain-fit-line = Ibis cita desde tu biblioteca actual sin crear otro lugar donde guardar referencias.
demo-explain-fit-library = Tu biblioteca sigue siendo tuya
demo-explain-fit-library-line = Ibis lee Zotero, BibTeX o CSL JSON donde están
demo-explain-fit-offline = Sin conexión en tu Mac
demo-explain-fit-offline-line = Busca y da formato sin conexión, sin cuenta ni telemetría
demo-explain-fit-online = En línea solo cuando lo pides
demo-explain-fit-online-line = Al buscar, comprobar o archivar solo se envía el identificador o enlace que indiques
demo-cue-ai = Muestra cómo una aplicación de IA busca, cita y verifica una referencia mediante Ibis.
demo-text-word = Las decisiones bajo riesgo dependen de algo más que el valor esperado. Las pérdidas pesan más que las ganancias de igual magnitud
demo-tour-title = Recorrido
demo-tour-progress = { $value } de { $count } completados
demo-tour-done = Ya probaste lo esencial. Sigue explorando o vuelve a empezar.
demo-reset = Volver a empezar
demo-reset-line = Borra el documento y reinicia el recorrido.
demo-step-cite = Citar una referencia
demo-step-cite-hint = Abre Ibis en el documento, escribe turing y pulsa Retorno.
demo-step-add = Citar dos a la vez
demo-step-add-hint = Añade una con esta tecla, elige otra y pulsa Retorno.
demo-step-locator = Citar una página
demo-step-locator-hint = Escribe la página tras una coma, como en turing, 433.
demo-step-format = Cambiar el formato
demo-step-format-hint = Elige otro formato. Ibis lo recordará para esta pestaña.
demo-step-peek = Ver una referencia
demo-step-peek-hint = Consulta la referencia completa antes de citarla.
demo-step-bibliography = Pegar una entrada bibliográfica
demo-step-bibliography-hint = Pulsa esta tecla en lugar de Retorno.
demo-step-commands = Abrir Comandos
demo-step-commands-hint = Todas las acciones en una lista con búsqueda.
demo-example = Ejemplo
demo-example-line = Conversación ficticia en la que una aplicación de IA pide referencias a Ibis con sus herramientas MCP.
demo-ai-ask = ¿Qué artículo presentó el Transformer? Cítalo en APA para mis notas.
demo-ai-search = Consulta «transformer attention» → 1 referencia: Attention Is All You Need (2017)
demo-ai-cite = Estilo APA → (Vaswani et al., 2017)
demo-ai-answer = El Transformer se presentó en «Attention Is All You Need» (Vaswani et al., 2017). La cita procede de tu biblioteca y coincide con tus registros.
demo-ai-check = ¿Es correcta la cita de Turing en mi borrador?
demo-ai-verify = Texto «(Turing, 1950)» → coincide con Computing Machinery and Intelligence, Mind 59
demo-ai-verified = Sí, (Turing, 1950) coincide con «Computing Machinery and Intelligence» en tu biblioteca.
demo-check-manuscript = Empieza con esta referencia [@{ $known }].
    Otra afirmación aún necesita su fuente [@{ $missing }].
demo-text-latex = \section{"{"}Los orígenes de la computación{"}"}
    La pregunta de si una máquina puede pensar se planteó como un juego de preguntas y respuestas~
demo-text-markdown = # Notas sobre información
    La información se puede medir en bits, una idea en la que se basan todas las redes posteriores

mcp-strict-help = Rechaza si hay pérdidas, rechazos o problemas con las fuentes.
mcp-citation-hidden = La cita contiene caracteres ocultos y no se puede devolver intacta. Pide al usuario que corrija la fuente o elija otra salida.
mcp-citation-source-failed = No se pudo actualizar una fuente. La cita usa su última copia válida. El comprobante indica la última lectura correcta.
mcp-citation-source-warnings = Una fuente citada tiene advertencias. El comprobante indica cuántas.
mcp-add-instructions = Usa add_reference para proponer una referencia nueva. El usuario debe confirmar cada incorporación en Ibis.
mcp-add-description = Propón una referencia nueva con un DOI, un ID de arXiv, un ISBN, un ID de PubMed o campos CSL-JSON. Incluso si hay una coincidencia en el catálogo, se requiere confirmación en Ibis. Las referencias existentes no cambian.
mcp-append-description = Propón una referencia para el archivo .bib de un proyecto guardado que permita añadir referencias. Usa el nombre exacto del proyecto y un ref de la búsqueda. El usuario confirma en Ibis.
mcp-duplicate-id = ID de solicitud duplicado
mcp-cite-description = Cita los ref de la búsqueda en orden, con localizadores opcionales. Usa el texto devuelto sin cambios e informa al usuario de avisos, pérdidas y advertencias.
mcp-error-arguments = arguments debe ser un objeto.
mcp-error-query = Usa pocas palabras en query: apellido, palabras del título, año o clave.
mcp-error-search-filter = Indica un nombre o clave para { $name }.
mcp-error-shorthand = shorthand debe ser true o false.
mcp-error-reference = ref debe ser un ref de la búsqueda en forma de texto.
mcp-error-items = items debe ser una lista de objetos, cada uno con un ref de la búsqueda.
mcp-error-app = for_app debe ser un ID de paquete de macOS o el nombre de un ejecutable de Windows.
mcp-error-output-choice = Indica solo format o style.
mcp-error-style = style debe ser un identificador de estilo en forma de texto.
mcp-error-locale = locale debe ser una etiqueta de idioma en forma de texto, como de-DE.
mcp-error-key-locale = locale solo se aplica a estilos. Con la sintaxis de claves, el procesador del documento determina el idioma.
mcp-error-form = form debe ser un valor del esquema de entrada de la herramienta.
mcp-error-records-or-items = Indica solo records o items. for_app requiere items.
mcp-error-records-order = keep_order requiere items y no admite records.
mcp-error-records = records debe ser una lista de objetos CSL-JSON, cada uno con id y type.
mcp-error-manuscript-kind = kind debe ser markdown, quarto, latex o typst y solo se usa con text.
mcp-error-quotation-locator = Una cita textual requiere página u otro localizador. Pregunta dónde está en la fuente y envíalo como locator.
mcp-error-manuscript-path = Envía el texto del manuscrito con su kind o la ruta absoluta del archivo guardado.
mcp-error-bib-path = Envía la ruta absoluta de un archivo .bib guardado.
mcp-error-set = set debe ser una lista de objetos CSL-JSON con los registros de un conjunto de referencias.
mcp-error-item = Cada elemento debe ser un objeto con un ref de la búsqueda.
mcp-error-locator = No se entiende el localizador. Usa «p. 12», «ch. 3» o «12-14».
mcp-error-empty-output = Esta salida no generó texto para los elementos. Prueba otra forma, formato o estilo.
mcp-error-limit = limit debe ser un entero positivo. Se devuelven hasta { $limit } resultados.
mcp-error-unknown-argument = { $tool } no tiene el argumento «{ $name }». Admite { $names }.
mcp-error-format = Elige un valor de format entre los siguientes: { $formats }.
mcp-error-text = { $name } debe ser texto.
mcp-error-affix = { $name } supera los 1000 caracteres. Usa pocas palabras.
mcp-error-quotation-lost = El elemento { $number } es una cita textual y este formato o estilo no muestra su localizador. Elige uno que incluya páginas.
mcp-error-number-minimum = { $name } debe ser un entero mayor o igual a cero.
mcp-error-stale-reference = La referencia cambió tras la búsqueda. Busca de nuevo y comprueba que sea la que querías.
mcp-error-attachment-text = La lectura de archivos está desactivada para esta biblioteca. Revisa Ajustes → Aplicaciones de IA → Leer archivos para esta aplicación y biblioteca.
mcp-error-no-library = No hay bibliotecas abiertas. Pide al usuario que elija una en Ibis o inicie `ibis mcp` con --file o --zotero y luego abra una sesión nueva.
mcp-error-writes = { reason-ai-adding-disabled }
mcp-error-strict = { mcp-strict-help }
mcp-error-hidden-citation = { mcp-citation-hidden }
mcp-item-error = Elemento { $number }: { $reason }
mcp-item-name = Elemento { $number }
mcp-output-name = Esta salida
mcp-tool-error = Error { $code }. { $reason }
mcp-error-busy = Ibis está ocupado. Repite la llamada a la herramienta en un momento.
mcp-startup-failed = No se pudo abrir la biblioteca al iniciar la sesión. { $error } Resuelve el problema e inicia una sesión MCP nueva.
mcp-error-citation-format = Este formato exporta registros o marcadores de Zotero. Elige un formato de cita.
mcp-proposed-output = La propuesta espera revisión en el selector de Ibis.
mcp-paused = El acceso de IA está en pausa. Reanúdalo en los ajustes de Ibis.
mcp-search-disabled = La búsqueda y las citas están desactivadas para este asistente.
mcp-error-paused = El acceso de IA está en pausa. Reanúdalo en los ajustes de Ibis.
mcp-error-search-disabled = La búsqueda y las citas están desactivadas para este asistente.
mcp-error-keep-order = keep_order debe ser true o false.
mcp-error-quotation = quotation debe ser true o false.
mcp-error-omit-author = omit_author debe ser true o false.

cli-together-refused = { $output } no puede combinar estas referencias como pides. Cítalas una a una para detectar cuál falla.
cli-loss-left-out = { $output } no puede mostrar { $what }{ $target } y lo omitió.
cli-loss-flattened = { $output } escribió { $what }{ $target } como texto sin formato.
cli-writing-without-bibliography = sin archivo .bib
cli-loss-unknown = { $output } cambió { $what }{ $target } de una forma que esta versión de Ibis no puede identificar. Revisa la cita.
cli-loss-something = parte de la cita
cli-doctor-about = Comprobar bibliotecas y ajustes sin conexión y sin escribir ni enviar nada
cli-feedback-about = Informar de un problema o proponer una idea en la página pública de incidencias
cli-feedback-idea = Proponer una idea en vez de informar de un problema
cli-doctor-summary = Ibis { $version } · contrato { $contract } · { $methods } métodos del motor, { $outputs } salidas de claves, { $styles } estilos de cita
cli-spelling-match = (coincidencia ortográfica)
cli-no-references = Las bibliotecas abiertas están vacías. Añade referencias o abre otra con --file, --zotero o --zotero-web. El archivo debe ser { -library-formats }. Para CSV, usa la plantilla de Ibis.
cli-related-help = Con --online y un DOI, solicita a OpenAlex hasta 25 referencias u obras que citan ese trabajo
cli-file-help = Abrir un archivo { -library-formats } o una carpeta de PDF guardados por Ibis. Repite para varias bibliotecas
cli-folder-not-kept = Ibis aún no ha guardado los PDF de esta carpeta. Ejecuta primero ibis sources keep --file FOLDER.
cli-file-unreadable = No se puede leer o no es una biblioteca { -library-formats }. Comprueba los permisos y el contenido.
cli-strict-help = Rechazar citas con pérdidas, rechazos o problemas de fuentes
cli-ambiguous-suggestion = La clave es ambigua. Elige el id de un resultado y usa ibis show --id ID_JSON con las mismas bibliotecas.
cli-ambiguous-search-keys = Aviso: se omitieron { $count } resultados con claves ambiguas. Busca con --json y usa el id del resultado.
cli-key-suggestions = ¿Querías decir { $keys }?
cli-keys-unreadable = No se pudo leer la lista de claves. Usa texto UTF-8 con una clave por línea.
cli-keys-too-large = La lista supera 1 MiB. Envía menos claves por vez.
cli-keys-not-utf8 = La lista debe ser texto UTF-8 con una clave por línea.
cli-keys-empty = La lista está vacía. Indica al menos una clave de cita.
cli-key-file-unavailable = El archivo de claves no existe, no se puede leer o no es normal. Comprueba la ruta o usa - para la entrada estándar.
cli-key-file-unopened = No se pudo abrir el archivo de claves. Comprueba la ruta y los permisos.
cli-key-file-not-regular = --keys-from requiere un archivo normal o - para la entrada estándar.
cli-key-file-timeout = Se agotó el tiempo de lectura del archivo de claves. Inténtalo de nuevo.
cli-toggle-unprepared = No se pudo preparar el cambio. Comprueba que se pueda escribir en la carpeta temporal e inténtalo de nuevo.
cli-app-libraries-unavailable = --app-libraries no está disponible aquí. Indica las bibliotecas que quieras leer.
cli-records-with-libraries = --records solo cita registros de la entrada estándar. Omite las opciones de biblioteca.
cli-search-words-needed = Indica qué buscar: autor, palabras del título, año o clave.
cli-search-words-too-long = La búsqueda es demasiado larga. Usa menos palabras.
cli-id-not-found = Ninguna biblioteca abierta contiene la referencia indicada por --id.
cli-attachment-not-found = No se encuentra el adjunto en las bibliotecas abiertas o cambió la referencia. Ejecuta ibis attachments para obtener otro id.
cli-find-in-words = Indica el texto que quieres buscar, hasta 200 caracteres.
cli-records-too-large = Los registros de la entrada estándar superan 1 MiB. Envía menos por vez.
cli-bibliography-needs-style = --bibliography requiere un estilo. Usa --style o indica un estilo con --format.
cli-project-too-many-keys = Se pueden comprobar hasta 1000 claves a la vez.
cli-styles-limit = --limit debe estar entre 1 y 20000.
cli-request-help = La entrada estándar debe contener un objeto JSON CitationRequest. Consulta ibis schema cite
cli-request-app-output = Omite output de la solicitud JSON si --for-app elige el formato.
cli-records-help = La entrada estándar debe contener una matriz JSON de registros CSL-JSON. Consulta ibis schema records
cli-id-help = --id debe ser el id de una referencia en el JSON de ibis search --json.
cli-key-option-owner = --{ $flag } debe ir después de su clave.
cli-key-option-repeated = --{ $flag } se indicó dos veces para «{ $key }».
cli-locator-unreadable = Ibis no entiende --locator «{ $locator }». Usa «p. 12», «ch. 3» o «12-14».
cli-method-unknown = No hay un método «{ $method }». Elige entre { $names }
cli-style-unknown = No existe el estilo «{ $style }». Consulta ibis styles
cli-verify-not-text = «{ $path }» no es un archivo de texto. Para comprobar un manuscrito de Word u OpenDocument usa ibis check { $path }
cli-style-unknown-close = No existe «{ $style }». ¿Querías decir { $choices }? Consulta ibis styles { $style }
cli-locale-unknown = No existe la configuración regional «{ $locale }». Consulta ibis styles --locales
cli-params-help = --params requiere los parámetros JSON de { $method }. Consulta ibis schema { $method }
cli-source-findings = Aviso: hay advertencias o no se pudo actualizar una biblioteca. Consulta ibis libraries{ $libraries }{ $json }
cli-keys-waiting = Esperando claves, una por línea. Termina con Ctrl-D.
cli-search-narrow = Aviso: se muestran las primeras { $count } coincidencias. Usa términos más específicos
cli-file-name-invalid = No se puede abrir { $path }. El nombre no es texto válido. Cámbialo.
cli-app-settings-timeout = Se agotó el tiempo para leer los ajustes de Ibis. Reintenta o { -cli-name-library }.
cli-chosen-library-unopened = No se puede abrir la biblioteca elegida en { $app }. { $reason } Vuelve a elegirla allí o { -cli-name-library }.
cli-chosen-library-saved = La biblioteca elegida en { $app } necesita atención, así que esta respuesta puede no estar al día. { $reason }
cli-app-settings-missing = No se indicó ninguna biblioteca y aquí no hay ajustes de Ibis. { -cli-name-library }.
cli-app-formats-unreadable = No se pueden leer los formatos elegidos en { $app }: { $reason }. Abre { $app } para reparar los ajustes.
cli-app-libraries-unreadable = No se pueden leer las bibliotecas elegidas en { $app }: { $reason }. { $fix } o { -cli-name-library }.
cli-app-library-unchosen = No se eligió una biblioteca en { $app }. Elige una allí o { -cli-name-library }.
cli-app-library-relative = La ruta de la biblioteca elegida en { $app } no está completa. Vuelve a elegirla allí o { -cli-name-library }.
cli-app-settings-changed = los ajustes cambiaron al guardar. Inténtalo de nuevo
cli-app-settings-permission = el programa no puede leer sus ajustes. Dale permiso o ejecútalo fuera del entorno aislado
cli-app-settings-file-missing = falta el archivo de ajustes
cli-app-settings-unreadable = no se pudo leer el archivo de ajustes
cli-app-settings-invalid = el archivo de ajustes no es válido
cli-app-settings-backup-unused = { $reason } e Ibis no usa aquí la copia de seguridad
cli-app-settings-update = Actualiza el comando ibis para que coincida con { $app }
cli-app-settings-repair = Abre { $app } para reparar los ajustes
cli-app-settings-zotero-invalid = archivo de ajustes no válido (entrada { $position } de la biblioteca de Zotero)
cli-app-settings-newer = una versión más reciente de Ibis guardó los ajustes (formato { $version })
cli-settings-no-folder = No hay carpeta de ajustes de aplicaciones en este equipo (HOME o APPDATA sin definir).
cli-settings-action-needed = Elige export o import. Consulta ibis settings --help
cli-settings-backup-needed = Indica la copia de seguridad que quieres restaurar.
cli-settings-folder-timeout = La carpeta de ajustes tardó demasiado en responder. Inténtalo de nuevo.
cli-settings-backup-made = copia de seguridad creada en { $system } con Ibis { $version }
cli-settings-unchanged = { $app } ya tiene los ajustes de { $backup }. No hubo cambios.
cli-settings-would-restore = Restaurar { $backup } cambiaría los ajustes de { $app }:
cli-settings-restored = Se restauró { $backup } en { $app }:
cli-settings-library-not-found = Aviso: el archivo bibliográfico de la copia no está en este equipo. Se conserva la ruta e Ibis lo encontrará cuando esté disponible.
cli-settings-shortcut-kept = Aviso: la copia no incluye un atajo de apertura para este sistema. Se conserva el de este equipo.
cli-settings-repairs-settings = Aviso: el archivo de ajustes falta o está dañado. Al restaurar se vuelve a escribir y se guarda al lado el dañado.
cli-settings-dry-run = No hubo cambios. Repite sin --dry-run para restaurar.
cli-settings-replaced-backup = Los ajustes anteriores se guardan en settings.json.bak.
cli-writing-style-unavailable = El estilo de cita no está disponible. Consulta ibis styles
cli-writing-output-unavailable = La salida no está disponible. Consulta ibis outputs
cli-writing-bibliography-needed = Elige una bibliografía BibTeX o BibLaTeX con extensión .bib.
cli-writing-folder-unavailable = La carpeta actual no está disponible. Indica la ruta completa de la bibliografía.
cli-writing-action-needed = Elige list, create, rename, update o remove.
cli-writings-empty = Aún no hay proyectos. Crea uno con ibis projects create NAME --format pandoc
cli-writing-format-needed = Elige --format o --style.
cli-writing-citation-unavailable = La cita del proyecto no está disponible.
cli-no-library = No hay bibliotecas abiertas. Añade --file <library> o --zotero.
cli-search-no-match-terminal = No hay referencias que coincidan. Prueba una búsqueda más corta.
cli-search-no-match = No se encontraron referencias.
cli-libraries-empty = No se cargaron bibliotecas. Abre una con --file <library>.
cli-styles-no-match = Ningún estilo coincide con esas palabras.
cli-share-not-in-list = La lista de lectura omite lo que el estilo no puede representar: { $keys }
cli-share-not-in-bibtex = References.bib omite las referencias sin clave de cita válida: { $keys }
cli-share-not-in-ris = RIS no pudo exportar estas entradas de forma segura: { $keys }
cli-share-not-in-set = El conjunto de referencias omite estas entradas: { $keys }
cli-share-not-in-csv = El CSV omite estas entradas que requieren tipo y título: { $keys }
cli-share-without-pdf = No se pudo añadir ningún adjunto de la biblioteca para { $keys }
cli-share-files-left-out = Se omitieron adjuntos ausentes, fuera de la biblioteca o de este equipo para { $keys }
cli-export-bib-unchanged = { $path } ya está al día.
cli-export-bib-left-out = Omitidas por clave de cita ausente, no válida o repetida: { $keys }
cli-outline-none = Esta referencia no tiene adjuntos.
cli-highlights-none = Esta referencia no tiene resaltados ni notas.
cli-highlights-more = Se muestran { $shown } de { $total }. Repite con --from { $next } para ver más.
cli-outline-pages = texto, { $count } páginas
cli-outline-printed-pages = texto, { $count } páginas con numeración impresa
cli-outline-text = texto, páginas desconocidas
cli-outline-not-indexed = sin texto: Zotero aún no lo indexó
cli-outline-no-file = sin texto: enlace sin archivo
cli-outline-too-large = sin texto: supera el tamaño que admite Ibis
cli-outline-not-yet = sin texto: Ibis aún no puede leer este archivo
cli-outline-missing = sin texto: falta el archivo en la ubicación indicada
cli-outline-not-local = sin texto: no es un archivo local normal, puede ser un enlace o estar solo en línea
cli-outline-cloud-only = sin texto: el archivo solo está en línea. Descárgalo en este equipo y reintenta
cli-outline-not-downloaded = sin texto: Zotero no ha descargado el archivo. Ábrelo en Zotero y reintenta
cli-outline-not-pdf = sin texto: el archivo no es PDF
cli-outline-damaged = sin texto: PDF dañado
cli-outline-locked = sin texto: el PDF requiere contraseña
cli-outline-timed-out = sin texto: se agotó el tiempo de lectura del PDF
cli-outline-outside-library = sin texto: el archivo está fuera de la biblioteca. Permite el acceso en Ajustes › Bibliotecas
cli-read-page = [página { $page } del archivo]
cli-read-printed-page = [página { $page } del archivo, página impresa { $label }]
cli-read-more = Más texto: { $command }
cli-find-in-none = Ningún pasaje contiene esas palabras.
cli-find-in-more = Primeros { $count } pasajes. Añade palabras para acotar la búsqueda.
cli-entry-no-original = Solo las bibliotecas .bib conservan la entrada BibTeX original, que aquí no está disponible. Zotero, CSL-JSON, RIS y CSV no la guardan. Ejecuta ibis cite KEY --format bibtex para crearla a partir de sus campos o expórtala desde tu gestor en la variante del proyecto conservando la clave.
cli-entry-changed = El archivo de biblioteca cambió o no se pudo leer. Vuelve a cargarlo e inténtalo de nuevo.
cli-entry-repeated = La clave se repite en el archivo e Ibis no puede identificar la entrada.
cli-entry-dependency = La entrada depende de crossref, xdata o @string que no se pueden incluir. Expórtala desde tu gestor conservando la clave.
cli-library-refresh-failed = aviso: no se pudo actualizar la biblioteca. Se muestra la última lectura correcta
cli-library-not-watched = aviso: los cambios no se detectan automáticamente
cli-warning-unknown-field = Ibis omitió un campo desconocido y conservó la referencia
cli-warning-unknown-type = tipo de entrada no compatible. Ibis la omite
cli-warning-duplicate-key = varias entradas usan esta clave o id. Ibis las omite todas
cli-warning-syntax-entry = no se pudo leer la entrada. Ibis la omite
cli-warning-entry-too-large = entrada demasiado grande para leer. Ibis la omite
cli-warning-library-incomplete = Ibis no pudo leer toda la biblioteca. Pueden faltar referencias
cli-warning-attachment-skipped = enlace de adjunto no válido. Ibis lo omite
cli-warning-syntax = no se pudo leer la entrada. Ibis la omite
cli-warning-field = un campo se convirtió parcialmente. Revisa la entrada
cli-warning-work-limit = la biblioteca es demasiado grande para leerla completa
cli-warning-invalid-attachment = enlace de adjunto no válido
cli-warning-pdfs-not-kept = la carpeta contiene PDF que Ibis aún no ha guardado. Ejecuta ibis sources keep --file FOLDER
cli-warning-cloud-directory = la biblioteca está en una carpeta sincronizada en la nube. Los cambios pueden tardar
cli-warning-keys-unavailable = no se leyeron las claves de Better BibTeX. Las entradas de Zotero sin campo de clave de cita quedan sin clave
cli-warning-unknown = hay algo que revisar en la biblioteca
cli-output-disk-full = El disco está lleno. Libera espacio y vuelve a escribir la salida.
cli-output-unwritten = No se pudo escribir la salida. Revisa el destino e inténtalo de nuevo.
cli-file-busy = Se está escribiendo o no se puede leer ahora. Inténtalo en un momento.
cli-file-too-large = El archivo supera el límite de lectura de Ibis o hay demasiados archivos abiertos. Divide la biblioteca o abre menos archivos.
cli-file-missing = No hay archivo en esa ruta. Revisa la escritura o indica la ruta completa.
cli-file-is-folder = Es una carpeta. Indica el archivo de biblioteca que contiene.
cli-file-permission = El programa no tiene permiso de lectura. Revisa los permisos o ejecútalo fuera del entorno aislado.
cli-zotero-unavailable = No se encontró o no se pudo leer la biblioteca local de Zotero. Comprueba que instalaste y abriste Zotero al menos una vez o usa --file.
cli-zotero-damaged = No se entendieron los datos. Abre Zotero una vez para reparar su base de datos.
cli-zotero-newer = Se guardó con una versión más reciente de Zotero. Actualiza Ibis.
cli-zotero-too-large = Supera lo que Ibis puede leer de una vez.
cli-key-empty = La clave de cita no puede estar vacía.
cli-styles-showing = Se muestran { $shown } de { $total } estilos. Filtra con ibis styles WORDS
cli-project-unreadable = No se pudo leer { $name }: { $reason }.
cli-project-appended = Se añadieron { $count } entradas a { $name }. Token para deshacer: { $undo }
cli-project-undone = Se restauró { $name } al estado previo a la adición.
cli-project-damaged = No se pudo leer todo { $name }. Revisa la línea { $lines }.
cli-warning-text-kept = no se pudo convertir todo { $subject }. Ibis usa el texto original
cli-warning-date = no se convirtió todo { $subject }. Ibis conservó la referencia. Comprueba la fecha antes de citar
cli-warning-link = { $subject } es privado o no es una dirección web. Ibis lo omite
cli-warning-names = no se leyó todo { $subject }. Ibis usa los nombres que pudo leer
cli-warning-fields-kept = no se convirtió todo { $subject }. Ibis conservó la referencia con los campos legibles
cli-warning-syntax-field = no se pudo leer { $subject }. Ibis omite la entrada
cli-warning-duplicate-key-named = varias entradas usan «{ $key }» como clave o id. Ibis las omite todas
cli-search-stale-at = aviso: no se pudo actualizar { $name }. Se muestran resultados de { $time }
cli-search-stale = aviso: no se pudo actualizar { $name }. Se muestra la última lectura correcta
cli-file-unopened = no se puede abrir { $path }: { $reason }
cli-zotero-unreadable-profiles = No se puede leer la biblioteca de Zotero: { $reason } Perfiles: { $profiles }.
cli-zotero-unreadable = no se puede leer la biblioteca de Zotero: { $reason }
cli-key-duplicate = Varias entradas usan la clave «{ $key }»{ $at }. Ibis las omite todas. Asigna una clave distinta a cada una.
cli-key-damaged = Ibis omite la entrada «{ $key }»{ $at } porque no pudo leerla{ $reason }. Corrígela en tu biblioteca.
cli-key-library-incomplete = no se encuentra «{ $key }»: { $reason }
cli-key-ambiguous = Varias referencias usan «{ $key }». Asigna una clave distinta a cada una en la biblioteca.
cli-key-ambiguous-libraries = Varias referencias usan «{ $key }» en estas bibliotecas: { $libraries }. Abre solo la que quieras citar.
cli-key-without-library = No se puede buscar «{ $key }» sin bibliotecas abiertas. Añade --file <library> o --zotero.
cli-key-not-found-search = Ninguna referencia tiene la clave «{ $key }». Búscala con ibis search <words>
cli-key-too-long = La clave «{ $key }…» es demasiado larga.
cli-project-unavailable = el archivo falta o aún no está en este equipo
cli-project-not-file = no es un archivo
cli-project-too-large = el archivo supera 64 MiB
cli-project-not-utf8 = el archivo no es texto UTF-8
cli-project-changing = el archivo sigue cambiando
cli-project-not-bibtex = la bibliografía debe ser un archivo BibTeX o BibLaTeX
cli-project-fields-differ = esta entrada difiere de la biblioteca
cli-project-case-differs = una clave solo difiere en mayúsculas y minúsculas
cli-project-alias = es un alias de otra entrada
cli-project-helper = pertenece a una entrada @xdata que no se puede citar
cli-project-commented = está en un @comment que algunas herramientas aún leen
cli-project-key-doubt = La clave puede indicar otra referencia (línea { $line }): { $reason }
cli-destination-paste = Aviso: Ibis pega en { $name }.
cli-destination-unsupported = Aviso: Ibis copia porque aún no puede pegar en este sistema.
cli-destination-terminal = Aviso: Ibis copia para { $name } porque allí pegar equivale a teclear.
cli-destination-remote = Aviso: Ibis copia para { $name } porque las teclas llegan a otro sistema.
cli-destination-shortcut = Aviso: Ibis copia para { $name } porque allí la tecla de pegar hace otra cosa.
cli-destination-copy = Aviso: Ibis copia para { $name }.
cli-doctor-all-good = Todo en orden.
cli-doctor-one-finding = 1 elemento por revisar.
cli-doctor-findings = { $count } elementos por revisar.
cli-doctor-last-read = Última lectura correcta: { $age }.
cli-doctor-check-failed = Falló la comprobación.
cli-search-shorthand = Cita: { $cited }. Búsqueda: { $words }
cli-project-key-in = En { $name } (línea { $line })
cli-project-key-missing = Falta en { $name }
cli-project-key-unchecked = No se pudo comprobar { $name }
cli-project-key-repeated = Clave repetida (líneas { $lines })
cli-check-summary = Citas leídas: { $citations }. Claves: { $keys }. Problemas: { $problems }.
cli-check-markers-pandoc = Leer marcadores de cita de Pandoc como [@key, p. 12].
cli-check-markers-latex = Leer comandos de cita de LaTeX como \cite.
cli-check-markers-typst = Leer marcadores de cita de Typst como @key.
cli-check-incomplete = No se leyó parte del manuscrito, por lo que no pasa la comprobación.
cli-check-document-unreadable = No se pudo leer el manuscrito: { $reason }.
cli-check-set-unreadable = No se pudo leer el conjunto de referencias: { $reason }.
cli-check-file-missing = no hay nada en esa ruta
cli-check-file-not-local = no es un archivo normal de este equipo
cli-check-file-timed-out = se agotó el tiempo de lectura
cli-check-file-unsupported = Ibis lee manuscritos Markdown, Quarto, R Markdown, LaTeX, Typst, Word y OpenDocument y conjuntos de referencias CSL-JSON
cli-check-file-too-large = el archivo es demasiado grande para leerlo
cli-check-file-not-text = el archivo no es texto UTF-8
cli-check-file-damaged = el archivo no es válido para su tipo
cli-check-file-unavailable = no se pudo iniciar el lector de documentos
cli-check-unclosed = Aquí empieza una cita sin cerrar. No se leyó el resto del párrafo
cli-check-without-key = Falta la clave en una parte de la cita
cli-check-two-keys = Dos claves sin ; entre ellas
cli-check-locator = El contenido de las llaves no es un localizador
cli-check-scan = El marcador de Zotero Scan tiene un identificador o afijo no válido
cli-check-too-long = La lectura se detuvo aquí por el tamaño o la complejidad del texto
cli-check-missing = Ninguna biblioteca abierta contiene esta clave
cli-authorities-cases = Jurisprudencia
cli-authorities-statutes = Leyes
cli-authorities-other = Otras fuentes jurídicas
cli-authorities-rules = Reglas
cli-authorities-treatises = Tratados doctrinales
cli-authorities-regulations = Reglamentos
cli-authorities-constitution = Disposiciones constitucionales
cli-authorities-passim = passim
cli-authorities-none = No se encontraron fuentes jurídicas.
cli-authorities-untraced = Línea { $line }: { $text } no identifica una única fuente anterior. Añádela al índice manualmente.
cli-authorities-untraced-paragraph = Párrafo { $line }: { $text } no identifica una única fuente anterior y queda sin marcar. Añádela al índice manualmente.
cli-authorities-marked = Copia guardada con { $marks } entradas del índice de autoridades, como las crea Marcar cita de Word.
cli-authorities-marked-table = El índice está en [table of authorities]. En Word selecciona todo y pulsa F9 para incluir las páginas.
cli-authorities-marked-insert = En Word coloca el cursor donde va el índice y elige Referencias > Insertar tabla de autoridades.
cli-authorities-not-word = No se guardó la copia. Los campos del índice son de Word. El escrito y la copia deben ser archivos .docx.
cli-authorities-already-marked = No se guardó la copia. El escrito ya contiene entradas del índice. Actualízalo en Word.
cli-authorities-nothing-to-mark = No se guardó la copia. No hay fuentes jurídicas que marcar.
cli-authorities-unreadable = No se guardó la copia. No se pudo releer el escrito tal como lo guardó Word.
cli-authorities-same-file = No se guardó la copia. La copia debe ser un archivo nuevo distinto del original.
cli-authorities-output-exists = No se guardó la copia. Ya existe un archivo. Elige otro nombre.
cli-authorities-output-unwritable = No se guardó la copia. No se puede escribir en esa carpeta.
cli-trials-none = No se encontraron números de registro de ensayos.
cli-trials-line = línea { $places }
cli-trials-lines = líneas { $places }
cli-trials-paragraph = párrafo { $places }
cli-trials-paragraphs = párrafos { $places }
cli-trials-wrong-length = este registro usa números de { $digits } dígitos. Comprueba el número en el registro
cli-check-near = ¿Querías decir { $keys }?
cli-check-candidate = Quizá sea { $work }
cli-check-add = Para añadir { $source } con la clave citada: ibis bib add REFS.bib { $key }={ $source }
cli-check-ambiguous = Varias referencias tienen esta clave
cli-check-duplicate = La clave se repite en la biblioteca. Ibis no usa ninguna de las dos entradas
cli-check-damaged = No se pudo leer la entrada de la biblioteca
cli-check-cut-short = La biblioteca era demasiado grande para leerla completa y podría contener la clave
cli-check-invalid = Ibis no puede buscar esta clave
cli-check-not-in-set = El conjunto de referencias no contiene esta clave
cli-check-changed = El registro cambió desde que se guardó el conjunto de referencias
cli-check-twice-in-set = La clave se repite en el conjunto de referencias
cli-check-uncompared = No se pudo comparar el registro con el conjunto de referencias
cli-check-renamed = Clave antigua. La biblioteca usa ahora { $current } para esta referencia
cli-set-saved = Se guardó en el conjunto de referencias: { $key }.
cli-set-forgotten = Se quitó { $key } del conjunto de referencias.
cli-set-key-changed = Revisa la clave { $key } del conjunto. Olvídala antes de volver a guardar la referencia.
cli-set-offer-mint = Añade { $key } al conjunto con ibis reference-set SET_FILE --mint { $key }.
cli-set-offer-mint-item = La referencia citada { $item } necesita una clave de proyecto. Pasa el ID de search --json a ibis reference-set SET_FILE --id ID_JSON.
cli-set-offer-forget = Olvida { $key } con ibis reference-set SET_FILE --forget { $key }.
cli-check-cites-everything = \nocite{"{"}*{"}"} cita toda la bibliografía. Solo se comprobaron las claves explícitas.
cli-check-quote-not-found = La cita textual no aparece en el texto de la referencia
cli-check-quote-on-other-page = La cita no está en la página indicada. Está en { $pages }
cli-check-quote-page-unknown = La cita está en la referencia, pero no se comprobó la página porque se desconoce la numeración impresa
cli-check-quote-unchecked = La referencia citada no tiene adjuntos con texto legible
cli-check-quote-without-locator = La cita textual no indica página ni otro localizador
cli-citation-language = Aviso: escrito en { $language }.
cli-library-stale-note = (última lectura correcta, falló la actualización)
cli-library-watch-note = (los cambios no se detectan automáticamente)
cli-greeting = Ibis { $version } encuentra referencias y las cita en cualquier lugar.
cli-settings-key-unknown = Ibis no tiene un ajuste llamado { $key }. Usa la clave de la ayuda del ajuste, como row_year.
cli-settings-value-invalid = No se puede asignar { $value } a { $key }. Usa un valor permitido, como true, false o null.
cli-engine-stopped = El motor de Ibis se detuvo antes de responder. Puede que el comando haya terminado. Comprueba el resultado y vuelve a ejecutarlo.
cli-bib-clean = No se encontraron problemas.
cli-bib-needs = bib { $action } requiere { $option }. Consulta ibis bib --help
cli-bib-pattern-invalid = Ibis no admite la expresión regular de --find. Antepon una barra inversa a caracteres como ( [ . para buscarlos literalmente.
cli-bib-preview = No se escribió nada. Repite con --yes para guardar el cambio.
cli-bib-ask = ¿Guardar el cambio en { $name }? [y/N]
cli-bib-not-written = No se escribió nada.
cli-bib-applied = Se escribió { $name }. Para deshacer: ibis bib undo { $name } { $undo }
cli-bib-undone = El archivo volvió al estado anterior al cambio.
cli-bib-renamed = { $key } pasa a ser { $new }.
cli-bib-renamed-cited = { $key } pasa a ser { $new }. Cambia sus citas en { $documents }.
cli-bib-file-renamed = El archivo { $from } pasa a ser { $to }.
cli-bib-free-pdf = { $key }: el PDF gratuito ({ $version }) de { $url } se guarda como { $to }.
cli-bib-not-saved = { $key }: no se pudo descargar el PDF gratuito. Abre el enlace de la referencia para guardarlo.
cli-bib-kept = { $key } conserva su clave. Aparece en un grupo de un bloque @comment.
cli-bib-duplicate = Se omite { $key }. La obra ya figura en el archivo como { $existing }.
cli-bib-missing = Se cita { $key } pero no tiene entrada en el archivo.
cli-bib-skipped = Se omite la entrada de la línea { $line } de { $name } porque no se puede leer.
cli-bib-damaged-at = No se puede leer la entrada de la línea { $line }. Ibis deja el archivo intacto. Corrige la entrada y repite el comando. ibis bib check enumera los problemas.
cli-feedback-link = Abre esta página para escribir. Solo se rellenan la versión de Ibis y tu sistema. No se envía nada hasta que confirmes.
    { $url }
cli-key-not-found = Ninguna referencia tiene la clave «{ $key }»{ $choices }
    Prueba { $command }{ $route }
cli-settings-exported = Se guardó una copia de los ajustes de { $app } en { $name }.
    Los permisos para pegar y las posiciones de las ventanas se quedan en este equipo.
cli-settings-restored-next = Los permisos para pegar y las posiciones de las ventanas se conservan.
    Ibis usará los ajustes restaurados al abrirse de nuevo. Si está en marcha, ciérralo y vuelve a abrirlo.
cli-search-partial = Ninguna referencia coincide con todas las palabras. Resultados más próximos:
    { $rows }
cli-folder-kept = { $folder }: Ibis guardó { $kept ->
    [one] 1 PDF
    [many] { $kept } PDF
   *[other] { $kept } PDF
} en ibis-references.bib. No pudo leer los datos de { $unread }. Para volver a intentarlo más tarde: { $retry }
cli-search-keyless = { $plural ->
    [one] Aviso: { $count } resultado no tiene clave de cita. Consulta ibis search { $query }{ $libraries } --json
    [many] Aviso: { $count } resultados no tienen clave de cita. Consulta ibis search { $query }{ $libraries } --json
   *[other] Aviso: { $count } resultados no tienen clave de cita. Consulta ibis search { $query }{ $libraries } --json
}
cli-search-more = { $plural ->
    [one] Aviso: se muestra la primera coincidencia ({ $count }). Usa --limit { $next } para ver más
    [many] Aviso: se muestran las primeras { $count } coincidencias. Usa --limit { $next } para ver más
   *[other] Aviso: se muestran las primeras { $count } coincidencias. Usa --limit { $next } para ver más
}
cli-writing-saved = { $action ->
    [create] Se creó el proyecto { $name }.
    [rename] Se cambió el nombre del proyecto a { $name }.
    [remove] Se eliminó el proyecto { $name }. Se conservó el archivo bibliográfico.
   *[update] Se actualizó el proyecto { $name }.
}
cli-share-written = { $count ->
    [one] Se guardó 1 archivo ({ $size }) en { $path }.
    [many] Se guardaron { $count } archivos ({ $size }) en { $path }.
   *[other] Se guardaron { $count } archivos ({ $size }) en { $path }.
}
cli-share-preview = { $count ->
    [one] 1 archivo, { $size }. Añade --to PATH para guardar el paquete.
    [many] { $count } archivos, { $size }. Añade --to PATH para guardar el paquete.
   *[other] { $count } archivos, { $size }. Añade --to PATH para guardar el paquete.
}
cli-export-bib-written = { $count ->
    [one] Se guardó 1 entrada en { $path }.
    [many] Se guardaron { $count } entradas en { $path }.
   *[other] Se guardaron { $count } entradas en { $path }.
}


preview-window = Vista previa
preview-open = Abrir vista previa
open-preview = Abrir vista previa
preview-open-window = Abrir vista previa
preview-recent = Abrir vista previa…
preview-contents = Índice
preview-pages = Páginas
preview-sidebar = Mostrar u ocultar la barra lateral
preview-back = Atrás
preview-forward = Adelante
preview-find = Buscar
preview-matches = Coincidencias
preview-previous-match = Coincidencia anterior
preview-next-match = Coincidencia siguiente
preview-previous-page = Página anterior
preview-next-page = Página siguiente
preview-find-count = { $index } de { $count }
preview-match-count = { $index } de { $count }
preview-no-matches = Sin coincidencias
preview-no-text = Esta página es una imagen sin texto
preview-page-text = Texto de la página
preview-fit-width = Ajustar al ancho
preview-actual-size = Tamaño real
preview-zoom-in = Acercar
preview-zoom-out = Alejar
preview-zoom-reset = Restablecer zoom
preview-go-to-page = Ir a la página
preview-link = Vincular a una referencia
preview-link-search = Buscar referencias
preview-link-create = Crear una referencia en Ibis a partir de «{ $title }»
preview-link-confirm = Vincular
preview-link-create-confirm = Crear y vincular
preview-link-cancel = Cancelar
preview-link-empty = No hay referencias que coincidan
preview-link-missing = Este PDF estaba vinculado a «{ $title }», que Ibis ya no encuentra.
preview-link-changed = Este PDF estaba vinculado a «{ $title }», cuya ficha ha cambiado.
preview-link-unavailable = La biblioteca seleccionada no está disponible. Puedes seguir usando las referencias guardadas en Ibis.
preview-link-id = Coincide el identificador
preview-link-title = Coincide el título
preview-link-local = Biblioteca de Ibis
preview-cite = Citar
preview-cite-page = Citar esta página
preview-cite-through-page = Citar hasta esta página
preview-cite-selection = Citar selección
preview-copy-selection = Copiar
preview-copy = Copiar
preview-copy-with-citation = Copiar con cita
preview-review-scan = Revisar texto reconocido
preview-highlight = Guardar resaltado
preview-note = Nota (opcional)
preview-passages = Pasajes
preview-export-passages = Exportar pasajes…
preview-empty-passages = No hay pasajes guardados para esta versión del PDF
preview-recognized = Texto reconocido
preview-error-print = No se pudo imprimir este PDF
preview-error-scan = No se pudo reconocer el texto de esta página
preview-share = Compartir
preview-open-in = Abrir en…
preview-open-original = Abrir en…
preview-open-zotero = Abrir en Zotero
preview-save-as = Guardar como…
preview-try-again = Volver a intentarlo
preview-retry = Volver a intentarlo
preview-loading = Abriendo PDF…
preview-page-loading = Dibujando página…
preview-page-failed = No se pudo dibujar esta página
preview-page-thumbnail = Miniatura de página
preview-print = Imprimir…
preview-print-page = ¿Qué número aparece impreso en la página { $page } del PDF?
preview-enter-printed-page = ¿Qué número aparece impreso en la página { $page } del PDF?
preview-use-printed-page = Usar para páginas cercanas
preview-use-page = Usar para páginas cercanas
preview-page-indicator = p. { $label } · página { $page } de { $count } del PDF
preview-page-unknown = Página { $page } de { $count } del PDF · sin número impreso
preview-page-not-citable = Un número de página tiene hasta 16 letras, cifras, guiones o puntos, como 12, xii o A-3.
preview-page-uncitable = Página { $page } de { $count } del PDF · «{ $label }» · sin número impreso
preview-page-duplicate = { " · " }también en la página { $page } del PDF
preview-page-pdf-label = De las etiquetas de página del PDF
preview-page-confirmed-label = De un número de página impreso que confirmaste
preview-error-no-pdf = Esta referencia no tiene PDF
preview-error-missing = No se encuentra este PDF
preview-error-cloud = Este PDF no está en este equipo
preview-error-password = Este PDF está protegido con contraseña
preview-error-damaged = Este PDF está dañado
preview-error-large = Este PDF es demasiado grande para abrirlo en Ibis
preview-error-slow = Este PDF tardó demasiado en abrirse
preview-error-unavailable = Ibis no pudo abrir este PDF
preview-error-page = No se pudo dibujar esta página
preview-error-image = Una parte de esta página es demasiado grande para dibujarla
preview-inferred = Inferido
preview-choose-file = Elegir PDF…
preview-copied = Copiado
preview-no-printed-page = Ninguna página de este PDF lleva impreso el número { $page }
preview-go-to-pdf-page = Ir a la página { $page } del PDF
preview-shortcuts = En la vista previa
preview-zoom = Zoom
preview-pdf-page = Página { $page } del PDF
preview-printed-not-found = Ninguna página de este PDF lleva impreso el número { $page }

home-my-library = Mi biblioteca
home-local-save = Guardar
home-local-edit = Editar referencia
home-local-title = Título
home-local-author = Autoría
home-local-year = Año
home-local-notes = Notas
home-local-cite = Copiar cita
home-local-trash = Papelera
home-local-move-to-trash = Mover a la papelera
home-local-restore = Restaurar
home-local-collections = Colecciones
home-local-new-collection = Nueva colección
home-local-add-to-collection = Añadir a una colección
home-local-saved-searches = Búsquedas guardadas
home-local-save-search = Guardar búsqueda
home-local-name = Nombre
home-local-all = Todas
home-local-filter = Filtrar
home-local-sort = Ordenar
home-local-date-added = Fecha de adición
home-local-relevance = Relevancia
home-local-with-pdf = Con PDF
home-local-without-pdf = Sin PDF
home-local-import = Importar archivos…
home-local-back = Atrás
home-local-ready = Tu biblioteca está lista
home-local-trash-empty = La papelera está vacía
home-local-no-matches = No hay referencias que coincidan
home-local-unavailable-filter = Esta búsqueda guardada usa una colección que no está disponible.
home-local-clear-filters = Borrar filtros
home-local-select-all = Seleccionar todo (hasta 1000)
home-local-remove-from-collection = Quitar de la colección
home-local-rename-collection = Cambiar nombre de la colección
home-local-delete-collection = Eliminar colección
home-local-delete-permanently = Eliminar definitivamente
home-local-confirm-delete = ¿Eliminar definitivamente las referencias seleccionadas? Esta acción no se puede deshacer.
home-local-apply-venue = Cambiar publicación
home-local-changed = Cambios aplicados: { $count }
home-local-pdf = PDF

collection-preview = Vista previa de la colección en { $library }
collection-preview-help = Comprueba qué referencias citadas están en { $library } antes de crear una colección.
collection-create = Crear colección en { $library }
collection-create-help = Añade las referencias de la lista a una colección nueva en { $library }. Se conservan las colecciones existentes.
collection-review = Revisa «{ $name }» en { $library }.
collection-existing = Ya existe una colección llamada «{ $name }» en { $library }. No se añadió ninguna referencia.
collection-empty = No se pudo añadir ninguna referencia citada a «{ $name }» en { $library }.
collection-saved = Se creó «{ $name }» en { $library }.
collection-partial = «{ $name }» existe en { $library }. Revisa las referencias en Zotero. Algunas adiciones están sin confirmar.
collection-unknown = Busca «{ $name }» en { $library } en Zotero. Ibis no pudo confirmar su creación.
collection-receipt = Colección { $key } · Se confirmaron { $added } de { $total }
collection-members = Referencias seleccionadas · { $keys }
collection-duplicates = Citas repetidas, contadas una sola vez · { $keys }
collection-unresolved = Citas sin resolver, omitidas · { $keys }
cli-set-path = El conjunto CSL-JSON del proyecto o un manuscrito con --collection
cli-set-collection = Previsualiza una colección con el nombre del manuscrito en la biblioteca indicada por ibis libraries
cli-set-confirm = Crea la colección con el código de la vista previa

settings-welcome-try-citation = Probar una cita
settings-welcome-connect = Conectar una fuente…
settings-welcome-library-button = Ir a la biblioteca
settings-sync = Sincronización
settings-matching = Ajustes que coinciden con «{ $value }»
settings-clear-query = Borrar búsqueda
shortcuts-configure = Configurar atajo…
home-review-next = Revisar siguiente
home-previous-evidence = Evidencia anterior
home-next-evidence = Evidencia siguiente
home-recheck = Volver a comprobar
home-cited-all = Todas las referencias citadas

record-journal = Artículo de revista
record-conference = Ponencia
record-web = Página web
record-other = Otro
record-date = Fecha
record-publisher = Editorial
record-isbn = ISBN
record-url = URL
record-abstract = Resumen
record-editor = Editor
record-translator = Traductor
record-people = Personas
record-person = Persona
record-organization = Organización
record-role = Función
record-family = Apellidos
record-given = Nombre
record-longer = Notas y resumen
record-add-person = Añadir persona
record-up = Subir
record-down = Bajar
record-save = Guardar cambios
record-aliases = Claves de cita anteriores
record-kept = Ibis también conserva estos campos sin cambios. { $fields }
record-empty-name = Escribe un nombre o elimina esta fila.
record-empty-title = Escribe un título.
record-invalid-date = Escribe un año, una fecha como 2026-05 o 2026-05-21 o texto como «en prensa».
record-invalid-doi = Escribe un DOI completo, como 10.1234/river.
record-invalid-key = Escribe una clave de cita válida.
record-duplicate-key = Otra referencia usa esta clave. Elige otra.
record-length = Acorta el texto y elimina los caracteres nulos.
