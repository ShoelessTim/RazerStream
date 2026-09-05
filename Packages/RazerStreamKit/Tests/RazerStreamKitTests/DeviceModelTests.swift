import XCTest
@testable import RazerStreamKit

/// Locks down the per-deck facts that were established against real hardware.
/// Getting any of these wrong sends pixels to the wrong key or fires the wrong
/// action, both of which are silent failures on the device.
final class DeviceModelTests: XCTestCase {

    // MARK: - Stream Controller X button ids

    /// Verified on hardware: pressing top-left, top-right, centre, bottom-left
    /// and bottom-right reported 0x1B, 0x1F, 0x22, 0x25, 0x29 in that order.
    func testStreamControllerXKeyIDsMatchHardware() {
        let x = DeviceModel.streamControllerX
        XCTAssertEqual(x.tileIndex(forButtonID: 0x1B), 0,  "top-left")
        XCTAssertEqual(x.tileIndex(forButtonID: 0x1F), 4,  "top-right")
        XCTAssertEqual(x.tileIndex(forButtonID: 0x22), 7,  "centre")
        XCTAssertEqual(x.tileIndex(forButtonID: 0x25), 10, "bottom-left")
        XCTAssertEqual(x.tileIndex(forButtonID: 0x29), 14, "bottom-right")
    }

    func testStreamControllerXRejectsIDsOutsideItsRange() {
        let x = DeviceModel.streamControllerX
        XCTAssertNil(x.tileIndex(forButtonID: 0x1A), "one below the first key")
        XCTAssertNil(x.tileIndex(forButtonID: 0x2A), "one past the last key")
        XCTAssertNil(x.knobIndex(forEventID: 1), "no knobs to report")
        XCTAssertNil(x.buttonIndex(forEventID: 7), "no physical buttons to report")
        XCTAssertNil(x.buttonColorID(0), "no LEDs to address")
    }

    // MARK: - Original deck ids

    func testOriginalDeckSeparatesKnobsFromButtons() {
        let d = DeviceModel.streamController
        XCTAssertEqual(d.knobIndex(forEventID: 1), 0, "first knob")
        XCTAssertEqual(d.knobIndex(forEventID: 6), 5, "last knob")
        XCTAssertNil(d.knobIndex(forEventID: 7), "7 is the first button, not a knob")
        XCTAssertEqual(d.buttonIndex(forEventID: 7), 0, "status light")
        XCTAssertEqual(d.buttonIndex(forEventID: 14), 7, "last button")
        XCTAssertNil(d.buttonIndex(forEventID: 15))
        XCTAssertNil(d.tileIndex(forButtonID: 0x1B), "its tiles are touch, not keys")
    }

    // MARK: - Geometry

    func testGridsFillTheirPanels() {
        for model in DeviceModel.all {
            XCTAssertEqual(model.tileOriginX + model.tileColumns * model.tileWidth
                           + (model.hasKnobs ? model.knobStripWidth : 0),
                           model.displayWidth,
                           "\(model.name): grid plus right knob strip should span the panel")
            XCTAssertEqual(model.tileRows * model.tileHeight, model.displayHeight,
                           "\(model.name): rows should fill the panel height")
        }
    }

    func testTileRectsNeverOverlapOrLeaveThePanel() {
        for model in DeviceModel.all {
            var seen: [(x: Int, y: Int, w: Int, h: Int)] = []
            for i in 0..<model.tileCount {
                guard let r = model.tileRect(i) else {
                    return XCTFail("\(model.name): tile \(i) has no rect")
                }
                XCTAssertGreaterThanOrEqual(r.x, 0)
                XCTAssertLessThanOrEqual(r.x + r.w, model.displayWidth, "\(model.name) tile \(i)")
                XCTAssertLessThanOrEqual(r.y + r.h, model.displayHeight, "\(model.name) tile \(i)")
                for other in seen {
                    let disjoint = r.x >= other.x + other.w || other.x >= r.x + r.w
                        || r.y >= other.y + other.h || other.y >= r.y + r.h
                    XCTAssertTrue(disjoint, "\(model.name): tile \(i) overlaps another")
                }
                seen.append(r)
            }
        }
    }

