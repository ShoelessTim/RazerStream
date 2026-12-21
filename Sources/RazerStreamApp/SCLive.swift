import Foundation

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

    var manufacturer: SCManufacturer { .from(className: shipClass) }

    /// The relay heartbeats every 45 s; older than that means the game is closed.
    func isFresh(now: Date = Date()) -> Bool {
        guard let t = updatedMs else { return false }
        return now.timeIntervalSince1970 * 1000 - Double(t) < 90_000
    }

    init() {}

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
