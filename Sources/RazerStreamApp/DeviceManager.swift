import Foundation
import AppKit
import RazerStreamKit

// Owns the device connection for the app's lifetime: connects, auto-reconnects,
// pushes the current page's layout, and routes events to the ActionEngine.

@MainActor
final class DeviceManager: ObservableObject {

    @Published var connected = false
    /// Which deck is connected. Nil when nothing is attached.
    @Published private(set) var model: DeviceModel?
    /// Set when a deck is attached but the app cannot open its serial port,
    /// which is otherwise a completely silent failure. Nil when there is
    /// nothing to report.
    @Published private(set) var connectionIssue: String?
    @Published var firmware: String = "—"
    @Published var serial: String = "—"
    @Published var lastEvent: String = "—"

    /// The deck the UI should draw. Falls back to the last one seen (then to
    /// the original Stream Controller) so the window still mirrors the right
    /// hardware while it is unplugged, instead of snapping to a default shape
    /// the moment the cable comes out.
    var layout: DeviceModel { model ?? Self.lastSeenModel }

    private static let lastSeenKey = "lastSeenDeviceModelID"

    private static var lastSeenModel: DeviceModel {
        let id = UserDefaults.standard.string(forKey: lastSeenKey)
        return DeviceModel.all.first { $0.id == id } ?? .streamController
    }

    private var device: RazerStreamDevice?
    private var eventTask: Task<Void, Never>?
    private var reconnectTask: Task<Void, Never>?
    private var pushTask: Task<Void, Never>?
    private var brightnessTask: Task<Void, Never>?
    private var ledWriteTask: Task<Void, Never>?
    private var liveTileTask: Task<Void, Never>?
    private var systemMeterTask: Task<Void, Never>?
    private var idleCheckTask: Task<Void, Never>?
    private let appSwitchMonitor = AppSwitchMonitor()
    weak var store: ProfileStore?

    // Runtime control state (not persisted)
    @Published var toggleStates: [String: Bool] = [:]   // "p0-t3" → on/off
    private var activeTouches: [Int: Int] = [:]          // touchID → tile index
    private var shiftReturnPage: Int?

    // Knob acceleration: two rotate events on the same knob closer together
    // than this count as a fast turn and step the assigned action further.
    private var lastKnobRotate: [Int: Date] = [:]
    private static let fastTurnInterval: TimeInterval = 0.12

    // Idle dimming
    private var lastInputAt = Date()
    private var isDimmed = false

    func toggleKey(tile: Int) -> String { "p\(store?.currentPageIndex ?? 0)-t\(tile)" }
    func toggleKey(button: Int) -> String { "p\(store?.currentPageIndex ?? 0)-b\(button)" }

    func start(store: ProfileStore) {
        self.store = store
        connectLoop()
        startLiveTileClock()
        startSystemMeterClock()
        startIdleCheck()
        observeWake()
        appSwitchMonitor.start(store: store, deviceManager: self)
    }

