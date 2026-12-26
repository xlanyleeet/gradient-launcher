import AppKit
import SwiftUI

struct ProfileLaunchSettingsView: View {
    let core: CoreClient
    let profileID: String
    let profileName: String
    let profileIconPath: String?
    let isModpack: Bool
    @Binding var showPackContent: Bool
    @Binding var allowPackEdit: Bool
    let back: () -> Void
    let onChangeIcon: () -> Void
    let onOpenGroups: () -> Void
    let onUpdateModpack: () -> Void
    let onDuplicate: () -> Void
    let onExport: () -> Void
    let onCreateShortcut: () -> Void
    let onDelete: () -> Void
    let saved: () -> Void

    private struct Values: Decodable {
        let memory: String?
        let java: String?
        let arguments: String?
        let width: String?
        let height: String?
        let fullscreen: String?
        let game_version: String?
        let loader: String?
        let loader_version: String?
    }

    private struct SaveRequest: Encodable {
        let method = "save_profile_launch_settings"
        let id: String
        let memory: String
        let java: String
        let arguments: String
        let width: String
        let height: String
        let fullscreen: String
        let game_version: String
        let loader: String
        let loader_version: String
    }

    private struct GameVersionsRequest: Encodable {
        let method = "game_versions"
        let include_snapshots: Bool
    }

