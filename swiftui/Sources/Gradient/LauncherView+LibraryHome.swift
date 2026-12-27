import AppKit
import SwiftUI

extension LauncherView {
    var libraryHome: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if nativePreferences?.show_jump_in != false && !quickEntries.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(tr("Швидкий перехід")).font(.title3.bold())
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 10) {
                                ForEach(quickEntries, id: \.self) { entry in
                                    let profileName = profiles.first { $0.id == entry.profile }?.name ?? ""
                                    let kindLabel = entry.server ? tr("Сервер") : tr("Світ")
                                    let subtitle = profileName.isEmpty ? kindLabel : "\(profileName) · \(kindLabel)"
                                    Button {
                                        let key = entry.server ? "server" : "world"
                                        mutate(entry.server ? "join_server" : "open_world", ["id": entry.profile, key: entry.id])
                                    } label: {
                                        HStack(spacing: 12) {
                                            quickEntryIcon(entry)
                                            VStack(alignment: .leading, spacing: 2) {
                                                Text(entry.name)
                                                    .fontWeight(.semibold)
                                                    .lineLimit(1)
                                                Text(subtitle)
                                                    .font(.caption)
                                                    .foregroundStyle(.secondary)
                                                    .lineLimit(1)
                                            }
                                            Spacer(minLength: 4)
                                            Image(systemName: "play.fill")
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                        }
                                        .frame(width: 248, alignment: .leading)
                                        .padding(.horizontal, 12)
                                        .padding(.vertical, 10)
                                        .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 10))
                                        .overlay(
                                            RoundedRectangle(cornerRadius: 10)
                                                .stroke(.separator.opacity(0.5))
                                        )
                                    }
                                    .buttonStyle(.plain)
                                    .disabled(busy)
                                }
                            }
                        }
                    }
                }
                HStack(spacing: 8) {
                    Text(tr("Бібліотека")).font(.largeTitle.bold())
                    Spacer()
                    let compact = nativePreferences?.compact_instance_cards == true
                    libraryLayoutButton(systemImage: "square.grid.2x2", title: "Картками", active: !compact) {
                        Task { await setCompactLibrary(false) }
                    }
                    libraryLayoutButton(systemImage: "list.bullet", title: "Списком", active: compact) {
                        Task { await setCompactLibrary(true) }
                    }
                }
                statusDetails
                if startingLibrary {
                    ProgressView(tr("Завантажуємо бібліотеку…")).controlSize(.small)
                } else if filteredProfiles.isEmpty {
                    VStack(spacing: 10) {
                        Image(systemName: profiles.isEmpty ? "square.grid.2x2" : "magnifyingglass")
                            .font(.system(size: 28))
                            .foregroundStyle(.secondary)
                        Text(profiles.isEmpty ? tr("Виберіть профіль або імпортуйте модпак.") : tr("Нічого не знайдено."))
                            .font(.headline)
                        if profiles.isEmpty {
                            Button(tr("Додати профіль")) { showAddProfileSheet = true }
                                .buttonStyle(.borderedProminent)
                        } else {
                            Button(tr("Скинути фільтри")) { search = "" }
                        }
                    }
                    .padding(.vertical, 32)
                    .padding(.horizontal, 20)
                    .frame(maxWidth: .infinity)
                    .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 12))
                } else {
                    LazyVGrid(columns: nativePreferences?.compact_instance_cards == true
                              ? [GridItem(.flexible())]
                              : [GridItem(.adaptive(minimum: 132, maximum: 165), spacing: 12)], spacing: 12) {
                        ForEach(filteredProfiles) { entry in
                            Button { openProfile(entry) } label: {
                                libraryCard(entry)
                            }
                            .buttonStyle(.plain)
                            .contextMenu {
                                Button(entry.running ? tr("Зупинити") : tr("Грати"),
                                       systemImage: entry.running ? "stop.fill" : "play.fill") {
                                    mutate(entry.running ? "stop" : "play", ["id": entry.id])
                                }
                                .disabled(busy || entry.quarantined)
                                Button(tr("Відкрити папку профілю"), systemImage: "folder") {
                                    Task {
                                        await perform {
                                            let folder = try await core.call("profile_folder", ["id": entry.id], as: String.self)
                                            if !SafeURL.openDirectory(folder) {
                                                status = tr("Не вдалося відкрити папку профілю.")
                                            }
                                        }
                                    }
                                }
                                Button(tr("Дублювати"), systemImage: "doc.on.doc") {
                                    mutate("duplicate_profile", ["id": entry.id], message: tr("Дублювання додано до черги."))
                                }
                                .disabled(busy || entry.running)
                                Divider()
                                Button(tr("Видалити профіль"), systemImage: "trash", role: .destructive) {
                                    profileToRemove = entry
                                }
                                .disabled(busy || entry.running)
                            }
                        }
                    }
                }
            }
            .padding(24)
        }
        .toolbar {
            ToolbarItem(placement: .automatic) { EmptyView() }
        }
        .task {
            do {
                let loaded = try await core.call("quick_play", as: [QuickEntry].self)
                var seen = Set<String>()
                let entries = loaded.filter { entry in
                    let key = "\(entry.profile)|\(entry.server)|\(entry.name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())"
                    return seen.insert(key).inserted
                }
                quickEntries = entries
                loadQuickPlayIcons(entries)
            }
            catch { status = error.localizedDescription }
        }
        .onDisappear {
            quickIconTask?.cancel()
            quickIconTask = nil
        }
    }

    func quickIconKey(_ entry: QuickEntry) -> String {
        "\(entry.profile)|\(entry.server)|\(entry.id)"
    }

    func quickEntryIcon(_ entry: QuickEntry) -> some View {
        let iconData = entry.icon_png ?? quickIcons[quickIconKey(entry)]
        return Group {
            if let iconData, let image = NSImage(data: iconData) {
                Image(nsImage: image)
                    .resizable()
                    .interpolation(.none)
                    .scaledToFill()
            } else if !entry.server, let path = entry.icon_path {
                CachedFileImage(path: path, contentMode: .fill) {
                    Image(systemName: "globe.americas.fill")
                        .font(.system(size: 16))
                }
            } else {
                Image(systemName: entry.server ? "network" : "globe.americas.fill")
                    .font(.system(size: 16))
            }
        }
        .frame(width: 36, height: 36)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    func loadQuickPlayIcons(_ entries: [QuickEntry]) {
        quickIconTask?.cancel()
        quickIconTask = Task {
            for entry in entries where entry.server && entry.icon_png == nil {
                guard !Task.isCancelled, let address = entry.address, !address.isEmpty else { continue }
                if let ping = try? await core.call("ping_server", ["address": address], as: QuickServerPing.self),
                   let favicon = ping.favicon_png, !Task.isCancelled {
                    quickIcons[quickIconKey(entry)] = favicon
                }
            }
        }
    }

    func libraryCard(_ entry: Profile) -> some View {
        let compact = nativePreferences?.compact_instance_cards == true
        let layout = compact ? AnyLayout(HStackLayout(spacing: 12))
                             : AnyLayout(VStackLayout(alignment: .leading, spacing: 6))
        return layout {
            CachedFileImage(path: entry.icon, contentMode: .fit) {
                Image(systemName: "cube").font(compact ? .title2 : .largeTitle)
            }
            .frame(maxWidth: compact ? 32 : .infinity)
            .frame(height: compact ? 32 : 103)
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 5) {
                    Text(entry.name).font(.headline).lineLimit(1)
                    if entry.running {
                        Circle()
                            .fill(.green)
                            .frame(width: 7, height: 7)
                            .help(tr("Запущено"))
                            .accessibilityLabel(Text(tr("Запущено")))
                    } else if entry.quarantined {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .font(.caption2)
                            .foregroundStyle(.orange)
                            .help(tr("Проблемний профіль"))
                            .accessibilityLabel(Text(tr("Проблемний профіль")))
                    }
                }
                Text("\(formattedLoader(entry.loader)) \(entry.version)").font(.caption).foregroundStyle(.secondary)
                if nativePreferences?.show_play_time == true {
                    Text((entry.play_seconds ?? 0) == 0 ? tr("Ще не запускали") : formattedPlaytime(entry.play_seconds))
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
    }

    @MainActor func setCompactLibrary(_ compact: Bool) async {
        do {
            var next = if let existing = nativePreferences {
                existing
            } else {
                try await PreferenceBridge.call(core, "read", as: NativePreferences.self)
            }
            guard next.compact_instance_cards != compact || nativePreferences == nil else { return }
            next.compact_instance_cards = compact
            nativePreferences = next
            _ = try await PreferenceBridge.call(core, "save", values: next, as: EmptyReply.self)
        } catch {
            status = error.localizedDescription
        }
    }

    @ViewBuilder private func libraryLayoutButton(
        systemImage: String,
        title: String,
        active: Bool,
        action: @escaping () -> Void
    ) -> some View {
        let button = Button(action: action) {
            Image(systemName: systemImage)
        }
        .help(tr(title))
        .accessibilityLabel(Text(tr(title)))
        if active {
            button.buttonStyle(.borderedProminent)
        } else {
            button.buttonStyle(.bordered)
        }
    }

}
