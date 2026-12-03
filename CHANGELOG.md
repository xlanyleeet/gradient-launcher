# Changelog

Усі помітні зміни в **Gradient Native** документуються в цьому файлі.

## [0.6.0] - 2026-12-03

### Added
- **Командна палітра (`Cmd+K` / `Ctrl+K`) + швидкий вхід за IP з буфера обміну**: миттєвий пошук профілів, світів/серверів, авторозпізнавання адреси сервера з буфера обміну («Вставити й підключитись») та пряме підключення через новий метод `join_server_address`.
- **Швидкий вхід на сервер із Каталогу**: кнопка «Приєднатися» у списку серверів та на сторінці сервера Modrinth із вибором профілю у SwiftUI і WinUI.
- **Покращені логи та швидкі дії Crash Doctor**: пошук по тексту, фільтрація за рівнями (`INFO` / `WARN` / `ERROR`), автопрокрутка, очищення логів (`clear_logs`), підказка винного мода (`mod_hint`) та швидке збільшення RAM або перехід/вимкнення мода з діагнозу.
- **Розширені пер-профільні налаштування**: зміна версії Minecraft, завантажувача (`Vanilla` / `Fabric` / `Forge` / `NeoForge` / `Quilt`) і версії завантажувача, власні JVM-аргументи, роздільна здатність вікна та повноекранний режим на профіль.
- **Нативні інтеграції ОС**: меню-бар `MenuBarExtra` і системні сповіщення (`UserNotifications`) на macOS, а також швидкий запуск профілів із системного трея та Windows-сповіщення (`NIF_INFO`) у WinUI.

### Fixed
- **Кореляція RPC (`req_id`)**: перенесено ID кореляції JSON-RPC з поля `id` на `req_id` у `gradient-core`, `CoreClient.swift` та `CoreClient.cs`, що усунуло помилку `invalid type: integer \`N\`, expected a string` при передачі ID профілів; додано таймаут запитів у SwiftUI та прибрано fallback-доставку відповідей не за тим `req_id`.
- **macOS UI та локалізація**: прибрано накладання кнопок вікна на сайдбар і `<` на заголовок «Каталог», прибрано `Hide Sidebar` та переповнення тулбара (`>>`), виправлено нескінченний спіннер при помилці вкладок, неблокуюче завантаження обкладинки (`cover`), відображення назви профілю без дублювання статусу у вкладці «Завантаження», очищення `status`-банера і системні локалізації `uk`/`en` в `Info.plist`.

## [0.5.1] - 2026-11-28

### Performance
- **Швидший старт SQLite ([db.rs](core/packages/app-lib/src/state/db.rs))**: прибрано подвійне синхронне очищення `stale_data_cleanup` з блокуванням `BEGIN IMMEDIATE` під час старту — очищення тепер виконується асинхронно у фоні після запуску, а для WAL-режиму увімкнено `synchronous = NORMAL`, `temp_store = MEMORY` та `cache_size = -16000`.
- **Оптимізація release-білду ([Cargo.toml](core/Cargo.toml))**: додано `[profile.release.package.gradient-core]` і `[profile.release.package.theseus]` з `opt-level = 3` (зі збереженням `lto = "thin"` та `strip = true`).

### Added & Changed
- **Кеш пінгу серверів і кнопка «Оновити»**: у WinUI ([MainWindow.Servers.cs](winui/MainWindow.Servers.cs)) і SwiftUI ([ProfileServersView.swift](swiftui/Sources/Gradient/ProfileServersView.swift)) додано кеш статусу серверів із TTL 45 с, скасування застарілих запитів при перемиканні профілів/закритті та кнопку «Оновити» для примусового перепінгу.
- **Швидкий Offline Mode**:
  - Додано метод `network_status` у `gradient-core` із кешованою швидкою перевіркою підключення (1.2 с таймаут, 15 с TTL).
  - У WinUI та SwiftUI з’явився індикатор «Офлайн» у верхній панелі за відсутності мережі.
  - Завантаження онлайн-аватара (`skin.rs`), перевірка оновлень (`updates.rs`) і синхронізація скіна перед запуском гри (`run.rs`) більше не зависають на довгих мережевих таймаутах — локальні профілі запускаються миттєво.

## [0.5.0] - 2026-11-28

### Added
- **Живий статус серверів**: асинхронний пінг серверів (`ping_server`) у вкладці «Сервери» з відображенням кількості гравців, пінгу, версії, MOTD та іконки сервера у WinUI і SwiftUI.
- **Crash Doctor і завантаження логів на mclo.gs**: автоматичний та ручний аналіз логів/звітів про збої (`analyze_crash`: `OutOfMemoryError`, несумісна Java, відсутні залежності, конфлікти Mixin, збої GPU/OpenGL) із швидким переходом до налаштувань та завантаженням логу на `mclo.gs` (`upload_log`) з автоматичним копіюванням посилання.
- **Drag & Drop у вікно лаунчера**: перетягування `.mrpack` для імпорту, `.jar`/`.zip` для додавання модів/ресурспаків/шейдерів/датапаків в активний профіль та `.png` для зміни скіна.
- **Бібліотека скінів і плащі (Capes)**: перегляд, перемикання і видалення збережених скінів (`skin_library`, `equip_skin`, `remove_skin`) та вибір плаща (`equip_cape`) у WinUI і SwiftUI.
- **Живий індикатор RAM**: відображення поточного споживання оперативної пам’яті запущеного процесу Minecraft у шапці профілю (`process_memory`).
- **Повноцінний Markdown на macOS**: [ProjectDescription.swift](swiftui/Sources/Gradient/ProjectDescription.swift) тепер рендерить заголовки, блоки коду, цитати, списки, зображення та форматовані посилання.

