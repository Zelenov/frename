# frename UI text in Russian. Same ids, attributes and $arguments as i18n/en/frename.ftl, in the
# same order (checked by the tests in src/i18n.rs).
#
# Glossary (docs/design/localization.md): every string uses these terms.
#   tag / tags                        тег / теги (never «метка»: that is Premiere's Label)
#   tag checked / unchecked on video  тег ставится / снимается
#   in / out points                   точки входа / выхода
#   comment                           комментарий
#   subtitles                         субтитры
#   screenshot                        скриншот
#   marker (Premiere)                 маркер
#   range (a marker with a duration)  диапазон
#   subclip (Premiere)                subclip / «подклип»
#   Description column (Premiere)     колонка Description / «Описание»
#   checked (files)                   отмечено
#   All / Invert (check boxes)        Все / Обратить
#   video / clip                      видео
#   tag panel                         панель тегов
#   file name                         имя файла
#   a tag name inside a sentence      in «…» quotes: «Commented»
#   untagged (filter)                 без тегов
#   changed / unchanged / failed      изменено / без изменений / с ошибкой (colon form)
#   Cancel / Stopping…                Отмена / Остановка…
#   log, "see the log"                журнал, «подробности в журнале»
#   System (language list)            Как в системе (…)
#   batch action                      пакетное действие
#   file list / folder                список файлов / папка
#   settings                          настройки
#   update (a newer frename)          обновление
#   AI description (Describe with AI) описание от AI
#   subtitles generation (Soniox)     распознавание речи / субтитры
#
# Plurals: numbers are integers, so the categories are one / few / many, many as the default.

## Language names: the same in every file, each written in its own language.

language-name-en = English
language-name-ru = Русский
language-name-de = Deutsch
language-name-fr = Français
language-name-es = Español
language-name-it = Italiano
language-name-pt-BR = Português (Brasil)
language-name-uk = Українська
language-name-sr-Cyrl = Српски (ћирилица)
language-name-sr-Latn = Srpski (latinica)
language-name-ja = 日本語
language-name-ko = 한국어
language-name-zh-Hans = 简体中文
language-name-zh-Hant = 繁體中文

## Settings window

settings-window-title = Настройки
settings-page-interface = Интерфейс
settings-page-saving = Хранение
settings-page-ai = Описание от AI
settings-close = Закрыть
settings-apply-note = Изменения применяются сразу. Tab — следующий параметр, Ctrl+Tab — следующая страница.
settings-language = Язык
settings-language-system = Как в системе ({ $language })
settings-video = Видео
settings-video-autoplay = Сразу воспроизводить открытое видео
settings-subtitle-size = Размер субтитров
settings-subtitle-size-small = Мелкий
settings-subtitle-size-medium = Средний
settings-subtitle-size-large = Крупный
settings-subtitle-size-extra-large = Очень крупный
settings-timecode = Отображение времени
settings-timecode-hint = Как записывается время под видео, в списках маркеров и субтитров, на плашках In / Out и во времени, которое копирует Ctrl+Shift+C. Premiere Pro и DaVinci Resolve показывают часы:минуты:секунды:кадры с частотой кадров клипа; 29,97 и 59,94 к/с — с пропуском кадров (drop-frame). Клип без постоянной частоты кадров остаётся в обычном виде. Файлы хранят время в своих форматах.
settings-timecode-default = Обычное (мм:сс)
settings-timecode-premiere = Premiere Pro (ЧЧ:ММ:СС:КК)
settings-timecode-resolve = DaVinci Resolve (ЧЧ:ММ:СС:КК)
settings-tags = Цвет тегов
settings-tags-monochrome = Одноцветные
settings-tags-monochrome-hint = Добавленные вами теги — тёмно-серые, остальные — светло-серые, других цветов нет.
settings-file-names = Имена файлов
settings-tags-space-after = Пробел после каждого тега
settings-tags-space-example = Food. Goat. clip.mp4
settings-tags-space-note = Имена файлов останутся прежними, пока не изменятся их теги.
settings-tags-space-add = Добавить пробел в имена файлов…
settings-tags-space-remove = Убрать пробел из имён файлов…
settings-comments = Комментарии
settings-comments-in-video = Внутри видеофайла
settings-comments-in-video-hint = XMP; в Premiere Pro — колонка Description / «Описание»
settings-comments-text-file = В текстовом файле рядом с видео
settings-comments-text-file-example = clip.comment.txt
settings-comments-note = Комментарии остаются там, где были, пока их не перенесут.
settings-comments-move-into-videos = Перенести комментарии в видео…
settings-comments-move-into-text-files = Перенести комментарии в текстовые файлы…
settings-commented-tag = Ставить тег видео с комментарием
settings-commented-tag-name = Тег
settings-commented-tag-hint = Тег ставится, когда вы пишете комментарий к видео, например { $tag }.IMG_0424.MOV, и снимается, когда вы его удаляете (описания от AI не считаются). В остальное время его ставите и снимаете вы.
settings-commented-tag-off = Видео с комментарием не получают тег.
settings-commented-tag-in-out = Нельзя как тег: точка входа/выхода. Видео с комментарием не получают тег.
settings-in-out = Точки входа и выхода
settings-in-out-in-video = Внутри видеофайла
settings-in-out-in-video-hint = Маркер subclip / «подклип» в Premiere Pro
settings-in-out-comment = В комментарии, одной строкой
settings-in-out-comment-example = In/Out: 00:01:05.250 – 00:02:10.000
settings-in-out-note = Точки входа и выхода остаются там, где были, пока их не перенесут.
settings-in-out-move-into-videos = Перенести точки входа и выхода в видео…
settings-in-out-move-into-comments = Перенести точки входа и выхода в комментарии…
settings-markers = Маркеры и диапазоны
settings-markers-in-video = Внутри видеофайла
settings-markers-in-video-hint = XMP; Premiere Pro показывает их на клипе
settings-markers-comment = В комментарии, по одной строке
settings-markers-comment-example = 0:41–0:47 — Lion
settings-markers-note = Маркеры остаются там, где были, пока их не перенесут.
settings-markers-move-into-videos = Перенести маркеры в видео…
settings-markers-copy-into-comment = Скопировать маркеры в комментарии…
settings-markers-hint = И точки, и диапазоны, в том числе найденные AI.
settings-updates = Обновления
settings-version = Версия
settings-release-notes = Что нового
settings-old-title = Настройки из старой версии frename
settings-old-hint = Перенести настройки frename, запущенного из zip-папки.
settings-old-scheduled = Настройки будут перенесены при перезапуске frename
settings-old-not-found = В { $folder } нет frename.exe с frename.db
settings-old-failed = Не удалось перенести: { $reason }
settings-old-import-button = Импортировать из папки старой версии frename…
settings-old-pick-folder = Папка старого frename (с frename.exe и frename.db)
settings-old-offer = Перенести настройки и недавние папки из { $folder }?
settings-old-offer-yes = Да: перенести.
settings-old-offer-no = Нет: начать с чистого листа.
settings-old-offer-cancel = Отмена: спросить в следующий раз.
settings-ai = Описать с помощью AI
settings-ai-key-label = Ключ API Anthropic
settings-ai-key-placeholder = sk-ant-…
settings-ai-key-get = Получить ключ на console.anthropic.com → API keys.
settings-ai-key-remove-confirm = Удалить сохранённый ключ Anthropic?
settings-ai-used-by = Используется действием «Описать с помощью AI» в пакетном режиме и на маркерах (✨, Ctrl+F2), когда выбрана модель Claude.
settings-ai-openai-key-label = Ключ API OpenAI
settings-ai-openai-key-placeholder = sk-…
settings-ai-openai-key-get = Получить ключ на platform.openai.com/api-keys.
settings-ai-openai-key-remove-confirm = Удалить сохранённый ключ OpenAI?
settings-ai-openai-used-by = Используется действием «Описать с помощью AI» в пакетном режиме и на маркерах (✨, Ctrl+F2), когда выбрана модель GPT.
settings-ai-gemini-key-label = Ключ API Gemini
settings-ai-gemini-key-placeholder = AIza…
settings-ai-gemini-key-get = Получить ключ на aistudio.google.com/apikey.
settings-ai-gemini-key-remove-confirm = Удалить сохранённый ключ Gemini?
settings-ai-gemini-used-by = Используется действием «Описать с помощью AI» в пакетном режиме и на маркерах (✨, Ctrl+F2), когда выбрана модель Gemini.
settings-ai-model-option = { $model } (${ $input } / ${ $output })
settings-ai-model-prices = Цены в долларах США за 1 млн токенов: ввод / вывод.
settings-ai-model-needs-key = { $model } — нет ключа { $provider }
settings-ai-model-label = Модель
settings-ai-language-label = Язык описания
settings-ai-hint = Haiku, GPT-4.1 mini и Gemini Flash-Lite дешевле всех; Sonnet, Opus, GPT-4.1 и Gemini Flash замечают больше. Модели нужен ключ её собственной компании.
settings-ai-moments-label = Моменты
settings-ai-moments-important = Только то, что выделяется
settings-ai-moments-full = На весь клип
settings-ai-moments-important-hint = Ещё AI предлагает точки входа и выхода (метка AI рядом с IN и OUT)
settings-ai-moments-full-hint = Момент на каждую часть клипа, даже спокойную; без предложенных точек входа и выхода
settings-ai-tag-suggestions = Ещё и предлагать теги из тегов папки
settings-ai-tag-suggestions-hint = В том же запросе AI говорит, какие теги папки подходят к клипу. Предложенный тег добавляется, только когда вы на него нажмёте.
settings-subtitles = Субтитры
settings-subtitles-key-label = Ключ API Soniox
settings-subtitles-key-placeholder = Вставьте ключ
settings-subtitles-key-get = Получить ключ на console.soniox.com. Аудио отправляется в Soniox.
settings-subtitles-key-remove-confirm = Удалить сохранённый ключ Soniox?
settings-subtitles-languages-label = Языки
settings-subtitles-languages-locked = Сохраните ключ, чтобы выбирать из всех языков Soniox.
settings-subtitles-languages-loading = Получение списка языков от Soniox…
settings-subtitles-languages-none = Ничего не отмечено: язык определяется автоматически.
settings-subtitles-languages-hint = Языки, на которых говорят в кадре, как подсказка.
settings-subtitles-cue-length-label = Длина субтитров
settings-subtitles-cue-short = Короткие
settings-subtitles-cue-short-hint = Одна строка, до 8 с
settings-subtitles-cue-sentence = По предложению
settings-subtitles-hint = Используется действием «Распознать субтитры» в пакетном режиме. Длина субтитров применяется к новым субтитрам.
settings-key-store-windows = Windows Credential Manager
settings-key-store-macos = связке ключей macOS
settings-key-store-other = системном хранилище паролей
settings-key-unavailable = Не удалось открыть системное хранилище паролей
settings-key-unavailable-hint = Оно может быть заблокировано или отсутствовать (например, GNOME Keyring или KWallet). Настройки проверяют это заново при каждом открытии.
settings-key-save-failed = Ключ не удалось сохранить. Возможно, системное хранилище паролей заблокировано.
settings-key-remove-failed = Ключ не удалось удалить. Возможно, системное хранилище паролей заблокировано.
settings-key-remove-confirm-hint = Его придётся вставить снова.
settings-key-remove-ask = Удалить…
settings-key-remove = Удалить ключ
settings-key-keep = Оставить
settings-key-replace = Заменить…
settings-key-hide = Скрыть
settings-key-show = Показать
settings-key-save = Сохранить ключ
settings-key-get = Получить ключ
settings-key-billing = Пополнить баланс
settings-key-cancel = Отмена
settings-key-saved-in = Сохранён в { $store } на этом компьютере
settings-key-save-into = «Сохранить ключ» помещает его в { $store } на этом компьютере.

