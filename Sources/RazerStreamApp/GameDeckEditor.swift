import SwiftUI
import AppKit
import UniformTypeIdentifiers

// The Game Deck editor: builds the layouts that the Star Citizen deck app
// (desktop/crates/starcitizen, `rstream-starcitizen`) runs on the gaming PC.
//
// Layouts live as JSON files in one folder, "RazerStream Deck" on the
// Desktop, beside an icons/ folder. The Desktop syncs between the Mac and the
// PC, and the deck app reads layout.json from that folder and reloads it the
// moment it changes. Every other .json in the folder is a spare profile;
// "Use on deck" copies one over layout.json.
//
// The file is kept as plain JSON rather than typed structs, so fields this
// editor does not show (or that a newer deck app adds) survive a save.

// MARK: - JSON

enum JSON: Codable, Equatable {
    case null
    case bool(Bool)
    case number(Double)
    case string(String)
    case array([JSON])
    case object([String: JSON])

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let n = try? c.decode(Double.self) { self = .number(n) }
        else if let s = try? c.decode(String.self) { self = .string(s) }
        else if let a = try? c.decode([JSON].self) { self = .array(a) }
        else { self = .object(try c.decode([String: JSON].self)) }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let b): try c.encode(b)
        case .number(let n):
            if n == n.rounded(), abs(n) < 1e15 { try c.encode(Int(n)) } else { try c.encode(n) }
        case .string(let s): try c.encode(s)
        case .array(let a): try c.encode(a)
        case .object(let o): try c.encode(o)
        }
    }

    subscript(key: String) -> JSON {
        get { if case .object(let o) = self { return o[key] ?? .null }; return .null }
        set {
            var o: [String: JSON] = [:]
            if case .object(let old) = self { o = old }
            if newValue == .null { o.removeValue(forKey: key) } else { o[key] = newValue }
            self = .object(o)
        }
    }

    subscript(index: Int) -> JSON {
        get { if case .array(let a) = self, a.indices.contains(index) { return a[index] }; return .null }
        set {
            var a: [JSON] = []
            if case .array(let old) = self { a = old }
            while a.count <= index { a.append(.null) }
            a[index] = newValue
            self = .array(a)
        }
    }

    var string: String? { if case .string(let s) = self { return s }; return nil }
    var object: [String: JSON]? { if case .object(let o) = self { return o }; return nil }
    var isNull: Bool { self == .null }
}

// MARK: - Names the deck app understands

enum GameDeckNames {
    static let actions: [(String, String)] = [
        ("tap", "Tap"), ("hold", "Hold while touched"), ("toggle", "Toggle (lights up)"),
        ("either", "Two keys (off / on)"), ("show", "Show only"), ("unset", "No key yet"),
    ]
    static let signals: [(String, String)] = [
        ("gear", "Landing gear down"), ("vtol", "VTOL on"), ("lights", "Lights on"),
        ("nav_mode", "NAV / quantum mode"), ("power", "Power on"), ("engines", "Engines on"),
        ("shields", "Shields powered"), ("weapons", "Weapons powered"), ("doors_open", "Doors open"),
        ("mining_mode", "Mining mode"), ("scan_mode", "Scan mode"), ("missile_mode", "Missile mode"),
        ("gun_mode", "Guns mode"), ("gimbals_locked", "Gimbals locked"),
        ("missile_incoming", "Missile locked on you (warning)"),
    ]
    static let gauges: [(String, String)] = [
        ("shield_front", "Front shield"), ("shield_back", "Back shield"), ("shield_left", "Left shield"),
        ("shield_right", "Right shield"), ("shields", "All shields"), ("hull", "Hull"),
    ]
    static let counts: [(String, String)] = [("decoys", "Decoys left"), ("noise", "Noise left")]
    static let follows: [(String, String)] = [
        ("seated", "You sit at a ship's controls"), ("on_foot", "You're out of the seat"),
        ("mining", "Mining mode"), ("scanning", "Scan mode"), ("guns", "Guns mode"),
        ("missiles", "Missile mode"), ("flight", "Plain flight"), ("quantum", "Quantum"),
        ("salvage", "Salvage mode"), ("landed", "The ship lands"), ("took_off", "The ship takes off"),
        ("under_fire", "You're under fire (goes back after)"),
    ]
    static let keyHelp = "Examples: N, LAlt+N, Num7, F1, Oem5 (backslash), Minus, Insert. Press Record and type the keys instead."