    @Environment(\.dismiss) private var dismiss
    @State private var nameDraft = ""
    @State private var memory = ""
    @State private var java = ""
    @State private var arguments = ""
    @State private var width = ""
    @State private var height = ""
    @State private var fullscreen = ""
    @State private var gameVersion = ""
    @State private var loader = "vanilla"
    @State private var loaderVersion = ""
    @State private var includeSnapshots = false
    @State private var gameVersions: [String] = []
    @State private var loaderVersions: [String] = []
    @State private var status = ""
    @State private var statusIsError = false
    @State private var busy = true
    @State private var loaded = false
    /// Затримка автозбереження після останньої зміни.
    @State private var saveTask: Task<Void, Never>?
    /// Останнє розпочате збереження: наступне чекає на нього, щоб записи не переплутались.
    @State private var activeSave: Task<Void, Never>?
    @State private var saveNumber = 0
    @State private var hasUnsavedChanges = false
    @State private var currentProfileName = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HStack(spacing: 12) {
                    Text(tr("Налаштування профілю")).font(.title2.bold())
                    Spacer()
                    Button(tr("Зберегти")) {
                        save()
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(!loaded || busy)
                    Button(tr("Назад"), action: back)
                }

                Form {
                    Section(tr("Загальне")) {
                        HStack(spacing: 12) {
                            CachedFileImage(path: profileIconPath, contentMode: .fill) {
                                Image(systemName: "square.grid.2x2")
                                    .font(.title2)
                                    .foregroundStyle(.secondary)
                            }
                            .frame(width: 48, height: 48)
                            .background(.quaternary, in: RoundedRectangle(cornerRadius: 10))
                            .clipShape(RoundedRectangle(cornerRadius: 10))

                            TextField(tr("Назва"), text: $nameDraft)
                            Button(tr("Змінити іконку"), action: onChangeIcon)
                        }
                        HStack(spacing: 8) {
                            Button(tr("Групи профілю"), action: onOpenGroups)
                            if isModpack {
                                Button(tr("Оновити модпак"), action: onUpdateModpack)
                            }
                        }
                        if isModpack {
                            Toggle(tr("Показати вбудований контент"), isOn: $showPackContent)
                            Toggle(tr("Дозволити зміну стандартного контенту"), isOn: $allowPackEdit)
                        }
                    }

                    Section(tr("Версія та завантажувач")) {
                    Toggle(tr("Показувати знімки (Snapshots)"), isOn: $includeSnapshots)
                        .onChange(of: includeSnapshots) { _, next in
                            Task { await reloadGameVersions(next) }
                        }
                    Picker("Minecraft", selection: $gameVersion) {
                        if !gameVersion.isEmpty && !gameVersions.contains(gameVersion) {
                            Text(gameVersion).tag(gameVersion)
                        }
                        ForEach(gameVersions, id: \.self) { Text($0).tag($0) }
                    }
                    .onChange(of: gameVersion) { _, _ in
                        Task { await reloadLoaderVersions() }
                    }
                    Picker(tr("Завантажувач"), selection: $loader) {
                        Text("Vanilla").tag("vanilla")
                        Text("Fabric").tag("fabric")
                        Text("Forge").tag("forge")
                        Text("NeoForge").tag("neoforge")
                        Text("Quilt").tag("quilt")
                        Text("Horizon (Rust)").tag("horizon")
                    }
                    .onChange(of: loader) { _, _ in
                        Task { await reloadLoaderVersions() }
                    }
                    if loader != "vanilla" {
                        Picker(tr("Версія завантажувача"), selection: $loaderVersion) {
                            Text(tr("Автоматично")).tag("")
                            if !loaderVersion.isEmpty && !loaderVersions.contains(loaderVersion) {
                                Text(loaderVersion).tag(loaderVersion)
                            }
                            ForEach(loaderVersions, id: \.self) { Text($0).tag($0) }
                        }
                    }
                }

                Section(tr("Java та пам’ять")) {
                    TextField(tr("Пам’ять (МіБ)"), text: $memory, prompt: Text(tr("З налаштувань лаунчера")))
                    TextField(tr("Шлях до Java"), text: $java, prompt: Text(tr("Автоматично")))
                    TextField(tr("Аргументи JVM"), text: $arguments, prompt: Text(tr("З налаштувань лаунчера")))
                }

                Section(tr("Вікно гри")) {
                    HStack {
                        TextField(tr("Ширина"), text: $width, prompt: Text(tr("За замовчуванням")))
                        Text("×")
                        TextField(tr("Висота"), text: $height, prompt: Text(tr("За замовчуванням")))
                    }
                    Picker(tr("Повноекранний режим"), selection: $fullscreen) {
                        Text(tr("З налаштувань лаунчера")).tag("")
                        Text(tr("Увімкнено")).tag("true")
                        Text(tr("Вимкнено")).tag("false")
                    }
                }

                    Section(tr("Керування профілем")) {
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 10)], alignment: .leading, spacing: 10) {
                            Button(tr("Дублювати"), action: onDuplicate)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Button(tr("Експортувати .mrpack"), action: onExport)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Button(tr("Створити ярлик"), action: onCreateShortcut)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Button(tr("Видалити профіль"), role: .destructive, action: onDelete)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                }
                .formStyle(.grouped)
                if !status.isEmpty { Text(status).font(.callout).foregroundStyle(statusIsError ? Color.red : Color.secondary) }
            }
            .frame(maxWidth: 760)
            .padding(24)
        }
        .onChange(of: nameDraft) { _, _ in scheduleAutoSave() }
        .onChange(of: loader) { _, _ in scheduleAutoSave() }
        .onChange(of: loaderVersion) { _, _ in scheduleAutoSave() }
        .onChange(of: gameVersion) { _, _ in scheduleAutoSave() }
        .onChange(of: fullscreen) { _, _ in scheduleAutoSave() }
        .onChange(of: memory) { _, _ in scheduleAutoSave() }
        .onChange(of: java) { _, _ in scheduleAutoSave() }
        .onChange(of: arguments) { _, _ in scheduleAutoSave() }
        .onChange(of: width) { _, _ in scheduleAutoSave() }
        .onChange(of: height) { _, _ in scheduleAutoSave() }
        .onDisappear {
            if hasUnsavedChanges { save() }
        }
        .toolbar {
            ToolbarItem(placement: .navigation) {
                Button(tr("Назад"), systemImage: "chevron.left", action: back)
                    .labelStyle(.iconOnly)
                    .accessibilityLabel(Text(tr("Назад")))
            }
        }
        .task {
            defer { busy = false }
            do {
                let values = try await core.call("profile_launch_settings", ["id": profileID], as: Values.self)
                memory = values.memory ?? ""
                java = values.java ?? ""
                arguments = values.arguments ?? ""
                width = values.width ?? ""
                height = values.height ?? ""
                fullscreen = values.fullscreen ?? ""
                gameVersion = values.game_version ?? ""
                loader = values.loader ?? "vanilla"
                loaderVersion = values.loader_version ?? ""
                currentProfileName = profileName
                nameDraft = profileName
                await reloadGameVersions(false)
                await reloadLoaderVersions()
                loaded = true
            } catch { showError(error) }
        }
    }

    @MainActor private func showError(_ error: Error) {
        status = error.localizedDescription
        statusIsError = true
    }

    @MainActor private func reloadGameVersions(_ snapshots: Bool) async {
        do {
            let list = try await core.send(GameVersionsRequest(include_snapshots: snapshots), as: [String].self)
            gameVersions = list
            if gameVersion.isEmpty { gameVersion = list.first ?? "" }
        } catch {
            if status.isEmpty { showError(error) }
        }
    }

    @MainActor private func reloadLoaderVersions() async {
        let currentLoader = loader
        let currentGame = gameVersion
        guard currentLoader != "vanilla", !currentGame.isEmpty else {
            loaderVersions = []
            loaderVersion = ""
            return
        }
        do {
            let list = try await core.call(
                "loader_versions",
                ["loader": currentLoader, "game_version": currentGame],
                as: [String].self
            )
            guard loader == currentLoader, gameVersion == currentGame else { return }
            loaderVersions = list
            if !loaderVersion.isEmpty && !list.contains(loaderVersion) {
                loaderVersion = ""
            }
        } catch {
            loaderVersions = []
        }
    }

    @MainActor private func scheduleAutoSave() {
        guard loaded else { return }
        hasUnsavedChanges = true
        saveTask?.cancel()
        saveTask = Task {
            try? await Task.sleep(for: .milliseconds(500))
            guard !Task.isCancelled else { return }
            save()
        }
    }

    /// Запам’ятовує значення форми одразу, тому збереження завершиться і після виходу з налаштувань,
    /// а зміна, зроблена під час запису, піде наступним запитом.
    @MainActor private func save() {
        guard loaded else { return }
        saveTask?.cancel()
        hasUnsavedChanges = false
        let previousName = currentProfileName
        let trimmedName = nameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let newName = trimmedName.isEmpty || trimmedName == previousName ? nil : trimmedName
        if let newName { currentProfileName = newName }
        let request = SaveRequest(
            id: profileID,
            memory: memory,
            java: java,
            arguments: arguments,
            width: width,
            height: height,
            fullscreen: fullscreen,
            game_version: gameVersion,
            loader: loader,
            loader_version: loaderVersion
        )
        let previousSave = activeSave
        saveNumber += 1
        let number = saveNumber
        busy = true
        activeSave = Task { @MainActor in
            await previousSave?.value
            defer { if saveNumber == number { busy = false } }
            do {
                if let newName {
                    do {
                        _ = try await core.call("rename_profile", ["id": request.id, "name": newName], as: EmptyReply.self)
                    } catch {
                        if currentProfileName == newName { currentProfileName = previousName }
                        throw error
                    }
                }
                _ = try await core.send(request, as: EmptyReply.self)
                status = tr("Налаштування збережено.")
                statusIsError = false
                saved()
            } catch { showError(error) }
        }
    }
}
