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

    /// Pixels around each cell that the hardware hides from view.
    ///
    /// The Stream Controller X's keys are physical caps sitting over one shared
    /// LCD, and each cap's rim crops the cell it covers. Measured head-on by
    /// stepping a 3px bar in from each edge across the middle row: at 5px in
    /// the bar is hidden on the bottom, left and right edges, at 8px it is
    /// visible, so about 7px is lost on each of those. The top reads under
    /// 2px, which is likely the camera still sitting slightly high; 8 is used
    /// on all four edges since a margin that is too generous only costs a few
    /// pixels of canvas, while one that is too small hides content outright.
    /// The original deck is a bare touchscreen with nothing covering it.
    public let contentInset: Int

    /// How far an icon is inset from the edge of its cell, and how much room
    /// is reserved under it for a label.
    ///
    /// These are per-device rather than fixed so the original deck keeps the
    /// exact composition it shipped with (icon inset 18, no reserved band —
    /// the values its rendering has always used) while the X gets the layout
    /// its keycaps need. Nobody working on this repo is likely to own both
    /// decks, so the safe default for hardware that cannot be tested is to
    /// change nothing about it.
    public let iconInset: Int
    public let labelBandHeight: Int

    /// Pixels to shift a tile's content up within its cell.
    ///
    /// The grid itself is correct, but the keycap aperture does not sit
    /// centred on the cell beneath it: content drawn dead centre reads low.
    /// This nudges what is drawn without moving the cell, so the grid maths
    /// stays exact. Zero on a bare touchscreen.
    public let contentOffsetY: Int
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

    /// SET_COLOR id for physical button `index`.
    public func buttonColorID(_ index: Int) -> UInt8? {
        guard index >= 0, index < buttonCount else { return nil }
        return buttonBaseID + UInt8(index)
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
        contentInset: 0,
        iconInset: 18,
        labelBandHeight: 0,
        contentOffsetY: 0,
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
        contentInset: 10,
        iconInset: 6,
        labelBandHeight: 16,
        contentOffsetY: 10,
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
    static let maxKnobCount: Int = all.map(\.knobCount).max() ?? 0
    static let maxButtonCount: Int = all.map(\.buttonCount).max() ?? 0
}