## Batch mode

batch-checked-count = { $count ->
    [one] отмечен { $count } файл
    [few] отмечено { $count } файла
   *[many] отмечено { $count } файлов
}
batch-no-key = Нет ключа
batch-group-move = Перенос между местами
batch-group-fix = Исправить имена и видео
batch-group-paid = Платные сервисы
batch-reason-none-checked = Нет отмеченных файлов
batch-reason-reading = Читаем длину клипов…
batch-check-all = Отметить все { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[many] { $count } файлов
}
batch-job-running = выполняется
batch-job-finished = завершено
batch-job-stopped = остановлено
batch-progress-files = { $finished } из { $total ->
    [one] { $total } файла
    [few] { $total } файлов
   *[many] { $total } файлов
}
batch-time-left = осталось около { $time }
batch-time-estimating = оцениваем время…
batch-time-spent = прошло { $time }
batch-runs-in-background = Пока идёт, можно работать дальше
batch-clip-in-work = Файл занят: «{ $action }»
batch-folder-held = Занято: «{ $action }»
batch-indicator-hint = Нажмите, чтобы открыть панель и отменить
batch-action-prepare = Подготовить клипы
batch-action-prepare-hint = Для каждого отмеченного клипа за один проход: субтитры (Soniox), если их нет, затем описание с помощью AI: краткое содержание, моменты как маркеры, комментарий и подсказки тегов. Одна цена, один предел и один индикатор хода на всё.
batch-prepare-step-off = выключено
batch-prepare-nothing = Для этих клипов делать нечего
batch-prepare-report-cap = Потрачено { $spent } из предела { $cap }
batch-option-steps = Шаги
batch-prepare-step-subtitles = Сначала сделать субтитры (Soniox)
batch-prepare-step-description = Описать клипы с помощью AI
batch-prepare-cap = Остановиться, потратив
batch-prepare-cap-none = Без предела (доллары США)
batch-prepare-cap-invalid = Предел — число долларов, например 5
batch-prepare-left = Прошлый запуск остановился, осталось { $count ->
    [one] { $count } клип
    [few] { $count } клипа
   *[many] { $count } клипов
}
batch-prepare-check-left = Отметить их
batch-prepare-estimating = Считаем, что сделает каждый шаг…
batch-prepare-plan-subtitles = Субтитры
batch-prepare-plan-description = Описание
batch-prepare-plan-none = делать нечего
batch-prepare-plan-subtitles-line = { $videos ->
    [one] { $videos } видео
    [few] { $videos } видео
   *[many] { $videos } видео
} для распознавания, { $duration } звука
batch-prepare-plan-description-line = { $videos ->
    [one] { $videos } видео
    [few] { $videos } видео
   *[many] { $videos } видео
} для описания
batch-prepare-resume-note = Каждый шаг пропускает то, что уже есть, поэтому остановленный запуск продолжается повторным запуском: за одно и то же не платят дважды.
batch-prepare-run = Подготовить { $clips ->
    [one] { $clips } клип
    [few] { $clips } клипа
   *[many] { $clips } клипов
} · примерно { $dollars }
batch-service-prepare = Soniox + { $provider }
batch-prepare-groups-title = Похожие кадры
batch-prepare-groups-hint = Клипы, снятые одинаково: дубликаты, повторные экспорты, неподвижная камера.
batch-prepare-group-clips = { $count ->
    [one] { $count } клип
    [few] { $count } клипа
   *[many] { $count } клипов
}
batch-prepare-check-group = Отметить эти клипы
batch-solo-queued = В очереди: «{ $action }»
batch-suggest-in-job = Описание этого клипа уже в выполняющейся задаче, без предложений тегов. Попросите ещё раз, когда она закончится
batch-suggest-no-tags = В этой папке ещё нет тегов, из которых можно предлагать: сначала добавьте их
batch-solo-gave-up = Не удалось подготовить запуск
batch-solo-withdrawn = Отменено: «{ $action }»
batch-solo-in-work = «{ $action }» выполняется. Отмените её на полосе или на странице задачи
batch-waiting-title = { $count ->
    [one] { $count } запуск ждёт
    [few] { $count } запуска ждут
   *[many] { $count } запусков ждут
}
batch-waiting-remove = Убрать
batch-indicator-waiting = ждёт: { $count }
file-workspace-describe-clip = Описать этот клип с помощью AI
file-workspace-subtitles-clip = Создать субтитры для этого клипа
file-workspace-describe-clip-queued = Описание с помощью AI: ждёт своей очереди. Нажмите, чтобы отменить
file-workspace-describe-clip-running = Описание с помощью AI: выполняется
file-workspace-suggest-tags-clip = Предложить теги для этого клипа с помощью AI (Ctrl+F6)
file-workspace-suggest-tags-clip-queued = Предложить теги: ждёт своей очереди. Нажмите, чтобы отменить
file-workspace-suggest-tags-clip-running = Предложить теги: выполняется
file-workspace-subtitles-clip-queued = Субтитры: ждут своей очереди. Нажмите, чтобы отменить
file-workspace-subtitles-clip-running = Субтитры: выполняются
batch-run-again = Запустить снова для { $count ->
    [one] { $count } файла
    [few] { $count } файлов
   *[many] { $count } файлов
}
batch-result-done = Готово: { $total ->
    [one] { $total } файл
    [few] { $total } файла
   *[many] { $total } файлов
}
batch-result-done-detail = изменено: { $changed }, без изменений: { $unchanged }
batch-result-problems = Готово с ошибками: не выполнено { $failed } из { $total ->
    [one] { $total } файла
    [few] { $total } файлов
   *[many] { $total } файлов
}
batch-figure-unchanged = без изменений
batch-figure-not-done = не выполнено
batch-figure-not-reached = не дошли
batch-files-not-done = Не выполнено
batch-table-file = Файл
batch-table-why = Почему