    /// Drops the device session when the Mac wakes.
    ///
    /// Sleeping breaks the deck's side of the session while leaving our file
    /// descriptors perfectly valid, so writes keep "succeeding" into nothing
    /// and the app cheerfully reports Connected with a blank deck. The kit's
    /// heartbeat catches this on its own, but the wake notification tells us
    /// immediately and for free, so the deck is back within a reconnect poll
    /// instead of after the silence timeout.
    private func observeWake() {
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.device != nil else { return }
                self.teardownSession(reason: "woke from sleep")
            }
        }
    }

    /// Closes the current session and lets `connectLoop` open a fresh one.
    private func teardownSession(reason: String) {
        lastEvent = "Reconnecting (\(reason))"
        connected = false
        model = nil
        pushTask?.cancel()
        ledWriteTask?.cancel()
        eventTask?.cancel()
        device?.close()
        device = nil
    }

    func stop() {
        eventTask?.cancel()
        reconnectTask?.cancel()
        pushTask?.cancel()
        brightnessTask?.cancel()
        ledWriteTask?.cancel()
        liveTileTask?.cancel()
        systemMeterTask?.cancel()
        idleCheckTask?.cancel()
        appSwitchMonitor.stop()
        device?.close()
        device = nil
        connected = false
    }

    // MARK: - Idle dimming

    // Screen brightness used while idle-dimmed. 1 matches the device's own
    // lowest visible step (0 is fully off and can look like a disconnect).
    private static let idleScreenBrightness: UInt8 = 1

    private func startIdleCheck() {
        idleCheckTask?.cancel()
        // Explicit MainActor task: DeviceManager is @MainActor and checkIdle
        // mutates device state; a detached background hop was never intended.
        idleCheckTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(30))
                if Task.isCancelled { return }
                self?.checkIdle()
            }
        }
    }

    private func checkIdle() {
        guard IdleDimming.isEnabled, connected, !isDimmed, let device, let store else { return }
        let timeout = TimeInterval(IdleDimming.minutes * 60)
        guard timeout > 0, Date().timeIntervalSince(lastInputAt) >= timeout else { return }
        isDimmed = true
        // Cancel any in-flight full-brightness / full-LED push so dimming
        // is not immediately undone by a late brightnessTask or pushTask.
        brightnessTask?.cancel()
        ledWriteTask?.cancel()
        try? device.send(.setBrightness(Self.idleScreenBrightness))
        setButtonLEDs(device: device, page: store.resolvedCurrentPage, dimmed: true)
    }

    /// Marks real device input (button, knob, touch); wakes the panel and
    /// button LEDs back to their configured brightness first, if they had
    /// dimmed for being idle.
    private func noteInput() {
        lastInputAt = Date()
        guard isDimmed, let device, let store else { return }
        isDimmed = false
        brightnessTask?.cancel()
        ledWriteTask?.cancel()
        try? device.send(.setBrightness(store.activeProfile.brightness))
        setButtonLEDs(device: device, page: store.resolvedCurrentPage, dimmed: false)
        // Live tiles were paused while dimmed; refresh once on wake so the
        // clock/meter are not stuck on the last pre-dim frame.
        refreshLiveTiles()
        refreshSystemMeterTiles()
    }

    // Faint but still visible, roughly matching the touchscreen's own
    // dim-to-lowest-step level.
    private static let dimmedLEDFactor = 0.12

    /// Effective LED scale for the current idle state (manual LED brightness
    /// multiplied by the idle dim factor when dimmed).
    private var effectiveLEDScale: Double {
        ledBrightnessScale * (isDimmed ? Self.dimmedLEDFactor : 1)
    }

    /// Screen brightness to send right now, respecting idle dim.
    private var effectiveScreenBrightness: UInt8 {
        isDimmed ? Self.idleScreenBrightness : (store?.activeProfile.brightness ?? 8)
    }

    /// Scales every configurable button LED down to a faint glow (or back
    /// up to its configured color). Index 0 / physical ID 7 is always
    /// skipped, same as every other place that writes button LEDs, since
    /// that one is the status light the device manages on its own; it is
    /// never written by this app at all, dimmed or not, so it stays
    /// visible at its own brightness regardless of idle state.
    ///
    /// Paced the same as pushCurrentPage's button loop (~20ms apart): firing
    /// all 7 SET_COLOR commands back to back with no delay overruns the
    /// device's serial buffer and gets silently dropped. Cancelable via
    /// ledWriteTask so dim/wake and pushBrightness do not stack races.
    private func setButtonLEDs(device: RazerStreamDevice, page: Page, dimmed: Bool) {
        guard device.model.hasButtonLEDs else { return }
        let model = device.model
        let scale = ledBrightnessScale * (dimmed ? Self.dimmedLEDFactor : 1)
        ledWriteTask?.cancel()
        ledWriteTask = Task {
            for i in model.writableButtonIndices where page.buttons.indices.contains(i) {
                if Task.isCancelled { return }
                guard let colorID = model.buttonColorID(i) else { continue }
                let (r, g, b) = Self.scaledRGB(fromHex: page.buttons[i].ledHex, scale: scale)
                try? device.send(.setButtonColor(button: Int(colorID), r: r, g: g, b: b))
                try? await Task.sleep(for: .milliseconds(20))
            }
        }
    }

    // MARK: - Live tiles (self-updating content: clock, CPU/RAM meter)

    /// Redraws every live tile and knob zone on the current page once a
    /// minute, timed to land right on the minute boundary so the clock
    /// changes exactly when a real clock would. Covers everything except
    /// the meter, which needs a much faster cadence (see below) and would
    /// otherwise sit stale for up to 59 seconds.
    private func startLiveTileClock() {
        liveTileTask?.cancel()
        liveTileTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                let now = Date()
                let secondsIntoMinute = Calendar.current.component(.second, from: now)
                let delay = Double(60 - secondsIntoMinute)
                try? await Task.sleep(for: .seconds(delay))
                if Task.isCancelled { return }
                self.refreshLiveTiles()
            }
        }
    }

    private func refreshLiveTiles() {
        // Skip while idle-dimmed: each tile is a large RGB565 framebuffer,
        // and the CPU/RAM meter already runs every 2s. Flooding the serial
        // port during dim was a soft-fail path (device stops responding or
        // the deck looks dead until unplug). Content is refreshed on wake
        // via the next noteInput-driven redraw or the next timer tick after.
        guard connected, !isDimmed, let store else { return }
        let page = store.resolvedCurrentPage
        for (i, tile) in page.tiles.enumerated() where tile.liveContent != .none {
            pushTile(i)
        }
        for (i, knob) in page.knobs.enumerated() where knob.liveContent != .none {
            pushKnobZone(i)
        }
    }

    /// CPU/RAM only; every 2 seconds so the meter actually reads as live
    /// instead of updating once a minute like the clock.
    private func startSystemMeterClock() {
        systemMeterTask?.cancel()
        systemMeterTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                if Task.isCancelled { return }
                self?.refreshSystemMeterTiles()
            }
        }
    }

    private func refreshSystemMeterTiles() {
        guard connected, !isDimmed, let store else { return }
        let page = store.resolvedCurrentPage
        for (i, tile) in page.tiles.enumerated() where tile.liveContent == .systemMeter {
            pushTile(i)
        }
        for (i, knob) in page.knobs.enumerated() where knob.liveContent == .systemMeter {
            pushKnobZone(i)
        }
    }

    // MARK: - Connection

    private func connectLoop() {
        reconnectTask?.cancel()
        reconnectTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                if self.device == nil {
                    do {
                        let (dev, events) = try RazerStreamDevice.connect()
                        self.device = dev
                        self.model = dev.model
                        self.connectionIssue = nil
                        UserDefaults.standard.set(dev.model.id, forKey: Self.lastSeenKey)
                        self.pump(events)
                    } catch {
                        // No deck attached is the normal idle case and stays
                        // quiet. A deck that IS attached but will not open is
                        // not normal: something else on the Mac is holding the
                        // serial port (BetterTouchTool and the old Loupedeck
                        // software both claim this hardware). That used to be
                        // swallowed here, so the app looked identical to
                        // having nothing plugged in while every Apply silently
                        // did nothing. Say so instead.
                        let attached = SerialTransport.discover().first
                        self.connectionIssue = attached.map { found in
                            "\(found.model.name) is plugged in but could not be opened. "
                            + "Another app is probably using it — quit anything with "
                            + "Stream Deck or Loupedeck support (BetterTouchTool, the "
                            + "Loupedeck software) and it will reconnect on its own."
                        }
                    }
                }
                try? await Task.sleep(for: .seconds(3))
            }
        }
    }

    private func pump(_ events: AsyncStream<DeviceEvent>) {
        eventTask?.cancel()
        eventTask = Task { [weak self] in
            for await event in events {
                guard let self else { return }
                self.handle(event)
            }
            // Stream ended; tear down fully so the reconnect poll starts clean
            guard let self else { return }
            self.connected = false
            self.model = nil
            self.device?.close()
            self.device = nil
            self.pushTask?.cancel()
        }
    }

    // MARK: - Event routing

    private func handle(_ event: DeviceEvent) {
        lastEvent = event.description
        guard let store else { return }
        let page = store.resolvedCurrentPage

        switch event {
        case .connected:
            connected = true
            pushCurrentPage(choreography: true)

        case .disconnected:
            connected = false
            model = nil
            pushTask?.cancel()
            device?.close()
            device = nil
            // Runtime state is per-session; clear so a reconnect starts fresh
            toggleStates.removeAll()
            activeTouches.removeAll()
            shiftReturnPage = nil
            isDimmed = false

        case .firmwareVersion(let v): firmware = v
        case .serialNumber(let s):    serial = s

        case .buttonPress(let id, let pressed):
            // What a button id means depends on the deck. The original
            // enumerates knob presses first (1–6), then its eight physical
            // buttons (7–14). The X has neither: its ids 0x1B–0x29 are the
            // fifteen tiles themselves, which are physical keys rather than
            // touch zones. (Both verified on hardware.)
            noteInput()
            let model = layout
            if pressed { HapticFeedback.trigger(on: device, model: model) }

            if let tile = model.tileIndex(forButtonID: id) {
                if pressed {
                    handleTilePress(index: tile, page: page)
                } else {
                    handleTileRelease(index: tile, page: page)
                }
            } else if let knob = model.knobIndex(forEventID: id) {
                if pressed, page.knobs.indices.contains(knob) {
                    run(page.knobs[knob].press)
                }
            } else if let button = model.buttonIndex(forEventID: id) {
                handleButton(index: button, pressed: pressed, page: page)
            }

        case .knobRotate(let id, let delta):
            noteInput()
            guard let index = layout.knobIndex(forEventID: id),
                  page.knobs.indices.contains(index) else { return }
            let knob = page.knobs[index]
            let now = Date()
            let sinceLast = lastKnobRotate[id].map { now.timeIntervalSince($0) } ?? .infinity
            lastKnobRotate[id] = now
            let amount = sinceLast < Self.fastTurnInterval ? 3 : 1
            run(delta > 0 ? knob.clockwise : knob.counterClockwise, amount: amount)

        case .touchStart(let x, let y, let touchID):
            noteInput()
            // Only fire on the first event of this touch (device streams
            // touchStart repeatedly while a finger moves)
            guard activeTouches[touchID] == nil else { return }
            guard let idx = layout.tileIndex(atX: x, y: y) else { return }
            activeTouches[touchID] = idx
            HapticFeedback.trigger(on: device, model: layout)
            handleTilePress(index: idx, page: page)

        case .touchEnd(_, _, let touchID):
            noteInput()
            if let idx = activeTouches.removeValue(forKey: touchID) {
                handleTileRelease(index: idx, page: page)
            }

        default:
            break
        }
    }

    // MARK: - Behavior modes

    private func handleTilePress(index: Int, page: Page) {
        guard page.tiles.indices.contains(index) else { return }
        let tile = page.tiles[index]
        switch tile.mode {
        case .tap, .momentary:
            run(tile.action)
        case .toggle:
            let key = toggleKey(tile: index)
            let nowOn = !(toggleStates[key] ?? false)
            toggleStates[key] = nowOn
            run(nowOn ? tile.action : tile.releaseAction)
            pushTile(index)   // redraw with alt icon / state ring
        case .shiftPage(let target):
            shiftReturnPage = store?.currentPageIndex
            store?.goToPage(target)
            pushCurrentPage()
        }
    }

    private func handleTileRelease(index: Int, page: Page) {
        guard page.tiles.indices.contains(index) else { return }
        let tile = page.tiles[index]
        switch tile.mode {
        case .momentary:
            run(tile.releaseAction)
        case .shiftPage:
            returnFromShift()
        default:
            break
        }
    }

    private func handleButton(index: Int, pressed: Bool, page: Page) {
        let button = page.buttons[index]
        switch button.mode {
        case .tap:
            if pressed { run(button.action) }
        case .momentary:
            run(pressed ? button.action : button.releaseAction)
        case .toggle:
            guard pressed else { return }
            let key = toggleKey(button: index)
            let nowOn = !(toggleStates[key] ?? false)
            toggleStates[key] = nowOn
            run(nowOn ? button.action : button.releaseAction)
            // LED shows state: configured color when on, off when off
            if index > 0, let device {
                let (r, g, b) = nowOn ? Self.scaledRGB(fromHex: button.ledHex, scale: ledBrightnessScale) : (0, 0, 0)
                try? device.send(.setButtonColor(button: 7 + index, r: r, g: g, b: b))
            }
        case .shiftPage(let target):
            if pressed {
                shiftReturnPage = store?.currentPageIndex
                store?.goToPage(target)
                pushCurrentPage()
            } else {
                returnFromShift()
            }
        }
    }

    private func returnFromShift() {
        if let back = shiftReturnPage {
            shiftReturnPage = nil
            store?.goToPage(back)
            pushCurrentPage()
        }
    }

    /// Lights one physical button immediately, for previewing a colour while
    /// the user is choosing it. Uses the same effective scale as every other
    /// LED write, so the preview matches what the button will actually look
    /// like once applied, including while idle-dimmed, rather than showing
    /// the raw picked colour.
    ///
    /// A single SET_COLOR is 4 bytes of payload, unlike a 16 KB framebuffer,
    /// so this is safe to fire on every change without the pacing the tile
    /// pushes need. Index 0 is the status light and is never written.
    func previewButtonLED(_ index: Int, hex: String) {
        guard let device, index > 0, let colorID = device.model.buttonColorID(index) else { return }
        let (r, g, b) = Self.scaledRGB(fromHex: hex, scale: effectiveLEDScale)
        try? device.send(.setButtonColor(button: Int(colorID), r: r, g: g, b: b))
    }

    /// Redraw a single tile (used when a toggle flips state, or a live tile
    /// refreshes).
    private func pushTile(_ index: Int) {
        guard let device, let store,
              store.currentPage.tiles.indices.contains(index),
              index < device.model.tileCount else { return }
        let tile = store.currentPage.tiles[index]
        let isOn = toggleStates[toggleKey(tile: index)] ?? false
        try? device.send(.setTileImage(
            model: device.model,
            tile: index,
            rgb565: TileRenderer.render(tile, width: device.model.tileWidth,
                                               height: device.model.tileHeight,
                                               safeInset: device.model.contentInset,
                                               iconInset: device.model.iconInset,
                                               labelBand: device.model.labelBandHeight,
                                               offsetY: device.model.contentOffsetY, toggledOn: isOn)
        ))
    }

    /// Redraw a single knob zone (used when a live knob refreshes). Reads
    /// through resolvedCurrentPage, not currentPage, so a knob pinned
    /// globally still shows the right content even though its config lives
    /// outside the page struct.
    private func pushKnobZone(_ index: Int) {
        guard let device, let store,
              store.resolvedCurrentPage.knobs.indices.contains(index),
              let rect = device.model.knobZoneRect(index) else { return }
        let knob = store.resolvedCurrentPage.knobs[index]
        try? device.send(.setDisplayImage(
            display: .center, x: rect.x, y: rect.y, w: rect.w, h: rect.h,
            rgb565: TileRenderer.renderKnobZone(knob, index: index, width: rect.w, height: rect.h)
        ))
    }

    private func run(_ action: ControlAction, amount: Int = 1) {
        ActionEngine.perform(action, amount: amount) { [weak self] nav in
            guard let self, let store = self.store else { return }
            switch nav {
            case .goto(let p): store.goToPage(p)
            case .next:        store.goToPage(store.currentPageIndex + 1)
            case .prev:        store.goToPage(store.currentPageIndex - 1)
            }
            self.pushCurrentPage()
        } deviceHandler: { [weak self] adjustment, amount in
            guard let self, let store = self.store else { return }
            let step = amount
            switch adjustment {
            case .brightnessUp, .brightnessDown:
                let current = Int(store.activeProfile.brightness)
                let next = adjustment == .brightnessUp
                    ? min(Int(maxBrightness), current + step)
                    : max(0, current - step)
                store.updateActive { $0.brightness = UInt8(next) }
            case .ledBrightnessUp, .ledBrightnessDown:
                let current = Int(store.activeProfile.ledBrightness)
                let next = adjustment == .ledBrightnessUp
                    ? min(Int(maxBrightness), current + step)
                    : max(0, current - step)
                store.updateActive { $0.ledBrightness = UInt8(next) }
            case .bothBrightnessUp, .bothBrightnessDown:
                let currentScreen = Int(store.activeProfile.brightness)
                let currentLED = Int(store.activeProfile.ledBrightness)
                let nextScreen = adjustment == .bothBrightnessUp
                    ? min(Int(maxBrightness), currentScreen + step)
                    : max(0, currentScreen - step)
                let nextLED = adjustment == .bothBrightnessUp
                    ? min(Int(maxBrightness), currentLED + step)
                    : max(0, currentLED - step)
                store.updateActive {
                    $0.brightness = UInt8(nextScreen)
                    $0.ledBrightness = UInt8(nextLED)
                }
            }
            self.pushBrightness()
        }
    }

    /// Sends just the screen brightness and button LED colors, without
    /// redrawing all 12 tiles and 6 knob zones the way pushCurrentPage does.
    ///
    /// This matters beyond being wasteful: pushCurrentPage draws tiles, then
    /// knob zones, then buttons last, and can take over a second end to end;
    /// every subsequent call cancels whatever's still in flight. Turning a
    /// knob continuously (the normal way to dial in a brightness level)
    /// fires pushCurrentPage on every detent, so each turn was cancelling
    /// the previous one before it ever reached the button-LED section —
    /// screen brightness survived because it's sent first, but the LEDs
    /// essentially never got written. Runs on its own task, independent of
    /// pushTask, so a brightness change and a full page redraw don't cancel
    /// each other.
    func pushBrightness() {
        guard let device, let store else { return }
        let page = store.resolvedCurrentPage
        // Respect idle dim: a Settings slider or knob brightness change while
        // dimmed must not flash the panel full-bright then leave isDimmed true.
        let screenLevel = effectiveScreenBrightness
        let ledScale = effectiveLEDScale

        brightnessTask?.cancel()
        ledWriteTask?.cancel()
        let model = device.model
        brightnessTask = Task {
            try? device.send(.setBrightness(screenLevel))
            for i in model.writableButtonIndices where page.buttons.indices.contains(i) {
                if Task.isCancelled { return }
                guard let colorID = model.buttonColorID(i) else { continue }
                let (r, g, b) = Self.scaledRGB(fromHex: page.buttons[i].ledHex, scale: ledScale)
                try? device.send(.setButtonColor(button: Int(colorID), r: r, g: g, b: b))
                try? await Task.sleep(for: .milliseconds(20))
            }
        }
    }

    // MARK: - Push current page to device

    /// Draws the current page onto the device; tiles, knob strips, and button
    /// LEDs. Pass choreography: true on connect to run the loading sweep plus
    /// an LED cascade as a hardware self-test.
    func pushCurrentPage(choreography: Bool = false) {
        guard let device, let store else { return }
        let profile = store.activeProfile
        let page = store.resolvedCurrentPage
        // Capture idle state for this push so a mid-push wake does not leave
        // half the LEDs at the wrong scale.
        let dimmed = isDimmed
        let screenLevel: UInt8 = dimmed ? Self.idleScreenBrightness : profile.brightness
        let ledScale = ledBrightnessScale * (dimmed ? Self.dimmedLEDFactor : 1)

        let model = device.model
        // Pace writes; blasting framebuffers back to back overruns the
        // device's serial buffer and nothing renders
        pushTask?.cancel()
        ledWriteTask?.cancel()
        pushTask = Task {
            if choreography {
                await self.runLEDCascade(device: device, page: page)
                await self.fadeInBrightness(device: device, to: screenLevel)
            } else {
                try? device.send(.setBrightness(screenLevel))
                try? await Task.sleep(for: .milliseconds(60))
            }

            for i in 0..<model.tileCount where page.tiles.indices.contains(i) {
                if Task.isCancelled { return }
                let isOn = toggleStates[toggleKey(tile: i)] ?? false
                try? device.send(.setTileImage(
                    model: model,
                    tile: i,
                    rgb565: TileRenderer.render(page.tiles[i], width: model.tileWidth,
                                                       height: model.tileHeight,
                                                       safeInset: model.contentInset,
                                                       iconInset: model.iconInset,
                                                       labelBand: model.labelBandHeight,
                                                       offsetY: model.contentOffsetY, toggledOn: isOn)
                ))
                try? await Task.sleep(for: .milliseconds(60))
            }

            // Knob strips, when the deck has them: left strip top to bottom,
            // then right strip.
            for i in 0..<model.knobCount where page.knobs.indices.contains(i) {
                if Task.isCancelled { return }
                guard let rect = model.knobZoneRect(i) else { continue }
                try? device.send(.setDisplayImage(
                    display: .center, x: rect.x, y: rect.y, w: rect.w, h: rect.h,
                    rgb565: TileRenderer.renderKnobZone(page.knobs[i], index: i, width: rect.w, height: rect.h)
                ))
                try? await Task.sleep(for: .milliseconds(60))
            }

            // Physical button LEDs, when the deck has them. Index 0 is the
            // status light; the device manages it, never write it.
            for i in model.writableButtonIndices where page.buttons.indices.contains(i) {
                if Task.isCancelled { return }
                guard let colorID = model.buttonColorID(i) else { continue }
                let (r, g, b) = Self.scaledRGB(fromHex: page.buttons[i].ledHex, scale: ledScale)
                try? device.send(.setButtonColor(button: Int(colorID), r: r, g: g, b: b))
                try? await Task.sleep(for: .milliseconds(20))
            }
        }
    }

    /// Ramps brightness up from 0 instead of jumping straight to the target;
    /// only used on connect, so the panel wakes in gradually rather than
    /// snapping to full brightness the instant the handshake completes.
    private func fadeInBrightness(device: RazerStreamDevice, to target: UInt8) async {
        guard target > 0 else {
            try? device.send(.setBrightness(0))
            return
        }
        let steps = min(Int(target), 5)
        for step in 1...steps {
            if Task.isCancelled { return }
            try? device.send(.setBrightness(UInt8(Int(target) * step / steps)))
            try? await Task.sleep(for: .milliseconds(80))
        }
    }

    /// Fires a haptic pattern once, on demand, from Settings > Haptics; goes
    /// straight to the device rather than through HapticFeedback.trigger, so
    /// it works regardless of the enabled toggle (the Test button is itself
    /// gated on that toggle in the UI).
    func testHaptic(_ pattern: Haptic) {
        try? device?.send(.vibrate(pattern))
    }

    /// Full self-test: a vivid pattern across every tile and knob strip while
    /// the LEDs sweep, then restores the real page. Runs on demand and can be
    /// triggered from the Device menu, toolbar, or menu bar.
    func testDevice() {
        guard let device, let store else { return }
        let page = store.currentPage
        let model = device.model
        pushTask?.cancel()
        pushTask = Task {
            try? device.send(.setBrightness(10))
            try? await Task.sleep(for: .milliseconds(40))

            // Paint the screen test pattern across every tile; paced slow
            // enough that you can watch each tile land in turn
            for i in 0..<model.tileCount {
                if Task.isCancelled { return }
                try? device.send(.setTileImage(
                    model: model,
                    tile: i,
                    rgb565: TileRenderer.renderTestTile(index: i, width: model.tileWidth,
                                                            height: model.tileHeight, of: model.tileCount)
                ))
                try? await Task.sleep(for: .milliseconds(90))
            }
            // Test cards on the knob strips, when the deck has them
            for i in 0..<model.knobCount {
                if Task.isCancelled { return }
                guard let rect = model.knobZoneRect(i) else { continue }
                try? device.send(.setDisplayImage(
                    display: .center, x: rect.x, y: rect.y, w: rect.w, h: rect.h,
                    rgb565: TileRenderer.renderKnobTestZone(index: i, width: rect.w, height: rect.h)
                ))
                try? await Task.sleep(for: .milliseconds(90))
            }

            // LED rainbow sweep over the top of the screen pattern
            await self.runLEDCascade(device: device, page: page)

            // Hold the pattern a beat, then restore the real page
            try? await Task.sleep(for: .milliseconds(700))
            self.pushCurrentPage()
        }
    }

    /// Rainbow sweep across the physical button LEDs. A no-op on decks that
    /// have none, so the connect choreography just skips it.
    private func runLEDCascade(device: RazerStreamDevice, page: Page) async {
        let model = device.model
        guard model.hasButtonLEDs, model.buttonCount > 1 else { return }
        let wave: [(UInt8, UInt8, UInt8)] = [
            (255, 40, 40), (255, 150, 30), (240, 230, 40), (60, 210, 90),
            (50, 190, 220), (60, 90, 240), (170, 70, 230),
        ]

        // Two visible passes of the rainbow marching across the lit buttons,
        // slow enough to actually watch; then settle to configured colors
        for pass in 0..<2 {
            for i in model.writableButtonIndices {
                if Task.isCancelled { return }
                guard let colorID = model.buttonColorID(i) else { continue }
                let (r, g, b) = wave[(i - 1 + pass) % wave.count]
                try? device.send(.setButtonColor(button: Int(colorID), r: r, g: g, b: b))
                try? await Task.sleep(for: .milliseconds(160))
            }
        }
        try? await Task.sleep(for: .milliseconds(300))
        let ledScale = ledBrightnessScale
        for i in model.writableButtonIndices where page.buttons.indices.contains(i) {
            if Task.isCancelled { return }
            guard let colorID = model.buttonColorID(i) else { continue }
            let (r, g, b) = Self.scaledRGB(fromHex: page.buttons[i].ledHex, scale: ledScale)
            try? device.send(.setButtonColor(button: Int(colorID), r: r, g: g, b: b))
            try? await Task.sleep(for: .milliseconds(50))
        }
    }

    private static func rgb(fromHex hex: String) -> (UInt8, UInt8, UInt8) {
        var h = hex.trimmingCharacters(in: .alphanumerics.inverted)
        if h.count == 3 { h = h.map { "\($0)\($0)" }.joined() }
        var v: UInt64 = 0
        Scanner(string: h).scanHexInt64(&v)
        return (UInt8((v >> 16) & 0xFF), UInt8((v >> 8) & 0xFF), UInt8(v & 0xFF))
    }

    /// `rgb(fromHex:)` scaled by an arbitrary fraction; used for both the
    /// manual Button LED Brightness level and idle dimming, so a button's
    /// color on the wire always reflects the profile's current LED
    /// brightness, not just its raw configured hex.
    private static func scaledRGB(fromHex hex: String, scale: Double) -> (UInt8, UInt8, UInt8) {
        let (r, g, b) = rgb(fromHex: hex)
        return (UInt8(Double(r) * scale), UInt8(Double(g) * scale), UInt8(Double(b) * scale))
    }

    /// The manual Button LED Brightness level (0...10) as a 0...1 fraction.
    private var ledBrightnessScale: Double {
        Double(store?.activeProfile.ledBrightness ?? 10) / 10
    }
}
