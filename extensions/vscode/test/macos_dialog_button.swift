import CoreGraphics
import Foundation
import Vision

let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
let screenshot = URL(fileURLWithPath: CommandLine.arguments[1])
try VNImageRequestHandler(url: screenshot).perform([request])
let observations = (request.results ?? []).compactMap { $0.topCandidates(1).first }
let text = observations.map(\.string).joined(separator: " ").lowercased()
let prompt = text.contains("hosted-compute") && text.contains("find devices on local networks")
let action = CommandLine.arguments[2]
let label = CommandLine.arguments.count > 3 ? CommandLine.arguments[3] : ""
let pattern: String
if action == "decline" {
    guard prompt else {
        print("no-runner-network-prompt")
        exit(0)
    }
    pattern = "Don[’']t Allow"
} else {
    guard !prompt, ["Cancel", "Select rules", "Select finite domain", "Select repair domain", "Save"].contains(label) else {
        fatalError("Unexpected native file panel action.")
    }
    pattern = "^" + NSRegularExpression.escapedPattern(for: label) + "$"
}
let buttons = observations.compactMap { observation -> CGRect? in
    guard let range = observation.string.range(of: pattern, options: [.regularExpression, .caseInsensitive]),
          let rectangle = try? observation.boundingBox(for: range) else { return nil }
    return rectangle.boundingBox
}
guard buttons.count == 1, let button = buttons.first, CGPreflightPostEventAccess() else {
    fatalError("Could not uniquely recognize the requested macOS button: \(action) \(label).")
}
let display = CGDisplayBounds(CGMainDisplayID())
let click = CGPoint(x: display.minX + button.midX * display.width,
                    y: display.minY + (1 - button.midY) * display.height)
CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: click, mouseButton: .left)?.post(tap: .cghidEventTap)
CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: click, mouseButton: .left)?.post(tap: .cghidEventTap)
print(action == "decline" ? "declined-runner-network-prompt" : "clicked " + label)
