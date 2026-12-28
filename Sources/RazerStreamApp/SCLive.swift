import Foundation
import OBSKit

// Live Star Citizen state, read from the same Firebase relay slot the phone
// app uses (users/<uid>/live). Read-only for now. Personal use only: CIG's
// telemetry licence is non-commercial.

struct SCLiveState: Equatable {
    var shipName: String?
    var shipClass: String?
    var hull: Double?       // 0...1
    var shields: Double?    // 0...1
    var fuelH: Double?
    var fuelQ: Double?
    var landed: Bool?
    var location: String?
    var cash: Int?
    var updatedMs: Int64?
    // Added by the relay as the PC side learns them; all optional.
    var gear: String?
    var lights: Bool?
    var qt: String?
    var qtSpool: Double?
    var shieldsOn: Bool?
    var powerOn: Bool?
    var wpnOn: Bool?
    var thrOn: Bool?
    var masterMode: String?
    var vtol: Bool?
    var doorsOpen: Bool?

    var manufacturer: SCManufacturer { .from(className: shipClass) }

    /// The relay heartbeats every 45 s; older than that means the game is closed.
    func isFresh(now: Date = Date()) -> Bool {
        guard let t = updatedMs else { return false }
        return now.timeIntervalSince1970 * 1000 - Double(t) < 90_000
    }

    init() {}

    private static func text(_ v: Any?) -> String? {
        if let s = v as? String { return s }
        if let n = v as? NSNumber { return n.stringValue }
        return nil
    }

    init(json: [String: Any]) {
        let ship = json["ship"] as? [String: Any] ?? [:]
        shipName = ship["name"] as? String
        shipClass = ship["class"] as? String
        hull = (ship["hull"] as? NSNumber)?.doubleValue
        shields = (ship["shields"] as? NSNumber)?.doubleValue
        fuelH = (ship["fuelH"] as? NSNumber)?.doubleValue
        fuelQ = (ship["fuelQ"] as? NSNumber)?.doubleValue
        landed = ship["landed"] as? Bool
        location = json["loc"] as? String
        cash = (json["cash"] as? NSNumber)?.intValue
        updatedMs = (json["t"] as? NSNumber)?.int64Value
        gear = Self.text(ship["gear"])
        lights = ship["lights"] as? Bool
        qt = ship["qt"] as? String
        qtSpool = (ship["qtSpool"] as? NSNumber)?.doubleValue
        shieldsOn = ship["shieldsOn"] as? Bool
        powerOn = ship["powerOn"] as? Bool
        wpnOn = ship["wpnOn"] as? Bool
        thrOn = ship["thrOn"] as? Bool
        masterMode = ship["masterMode"] as? String
        vtol = ship["vtol"] as? Bool
        doorsOpen = ship["doorsOpen"] as? Bool
    }
}

struct SCRelayConfig: Codable, Equatable {
    var dbUrl: String
    var apiKey: String
    var uid: String
    var refreshToken: String

    static var fileURL: URL {
        let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("RazerStream", isDirectory: true)
        return dir.appendingPathComponent("sc-relay.json")
    }

    /// The same four values the PC's relay.json holds; copy that file here.
    static func load() -> SCRelayConfig? {
        guard let data = try? Data(contentsOf: fileURL) else { return nil }
        return try? JSONDecoder().decode(SCRelayConfig.self, from: data)
    }

    func save() {
        try? FileManager.default.createDirectory(at: Self.fileURL.deletingLastPathComponent(),
                                                 withIntermediateDirectories: true)
        if let data = try? JSONEncoder().encode(self) { try? data.write(to: Self.fileURL, options: .atomic) }
    }
}

@MainActor
final class SCLiveMonitor: ObservableObject {
    @Published private(set) var state = SCLiveState()
    @Published private(set) var connected = false
    /// Called when the manufacturer of the flown ship changes.
    var onManufacturerChange: ((SCManufacturer) -> Void)?

    private var task: Task<Void, Never>?
    private var idToken: String?
    private var tokenExpiry = Date.distantPast
    private var lastManufacturer: SCManufacturer?

    func start() {
        guard task == nil else { return }
        task = Task { [weak self] in
            while !Task.isCancelled {
                await self?.poll()
                try? await Task.sleep(nanoseconds: 4_000_000_000)
            }
        }
    }

    func stop() { task?.cancel(); task = nil }

