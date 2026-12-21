import Foundation

// Star Citizen manufacturer themes. The relay gives the ship's class name
// (for example "DRAK_Clipper"), whose prefix identifies the manufacturer.
// Original colours only; no manufacturer logos or trademarks are used.

enum SCManufacturer: String, Codable, CaseIterable, Hashable {
    case drake, argo, aegis, anvil, rsi, origin, crusader, misc, banu, esperia, consolidated, aopoa, mirai, tumbril, greycat, other

    var displayName: String {
        switch self {
        case .drake:        return "Drake"
        case .argo:         return "Argo"
        case .aegis:        return "Aegis"
        case .anvil:        return "Anvil"
        case .rsi:          return "RSI"
        case .origin:       return "Origin"
        case .crusader:     return "Crusader"
        case .misc:         return "MISC"
        case .banu:         return "Banu"
        case .esperia:      return "Esperia"
        case .consolidated: return "Consolidated Outland"
        case .aopoa:        return "AopoA"
        case .mirai:        return "Mirai"
        case .tumbril:      return "Tumbril"
        case .greycat:      return "Greycat"
        case .other:        return "Other"
        }
    }

    /// Class-name prefixes (upper case) that map to this manufacturer.
    private var prefixes: [String] {
        switch self {
        case .drake:        return ["DRAK"]
        case .argo:         return ["ARGO"]
        case .aegis:        return ["AEGS"]
        case .anvil:        return ["ANVL"]
        case .rsi:          return ["RSI"]
        case .origin:       return ["ORIG"]
        case .crusader:     return ["CRUS"]
        case .misc:         return ["MISC"]
        case .banu:         return ["BANU"]
        case .esperia:      return ["ESPR"]
        case .consolidated: return ["CNOU"]
        case .aopoa:        return ["AOPOA"]
        case .mirai:        return ["MRAI"]
        case .tumbril:      return ["TMBL"]
        case .greycat:      return ["GRIN"]
        case .other:        return []
        }
    }

    static func from(className: String?) -> SCManufacturer {
        guard let name = className?.uppercased(), !name.isEmpty else { return .other }
        let head = name.split(separator: "_").first.map(String.init) ?? name
        return allCases.first { $0.prefixes.contains(head) } ?? .other
    }

    /// Tile and LED palette. `accent` is the brand-feel colour, `base` the
    /// tile background, `warn` and `ok` keep status colours readable on it.
    var theme: SCTheme {
        switch self {
        case .drake:        return SCTheme(accent: "F26B1D", base: "2B1D14")   // rusted industrial orange
        case .argo:         return SCTheme(accent: "E8C21A", base: "2A2612")   // work-yellow
        case .aegis:        return SCTheme(accent: "7FA6C9", base: "151D26")   // cold military steel
        case .anvil:        return SCTheme(accent: "6E8B5A", base: "1A2016")   // olive drab
        case .rsi:          return SCTheme(accent: "4DB6E6", base: "12212B")   // clean blue
        case .origin:       return SCTheme(accent: "E6DCC8", base: "1E1C18")   // luxury ivory
        case .crusader:     return SCTheme(accent: "2E9E8F", base: "122320")   // teal
        case .misc:         return SCTheme(accent: "C9A24A", base: "241E12")   // brass
        case .banu:         return SCTheme(accent: "B06AD6", base: "211528")   // alien violet
        case .esperia:      return SCTheme(accent: "D6523A", base: "27140F")   // ember
        case .consolidated: return SCTheme(accent: "8FA3AD", base: "1A2023")   // grey-blue
        case .aopoa:        return SCTheme(accent: "9AE08B", base: "17241A")   // pale green
        case .mirai:        return SCTheme(accent: "E05A7A", base: "28151B")   // neon rose
        case .tumbril:      return SCTheme(accent: "B5B34A", base: "22220F")   // utility lime
        case .greycat:      return SCTheme(accent: "A0A0A8", base: "1E1E22")   // neutral
        case .other:        return SCTheme(accent: "7C8A99", base: "1C2127")
        }
    }
}

struct SCTheme: Equatable {
    var accent: String   // hex, no leading #
    var base: String
    var ok: String = "3DDC84"
    var warn: String = "FFB020"
    var bad: String = "FF4D4D"
}
