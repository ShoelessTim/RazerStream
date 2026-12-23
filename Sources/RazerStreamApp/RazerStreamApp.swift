import SwiftUI

// Bridge so non-SwiftUI code (a device button firing the Show action) can ask
// the app to open or front the main window. The closure is captured once at
// launch from a SwiftUI context that has openWindow.
@MainActor
final class AppActions {
    static let shared = AppActions()
    var showMainWindow: (() -> Void)?
    // The window's onAppear fires every time it opens, not just at launch;
    // this gates the launch-time "start hidden in the menu bar" behavior so
    // a later manual reopen always shows the window normally.
    var didHandleLaunch = false
}

// Reopens the control window when the user clicks the Dock icon (or the app
// menu's Show item) while no window is showing; this is one of the always
// available escape hatches that makes "Start hidden" impossible to get stuck
// in. Note what this deliberately does NOT do: it never changes the app's
// activation policy. An earlier attempt set .accessory to drop the Dock icon
// for a true menu-bar-only launch, but doing that early enough to avoid a
// Dock bounce also stopped the menu bar icon (MenuBarExtra / NSStatusItem)
// from registering, leaving no window AND no menu bar item, i.e. fully locked
// out. Staying a normal .regular app keeps the Dock icon, the app menus, and
// the menu bar icon all present, so there is always a way back in.
final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows {
            AppActions.shared.showMainWindow?()
        }
        return true
    }
}

@main
struct RazerStreamApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @StateObject private var store = ProfileStore()
    @StateObject private var deviceManager = DeviceManager()
    @StateObject private var packManager = IconPackManager()

    // 0 = follow system (default), 1 = light, 2 = dark
    @AppStorage("appearanceMode") private var appearanceMode = 0

    // When set, launch without opening the control window; the app still
    // runs normally (Dock icon, app menus, menu bar icon all present) so it
    // can be opened any time. New key name deliberately distinct from the
    // pulled "launchInMenuBar" pref, whose meaning (no Dock icon) changed.
    @AppStorage("startHidden") private var startHidden = false

    init() {
        setbuf(stdout, nil)   // immediate debug output when piped to a file
    }

    private var colorScheme: ColorScheme? {
        switch appearanceMode {
        case 1:  return .light
        case 2:  return .dark
        default: return nil   // system
        }
    }

    @Environment(\.openWindow) private var openWindow

    var body: some Scene {
        // Single Window (not WindowGroup); openWindow fronts the existing one
        // or reopens it if closed, and never spawns a duplicate. That is the
        // right model for a control panel.
        Window("RazerStream", id: "main") {
            ContentView()
                .environmentObject(store)
                .environmentObject(deviceManager)
                .environmentObject(packManager)
                .preferredColorScheme(colorScheme)
                // Runs the once-at-launch setup from inside the window's view
                // hierarchy, early enough (viewDidMoveToWindow) to order the
                // window out before it's ever drawn when "Start hidden" is on;
                // that pre-empts the on-screen flash that closing it after
                // onAppear caused.
                .background(LaunchConfigurator(hideAtLaunch: startHidden) {
                    deviceManager.start(store: store)
                    AppActions.shared.showMainWindow = {
                        NSApp.setActivationPolicy(.regular)
                        openWindow(id: "main")
                        if let w = Self.mainWindow {
                            w.alphaValue = 1   // undo the launch-time hide, if any
                            w.makeKeyAndOrderFront(nil)
                        }
                        NSApp.activate(ignoringOtherApps: true)
                    }
                })
        }
        .commands {
            CommandMenu("Device") {
                Button("Show RazerStream") {
                    openWindow(id: "main")
                    NSApp.activate(ignoringOtherApps: true)
                }
                .keyboardShortcut("0", modifiers: .command)

                Divider()

                Button("Test Device (LED Sweep)") {
                    deviceManager.testDevice()
                }
                .keyboardShortcut("t", modifiers: .command)
                .disabled(!deviceManager.connected)

                Button("Game Deck Editor…") {
                    openWindow(id: "gamedeck")
                    NSApp.activate(ignoringOtherApps: true)
                }
                .keyboardShortcut("g", modifiers: [.command, .shift])

                Button("Add OBS Page") {
                    store.addOBSPage()
                    deviceManager.pushCurrentPage()
                }

                Button("Redraw Page on Device") {
                    deviceManager.pushCurrentPage()
                }
                .keyboardShortcut("r", modifiers: .command)
                .disabled(!deviceManager.connected)
            }

            CommandGroup(replacing: .help) {
                Button("RazerStream Help") { openWindow(id: "help") }
                    .keyboardShortcut("?", modifiers: .command)
            }
        }

        Window("Game Deck", id: "gamedeck") {
            GameDeckEditor()
                .environmentObject(packManager)
                .preferredColorScheme(colorScheme)
        }

        Window("RazerStream Help", id: "help") {
            HelpView()
                .preferredColorScheme(colorScheme)
        }
        .windowResizability(.contentSize)

        Settings {
            SettingsView()
                .environmentObject(store)
                .environmentObject(deviceManager)
                .environmentObject(packManager)
                .preferredColorScheme(colorScheme)
        }

        MenuBarExtra {
            Text(deviceManager.connected
                 ? "Connected — fw \(deviceManager.firmware)"
                 : "No device")
            Divider()
            Picker("Appearance", selection: $appearanceMode) {
                Text("System").tag(0)
                Text("Light").tag(1)
                Text("Dark").tag(2)
            }
            Divider()
            Button("Show RazerStream") {
                AppActions.shared.showMainWindow?()
            }
            // Reachable even when launched menu-bar-only (no app menus, so
            // Cmd-comma isn't available until the window is shown).
            SettingsLink {
                Text("Settings…")
            }
            Button("Test Device (LED sweep)") {
                deviceManager.testDevice()
            }
            .disabled(!deviceManager.connected)
            Button("Push Page to Device") {
                deviceManager.pushCurrentPage()
            }
            Button("Quit RazerStream") {
                deviceManager.stop()
                NSApplication.shared.terminate(nil)
            }
        } label: {
            // Icon only; the live readout lives in the window status bar.
            // Icon only; the live readout lives in the window status bar.
            Image(nsImage: DeckIcon.menuBar)
        }
    }

    // The main control window, for showMainWindow to force visible after a
    // "Start hidden" launch left it ordered out.
    @MainActor
    static var mainWindow: NSWindow? {
        NSApp.windows.first {
            ($0.identifier?.rawValue.contains("main") ?? false) || $0.title == "RazerStream"
        }
    }
}

