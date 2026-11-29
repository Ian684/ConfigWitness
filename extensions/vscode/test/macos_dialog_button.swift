import CoreGraphics
import Foundation
import Vision

guard prompt else {
    print("no-runner-network-prompt")
    exit(0)
}
let buttons = observations.compactMap { observation -> CGRect? in
    guard let range = observation.string.range(of: "Don[’']t Allow", options: [.regularExpression, .caseInsensitive]),
          let rectangle = try? observation.boundingBox(for: range) else { return nil }
    return rectangle.boundingBox
}
guard buttons.count == 1, let button = buttons.first, CGPreflightPostEventAccess() else {
    fatalError("Could not safely dismiss the isolated runner network prompt.")
}
let display = CGDisplayBounds(CGMainDisplayID())
let click = CGPoint(x: display.minX + button.midX * display.width,
                    y: display.minY + (1 - button.midY) * display.height)
CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: click, mouseButton: .left)?.post(tap: .cghidEventTap)
CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: click, mouseButton: .left)?.post(tap: .cghidEventTap)
print("declined-runner-network-prompt")
