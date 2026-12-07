import SwiftUI
import UniformTypeIdentifiers

struct AddProfileSheet: View {
    let core: CoreClient
    let onCreateNew: () -> Void
    let onImportFile: (URL) -> Void
    let onImportLauncher: () -> Void
    @Environment(\.dismiss) private var dismiss

    enum Tab: String, CaseIterable {
        case create = "Новий профіль"
        case mrpack = "Імпорт .mrpack"
        case launcher = "З лаунчера"
    }

    @State private var tab: Tab = .create
    @State private var isDropTargeted = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text(tr("Додати профіль")).font(.title2.bold())
                Spacer()
                Button(tr("Закрити")) { dismiss() }
            }

            Picker("", selection: $tab) {
                ForEach(Tab.allCases, id: \.self) { item in
                    Text(tr(item.rawValue)).tag(item)
                }
            }
            .labelsHidden()
            .pickerStyle(.segmented)

            switch tab {
            case .create:
                VStack(spacing: 14) {
                    Image(systemName: "plus.square.on.square")
                        .font(.system(size: 36))
                        .foregroundStyle(Color.accentColor)
                    Text(tr("Створіть чистий профіль Minecraft з вибором версії та завантажувача."))
                        .multilineTextAlignment(.center)
                        .foregroundStyle(.secondary)
                    Button(tr("Створити профіль")) {
                        dismiss()
                        onCreateNew()
                    }
                    .buttonStyle(.borderedProminent)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .mrpack:
                VStack(spacing: 14) {
                    Image(systemName: "arrow.down.doc")
                        .font(.system(size: 36))
                        .foregroundStyle(isDropTargeted ? Color.accentColor : .secondary)
                    Text(tr("Перетягніть файл .mrpack сюди"))
                        .font(.headline)
                    Text(tr("або виберіть архів модпаку з диска"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Button(tr("Вибрати файл .mrpack")) {
                        let panel = NSOpenPanel()
                        panel.allowedContentTypes = [UTType(filenameExtension: "mrpack") ?? .data]
                        panel.allowsMultipleSelection = false
                        if panel.runModal() == .OK, let url = panel.url {
                            dismiss()
                            onImportFile(url)
                        }
                    }
                    .buttonStyle(.borderedProminent)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(24)
                .background(
                    RoundedRectangle(cornerRadius: 12)
                        .strokeBorder(
                            isDropTargeted ? Color.accentColor : Color.secondary.opacity(0.35),
                            style: StrokeStyle(lineWidth: 2, dash: [6])
                        )
                        .background(
                            RoundedRectangle(cornerRadius: 12)
                                .fill(isDropTargeted ? Color.accentColor.opacity(0.08) : Color.clear)
                        )
                )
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
            case .launcher:
                VStack(spacing: 14) {
                    Image(systemName: "folder.badge.plus")
                        .font(.system(size: 36))
                        .foregroundStyle(Color.accentColor)
                    Text(tr("Перенесіть існуючі профілі з Prism Launcher, MultiMC, ATLauncher, GDLauncher або CurseForge."))
                        .multilineTextAlignment(.center)
                        .foregroundStyle(.secondary)
                    Button(tr("Вибрати лаунчер")) {
                        dismiss()
                        onImportLauncher()
                    }
                    .buttonStyle(.borderedProminent)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(24)
        .frame(width: 480, height: 340)
    }
}