// Runs once-at-launch setup from inside the window's AppKit view hierarchy.
// viewDidMoveToWindow fires while the window is being assembled, before it's
// ordered on screen, so ordering it out there (when launching menu-bar only)
// pre-empts the draw instead of flashing a window and closing it a runloop
// later. A plain view with no visible content; it exists only for the hook.
private struct LaunchConfigurator: NSViewRepresentable {
    let hideAtLaunch: Bool
    let onLaunch: () -> Void

    func makeNSView(context: Context) -> NSView {
        LaunchConfigView(hideAtLaunch: hideAtLaunch, onLaunch: onLaunch)
    }
    func updateNSView(_ nsView: NSView, context: Context) {}
}

private final class LaunchConfigView: NSView {
    private let hideAtLaunch: Bool
    private let onLaunch: () -> Void

    init(hideAtLaunch: Bool, onLaunch: @escaping () -> Void) {
        self.hideAtLaunch = hideAtLaunch
        self.onLaunch = onLaunch
        super.init(frame: .zero)
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        // Only the first window mount is "launch"; a later Show reuses the
        // same window, so this doesn't fire again and can't re-hide it.
        guard let window, !AppActions.shared.didHandleLaunch else { return }
        AppActions.shared.didHandleLaunch = true

        onLaunch()

        // Always a normal .regular app: Dock icon, app menus, and menu bar
        // icon all present so there's always a way to open the window. The
        // only difference "Start hidden" makes is not showing the window at
        // launch; the app is never made .accessory (that's what previously
        // dropped the menu bar icon and caused a lockout).
        NSApp.setActivationPolicy(.regular)

        if hideAtLaunch {
            // Order the window out before it's ever drawn (pre-empts the
            // launch flash). alphaValue 0 is belt-and-suspenders in case
            // SwiftUI orders it front again during its own launch pass;
            // showMainWindow restores alpha to 1 when the user opens it.
            window.alphaValue = 0
            window.orderOut(nil)
        } else {
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
        }
    }
}