    /// macOS key codes to the deck app's key names.
    static let keyCodes: [UInt16: String] = {
        var m: [UInt16: String] = [
            0: "A", 11: "B", 8: "C", 2: "D", 14: "E", 3: "F", 5: "G", 4: "H", 34: "I", 38: "J",
            40: "K", 37: "L", 46: "M", 45: "N", 31: "O", 35: "P", 12: "Q", 15: "R", 1: "S",
            17: "T", 32: "U", 9: "V", 13: "W", 7: "X", 16: "Y", 6: "Z",
            29: "0", 18: "1", 19: "2", 20: "3", 21: "4", 23: "5", 22: "6", 26: "7", 28: "8", 25: "9",
            82: "Num0", 83: "Num1", 84: "Num2", 85: "Num3", 86: "Num4", 87: "Num5", 88: "Num6",
            89: "Num7", 91: "Num8", 92: "Num9", 65: "Decimal", 69: "Add", 78: "Subtract",
            67: "Multiply", 75: "Divide", 76: "Enter",
            53: "Escape", 48: "Tab", 36: "Enter", 49: "Space", 27: "Minus", 24: "Equals",
            47: "Period", 41: "Semicolon", 39: "Apostrophe", 50: "Grave", 42: "Oem5",
            117: "Delete", 114: "Insert",
        ]
        let f: [UInt16] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111]
        for (i, code) in f.enumerated() { m[code] = "F\(i + 1)" }
        return m
    }()
}

// MARK: - Store

@MainActor
final class GameDeckStore: ObservableObject {
    /// RAZERSTREAM_DECK_FOLDER points the editor elsewhere, for trying it out.
    static let folder = ProcessInfo.processInfo.environment["RAZERSTREAM_DECK_FOLDER"]
        .map { URL(fileURLWithPath: $0, isDirectory: true) }
        ?? FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Desktop/RazerStream Deck", isDirectory: true)
    static var deckFile: URL { folder.appendingPathComponent("layout.json") }
    static var iconFolder: URL { folder.appendingPathComponent("icons", isDirectory: true) }

    @Published var layout: JSON = .null
    @Published var file: URL?
    @Published var profiles: [URL] = []
    @Published var dirty = false
    @Published var message = ""

    init() {
        refresh()
        if let first = profiles.first(where: { $0.lastPathComponent == "layout.json" }) ?? profiles.first {
            open(first)
        }
    }

    func refresh() {
        let found = (try? FileManager.default.contentsOfDirectory(at: Self.folder, includingPropertiesForKeys: nil)) ?? []
        profiles = found.filter { $0.pathExtension == "json" }.sorted {
            ($0.lastPathComponent == "layout.json" ? "" : $0.lastPathComponent) <
                ($1.lastPathComponent == "layout.json" ? "" : $1.lastPathComponent)
        }
    }

    func name(of url: URL) -> String {
        url.lastPathComponent == "layout.json" ? "On the deck" : url.deletingPathExtension().lastPathComponent
    }

    func open(_ url: URL) {
        do {
            layout = try JSONDecoder().decode(JSON.self, from: Data(contentsOf: url))
            file = url
            dirty = false
            message = ""
        } catch {
            message = "Couldn't open \(url.lastPathComponent): \(error.localizedDescription)"
        }
    }

    func save() {
        guard let file else { return }
        if let problem = problems().first {
            message = "Not saved: \(problem)"
            return
        }
        write(to: file)
    }

    private func write(to url: URL) {
        do {
            let enc = JSONEncoder()
            enc.outputFormatting = [.prettyPrinted, .sortedKeys]
            try FileManager.default.createDirectory(at: Self.folder, withIntermediateDirectories: true)
            try enc.encode(layout).write(to: url, options: .atomic)
            if url == file { dirty = false }
            message = url.lastPathComponent == "layout.json" ? "Saved. The deck picks it up in a few seconds." : "Saved."
            refresh()
        } catch {
            message = "Couldn't save: \(error.localizedDescription)"
        }
    }

