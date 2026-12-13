import AppKit
import SwiftUI

enum SafeURL {
    static func isAllowedExternal(_ url: URL, allowedHosts: Set<String>? = nil) -> Bool {
        guard url.scheme?.lowercased() == "https",
              let host = url.host?.lowercased(),
              !host.isEmpty else {
            return false
        }
        guard let allowedHosts else { return true }
        return allowedHosts.contains { allowed in
            let normalized = allowed.lowercased()
            return host == normalized || host.hasSuffix("." + normalized)
        }
    }

    @discardableResult
    static func openExternal(_ url: URL, allowedHosts: Set<String>? = nil) -> Bool {
        guard isAllowedExternal(url, allowedHosts: allowedHosts) else { return false }
        return NSWorkspace.shared.open(url)
    }

    @discardableResult
    static func openDirectory(_ path: String) -> Bool {
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory),
              isDirectory.boolValue else {
            return false
        }
        return NSWorkspace.shared.open(URL(fileURLWithPath: path, isDirectory: true))
    }
}

extension Bundle {
    static func appResourceURL(forResource name: String, withExtension ext: String?) -> URL? {
        if let url = Bundle.main.url(forResource: name, withExtension: ext) {
            return url
        }
        guard Bundle.main.bundleURL.pathExtension.lowercased() != "app" else {
            return nil
        }
        return Bundle.module.url(forResource: name, withExtension: ext)
    }
}

@MainActor
final class ImageCache {
    static let shared = ImageCache()
    private let cache = NSCache<NSString, NSImage>()

    private init() {
        cache.countLimit = 200
    }

    func cached(for path: String) -> NSImage? {
        cache.object(forKey: path as NSString)
    }

    func load(for path: String) async -> NSImage? {
        if let hit = cache.object(forKey: path as NSString) {
            return hit
        }
        let data = await Task.detached(priority: .utility) {
            try? Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe)
        }.value
        guard let data, let image = NSImage(data: data) else { return nil }
        cache.setObject(image, forKey: path as NSString)
        return image
    }
}

struct CachedFileImage<Placeholder: View>: View {
    let path: String?
    var contentMode: ContentMode = .fill
    var interpolation: Image.Interpolation = .default
    @ViewBuilder let placeholder: () -> Placeholder

    @State private var loadedPath: String?
    @State private var loadedImage: NSImage?

    var body: some View {
        let currentImage: NSImage? = {
            guard let path else { return nil }
            if let hit = ImageCache.shared.cached(for: path) { return hit }
            return loadedPath == path ? loadedImage : nil
        }()

        Group {
            if let currentImage {
                Image(nsImage: currentImage)
                    .resizable()
                    .interpolation(interpolation)
                    .aspectRatio(contentMode: contentMode)
            } else {
                placeholder()
            }
        }
        .task(id: path) {
            guard let path else {
                loadedPath = nil
                loadedImage = nil
                return
            }
            if let hit = ImageCache.shared.cached(for: path) {
                loadedPath = path
                loadedImage = hit
                return
            }
            let image = await ImageCache.shared.load(for: path)
            guard !Task.isCancelled else { return }
            loadedPath = path
            loadedImage = image
        }
    }
}
