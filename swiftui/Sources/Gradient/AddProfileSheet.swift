import SwiftUI
import UniformTypeIdentifiers

struct AddProfileSheet: View {
    let core: CoreClient
    let onCreateNew: () -> Void
    let onImportFile: (URL) -> Void
    let onImportLauncher: () -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var isDropTargeted = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text(tr("Додати профіль")).font(.title2.bold())
                Spacer()
                Button(tr("Закрити")) { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }

            VStack(spacing: 10) {
                actionCard(
                    icon: "plus.square.on.square",
                    title: tr("Новий профіль"),
                    subtitle: tr("Створіть чистий профіль Minecraft з вибором версії та завантажувача."),
                    highlighted: false
                ) {
                    dismiss()
                    onCreateNew()
                }

                actionCard(
                    icon: "arrow.down.doc",
                    title: tr("Імпорт .mrpack"),
                    subtitle: tr("Виберіть файл або перетягніть .mrpack сюди"),
                    highlighted: isDropTargeted
                ) {
                    let panel = NSOpenPanel()
                    panel.allowedContentTypes = [UTType(filenameExtension: "mrpack") ?? .data]
                    panel.allowsMultipleSelection = false
                    if panel.runModal() == .OK, let url = panel.url {
                        dismiss()
                        onImportFile(url)
                    }
                }

                actionCard(
                    icon: "folder.badge.plus",
                    title: tr("З іншого лаунчера"),
                    subtitle: tr("Перенесіть існуючі профілі з Prism Launcher, MultiMC, ATLauncher, GDLauncher або CurseForge."),
                    highlighted: false
                ) {
                    dismiss()
                    onImportLauncher()
                }
            }
        }
        .padding(22)
        .frame(width: 470)
        .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
            guard let provider = providers.first else { return false }
            _ = provider.loadObject(ofClass: URL.self) { url, _ in
                guard let url, url.pathExtension.lowercased() == "mrpack" else { return }
                DispatchQueue.main.async {
                    dismiss()
                    onImportFile(url)
                }
            }
            return true
        }
    }

    private func actionCard(
        icon: String,
        title: String,
        subtitle: String,
        highlighted: Bool,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 14) {
                Image(systemName: icon)
                    .font(.title3)
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 38, height: 38)
                    .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))

                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.headline)
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                }

                Spacer(minLength: 8)

                Image(systemName: "chevron.right")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 10)
                    .fill(highlighted ? Color.accentColor.opacity(0.1) : Color.secondary.opacity(0.08))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .stroke(highlighted ? Color.accentColor : Color.secondary.opacity(0.25), lineWidth: highlighted ? 1.5 : 1)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