    func saveCopy(named name: String) {
        let clean = name.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "/", with: "-")
        guard !clean.isEmpty, clean.lowercased() != "layout" else { message = "Pick another name."; return }
        let url = Self.folder.appendingPathComponent(clean + ".json")
        write(to: url)
        open(url)
    }

    func useOnDeck() {
        if let problem = problems().first { message = "Not sent: \(problem)"; return }
        if file != Self.deckFile, let file { write(to: file) }
        write(to: Self.deckFile)
    }

    // MARK: Pages

    var pageNames: [String] {
        (layout["pages"].object?.keys.map { $0 } ?? []).sorted { a, b in
            if a == start { return true }
            if b == start { return false }
            return a < b
        }
    }

    var start: String { layout["start"].string ?? "" }

    func addPage(_ name: String) {
        let clean = name.trimmingCharacters(in: .whitespaces)
        guard !clean.isEmpty, layout["pages"][clean].isNull else { return }
        layout["pages"][clean] = .object(["keys": .array(Array(repeating: .null, count: 12)),
                                          "dials": .array(Array(repeating: .null, count: 3))])
        dirty = true
    }

    func renamePage(_ old: String, to new: String) {
        let clean = new.trimmingCharacters(in: .whitespaces)
        guard !clean.isEmpty, old != clean, layout["pages"][clean].isNull else { return }
        layout["pages"][clean] = layout["pages"][old]
        layout["pages"][old] = .null
        if start == old { layout["start"] = .string(clean) }
        renameReferences(from: old, to: .string(clean))
        dirty = true
    }

    func deletePage(_ name: String) {
        guard pageNames.count > 1 else { return }
        layout["pages"][name] = .null
        if start == name { layout["start"] = .string(pageNames.first ?? "") }
        renameReferences(from: name, to: .null)
        dirty = true
    }

    private func renameReferences(from old: String, to new: JSON) {
        for i in 0..<8 where layout["buttons"][i]["page"].string == old {
            layout["buttons"][i]["page"] = new
        }
        if let follow = layout["follow"].object {
            for (mode, page) in follow where page.string == old { layout["follow"][mode] = new }
        }
    }

    /// What the deck app would refuse, in plain words.
    func problems() -> [String] {
        var out: [String] = []
        let pages = Set(pageNames)
        if !pages.contains(start) { out.append("the first page is missing") }
        for i in 0..<8 {
            if let p = layout["buttons"][i]["page"].string, !pages.contains(p) {
                out.append("round button \(i + 1) opens a page that's gone")
            }
        }
        for name in pageNames {
            for i in 0..<12 {
                let key = layout["pages"][name]["keys"][i]
                if key.isNull { continue }
                let act = key["do"].string ?? ""
                if ["tap", "hold", "toggle"].contains(act), (key["keys"].string ?? "").isEmpty {
                    out.append("\(name), key \(i + 1) has no keys to press")
                }
                if act == "either", (key["off"].string ?? "").isEmpty || (key["on"].string ?? "").isEmpty {
                    out.append("\(name), key \(i + 1) needs both keys")
                }
            }
        }
        return out
    }

    // MARK: Icons

    func iconImage(_ relative: String?) -> NSImage? {
        guard let relative, !relative.isEmpty else { return nil }
        return NSImage(contentsOf: Self.folder.appendingPathComponent(relative))
    }

    /// Copies a picture into icons/ as a PNG and returns its layout path.
    func importIcon(_ image: NSImage, name: String) -> String? {
        let size = 180
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size,
                                         bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                         colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return nil }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        let s = image.size
        let scale = min(CGFloat(size) / max(s.width, 1), CGFloat(size) / max(s.height, 1))
        let w = s.width * scale, h = s.height * scale
        image.draw(in: NSRect(x: (CGFloat(size) - w) / 2, y: (CGFloat(size) - h) / 2, width: w, height: h),
                   from: .zero, operation: .sourceOver, fraction: 1)
        NSGraphicsContext.restoreGraphicsState()
        guard let png = rep.representation(using: .png, properties: [:]) else { return nil }
        let base = name.lowercased().map { $0.isLetter || $0.isNumber ? $0 : "-" }
        var file = String(base).isEmpty ? "icon" : String(base)
        var n = 1
        while FileManager.default.fileExists(atPath: Self.iconFolder.appendingPathComponent(file + ".png").path) {
            n += 1
            file = String(base) + "-\(n)"
        }
        do {
            try FileManager.default.createDirectory(at: Self.iconFolder, withIntermediateDirectories: true)
            try png.write(to: Self.iconFolder.appendingPathComponent(file + ".png"))
            return "icons/\(file).png"
        } catch {
            message = "Couldn't copy the picture: \(error.localizedDescription)"
            return nil
        }
    }

    /// The picture for a library pick: an SF Symbol or a pack file, white
    /// when the pack icon is a one-colour outline.
    static func libraryImage(symbol: String, path: String, tint: Bool) -> NSImage? {
        if !path.isEmpty, let resolved = IconPath.resolved(path), let img = NSImage(contentsOfFile: resolved) {
            let target: CGFloat = 256
            let aspect = img.size.height > 0 ? img.size.width / img.size.height : 1
            let size = aspect >= 1 ? NSSize(width: target, height: target / aspect) : NSSize(width: target * aspect, height: target)
            return NSImage(size: size, flipped: false) { rect in
                img.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1)
                if tint {
                    NSColor.white.set()
                    rect.fill(using: .sourceAtop)
                }
                return true
            }
        }
        if !symbol.isEmpty, let base = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) {
            let config = NSImage.SymbolConfiguration(pointSize: 120, weight: .medium)
                .applying(.init(paletteColors: [.white]))
            return base.withSymbolConfiguration(config)
        }
        return nil
    }
}

