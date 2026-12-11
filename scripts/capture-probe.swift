// Probe de pixel da proteção contra captura (guia "Janelas fora da captura de tela").
//
// Abre duas janelas de cor sólida por ~2 s: magenta com sharingType = .none (protegida)
// e ciano com .readOnly (controle). Captura a tela por dois caminhos e conta os pixels
// de cada cor dentro da área de cada janela. Controle visível + protegida ausente =
// excluída; as duas visíveis = vazou.
//
// Rodar a cada atualização do macOS:   swift scripts/capture-probe.swift
// Precisa da permissão de Gravação de Tela para o terminal que roda o script.
// Mede o sistema, não os apps de reunião: Zoom/Meet/Teams continuam pedindo
// conferência pelo share visto de um segundo dispositivo.

import AppKit
import CoreGraphics
import ScreenCaptureKit

let side: CGFloat = 220

/// Monitor principal (o da barra de menus): é o que os dois caminhos de captura leem.
let primary = NSScreen.screens[0]

func makeWindow(color: NSColor, x: CGFloat, protected: Bool) -> NSWindow {
    let screen = primary.visibleFrame
    let frame = NSRect(x: screen.minX + x, y: screen.maxY - side - 40, width: side, height: side)
    let window = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
    window.sharingType = protected ? .none : .readOnly // antes do primeiro orderFront
    window.backgroundColor = color
    window.isOpaque = true
    window.hasShadow = false
    window.level = .floating
    window.isReleasedWhenClosed = false
    window.orderFrontRegardless()
    return window
}

/// Fração da área da janela (com margem) cuja cor bate com `match`. Compara canais entre si,
/// e não valores absolutos, porque cada caminho de captura sai num perfil de cor diferente.
func fraction(of window: NSWindow, in image: CGImage, match: (Int, Int, Int) -> Bool) -> Double {
    let scale = CGFloat(image.width) / primary.frame.width
    let area = window.frame.insetBy(dx: 20, dy: 20)
    let x0 = Int((area.minX - primary.frame.minX) * scale)
    let y0 = Int((primary.frame.maxY - area.maxY) * scale) // imagem tem origem no topo
    let w = Int(area.width * scale), h = Int(area.height * scale)
    guard let crop = image.cropping(to: CGRect(x: x0, y: y0, width: w, height: h)) else { return 0 }
    var buf = [UInt8](repeating: 0, count: w * h * 4)
    let ctx = CGContext(data: &buf, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                        space: CGColorSpaceCreateDeviceRGB(),
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(crop, in: CGRect(x: 0, y: 0, width: w, height: h))
    var hits = 0
    for i in stride(from: 0, to: buf.count, by: 4) where match(Int(buf[i]), Int(buf[i + 1]), Int(buf[i + 2])) {
        hits += 1
    }
    return Double(hits) / Double(w * h)
}

func verdict(_ image: CGImage) -> String {
    let m = fraction(of: protected, in: image) { r, g, b in r - g > 80 && b - g > 80 } // magenta
    let c = fraction(of: control, in: image) { r, g, b in g - r > 60 && b - r > 60 }   // ciano
    let detail = String(format: "protegida %3.0f%%, controle %3.0f%%", m * 100, c * 100)
    if c < 0.9 { return "INCONCLUSIVO (controle não apareceu; falta permissão de Gravação de Tela?)  " + detail }
    if m < 0.02 { return "EXCLUÍDA  " + detail }
    if m > 0.9 { return "VAZOU  " + detail }
    return "PARCIAL  " + detail
}

func viaScreencapture() -> CGImage? {
    let path = NSTemporaryDirectory() + "capture-probe-\(getpid()).png"
    defer { try? FileManager.default.removeItem(atPath: path) }
    let task = Process()
    task.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    task.arguments = ["-x", "-m", path] // -m: só o monitor principal
    try? task.run()
    task.waitUntilExit()
    // Lê os bytes antes de apagar o arquivo: a decodificação do CGImage é preguiçosa.
    guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)),
          let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
    return CGImageSourceCreateImageAtIndex(source, 0, nil)
}

func viaScreenCaptureKit() async -> CGImage? {
    guard let content = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true),
          let display = content.displays.first(where: { $0.displayID == CGMainDisplayID() }) ?? content.displays.first
    else { return nil }
    let config = SCStreamConfiguration()
    let scale = primary.backingScaleFactor
    config.width = Int(CGFloat(display.width) * scale)
    config.height = Int(CGFloat(display.height) * scale)
    let filter = SCContentFilter(display: display, excludingWindows: [])
    return try? await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let protected = makeWindow(color: NSColor(srgbRed: 1, green: 0, blue: 1, alpha: 1), x: 60, protected: true)
let control = makeWindow(color: NSColor(srgbRed: 0, green: 1, blue: 1, alpha: 1), x: 60 + side + 30, protected: false)

Task { @MainActor in
    try? await Task.sleep(nanoseconds: 800_000_000)
    let os = ProcessInfo.processInfo.operatingSystemVersionString
    print("macOS \(os)")
    if let image = viaScreencapture() {
        print("screencapture (tela inteira):        " + verdict(image))
    } else {
        print("screencapture (tela inteira):        FALHOU ao capturar")
    }
    if let image = await viaScreenCaptureKit() {
        print("SCScreenshotManager (filtro display): " + verdict(image))
    } else {
        print("SCScreenshotManager (filtro display): FALHOU ao capturar")
    }
    protected.close()
    control.close()
    exit(0)
}
app.run()