batch-run-move-comments = Перенести { $count ->
    [one] { $count } комментарий
    [few] { $count } комментария
   *[many] { $count } комментариев
}
batch-run-move-in-out = Перенести точки входа и выхода: { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[many] { $count } файлов
}
batch-run-convert = Преобразовать: { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[many] { $count } файлов
}
batch-run-rotate = Повернуть: { $count ->
    [one] { $count } видео
    [few] { $count } видео
   *[many] { $count } видео
}
batch-run-tag = Обновить тег: { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[many] { $count } файлов
}
batch-run-fix-tags = Упорядочить теги: { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[many] { $count } файлов
}
batch-run-rename = Переименовать: { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[many] { $count } файлов
}
batch-run-reload = Перечитать: { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[many] { $count } файлов
}
batch-run-export-markers = Выгрузить маркеры: { $count ->
    [one] { $count } файл
    [few] { $count } файла
   *[many] { $count } файлов
}
batch-service-soniox = Soniox
batch-change-renames = Переименовывает файлы
batch-change-videos = Пишет в видео
batch-change-text-files = Пишет текстовые файлы рядом с видео
batch-change-comments = Пишет в комментарии
batch-change-subtitles = Пишет файлы субтитров рядом с видео
batch-change-records = Меняет только записи самого frename
batch-option-direction = Направление
batch-option-language = Язык
batch-option-tag-suggestions = Предложения тегов
batch-option-described = Уже описанные
batch-option-subtitled = С субтитрами
batch-option-subtitles-write = Какие файлы записать
batch-option-spacing = Пробелы
batch-option-tag = Тег
batch-option-turn = Поворот
batch-plan-videos = Видео
batch-plan-length = Длина
batch-plan-cost = Стоимость
batch-plan-time = Время
batch-reason-estimate = Ждём оценку
batch-reason-subtitles-no-format = Отметьте хотя бы один файл для записи
batch-set-key = Указать ключ…
batch-check-key = Проверить ключ…
batch-subtitles-languages-auto = Определяется в каждом видео
batch-action-describe-ai-run-waiting = Описать видео
batch-action-fix-tags-order = Порядок: как в списке тегов, неизвестные теги первыми.
batch-action-markers-comment-hint-short = Превращает строки комментария с временем в маркеры или копирует маркеры в комментарий.
batch-action-markers-to-comment-hint = Маркеры остаются; повторный запуск ничего не добавляет дважды.
batch-action-rotate-hint-short = Поворачивает клипы MP4 и MOV флагом поворота, без перекодирования.
batch-action-tag-commented-off = Тег для видео с комментарием выключен
batch-action-tag-commented-choose = Выбрать тег…

batch-title = Пакетные действия
batch-done-label-changed = изменено
batch-done-label-subtitled = субтитровано
batch-ai-at-least = как минимум
batch-cancel = Отмена
batch-stopping = Остановка…
batch-stop-over-budget = Остановлено: следующий клип мог бы выйти за предел { $cap } ({ $spent } потрачено). Поднимите предел, чтобы сделать остальное.
batch-stopped = Остановлено после { $finished } из { $total ->
    [one] { $total } файла
    [few] { $total } файлов
   *[many] { $total } файлов
}.
batch-close = Закрыть
batch-failed-subtitles = Без субтитров:
batch-written-subtitles = Записанные файлы:
batch-table-written = Записано
batch-merged-markers = Объединённые дубли маркеров:
batch-table-merged = Объединено
batch-describe-files-not-written = Незаписанные файлы описания (.describe.json):
batch-markers-merged = { $count ->
    [one] объединён { $count } дубль маркера
    [few] объединено { $count } дубля маркера
   *[many] объединено { $count } дублей маркера
}
batch-add-credit = Пополнить счёт
batch-open-log = Открыть журнал