// MARK: - Colour helpers

extension Color {
    init?(deckHex: String?) {
        guard let deckHex, deckHex.count == 6, let v = UInt32(deckHex, radix: 16) else { return nil }
        self = Color(red: Double(v >> 16 & 0xFF) / 255, green: Double(v >> 8 & 0xFF) / 255, blue: Double(v & 0xFF) / 255)
    }

    var deckHex: String {
        let c = NSColor(self).usingColorSpace(.sRGB) ?? .black
        return String(format: "%02X%02X%02X", Int(round(c.redComponent * 255)),
                      Int(round(c.greenComponent * 255)), Int(round(c.blueComponent * 255)))
    }
}

// MARK: - Window

enum GameDeckSelection: Hashable {
    case key(Int)
    case dial(Int)
    case rightDial(Int)
}

struct GameDeckEditor: View {
    @StateObject private var store = GameDeckStore()
    @State private var page = ""
    @State private var selection: GameDeckSelection? = .key(0)
    @State private var showButtons = false
    @State private var newName = ""
    @State private var askingName: String?   // "copy", "page", or "rename:<old>"

    var body: some View {
        Group {
            if store.file == nil {
                emptyState
            } else {
                HSplitView {
                    sidebar.frame(minWidth: 190, maxWidth: 240)
                    VStack(spacing: 14) {
                        deckPreview
                        if !store.message.isEmpty {
                            Text(store.message).font(.callout).foregroundStyle(.secondary)
                        }
                        Spacer()
                    }
                    .padding(18)
                    .frame(minWidth: 620)
                    inspector.frame(minWidth: 300, maxWidth: 360)
                }
            }
        }
        .toolbar { toolbar }
        .onAppear { if page.isEmpty { page = store.start } }
        .onChange(of: store.file) { page = store.start }
        .sheet(item: Binding(get: { askingName.map { NameAsk(id: $0) } }, set: { askingName = $0?.id })) { ask in
            nameSheet(ask.id)
        }
        .sheet(isPresented: $showButtons) {
            GameDeckButtonsSheet(store: store)
        }
        .frame(minWidth: 1120, minHeight: 560)
    }

    private struct NameAsk: Identifiable { let id: String }