    private func poll() async {
        guard var cfg = SCRelayConfig.load() else { connected = false; return }
        do {
            if Date() > tokenExpiry { try await refresh(&cfg) }
            guard let token = idToken,
                  let url = URL(string: "\(cfg.dbUrl.trimmingCharacters(in: CharacterSet(charactersIn: "/")))/users/\(cfg.uid)/live.json?auth=\(token)")
            else { return }
            let (data, _) = try await URLSession.shared.data(from: url)
            guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                connected = false; return
            }
            apply(SCLiveState(json: obj))
            connected = true
        } catch {
            connected = false
            tokenExpiry = .distantPast
        }
    }

    private func refresh(_ cfg: inout SCRelayConfig) async throws {
        var req = URLRequest(url: URL(string: "https://securetoken.googleapis.com/v1/token?key=\(cfg.apiKey)")!)
        req.httpMethod = "POST"
        req.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        var form = URLComponents()
        form.queryItems = [URLQueryItem(name: "grant_type", value: "refresh_token"),
                           URLQueryItem(name: "refresh_token", value: cfg.refreshToken)]
        req.httpBody = form.percentEncodedQuery?.data(using: .utf8)
        let (data, _) = try await URLSession.shared.data(for: req)
        guard let r = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              let token = r["id_token"] as? String else { throw URLError(.userAuthenticationRequired) }
        idToken = token
        tokenExpiry = Date().addingTimeInterval((Double(r["expires_in"] as? String ?? "3600") ?? 3600) - 120)
        if let rt = r["refresh_token"] as? String, rt != cfg.refreshToken {
            cfg.refreshToken = rt
            cfg.save()
        }
    }

    private func apply(_ new: SCLiveState) {
        if new != state { state = new }
        guard new.isFresh(), new.shipClass != nil else { return }
        let m = new.manufacturer
        if m != lastManufacturer {
            lastManufacturer = m
            onManufacturerChange?(m)
        }
    }
}

// MARK: - Tiles

/// A status tile fed by the live game state. Assigned per tile like an OBS role.
enum SCTileRole: String, Codable, CaseIterable, Hashable {
    case ship, hull, shields, fuelH, fuelQ, gear, lights, quantum, power, masterMode, cash

    var displayName: String {
        switch self {
        case .ship:       return "Ship"
        case .hull:       return "Hull"
        case .shields:    return "Shields"
        case .fuelH:      return "H2 fuel"
        case .fuelQ:      return "QT fuel"
        case .gear:       return "Landing gear"
        case .lights:     return "Lights"
        case .quantum:    return "Quantum"
        case .power:      return "Power"
        case .masterMode: return "Mode"
        case .cash:       return "aUEC"
        }
    }
}

enum SCFaces {
    /// Builds the tile face for a role. Unknown values show a dash in the
    /// dim neutral colour rather than guessing; a stale feed shows OFFLINE.
    static func face(for role: SCTileRole, state: SCLiveState, now: Date = Date()) -> OBSFace {
        let t = state.manufacturer.theme
        guard state.isFresh(now: now) else {
            return OBSFace(title: role.displayName, value: "OFFLINE", colorHex: "1C1C1C", icon: nil)
        }
        func pct(_ v: Double?) -> String { v.map { "\(Int((min(max($0, 0), 1) * 100).rounded()))%" } ?? "-" }
        func level(_ v: Double?) -> String {
            guard let v else { return t.base }
            return v < 0.25 ? t.bad : (v < 0.5 ? t.warn : t.base)
        }
        func flag(_ v: Bool?, on: String, off: String) -> OBSFace {
            switch v {
            case .some(true):  return OBSFace(title: role.displayName, value: on, colorHex: t.accent)
            case .some(false): return OBSFace(title: role.displayName, value: off, colorHex: t.base)
            case .none:        return OBSFace(title: role.displayName, value: "-", colorHex: t.base)
            }
        }
        switch role {
        case .ship:       return OBSFace(title: state.manufacturer.displayName, value: state.shipName ?? "-", colorHex: t.accent)
        case .hull:       return OBSFace(title: "Hull", value: pct(state.hull), colorHex: level(state.hull))
        case .shields:    return OBSFace(title: "Shields", value: pct(state.shields), colorHex: level(state.shields))
        case .fuelH:      return OBSFace(title: "H2 fuel", value: pct(state.fuelH), colorHex: level(state.fuelH))
        case .fuelQ:      return OBSFace(title: "QT fuel", value: pct(state.fuelQ), colorHex: level(state.fuelQ))
        case .gear:       return OBSFace(title: "Gear", value: state.gear?.uppercased() ?? "-", colorHex: t.base)
        case .lights:     return flag(state.lights, on: "ON", off: "OFF")
        case .quantum:    return OBSFace(title: "Quantum", value: state.qt?.uppercased() ?? "-",
                                         colorHex: (state.qt ?? "").lowercased().contains("idle") || state.qt == nil ? t.base : t.accent)
        case .power:      return flag(state.powerOn, on: "ON", off: "OFF")
        case .masterMode: return OBSFace(title: "Mode", value: state.masterMode?.uppercased() ?? "-", colorHex: t.base)
        case .cash:       return OBSFace(title: "aUEC", value: state.cash.map { $0.formatted() } ?? "-", colorHex: t.base)
        }
    }
}
