import AppKit
import SwiftUI

struct PaletteProfileItem: Identifiable {
    let id: String
    let name: String
    let version: String
    let loader: String
    let running: Bool
    let quarantined: Bool
}

struct PaletteQuickItem: Identifiable, Hashable {
    let id: String
    let profileID: String
    let profileName: String
    let name: String
    let isServer: Bool
}

struct CommandPaletteView: View {
    let profiles: [PaletteProfileItem]
    let quickItems: [PaletteQuickItem]
    let selectedProfileID: String?
    let onOpenProfile: (String) -> Void
    let onLaunchProfile: (String) -> Void
    let onQuickPlay: (PaletteQuickItem) -> Void
    let onJoinAddress: (String, String) -> Void
    let onOpenDiscover: () -> Void
    let onCreateProfile: () -> Void

    @Environment(\.dismiss) private var dismiss
    @FocusState private var searchFocused: Bool
    @State private var query = ""
    @State private var targetProfileID = ""
    @State private var clipboardAddress: String?
    @State private var selectedIndex = 0

    private enum PaletteAction {
        case joinAddress(profileID: String, address: String)
        case openProfile(String)
        case quickPlay(PaletteQuickItem)
        case openDiscover
        case createProfile
    }

    private var paletteActions: [PaletteAction] {
        var actions: [PaletteAction] = []
        if let address = queryAddress ?? clipboardAddress, let target = activeProfile,
           !target.running && !target.quarantined {
            actions.append(.joinAddress(profileID: target.id, address: address))
        }
        actions.append(contentsOf: filteredProfiles.map { .openProfile($0.id) })
        actions.append(contentsOf: filteredQuickItems.map { .quickPlay($0) })
        actions.append(.openDiscover)
        actions.append(.createProfile)
        return actions
    }

    private var activeProfile: PaletteProfileItem? {
        profiles.first { $0.id == targetProfileID }
            ?? selectedProfileID.flatMap { id in profiles.first { $0.id == id } }
            ?? profiles.first { !$0.running && !$0.quarantined }
            ?? profiles.first
    }