    private var emptyState: some View {
        VStack(spacing: 12) {
            Image(systemName: "gamecontroller").font(.system(size: 40)).foregroundStyle(.secondary)
            Text("No game deck layouts yet").font(.title3)
            Text("Layouts live in the \"RazerStream Deck\" folder on your Desktop, which syncs to GUNRUNNER. Once the deck's layout.json is there, it shows up here.")
                .multilineTextAlignment(.center).foregroundStyle(.secondary).frame(maxWidth: 420)
            HStack {
                Button("Look again") { store.refresh(); if let f = store.profiles.first { store.open(f) } }
                Button("Show folder in Finder") {
                    try? FileManager.default.createDirectory(at: GameDeckStore.folder, withIntermediateDirectories: true)
                    NSWorkspace.shared.open(GameDeckStore.folder)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .navigation) {
            Menu {
                ForEach(store.profiles, id: \.self) { url in
                    Button(store.name(of: url)) { store.open(url) }
                }
                Divider()
                Button("Save a copy as…") { newName = ""; askingName = "copy" }
                Button("Show folder in Finder") { NSWorkspace.shared.open(GameDeckStore.folder) }
            } label: {
                Label(store.file.map { store.name(of: $0) } ?? "Profiles", systemImage: "square.stack")
            }
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Button { store.save() } label: { Label("Save", systemImage: "square.and.arrow.down") }
                .keyboardShortcut("s", modifiers: .command)
                .disabled(!store.dirty)
            if store.file != GameDeckStore.deckFile {
                Button { store.useOnDeck() } label: { Label("Use on deck", systemImage: "arrow.up.forward.app") }
            }
        }
    }

    // MARK: Sidebar

    private var sidebar: some View {
        List {
            Section("Pages") {
                ForEach(store.pageNames, id: \.self) { name in
                    HStack {
                        Text(name)
                        if name == store.start { Text("first").font(.caption).foregroundStyle(.secondary) }
                    }
                    .tag(name)
                    .contentShape(Rectangle())
                    .onTapGesture { page = name }
                    .listRowBackground(page == name ? Color.accentColor.opacity(0.25) : Color.clear)
                    .contextMenu {
                        Button("Rename…") { newName = name; askingName = "rename:\(name)" }
                        Button("Make it the first page") { store.layout["start"] = .string(name); store.dirty = true }
                        Button("Delete", role: .destructive) {
                            store.deletePage(name)
                            if page == name { page = store.start }
                        }.disabled(store.pageNames.count < 2)
                    }
                }
                Button { newName = ""; askingName = "page" } label: { Label("Add page", systemImage: "plus") }
                    .buttonStyle(.borderless)
            }
            Section("Whole deck") {
                Button { showButtons = true } label: { Label("Round buttons and auto pages", systemImage: "circle.grid.3x3") }
                    .buttonStyle(.borderless)
            }
        }
        .listStyle(.sidebar)
    }

    private func nameSheet(_ ask: String) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(ask == "copy" ? "Name for the new profile" : ask == "page" ? "Name for the new page" : "New name for the page")
                .font(.headline)
            TextField("Name", text: $newName).frame(width: 280)
            HStack {
                Spacer()
                Button("Cancel") { askingName = nil }
                Button("OK") {
                    if ask == "copy" { store.saveCopy(named: newName) }
                    else if ask == "page" { store.addPage(newName); page = newName.trimmingCharacters(in: .whitespaces) }
                    else if ask.hasPrefix("rename:") {
                        let old = String(ask.dropFirst("rename:".count))
                        store.renamePage(old, to: newName)
                        if page == old { page = newName.trimmingCharacters(in: .whitespaces) }
                    }
                    askingName = nil
                }
                .keyboardShortcut(.defaultAction)
                .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(20)
    }

    // MARK: Deck preview

    private var deckPreview: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(page).font(.title2.bold())
            HStack(spacing: 8) {
                VStack(spacing: 8) { ForEach(0..<3, id: \.self) { dialCell(.dial($0)) } }
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(92), spacing: 8), count: 4), spacing: 8) {
                    ForEach(0..<12, id: \.self) { keyCell($0) }
                }
                .frame(width: 4 * 92 + 3 * 8)
                VStack(spacing: 8) { ForEach(0..<3, id: \.self) { dialCell(.rightDial($0)) } }
            }
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 14).fill(Color.black))
            Text("The right-hand dials are the same on every page. Click a key or dial to change it.")
                .font(.caption).foregroundStyle(.secondary)
        }
    }

    private func keyCell(_ i: Int) -> some View {
        let key = store.layout["pages"][page]["keys"][i]
        let selected = selection == .key(i)
        let pulse = Color(deckHex: key["pulse"]["color"].string)
        return ZStack {
            RoundedRectangle(cornerRadius: 8).fill(Color(white: 0.12))
            if let img = store.iconImage(key["icon"].string) {
                VStack(spacing: 2) {
                    Image(nsImage: img).resizable().scaledToFit()
                        .frame(width: (key["label"].string ?? "").isEmpty ? 84 : 52)
                    if let label = key["label"].string, !label.isEmpty {
                        Text(label).font(.system(size: 11, weight: .semibold)).foregroundStyle(.white).lineLimit(1)
                    }
                }
            } else if key.isNull {
                Image(systemName: "plus").foregroundStyle(.gray)
            } else {
                Text(key["label"].string ?? "").font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(key["do"].string == "unset" ? .gray : .white)
                    .multilineTextAlignment(.center).padding(4)
            }
        }
        .frame(width: 92, height: 92)
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(pulse ?? .clear, lineWidth: 2))
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(selected ? Color.accentColor : .clear, lineWidth: 3))
        .contentShape(Rectangle())
        .onTapGesture { selection = .key(i) }
        .help(pulse != nil ? "Pulses" : "")
    }

    private func dialJSON(_ s: GameDeckSelection) -> JSON {
        switch s {
        case .dial(let i): return store.layout["pages"][page]["dials"][i]
        case .rightDial(let i): return store.layout["right_dials"][i]
        case .key: return .null
        }
    }

    private func dialCell(_ s: GameDeckSelection) -> some View {
        let dial = dialJSON(s)
        return ZStack {
            RoundedRectangle(cornerRadius: 6).fill(Color(white: 0.08))
            Text(dial["label"].string ?? "—").font(.system(size: 11, weight: .semibold))
                .foregroundStyle(dial.isNull ? .gray : .white).multilineTextAlignment(.center).padding(2)
        }
        .frame(width: 60, height: 92)
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(selection == s ? Color.accentColor : .clear, lineWidth: 3))
        .contentShape(Rectangle())
        .onTapGesture { selection = s }
    }

    // MARK: Inspector

    @ViewBuilder
    private var inspector: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                switch selection {
                case .key(let i):
                    GameDeckKeyInspector(store: store, key: binding(\.self, page: page, key: i), index: i)
                case .dial, .rightDial:
                    if let s = selection {
                        GameDeckDialInspector(store: store, dial: dialBinding(s), shared: { if case .rightDial = s { return true }; return false }())
                    }
                case nil:
                    Text("Click a key or dial.").foregroundStyle(.secondary)
                }
            }
            .padding(16)
        }
        .background(Color(nsColor: .controlBackgroundColor))
    }

    private func binding(_: KeyPath<JSON, JSON>, page: String, key i: Int) -> Binding<JSON> {
        Binding(
            get: { store.layout["pages"][page]["keys"][i] },
            set: { store.layout["pages"][page]["keys"][i] = $0; store.dirty = true }
        )
    }

    private func dialBinding(_ s: GameDeckSelection) -> Binding<JSON> {
        let p = page
        return Binding(
            get: {
                switch s {
                case .dial(let i): return store.layout["pages"][p]["dials"][i]
                case .rightDial(let i): return store.layout["right_dials"][i]
                case .key: return .null
                }
            },
            set: { v in
                switch s {
                case .dial(let i): store.layout["pages"][p]["dials"][i] = v
                case .rightDial(let i): store.layout["right_dials"][i] = v
                case .key: break
                }
                store.dirty = true
            }
        )
    }
}

