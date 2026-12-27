import AppKit
import SwiftUI

struct ProfileFilesView: View {
    let core: CoreClient
    let profileID: String
    let refresh: Int
    let editableProfile: Bool

    private struct Entry: Decodable, Identifiable {
        let name: String
        let path: String
        let type: String
        let size: UInt64?
        let readOnly: Bool
        var id: String { path }
    }

    @State private var entries: [Entry] = []
    @State private var directory = ""
    @State private var search = ""
    @State private var selected: Entry?
    @State private var preview = ""
    @State private var original: String?
    @State private var editStatus = ""
    @State private var status = ""
    // Текст останньої помилки: лише він показується червоним, а не будь-який статус.
    @State private var failure = ""
    @State private var busy = false

    private var visibleEntries: [Entry] {
        let query = search.trimmingCharacters(in: .whitespacesAndNewlines)
        let sorted = entries.sorted { lhs, rhs in
            if (lhs.type == "directory") != (rhs.type == "directory") {
                return lhs.type == "directory"
            }
            return lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
        }
        guard !query.isEmpty else { return sorted }
        return sorted.filter { $0.name.localizedCaseInsensitiveContains(query) }
    }

    private var breadcrumbParts: [(label: String, path: String)] {
        let segments = directory.split(separator: "/").map(String.init)
        var result: [(String, String)] = []
        var current = ""
        for segment in segments {
            current = current.isEmpty ? segment : "\(current)/\(segment)"
            result.append((segment, current))
        }
        return result
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Button {
                    let parent = directory.split(separator: "/").dropLast().joined(separator: "/")
                    Task { await load(parent) }
                } label: {
                    Image(systemName: "arrow.up")
                }
                .help(tr("На рівень вище"))
                .accessibilityLabel(Text(tr("На рівень вище")))
                .disabled(directory.isEmpty || busy)

                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        breadcrumbButton(label: tr("Корінь"), targetPath: "", isCurrent: directory.isEmpty)
                        ForEach(breadcrumbParts, id: \.path) { part in
                            Image(systemName: "chevron.right")
                                .font(.caption2)
                                .foregroundStyle(.tertiary)
                            breadcrumbButton(label: part.label, targetPath: part.path, isCurrent: part.path == directory)
                        }
                    }
                }

                TextField(tr("Пошук файлів"), text: $search)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 190)

                Button {
                    Task { await openProfileFolder() }
                } label: {
                    Image(systemName: "folder")
                }
                .help(tr("Відкрити папку профілю"))
                .accessibilityLabel(Text(tr("Відкрити папку профілю")))

                Button {
                    Task { await load(directory) }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .help(tr("Оновити список"))
                .accessibilityLabel(Text(tr("Оновити список")))
                .disabled(busy)
            }

            if busy { ProgressView().controlSize(.small) }
            if !status.isEmpty { Text(status).foregroundStyle(status == failure ? Color.red : Color.secondary) }

            if visibleEntries.isEmpty && !busy {
                emptyStateCard
            } else {
                VStack(spacing: 6) {
                    ForEach(visibleEntries) { entry in
                        fileRow(entry)
                    }
                }
            }
        }
        .task(id: refresh) { await load(directory) }
        .sheet(item: $selected) { entry in
            VStack(alignment: .leading, spacing: 12) {
                Text(entry.name).font(.headline)
                if original != nil && !entry.readOnly && editableProfile {
                    TextEditor(text: $preview)
                        .font(.system(.body, design: .monospaced))
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .accessibilityLabel(Text(tr("Вміст файлу")))
                } else {
                    ScrollView {
                        Text(preview).font(.system(.body, design: .monospaced)).textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                if !editStatus.isEmpty { Text(editStatus).foregroundStyle(.red) }
                HStack {
                    Spacer()
                    Button(tr("Закрити")) { selected = nil }.keyboardShortcut(.cancelAction)
                    Button(tr("Зберегти копію")) { save(entry) }.disabled(busy)
                    if let original, !entry.readOnly && editableProfile {
                        Button(tr("Зберегти зміни")) { saveText(entry, before: original) }
                            .keyboardShortcut(.defaultAction)
                            .disabled(busy || preview == original)
                    }
                }
            }
            .padding(24)
            .frame(minWidth: 520, idealWidth: 680, minHeight: 380, idealHeight: 500)
        }
    }

    @ViewBuilder
    private func breadcrumbButton(label: String, targetPath: String, isCurrent: Bool) -> some View {
        Button {
            guard !isCurrent else { return }
            Task { await load(targetPath) }
        } label: {
            Text(label)
                .fontWeight(isCurrent ? .semibold : .regular)
                .foregroundStyle(isCurrent ? .primary : .secondary)
                .padding(.horizontal, 6)
                .padding(.vertical, 3)
        }
        .buttonStyle(.plain)
        .disabled(busy || isCurrent)
    }

    private func fileRow(_ entry: Entry) -> some View {
        Button {
            Task { await open(entry) }
        } label: {
            HStack(spacing: 12) {
                Image(systemName: iconName(for: entry))
                    .foregroundStyle(entry.type == "directory" ? Color.accentColor : Color.secondary)
                    .frame(width: 18)
                Text(entry.name)
                    .fontWeight(entry.type == "directory" ? .semibold : .regular)
                    .lineLimit(1)
                Spacer(minLength: 8)
                if entry.type == "directory" {
                    Image(systemName: "chevron.right")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                } else {
                    if entry.readOnly {
                        Text(tr("Тільки читання"))
                            .font(.caption2)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(.quaternary, in: Capsule())
                            .foregroundStyle(.secondary)
                    }
                    if let size = entry.size {
                        Text(formatBytes(size))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(.quaternary.opacity(0.35))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .stroke(.separator.opacity(0.45))
            )
        }
        .buttonStyle(.plain)
        .disabled(busy || entry.type == "symlink")
    }

    private var emptyStateCard: some View {
        let hasAny = !entries.isEmpty
        return VStack(spacing: 10) {
            Image(systemName: hasAny ? "magnifyingglass" : "folder")
                .font(.system(size: 28))
                .foregroundStyle(.secondary)
            Text(hasAny ? tr("Нічого не знайдено.") : tr("Порожня папка."))
                .font(.headline)
            if hasAny {
                Button(tr("Скинути фільтри")) { search = "" }
            } else {
                Text(tr("У цій папці немає файлів або підпапок."))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 420)
                if !directory.isEmpty {
                    Button(tr("На рівень вище")) {
                        let parent = directory.split(separator: "/").dropLast().joined(separator: "/")
                        Task { await load(parent) }
                    }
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

    private func iconName(for entry: Entry) -> String {
        if entry.type == "directory" { return "folder" }
        switch URL(fileURLWithPath: entry.name).pathExtension.lowercased() {
        case "json", "json5", "toml", "cfg", "conf", "properties", "yml", "yaml", "ini":
            return "curlybraces"
        case "log", "txt", "md":
            return "doc.text"
        case "jar", "zip", "gz", "tar", "mrpack":
            return "doc.zipper"
        case "png", "jpg", "jpeg", "webp", "gif":
            return "photo"
        default:
            return "doc"
        }
    }

    private func formatBytes(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }

    @MainActor private func openProfileFolder() async {
        do {
            let path = try await core.call("profile_folder", ["id": profileID], as: String.self)
            if !SafeURL.openDirectory(path) {
                failure = tr("Не вдалося відкрити папку профілю.")
                status = failure
            }
        } catch {
            failure = error.localizedDescription
            status = failure
        }
    }

    @MainActor private func load(_ path: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            entries = try await core.call("files", ["id": profileID, "path": path], as: [Entry].self)
            if directory != path { search = "" }
            directory = path
            status = ""
        } catch {
            failure = error.localizedDescription
            status = failure
        }
    }

    @MainActor private func open(_ entry: Entry) async {
        if entry.type == "directory" {
            await load(entry.path)
            return
        }
        guard !busy, entry.type == "file" else { return }
        busy = true
        defer { busy = false }
        original = nil
        editStatus = ""
        do {
            preview = try await core.call("preview_file", ["id": profileID, "path": entry.path], as: String.self)
            original = preview
        } catch { preview = error.localizedDescription }
        selected = entry
    }

    private func save(_ entry: Entry) {
        guard !busy else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = entry.name
        guard panel.runModal() == .OK, let destination = panel.url else { return }
        Task {
            guard !busy else { return }
            busy = true
            defer { busy = false }
            do {
                _ = try await core.call("copy_file", ["id": profileID, "path": entry.path,
                                                     "destination": destination.path], as: EmptyReply.self)
                selected = nil
                status = tr("Копію файлу збережено.")
            } catch { editStatus = error.localizedDescription }
        }
    }

    private func saveText(_ entry: Entry, before: String) {
        guard !busy else { return }
        Task {
            guard !busy else { return }
            busy = true
            defer { busy = false }
            do {
                _ = try await core.call("save_profile_text", [
                    "id": profileID, "path": entry.path, "before": before, "text": preview
                ], as: EmptyReply.self)
                selected = nil
                status = tr("Файл збережено.")
            } catch { editStatus = error.localizedDescription }
        }
    }
}
