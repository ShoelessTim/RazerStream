import Foundation

// One supported deck, described by what it physically has.
//
// The two decks in this family agree on the wire protocol and disagree on
// nearly everything else: the Stream Controller X has a taller screen, bigger
// keys, five columns instead of four, and none of the knobs, button LEDs,
// haptics, or touchscreen the original has. Its tiles are physical keys that
// report button events rather than touch zones.
//
// So geometry and capabilities are values on a model, not global constants.
// Anything that needs to know how big a tile is, where it sits, or whether a
// control exists at all reads it from here.

/// How the tile grid reports presses.
public enum TileInput: Sendable, Equatable {
    /// Tiles are zones on a touchscreen; presses arrive as touch events with
    /// pixel coordinates (original Stream Controller).
    case touchscreen
    /// Tiles are physical keys; presses arrive as button events with ids
    /// counting up from `baseID` in row-major order (Stream Controller X,
    /// ids 0x1B–0x29 for keys 0–14 — verified on hardware).
    case keys(baseID: UInt8)
}

public struct DeviceModel: Sendable, Equatable, Identifiable {

    public let id: String
    public let productID: UInt16
    /// Product name for display. Note the USB product string is "Razer Stream
    /// Controller" on both decks, so only the product ID tells them apart.
    public let name: String

    // MARK: Screen

    public let displayWidth: Int
    public let displayHeight: Int

    // MARK: Tile grid

    /// Tile cells are not necessarily square. On the Stream Controller X the
    /// 480x270 panel is divided 5 x 3, giving 96 x 90 cells — measured on
    /// hardware by drawing full-width rules at known Y (248/256/264 render,
    /// 272/280 fall off the panel) and confirmed by lighting all 15 cells at
    /// 96x90 with no bleed or clipping.
    public let tileWidth: Int
    public let tileHeight: Int

    /// How a tile is composed for this deck. See `TileLayout`.
    public let tileLayout: TileLayout

    public let tileColumns: Int
    public let tileRows: Int
    /// X of the tile grid's left edge in the unified display space. The
    /// original indents the grid to make room for the left knob strip; the X
    /// runs its keys edge to edge.
    public let tileOriginX: Int
    public let tileInput: TileInput

    // MARK: Knobs

    public let knobCount: Int
    /// Width of one knob strip down the side of the screen, 0 when there are
    /// no knobs.
    public let knobStripWidth: Int
    /// Height of one knob's zone within its strip.
    public let knobZoneHeight: Int
    /// Event id of knob 0. The device enumerates knob presses before buttons.
    public let knobBaseID: UInt8

    // MARK: Physical buttons

    /// Physical buttons with colour LEDs under them, including the status
    /// light at index 0.
    public let buttonCount: Int
    /// Event and SET_COLOR id of button 0 (the status light).
    public let buttonBaseID: UInt8

    // MARK: Capabilities

    public let hasHaptics: Bool

    /// True when the deck has colour LEDs under physical buttons.
    public var hasButtonLEDs: Bool { buttonCount > 0 }
    /// True when the tile grid is a touchscreen rather than physical keys.
    public var hasTouchscreen: Bool { tileInput == .touchscreen }
    public var hasKnobs: Bool { knobCount > 0 }

    public var tileCount: Int { tileColumns * tileRows }

    // MARK: - Geometry

    /// Where tile `index` sits in the unified display space.
    public func tileRect(_ index: Int) -> (x: Int, y: Int, w: Int, h: Int)? {
        guard index >= 0, index < tileCount else { return nil }
        return (x: tileOriginX + (index % tileColumns) * tileWidth,
                y: (index / tileColumns) * tileHeight,
                w: tileWidth,
                h: tileHeight)
    }

