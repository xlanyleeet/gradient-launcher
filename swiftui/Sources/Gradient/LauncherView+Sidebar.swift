import AppKit
import SwiftUI

extension LauncherView {
    var sidebarProfiles: [Profile] {
        let entries = search.isEmpty ? sortedProfiles : filteredProfiles
        return showAllProfiles ? entries : Array(entries.prefix(max(1, sidebarLimit)))
    }

    func sidebarProfileRow(_ entry: Profile) -> some View {
        let selected = !showLibraryHome && !showDiscover && !skinSettings && !showDownloads && entry.id == selectedID
        return Button {
            openProfile(entry)
        } label: {
            HStack(spacing: 10) {
                Group {
                    if let icon = entry.icon, let image = NSImage(contentsOfFile: icon) {
                        Image(nsImage: image).resizable().scaledToFit()
                            .clipShape(RoundedRectangle(cornerRadius: 5))
                    } else {
                        Image(systemName: entry.running ? "play.circle.fill" : "cube")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(Color.accentColor)
                    }
                }
                .frame(width: 22, height: 22)
                Text(entry.name)
                    .font(.callout.weight(selected ? .semibold : .medium))
                    .lineLimit(1)
                Spacer(minLength: 0)
                if entry.running {
                    Circle()
                        .fill(Color.green)
                        .frame(width: 7, height: 7)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(selected ? Color.primary.opacity(0.11) : .clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(entry.name)
        .accessibilityLabel(Text(entry.name))
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    var sidebar: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    TextField(tr("Пошук"), text: $search)
                        .textFieldStyle(.plain)
                    if !search.isEmpty {
                        Button {
                            search = ""
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(.quaternary.opacity(0.6), in: Capsule())
                .overlay(Capsule().stroke(.secondary.opacity(0.25), lineWidth: 1))
                .padding(.bottom, 8)

                sidebarAction(tr("Бібліотека"), icon: "square.grid.2x2",
                              selected: showLibraryHome && !showDiscover && !skinSettings && !showDownloads,
                              action: returnToLibrary)
                sidebarAction(tr("Каталог"), icon: "safari", selected: showDiscover) {
                    skinSettings = false
                    showDownloads = false
                    profileSettings = false
                    showDiscover = true
                }
                downloadsSidebarButton
                if nativePreferences?.show_skin_selector_in_sidebar != false {
                    sidebarAction(tr("Скін Minecraft"), icon: "person.crop.square", selected: skinSettings) {
                        showDiscover = false
                        showDownloads = false
                        profileSettings = false
                        skinSettings = true
                    }
                }
                Divider().padding(.vertical, 6)
                ForEach(sidebarProfiles, content: sidebarProfileRow)
                if profiles.count > sidebarLimit && search.isEmpty {
                    sidebarAction(tr(showAllProfiles ? "Менше" : "Більше"),
                                  icon: showAllProfiles ? "chevron.up" : "ellipsis") { showAllProfiles.toggle() }
                }
                Divider().padding(.vertical, 6)
                sidebarAction(tr("Додати профіль"), icon: "plus.circle") {
                    showAddProfileSheet = true
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .navigationSplitViewColumnWidth(220)
        .background(SidebarResizeLock(width: 220))
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 0) {
                if let update = availableUpdate {
                    Divider()
                    Button {
                        triggerAppUpdate(update)
                    } label: {
                        HStack(spacing: 10) {
                            Image(systemName: "arrow.down.circle.fill")
                                .font(.body.weight(.semibold))
                                .foregroundStyle(Color.accentColor)
                                .frame(width: 22)
                            Text(tr("Оновити до {0}", update.version))
                                .font(.callout.weight(.semibold))
                                .lineLimit(1)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(tr("Оновити до {0}", update.version))
                }
                accountMenu
            }
        }
    }

    func sidebarAction(_ title: String, icon: String, selected: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: icon)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 22)
                Text(title)
                    .font(.body.weight(selected ? .semibold : .medium))
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(selected ? Color.primary.opacity(0.11) : .clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(title)
        .accessibilityLabel(Text(title))
        .accessibilityAddTraits(selected ? .isSelected : [])
    }


    @ToolbarContentBuilder var backToolbar: some ToolbarContent {
        ToolbarItem(placement: .navigation) {
            Button(tr("До бібліотеки"), systemImage: "chevron.left", action: returnToLibrary).labelStyle(.iconOnly)
        }
    }

    private var downloadsSidebarButton: some View {
        let activeCount = jobs.filter { $0.status == "queued" || $0.status == "running" }.count
        return Button {
            showDiscover = false
            skinSettings = false
            profileSettings = false
            showDownloads = true
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "arrow.down.circle")
                    .frame(width: 22)
                    .foregroundStyle(showDownloads ? Color.accentColor : .secondary)
                Text(tr("Завантаження"))
                    .font(.callout.weight(showDownloads ? .semibold : .medium))
                    .lineLimit(1)
                Spacer(minLength: 0)
                if activeCount > 0 {
                    Text("\(activeCount)")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.accentColor, in: Capsule())
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(showDownloads ? Color.primary.opacity(0.11) : .clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(showDownloads ? .isSelected : [])
    }

    func returnToLibrary() {
        showDiscover = false
        skinSettings = false
        showDownloads = false
        profileSettings = false
        showLibraryHome = true
    }

    func openProfile(_ entry: Profile) {
        if selectedID != entry.id { tab = .content }
        selectedID = entry.id
        showDiscover = false
        skinSettings = false
        showDownloads = false
        profileSettings = false
        showLibraryHome = false
    }


    var defaultAccountHead: some View {
        let url = Bundle.main.url(forResource: "PlayerHead", withExtension: "png")
            ?? Bundle.module.url(forResource: "PlayerHead", withExtension: "png")
        return Group {
            if let url, let head = NSImage(contentsOf: url) {
                Image(nsImage: head).resizable().interpolation(.none).scaledToFit()
            } else {
                Image(systemName: "person.fill")
            }
        }
    }


    var accountMenu: some View {
        let active = accounts.first(where: \.selected)
        let accountName = active?.name ?? tr("Акаунти Minecraft")
        return Menu {
            if let active {
                Text(active.name)
                Divider()
            }
            Button(tr("Керувати акаунтами"), systemImage: "person.2", action: showAccounts)
            Divider()
            Button(tr("Увійти в Microsoft"), systemImage: "person.crop.circle", action: beginMicrosoft)
            Button(tr("Додати офлайн-акаунт"), systemImage: "person.badge.plus") { showLogin = true }
        } label: {
            HStack(spacing: 10) {
                Group {
                    if let png = active?.avatar_png, let head = NSImage(data: png) {
                        Image(nsImage: head).resizable().interpolation(.none).scaledToFill()
                    } else {
                        AsyncImage(url: active?.avatar_url) { image in
                            image.resizable().interpolation(.none).scaledToFill()
                        } placeholder: {
                            defaultAccountHead
                        }
                    }
                }
                .frame(width: 32, height: 32)
                .background(.quaternary.opacity(0.6))
                .clipShape(Circle())
                Text(accountName)
                    .font(.body.weight(.semibold))
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .help(accountName)
        .accessibilityLabel(Text(accountName))
    }

}

private struct SidebarResizeLock: NSViewRepresentable {
    let width: CGFloat

    func makeNSView(context: Context) -> LockView {
        LockView(width: width)
    }

    func updateNSView(_ nsView: LockView, context: Context) {
        nsView.targetWidth = width
        nsView.scheduleLock()
    }

    final class LockView: NSView {
        var targetWidth: CGFloat

        init(width: CGFloat) {
            self.targetWidth = width
            super.init(frame: .zero)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) {
            fatalError("init(coder:) has not been implemented")
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            scheduleLock()
        }

        func scheduleLock() {
            DispatchQueue.main.async { [weak self] in
                self?.applyLock()
            }
        }

        private func applyLock() {
            var current: NSView? = self
            while let view = current {
                if let splitView = view as? NSSplitView {
                    if let controller = splitView.delegate as? NSSplitViewController,
                       let item = controller.splitViewItems.first {
                        item.minimumThickness = targetWidth
                        item.maximumThickness = targetWidth
                        item.canCollapse = false
                        item.isSpringLoaded = false
                        item.holdingPriority = .required
                    }
                    if let first = splitView.arrangedSubviews.first,
                       abs(first.frame.width - targetWidth) > 0.5 {
                        splitView.setPosition(targetWidth, ofDividerAt: 0)
                    }
                    return
                }
                current = view.superview
            }
        }
    }
}