    private var trimmedQuery: String {
        query.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var filteredProfiles: [PaletteProfileItem] {
        guard !trimmedQuery.isEmpty else { return Array(profiles.prefix(8)) }
        return profiles.filter {
            $0.name.localizedCaseInsensitiveContains(trimmedQuery)
                || $0.version.localizedCaseInsensitiveContains(trimmedQuery)
                || $0.loader.localizedCaseInsensitiveContains(trimmedQuery)
        }
    }

    private var filteredQuickItems: [PaletteQuickItem] {
        guard !trimmedQuery.isEmpty else { return Array(quickItems.prefix(6)) }
        return quickItems.filter {
            $0.name.localizedCaseInsensitiveContains(trimmedQuery)
                || $0.profileName.localizedCaseInsensitiveContains(trimmedQuery)
        }
    }

    private var queryAddress: String? {
        Self.looksLikeServerAddress(trimmedQuery) ? trimmedQuery : nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                TextField(tr("Пошук профілів, світів, серверів або введіть IP…"), text: $query)
                    .textFieldStyle(.plain)
                    .font(.title3)
                    .focused($searchFocused)
                    .onSubmit { submitPrimaryAction() }
                if !query.isEmpty {
                    Button {
                        query = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(10)
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 10))

            if let target = activeProfile, !profiles.isEmpty {
                HStack(spacing: 8) {
                    Text(tr("Профіль для запуску:"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Picker(tr("Профіль"), selection: $targetProfileID) {
                        ForEach(profiles) { item in
                            Text(item.name).tag(item.id)
                        }
                    }
                    .labelsHidden()
                    .frame(maxWidth: 240)
                    Spacer()
                    if target.running {
                        Text(tr("Запущено")).font(.caption).foregroundStyle(.orange)
                    }
                }
            }

            List {
                let joinCount = (queryAddress ?? clipboardAddress) != nil && activeProfile != nil && !(activeProfile?.running == true || activeProfile?.quarantined == true) ? 1 : 0
                let profileBase = joinCount
                let quickBase = profileBase + filteredProfiles.count
                let actionBase = quickBase + filteredQuickItems.count

                if let address = queryAddress ?? clipboardAddress, let target = activeProfile {
                    let isSelected = joinCount == 1 && selectedIndex == 0
                    Section(tr("Швидкий вхід на сервер")) {
                        Button {
                            dismiss()
                            onJoinAddress(target.id, address)
                        } label: {
                            Label(
                                queryAddress != nil
                                    ? tr("Приєднатися до {0}", address)
                                    : tr("Вставити й підключитись: {0}", address),
                                systemImage: "network"
                            )
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, 4)
                            .padding(.horizontal, 6)
                            .background(isSelected ? Color.accentColor.opacity(0.16) : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                        }
                        .buttonStyle(.plain)
                        .disabled(target.running || target.quarantined)
                    }
                }

                if !filteredProfiles.isEmpty {
                    Section(tr("Профілі")) {
                        ForEach(Array(filteredProfiles.enumerated()), id: \.element.id) { idx, item in
                            let rowIndex = profileBase + idx
                            HStack {
                                Button {
                                    dismiss()
                                    onOpenProfile(item.id)
                                } label: {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(item.name).fontWeight(.medium)
                                        Text("\(item.loader) \(item.version)")
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)

                                Button(item.running ? tr("Запущено") : tr("Грати"), systemImage: "play.fill") {
                                    dismiss()
                                    onLaunchProfile(item.id)
                                }
                                .buttonStyle(.borderedProminent)
                                .controlSize(.small)
                                .disabled(item.running || item.quarantined)
                            }
                            .padding(.vertical, 3)
                            .padding(.horizontal, 6)
                            .background(selectedIndex == rowIndex ? Color.accentColor.opacity(0.16) : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                        }
                    }
                }

                if !filteredQuickItems.isEmpty {
                    Section(tr("Швидкий перехід")) {
                        ForEach(Array(filteredQuickItems.enumerated()), id: \.element.id) { idx, entry in
                            let rowIndex = quickBase + idx
                            Button {
                                dismiss()
                                onQuickPlay(entry)
                            } label: {
                                HStack {
                                    Label(entry.name, systemImage: entry.isServer ? "network" : "globe")
                                    Spacer()
                                    Text(entry.profileName)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                .contentShape(Rectangle())
                                .padding(.vertical, 3)
                                .padding(.horizontal, 6)
                                .background(selectedIndex == rowIndex ? Color.accentColor.opacity(0.16) : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                Section(tr("Дії")) {
                    Button {
                        dismiss()
                        onOpenDiscover()
                    } label: {
                        Label(tr("Відкрити Каталог"), systemImage: "safari")
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, 3)
                            .padding(.horizontal, 6)
                            .background(selectedIndex == actionBase ? Color.accentColor.opacity(0.16) : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)

                    Button {
                        dismiss()
                        onCreateProfile()
                    } label: {
                        Label(tr("Новий профіль"), systemImage: "plus.square")
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, 3)
                            .padding(.horizontal, 6)
                            .background(selectedIndex == actionBase + 1 ? Color.accentColor.opacity(0.16) : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                }
            }
            .listStyle(.inset)

            HStack {
                Text("⌘K · ↑↓ · Enter · Esc")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Spacer()
                Button(tr("Закрити")) { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
        }
        .padding(16)
        .frame(width: 560, height: 460)
        .onChange(of: query) { _, _ in selectedIndex = 0 }
        .onKeyPress(.upArrow) {
            let count = paletteActions.count
            guard count > 0 else { return .ignored }
            selectedIndex = (selectedIndex - 1 + count) % count
            return .handled
        }
        .onKeyPress(.downArrow) {
            let count = paletteActions.count
            guard count > 0 else { return .ignored }
            selectedIndex = (selectedIndex + 1) % count
            return .handled
        }
        .onAppear {
            selectedIndex = 0
            if targetProfileID.isEmpty || !profiles.contains(where: { $0.id == targetProfileID }) {
                targetProfileID = activeProfile?.id ?? ""
            }
            if let paste = NSPasteboard.general.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines),
               Self.looksLikeServerAddress(paste) {
                clipboardAddress = paste
            }
            searchFocused = true
        }
    }

    private func submitPrimaryAction() {
        let actions = paletteActions
        guard actions.indices.contains(selectedIndex) else { return }
        dismiss()
        switch actions[selectedIndex] {
        case .joinAddress(let profileID, let address):
            onJoinAddress(profileID, address)
        case .openProfile(let id):
            onOpenProfile(id)
        case .quickPlay(let entry):
            onQuickPlay(entry)
        case .openDiscover:
            onOpenDiscover()
        case .createProfile:
            onCreateProfile()
        }
    }

    static func looksLikeServerAddress(_ value: String) -> Bool {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              trimmed.count <= 253,
              !trimmed.contains("://"),
              !trimmed.contains("/"),
              trimmed.rangeOfCharacter(from: .whitespacesAndNewlines) == nil else {
            return false
        }
        let host = trimmed.split(separator: ":", maxSplits: 1).first.map(String.init) ?? trimmed
        if host.lowercased() == "localhost" { return true }
        guard host.contains("."), !host.hasPrefix("."), !host.hasSuffix(".") else { return false }
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: ".-"))
        return host.unicodeScalars.allSatisfy { allowed.contains($0) }
    }
}
