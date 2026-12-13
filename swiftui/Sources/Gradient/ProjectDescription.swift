import Foundation
import SwiftUI

struct ProjectDescription: View {
    private struct Badge {
        let label: String
        let image: URL
        let destination: URL
    }

    private enum Block {
        case heading(level: Int, text: String)
        case paragraph(String)
        case code(String)
        case quote(String)
        case list(ordered: Bool, items: [String])
        case image(label: String, url: URL)
        case badges([Badge])
    }

    private static let linkedImage = try? NSRegularExpression(
        pattern: #"\[!\[([^\]\r\n]*)\]\(\s*<?(https://[^\s<>()]+)>?\s*\)\]\(\s*<?(https://[^\s<>()]+)>?\s*\)"#
    )
    private static let standaloneImage = try? NSRegularExpression(
        pattern: #"^!\[([^\]\r\n]*)\]\(\s*<?(https://[^\s<>()]+)>?\s*\)$"#
    )
    private static let bulletItem = try? NSRegularExpression(pattern: #"^[-*+]\s+(.*)$"#)
    private static let orderedItem = try? NSRegularExpression(pattern: #"^\d+[.)]\s+(.*)$"#)

    private let blocks: [Block]

    init(_ markdown: String) {
        let lines = markdown
            .replacingOccurrences(of: "\r\n", with: "\n")
            .components(separatedBy: "\n")
        var parsed: [Block] = []
        var index = 0
        var paragraphBuffer: [String] = []

        func flushParagraph() {
            let joined = paragraphBuffer.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            paragraphBuffer.removeAll()
            guard !joined.isEmpty else { return }
            if let badges = Self.badges(in: joined) {
                parsed.append(.badges(badges))
            } else {
                parsed.append(.paragraph(joined))
            }
        }

        while index < lines.count {
            let line = lines[index]
            let trimmed = line.trimmingCharacters(in: .whitespaces)

            if trimmed.hasPrefix("```") {
                flushParagraph()
                index += 1
                var codeLines: [String] = []
                while index < lines.count && !lines[index].trimmingCharacters(in: .whitespaces).hasPrefix("```") {
                    codeLines.append(lines[index])
                    index += 1
                }
                if index < lines.count { index += 1 }
                parsed.append(.code(codeLines.joined(separator: "\n")))
                continue
            }

            if trimmed.isEmpty {
                flushParagraph()
                index += 1
                continue
            }

            if let heading = Self.parseHeading(trimmed) {
                flushParagraph()
                parsed.append(.heading(level: heading.0, text: heading.1))
                index += 1
                continue
            }

            if let img = Self.parseStandaloneImage(trimmed) {
                flushParagraph()
                parsed.append(.image(label: img.0, url: img.1))
                index += 1
                continue
            }

            if trimmed.hasPrefix(">") {
                flushParagraph()
                var quoteLines: [String] = []
                while index < lines.count {
                    let t = lines[index].trimmingCharacters(in: .whitespaces)
                    guard t.hasPrefix(">") else { break }
                    let body = t.dropFirst().trimmingCharacters(in: .whitespaces)
                    quoteLines.append(body)
                    index += 1
                }
                parsed.append(.quote(quoteLines.joined(separator: "\n")))
                continue
            }

            if let firstBullet = Self.matchList(Self.bulletItem, in: trimmed) {
                flushParagraph()
                var items = [firstBullet]
                index += 1
                while index < lines.count,
                      let next = Self.matchList(Self.bulletItem, in: lines[index].trimmingCharacters(in: .whitespaces)) {
                    items.append(next)
                    index += 1
                }
                parsed.append(.list(ordered: false, items: items))
                continue
            }

            if let firstOrdered = Self.matchList(Self.orderedItem, in: trimmed) {
                flushParagraph()
                var items = [firstOrdered]
                index += 1
                while index < lines.count,
                      let next = Self.matchList(Self.orderedItem, in: lines[index].trimmingCharacters(in: .whitespaces)) {
                    items.append(next)
                    index += 1
                }
                parsed.append(.list(ordered: true, items: items))
                continue
            }

            paragraphBuffer.append(line)
            index += 1
        }
        flushParagraph()
        blocks = parsed
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(blocks.indices, id: \.self) { index in
                switch blocks[index] {
                case let .heading(level, text):
                    inlineText(text)
                        .font(level <= 2 ? .title2.bold() : .headline)
                        .textSelection(.enabled)
                        .padding(.top, 4)
                case let .paragraph(text):
                    inlineText(text).textSelection(.enabled)
                case let .code(code):
                    ScrollView(.horizontal) {
                        Text(code)
                            .font(.system(.callout, design: .monospaced))
                            .textSelection(.enabled)
                            .padding(10)
                    }
                    .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
                case let .quote(text):
                    HStack(spacing: 10) {
                        Rectangle().fill(Color.accentColor.opacity(0.6)).frame(width: 3)
                        inlineText(text).foregroundStyle(.secondary).textSelection(.enabled)
                    }
                case let .list(ordered, items):
                    VStack(alignment: .leading, spacing: 5) {
                        ForEach(items.indices, id: \.self) { pos in
                            HStack(alignment: .top, spacing: 8) {
                                Text(ordered ? "\(pos + 1)." : "•")
                                    .foregroundStyle(.secondary)
                                inlineText(items[pos]).textSelection(.enabled)
                            }
                        }
                    }
                case let .image(label, url):
                    AsyncImage(url: url) { phase in
                        if let image = phase.image {
                            image.resizable().scaledToFit().frame(maxWidth: 520, maxHeight: 280)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                        } else if !label.isEmpty {
                            Text(label).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                case let .badges(badges):
                    BadgeRow {
                        ForEach(badges.indices, id: \.self) { position in
                            badgeLink(badges[position])
                        }
                    }
                }
            }
        }
    }

    private func inlineText(_ raw: String) -> Text {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        if var attributed = try? AttributedString(markdown: raw, options: options) {
            for run in attributed.runs {
                if let link = run.link, link.scheme?.lowercased() != "https" {
                    attributed[run.range].link = nil
                }
            }
            return Text(attributed)
        }
        return Text(raw)
    }

    private func badgeLink(_ badge: Badge) -> some View {
        Link(destination: badge.destination) {
            AsyncImage(url: badge.image) { phase in
                if let image = phase.image {
                    image.resizable()
                        .scaledToFit()
                        .frame(maxWidth: 220, maxHeight: 34)
                        .fixedSize()
                } else {
                    Text(badge.label).font(.callout).lineLimit(1)
                        .padding(.horizontal, 8)
                        .frame(height: 34)
                }
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(badge.label))
        .help(badge.label)
    }

    private static func parseHeading(_ line: String) -> (Int, String)? {
        var level = 0
        for ch in line {
            if ch == "#" && level < 6 { level += 1 }
            else { break }
        }
        guard level > 0, line.dropFirst(level).first == " " else { return nil }
        return (level, String(line.dropFirst(level + 1)).trimmingCharacters(in: .whitespaces))
    }

    private static func parseStandaloneImage(_ line: String) -> (String, URL)? {
        let range = NSRange(line.startIndex..., in: line)
        guard let standaloneImage,
              let match = standaloneImage.firstMatch(in: line, range: range),
              let labelRange = Range(match.range(at: 1), in: line),
              let urlRange = Range(match.range(at: 2), in: line),
              let url = URL(string: String(line[urlRange])), url.host != nil else {
            return nil
        }
        return (String(line[labelRange]), url)
    }

    private static func matchList(_ regex: NSRegularExpression?, in line: String) -> String? {
        guard let regex else { return nil }
        let range = NSRange(line.startIndex..., in: line)
        guard let match = regex.firstMatch(in: line, range: range),
              let itemRange = Range(match.range(at: 1), in: line) else {
            return nil
        }
        return String(line[itemRange])
    }

    private static func badges(in paragraph: String) -> [Badge]? {
        guard let linkedImage else { return nil }
        let range = NSRange(paragraph.startIndex..., in: paragraph)
        let matches = linkedImage.matches(in: paragraph, range: range)
        guard matches.count > 1,
              linkedImage.stringByReplacingMatches(in: paragraph, range: range, withTemplate: "")
                .trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }

        let badges = matches.compactMap { match -> Badge? in
            guard let label = Range(match.range(at: 1), in: paragraph),
                  let imageRange = Range(match.range(at: 2), in: paragraph),
                  let destinationRange = Range(match.range(at: 3), in: paragraph),
                  let image = URL(string: String(paragraph[imageRange])), image.host != nil,
                  let destination = URL(string: String(paragraph[destinationRange])), destination.host != nil
            else { return nil }
            return Badge(label: String(paragraph[label]), image: image, destination: destination)
        }
        return badges.count == matches.count ? badges : nil
    }

    private struct BadgeRow: Layout {
        func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
            arrange(width: proposal.width ?? .infinity, subviews: subviews).size
        }

        func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
            let layout = arrange(width: bounds.width, subviews: subviews)
            for (subview, frame) in zip(subviews, layout.frames) {
                subview.place(
                    at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                    anchor: .topLeading,
                    proposal: ProposedViewSize(width: frame.width, height: frame.height)
                )
            }
        }

        private func arrange(width: CGFloat, subviews: Subviews) -> (size: CGSize, frames: [CGRect]) {
            let spacing: CGFloat = 6
            var x: CGFloat = 0
            var y: CGFloat = 0
            var rowHeight: CGFloat = 0
            var totalWidth: CGFloat = 0
            var frames: [CGRect] = []
            for subview in subviews {
                let size = subview.sizeThatFits(.unspecified)
                if x > 0 && x + size.width > width {
                    x = 0
                    y += rowHeight + spacing
                    rowHeight = 0
                }
                frames.append(CGRect(origin: CGPoint(x: x, y: y), size: size))
                totalWidth = max(totalWidth, x + size.width)
                rowHeight = max(rowHeight, size.height)
                x += size.width + spacing
            }
            return (CGSize(width: totalWidth, height: y + rowHeight), frames)
        }
    }
}
