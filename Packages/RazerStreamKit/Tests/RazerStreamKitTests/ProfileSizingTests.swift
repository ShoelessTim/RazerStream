import XCTest
@testable import RazerStreamKit

/// These two helpers decide what happens to a profile someone already has, so
/// they are worth testing directly rather than only through the app.
final class ProfileSizingTests: XCTestCase {

    // MARK: - padded

    func testPaddingFillsUpToTheTarget() {
        XCTAssertEqual([1, 2].padded(to: 5, with: 0), [1, 2, 0, 0, 0])
    }

    func testPaddingLeavesALongEnoughArrayAlone() {
        XCTAssertEqual([1, 2, 3].padded(to: 3, with: 0), [1, 2, 3])
    }

    /// The case that matters: a profile written by a build that knew about
    /// more controls than this one must not be cut down.
    func testPaddingNeverTruncates() {
        XCTAssertEqual([1, 2, 3, 4].padded(to: 2, with: 0), [1, 2, 3, 4])
    }

    func testPaddingAnEmptyArray() {
        XCTAssertEqual([Int]().padded(to: 3, with: 7), [7, 7, 7])
    }

    // MARK: - trimmingTrailing

    func testTrimmingRemovesUnusedTrailingEntries() {
        XCTAssertEqual([1, 2, 0, 0, 0].trimmingTrailing(0, floor: 2), [1, 2])
    }

    /// A 15-tile page whose extra three keys are untouched must go back to
    /// disk as the 12 an older build expects.
    func testTrimmingStopsAtTheFloor() {
        let page = Array(repeating: 0, count: 15)
        XCTAssertEqual(page.trimmingTrailing(0, floor: 12).count, 12)
    }

    /// ...but a page that actually uses the extra keys keeps them.
    func testTrimmingKeepsUsedTrailingEntries() {
        var page = Array(repeating: 0, count: 15)
        page[14] = 9
        XCTAssertEqual(page.trimmingTrailing(0, floor: 12).count, 15)
    }

    func testTrimmingKeepsAGapBeforeAUsedEntry() {
        var page = Array(repeating: 0, count: 15)
        page[13] = 9
        XCTAssertEqual(page.trimmingTrailing(0, floor: 12).count, 14)
    }

    func testTrimmingNeverGrowsAShortArray() {
        XCTAssertEqual([1, 2].trimmingTrailing(0, floor: 12), [1, 2])
    }

    /// Round trip: an old 12-tile page loads, is padded for the larger deck,
    /// and — untouched — saves back as exactly the 12 it started as.
    func testOldPageSurvivesALoadSaveRoundTrip() {
        let onDisk = Array(repeating: 0, count: 12)
        let inMemory = onDisk.padded(to: DeviceModel.maxTileCount, with: 0)
        XCTAssertEqual(inMemory.count, 15)
        let written = inMemory.trimmingTrailing(0, floor: DeviceModel.minTileCount)
        XCTAssertEqual(written, onDisk, "an untouched old profile must not change on disk")
    }
}
