import CoreGraphics
import Foundation
import Vision

let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
let screenshot = URL(fileURLWithPath: CommandLine.arguments[1])
try VNImageRequestHandler(url: screenshot).perform([request])
let observations = (request.results ?? []).compactMap { $0.topCandidates(1).first }
if CommandLine.arguments.count == 3 {
    let label = CommandLine.arguments[2]
    let visible = observations.contains { observation in
        guard let range = observation.string.range(of: label, options: [.caseInsensitive]),
              let rectangle = try? observation.boundingBox(for: range) else { return false }
        return rectangle.boundingBox.midX > 0.5 && rectangle.boundingBox.midY < 0.45
    }
    print(visible ? "expected-open-panel" : "different-open-panel")
    exit(0)
}
let text = observations.map(\.string).joined(separator: " ").lowercased()
let prompt = text.contains("hosted-compute") && text.contains("find devices on local networks")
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
