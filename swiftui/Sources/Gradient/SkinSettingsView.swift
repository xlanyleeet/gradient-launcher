import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct SkinSettingsView: View {
    let core: CoreClient
    let playerName: String
    let back: () -> Void
    let onSkinChanged: @MainActor () async -> Void

    @State private var variant = "classic"
    @State private var confirmReset = false
    @State private var skinToDelete: SkinEntry?
    @State private var isSkinDropTargeted = false
    @State private var busy = false
    @State private var status = ""
    @State private var statusIsError = false
    @State private var statusDismissTask: Task<Void, Never>?
    @State private var activePlayerName = ""
    @State private var activeTextureData: Data?
    @State private var activeCapeTextureData: Data?
    @State private var draftURL: URL?
    @State private var draftReady = false
    @State private var isOnline = false
    @State private var skins: [SkinEntry] = []
    @State private var capes: [CapeEntry] = []
    @State private var savedExpanded = true
    @State private var capesExpanded = true
    @State private var sectionExpanded: [String: Bool] = [:]

    private struct Preview: Decodable {
        let preview: Data
        let texture: Data?
        let variant: String
        let player_name: String?
        let cape_texture: Data?
    }

    private struct SkinEntry: Decodable, Identifiable {
        let texture_key: String
        let name: String?
        let section: String?
        let variant: String
        let cape_id: String?
        let source: String
        let is_equipped: Bool
        let preview: Data?
        let texture: Data?
        var id: String { texture_key }
    }

    private struct CapeEntry: Decodable, Identifiable {
        let id: String
        let name: String
        let is_equipped: Bool
        let preview: Data?
        let texture: Data?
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

    private var customSkins: [SkinEntry] {
        skins.filter { $0.source == "custom" || $0.source == "custom_external" }
    }

    private var groupedDefaultSections: [(title: String, items: [SkinEntry])] {
        let defaults = skins.filter { $0.source != "custom" && $0.source != "custom_external" }
        var order: [String] = []
        var map: [String: [SkinEntry]] = [:]
        for item in defaults {
            let key = item.section.flatMap { $0.isEmpty ? nil : $0 } ?? tr("Усталені скіни")
            if map[key] == nil { order.append(key) }
            map[key, default: []].append(item)
        }
        return order.map { ($0, map[$0] ?? []) }
    }

    var body: some View {
        HStack(alignment: .top, spacing: 24) {
            leftStage
            rightLibrary
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .overlay(alignment: .bottom) {
            statusToast
        }
        .toolbar {
            ToolbarItem(placement: .navigation) {
                Button(tr("Назад"), systemImage: "chevron.left", action: back)
                    .labelStyle(.iconOnly)
                    .accessibilityLabel(Text(tr("Назад")))
            }
        }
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
        .alert(tr("Видалити скін?"), isPresented: Binding(
            get: { skinToDelete != nil },
            set: { if !$0 { skinToDelete = nil } }
        ), presenting: skinToDelete) { skin in
            Button(tr("Видалити"), role: .destructive) {
                Task { await removeSkin(skin) }
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { skin in
            Text(skin.name ?? tr("Збережений скін"))
        }
    }

    private var leftStage: some View {
        ScrollView {
            VStack(spacing: 12) {
            Text(tr("Вибір скіна"))
                .font(.title2.bold())
                .frame(maxWidth: .infinity, alignment: .leading)

            let displayName = activePlayerName.isEmpty ? playerName : activePlayerName
            if !displayName.isEmpty {
                Text(displayName)
                    .font(.subheadline.weight(.semibold))
                    .padding(.horizontal, 12)
                    .padding(.vertical, 5)
                    .background(.quaternary, in: Capsule())
            }

            SkinModel3DView(
                skinTextureData: activeTextureData,
                capeTextureData: activeCapeTextureData,
                isSlim: variant == "slim"
            )
            .frame(height: 330)
            .frame(maxWidth: .infinity)
            .background(
                LinearGradient(
                    colors: [.clear, .primary.opacity(0.06)],
                    startPoint: .top,
                    endPoint: .bottom
                ),
                in: RoundedRectangle(cornerRadius: 16)
            )
            .accessibilityLabel(Text(tr("Передперегляд скіна")))

            Label(tr("Перетягніть для обертання"), systemImage: "arrow.left.and.right")
                .font(.caption)
                .foregroundStyle(.secondary)

            Picker(tr("Модель"), selection: $variant) {
                Text(tr("Класична")).tag("classic")
                Text(tr("Тонкі руки")).tag("slim")
            }
            .pickerStyle(.segmented)
            .disabled(busy)

            if draftReady, let draftURL {
                Button(tr("Застосувати")) {
                    Task {
                        await apply("upload_skin", ["path": draftURL.path, "variant": variant],
                                    success: tr("Скін Minecraft застосовано."))
                    }
                }
                .buttonStyle(.borderedProminent)
                .frame(maxWidth: .infinity)
                .disabled(busy)
            }

            Button(tr("Вибрати PNG…"), systemImage: "square.and.pencil", action: selectSkin)
                .frame(maxWidth: .infinity)
                .disabled(busy)

            Button(tr("Скинути скін і плащ"), role: .destructive) { confirmReset = true }
                .controlSize(.small)
                .disabled(busy)

                if busy { ProgressView().controlSize(.small) }
            }
        }
        .frame(width: 280)
    }

    @ViewBuilder private var statusToast: some View {
        if !status.isEmpty {
            HStack(spacing: 8) {
                Image(systemName: statusIsError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                    .foregroundStyle(statusIsError ? .red : .green)
                Text(status)
                    .font(.callout.weight(.medium))
                if statusIsError {
                    Button {
                        showStatus("")
                    } label: {
                        Image(systemName: "xmark")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(tr("Закрити")))
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .background(.regularMaterial, in: Capsule())
            .overlay(
                Capsule()
                    .stroke(statusIsError ? Color.red.opacity(0.4) : Color.primary.opacity(0.12))
            )
            .shadow(color: .black.opacity(0.16), radius: 8, y: 3)
            .padding(.bottom, 16)
            .transition(.move(edge: .bottom).combined(with: .opacity))
        }
    }

    private var rightLibrary: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                DisclosureGroup(tr("Збережені скіни"), isExpanded: $savedExpanded) {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 118, maximum: 140), spacing: 12)], spacing: 12) {
                        addSkinCard
                        ForEach(customSkins) { skin in
                            skinCard(skin)
                        }
                    }
                    .padding(.top, 8)
                }

                if isOnline {
                    ForEach(groupedDefaultSections, id: \.title) { section in
                        DisclosureGroup(
                            section.title,
                            isExpanded: Binding(
                                get: { sectionExpanded[section.title] ?? true },
                                set: { sectionExpanded[section.title] = $0 }
                            )
                        ) {
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 118, maximum: 140), spacing: 12)], spacing: 12) {
                                ForEach(section.items) { skin in
                                    skinCard(skin)
                                }
                            }
                            .padding(.top, 8)
                        }
                    }

                    if !capes.isEmpty {
                        DisclosureGroup(tr("Плащі"), isExpanded: $capesExpanded) {
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 118, maximum: 140), spacing: 12)], spacing: 12) {
                                noCapeCard
                                ForEach(capes) { cape in
                                    capeCard(cape)
                                }
                            }
                            .padding(.top, 8)
                        }
                    }
                }
            }
            .padding(.bottom, 24)
        }
    }

    private var addSkinCard: some View {
        Button(action: selectSkin) {
            VStack(spacing: 8) {
                Image(systemName: "plus")
                    .font(.title2)
                Text(tr("Додати скін"))
                    .font(.caption.weight(.semibold))
                Text(tr("Перетягніть сюди"))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity)
            .frame(height: 158)
            .background((isSkinDropTargeted ? Color.accentColor.opacity(0.12) : Color.secondary.opacity(0.12)), in: RoundedRectangle(cornerRadius: 12))
            .overlay(
                RoundedRectangle(cornerRadius: 12)
                    .strokeBorder(style: StrokeStyle(lineWidth: isSkinDropTargeted ? 2 : 1, dash: [5]))
                    .foregroundStyle(isSkinDropTargeted ? Color.accentColor : .secondary.opacity(0.45))
            )
        }
        .buttonStyle(.plain)
        .disabled(busy)
        .onDrop(of: [.fileURL], isTargeted: $isSkinDropTargeted) { providers in
            handleSkinDrop(providers)
        }
    }

    private func skinCard(_ skin: SkinEntry) -> some View {
        let title = skin.name.flatMap { $0.isEmpty ? nil : $0 } ?? String(skin.texture_key.prefix(8))
        return ZStack(alignment: .topTrailing) {
            Button {
                Task { await equipSkin(skin) }
            } label: {
                VStack(spacing: 6) {
                    Group {
                        if let data = skin.preview, let img = NSImage(data: data) {
                            Image(nsImage: img)
                                .resizable()
                                .interpolation(.none)
                                .scaledToFit()
                        } else {
                            Image(systemName: "person.fill")
                                .font(.title)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .frame(height: 116)
                    Text(title)
                        .font(.caption)
                        .lineLimit(1)
                }
                .padding(8)
                .frame(maxWidth: .infinity)
                .frame(height: 158)
                .background(.quaternary.opacity(0.55), in: RoundedRectangle(cornerRadius: 12))
                .overlay(
                    RoundedRectangle(cornerRadius: 12)
                        .stroke(skin.is_equipped ? Color.accentColor : Color.clear, lineWidth: 2)
                )
            }
            .buttonStyle(.plain)
            .disabled(busy || skin.is_equipped)

            if skin.is_equipped {
                Image(systemName: "checkmark.circle.fill")
                    .symbolRenderingMode(.hierarchical)
                    .foregroundStyle(Color.accentColor)
                    .padding(6)
            } else if skin.source == "custom" {
                Button {
                    skinToDelete = skin
                } label: {
                    Image(systemName: "trash.circle.fill")
                        .foregroundStyle(.white, Color.red)
                }
                .buttonStyle(.plain)
                .padding(6)
                .disabled(busy)
                .help(tr("Видалити"))
                .accessibilityLabel(Text(tr("Видалити")))
            }
        }
    }

    private var noCapeCard: some View {
        let equipped = capes.allSatisfy { !$0.is_equipped }
        return ZStack(alignment: .topTrailing) {
            Button {
                Task { await equipCape(nil) }
            } label: {
                VStack(spacing: 8) {
                    Image(systemName: "nosign")
                        .font(.title2)
                        .foregroundStyle(.secondary)
                        .frame(height: 100)
                    Text(tr("Без плаща"))
                        .font(.caption)
                        .lineLimit(1)
                }
                .padding(8)
                .frame(maxWidth: .infinity)
                .frame(height: 146)
                .background(.quaternary.opacity(0.55), in: RoundedRectangle(cornerRadius: 12))
                .overlay(
                    RoundedRectangle(cornerRadius: 12)
                        .stroke(equipped ? Color.accentColor : Color.clear, lineWidth: 2)
                )
            }
            .buttonStyle(.plain)
            .disabled(busy || equipped)

            if equipped {
                Image(systemName: "checkmark.circle.fill")
                    .symbolRenderingMode(.hierarchical)
                    .foregroundStyle(Color.accentColor)
                    .padding(6)
            }
        }
    }

    private func capeCard(_ cape: CapeEntry) -> some View {
        ZStack(alignment: .topTrailing) {
            Button {
                Task { await equipCape(cape.id) }
            } label: {
                VStack(spacing: 6) {
                    Group {
                        if let data = cape.preview, let img = NSImage(data: data) {
                            Image(nsImage: img)
                                .resizable()
                                .interpolation(.none)
                                .scaledToFit()
                        } else {
                            Image(systemName: "shield")
                                .font(.title2)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .frame(height: 100)
                    Text(cape.name)
                        .font(.caption)
                        .lineLimit(1)
                }
                .padding(8)
                .frame(maxWidth: .infinity)
                .frame(height: 146)
                .background(.quaternary.opacity(0.55), in: RoundedRectangle(cornerRadius: 12))
                .overlay(
                    RoundedRectangle(cornerRadius: 12)
                        .stroke(cape.is_equipped ? Color.accentColor : Color.clear, lineWidth: 2)
                )
            }
            .buttonStyle(.plain)
            .disabled(busy || cape.is_equipped)

            if cape.is_equipped {
                Image(systemName: "checkmark.circle.fill")
                    .foregroundStyle(.white, Color.accentColor)
                    .padding(6)
            }
        }
    }

    private func handleSkinDrop(_ providers: [NSItemProvider]) -> Bool {
        for provider in providers where provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
            provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
                let url: URL? = if let data = item as? Data {
                    URL(dataRepresentation: data, relativeTo: nil)
                } else {
                    item as? URL
                }
                guard let url, url.pathExtension.lowercased() == "png" else { return }
                Task { @MainActor in
                    draftURL = url
                    draftReady = false
                    await loadDraft()
                }
            }
            return true
        }
        return false
    }

    private func selectSkin() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        draftURL = url
        draftReady = false
        Task { await loadDraft() }
    }

    @MainActor private func showStatus(_ message: String, isError: Bool = false) {
        statusDismissTask?.cancel()
        statusDismissTask = nil
        withAnimation(.easeInOut(duration: 0.2)) {
            status = message
            statusIsError = isError
        }
        if !isError && !message.isEmpty {
            statusDismissTask = Task {
                try? await Task.sleep(for: .seconds(3))
                guard !Task.isCancelled else { return }
                withAnimation(.easeInOut(duration: 0.2)) {
                    status = ""
                }
            }
        }
    }

    @MainActor private func loadCurrent() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do { try await refreshCurrent() }
        catch { showStatus(error.localizedDescription, isError: true) }
    }

    @MainActor private func refreshCurrent(preferredTexture: Data? = nil, preferredVariant: String? = nil) async throws {
        async let activeCall = core.call("current_skin_preview", as: Preview?.self)
        async let libraryCall = core.call("skin_library", as: SkinLibrary.self)
        let (active, library) = try await (activeCall, libraryCall)
        isOnline = library.online
        skins = library.skins
        capes = library.capes

        let equippedSkin = library.skins.first(where: \.is_equipped)
        if let preferredVariant {
            variant = preferredVariant
        } else if let equippedSkin {
            variant = equippedSkin.variant
        } else if let active {
            variant = active.variant
        }

        if let preferredTexture {
            activeTextureData = preferredTexture
        } else if let tex = equippedSkin?.texture {
            activeTextureData = tex
        } else if let active {
            activeTextureData = active.texture ?? active.preview
        }

        if let active {
            activeCapeTextureData = active.cape_texture
            if let name = active.player_name, !name.isEmpty {
                activePlayerName = name
            }
        }
    }

    @MainActor private func loadDraft() async {
        guard let draftURL, !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let preview = try await core.call("preview_skin", ["path": draftURL.path, "variant": variant], as: Preview.self)
            activeTextureData = preview.texture ?? preview.preview
            draftReady = true
            showStatus("")
        } catch {
            draftReady = false
            showStatus(error.localizedDescription, isError: true)
        }
    }

    @MainActor private func apply(_ method: String, _ arguments: [String: String], success: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            _ = try await core.call(method, arguments, as: EmptyReply.self)
            draftURL = nil
            draftReady = false
            try await refreshCurrent()
            await onSkinChanged()
            showStatus(success)
        } catch { showStatus(error.localizedDescription, isError: true) }
    }

    @MainActor private func equipSkin(_ skin: SkinEntry) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            _ = try await core.send(EquipSkinRequest(texture_key: skin.texture_key, cape_id: skin.cape_id), as: EmptyReply.self)
            draftURL = nil
            draftReady = false
            variant = skin.variant
            if let tex = skin.texture {
                activeTextureData = tex
            }
            try await refreshCurrent(preferredTexture: skin.texture, preferredVariant: skin.variant)
            await onSkinChanged()
            showStatus(tr("Скін Minecraft застосовано."))
        } catch { showStatus(error.localizedDescription, isError: true) }
    }

    @MainActor private func removeSkin(_ skin: SkinEntry) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            _ = try await core.call("remove_skin", ["texture_key": skin.texture_key], as: EmptyReply.self)
            try await refreshCurrent()
            showStatus(tr("Скін видалено."))
        } catch { showStatus(error.localizedDescription, isError: true) }
    }

    @MainActor private func equipCape(_ capeID: String?) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            _ = try await core.send(EquipCapeRequest(cape_id: capeID), as: EmptyReply.self)
            try await refreshCurrent()
            await onSkinChanged()
            showStatus(tr("Плащ оновлено."))
        } catch { showStatus(error.localizedDescription, isError: true) }
    }
}