batch-action-move-comments = Перенести комментарии
batch-action-move-comments-hint = Переносит комментарий каждого отмеченного файла в выбранное место вместе с точками входа и выхода в нём. Теги и точки входа и выхода внутри видео остаются на месте.
batch-action-move-comments-into-videos = Из текстовых файлов в видео (XMP)
batch-action-move-comments-into-text-files = Из видео (XMP) в текстовые файлы

batch-action-move-in-out = Точки входа и выхода: комментарий ⇄ видео (XMP)
batch-action-move-in-out-hint = Переносит точки входа и выхода каждого отмеченного файла в выбранное место. Остальной комментарий остаётся на месте.
batch-action-move-in-out-into-videos = Из комментариев в видео (маркер Adobe XMP)
batch-action-move-in-out-into-comments = Из видео (маркер XMP) в комментарии

batch-action-markers-comment = Маркеры ⇄ комментарий
batch-action-markers-comment-to-markers = Строки комментария с временем в маркеры
batch-action-markers-to-comment = Маркеры в комментарий (копия: маркеры остаются)
batch-action-markers-comment-hint = Строка вида «03:24 — Дубль 3 — приятный свет» — это маркер на 3:24 с именем «Дубль 3» и комментарием «приятный свет»; «0:41-0:47 — Лев» — маркер с 0:41 до 0:47. Имя и комментарий делятся по первому « — » или « -- », а не по простому « - ». Моменты описания от AI («0:00–0:14 Улица.») становятся белыми маркерами и остаются в описании. Повторный запуск в любую сторону не добавляет ничего дважды.

batch-action-tag-commented = Тег видео с комментарием
batch-action-tag-commented-hint = Ставит тег «{ $tag }» каждому отмеченному видео с вашим комментарием (описания от AI не считаются) и снимает его с видео без комментария. Файлы, у которых тег меняется, переименовываются.
batch-action-tag-commented-hint-off = Ставит тег для видео с комментарием каждому отмеченному видео с вашим комментарием и снимает его с видео без комментария. Сейчас этот тег выключен в настройках.
batch-action-fix-tags = Упорядочить теги по приоритету
batch-action-fix-tags-hint = Расставляет теги в имени каждого отмеченного файла в порядке панели тегов: чем выше тег в панели, тем раньше он в имени. Теги, которых папка ещё не знает, идут первыми, как в панели тегов. Файлы, у которых порядок меняется, переименовываются.

batch-action-respace-tags = Применить пробелы после тегов
batch-action-respace-tags-hint-space = Переименовывает каждый отмеченный файл так, чтобы после каждого тега стоял пробел, как задано в настройках: Food. Goat. clip.mp4.
batch-action-respace-tags-hint-no-space = Переименовывает каждый отмеченный файл так, чтобы после тегов не было пробелов, как задано в настройках: Food.Goat.clip.mp4.
batch-action-respace-tags-status-space = Пробел после каждого тега
batch-action-respace-tags-status-no-space = Без пробелов после тегов
batch-action-export-markers = Выгрузить маркеры в текст
batch-action-export-markers-hint = Записывает маркеры каждого отмеченного файла в текстовый файл рядом с ним, clip.markers.txt: по строке на маркер, по порядку времени, например «0:41–0:47 [red] — Лев идёт — слева направо». Цвет, кроме зелёного, стоит в скобках; комментарий идёт после имени. «Маркеры ⇄ комментарий» читает такие строки обратно как маркеры. У файла без маркеров текстового файла не будет, а текст от прошлого запуска заменяется.
batch-export-markers-cannot-hold = Этот файл не может хранить маркеры
batch-markers-damaged = Файл повреждён (загрузка или копирование не закончились?)
batch-markers-in-use = Файл только для чтения или занят (открыт в Premiere?)
batch-export-markers-shared-name-reason = делит { $file } с другим клипом с тем же именем
batch-action-reload-files = Сбросить кэш и перечитать
batch-action-reload-files-hint = Заново читает комментарий и точки входа и выхода каждого отмеченного файла из самого файла и заменяет то, что папка о нём запомнила. Нужно, если файлы менялись в другой программе. Файлы, у которых запомненное отсутствовало или устарело, считаются изменёнными.

batch-action-describe-ai = Описать с помощью AI
batch-action-describe-ai-run = Описать { $videos } · около { $dollars }
batch-action-describe-ai-estimating = Оценка… { $known } / { $total }
batch-action-describe-ai-none = Нет видео для описания.
batch-action-describe-ai-hint = { batch-runs-in-background }. Отмена сохраняет уже описанные видео; повторный запуск пропускает их.
batch-action-describe-ai-no-subtitles = Без субтитров (описана только картинка): { $videos }.
batch-action-describe-ai-redo = Переописать видео, у которых уже есть описание от AI
batch-action-describe-ai-hint-panel = Описывает происходящее в каждом отмеченном видео с привязкой ко времени: краткое содержание и отрезки по времени добавляются в описание от AI в его комментарии; ваш собственный текст сохраняется. Кадры и субтитры отправляются в { $provider } — компанию выбранной модели.
batch-ai-change = Изменить
batch-ai-tag-suggestions-off = Выключены
batch-ai-tag-suggestions-no-tags = Включены, но у этой папки пока нет тегов
batch-ai-tag-suggestions-on = { $tags ->
    [one] Из { $tags } тега папки
    [few] Из { $tags } тегов папки
   *[many] Из { $tags } тегов папки
}
batch-ai-key-missing = Укажите ключ API { $provider } в настройках
batch-ai-key-unavailable = Не удалось открыть системное хранилище паролей: оно может быть заблокировано или отсутствовать (например, GNOME Keyring или KWallet).
## AI description language names: the Settings picker and { $language } above.