// MARK: - Key inspector

struct GameDeckKeyInspector: View {
    @ObservedObject var store: GameDeckStore
    @Binding var key: JSON
    let index: Int
    @State private var picking: String?   // "icon" or "icon_on"
    @State private var symbol = ""
    @State private var imagePath = ""
    @State private var tint = false

    private func text(_ field: String) -> Binding<String> {
        Binding(get: { key[field].string ?? "" },
                set: { key[field] = $0.isEmpty && field != "label" ? .null : .string($0) })
    }

    private func choice(_ field: String) -> Binding<String> {
        Binding(get: { key[field].string ?? "" }, set: { key[field] = $0.isEmpty ? .null : .string($0) })
    }

    var body: some View {
        Text("Key \(index + 1)").font(.headline)
        if key.isNull {
            Text("Empty.").foregroundStyle(.secondary)
            Button("Add a key here") { key = .object(["label": .string("New"), "do": .string("tap"), "keys": .string("")]) }
        } else {
            LabeledContent("Name") { TextField("Shown on the key", text: text("label")) }
            Text("Leave the name empty when the picture already has words in it.")
                .font(.caption).foregroundStyle(.secondary)

            Divider()
            Picker("Does", selection: choice("do")) {
                ForEach(GameDeckNames.actions, id: \.0) { Text($0.1).tag($0.0) }
            }
            switch key["do"].string ?? "" {
            case "tap", "hold", "toggle":
                KeysField(title: "Keys", value: text("keys"))
            case "either":
                KeysField(title: "When off, press", value: text("off"))
                KeysField(title: "When on, press", value: text("on"))
            default:
                EmptyView()
            }

            Divider()
            pictureRow("Picture", field: "icon")
            if ["toggle", "either"].contains(key["do"].string ?? "") || !key["shows"].isNull {
                pictureRow("Picture while on", field: "icon_on")
            }

            Divider()
            Picker("Lights up from the game", selection: choice("shows")) {
                Text("No, count presses").tag("")
                ForEach(GameDeckNames.signals, id: \.0) { Text($0.1).tag($0.0) }
            }
            Toggle("Pulses", isOn: Binding(
                get: { !key["pulse"].isNull },
                set: { key["pulse"] = $0 ? .object(["color": .string("D61C1C")]) : .null }
            ))
            if !key["pulse"].isNull {
                ColorPicker("Pulse colour", selection: Binding(
                    get: { Color(deckHex: key["pulse"]["color"].string) ?? .red },
                    set: { key["pulse"]["color"] = .string($0.deckHex) }
                ), supportsOpacity: false)
                Picker("Pulses when", selection: Binding(
                    get: { key["pulse"]["when"].string ?? "" },
                    set: { key["pulse"]["when"] = $0.isEmpty ? .null : .string($0) }
                )) {
                    Text("It's lit (after a press)").tag("")
                    ForEach(GameDeckNames.signals, id: \.0) { Text($0.1).tag($0.0) }
                }
            }

            DisclosureGroup("More") {
                Picker("Bar", selection: choice("gauge")) {
                    Text("None").tag("")
                    ForEach(GameDeckNames.gauges, id: \.0) { Text($0.1).tag($0.0) }
                }
                Picker("Number", selection: choice("count")) {
                    Text("None").tag("")
                    ForEach(GameDeckNames.counts, id: \.0) { Text($0.1).tag($0.0) }
                }
                LabeledContent("Group") { TextField("Keys in a group light one at a time", text: text("group")) }
            }

            Divider()
            Button("Clear this key", role: .destructive) { key = .null }
        }
    }

