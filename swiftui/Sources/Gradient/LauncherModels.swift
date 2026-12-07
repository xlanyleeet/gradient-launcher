import Foundation

struct Profile: Decodable, Identifiable, Equatable {
    let id: String
    let name: String
    let version: String
    let loader: String
    let last_played: String?
    let running: Bool
    let quarantined: Bool
    let icon: String?
    let play_seconds: UInt64?
    let is_modpack: Bool?
}

struct ModpackVersionOption: Decodable, Identifiable {
    let id: String
    let name: String
    let channel: String
    let game_versions: [String]?

    var label: String {
        guard let game_versions, !game_versions.isEmpty else { return "\(name) · \(channel)" }
        return "\(name) · Minecraft \(game_versions.joined(separator: ", ")) · \(channel)"
    }
}

struct ModpackVersionsResponse: Decodable {
    let current_id: String?
    let options: [ModpackVersionOption]
}

struct UpdateAllResult: Decodable {
    let updated: UInt32
    let failed: UInt32
}

struct GameVersionsRequest: Encodable {
    let method = "game_versions"
    let include_snapshots: Bool
}

struct CreateProfileRequest: Encodable {
    let method = "create_profile"
    let name: String
    let version: String
    let loader: String
    let loader_version: String?
}

struct Account: Decodable, Identifiable, Equatable {
    let id: String
    let name: String
    let selected: Bool
    let avatar_url: URL?
    let avatar_png: Data?
    let needs_reauth: Bool?
}

struct QuickEntry: Decodable, Hashable {
    let id: String
    let profile: String
    let name: String
    let server: Bool
    let address: String?
    let icon_png: Data?
    let icon_path: String?
}

struct QuickServerPing: Decodable {
    let favicon_png: Data?
}

struct ShortcutProfile: Decodable {
    let id: String
    let name: String
    let quarantined: Bool
}

enum LibrarySheet: String, Identifiable {
    case create, rename, accounts, launch, groups
    var id: String { rawValue }
}

struct Job: Decodable, Identifiable, Equatable {
    let job_id: String
    let instance_id: String?
    let status: String
    let phase: String
    let paused: Bool
    let can_pause: Bool
    let can_cancel: Bool
    let progress: Double?
    let error: String?
    var id: String { job_id }
}

enum ProfileTab: String, CaseIterable {
    case content = "Контент"
    case log = "Логи"
    case queue = "Завантаження"
    case worlds = "Світи"
    case screenshots = "Скриншоти"
    case files = "Файли"
    case servers = "Сервери"
}

struct ContentEntry: Decodable, Identifiable {
    let entry_id: String?
    let path: String
    let name: String
    let file: String
    let version: String?
    let kind: String
    let enabled: Bool
    let locked: Bool
    let synced: Bool
    let has_update: Bool
    let can_choose_version: Bool
    let pack_default: Bool?
    var id: String { path.isEmpty ? entry_id ?? file : path }
}

struct ContentRequest: Encodable {
    let method = "content"
    let id: String
    let include_pack: Bool
}

struct WorldEntry: Decodable, Identifiable {
    let id: String
    let name: String
    let last_played: String?
}

struct ArchivedLog: Decodable, Hashable {
    let filename: String
    let log_type: String

    var label: String {
        log_type == "CrashReport" ? tr("{0} · Звіт про збій", String(describing: filename)) : filename
    }
}

struct Screenshot: Decodable, Identifiable {
    let filename: String
    let path: String
    var id: String { filename }
}

struct CrashDiagnosis: Decodable {
    let detected: Bool
    let kind: String?
    let mod_hint: String?
    let summary: String
    let details: String
    let suggestion: String
}

struct LogUploadResult: Decodable {
    let url: URL
}

struct ProcessMemory: Decodable {
    let used_mib: UInt64?
    let max_mib: UInt32
}

struct NetworkStatus: Decodable {
    let online: Bool
}

struct AvailableUpdateInfo: Decodable {
    let version: String
    let download_url: URL
}

struct UpdateCheckReply: Decodable {
    let installed: String
    let available: AvailableUpdateInfo?
}

struct LogTargetRequest: Encodable {
    let method: String
    let id: String
    let kind: String?
    let filename: String?
}