    func testTouchLandsOnTheTileItIsInside() {
        let d = DeviceModel.streamController
        // Dead centre of each tile should resolve to that tile.
        for i in 0..<d.tileCount {
            guard let r = d.tileRect(i) else { return XCTFail("no rect for \(i)") }
            XCTAssertEqual(d.tileIndex(atX: r.x + r.w / 2, y: r.y + r.h / 2), i)
        }
        // The knob strips are outside the grid.
        XCTAssertNil(d.tileIndex(atX: 10, y: 10), "left knob strip is not a tile")
        XCTAssertNil(d.tileIndex(atX: 470, y: 10), "right knob strip is not a tile")
    }

    func testStreamControllerXReportsNoTouchTargets() {
        // Its tiles are physical keys; touch coordinates never arrive at all,
        // and must not be resolved to a tile if they somehow do.
        XCTAssertNil(DeviceModel.streamControllerX.tileIndex(atX: 100, y: 100))
    }

    // MARK: - Capabilities and lookup

    func testCapabilityFlags() {
        let d = DeviceModel.streamController
        XCTAssertTrue(d.hasKnobs); XCTAssertTrue(d.hasButtonLEDs)
        XCTAssertTrue(d.hasHaptics); XCTAssertTrue(d.hasTouchscreen)

        let x = DeviceModel.streamControllerX
        XCTAssertFalse(x.hasKnobs); XCTAssertFalse(x.hasButtonLEDs)
        XCTAssertFalse(x.hasHaptics); XCTAssertFalse(x.hasTouchscreen)
        XCTAssertEqual(x.tileCount, 15)
    }

    func testLookupByProductID() {
        XCTAssertEqual(DeviceModel.model(forProductID: 0x0D06), .streamController)
        XCTAssertEqual(DeviceModel.model(forProductID: 0x0D09), .streamControllerX)
        XCTAssertNil(DeviceModel.model(forProductID: 0x0D07))
    }

    func testPageSizingCoversEveryDeck() {
        for model in DeviceModel.all {
            XCTAssertLessThanOrEqual(model.tileCount, DeviceModel.maxTileCount)
            XCTAssertLessThanOrEqual(model.knobCount, DeviceModel.maxKnobCount)
            XCTAssertLessThanOrEqual(model.buttonCount, DeviceModel.maxButtonCount)
        }
    }
}

/// Guards the original Razer Stream Controller against regressions introduced
/// while adding the Stream Controller X.
///
/// These values are transcribed from the hardcoded constants that drove the
/// app before any of this was per-device (`RazerStreamController.buttonSize`
/// and friends). Nobody working on this repo is likely to own both decks, so
/// this is the only thing standing between a refactor and silently breaking
/// hardware that cannot be tested locally.
final class OriginalDeckRegressionTests: XCTestCase {

    private let deck = DeviceModel.streamController

    func testGeometryMatchesThePreDeviceModelConstants() {
        XCTAssertEqual(deck.productID, 0x0D06)
        XCTAssertEqual(deck.displayWidth, 480)
        XCTAssertEqual(deck.displayHeight, 270)
        XCTAssertEqual(deck.tileWidth, 90)          // was buttonSize
        XCTAssertEqual(deck.tileHeight, 90)         // was buttonSize
        XCTAssertEqual(deck.tileColumns, 4)         // was buttonColumns
        XCTAssertEqual(deck.tileRows, 3)            // was buttonRows
        XCTAssertEqual(deck.tileCount, 12)          // was buttonCount
        XCTAssertEqual(deck.tileOriginX, 60)        // was centerXOffset
        XCTAssertEqual(deck.knobCount, 6)           // was knobCount
        XCTAssertEqual(deck.knobStripWidth, 60)
        XCTAssertEqual(deck.tileColumns * deck.tileWidth, 360)   // was centerWidth
    }

    /// The X needed two physical corrections; neither may touch this deck,
    /// whose screen is bare glass with nothing covering it.
    func testNoKeycapCompensationOnATouchscreen() {
        XCTAssertEqual(deck.tileLayout.safeInset, 0)
        XCTAssertEqual(deck.tileLayout.offsetY, 0)
        XCTAssertEqual(deck.tileLayout, .bareScreen)
    }