    private func pictureRow(_ title: String, field: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(title)
                Spacer()
                if let img = store.iconImage(key[field].string) {
                    Image(nsImage: img).resizable().scaledToFit().frame(width: 40, height: 40)
                        .background(Color.black).clipShape(RoundedRectangle(cornerRadius: 4))
                }
            }
            HStack {
                Button("Library…") { symbol = ""; imagePath = ""; tint = false; picking = field }
                Button("File…") { chooseFile(field) }
                if !key[field].isNull { Button("Remove") { key[field] = .null } }
            }
        }
        .sheet(isPresented: Binding(get: { picking == field }, set: { if !$0 { finishLibrary(field) } })) {
            IconPicker(symbol: $symbol, imagePath: $imagePath, tintIcon: $tint)
        }
    }

    private func finishLibrary(_ field: String) {
        picking = nil
        guard let img = GameDeckStore.libraryImage(symbol: symbol, path: imagePath, tint: tint) else { return }
        let name = symbol.isEmpty ? URL(fileURLWithPath: imagePath).deletingPathExtension().lastPathComponent : symbol
        if let path = store.importIcon(img, name: name) { key[field] = .string(path) }
    }

    private func chooseFile(_ field: String) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png, .jpeg, .svg, .image]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url, let img = NSImage(contentsOf: url) else { return }
        if let path = store.importIcon(img, name: url.deletingPathExtension().lastPathComponent) {
            key[field] = .string(path)
        }
    }
}

// MARK: - Dial inspector

struct GameDeckDialInspector: View {
    @ObservedObject var store: GameDeckStore
    @Binding var dial: JSON
    let shared: Bool

    var body: some View {
        Text(shared ? "Right dial (every page)" : "Left dial (this page)").font(.headline)
        if dial.isNull {
            Text("Empty.").foregroundStyle(.secondary)
            Button("Add a dial here") { dial = .object(["label": .string("New")]) }
        } else {
            LabeledContent("Name") {
                TextField("Shown beside the dial", text: Binding(
                    get: { dial["label"].string ?? "" }, set: { dial["label"] = .string($0) }))
            }
            Divider()
            dialAct("Turn left", "left")
            dialAct("Turn right", "right")
            dialAct("Press", "press")
            Divider()
            Button("Clear this dial", role: .destructive) { dial = .null }
        }
    }

    @ViewBuilder
    private func dialAct(_ title: String, _ field: String) -> some View {
        let act = dial[field]
        let kind = act["do"].string ?? ""
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.subheadline.bold())
            switch kind {
            case "", "tap", "hold":
                Picker("", selection: Binding(
                    get: { act.isNull ? "" : kind },
                    set: { v in dial[field] = v.isEmpty ? .null : .object(["do": .string(v), "keys": act["keys"].isNull ? .string("") : act["keys"]]) }
                )) {
                    Text("Nothing").tag("")
                    Text("Tap keys").tag("tap")
                    Text("Hold keys").tag("hold")
                }
                .labelsHidden()
                if !act.isNull {
                    KeysField(title: "Keys", value: Binding(
                        get: { act["keys"].string ?? "" }, set: { dial[field]["keys"] = .string($0) }))
                }
            default:
                Text(describe(act)).foregroundStyle(.secondary)
                Button("Change to keys") { dial[field] = .object(["do": .string("tap"), "keys": .string("")]) }
            }
        }
    }

    private func describe(_ act: JSON) -> String {
        switch act["do"].string ?? "" {
        case "wheel": return "Scrolls the mouse wheel"
        case "app_volume": return "Changes \(act["app"].string ?? "an app")'s volume"
        case "same_as_key": return "Same as a key on this page"
        default: return act["do"].string ?? ""
        }
    }
}