ai-language-same-as-subtitles = Как в субтитрах
ai-language-english = Английский
ai-language-russian = Русский
ai-language-ukrainian = Украинский
ai-language-german = Немецкий
ai-language-spanish = Испанский
ai-language-french = Французский
batch-videos-count = { $n ->
    [one] { $n } видео
    [few] { $n } видео
   *[many] { $n } видео
}
batch-minutes = { $n } мин
batch-ai-minutes-under = < 1 мин
batch-ai-duration-under-minute = меньше минуты
batch-ai-duration-hours = { $h } ч
batch-ai-duration-hours-minutes = { $h } ч { $m } мин
batch-ai-dollars-under = меньше $0.01
batch-ai-skip-described = уже описано
batch-ai-skip-too-long = длиннее 30 мин
batch-ai-skip-unreadable = не читается
batch-ai-skipped = Пропущено: { $parts }.
batch-ai-progress-frame = кадр { $done } из { $total }
batch-ai-progress-waiting = ожидание ответа { $provider }
batch-ai-progress-saving = сохранение
batch-ai-pause-marker = Пауза
batch-ai-progress-retry-rate-limit = повтор через { $seconds } с (лимит запросов)
batch-ai-progress-retry-temporary = повтор через { $seconds } с (временный сбой)
batch-ai-stop-no-key = Остановлено: нет ключа API { $provider }. Укажите его в настройках.
batch-ai-fail-no-key = Нет ключа API
batch-ai-fail-unreadable = Видео не удалось прочитать
batch-ai-fail-too-long = Видео слишком длинное для AI (больше 30 мин)
batch-ai-fail-not-saved = Не удалось сохранить описание
batch-ai-describe-file-kept = Оставлен как был: эта версия frename не может его прочитать
batch-ai-describe-file-failed = Не записан: не удалось сохранить файл
batch-ai-fail-key-rejected = { $provider } отклонил ключ
batch-ai-fail-no-credit = На счёте { $provider } закончились деньги
batch-ai-fail-network = Ошибка сети
batch-ai-fail-timeout = Ответ не пришёл вовремя
batch-ai-fail-bad-answer = Ответ не удалось прочитать
batch-ai-fail-cancelled = Отменено
batch-ai-fail-instructions-too-long = Заметки слишком длинные: { $chars } символов, можно не больше { $max }
batch-ai-fail-blank = Видео пустое (один сплошной цвет, без субтитров): описывать нечего
batch-ai-fail-sexual = В видео сексуальный контент
batch-ai-fail-refused = AI отказался описывать это видео по своим правилам использования
batch-ai-fail-blocked = Система безопасности провайдера AI заблокировала это видео
batch-ai-stop-key-rejected = Остановлено: { $provider } отклонил ключ. Проверьте его в настройках.
batch-ai-stop-no-credit = Остановлено: на счёте { $provider } закончились деньги.
batch-ai-stop-limit = Остановлено: { $message }
batch-ai-stop-offline = Остановлено: нет соединения с { $provider }. Запустите ещё раз, чтобы описать оставшиеся.

batch-action-generate-subtitles = Распознать субтитры
batch-action-generate-subtitles-install-ffmpeg = чтобы читать .mkv, .m2ts, .avi …, установите ffmpeg с ffmpeg.org, добавьте его в PATH и перезапустите frename
batch-action-generate-subtitles-replace = Заменить имеющиеся субтитры
batch-action-generate-subtitles-replace-hint = Распознаёт заново; стоимость как показано.
batch-action-generate-subtitles-srt = Субтитры SRT (clip.srt)
batch-action-generate-subtitles-premiere = Транскрипт для Premiere Pro (clip.premiere.json)
batch-action-generate-subtitles-premiere-hint = В Premiere Pro: панель «Текст» → «Транскрипция» → «Импортировать статическую транскрипцию».
batch-action-generate-subtitles-privacy = Аудио этих видео отправляется в Soniox и затем удаляется там.
batch-action-generate-subtitles-duration-hint = Занимает несколько минут на час аудио. { batch-runs-in-background }. Закрытие frename останавливает распознавание; готовые субтитры сохраняются.
batch-action-generate-subtitles-hint = Распознаёт речь каждого отмеченного видео через Soniox и сохраняет результат рядом с ним: субтитры (clip.srt), где их показывает frename, и/или транскрипт для Premiere Pro.
batch-subtitles-transcribe = Распознать
batch-subtitles-transcribe-count = Распознать { $videos }
batch-subtitles-build-free = Собрать { $count } (бесплатно)
batch-subtitles-nothing = Нечего распознавать
batch-subtitles-estimating = Оценка…
batch-subtitles-key-missing = Укажите ключ API Soniox в настройках
batch-subtitles-key-rejected = Soniox отклонил ключ
batch-subtitles-cost-unknown = стоимость неизвестна
batch-subtitles-typical-price = { $usd } (обычная цена)
batch-subtitles-unknown-length = + { $n } неизвестной длины
batch-subtitles-plan-line = { $videos } на распознавание, { $duration } аудио{ $unknown } · { $cost }
batch-subtitles-already = { $n ->
    [one] { $n } уже с субтитрами
    [few] { $n } уже с субтитрами
   *[many] { $n } уже с субтитрами
}
batch-subtitles-rebuilt-free = { $n } собрано бесплатно из сохранённой расшифровки
batch-subtitles-no-speech-before = { $n } в прошлый раз без речи
batch-subtitles-no-audio = { $n ->
    [one] { $n } без звука
    [few] { $n } без звука
   *[many] { $n } без звука
}
batch-subtitles-shared-name = { $n ->
    [one] { $n } делит имя субтитров с другим видео
    [few] { $n } делят имя субтитров с другим видео
   *[many] { $n } делят имя субтитров с другим видео
}
batch-subtitles-unreadable = { $n } не читается ({ $how_to })
batch-subtitles-shared-name-reason = делит имя субтитров с другим видео
batch-name-too-long-reason = сохранил прежнее имя: имена его сохранённых кадров, субтитров или расшифровки стали бы слишком длинными
batch-not-saved-reason = Не сохранено: новое имя слишком длинное или уже занято другим файлом, либо этот файл только для чтения или занят
batch-comment-not-in-video-reason = Видео или его .comment.txt только для чтения или заняты (открыто в Premiere?)
batch-comment-not-written-reason = Не удалось записать комментарий: слишком длинное имя .comment.txt, либо файл или его папка только для чтения или заняты
batch-points-not-in-video-reason = Видео или его .comment.txt только для чтения или заняты, либо видео не может хранить эти точки (поставьте точку выхода после точки входа)
batch-subtitles-unsupported-reason = формат аудио не поддерживается
batch-subtitles-progress-transcribing = распознавание…
batch-subtitles-progress-extracting = извлечение звука { $percent } %
batch-subtitles-progress-extracting-unknown = извлечение звука
batch-subtitles-progress-uploading = загрузка { $percent } %
batch-subtitles-progress-uploading-unknown = загрузка
batch-subtitles-progress-transcribing-left = распознавание… осталось около { $time }
batch-subtitles-progress-saving = сохранение
batch-subtitles-reason-already = уже были субтитры
batch-subtitles-reason-no-audio = нет звука
batch-subtitles-reason-no-speech = нет речи
batch-subtitles-reason-soniox = Soniox: { $message }
batch-subtitles-reason-unreachable = не удалось связаться с Soniox
batch-subtitles-stop-key-rejected = Остановлено: Soniox отклонил ключ. Проверьте его в настройках → Субтитры.
batch-subtitles-stop-balance-empty = Остановлено: баланс Soniox пуст. Пополните его на console.soniox.com.
batch-subtitles-stop-budget-used = Остановлено: месячный бюджет Soniox исчерпан. Увеличьте его на console.soniox.com.
batch-subtitles-stop-other = Остановлено: Soniox отказался продолжать ({ $error_type }).
batch-subtitles-stop-unreachable = Остановлено: не удалось связаться с Soniox. Проверьте подключение к интернету.
batch-subtitles-report-spend = Soniox: как минимум { $duration } · { $usd }
batch-subtitles-report-failed-deletes = { $n ->
    [one] { $n } загрузку
    [few] { $n } загрузки
   *[many] { $n } загрузок
} не удалось удалить в Soniox (подробности в журнале)
batch-subtitles-languages-need-key = Сохраните ключ Soniox, чтобы выбирать из всех его языков.
batch-subtitles-languages-rejected = Soniox отклонил ключ.
batch-subtitles-languages-failed = Не удалось получить список языков от Soniox.
batch-subtitles-count = { $n ->
    [one] { $n } субтитр
    [few] { $n } субтитра
   *[many] { $n } субтитров
}
batch-subtitles-duration-seconds = { $s } с
batch-subtitles-usd-under = меньше $0.01
batch-subtitles-usd-about = примерно ${ $amount }