    /// Tile n used to be drawn at x = 60 + (n % 4) * 90, y = (n / 4) * 90.
    func testTileRectsMatchTheOldFormula() {
        for n in 0..<12 {
            guard let r = deck.tileRect(n) else { return XCTFail("no rect for \(n)") }
            XCTAssertEqual(r.x, 60 + (n % 4) * 90, "tile \(n) x")
            XCTAssertEqual(r.y, (n / 4) * 90, "tile \(n) y")
            XCTAssertEqual(r.w, 90)
            XCTAssertEqual(r.h, 90)
        }
    }

    /// Touch used to resolve as col = (x - 60) / 90, row = y / 90, rejecting
    /// anything outside the 4x3 grid.
    func testTouchMappingMatchesTheOldFormula() {
        for x in stride(from: 0, to: 480, by: 7) {
            for y in stride(from: 0, to: 270, by: 7) {
                let col = (x - 60) / 90, row = y / 90
                let expected = (x >= 60 && col >= 0 && col < 4 && row >= 0 && row < 3)
                    ? row * 4 + col : nil
                XCTAssertEqual(deck.tileIndex(atX: x, y: y), expected,
                               "touch (\(x), \(y))")
            }
        }
    }

    /// Knob presses were ids 1-6, buttons 7-14, and button n's LED was id 7+n.
    func testControlIDsMatchTheOldFormula() {
        for id in 1...6 { XCTAssertEqual(deck.knobIndex(forEventID: id), id - 1) }
        for id in 7...14 { XCTAssertEqual(deck.buttonIndex(forEventID: id), id - 7) }
        for n in 0..<8 { XCTAssertEqual(deck.buttonColorID(n).map(Int.init), 7 + n) }
        XCTAssertNil(deck.knobIndex(forEventID: 7))
        XCTAssertNil(deck.buttonIndex(forEventID: 15))
    }

    /// It is a touchscreen: key-style button ids must not resolve to tiles.
    func testKeyIDsDoNotApply() {
        for id in 0x1B...0x29 { XCTAssertNil(deck.tileIndex(forButtonID: id)) }
    }
}

extension OriginalDeckRegressionTests {

    /// The tile composition it shipped with: icons fitted into the cell inset
    /// 18 all round, and no reserved label band. The X reserves a band and
    /// insets less because its keycaps hide the cell edges; that must not
    /// leak back onto a deck whose screen is bare glass.
    func testTileCompositionIsUnchanged() {
        XCTAssertEqual(deck.tileLayout.iconInset, 18)
        XCTAssertEqual(deck.tileLayout.labelBand, 0)

        let x = DeviceModel.streamControllerX
        XCTAssertEqual(x.tileLayout.iconInset, 6)
        XCTAssertEqual(x.tileLayout.labelBand, 16)
        XCTAssertEqual(x.tileLayout.offsetY, 10)
        XCTAssertEqual(x.tileLayout.safeInset, 10)
    }
}

extension OriginalDeckRegressionTests {

    /// Knob zones used to be placed as x = 0 for knobs 0-2 and
    /// x = centerXOffset + centerWidth (420) for 3-5, y = (i % 3) * 90,
    /// each 60x90.
    func testKnobZoneRectsMatchTheOldFormula() {
        for i in 0..<6 {
            guard let r = deck.knobZoneRect(i) else { return XCTFail("no zone for \(i)") }
            XCTAssertEqual(r.x, i < 3 ? 0 : 420, "knob \(i) x")
            XCTAssertEqual(r.y, (i % 3) * 90, "knob \(i) y")
            XCTAssertEqual(r.w, 60)
            XCTAssertEqual(r.h, 90)
        }
        XCTAssertNil(deck.knobZoneRect(6))
        XCTAssertNil(deck.knobZoneRect(-1))
    }
}

/// The page-sizing floor that keeps saved profiles readable by older builds.
final class TileCountBoundsTests: XCTestCase {

    func testMinAndMaxSpanTheSupportedDecks() {
        XCTAssertEqual(DeviceModel.minTileCount, 12, "the 4x3 deck")
        XCTAssertEqual(DeviceModel.maxTileCount, 15, "the 5x3 deck")
        for model in DeviceModel.all {
            XCTAssertGreaterThanOrEqual(model.tileCount, DeviceModel.minTileCount)
            XCTAssertLessThanOrEqual(model.tileCount, DeviceModel.maxTileCount)
        }
    }
}
