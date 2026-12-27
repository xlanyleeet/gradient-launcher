import AppKit
import SwiftUI

@MainActor
private final class ServerPingCache {
    static let shared = ServerPingCache()
    private let ttl: TimeInterval = 45
    private var entries: [String: (timestamp: Date, ping: ProfileServersView.ServerPing?)] = [:]

    func get(_ address: String) -> ProfileServersView.ServerPing?? {
        let key = address.lowercased()
        guard let entry = entries[key], Date().timeIntervalSince(entry.timestamp) < ttl else { return nil }
        return .some(entry.ping)
    }

    func set(_ address: String, ping: ProfileServersView.ServerPing?) {
        entries[address.lowercased()] = (Date(), ping)
    }

    func invalidate(_ address: String) {
        entries.removeValue(forKey: address.lowercased())
    }
}

struct ProfileServersView: View {
    let core: CoreClient
    let profileID: String
    let canPlay: Bool
    let refresh: Int

    private struct Entry: Decodable, Identifiable {
        let id: String
        let name: String
        let address: String
        let editable: Bool
    }

    fileprivate struct ServerPing: Decodable {
        let motd: String?
        let online: Int?
        let max: Int?
        let ping: Int64?
        let version: String?
        let favicon_png: Data?
    }

    private struct Edit: Identifiable {
        let id = UUID()
        let server: String?
        var name: String
        var address: String
    }

