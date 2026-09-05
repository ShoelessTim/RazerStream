import XCTest
@testable import RazerStreamKit

final class DeviceCommandTests: XCTestCase {

    func testSetBrightnessEncoding() {
        let (cmd, payload) = DeviceCommand.setBrightness(7).encode()
        XCTAssertEqual(cmd, .setBrightness)
        XCTAssertEqual(payload, Data([0x07]), "Single byte — a 0x00 prefix blanks the panel")
    }

    func testSetBrightnessClamped() {
        let (_, payload) = DeviceCommand.setBrightness(99).encode()
        XCTAssertEqual(payload[0], maxBrightness, "Should clamp to maxBrightness")
    }

    func testSetButtonColor() {
        let (cmd, payload) = DeviceCommand.setButtonColor(button: 3, r: 255, g: 128, b: 0).encode()
        XCTAssertEqual(cmd, .setColor)
        XCTAssertEqual(payload, Data([0x03, 255, 128, 0]))
    }

    /// Unpacks a FRAMEBUFF payload header: display id, then x/y/w/h big-endian.
    private func header(_ payload: Data) -> (x: Int, y: Int, w: Int, h: Int) {
        XCTAssertEqual(payload[0], 0x00)
        XCTAssertEqual(payload[1], 0x4D)
        func be(_ i: Int) -> Int { Int(payload[i]) << 8 | Int(payload[i + 1]) }
        return (be(2), be(4), be(6), be(8))
    }

    func testTileImageOffsetOriginalDeck() {
        // Tile 4 on a 4-wide grid is row=1, col=0 → x=60 (past the left knob
        // strip), y=90, and tiles are 90px.
        let (cmd, payload) = DeviceCommand
            .setTileImage(model: .streamController, tile: 4, rgb565: Data()).encode()
        XCTAssertEqual(cmd, .frameBuffer)
        let h = header(payload)
        XCTAssertEqual(h.x, 60)
        XCTAssertEqual(h.y, 90)
        XCTAssertEqual(h.w, 90)
        XCTAssertEqual(h.h, 90)
    }

    func testTileImageOffsetStreamControllerX() {
        // Tile 4 on a 5-wide grid is row=0, col=4 → x=4*96, y=0, no left
        // knob strip to skip, and 96px square cells on a 480x288 panel.
        let (cmd, payload) = DeviceCommand
            .setTileImage(model: .streamControllerX, tile: 4, rgb565: Data()).encode()
        XCTAssertEqual(cmd, .frameBuffer)
        let h = header(payload)
        XCTAssertEqual(h.x, 384)
        XCTAssertEqual(h.y, 0)
        XCTAssertEqual(h.w, 96)
        XCTAssertEqual(h.h, 96)
    }

    func testLastTileOfEachDeckStaysOnPanel() {
        for model in DeviceModel.all {
            let (_, payload) = DeviceCommand
                .setTileImage(model: model, tile: model.tileCount - 1, rgb565: Data()).encode()
            let h = header(payload)
            XCTAssertLessThanOrEqual(h.x + h.w, model.displayWidth,
                                     "\(model.name): last tile runs off the right edge")
            XCTAssertLessThanOrEqual(h.y + h.h, model.displayHeight,
                                     "\(model.name): last tile runs off the bottom edge")
        }
    }

    func testOutOfRangeTileEncodesNothing() {
        let (_, payload) = DeviceCommand
            .setTileImage(model: .streamControllerX, tile: 99, rgb565: Data([1, 2])).encode()
        XCTAssertTrue(payload.isEmpty, "Out-of-range tile must not draw at a wrong position")
    }

    func testVibrateEncoding() {
        let (cmd, payload) = DeviceCommand.vibrate(.short).encode()
        XCTAssertEqual(cmd, .setVibration)
        XCTAssertEqual(payload, Data([Haptic.short.rawValue]))
    }

    func testRequestVersion() {
        let (cmd, payload) = DeviceCommand.requestVersion.encode()
        XCTAssertEqual(cmd, .version)
        XCTAssertTrue(payload.isEmpty)
    }

    func testReset() {
        let (cmd, _) = DeviceCommand.reset.encode()
        XCTAssertEqual(cmd, .reset)
    }
}