## File list
folder-has-subtitles = Есть субтитры
folder-closed-by-job = Закрыт, пока его меняет пакетное действие
folder-filter-tip = Показать только…

folder-search-placeholder = Найти файл или комментарий
folder-search-comments-loading = Ищем в комментариях… осталось { $n }
folder-search-clear = Очистить
folder-all = Все
folder-invert = Обратить
folder-checked = Отмечено: { $count }
folder-outcome-changed = Изменено
folder-outcome-unchanged = Нечего менять
folder-outcome-failed = Ошибка, подробности в журнале
folder-rename-error-empty = Имя пустое
folder-rename-error-bad-character = Нельзя: \ / : * ? " < > |
folder-rename-error-trailing = Не может кончаться точкой или пробелом
folder-rename-error-exists = Файл с таким именем уже есть
folder-markers-not-saved = Маркеры не сохранены: файл доступен только для чтения или занят (закройте его в Premiere, затем откройте файл и снова закройте)
drag-out-not-saved = Не перетащено: файл не сохранён (только чтение или открыт в Premiere)
folder-opening = Открываем папку…
folder-empty-title = В этой папке нет видео
folder-empty-line = frename показывает MP4, MOV, MKV и другие видеофайлы.
folder-open-another = Открыть другую папку…
folder-no-match = Нет подходящих файлов
folder-show-all = Показать все
folder-locked = Отметки заблокированы, пока выполняется «{ $action }»
folder-checked-hidden = Отмечено: { $count } · скрыто: { $hidden }
folder-checked-hidden-tip = { $hidden ->
    [one] { $hidden } отмеченный файл скрыт поиском или фильтром; действие применится и к нему
    [few] { $hidden } отмеченных файла скрыты поиском или фильтром; действие применится и к ним
   *[many] { $hidden } отмеченных файлов скрыты поиском или фильтром; действие применится и к ним
}
folder-outcome-working = В работе
folder-outcome-not-reached = Не обработан
folder-window-empty-title = Откройте папку с клипами
folder-window-empty-line = Или перетащите папку в окно. Правый клик по кнопке открывает один файл.
folder-window-open = Открыть папку…

## Недавние папки (стрелка рядом с кнопкой «Открыть папку» и пустой экран)

recent-folders-tip = Недавние папки
recent-folders-title = Недавние папки
recent-folders-none = Пока нет открытых папок
recent-folders-not-found = Не найдена
recent-folders-remove-tip = Убрать из списка
recent-folders-clear = Очистить список
recent-folders-remove = Убрать
recent-folders-keep = Оставить
recent-folders-missing-line = Не найдена. Убрать?
recent-folders-just-now = Только что
recent-folders-minutes = { $count } мин назад
recent-folders-hours = { $count } ч назад
recent-folders-days = { $count ->
    [one] { $count } день назад
    [few] { $count } дня назад
   *[many] { $count } дней назад
}
recent-folders-weeks = { $count ->
    [one] { $count } неделю назад
    [few] { $count } недели назад
   *[many] { $count } недель назад
}
recent-folders-months = { $count ->
    [one] { $count } месяц назад
    [few] { $count } месяца назад
   *[many] { $count } месяцев назад
}
recent-folders-years = { $count ->
    [one] { $count } год назад
    [few] { $count } года назад
   *[many] { $count } лет назад
}

## File menu (right-click on a file, or F11 / Shift+F11 / Ctrl+F11)

file-menu-show-in-explorer = Показать в проводнике
file-menu-show-in-file-manager = Показать в файловом менеджере
file-menu-copy-path = Копировать полный путь
file-menu-copy-name = Копировать имя файла
file-menu-copied = Скопировано
file-menu-not-copied = Не скопировано: буфер обмена недоступен
file-menu-not-shown = Не удалось открыть файловый менеджер

## Title bar

title-bar-minimize = Свернуть
title-bar-maximize = Развернуть
title-bar-restore = Восстановить
title-bar-close = Закрыть

## Controls bar under the file list

folder-controls-filter-untagged = Без тегов
folder-controls-filter-subtitles = С субтитрами
folder-controls-filter-comments = С комментарием
folder-controls-filter-markers = С маркерами
folder-controls-scroll = Показать открытый файл в списке
folder-controls-open = Открыть папку
folder-controls-batch = Пакетные действия с отмеченными файлами
folder-controls-batch-back = Назад к открытому файлу
app-bar-single = Один файл
app-bar-batch = Пакет
folder-controls-update-available = Доступно обновление: { $version }
folder-controls-whats-new = Что нового в { $version }
folder-controls-previous = Предыдущий файл
folder-controls-next = Следующий файл
folder-controls-open-file = Правый клик: открыть один файл

## Video

video-controls-back = Назад на 10 с
video-controls-play = Воспроизвести
video-controls-pause = Пауза
video-controls-forward = Вперёд на 10 с
video-controls-frame-back = На кадр назад
video-controls-frame-forward = На кадр вперёд
video-controls-set-in = Поставить точку входа
video-controls-set-out = Поставить точку выхода
video-controls-screenshot = Сохранить этот кадр
video-controls-add-marker = Добавить маркер
video-controls-add-marker-hold = Удерживайте для диапазона; нажмите ещё раз, чтобы назвать
video-controls-cannot-hold-markers = Этот файл не может хранить маркеры
video-controls-add-a-name = Добавить имя
video-controls-rotate-left = Повернуть влево
video-controls-rotate-right = Повернуть вправо
video-controls-more = Ещё
media-viewer-loading-slow = Ждём файл… (файл из облака может загружаться долго)
media-viewer-cannot-play = Этот клип не воспроизводится
media-viewer-no-picture = В этом файле нет видеоизображения
video-timecode-copied = Таймкод скопирован: { $time }
video-timecode-unreadable = «{ $text }» — не время в этом клипе
video-controls-volume-scroll = Громкость — прокрутите, чтобы изменить
rotate-cannot = Нельзя повернуть: { $reason }
rotate-reason-missing = файла больше нет на месте
rotate-flag-right = 90° вправо
rotate-flag-left = 90° влево
rotate-flag-half = 180°
rotate-flag-none = нет
rotate-now = Поворот: { $flag }
rotate-turned = Повёрнуто на { $turn } · теперь поворот: { $flag }
rotate-failed = Не повёрнуто: { $reason }
undo-name-taken = Не изменено: файл с именем { $name } уже есть
undo-name-too-long = Не изменено: имена сохранённых кадров, субтитров или расшифровки клипа стали бы слишком длинными
undo-file-in-use = Не изменено: файл только для чтения или занят
undo-tags-not-saved = Не изменено: { $why }
undo-file-gone = Не изменено: файла { $name } больше нет в папке
undo-back-on-clip = Снова на этом ролике (переход отменён). Ещё раз Ctrl+Z — отмена его последнего изменения.
redo-on-clip = Снова на этом ролике (переход повторён).
rotate-reason-in-use = файл только для чтения или занят
rotate-reason-format = в этом формате нет флага поворота
rotate-reason-damaged = файл повреждён
rotate-reason-no-video = в файле нет видеодорожки
rotate-reason-matrix = у видео необычная матрица отображения
batch-action-rotate = Повернуть видео
batch-action-rotate-hint = Меняет флаг поворота каждого отмеченного файла MP4 и MOV; изображение не перекодируется, комментарии, точки входа и выхода и маркеры остаются. Ожидается, что Premiere Pro покажет клип повёрнутым при импорте. В других форматах флага поворота нет, для них действие не выполнится. Повторный запуск поворачивает файлы ещё раз; «Сбросить» убирает любой поворот, в том числе записанный телефоном, так что портретный клип с телефона будет лежать на боку.
batch-action-rotate-right = На 90° вправо (по часовой стрелке)
batch-action-rotate-left = На 90° влево (против часовой стрелки)
batch-action-rotate-half = На 180°
batch-action-rotate-reset = Сбросить: без поворота (0°)
media-viewer-video-subtitle-list = Список субтитров
media-viewer-video-marker-list = Список маркеров
media-viewer-video-markers-hint = Shift+F1 / Shift+F3 — переход между маркерами; Shift+перетаскивание — привязка
media-viewer-video-tab-markers = Маркеры
media-viewer-video-fullscreen = Во весь экран
media-viewer-video-close-list = Закрыть список
side-search-tip = Поиск
side-search-placeholder-subtitles = Найти в субтитрах
side-search-placeholder-markers = Найти в маркерах
side-search-clear = Очистить
side-search-next = Следующее совпадение
side-search-previous = Предыдущее совпадение
side-search-count = { $shown } из { $total }
side-search-nothing = Ничего не найдено по запросу «{ $query }»
side-search-nothing-clear = Очистить поиск
media-viewer-video-subtitle-file-unreadable = Не удалось прочитать этот файл
media-viewer-video-resumed = Продолжено с { $time } · Home: с начала

