// Protocol constants ported from foxxyz/loupedeck constants.js and device.js

import Foundation

// MARK: - Device Identity

public enum RazerStreamController {
    public static let vendorID: UInt16 = 0x1532

    /// Product IDs, kept for discovery. Everything about what a deck actually
    /// has — screen size, tile grid, knobs, LEDs — lives on DeviceModel,
    /// because the two decks share almost none of it.
    public static let productID: UInt16 = DeviceModel.streamController.productID
    public static let productIDX: UInt16 = DeviceModel.streamControllerX.productID

    /// One display ID ("\x00M") covers the whole panel on both decks;
    /// coordinates select the region.
    public static let displayID: [UInt8] = [0x00, 0x4D]   // "\0M"
}

// MARK: - Protocol Commands

public enum Command: UInt8 {
    case buttonPress    = 0x00
    case knobRotate     = 0x01
    case setColor       = 0x02
    case serial         = 0x03
    case reset          = 0x06
    case version        = 0x07
    case setBrightness  = 0x09
    case mcu            = 0x0D
    case draw           = 0x0F
    case frameBuffer    = 0x10
    case setVibration   = 0x1B
    case touch          = 0x4D
    case touchCT        = 0x52
    case touchEnd       = 0x6D
    case touchEndCT     = 0x72
}

// MARK: - Display IDs

public enum DisplayID: UInt8 {
    case left   = 0x00
    case center = 0x01
    case right  = 0x02
    case knob   = 0x03
}

// MARK: - Haptic

public enum Haptic: UInt8 {
    case short      = 0x01
    case medium     = 0x0A
    case long       = 0x0F
    case veryLong   = 0x76
    case buzz       = 0x70
    case rumble1    = 0x77
    case rumble2    = 0x78
    case riseFall   = 0x6A
}

// MARK: - Serial / WebSocket Frame

enum WSOpcodes {
    static let binary: UInt8 = 0x82   // FIN=1, opcode=2 (binary frame)
}

// Max brightness level the device accepts
public let maxBrightness: UInt8 = 10
