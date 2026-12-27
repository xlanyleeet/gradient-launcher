import AppKit
import SwiftUI
import UniformTypeIdentifiers

extension LauncherView {
    var visibleProfileTabs: [ProfileTab] {
        ProfileTab.allCases.filter {
            switch $0 {
            case .worlds: nativePreferences?.show_worlds_tab_in_instances != false
            case .files: nativePreferences?.show_files_tab_in_instances != false
            case .screenshots: nativePreferences?.show_screenshots_tab_in_instances != false
            default: true
            }
        }
    }


    var profileDetails: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                VStack(alignment: .leading, spacing: 14) {
                    Divider()
                    if let entry = profile {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(alignment: .top, spacing: 20) {
                                profileStatColumn(label: "MINECRAFT", value: entry.version)
                                profileStatColumn(label: tr("ЗАВАНТАЖУВАЧ"), value: formattedLoader(entry.loader))
                                profileStatColumn(label: tr("ЧАС ГРИ"), value: formattedPlaytime(entry.play_seconds))
                                profileStatColumn(label: tr("ОСТАННІЙ ЗАПУСК"), value: formattedRelativeDate(entry.last_played))
                                profileStatColumn(label: tr("РОЗМІР"), value: formattedBytes(profileSizeBytes))
                                if entry.running, let mib = processMemoryMiB {
                                    profileStatColumn(label: tr("ОЗП"), value: "\(mib) \(tr("МіБ"))")
                                }
                            }
                        }
                        .padding(.vertical, 2)
                        .task(id: entry.id) {
                            profileSizeBytes = nil
                            struct SizeReply: Decodable { let bytes: UInt64 }
                            if let reply = try? await core.call("profile_size", ["id": entry.id], as: SizeReply.self) {
                                profileSizeBytes = reply.bytes
                            }
                        }
                        .task(id: "\(entry.id)/\(entry.running)") {
                            processMemoryMiB = nil
                            guard entry.running else { return }
                            while !Task.isCancelled {
                                if let mem = try? await core.call("process_memory", ["id": entry.id], as: ProcessMemory.self) {
                                    processMemoryMiB = mem.used_mib
                                }
                                try? await Task.sleep(for: .seconds(3))
                            }
                        }
                    } else {
                        Text(tr("Виберіть профіль або імпортуйте модпак."))
                            .font(.callout)
                    }
                    statusDetails
                    Picker(tr("Деталі"), selection: $tab) {
                        ForEach(visibleProfileTabs, id: \.self) { item in
                            Text(tr(item.rawValue)).tag(item)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    tabContent
                        .animation(.easeOut(duration: 0.15), value: tab)
                }
                .padding(.horizontal, 30)
                .padding(.bottom, 30)
            }
        }
        .background(tint)
        .toolbar {
            backToolbar
            ToolbarItemGroup {
                Button(tr("Імпорт з лаунчера"), systemImage: "folder.badge.plus") { transfer = .importLauncher }
                    .labelStyle(.iconOnly)
                    .help(tr("Імпорт з лаунчера"))
                    .accessibilityLabel(Text(tr("Імпорт з лаунчера")))
                Button(tr("Оновити дані"), systemImage: "arrow.clockwise") {
                    coverKey = nil
                    loadedTab = nil
                    logProfile = nil
                    fileRefresh += 1
                    Task { await perform { try await refresh() } }
                }
                .labelStyle(.iconOnly)
                .help(tr("Оновити дані"))
                .accessibilityLabel(Text(tr("Оновити дані")))
            }
        }
    }


    func tabKey(_ profile: Profile, _ tab: ProfileTab) -> String {
        "\(profile.id)/\(profile.running)/\(profile.quarantined)/\(tab)/\(tab == .content && showPackContent)"
    }

    func formattedBytes(_ bytes: UInt64?) -> String {
        guard let bytes else { return "…" }
        return ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }

    @ViewBuilder var tabContent: some View {
        switch tab {
        case .log:
            if let profile {
                VStack(alignment: .leading, spacing: 8) {
                    Picker(tr("Джерело логу"), selection: $selectedLog) {
                        Text(tr("Живий лог")).tag(nil as ArchivedLog?)
                        ForEach(archivedLogs, id: \.self) { source in
                            Text(source.label).tag(Optional(source))
                        }
                    }
                    HStack(spacing: 8) {
                        Button(tr("Аналіз збою")) { analyzeCurrentLog(profile) }
                            .disabled(busy || log.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        Button(tr("Завантажити на mclo.gs")) { uploadCurrentLog(profile) }
                            .disabled(busy || log.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        Button(tr("Очистити логи")) {
                            confirmClearLogs = true
                        }
                        .disabled(busy || profile.running)
                    }
                }
                HStack(spacing: 10) {
                    TextField(tr("Пошук у лозі"), text: $logSearch)
                        .textFieldStyle(.roundedBorder)
                    Picker(tr("Рівень"), selection: $logLevel) {
                        Text(tr("Усі")).tag("all")
                        Text("INFO").tag("info")
                        Text("WARN").tag("warn")
                        Text("ERROR").tag("error")
                    }
                    .labelsHidden()
                    .frame(maxWidth: 120)
                    Toggle(tr("Автопрокрутка"), isOn: $logAutoScroll)
                        .toggleStyle(.checkbox)
                }
                if let uploadedLogURL {
                    HStack {
                        if SafeURL.isAllowedExternal(uploadedLogURL) {
                            Link(uploadedLogURL.absoluteString, destination: uploadedLogURL)
                        } else {
                            Text(uploadedLogURL.absoluteString)
                        }
                        Button(tr("Копіювати")) {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(uploadedLogURL.absoluteString, forType: .string)
                            showAppToast(tr("Посилання скопійовано."))
                        }
                        .buttonStyle(.link)
                    }
                }
                if let crashDiagnosis {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(crashDiagnosis.summary).font(.headline)
                        if !crashDiagnosis.details.isEmpty {
                            Text(crashDiagnosis.details)
                                .font(.system(.caption, design: .monospaced))
                                .textSelection(.enabled)
                        }
                        if !crashDiagnosis.suggestion.isEmpty {
                            Text(crashDiagnosis.suggestion).font(.callout)
                        }
                        if crashDiagnosis.kind == "memory" && !profile.running {
                            Button(tr("Збільшити RAM (+1024 МіБ)")) {
                                bumpProfileMemory(profile)
                            }
                            .buttonStyle(.borderedProminent)
                            .controlSize(.small)
                            .disabled(busy)
                        } else if crashDiagnosis.kind == "mod" || crashDiagnosis.kind == "dependency" {
                            let hint = crashDiagnosis.mod_hint ?? ""
                            let matched = hint.isEmpty ? nil : content.first {
                                $0.enabled && !$0.locked && !$0.synced && (
                                    $0.file.localizedCaseInsensitiveContains(hint)
                                    || $0.name.localizedCaseInsensitiveContains(hint)
                                )
                            }
                            HStack(spacing: 8) {
                                if let matched, !profile.running {
                                    Button(tr("Вимкнути {0}", matched.name)) {
                                        mutate("set_content_enabled", [
                                            "id": profile.id, "path": matched.path, "action": "disable"
                                        ], message: tr("Вимкнено: {0}", matched.name))
                                    }
                                    .buttonStyle(.borderedProminent)
                                    .controlSize(.small)
                                    .disabled(busy)
                                }
                                Button(tr("Відкрити контент")) {
                                    if !hint.isEmpty { contentSearch = hint }
                                    tab = .content
                                }
                                .controlSize(.small)
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                    .background(.quaternary, in: RoundedRectangle(cornerRadius: 10))
                }
                let displayLog = filteredLogText
                ScrollViewReader { proxy in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            Text(displayLog.isEmpty ? tr("Лог порожній.") : displayLog)
                                .font(.system(.callout, design: .monospaced))
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Color.clear.frame(height: 1).id("log-bottom")
                        }
                    }
                    .frame(minHeight: 280, maxHeight: 460)
                    .onChange(of: log) {
                        if logAutoScroll {
                            proxy.scrollTo("log-bottom", anchor: .bottom)
                        }
                    }
                }
            } else {
                Text(tr("Виберіть профіль."))
            }
        case .content, .worlds:
            if let profile {
                if tab == .content {
                    let includePack = profile.is_modpack == true && showPackContent
                    let hasUpdatable = content.contains {
                        $0.has_update && !$0.locked && !$0.synced && (allowPackEdit || $0.pack_default != true)
                    }
                    HStack(spacing: 8) {
                        TextField(tr("Пошук контенту"), text: $contentSearch)
                            .textFieldStyle(.roundedBorder)
                        Picker(tr("Фільтр контенту"), selection: $contentFilter) {
                            Text(tr("Усі")).tag("all")
                            Text(tr("Моди")).tag("mod")
                            Text(tr("Шейдери")).tag("shaderpack")
                            Text(tr("Пакети ресурсів")).tag("resourcepack")
                            Text(tr("Пакети даних")).tag("datapack")
                            Text(tr("Є оновлення")).tag("updates")
                        }
                        .labelsHidden()
                        .frame(maxWidth: 160)
                        if hasUpdatable {
                            Button(tr("Оновити все")) { updateAllContent(profile) }
                                .disabled(busy || profile.running || profile.quarantined)
                        }
                        Menu(tr("Додати файл"), systemImage: "plus") {
                            Button(tr("Мод (.jar)")) { addContentFile(profile, kind: "mod") }
                            Button(tr("Пакет ресурсів (.zip)")) { addContentFile(profile, kind: "resourcepack") }
                            Button(tr("Шейдер (.zip)")) { addContentFile(profile, kind: "shaderpack") }
                            Button(tr("Пакет даних (.zip)")) { addContentFile(profile, kind: "datapack") }
                        }
                        .fixedSize()
                        .disabled(busy || profile.running || profile.quarantined)
                    }
                }
                if loadedTab != tabKey(profile, tab) {
                    if loadingTab == tabKey(profile, tab) || busy {
                        ProgressView()
                    } else {
                        Button(tr("Повторити")) {
                            Task { await perform(loadSelection) }
                        }
                    }
                } else if tab == .content {
                    let includePack = profile.is_modpack == true && showPackContent
                    let query = contentSearch.trimmingCharacters(in: .whitespacesAndNewlines)
                    let visible = content.filter { entry in
                        if !includePack && entry.pack_default == true { return false }
                        if !query.isEmpty &&
                           !entry.name.localizedCaseInsensitiveContains(query) &&
                           !entry.file.localizedCaseInsensitiveContains(query) {
                            return false
                        }
                        switch contentFilter {
                        case "updates": return entry.has_update
                        case "all": return true
                        default: return entry.kind.caseInsensitiveCompare(contentFilter) == .orderedSame
                        }
                    }
                    if visible.isEmpty {
                        VStack(spacing: 10) {
                            Image(systemName: content.isEmpty ? "shippingbox" : "magnifyingglass")
                                .font(.system(size: 28))
                                .foregroundStyle(.secondary)
                            Text(content.isEmpty ? tr("Контенту ще немає.") : tr("Нічого не знайдено."))
                                .font(.headline)
                            if content.isEmpty {
                                Text(tr("Перетягніть .jar або .zip сюди, додайте файл або відкрийте каталог."))
                                    .font(.subheadline)
                                    .foregroundStyle(.secondary)
                                    .multilineTextAlignment(.center)
                                    .frame(maxWidth: 420)
                                HStack(spacing: 8) {
                                    Button(tr("Відкрити Каталог")) {
                                        skinSettings = false
                                        showDownloads = false
                                        showDiscover = true
                                    }
                                    .buttonStyle(.borderedProminent)
                                    Menu(tr("Додати файл"), systemImage: "plus") {
                                        Button(tr("Мод (.jar)")) { addContentFile(profile, kind: "mod") }
                                        Button(tr("Пакет ресурсів (.zip)")) { addContentFile(profile, kind: "resourcepack") }
                                        Button(tr("Шейдер (.zip)")) { addContentFile(profile, kind: "shaderpack") }
                                        Button(tr("Пакет даних (.zip)")) { addContentFile(profile, kind: "datapack") }
                                    }
                                    .fixedSize()
                                    .disabled(busy || profile.running || profile.quarantined)
                                }
                            } else {
                                Button(tr("Скинути фільтри")) {
                                    contentSearch = ""
                                    contentFilter = "all"
                                }
                            }
                        }
                        .padding(.vertical, 28)
                        .padding(.horizontal, 20)
                        .frame(maxWidth: .infinity)
                        .background(
                            RoundedRectangle(cornerRadius: 10)
                                .fill(.quaternary.opacity(0.35))
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 10)
                                .stroke(.separator.opacity(0.5))
                        )
                    }
                    ForEach(visible) { entry in contentRow(profile, entry) }
                } else {
                    if worlds.isEmpty {
                        VStack(spacing: 10) {
                            Image(systemName: "globe")
                                .font(.system(size: 28))
                                .foregroundStyle(.secondary)
                            Text(tr("Світів ще немає."))
                                .font(.headline)
                            Text(tr("Запустіть Minecraft і створіть одиночний світ, щоб він з’явився тут."))
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                                .multilineTextAlignment(.center)
                                .frame(maxWidth: 420)
                            HStack(spacing: 8) {
                                Button(tr("Грати")) {
                                    mutate("play", ["id": profile.id])
                                }
                                .buttonStyle(.borderedProminent)
                                .disabled(busy || profile.running || profile.quarantined)
                                Button(tr("Відкрити папку профілю")) {
                                    Task {
                                        await perform {
                                            let path = try await core.call("profile_folder", ["id": profile.id], as: String.self)
                                            if !SafeURL.openDirectory(path) {
                                                status = tr("Не вдалося відкрити папку профілю.")
                                            }
                                        }
                                    }
                                }
                                .buttonStyle(.bordered)
                            }
                        }
                        .padding(.vertical, 28)
                        .padding(.horizontal, 20)
                        .frame(maxWidth: .infinity)
                        .background(
                            RoundedRectangle(cornerRadius: 10)
                                .fill(.quaternary.opacity(0.35))
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 10)
                                .stroke(.separator.opacity(0.5))
                        )
                    }
                    ForEach(worlds) { world in worldRow(profile, world) }
                }
            } else {
                Text(tr("Виберіть профіль."))
            }
        case .screenshots:
            if let profile {
                if loadedTab != tabKey(profile, tab) {
                    if loadingTab == tabKey(profile, tab) || busy {
                        ProgressView()
                    } else {
                        Button(tr("Повторити")) {
                            Task { await perform(loadSelection) }
                        }
                    }
                } else {
                    screenshotGallery(profile)
                }
            } else {
                Text(tr("Виберіть профіль."))
            }
        case .files:
            if let profile {
                ProfileFilesView(core: core, profileID: profile.id, refresh: fileRefresh,
                                 editableProfile: !profile.running && !profile.quarantined).id(profile.id)
            } else {
                Text(tr("Виберіть профіль."))
            }
        case .servers:
            if let profile {
                ProfileServersView(core: core, profileID: profile.id,
                                   canPlay: !profile.running && !profile.quarantined,
                                   refresh: fileRefresh).id(profile.id)
            } else {
                Text(tr("Виберіть профіль."))
            }
        }
    }

    @ViewBuilder func screenshotGallery(_ profile: Profile) -> some View {
        if screenshots.isEmpty {
            VStack(spacing: 10) {
                Image(systemName: "photo.on.rectangle")
                    .font(.system(size: 28))
                    .foregroundStyle(.secondary)
                Text(tr("Скриншотів ще немає."))
                    .font(.headline)
                Text(tr("Натисніть F2 у грі, щоб зробити знімок. Він з’явиться тут."))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 420)
            }
            .padding(.vertical, 28)
            .frame(maxWidth: .infinity)
        } else {
            HStack {
                Text(tr("{0}", String(screenshots.count)))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(.quaternary, in: Capsule())
                Spacer()
                Button(tr("Експортувати всі у ZIP"), systemImage: "square.and.arrow.up") {
                    let panel = NSSavePanel()
                    panel.allowedContentTypes = [.zip]
                    panel.nameFieldStringValue = "screenshots.zip"
                    guard panel.runModal() == .OK, let url = panel.url else { return }
                    mutate("export_screenshots", ["id": profile.id, "path": url.path],
                           message: tr("Архів збережено."))
                }
                .disabled(busy)
            }
            let urls = screenshots.map { URL(fileURLWithPath: $0.path) }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 220, maximum: 280), spacing: 12)], spacing: 12) {
                ForEach(Array(screenshots.enumerated()), id: \.element.id) { index, shot in
                    Button {
                        profileGallery = DiscoverView.ScreenshotGallery(urls: urls, position: index)
                    } label: {
                        CachedFileImage(path: shot.path, contentMode: .fill) {
                            Color.secondary.opacity(0.15)
                        }
                        .frame(height: 140)
                        .frame(maxWidth: .infinity)
                        .clipShape(RoundedRectangle(cornerRadius: 10))
                        .overlay(alignment: .bottomLeading) {
                            Text(shot.filename)
                                .font(.caption2)
                                .lineLimit(1)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(.ultraThinMaterial, in: Capsule())
                                .padding(8)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(shot.filename))
                }
            }
        }
    }

    func updateScreenshotPreview() {
        let selected = screenshots.first { $0.id == selectedScreenshot }
        screenshotPreview = selected.flatMap { NSImage(contentsOfFile: $0.path) }
    }

    func contentRow(_ profile: Profile, _ entry: ContentEntry) -> some View {
        let iconName = switch entry.kind {
        case "resourcepack": "photo"
        case "shaderpack": "sun.max"
        case "datapack": "shippingbox"
        default: "puzzlepiece.extension"
        }
        return HStack(spacing: 12) {
            Image(systemName: iconName)
                .font(.title3)
                .foregroundStyle(Color.accentColor)
                .frame(width: 34, height: 34)
                .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))

            VStack(alignment: .leading, spacing: 3) {
                Text(entry.name).font(.headline).lineLimit(1)
                Text(entry.file).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                HStack(spacing: 6) {
                    Text(localizedContentKind(entry.kind))
                        .font(.caption2)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(.quaternary.opacity(0.7), in: Capsule())
                    if let ver = entry.version, !ver.isEmpty {
                        Text(ver)
                            .font(.caption2)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(.quaternary.opacity(0.7), in: Capsule())
                    }
                    if entry.locked || entry.synced {
                        Text(tr("Керований"))
                            .font(.caption2)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(.quaternary.opacity(0.7), in: Capsule())
                    }
                    if entry.has_update {
                        Text(tr("Оновлення"))
                            .font(.caption2)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Color.accentColor.opacity(0.18), in: Capsule())
                    }
                }
            }
            Spacer(minLength: 8)
            let isManaged = entry.locked || entry.synced || (entry.pack_default ?? false)
            let canEdit = !profile.running && !profile.quarantined && !entry.path.isEmpty && (!isManaged || allowPackEdit)
            let canUpdate = canEdit && entry.has_update
            let itemBusy = busyContentIDs.contains(entry.id)
            HStack(spacing: 8) {
                Button {
                    updateContentEntry(profile, entry: entry)
                } label: {
                    Image(systemName: "arrow.triangle.2.circlepath")
                }
                .buttonStyle(.borderless)
                .foregroundStyle(canUpdate ? Color.accentColor : .secondary)
                .disabled(!canUpdate || busy || itemBusy)
                .help(canUpdate ? tr("Оновити до сумісної версії") : tr("Немає сумісного оновлення"))
                .accessibilityLabel(Text(tr("Оновити до сумісної версії")))

                if entry.can_choose_version {
                    Button(tr("Версія")) {
                        modVersion = .init(profileID: profile.id, path: entry.path,
                                           name: entry.name, version: entry.version)
                    }
                    .disabled(!canEdit || busy || itemBusy)
                }
                Toggle("", isOn: Binding(
                    get: { entry.enabled },
                    set: { enabled in
                        toggleContentEnabled(profile, entry: entry, enabled: enabled)
                    }
                ))
                .labelsHidden()
                .toggleStyle(.switch)
                .accessibilityLabel(Text(entry.name))
                .disabled(!canEdit || busy || itemBusy)

                Button {
                    pendingRemoval = (profile.id, entry)
                } label: {
                    Image(systemName: "trash")
                }
                .buttonStyle(.borderless)
                .disabled(!canEdit || busy || itemBusy)
                .help(tr("Видалити"))
                .accessibilityLabel(Text(tr("Видалити")))
            }
        }
        .padding(12)
        .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 10))
    }

    func toggleContentEnabled(_ profile: Profile, entry: ContentEntry, enabled: Bool) {
        let entryID = entry.id
        guard !busyContentIDs.contains(entryID), entry.enabled != enabled else { return }
        busyContentIDs.insert(entryID)
        Task {
            defer { busyContentIDs.remove(entryID) }
            do {
                _ = try await core.call("set_content_enabled", [
                    "id": profile.id,
                    "path": entry.path,
                    "action": enabled ? "enable" : "disable"
                ], as: EmptyReply.self)
                if let idx = content.firstIndex(where: { $0.id == entryID }) {
                    var updated = content[idx]
                    updated.enabled = enabled
                    if !enabled {
                        if !updated.path.lowercased().hasSuffix(".disabled") {
                            updated.path += ".disabled"
                        }
                    } else if updated.path.lowercased().hasSuffix(".disabled") {
                        updated.path = String(updated.path.dropLast(".disabled".count))
                    }
                    content[idx] = updated
                }
            } catch {
                status = error.localizedDescription
            }
        }
    }

    func updateContentEntry(_ profile: Profile, entry: ContentEntry) {
        let entryID = entry.id
        guard !busyContentIDs.contains(entryID) else { return }
        busyContentIDs.insert(entryID)
        Task {
            defer { busyContentIDs.remove(entryID) }
            do {
                let newPath = try await core.call("update_content", ["id": profile.id, "path": entry.path], as: String.self)
                if let idx = content.firstIndex(where: { $0.id == entryID }) {
                    var updated = content[idx]
                    updated.has_update = false
                    // Оновлений файл зазвичай має іншу назву: старий шлях більше не існує.
                    updated.path = newPath
                    content[idx] = updated
                }
            } catch {
                status = error.localizedDescription
            }
        }
    }

    func removeContentEntry(profileID: String, entry: ContentEntry) {
        let entryID = entry.id
        guard !busyContentIDs.contains(entryID) else { return }
        busyContentIDs.insert(entryID)
        Task {
            defer { busyContentIDs.remove(entryID) }
            do {
                _ = try await core.call("remove_content", ["id": profileID, "path": entry.path], as: EmptyReply.self)
                content.removeAll { $0.id == entryID }
            } catch {
                status = error.localizedDescription
            }
        }
    }

    func worldRow(_ profile: Profile, _ world: WorldEntry) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "globe")
                .font(.title3)
                .foregroundStyle(Color.accentColor)
                .frame(width: 34, height: 34)
                .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))

            VStack(alignment: .leading, spacing: 3) {
                Text(world.name)
                    .font(.headline)
                    .lineLimit(1)
                Text(tr("Остання гра · {0}", formattedRelativeDate(world.last_played)))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .help(world.last_played ?? "")
            }

            Spacer(minLength: 8)

            if !profile.running && !profile.quarantined {
                HStack(spacing: 8) {
                    Button(tr("Відкрити світ")) {
                        mutate("open_world", ["id": profile.id, "world": world.id])
                    }
                    .buttonStyle(.borderedProminent)
                    Button(tr("Резервна копія")) {
                        mutate("backup_world", ["id": profile.id, "world": world.id],
                               message: tr("Резервну копію створено."))
                    }
                    .buttonStyle(.bordered)
                }
                .disabled(busy)
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 10)
                .fill(.quaternary.opacity(0.35))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .stroke(.separator.opacity(0.5))
        )
    }

    func addContentFile(_ profile: Profile, kind: String) {
        let panel = NSOpenPanel()
        let ext = kind == "mod" ? "jar" : "zip"
        panel.allowedContentTypes = [UTType(filenameExtension: ext) ?? .data]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        mutate("add_content", ["id": profile.id, "path": url.path, "kind": kind])
    }

    func updateAllContent(_ profile: Profile) {
        struct UpdateAllRequest: Encodable {
            let method = "update_all_content"
            let id: String
            let include_pack: Bool
        }
        Task {
            await perform {
                showAppToast(tr("Оновлюємо контент…"), .info)
                let request = UpdateAllRequest(id: profile.id, include_pack: allowPackEdit)
                let result = try await core.send(request, as: UpdateAllResult.self)
                loadedTab = nil
                if result.failed > 0 {
                    showAppToast(tr("Оновлено: {0}, помилок: {1}.", String(result.updated), String(result.failed)), .warning)
                } else {
                    showAppToast(tr("Оновлено елементів: {0}.", String(result.updated)))
                }
                try await refresh()
            }
        }
    }

    func openModpackUpdater(_ profile: Profile) {
        Task {
            await perform {
                let response = try await core.call("modpack_versions", ["id": profile.id], as: ModpackVersionsResponse.self)
                modpackVersions = response.options
                modpackCurrentVersion = response.current_id
                selectedModpackVersion = response.current_id ?? response.options.first?.id ?? ""
                modpackTarget = profile
            }
        }
    }

    var hero: some View {
        GeometryReader { geometry in
            ZStack(alignment: .bottomLeading) {
                if let artwork = cover ?? bundledCover {
                    Image(nsImage: artwork)
                        .resizable()
                        .scaledToFill()
                        .frame(width: geometry.size.width, height: geometry.size.height)
                        .clipped()
                        .accessibilityHidden(true)
                }
                LinearGradient(stops: [
                    .init(color: tint.opacity(0), location: 0.38),
                    .init(color: tint.opacity(0.70), location: 0.76),
                    .init(color: tint, location: 1)
                ], startPoint: .top, endPoint: .bottom)
                VStack(alignment: .leading, spacing: 10) {
                    Text(profile?.name ?? tr("Бібліотека"))
                        .font(.system(size: 42, weight: .bold))
                        .lineLimit(2)
                    if let profile {
                        Text("Minecraft \(profile.version)  ·  \(formattedLoader(profile.loader))")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                    HStack(spacing: 10) {
                        let isPreparing = profile != nil && preparingProfileID == profile?.id
                        let isStopping = profile != nil && stoppingProfileID == profile?.id
                        Button {
                            guard let profile else { return }
                            mutate(profile.running ? "stop" : "play", ["id": profile.id])
                        } label: {
                            Group {
                                if isStopping {
                                    Text(tr("Зупиняємо…"))
                                } else if isPreparing {
                                    Text(tr("Підготовка…"))
                                } else {
                                    Label(profile?.running == true ? tr("Зупинити") : tr("Грати"),
                                          systemImage: profile?.running == true ? "stop.fill" : "play.fill")
                                }
                            }
                            .padding(.horizontal, 16)
                            .padding(.vertical, 6)
                        }
                        .buttonStyle(.borderedProminent)
                        .buttonBorderShape(.capsule)
                        .disabled(busy || isPreparing || isStopping || profile == nil || (profile?.quarantined == true && profile?.running != true))
                        if let profile {
                            Button {
                                Task {
                                    await perform {
                                        let path = try await core.call("profile_folder", ["id": profile.id], as: String.self)
                                        if !SafeURL.openDirectory(path) {
                                            status = tr("Не вдалося відкрити папку профілю.")
                                        }
                                    }
                                }
                            } label: {
                                Image(systemName: "folder")
                                    .frame(width: 36, height: 36)
                                    .background(.quaternary.opacity(0.7), in: Circle())
                            }
                            .buttonStyle(.plain)
                            .help(tr("Відкрити папку профілю"))
                            .accessibilityLabel(Text(tr("Відкрити папку профілю")))
                            .disabled(busy)

                            Button {
                                profileSettings = true
                            } label: {
                                Image(systemName: "gearshape")
                                    .frame(width: 36, height: 36)
                                    .background(.quaternary.opacity(0.7), in: Circle())
                            }
                            .buttonStyle(.plain)
                            .help(tr("Налаштування профілю"))
                            .accessibilityLabel(Text(tr("Налаштування профілю")))
                            .disabled(busy || profile.running)

                            profileMenu(profile)
                        }
                    }
                }
                .padding(30)
            }
        }
        .frame(height: 350)
    }

    func localizedContentKind(_ kind: String) -> String {
        switch kind {
        case "mod": return tr("Мод")
        case "resourcepack": return tr("Пакет ресурсів")
        case "shaderpack": return tr("Шейдер")
        case "datapack": return tr("Пакет даних")
        default: return kind
        }
    }

    var bundledCover: NSImage? {
        Bundle.appResourceURL(forResource: "Cover", withExtension: "png")
            .flatMap(NSImage.init(contentsOf:))
    }

    func changeProfileIcon(_ profile: Profile) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png, .jpeg, .webP]
        if panel.runModal() == .OK, let url = panel.url {
            mutate("profile_icon", ["id": profile.id, "path": url.path])
        }
    }

    func profileStatColumn(label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label)
                .font(.system(size: 12, weight: .semibold))
                .tracking(0.4)
                .foregroundStyle(.secondary)
            Text(value)
                .font(.system(size: 15, weight: .semibold))
                .lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    func formattedLoader(_ loader: String) -> String {
        if loader.caseInsensitiveCompare("horizon") == .orderedSame { return "Horizon (Rust)" }
        if loader.caseInsensitiveCompare("neoforge") == .orderedSame { return "NeoForge" }
        guard let first = loader.first else { return "—" }
        return first.uppercased() + loader.dropFirst()
    }

    func formattedPlaytime(_ seconds: UInt64?) -> String {
        let totalMinutes = (seconds ?? 0) / 60
        if let seconds, seconds > 0, totalMinutes == 0 { return tr("Менше хвилини") }
        if totalMinutes < 60 { return tr("{0} хв", String(totalMinutes)) }
        return tr("{0} год {1} хв", String(totalMinutes / 60), String(totalMinutes % 60))
    }

    func profileMenu(_ profile: Profile) -> some View {
        Menu {
            Button(tr("Оновити дані")) {
                coverKey = nil
                loadedTab = nil
                logProfile = nil
                fileRefresh += 1
                Task { await perform { try await refresh() } }
            }
            if profile.is_modpack == true {
                Button(tr("Оновити модпак")) { openModpackUpdater(profile) }
                    .disabled(profile.running || profile.quarantined)
            }
            Divider()
            Button(tr("Видалити профіль"), role: .destructive) { profileToRemove = profile }
                .disabled(profile.running)
        } label: {
            Image(systemName: "ellipsis")
                .frame(width: 36, height: 36)
                .background(.quaternary.opacity(0.7), in: Circle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .help(tr("Дії профілю"))
        .disabled(busy)
    }

    func createProfileShortcut(_ profile: Profile) {
        let panel = NSSavePanel()
        panel.directoryURL = FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first
        panel.allowedContentTypes = [UTType(filenameExtension: "webloc") ?? .data]
        panel.nameFieldStringValue = "Gradient Minecraft.webloc"
        guard panel.runModal() == .OK, let destination = panel.url else { return }
        Task {
            do {
                let link = try await core.call("create_profile_shortcut", ["id": profile.id], as: String.self)
                let data = try PropertyListSerialization.data(fromPropertyList: ["URL": link], format: .xml, options: 0)
                try data.write(to: destination, options: .atomic)
                showAppToast(tr("Ярлик профілю збережено."))
            } catch { status = error.localizedDescription }
        }
    }

    @MainActor func openProfileShortcut(_ url: URL) async {
        showDiscover = false
        showDownloads = false
        do {
            let target = try await core.call("resolve_profile_shortcut", ["url": url.absoluteString], as: ShortcutProfile.self)
            profiles = try await core.call("library", as: [Profile].self)
            search = ""
            selectedID = target.id
            showLibraryHome = false
            if target.quarantined {
                showAppToast(tr("Цей профіль заблоковано."), .warning)
            } else if profile?.running == true {
                showAppToast(tr("Minecraft уже запущено."), .warning)
            } else {
                shortcutProfile = target
            }
        } catch { status = error.localizedDescription }
    }


    func formattedRelativeDate(_ raw: String?) -> String {
        guard let raw, !raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return "—" }
        let prefix = String(raw.prefix(10))
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        guard let date = formatter.date(from: prefix) else { return raw }
        let cal = Calendar.current
        let start = cal.startOfDay(for: date)
        let today = cal.startOfDay(for: Date())
        let days = cal.dateComponents([.day], from: start, to: today).day ?? 0
        if days <= 0 { return tr("Сьогодні") }
        if days == 1 { return tr("Вчора") }
        if days == 2 { return tr("Позавчора") }
        if days < 7 { return days <= 4 ? tr("{0} дні тому", String(days)) : tr("{0} днів тому", String(days)) }
        if days < 30 {
            let weeks = days / 7
            return weeks == 1 ? tr("Тиждень тому") : tr("{0} тижні тому", String(weeks))
        }
        if days < 365 {
            let months = days / 30
            if months == 1 { return tr("Місяць тому") }
            return (2...4).contains(months) ? tr("{0} місяці тому", String(months)) : tr("{0} місяців тому", String(months))
        }
        let years = days / 365
        if years == 1 { return tr("Рік тому") }
        let mod10 = years % 10
        let mod100 = years % 100
        return (2...4).contains(mod10) && !(12...14).contains(mod100)
            ? tr("{0} роки тому", String(years))
            : tr("{0} років тому", String(years))
    }

    var downloadsPage: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(tr("Завантаження")).font(.largeTitle.bold())
                    Text(tr("Черга встановлень та завантажень для всіх профілів"))
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                if jobs.isEmpty {
                    VStack(spacing: 10) {
                        Image(systemName: "arrow.down.circle")
                            .font(.system(size: 28))
                            .foregroundStyle(.secondary)
                        Text(tr("Завантажень немає."))
                            .font(.headline)
                        Text(tr("Тут з’являтимуться встановлення модпаків, модів та оновлень."))
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                            .frame(maxWidth: 420)
                    }
                    .padding(.vertical, 28)
                    .padding(.horizontal, 20)
                    .frame(maxWidth: .infinity)
                    .background(
                        RoundedRectangle(cornerRadius: 10)
                            .fill(.quaternary.opacity(0.35))
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 10)
                            .stroke(.separator.opacity(0.5))
                    )
                } else {
                    ForEach(jobs) { job in jobRow(job) }
                }
            }
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(tint)
        .toolbar { backToolbar }
    }

    func jobRow(_ job: Job) -> some View {
        let targetName = job.instance_id.map { id in
            profiles.first { $0.id == id }?.name ?? tr("Завдання встановлення")
        } ?? tr("Модпак")
        let statusLabel = InterfacePreferences.installLabel(job.status)
        let phaseLabel = InterfacePreferences.installLabel(job.phase)
        let active = ["queued", "running"].contains(job.status)
        let showPhase = active
            && !job.phase.isEmpty
            && phaseLabel != statusLabel
        let subtitle = showPhase ? "\(statusLabel) · \(phaseLabel)" : statusLabel
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                Image(systemName: "arrow.down.circle")
                    .font(.title3)
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 34, height: 34)
                    .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))
                VStack(alignment: .leading, spacing: 3) {
                    Text(targetName)
                        .font(.headline)
                        .lineLimit(1)
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                HStack(spacing: 8) {
                    if job.can_pause {
                        jobAction(job, job.paused ? "resume" : "pause", job.paused ? tr("Продовжити") : tr("Пауза"))
                    }
                    if job.can_cancel { jobAction(job, "cancel", tr("Скасувати")) }
                    if ["failed", "interrupted"].contains(job.status) {
                        jobAction(job, "retry", tr("Повторити"))
                    }
                    if ["failed", "interrupted", "canceled"].contains(job.status) {
                        Button(tr("Діагностика")) { diagnosticsJob = job }
                    }
                }
            }
            if active, let progress = job.progress { ProgressView(value: progress) }
            if let error = job.error {
                Text(friendlyInstallError(error))
                    .font(.callout)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
                Text(error)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 10)
                .fill(.quaternary.opacity(0.35))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .stroke(.separator.opacity(0.5))
        )
    }

    /// Ядро повертає технічний текст англійською: спершу пояснюємо причину, а його показуємо нижче.
    func friendlyInstallError(_ error: String) -> String {
        let text = error.lowercased()
        func has(_ parts: String...) -> Bool { parts.contains { text.contains($0) } }
        if has("os error 112", "os error 28", "no space", "not enough space") {
            return tr("На диску недостатньо місця.")
        }
        if has("hash", "checksum") {
            return tr("Завантажений файл пошкоджений. Повторіть встановлення.")
        }
        if has("timed out", "timeout", "dns", "connect", "error sending request", "network") {
            return tr("Не вдалося з’єднатися із сервером. Перевірте інтернет і повторіть.")
        }
        if has("access is denied", "permission denied", "os error 13") {
            return tr("Немає доступу до файлів профілю. Закрийте програми, що їх використовують.")
        }
        return tr("Не вдалося завершити встановлення.")
    }

    func jobAction(_ job: Job, _ action: String, _ label: String) -> some View {
        Button(label) { mutate("job", ["id": job.id, "action": action]) }
            .disabled(busy)
    }

}