    /// Where knob `index`'s strip zone sits. Knobs fill the left strip top to
    /// bottom, then the right strip.
    public func knobZoneRect(_ index: Int) -> (x: Int, y: Int, w: Int, h: Int)? {
        guard index >= 0, index < knobCount else { return nil }
        let perColumn = max(knobCount / 2, 1)
        let onLeft = index < perColumn
        return (x: onLeft ? 0 : tileOriginX + tileColumns * tileWidth,
                y: (index % perColumn) * knobZoneHeight,
                w: knobStripWidth,
                h: knobZoneHeight)
    }

    /// Tile under a touch at these panel coordinates, if any. Touches on a
    /// knob strip land outside the grid and return nil.
    public func tileIndex(atX x: Int, y: Int) -> Int? {
        guard hasTouchscreen else { return nil }
        let col = (x - tileOriginX) / tileWidth
        let row = y / tileHeight
        guard x >= tileOriginX, col >= 0, col < tileColumns,
              row >= 0, row < tileRows else { return nil }
        return row * tileColumns + col
    }

    // MARK: - Event id mapping

    /// Tile for a button event id, on decks whose tiles are physical keys.
    public func tileIndex(forButtonID id: Int) -> Int? {
        guard case .keys(let base) = tileInput else { return nil }
        let index = id - Int(base)
        guard index >= 0, index < tileCount else { return nil }
        return index
    }

    /// Knob for a button/rotate event id.
    public func knobIndex(forEventID id: Int) -> Int? {
        guard knobCount > 0 else { return nil }
        let index = id - Int(knobBaseID)
        guard index >= 0, index < knobCount else { return nil }
        return index
    }

    /// Physical button for a button event id.
    public func buttonIndex(forEventID id: Int) -> Int? {
        guard buttonCount > 0 else { return nil }
        let index = id - Int(buttonBaseID)
        guard index >= 0, index < buttonCount else { return nil }
        return index
    }

    /// The physical buttons whose LEDs the app may write: every button except
    /// index 0, which is the status light the device drives itself. Empty on
    /// decks with no buttons at all, so callers can iterate it unconditionally
    /// (`1..<buttonCount` would be an invalid range when buttonCount is 0).
    public var writableButtonIndices: Range<Int> {
        buttonCount > 1 ? 1..<buttonCount : 0..<0
    }

    /// Returns (col, row) for a tile index in this deck's grid.
    func gridPosition(forTile index: Int) -> (col: Int, row: Int)? {
        guard index >= 0, index < tileCount else { return nil }
        return (col: index % tileColumns, row: index / tileColumns)
    }

    /// SET_COLOR id for physical button `index`.
    public func buttonColorID(_ index: Int) -> UInt8? {
        guard index >= 0, index < buttonCount else { return nil }
        return buttonBaseID + UInt8(index)
    }
}

/// Everything about composing a tile that is a property of the hardware rather
/// than of the design.
///
/// The original deck is a bare touchscreen: what is drawn is what is seen, so
/// its corrections are zero. The Stream Controller X's keys are physical caps
/// over one shared LCD, which both crops and displaces what sits beneath them.
public struct TileLayout: Equatable, Sendable {

    /// Pixels around the cell that the hardware hides from view.
    ///
    /// Measure this by stepping a bar in from both opposing edges of the SAME
    /// key and averaging, so the viewing angle cancels: measuring one edge on
    /// one row and the opposite edge on another does not cancel and gives
    /// nonsense. On the X the near edge reads under 4 and the far edge 16-20
    /// vertically (about 10), under 4 against 8-12 horizontally (about 6). 10
    /// is used, since a slightly generous margin costs a few pixels of canvas
    /// while too small a one hides content outright.
    public let safeInset: Int

    /// Pixels to shift content up within the cell, without moving the cell.
    ///
    /// The grid maths is exact; the keycap aperture simply does not sit
    /// centred over its cell, so content drawn dead centre reads low.
    public let offsetY: Int

    /// How far an icon is held off the cell edge.
    public let iconInset: Int

