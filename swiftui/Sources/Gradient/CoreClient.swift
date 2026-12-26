import Foundation

enum CoreEvent: Sendable {
    case job(Data)
    case process(String)
    case instance(String)
    case log(String)
}

actor CoreClient {
    nonisolated let events: AsyncStream<CoreEvent>
    private let eventContinuation: AsyncStream<CoreEvent>.Continuation

    private nonisolated static let ioQueue = DispatchQueue(label: "com.gradient.core.io", attributes: .concurrent)
    private nonisolated static let maxLineBufferBytes = 8 * 1024 * 1024

    private var process: Process?
    private var input: FileHandle?
    private var readerTask: Task<Void, Never>?
    private var stderrTask: Task<Void, Never>?
    private var connectionID = 0
    private var nextRequestID: UInt64 = 0
    private var pendingReplies: [UInt64: CheckedContinuation<Data, Error>] = [:]
    private var stderrLines: [String] = []
    private(set) var isSuspendedForUpdate = false

    init() {
        let (stream, continuation) = AsyncStream<CoreEvent>.makeStream()
        self.events = stream
        self.eventContinuation = continuation
    }

    func call<T: Decodable>(_ method: String, _ values: [String: String] = [:], as _: T.Type) async throws -> T {
        let request = values.merging(["method": method]) { _, method in method }
        return try await send(request, as: T.self)
    }

    func send<T: Decodable, Request: Encodable>(_ request: Request, as _: T.Type) async throws -> T {
        var payloadObject = try JSONSerialization.jsonObject(with: JSONEncoder().encode(request)) as? [String: Any] ?? [:]
        let method = payloadObject["method"] as? String
        guard !isSuspendedForUpdate || method == "prepare_launcher_update" else {
            throw CoreError(tr("Дочекайтеся завершення оновлення Gradient."))
        }
        if process?.isRunning != true {
            try await connect()
        }

        nextRequestID += 1
        let requestID = nextRequestID
        payloadObject["req_id"] = requestID
        var line = try JSONSerialization.data(withJSONObject: payloadObject)
        line.append(10)
        guard let input else { throw CoreError(tr("Канал ядра закрито.")) }

        // Ремонт сховища й експорт діагностики передають назву операції в request.action.
        let operation = method == "preferences"
            ? (payloadObject["request"] as? [String: Any])?["action"] as? String
            : method
        let timeoutSeconds = Self.isLongOperation(operation) ? 600 : 60
        let timeoutTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(timeoutSeconds))
            guard !Task.isCancelled else { return }
            await self?.timeoutPendingReply(requestID)
        }
        defer { timeoutTask.cancel() }

        let replyData: Data = try await withCheckedThrowingContinuation { continuation in
            pendingReplies[requestID] = continuation
            do {
                try input.write(contentsOf: line)
            } catch {
                pendingReplies.removeValue(forKey: requestID)
                continuation.resume(throwing: error)
            }
        }
        return try JSONDecoder().decode(Reply<T>.self, from: replyData).value()
    }

    private func timeoutPendingReply(_ requestID: UInt64) {
        if let continuation = pendingReplies.removeValue(forKey: requestID) {
            continuation.resume(throwing: CoreError(tr("Час очікування відповіді ядра вичерпано.")))
        }
    }

    private static func isLongOperation(_ method: String?) -> Bool {
        switch method {
        case "download_java_runtime", "store_repair", "store_cleanup", "export_debug",
             "update_all_content", "import", "import_profile",
             "update_modpack", "export_profile", "backup_world",
             "discover", "play", "open_world", "join_server", "join_server_address",
             // Залежать від мережі або розміру профілю: на повільному інтернеті тривають понад хвилину.
             "update_content", "switch_mod_version", "export_screenshots", "upload_log", "detect_java", "profile_size", "create_profile", "add_content", "add_mod", "finish_login", "copy_file":
            return true
        default:
            return false
        }
    }

    func suspendForUpdate() async throws {
        guard !isSuspendedForUpdate else { return }
        isSuspendedForUpdate = true
        do {
            _ = try await call("prepare_launcher_update", as: EmptyReply.self)
        } catch {
            isSuspendedForUpdate = false
            throw error
        }
        guard let child = process else { return }
        readerTask?.cancel()
        readerTask = nil
        stderrTask?.cancel()
        stderrTask = nil
        try? input?.close()
        let deadline = Date().addingTimeInterval(15)
        while child.isRunning && Date() < deadline {
            try? await Task.sleep(for: .milliseconds(50))
        }
        if child.isRunning {
            child.terminate()
        }
        failPendingReplies(id: connectionID)
        process = nil
        input = nil
    }

    func resumeAfterUpdate() {
        isSuspendedForUpdate = false
    }

    /// Закриває канал до ядра, але не зупиняє його: ядро саме завершиться, коли закінчаться
    /// гра та встановлення, а новий клієнт зможе до нього під’єднатися.
    func detach() {
        readerTask?.cancel()
        readerTask = nil
        stderrTask?.cancel()
        stderrTask = nil
        try? input?.close()
        failPendingReplies(id: connectionID)
    }

    private func connect() async throws {
        let environment = ProcessInfo.processInfo.environment
        let embedded = Bundle.main.executableURL?.deletingLastPathComponent()
            .appendingPathComponent("gradient-core")
#if DEBUG
        let executable = environment["GRADIENT_CORE"].map { URL(fileURLWithPath: $0) } ?? embedded
#else
        let executable = embedded
#endif
        guard let executable else { throw CoreError(tr("Вкажіть шлях до ядра в GRADIENT_CORE.")) }

        var childEnvironment = environment
        if childEnvironment["THESEUS_DB_BACKUP_DIR"] == nil,
           let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first {
            childEnvironment["THESEUS_DB_BACKUP_DIR"] = support.appendingPathComponent("Gradient/Backups/app-db").path
        }
        let child = Process()
        child.environment = childEnvironment
        let toCore = Pipe()
        let fromCore = Pipe()
        let errCore = Pipe()
        child.executableURL = executable
        child.standardInput = toCore
        child.standardOutput = fromCore
        child.standardError = errCore
        stderrLines.removeAll()
        try child.run()
        process = child
        input = toCore.fileHandleForWriting

        let errOutput = errCore.fileHandleForReading
        stderrTask?.cancel()
        stderrTask = Task.detached { [weak self] in
            var buf = Data()
            while !Task.isCancelled {
                if let newline = buf.firstIndex(of: 10) {
                    let lineData = Data(buf[..<newline])
                    buf.removeSubrange(...newline)
                    if let text = String(data: lineData, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines),
                       !text.isEmpty {
                        await self?.appendStderr(text)
                    }
                    continue
                }
                guard let chunk = try? await Self.readChunk(from: errOutput), !chunk.isEmpty else { break }
                if buf.count + chunk.count > Self.maxLineBufferBytes {
                    buf.removeAll(keepingCapacity: false)
                }
                buf.append(chunk)
            }
            if let rest = String(data: buf, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines),
               !rest.isEmpty {
                await self?.appendStderr(rest)
            }
            try? errOutput.close()
        }

        let output = fromCore.fileHandleForReading
        let buffer: Data
        do {
            buffer = try await withThrowingTaskGroup(of: Data.self) { group in
                group.addTask {
                    var initialBuf = Data()
                    let helloData = try await Self.readLine(from: output, buffer: &initialBuf)
                    let hello = try JSONDecoder().decode(Hello.self, from: helloData)
                    guard hello.version == 1 || hello.version == 2 else { throw CoreError(tr("Несумісна версія ядра.")) }
                    return initialBuf
                }
                group.addTask {
                    try await Task.sleep(for: .seconds(15))
                    throw CoreError(tr("Час очікування відповіді ядра вичерпано."))
                }
                guard let result = try await group.next() else {
                    throw CoreError(tr("Ядро завершило роботу. Перевірте каталог даних."))
                }
                group.cancelAll()
                return result
            }
        } catch {
            if child.isRunning {
                child.terminate()
            }
            await Task.detached { child.waitUntilExit() }.value
            await stderrTask?.value
            stderrTask = nil
            try? input?.close()
            try? output.close()
            process = nil
            input = nil
            let detail = coreExitedMessage()
            throw detail != tr("Ядро завершило роботу. Перевірте каталог даних.") ? CoreError.makeError(detail) : error
        }

        connectionID += 1
        let activeID = connectionID
        let initialBuffer = buffer
        let continuation = eventContinuation
        readerTask?.cancel()
        readerTask = Task.detached { [weak self] in
            var buf = initialBuffer
            while !Task.isCancelled {
                if let newline = buf.firstIndex(of: 10) {
                    let line = Data(buf[..<newline])
                    buf.removeSubrange(...newline)
                    if let parsed = Self.parseEvent(line) {
                        continuation.yield(parsed)
                    } else {
                        await self?.deliverReply(line, id: activeID)
                    }
                    continue
                }
                guard let chunk = try? await Self.readChunk(from: output), !chunk.isEmpty else { break }
                if buf.count + chunk.count > Self.maxLineBufferBytes { break }
                buf.append(chunk)
            }
            try? output.close()
            await self?.failPendingReplies(id: activeID)
        }
    }

    private func appendStderr(_ line: String) {
        if stderrLines.count >= 20 {
            stderrLines.removeFirst()
        }
        stderrLines.append(line)
    }

    private func coreExitedMessage() -> String {
        let detail = stderrLines.suffix(3).joined(separator: " ")
        return detail.isEmpty ? tr("Ядро завершило роботу. Перевірте каталог даних.") : detail
    }

    private func deliverReply(_ data: Data, id: Int) {
        guard id == connectionID else { return }
        if let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let requestID = (object["req_id"] as? NSNumber)?.uint64Value,
           let continuation = pendingReplies.removeValue(forKey: requestID) {
            continuation.resume(returning: data)
        }
    }

    private func failPendingReplies(id: Int) {
        guard id == connectionID else { return }
        let message = coreExitedMessage()
        let continuations = pendingReplies.values
        pendingReplies.removeAll()
        let err = CoreError.makeError(message)
        for continuation in continuations {
            continuation.resume(throwing: err)
        }
        process = nil
        input = nil
    }

    private nonisolated static func readChunk(from handle: FileHandle) async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            ioQueue.async {
                do {
                    let data = try handle.read(upToCount: 65536) ?? Data()
                    continuation.resume(returning: data)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private nonisolated static func readLine(from output: FileHandle, buffer: inout Data) async throws -> Data {
        while true {
            if let newline = buffer.firstIndex(of: 10) {
                let line = Data(buffer[..<newline])
                buffer.removeSubrange(...newline)
                return line
            }
            let data = try await readChunk(from: output)
            guard !data.isEmpty else { throw CoreError(tr("Ядро завершило роботу. Перевірте каталог даних.")) }
            guard buffer.count + data.count <= maxLineBufferBytes else {
                throw CoreError(tr("Перевищено максимальний розмір повідомлення ядра."))
            }
            buffer.append(data)
        }
    }

    private nonisolated static func parseEvent(_ line: Data) -> CoreEvent? {
        guard let object = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
              let eventName = object["event"] as? String else {
            return nil
        }
        switch eventName {
        case "job":
            guard let jobObject = object["job"],
                  let jobData = try? JSONSerialization.data(withJSONObject: jobObject) else {
                return nil
            }
            return .job(jobData)
        case "process":
            return .process(object["instance_id"] as? String ?? "")
        case "instance":
            return .instance(object["instance_id"] as? String ?? "")
        case "log":
            return .log(object["instance_id"] as? String ?? "")
        default:
            return nil
        }
    }
}

private struct Hello: Decodable {
    let version: Int
    enum CodingKeys: String, CodingKey { case version = "protocol" }
}

private struct Reply<T: Decodable>: Decodable {
    var result: T?
    var error: String?

    enum CodingKeys: String, CodingKey { case result = "ok", error }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        error = try container.decodeIfPresent(String.self, forKey: .error)
        if container.contains(.result) {
            result = try container.decode(T.self, forKey: .result)
        }
    }

    func value() throws -> T {
        if let error { throw CoreError.makeError(error) }
        guard let result else { throw CoreError(tr("Порожня відповідь ядра.")) }
        return result
    }
}

struct CoreLockedError: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }

    static func detect(in raw: String) -> CoreLockedError? {
        var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.hasPrefix("Error: \"") && text.hasSuffix("\"") && text.count >= 9 {
            text = String(text.dropFirst(8).dropLast(1))
        } else if text.hasPrefix("Error:") {
            text = text.dropFirst(6).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        let lower = text.lowercased()
        guard text.contains("Gradient Core"),
              lower.contains("уже працює") || lower.contains("already running") else {
            return nil
        }
        return CoreLockedError(text)
    }
}

struct CoreError: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }

    static func makeError(_ message: String) -> Error {
        CoreLockedError.detect(in: message) ?? CoreError(message)
    }
}

struct EmptyReply: Decodable {
    init(from decoder: Decoder) throws {
        _ = try decoder.singleValueContainer()
    }
}
