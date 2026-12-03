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
                if let address = queryAddress ?? clipboardAddress, let target = activeProfile {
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
                        }
                        .buttonStyle(.plain)
                        .disabled(target.running || target.quarantined)
                    }
                }

                if !filteredProfiles.isEmpty {
                    Section(tr("Профілі")) {
                        ForEach(filteredProfiles) { item in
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
                        }
                    }
                }

                if !filteredQuickItems.isEmpty {
                    Section(tr("Швидкий перехід")) {
                        ForEach(filteredQuickItems) { entry in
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
                    }
                    .buttonStyle(.plain)

                    Button {
                        dismiss()
                        onCreateProfile()
                    } label: {
                        Label(tr("Новий профіль"), systemImage: "plus.square")
                    }
                    .buttonStyle(.plain)
                }
            }
            .listStyle(.inset)

            HStack {
                Text("⌘K · Esc")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Spacer()
                Button(tr("Закрити")) { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
        }
        .padding(16)
        .frame(width: 560, height: 460)
        .onAppear {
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
        if let address = queryAddress, let target = activeProfile, !target.running && !target.quarantined {
            dismiss()
            onJoinAddress(target.id, address)
            return
        }
        if let firstProfile = filteredProfiles.first {
            dismiss()
            onOpenProfile(firstProfile.id)
            return
        }
        if let firstQuick = filteredQuickItems.first {
            dismiss()
            onQuickPlay(firstQuick)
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