## Markers list
markers-in-out = Точки входа и выхода

markers-empty = Маркеров пока нет
markers-add = Добавить маркер
markers-ai-hint = Маркер AI: заменяется при повторном описании этого клипа
markers-keep-color = Оставить цвет
markers-done = Готово
markers-delete = Удалить маркер
markers-cannot-hold-hint = Premiere читает маркеры из файлов MP4 и MOV. Во фрагментированный MOV frename их сохранить не может.
markers-color-green = Зелёный
markers-color-red = Красный
markers-color-orange = Оранжевый
markers-color-yellow = Жёлтый
markers-color-white = Белый
markers-color-blue = Синий
markers-color-cyan = Голубой
markers-color-lavender = Лавандовый
markers-color-magenta = Пурпурный
markers-color-other = Другой цвет
markers-read-only = только чтение
markers-name-placeholder = Имя
markers-ai-describe = Описать с помощью AI: назвать маркер и добавить, что происходит
markers-ai-stop = Остановить описание
markers-ai-describe-unnamed = { $count ->
    [one] Описать { $count } безымянный
    [few] Описать { $count } безымянных
   *[many] Описать { $count } безымянных
}
markers-ai-describe-unnamed-hint = Дать имя и описание с помощью AI каждому маркеру без имени, по несколько за раз. Один запрос на маркер; имя, которое вы впишете за это время, сохранится.
markers-ai-price-about = около { $dollars }
markers-ai-describe-unnamed-cost = Один запрос на маркер: { $each } за маркер, { $total } за все.
markers-ai-confirm = { $count ->
    [one] Описать { $count } маркер? По запросу на каждый: { $total } всего.
    [few] Описать { $count } маркера? По запросу на каждый: { $total } всего.
   *[many] Описать { $count } маркеров? По запросу на каждый: { $total } всего.
}
markers-ai-confirm-unpriced = { $count ->
    [one] Описать { $count } маркер? По платному запросу на каждый.
    [few] Описать { $count } маркера? По платному запросу на каждый.
   *[many] Описать { $count } маркеров? По платному запросу на каждый.
}
markers-ai-confirm-yes = Описать
markers-ai-confirm-no = Отмена
markers-ai-waiting = Ждёт очереди…
markers-ai-run = Идёт: { $describing } · ждут: { $waiting }
markers-ai-run-last = Идёт: { $describing }
markers-ai-stop-all = Остановить
markers-ai-describing = Описываю…
markers-ai-done = Маркер описан
markers-ai-nothing-new = У маркера уже есть это описание
markers-no-marker-notice = Здесь нет маркера
markers-ai-no-key = Нет ключа API { $provider }: задайте его в настройках
markers-ai-failed = Не описано: { $reason }
markers-ai-failed-unknown = что-то пошло не так
markers-read-only-notice = Этот маркер только для чтения
markers-ai-gone = Маркера больше нет: описание не добавлено
markers-ai-stopping-for-batch = Сначала останавливаю описание маркеров… Это обычно занимает несколько секунд.
folder-not-saved-marker-ai = Не сохранено: описание маркера ещё читало клип. Попробуйте ещё раз через минуту.

## File workspace

file-workspace-search-placeholder = Найти тег — или просто печатайте
file-workspace-search-clear = Очистить
file-workspace-comment-placeholder = Комментарий...
file-workspace-comment-collapse = Назад к тегам
file-workspace-comment-expand = Развернуть комментарий

## Tag grid

tag-grid-star = Звезда: держать наверху
tag-grid-unstar = Убрать звезду
tag-grid-save = Добавить в теги папки
tag-grid-delete = Удалить «{ $tag }» из тегов папки
tag-grid-create = Создать «{ $tag }»
tag-grid-dot-not-allowed = В теге нельзя: «.»
tag-grid-in-out-not-allowed = Нельзя как тег: точка входа/выхода
tag-not-usable = Тег «{ $tag }» не может быть в имени файла. Удалите его и создайте тег с другим именем.
tags-not-saved = Теги не сохранены: { $why }. Это изменение не сохранится.
ai-notes-not-saved = Заметки для AI не сохранены: { $why }. Это изменение не сохранится.
# The $why of tags-not-saved, ai-notes-not-saved and undo-tags-not-saved.
tag-file-not-writable = папка или её файл .frename только для чтения или заняты
tag-file-has-a-mistake = в файле .frename этой папки опечатка, и его не удаётся прочитать
tag-grid-no-file = Откройте клип, чтобы ставить теги
tag-grid-no-tags = Тегов пока нет
tag-grid-no-tags-hint = Наберите название и нажмите Enter, чтобы создать первый.
tag-grid-group-unsaved = Нет в тегах папки
tag-grid-group-folder = Теги папки
tag-grid-more = ещё { $count }

## Order strip

sync-panel-locked = Перестановка ниже меняет порядок папки
sync-panel-unlocked = Перестановка ниже меняет только этот клип
sync-panel-unlock = Открепить
sync-panel-lock = Закрепить
sync-panel-differs = Порядок не как в папке
sync-panel-use-for-folder = Сделать порядком папки
sync-panel-sort-like-folder = Упорядочить как в папке