// MARK: - Round buttons and auto pages

struct GameDeckButtonsSheet: View {
    @ObservedObject var store: GameDeckStore
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Round buttons").font(.headline)
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 8) {
                ForEach(0..<8, id: \.self) { i in
                    GridRow {
                        Text("\(i + 1)").monospacedDigit()
                        buttonPicker(i)
                        if i > 0 {
                            ColorPicker("Light", selection: Binding(
                                get: { Color(deckHex: store.layout["buttons"][i]["light"].string) ?? .black },
                                set: { store.layout["buttons"][i]["light"] = .string($0.deckHex); store.dirty = true }
                            ), supportsOpacity: false)
                        } else {
                            Text("Its light is the deck's own").font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
            }
            Divider()
            Text("Pages that open by themselves").font(.headline)
            Text("Each one happens once, when the game changes. A page you pick with a round button stays.")
                .font(.caption).foregroundStyle(.secondary)
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 8) {
                ForEach(GameDeckNames.follows, id: \.0) { mode, title in
                    GridRow {
                        Text(title)
                        Picker("", selection: Binding(
                            get: { store.layout["follow"][mode].string ?? "" },
                            set: { store.layout["follow"][mode] = $0.isEmpty ? .null : .string($0); store.dirty = true }
                        )) {
                            Text("Stay where it is").tag("")
                            ForEach(store.pageNames, id: \.self) { Text($0).tag($0) }
                        }
                        .labelsHidden().frame(width: 200)
                    }
                }
            }
            HStack { Spacer(); Button("Done") { dismiss() }.keyboardShortcut(.defaultAction) }
        }
        .padding(20)
        .frame(width: 520)
    }

    private func buttonPicker(_ i: Int) -> some View {
        let b = store.layout["buttons"][i]
        let current = b["page"].string.map { "page:\($0)" } ?? (b["keys"].string.map { _ in "keys" } ?? "")
        return HStack {
            Picker("", selection: Binding(
                get: { current },
                set: { v in
                    var nb = store.layout["buttons"][i]
                    nb["page"] = .null; nb["do"] = .null; nb["keys"] = .null
                    if v.hasPrefix("page:") { nb["page"] = .string(String(v.dropFirst(5))) }
                    if v == "keys" { nb["do"] = .string("hold"); nb["keys"] = .string("") }
                    store.layout["buttons"][i] = (v.isEmpty && nb["light"].isNull) ? .null : nb
                    store.dirty = true
                }
            )) {
                Text("Nothing").tag("")
                ForEach(store.pageNames, id: \.self) { Text("Open \($0)").tag("page:\($0)") }
                Text("Press keys").tag("keys")
            }
            .labelsHidden().frame(width: 180)
            if current == "keys" {
                KeysField(title: "", value: Binding(
                    get: { store.layout["buttons"][i]["keys"].string ?? "" },
                    set: { store.layout["buttons"][i]["keys"] = .string($0); store.dirty = true }
                ))
                .frame(width: 160)
            }
        }
    }
}

// MARK: - Keys field with a recorder

struct KeysField: View {
    let title: String
    @Binding var value: String
    @State private var recording = false
    @State private var monitor: Any?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                if !title.isEmpty { Text(title) }
                TextField("LAlt+N", text: $value).font(.system(.body, design: .monospaced))
                Button(recording ? "Type now…" : "Record") { recording ? stop() : start() }
            }
            if !title.isEmpty {
                Text(GameDeckNames.keyHelp).font(.caption2).foregroundStyle(.secondary)
            }
        }
        .onDisappear { stop() }
    }

    private func start() {
        recording = true
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            guard let name = GameDeckNames.keyCodes[event.keyCode] else { return nil }
            var parts: [String] = []
            if event.modifierFlags.contains(.control) { parts.append("LCtrl") }
            if event.modifierFlags.contains(.option) { parts.append("LAlt") }
            if event.modifierFlags.contains(.shift) { parts.append("LShift") }
            parts.append(name)
            value = parts.joined(separator: "+")
            stop()
            return nil
        }
    }

    private func stop() {
        recording = false
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}