    @State private var entries: [Entry] = []
    @State private var pings: [String: ServerPing] = [:]
    @State private var failedPings: Set<String> = []
    @State private var editor: Edit?
    @State private var pendingRemoval: Entry?
    @State private var status = ""
    // Текст останньої помилки: лише він показується червоним, а не будь-який статус.
    @State private var failure = ""
    @State private var busy = false
    @State private var pingTask: Task<Void, Never>?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Button(tr("Додати сервер"), systemImage: "plus") { editor = Edit(server: nil, name: "", address: "") }
                    .disabled(busy || !canPlay)
                Button(tr("Оновити список"), systemImage: "arrow.clockwise") {
                    Task { await run { try await load(forceRefresh: true) } }
                }
                .disabled(busy || entries.isEmpty)
            }
            if entries.isEmpty && !busy && status.isEmpty { Text(tr("Серверів ще немає.")) }
            if busy { ProgressView().controlSize(.small) }
            if !status.isEmpty { Text(status).foregroundStyle(status == failure ? Color.red : Color.secondary) }
            ForEach(entries) { server in
                serverCard(server)
            }
        }
        .task(id: refresh) { await run { try await load() } }
        .onDisappear { pingTask?.cancel(); pingTask = nil }
        .sheet(item: $editor) { entry in
            ServerEditor(name: entry.name, address: entry.address) { name, address in
                editor = nil
                var arguments = ["name": name, "address": address]
                arguments["server"] = entry.server
                send("save_server", arguments)
            }
        }
        .alert(tr("Видалити сервер?"), isPresented: Binding(
            get: { pendingRemoval != nil },
            set: { if !$0 { pendingRemoval = nil } }
        ), presenting: pendingRemoval) { entry in
            Button(tr("Видалити"), role: .destructive) { send("remove_server", ["server": entry.id]) }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { Text($0.name) }
    }

    private func serverCard(_ server: Entry) -> some View {
        let info = pings[server.id]
        let isOffline = info == nil && failedPings.contains(server.id)
        return HStack(alignment: .center, spacing: 14) {
            Group {
                if let data = info?.favicon_png, let icon = NSImage(data: data) {
                    Image(nsImage: icon)
                        .resizable()
                        .interpolation(.none)
                        .scaledToFill()
                } else {
                    Image(systemName: "globe")
                        .font(.title3)
                        .foregroundStyle(.secondary)
                }
            }
            .frame(width: 48, height: 48)
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
            .clipShape(RoundedRectangle(cornerRadius: 8))

            VStack(alignment: .leading, spacing: 3) {
                Text(server.name).font(.headline).lineLimit(1)
                if server.name.caseInsensitiveCompare(server.address) != .orderedSame {
                    Text(server.address)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
                if let version = info?.version, !version.isEmpty {
                    Text(version.trimmingCharacters(in: .whitespacesAndNewlines))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                if let motd = info?.motd {
                    let cleaned = cleanMotd(motd)
                    if !cleaned.isEmpty {
                        Text(cleaned)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            VStack(alignment: .trailing, spacing: 8) {
                HStack(spacing: 6) {
                    Circle()
                        .fill(info != nil ? Color.green : (isOffline ? Color.secondary : Color.gray.opacity(0.6)))
                        .frame(width: 8, height: 8)
                    if let info {
                        let players = info.online.flatMap { on in info.max.map { "\(on)/\($0)" } } ?? tr("Онлайн")
                        Text(players).font(.caption).foregroundStyle(.secondary)
                        if let ms = info.ping {
                            Text("· \(tr("{0} мс", String(ms)))")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(pingColor(ms))
                        }
                    } else {
                        Text(isOffline ? tr("Офлайн") : tr("Перевіряємо…"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                HStack(spacing: 6) {
                    Button(tr("Приєднатися"), systemImage: "play.fill") {
                        send("join_server", ["server": server.id])
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(busy || !canPlay)

                    Menu {
                        Button(tr("Копіювати IP"), systemImage: "doc.on.doc") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(server.address, forType: .string)
                            status = tr("Адресу сервера скопійовано: {0}", server.address)
                        }
                        if server.editable && canPlay {
                            Button(tr("Редагувати"), systemImage: "pencil") {
                                editor = Edit(server: server.id, name: server.name, address: server.address)
                            }
                            .disabled(busy)
                            Button(tr("Видалити"), systemImage: "trash", role: .destructive) {
                                pendingRemoval = server
                            }
                            .disabled(busy)
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                            .frame(width: 24, height: 22)
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help(tr("Дії"))
                }
            }
        }
        .padding(12)
        .background(.quaternary.opacity(0.55), in: RoundedRectangle(cornerRadius: 12))
    }

    private func cleanMotd(_ raw: String) -> String {
        raw.split(separator: "\n")
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: "\n")
    }

    private func pingColor(_ ms: Int64) -> Color {
        if ms < 60 { return .green }
        if ms < 150 { return .orange }
        return .red
    }

    @MainActor private func load(forceRefresh: Bool = false) async throws {
        pingTask?.cancel()
        pingTask = nil
        entries = try await core.call("servers", ["id": profileID], as: [Entry].self)
        if forceRefresh {
            for server in entries { ServerPingCache.shared.invalidate(server.address) }
        }
        pings = [:]
        failedPings = []
        var uncached: [Entry] = []
        for server in entries {
            if let cached = ServerPingCache.shared.get(server.address) {
                if let ping = cached { pings[server.id] = ping }
                else { failedPings.insert(server.id) }
            } else {
                uncached.append(server)
            }
        }
        guard !uncached.isEmpty else { return }
        pingTask = Task {
            await withTaskGroup(of: (String, String, ServerPing?).self) { group in
                for server in uncached {
                    group.addTask {
                        if Task.isCancelled { return (server.id, server.address, nil) }
                        let ping = try? await core.call("ping_server", ["address": server.address], as: ServerPing.self)
                        return (server.id, server.address, ping)
                    }
                }
                for await (id, address, ping) in group {
                    if Task.isCancelled { return }
                    await MainActor.run {
                        ServerPingCache.shared.set(address, ping: ping)
                        if let ping { pings[id] = ping }
                        else { failedPings.insert(id) }
                    }
                }
            }
        }
    }

    private func send(_ method: String, _ arguments: [String: String]) {
        Task {
            await run {
                if method == "join_server" { status = tr("Готуємо Minecraft…") }
                var values = arguments
                values["id"] = profileID
                _ = try await core.call(method, values, as: EmptyReply.self)
                status = ""
                if method != "join_server" { try await load() }
            }
        }
    }

    @MainActor private func run(_ action: () async throws -> Void) async {
        guard !busy else { return }
        busy = true
        status = ""
        defer { busy = false }
        do { try await action() } catch {
            failure = error.localizedDescription
            status = failure
        }
    }
}

private struct ServerEditor: View {
    @Environment(\.dismiss) private var dismiss
    @State var name: String
    @State var address: String
    let save: (String, String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(tr("Сервер Minecraft")).font(.title2.bold())
            Form {
                TextField(tr("Назва"), text: $name)
                TextField(tr("Адреса"), text: $address)
            }
            HStack {
                Spacer()
                Button(tr("Скасувати")) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(tr("Зберегти")) { save(name, address) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                              address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(24)
        .frame(width: 420)
    }
}
