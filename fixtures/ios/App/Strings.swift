import Foundation
func fx(name: String, count: Int, price: Double, a: String, b: String, photos: Int, album: String, pct: Int) {
    _ = String(localized: "Welcome")
    _ = String(localized: "greeting", defaultValue: "Hello, \(name)!", comment: "Greeting on the home screen")
    _ = String(localized: "\(count) files", comment: "Number of files in a folder")
    _ = String(localized: "price_label", defaultValue: "Price: \(price, specifier: "%.2f")")
    _ = String(localized: "share_message", defaultValue: "\(a) shared \(b)")
    _ = String(localized: "Brand Name", comment: "Product name, do not translate")
    _ = String(localized: "tap_to_continue", defaultValue: "Tap to continue")
    _ = String(localized: "discount", defaultValue: "Save 50% today")
    _ = String(localized: "progress", defaultValue: "\(pct)% complete")
    _ = String(localized: "photos_in_album", defaultValue: "\(photos) photos in \(album)")
    _ = String(localized: "Emoji 🎉 \"quoted\" and \\ backslash")
}
