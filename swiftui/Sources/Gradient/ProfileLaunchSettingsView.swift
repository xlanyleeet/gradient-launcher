import SwiftUI

struct ProfileLaunchSettingsView: View {
    let core: CoreClient
    let profileID: String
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
    @State private var busy = true
    @State private var loaded = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(tr("Налаштування профілю")).font(.title2.bold())
            Form {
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
            }
            if !status.isEmpty { Text(status).font(.callout) }
            HStack {
                Spacer()
                Button(tr("Скасувати")) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(tr("Зберегти")) { Task { await save() } }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!loaded || busy)
            }
        }
        .padding(24)
        .frame(width: 520)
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
                await reloadGameVersions(false)
                await reloadLoaderVersions()
                loaded = true
            } catch { status = error.localizedDescription }
        }
    }

    @MainActor private func reloadGameVersions(_ snapshots: Bool) async {
        do {
            let list = try await core.send(GameVersionsRequest(include_snapshots: snapshots), as: [String].self)
            gameVersions = list
            if gameVersion.isEmpty { gameVersion = list.first ?? "" }
        } catch {
            if status.isEmpty { status = error.localizedDescription }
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

    @MainActor private func save() async {
        guard loaded, !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let req = SaveRequest(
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
            _ = try await core.send(req, as: EmptyReply.self)
            saved()
            dismiss()
        } catch { status = error.localizedDescription }
    }
}
