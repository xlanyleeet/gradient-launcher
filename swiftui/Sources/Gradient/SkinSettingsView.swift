import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct SkinSettingsView: View {
    let core: CoreClient
    let onSkinChanged: @MainActor () async -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var variant = "classic"
    @State private var confirmReset = false
    @State private var busy = false
    @State private var status = ""
    @State private var image: NSImage?
    @State private var draftURL: URL?
    @State private var draftReady = false
    @State private var isOnline = false
    @State private var skins: [SkinEntry] = []
    @State private var capes: [CapeEntry] = []
    @State private var selectedCapeID = ""

    private struct Preview: Decodable {
        let preview: Data
        let variant: String
    }

    private struct SkinEntry: Decodable, Identifiable {
        let texture_key: String
        let name: String?
        let variant: String
        let cape_id: String?
        let source: String
        let is_equipped: Bool
        var id: String { texture_key }
    }

    private struct CapeEntry: Decodable, Identifiable {
        let id: String
        let name: String
        let is_equipped: Bool
    }

    private struct SkinLibrary: Decodable {
        let online: Bool
        let skins: [SkinEntry]
        let capes: [CapeEntry]
    }

    private struct EquipSkinRequest: Encodable {
        let method = "equip_skin"
        let texture_key: String
        let cape_id: String?
    }

    private struct EquipCapeRequest: Encodable {
        let method = "equip_cape"
        let cape_id: String?
    }

    var body: some View {
        ScrollView {
            Form {
                Text(tr("Скін активного Minecraft-акаунта")).font(.title2.bold())
                if let image {
                    Image(nsImage: image).resizable().interpolation(.none).scaledToFit()
                        .frame(height: 180)
                        .frame(maxWidth: .infinity)
                        .accessibilityLabel(Text(tr("Передперегляд скіна")))
                }
                Picker(tr("Модель"), selection: $variant) {
                    Text(tr("Класична")).tag("classic")
                    Text(tr("Тонкі руки")).tag("slim")
                }
                .disabled(busy)
                HStack {
                    Button(tr("Вибрати PNG…"), action: selectSkin).disabled(busy)
                    Button(tr("Застосувати")) {
                        guard let draftURL else { return }
                        Task {
                            await apply("upload_skin", ["path": draftURL.path, "variant": variant],
                                        success: tr("Скін Minecraft застосовано."))
                        }
                    }
                    .disabled(busy || !draftReady)
                    Button(tr("Скинути скін і плащ"), role: .destructive) { confirmReset = true }
                        .disabled(busy)
                }
                if isOnline && !capes.isEmpty {
                    Picker(tr("Плащ"), selection: $selectedCapeID) {
                        Text(tr("Без плаща")).tag("")
                        ForEach(capes) { cape in
                            Text(cape.name).tag(cape.id)
                        }
                    }
                    .disabled(busy)
                    .onChange(of: selectedCapeID) { _, next in
                        let current = capes.first(where: \.is_equipped)?.id ?? ""
                        guard next != current else { return }
                        Task { await equipCape(next.isEmpty ? nil : next) }
                    }
                }
                if isOnline && !skins.isEmpty {
                    Divider()
                    Text(tr("Бібліотека скінів")).font(.headline)
                    ForEach(skins.prefix(12)) { skin in
                        HStack {
                            let title = skin.name?.isEmpty == false ? skin.name! : String(skin.texture_key.prefix(8))
                            Text(skin.is_equipped ? "\(title) · \(tr("Активний"))" : title)
                            Spacer()
                            if !skin.is_equipped {
                                Button(tr("Надягти")) {
                                    Task { await equipSkin(skin) }
                                }
                                .disabled(busy)
                            }
                            if skin.source == "custom" && !skin.is_equipped {
                                Button(tr("Видалити"), role: .destructive) {
                                    Task { await removeSkin(skin) }
                                }
                                .disabled(busy)
                            }
                        }
                    }
                }
                if busy { ProgressView().controlSize(.small) }
                if !status.isEmpty { Text(status) }
                Button(tr("Закрити")) { dismiss() }.keyboardShortcut(.cancelAction)
            }
            .padding(24)
        }
        .frame(width: 500, height: 560)
        .task { await loadCurrent() }
        .onChange(of: variant) { if draftURL != nil { Task { await loadDraft() } } }
        .confirmationDialog(tr("Скинути скін і плащ?"), isPresented: $confirmReset) {
            Button(tr("Скинути"), role: .destructive) {
                Task { await apply("reset_skin", [:], success: tr("Скін Minecraft скинуто.")) }
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: {
            Text(tr("Minecraft повернеться до стандартного скіна."))
        }
    }

    private func selectSkin() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        draftURL = url
        draftReady = false
        Task { await loadDraft() }
    }

    @MainActor private func loadCurrent() async {
        busy = true
        defer { busy = false }
        do { try await refreshCurrent() }
        catch { status = error.localizedDescription }
    }

    @MainActor private func refreshCurrent() async throws {
        let active = try await core.call("current_skin_preview", as: Preview?.self)
        image = active.flatMap { NSImage(data: $0.preview) }
        if let active { variant = active.variant }
        let library = try await core.call("skin_library", as: SkinLibrary.self)
        isOnline = library.online
        skins = library.skins
        capes = library.capes
        selectedCapeID = library.capes.first(where: \.is_equipped)?.id ?? ""
    }

    @MainActor private func loadDraft() async {
        guard !busy, let draftURL else { return }
        busy = true
        draftReady = false
        defer { busy = false }
        do {
            let preview = try await core.call("preview_skin", ["path": draftURL.path, "variant": variant], as: Preview.self)
            image = NSImage(data: preview.preview)
            draftReady = image != nil
            status = draftURL.lastPathComponent
        } catch {
            image = nil
            status = error.localizedDescription
        }
    }

    @MainActor private func apply(_ method: String, _ arguments: [String: String], success: String) async {
        guard !busy else { return }
        busy = true
        status = ""
        defer { busy = false }
        do {
            _ = try await core.call(method, arguments, as: EmptyReply.self)
            await onSkinChanged()
            draftURL = nil
            draftReady = false
            try await refreshCurrent()
            status = success
        } catch { status = error.localizedDescription }
    }

    @MainActor private func equipSkin(_ skin: SkinEntry) async {
        guard !busy else { return }
        busy = true
        status = ""
        defer { busy = false }
        do {
            _ = try await core.send(EquipSkinRequest(texture_key: skin.texture_key, cape_id: skin.cape_id), as: EmptyReply.self)
            await onSkinChanged()
            try await refreshCurrent()
            status = tr("Скін Minecraft застосовано.")
        } catch { status = error.localizedDescription }
    }

    @MainActor private func removeSkin(_ skin: SkinEntry) async {
        guard !busy else { return }
        busy = true
        status = ""
        defer { busy = false }
        do {
            _ = try await core.call("remove_skin", ["texture_key": skin.texture_key], as: EmptyReply.self)
            try await refreshCurrent()
        } catch { status = error.localizedDescription }
    }

    @MainActor private func equipCape(_ capeID: String?) async {
        guard !busy else { return }
        busy = true
        status = ""
        defer { busy = false }
        do {
            _ = try await core.send(EquipCapeRequest(cape_id: capeID), as: EmptyReply.self)
            try await refreshCurrent()
            status = tr("Плащ оновлено.")
        } catch { status = error.localizedDescription }
    }
}