## File name card

file-name-panel-no-tags = У клипа нет тегов
file-name-panel-untag = Снять тег
file-name-panel-clear-in = Убрать точку входа
file-name-panel-clear-out = Убрать точку выхода
file-name-panel-suggested-in-out = AI
file-name-panel-apply-suggested-in-out = Поставить вход и выход, которые предлагает AI (округлено до целых секунд)
file-name-panel-suggested-tags = Теги AI
file-name-panel-add-suggested-tag = Добавить тег «{ $tag }» (уверенность { $percent }%)
file-name-panel-add-suggested-tag-unsure = Добавить тег «{ $tag }»
file-name-panel-add-all-suggested-tags = Добавить все
file-name-panel-add-all-suggested-tags-tip = Добавить все теги, которые предлагает AI
file-name-panel-tag-ideas = Идеи: { $ideas }
file-name-panel-tag-ideas-tip = Теги, которые AI заметил, но которых нет у этой папки. Они не добавляются.
file-name-panel-saved = Все изменения сохранены
file-name-panel-saved-to-recovery = Сохранено для восстановления, применится, когда вы покинете клип

## Updates (Settings)

updates-check = Проверить обновления
updates-not-installed = Обновления работают только в установленной версии
updates-from-store = Обновления приходят из Microsoft Store
updates-from-releases = Новые версии: скачайте их на странице релизов
updates-open-releases = Открыть страницу релизов
updates-checking = Проверка…
updates-downloading-named = Загрузка { $version }… { $percent }%
updates-downloading = Загрузка… { $percent }%
updates-restarting = Перезапуск…
updates-check-failed = Не удалось проверить обновления: { $reason }
updates-update-failed = Не удалось обновить: { $reason }
updates-close-other-window = Сначала закройте другое окно frename
updates-reason-github = GitHub не отвечает, попробуйте позже
updates-reason-no-connection = нет соединения
updates-reason-read-only = папка доступна только для чтения
updates-reason-not-installed = обновления работают в установленной версии
updates-reason-download-stopped = загрузка неожиданно прервалась
updates-version-available = Доступна версия { $version }
updates-up-to-date = frename обновлён до последней версии
updates-update-and-restart = Обновить и перезапустить
updates-wait-for-batch = Подождите завершения пакетного действия
updates-current-version = frename { $version }
updates-check-on-start = Проверять обновления при запуске frename
updates-notes-show = Заметки о версиях
updates-notes-hide = Скрыть заметки о версиях
updates-notes-all-releases = Все релизы на GitHub
updates-notes-history = Все версии, сначала новые
updates-notes-update = Что даёт версия { $version }
updates-notes-whats-new = Что нового в { $version }
updates-notes-loading = Загружаются заметки о версии…
updates-notes-unavailable = Не удалось загрузить заметки о новой версии.
updates-notes-more = Показать ещё

recovery-restored = frename закрылся неожиданно. Несохранённая работа над { $clip } восстановлена ({ $what }).
recovery-kept = frename закрылся неожиданно. Несохранённая работа над { $clip } ({ $what }) не применена: { $why }. Читаемая копия, чтобы набрать заново, лежит в { $folder }.
recovery-unreadable = frename закрылся неожиданно, а файл восстановления не удалось прочитать. Он сохранён в { $folder }.
recovery-why-gone = ролика нет или он переименован
recovery-why-changed = ролик изменился после ваших правок
recovery-why-not-written = файл с таким именем уже есть, либо ролик только для чтения или занят
recovery-tags = { $count ->
    [one] { $count } тег
    [few] { $count } тега
   *[many] { $count } тегов
}
recovery-markers = { $count ->
    [one] { $count } маркер
    [few] { $count } маркера
   *[many] { $count } маркеров
}
recovery-comment = комментарий
recovery-in-out = точки входа и выхода
recovery-edits = правки
folder-frame-saved = Кадр сохранён
folder-frame-not-saved = Кадр не сохранён: слишком длинное имя файла или папка только для чтения
folder-frame-not-taken = Кадр не снят: изображения ещё нет. Попробуйте ещё раз через секунду.
folder-not-saved = Не сохранено: файл с таким именем уже есть, либо он только для чтения или занят
folder-not-saved-name-too-long = { $name } сохранил прежнее имя: с новым именем имена его сохранённых кадров, субтитров или расшифровки стали бы слишком длинными, и они остались бы под старым. Используйте меньше тегов или более короткие, либо более короткое имя.
folder-clip-gone = { $name } больше нет на месте: другая программа переименовала, переместила или удалила его, поэтому в него ничего не сохранено. Если его переименовали, откройте папку заново, найдите его и внесите изменение там.
folder-comment-not-saved = Комментарий к { $name } не сохранён: не удалось записать его файл .comment.txt (слишком длинное имя файла или папка только для чтения). Сократите длинное имя и напишите комментарий заново.
folder-comment-or-points-not-saved = Новый комментарий или точки входа и выхода для { $name } не сохранены: не удалось записать файл, где они хранятся (он или его папка только для чтения, или он открыт в другой программе). Исправьте это и повторите изменение.
markers-deleted-notice = Маркер удалён
markers-not-saved-notice = Маркеры не сохранены: файл только для чтения или занят
markers-comment-not-saved-notice = Маркеры не сохранены: файл комментария только для чтения или занят
markers-copy = Копировать
markers-copy-tip = Скопировать маркеры текстом, по строке на маркер
markers-export = Экспорт…
markers-export-tip = Сохранить маркеры в текстовый файл
markers-export-file-type = Текст
markers-exported = Маркеры сохранены: { $name }
markers-not-exported = Маркеры не сохранены: файл не удалось записать

batch-option-notes = Заметки для AI
batch-ai-notes-info = Ваши заметки о съёмке в этой папке. Они отправляются с каждым запросом к AI здесь: описания, подсказки тегов и описания маркеров. Хранятся в файле .frename папки.
batch-ai-notes-placeholder = например: Мужчина, который встречается чаще всего, — Евгений. Отмечай рекламные щиты. Предлагай тег чай, когда видишь чай.
batch-ai-notes-hint = Отправляются { $provider } вместе с кадрами. Имена берутся только из этих заметок; frename не распознаёт лица. Уже описанные видео пропускаются: включите «Повторить», чтобы описать их заново с новыми заметками.
batch-ai-notes-too-long = В заметках { $chars } симв., предел — { $max }. Сократите их, чтобы запустить.
batch-ai-notes-too-long-reason = Заметки для AI слишком длинные
batch-option-notes-once = Дополнительная строка для этого запуска
batch-ai-notes-once-placeholder = например: В этом клипе женщина в красном — Аня
file-workspace-ai-notes-on = Заметки включены
file-workspace-ai-notes-tip = Заметки для AI идут с каждым запросом к AI в этой папке. Меняются в «{ batch-action-describe-ai }» (пакетные действия): { $notes }
batch-ai-notes-no-subtitles = Похоже, заметки о том, что говорится, а у { $videos } нет субтитров: сначала создайте их (Создать субтитры), чтобы AI видел слова.
