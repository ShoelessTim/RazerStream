import Foundation

// Helpers for keeping saved layouts readable across decks and across app
// versions. Both are migration-critical — they decide what an existing user's
// file turns into — so they live here where they can be tested, rather than
// inline in the app.

public extension Array {

    /// Self, extended with `filler` until it is at least `count` long.
    ///
    /// Never truncates: an array from a deck with more controls than this
    /// build knows about keeps everything it has, rather than being silently
    /// cut down the first time it is loaded.
    func padded(to count: Int, with filler: Element) -> [Element] {
        self.count >= count ? self : self + Array(repeating: filler, count: count - self.count)
    }
}

public extension Array where Element: Equatable {

    /// Self with trailing `empty` elements removed, never going below `floor`.
    ///
    /// Layouts are held at the largest deck's size in memory, but writing that
    /// out unconditionally would rewrite every existing user's file, including
    /// those who never touch the extra controls. The floor keeps the result
    /// long enough that a build which only knows the smaller deck still finds
    /// every index it expects.
    func trimmingTrailing(_ empty: Element, floor: Int) -> [Element] {
        var end = count
        while end > floor, self[end - 1] == empty { end -= 1 }
        return Array(prefix(Swift.max(end, Swift.min(floor, count))))
    }
}