### Security
- **Безпека токенів (`token_crypto`)**: видалено тихий fallback у plaintext при помилці DPAPI (Windows) або Keychain (macOS); помилки шифрування/дешифрування тепер явно повертаються як `Result`, ключі та розшифровані буфери затираються в пам’яті, тимчасові збої Keychain на macOS не кешуються, а сам Keychain переведено на сучасний `SecItemCopyMatching`/`SecItemAdd` із `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`.
- **Захист OAuth-логіну в логах і мережі**: приховано `code`, `verifier` та `session_id` з `#[tracing::instrument]` і `Debug`-виводу `MinecraftLoginFlow`; усі запити Microsoft/Xbox/Mojang і `sessionserver.mojang.com` переведено на `REQWEST_CLIENT` із `.https_only(true)`.
- **Автентифікація локального `RpcServer`**: додано одноразовий криптографічний токен (`MODRINTH_INTERNAL_IPC_TOKEN`), перевірку першого рядка з таймаутом 10 с та обмеження довжини рядка `LinesCodec` (1 МіБ) у Rust-сервері та Java-обгортці `MinecraftLaunch`/`TheseusRpc`.
- **Перевірка завантаження Java (JRE)**: додано валідацію HTTPS-URL, перевірку `sha256_hash` архіву Zulu перед розпакуванням та перевірку безпечності кореневої директорії архіву перед видаленням/розпакуванням.
- **Імпорт, файли та діагностика**: додано валідацію `iconKey` проти Path Traversal при імпорті з MultiMC/PrismLauncher; усунено TOCTOU у `save_instance_file_as` через атомарний `NamedTempFile::persist`; додано редагування Bearer/JWT/OAuth токенів, `CURSEFORGE_API_KEY` та домашнього каталогу користувача в експорті діагностики.
- **Обмеження OAuth WebView**: на Windows (`WebView2`) та macOS (`WKWebView`) додано allowlist доменів Microsoft/Xbox OAuth, вимкнено DevTools, контекстне меню та спливаючі вікна, а тимчасові папки `GradientOAuth-*` очищаються з повторними спробами та при старті.

### Changed
- **Протокол IPC v2**: `gradient-core`, `CoreClient.cs` (WinUI) та `CoreClient.swift` (SwiftUI) переведено на мультиплексовані запити з кореляцією за `id`, паралельною обробкою в `tokio::spawn`, обмеженими каналами (`mpsc::channel`) та таймаутами на клієнтах.
- **CI/CD**: у `.github/workflows/native-build.yml` сервер міток часу Authenticode переведено на `https://timestamp.digicert.com`, усі GitHub Actions закріплено за повними commit SHA, а для релізних тегів без секретів підпису додано попередження.
- **Швидкий старт бібліотеки**: у WinUI та SwiftUI `library` тепер завантажується першою без очікування мережевих запитів акаунтів/аватарок Mojang і сканування `quick_play`, які виконуються паралельно у фоні.

### Fixed
- **Діагностика `gradient-core` при запущеній грі**: перехоплено `stderr` ядра у WinUI та SwiftUI (із збереженням у `core-stderr.log` на Windows) та додано зрозуміле повідомлення при блокуванні `gradient-native.lock` фоновим процесом гри.
- **Фонове приховування вікна WinUI під час активної гри або завантаження**: закриття вікна `Gradient.WinUI.exe` при активному процесі Minecraft або черзі встановлення тепер ховає вікно у фон (за аналогією з Modrinth App) і відновлює його при повторному відкритті, а після завершення роботи автоматично закриває застосунок.
- **Системний трей Windows**: додано іконку в системному треї (`TrayIcon.cs`) під час роботи у фоні з меню *«Відкрити Gradient»* та *«Вийти»*.
- **Явне сповіщення про повторний вхід у Microsoft**: при неможливості розшифрувати збережений токен (наприклад, після перенесення профілю на інший ПК) `Credentials.needs_reauth` позначає акаунт у WinUI та SwiftUI та показує банер із проханням увійти повторно.
- **Оновлення лаунчера (`updates.rs`)**: виправлено `strip_prefix` замість `trim_start_matches`, додано ліміт пагінації GitHub API (`MAX_PAGES = 5`) та обробку 403/429 rate limit.
- **macOS `suspendForUpdate`**: прибрано блокуючий `waitUntilExit()` з актора `CoreClient` на користь асинхронного очікування з таймаутом 15 с.

## [0.4.0] - 2026-11-26

### Added
- **Push-події замість polling**: стрімінг NDJSON-подій (`job`, `process`, `instance`, `log`) з `gradient-core`.
- **Discord Rich Presence**: додано `.large_image("launcher")` у `app-lib`.

### Fixed
- **Microsoft OAuth у WinUI**: адаптивний розмір `WebView2` і збільшені `ContentDialogMaxWidth` / `ContentDialogMaxHeight`.