    /// Height reserved beneath an icon for its label, or 0 to let the icon use
    /// the whole cell.
    ///
    /// The original deck uses 0 with `iconInset` 18 because that is the
    /// composition it has always drawn, and nobody working on this repo is
    /// likely to own one to check a change against. The X reserves a band so
    /// its labels clear the keycap rim.
    public let labelBand: Int

    public init(safeInset: Int = 0, offsetY: Int = 0,
                iconInset: Int = 18, labelBand: Int = 0) {
        self.safeInset = safeInset
        self.offsetY = offsetY
        self.iconInset = iconInset
        self.labelBand = labelBand
    }

    /// A bare screen: draw exactly what was composed, correct nothing.
    public static let bareScreen = TileLayout()

    /// The same composition, minus the corrections that only mean something
    /// against real hardware.
    ///
    /// The window mirror wants the tile the deck *shows*, not the deck's
    /// compensation for its own keycaps: `offsetY` exists to counter an
    /// aperture the screen does not have, so applying it there would displace
    /// the mirror too and leave the two disagreeing. The composition values
    /// stay, since those are what make the two look alike.
    public var asDrawnOnScreen: TileLayout {
        TileLayout(safeInset: safeInset, offsetY: 0,
                   iconInset: iconInset, labelBand: labelBand)
    }
}

// MARK: - The supported decks

public extension DeviceModel {

    /// Razer Stream Controller (Loupedeck Live in Razer clothing): a 4×3
    /// touchscreen grid flanked by two knob strips, with eight lit buttons
    /// underneath.
    static let streamController = DeviceModel(
        id: "streamController",
        productID: 0x0D06,
        name: "Razer Stream Controller",
        displayWidth: 480,
        displayHeight: 270,
        tileWidth: 90,
        tileHeight: 90,
        tileLayout: .bareScreen,
        tileColumns: 4,
        tileRows: 3,
        tileOriginX: 60,
        tileInput: .touchscreen,
        knobCount: 6,
        knobStripWidth: 60,
        knobZoneHeight: 90,
        knobBaseID: 1,
        buttonCount: 8,
        buttonBaseID: 7,
        hasHaptics: true
    )

    /// Razer Stream Controller X (Loupedeck Live S in Razer clothing): 15
    /// physical LCD keys filling the panel, and nothing else — no knobs, no
    /// button LEDs, no haptics, no touchscreen.
    static let streamControllerX = DeviceModel(
        id: "streamControllerX",
        productID: 0x0D09,
        name: "Razer Stream Controller X",
        displayWidth: 480,
        displayHeight: 288,
        tileWidth: 96,
        tileHeight: 96,
        tileLayout: TileLayout(safeInset: 10, offsetY: 10, iconInset: 6, labelBand: 16),
        tileColumns: 5,
        tileRows: 3,
        tileOriginX: 0,
        tileInput: .keys(baseID: 0x1B),
        knobCount: 0,
        knobStripWidth: 0,
        knobZoneHeight: 0,
        knobBaseID: 0,
        buttonCount: 0,
        buttonBaseID: 0,
        hasHaptics: false
    )

    /// Every deck this app can drive.
    static let all: [DeviceModel] = [.streamController, .streamControllerX]

    static func model(forProductID pid: UInt16) -> DeviceModel? {
        all.first { $0.productID == pid }
    }

    /// Largest tile count across all supported decks. Pages are sized to this
    /// so a profile can move between decks without losing configuration.
    static let maxTileCount: Int = all.map(\.tileCount).max() ?? 0
    /// The smallest tile count across supported decks. Used as the floor when
    /// trimming a saved page, so the file stays readable by a build that only
    /// knows about the smaller deck.
    static let minTileCount: Int = all.map(\.tileCount).min() ?? 0
    static let maxKnobCount: Int = all.map(\.knobCount).max() ?? 0
    static let maxButtonCount: Int = all.map(\.buttonCount).max() ?? 0
}
