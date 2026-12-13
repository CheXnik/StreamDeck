// Фон окна установщика (DMG): swift scripts/dmg-background.swift [предпросмотр.png]
//
// Рисует src-tauri/dmg/background.tiff - в одном файле обычная картинка и Retina (×2), Finder берёт нужную.
// Размер окна и места значков - bundle.macOS.dmg в tauri.conf.json; здесь те же числа (W, H, appAt, dropAt).
// С путём к .png дополнительно сохраняет предпросмотр: фон со значками, как его покажет Finder.
import AppKit
import CoreImage

let p3 = CGColorSpace(name: CGColorSpace.displayP3)!

// Холст в точках. Окно 660×440 минус заголовок; картинка чуть выше видимой части - лишнее Finder обрежет.
let W: CGFloat = 660, H: CGFloat = 420
let appAt = CGPoint(x: 180, y: 170), dropAt = CGPoint(x: 480, y: 170)   // appPosition, applicationFolderPosition
let floorY: CGFloat = 228                                                // «сцена», на которой стоят значки
let mid = W / 2

// Подписи под значками Finder рисует сам, и при фоновой картинке - всегда чёрным, в любой теме:
// цвета подписей нет ни в .DS_Store, ни в AppleScript. Поэтому под ними светлые таблички.
// Шрифт 16 (--text-size в bundle_dmg.sh), строка с 243 по 262 точку - измерено по окну Finder.
let labelFont = NSFont.systemFont(ofSize: 16)
let labelY = appAt.y + 84                                               // середина строки подписи
let plateW = ["StreamDeck", "Applications"].map {
  NSAttributedString(string: $0, attributes: [.font: labelFont]).size().width
}.max()! + 30

struct Col {
  var r, g, b: CGFloat
  func mix(_ o: Col, _ t: CGFloat) -> Col { Col(r: r + (o.r - r) * t, g: g + (o.g - g) * t, b: b + (o.b - b) * t) }
  func cg(_ a: CGFloat = 1) -> CGColor { CGColor(colorSpace: p3, components: [r, g, b, a])! }
}
let orange = Col(r: 1.0, g: 0.42, b: 0.13)     // как кнопка на значке программы
let pink = Col(r: 1.0, g: 0.24, b: 0.52)
let violet = Col(r: 0.60, g: 0.26, b: 1.0)
let white = Col(r: 1, g: 1, b: 1)
func strip(_ t: CGFloat) -> Col { t < 0.5 ? orange.mix(pink, t * 2) : pink.mix(violet, t * 2 - 1) }

var S: CGFloat = 1                             // масштаб прохода: 1 или 2 (Retina)

let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
// Значки - как их рисует Finder: системные, со всеми отступами. Нужны для отражений на полу.
let built = root.appendingPathComponent("src-tauri/target/release/bundle/macos/StreamDeck.app").path
let appIcon = FileManager.default.fileExists(atPath: built) ? NSWorkspace.shared.icon(forFile: built)
  : NSImage(contentsOf: root.appendingPathComponent("src-tauri/icons/icon.png"))!
let folderIcon = NSWorkspace.shared.icon(forFile: "/Applications")
func cgIcon(_ i: NSImage) -> CGImage {
  var r = CGRect(x: 0, y: 0, width: 256, height: 256)
  return i.cgImage(forProposedRect: &r, context: nil, hints: nil)!
}

// Случайные числа с постоянным зерном: обе копии (×1 и ×2) одинаковые.
var seed: UInt64 = 0
func rnd() -> CGFloat {
  seed = seed &* 6364136223846793005 &+ 1442695040888963407
  return CGFloat(seed >> 11) / CGFloat(UInt64(1) << 53)
}

// Слой: прозрачный холст, координаты в точках, y вниз.
func layer(_ draw: (CGContext) -> Void) -> CIImage {
  let g = CGContext(data: nil, width: Int(W * S), height: Int(H * S), bitsPerComponent: 16, bytesPerRow: 0,
                    space: p3, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  g.translateBy(x: 0, y: H * S)
  g.scaleBy(x: S, y: -S)
  draw(g)
  return CIImage(cgImage: g.makeImage()!)
}
func blur(_ i: CIImage, _ r: CGFloat) -> CIImage {
  i.clampedToExtent().applyingGaussianBlur(sigma: Double(r * S)).cropped(to: i.extent)
}
func add(_ top: CIImage, _ bottom: CIImage) -> CIImage {
  top.applyingFilter("CIAdditionCompositing", parameters: [kCIInputBackgroundImageKey: bottom])
}

// Мягкое пятно света (гауссово) - эллипс rx×ry.
func glow(_ g: CGContext, _ p: CGPoint, _ rx: CGFloat, _ ry: CGFloat, _ col: Col, _ a: CGFloat) {
  let locs = (0...16).map { CGFloat($0) / 16 }
  let cols = locs.map { t in col.cg(t == 1 ? 0 : a * exp(-5 * t * t)) }
  let grad = CGGradient(colorsSpace: p3, colors: cols as CFArray, locations: locs)!
  g.saveGState()
  g.translateBy(x: p.x, y: p.y)
  g.scaleBy(x: rx, y: ry)
  g.drawRadialGradient(grad, startCenter: .zero, startRadius: 0, endCenter: .zero, endRadius: 1, options: [])
  g.restoreGState()
}

// Луч прожектора от s к d: ширина w0 у источника, w1 у цели, к цели тускнеет.
func beam(_ g: CGContext, _ s: CGPoint, _ d: CGPoint, _ w0: CGFloat, _ w1: CGFloat, _ col: Col, _ a: CGFloat) {
  let len = hypot(d.x - s.x, d.y - s.y), nx = -(d.y - s.y) / len, ny = (d.x - s.x) / len
  let p = CGMutablePath()
  p.move(to: CGPoint(x: s.x + nx * w0, y: s.y + ny * w0))
  p.addLine(to: CGPoint(x: d.x + nx * w1, y: d.y + ny * w1))
  p.addLine(to: CGPoint(x: d.x - nx * w1, y: d.y - ny * w1))
  p.addLine(to: CGPoint(x: s.x - nx * w0, y: s.y - ny * w0))
  p.closeSubpath()
  let grad = CGGradient(colorsSpace: p3, colors: [col.cg(a), col.cg(a * 0.4), col.cg(a * 0.2)] as CFArray,
                        locations: [0, 0.5, 1])!
  g.saveGState()
  g.addPath(p)
  g.clip()
  g.drawLinearGradient(grad, start: s, end: d, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
  g.restoreGState()
}

// Линия с градиентом вдоль неё.
func line(_ g: CGContext, _ a: CGPoint, _ b: CGPoint, _ width: CGFloat, _ cols: [CGColor], _ locs: [CGFloat]) {
  g.saveGState()
  g.setLineWidth(width)
  g.setLineCap(.round)
  g.move(to: a)
  g.addLine(to: b)
  g.replacePathWithStrokedPath()
  g.clip()
  let grad = CGGradient(colorsSpace: p3, colors: cols as CFArray, locations: locs)!
  g.drawLinearGradient(grad, start: a, end: b, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
  g.restoreGState()
}

// Сколько света от прожекторов падает в точку и какого он цвета.
func lit(_ x: CGFloat, _ y: CGFloat) -> (CGFloat, Col) {
  func spot(_ p: CGPoint) -> CGFloat { exp(-(pow((x - p.x) / 150, 2) + pow((y - p.y + 40) / 140, 2))) }
  let a = spot(appAt), b = spot(dropAt)
  return (min(a + b, 1), orange.mix(violet, b / max(a + b, 0.0001)))
}

// Стрелка-лента: пять светодиодов, от оранжевого к фиолетовому, и шеврон.
let leds: [CGFloat] = [270, 290, 310, 330, 350]
let ledY = appAt.y
let chevron: [CGPoint] = [CGPoint(x: 377, y: ledY - 10), CGPoint(x: 388, y: ledY), CGPoint(x: 377, y: ledY + 10)]
func chevronPath() -> CGPath {
  let p = CGMutablePath()
  p.addLines(between: chevron)
  return p
}

func render() -> CGImage {
  seed = 0x5DEECE66D
  // Основа: тёмный градиент, светодиодная сетка над сценой, пол в перспективе под ней.
  let base = layer { g in
    let bg = CGGradient(colorsSpace: p3, colors: [Col(r: 0.065, g: 0.052, b: 0.095).cg(),
                                                  Col(r: 0.038, g: 0.032, b: 0.058).cg(),
                                                  Col(r: 0.02, g: 0.018, b: 0.032).cg()] as CFArray,
                        locations: [0, 0.55, 1])!
    g.drawLinearGradient(bg, start: .zero, end: CGPoint(x: 0, y: H), options: [])

    var y: CGFloat = 9
    while y < floorY - 8 {
      var x: CGFloat = 9
      while x < W {
        let (i, col) = lit(x, y)
        g.setFillColor(white.mix(col, 0.75).cg(0.035 + 0.2 * i))
        g.fillEllipse(in: CGRect(x: x - 0.75, y: y - 0.75, width: 1.5, height: 1.5))
        x += 12
      }
      y += 12
    }

    let V = CGPoint(x: mid, y: floorY - 70)                       // точка схода
    for k in -16...16 {
      let x0 = mid + CGFloat(k) * 44
      let x1 = V.x + (x0 - V.x) * (H - V.y) / (floorY - V.y)
      let a = 0.17 * exp(-pow(CGFloat(k) / 7, 2))
      let col = orange.mix(violet, min(max(x0 / W, 0), 1))
      line(g, CGPoint(x: x0, y: floorY), CGPoint(x: x1, y: H), 0.6,
           [col.cg(0), col.cg(a), col.cg(a * 0.15)], [0, 0.35, 1])
    }
    var j: CGFloat = 1
    while true {
      let yy = floorY + 4 * (pow(1.6, j) - 1)
      if yy > H { break }
      let a = 0.13 * min(1, (yy - floorY) / 40) * (1 - 0.6 * (yy - floorY) / (H - floorY))
      line(g, CGPoint(x: 0, y: yy), CGPoint(x: W, y: yy), 0.6,
           [orange.cg(0), orange.cg(a), pink.cg(a * 0.7), violet.cg(a), violet.cg(0)], [0.05, 0.27, 0.5, 0.73, 0.95])
      j += 1
    }
  }

  // Отражения значков в полу: перевёрнутые, тают за 50 точек.
  let reflections = layer { g in
    g.beginTransparencyLayer(auxiliaryInfo: nil)
    for (icon, p) in [(appIcon, appAt), (folderIcon, dropAt)] {
      // y вниз, а картинки CoreGraphics рисует снизу вверх: без поворота она и выходит отражением
      g.draw(cgIcon(icon), in: CGRect(x: p.x - 64, y: 2 * floorY - (p.y + 64), width: 128, height: 128))
    }
    g.setBlendMode(.destinationIn)
    let fade = CGGradient(colorsSpace: p3, colors: [white.cg(0.17), white.cg(0.05), white.cg(0)] as CFArray,
                          locations: [0, 0.4, 1])!
    g.drawLinearGradient(fade, start: CGPoint(x: 0, y: floorY), end: CGPoint(x: 0, y: floorY + 52),
                         options: [.drawsAfterEndLocation])
    g.setBlendMode(.normal)
    g.setFillColor(white.cg(0))
    g.setBlendMode(.clear)
    g.fill(CGRect(x: 0, y: 0, width: W, height: floorY))
    g.endTransparencyLayer()
  }

  // Общее свечение: тёплое слева, холодное справа, розовое сверху, где сходятся лучи.
  let ambient = layer { g in
    glow(g, CGPoint(x: 150, y: 120), 330, 250, orange, 0.26)
    glow(g, CGPoint(x: 520, y: 120), 340, 260, violet, 0.32)
    glow(g, CGPoint(x: mid, y: -10), 260, 110, pink, 0.22)
    glow(g, CGPoint(x: mid, y: H), 320, 90, violet.mix(pink, 0.3), 0.10)
  }

  // Два прожектора из одной точки над окном: оранжевый на программу, фиолетовый на «Программы».
  let beams = layer { g in
    g.clip(to: CGRect(x: 0, y: -100, width: W, height: floorY + 100))
    for (d, col) in [(appAt, orange), (dropAt, violet)] {
      let s = CGPoint(x: mid + (d.x - mid) * 0.12, y: -60)
      let target = CGPoint(x: d.x, y: floorY)
      beam(g, s, target, 16, 96, col, 0.12)
      beam(g, s, target, 10, 62, col, 0.12)
      beam(g, s, target, 5, 30, col.mix(white, 0.3), 0.13)
    }
  }
  // Пылинки в лучах: мелкие резкие и крупные размытые.
  func dust(_ big: Bool) -> CIImage {
    layer { g in
      for (d, col) in [(appAt, orange), (dropAt, violet)] {
        let s = CGPoint(x: mid + (d.x - mid) * 0.12, y: -60)
        for _ in 0..<(big ? 14 : 70) {
          let t = 0.22 + 0.72 * rnd(), across = (rnd() * 2 - 1) * (16 + 80 * t) * 0.75
          let len = hypot(d.x - s.x, floorY - s.y)
          let x = s.x + (d.x - s.x) * t + across * (floorY - s.y) / len
          let y = s.y + (floorY - s.y) * t - across * (d.x - s.x) / len
          if y > floorY - 4 { continue }
          let r = big ? 1.6 + 2.2 * rnd() : 0.35 + 0.9 * pow(rnd(), 3)
          let a = (big ? 0.18 : 0.35 + 0.6 * rnd()) * (1 - 0.5 * t)
          g.setFillColor(col.mix(white, 0.65).cg(a))
          g.fillEllipse(in: CGRect(x: x - r, y: y - r, width: r * 2, height: r * 2))
        }
      }
    }
  }
  let flare = layer { g in
    glow(g, CGPoint(x: mid, y: -8), 150, 34, pink.mix(white, 0.3), 0.55)
    glow(g, CGPoint(x: mid, y: -4), 46, 9, white, 0.7)
  }

  // Пятна света на сцене под значками и отсвет на полу.
  let pools = layer { g in
    for (p, col) in [(appAt, orange), (dropAt, violet)] {
      glow(g, CGPoint(x: p.x, y: floorY + 1), 125, 15, col, 0.75)
      glow(g, CGPoint(x: p.x, y: floorY + 1), 58, 5, col.mix(white, 0.45), 0.8)
      glow(g, CGPoint(x: p.x, y: floorY + 34), 115, 48, col, 0.18)
    }
  }

  // Кромка сцены.
  func edge(_ width: CGFloat, _ a: CGFloat) -> CIImage {
    layer { g in
      line(g, CGPoint(x: 20, y: floorY), CGPoint(x: W - 20, y: floorY), width,
           [orange.cg(0), orange.cg(a), pink.cg(a * 0.75), violet.cg(a), violet.cg(0)], [0, 0.25, 0.5, 0.75, 1])
    }
  }

  // Стрелка: горячие ядра, свечение, ореол.
  func arrow(_ r: CGFloat, _ stroke: CGFloat, _ hot: CGFloat, _ a: CGFloat) -> CIImage {
    layer { g in
      for (n, x) in leds.enumerated() {
        let t = CGFloat(n) / CGFloat(leds.count)
        let power = 0.55 + 0.45 * CGFloat(n) / CGFloat(leds.count - 1)
        g.setFillColor(strip(t).mix(white, hot).cg(a * power))
        g.fillEllipse(in: CGRect(x: x - r, y: ledY - r, width: r * 2, height: r * 2))
      }
      g.setStrokeColor(violet.mix(white, hot).cg(a))
      g.setLineWidth(stroke)
      g.setLineCap(.round)
      g.setLineJoin(.round)
      g.addPath(chevronPath())
      g.strokePath()
    }
  }

  // Таблички под подписями: подсвеченные, как клавиши; чёрный текст на них читается.
  func plates(_ glowOnly: Bool) -> CIImage {
    layer { g in
      for (p, col) in [(appAt, orange), (dropAt, violet)] {
        let r = CGRect(x: p.x - plateW / 2, y: labelY - 13, width: plateW, height: 26)
        let shape = CGPath(roundedRect: r, cornerWidth: 13, cornerHeight: 13, transform: nil)
        if glowOnly {
          g.addPath(shape)
          g.setFillColor(col.cg(0.75))
          g.fillPath()
          continue
        }
        g.saveGState()
        g.addPath(shape)
        g.clip()
        let fill = CGGradient(colorsSpace: p3, colors: [col.mix(white, 0.55).cg(), col.mix(white, 0.25).cg()] as CFArray,
                              locations: [0, 1])!
        g.drawLinearGradient(fill, start: CGPoint(x: 0, y: r.minY), end: CGPoint(x: 0, y: r.maxY), options: [])
        g.restoreGState()
        g.addPath(CGPath(roundedRect: r.insetBy(dx: 0.5, dy: 0.5), cornerWidth: 12.5, cornerHeight: 12.5, transform: nil))
        g.setStrokeColor(white.cg(0.5))
        g.setLineWidth(1)
        g.strokePath()
      }
    }
  }

  let vignette = layer { g in
    let grad = CGGradient(colorsSpace: p3, colors: [Col(r: 0, g: 0, b: 0).cg(0), Col(r: 0, g: 0, b: 0).cg(0),
                                                    Col(r: 0, g: 0, b: 0).cg(0.55)] as CFArray,
                          locations: [0, 0.55, 1])!
    g.saveGState()
    g.translateBy(x: mid, y: 190)
    g.scaleBy(x: W * 0.62, y: H * 0.72)
    g.drawRadialGradient(grad, startCenter: .zero, startRadius: 0, endCenter: .zero, endRadius: 1,
                         options: [.drawsAfterEndLocation])
    g.restoreGState()
  }

  let caption = layer { g in
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: g, flipped: true)
    let font = NSFont.systemFont(ofSize: 13, weight: .medium)
    let dim: [NSAttributedString.Key: Any] = [.font: font, .kern: 0.3, .foregroundColor: NSColor(white: 1, alpha: 0.42)]
    func hi(_ c: Col) -> [NSAttributedString.Key: Any] {
      [.font: NSFont.systemFont(ofSize: 13, weight: .semibold), .kern: 0.3,
       .foregroundColor: NSColor(displayP3Red: c.r, green: c.g, blue: c.b, alpha: 0.95)]
    }
    let s = NSMutableAttributedString(string: "Перетащи ", attributes: dim)
    s.append(NSAttributedString(string: "StreamDeck", attributes: hi(orange.mix(white, 0.45))))
    s.append(NSAttributedString(string: " в ", attributes: dim))
    s.append(NSAttributedString(string: "Applications", attributes: hi(violet.mix(white, 0.45))))
    let size = s.size()
    s.draw(at: CGPoint(x: (W - size.width) / 2, y: 312))
    NSGraphicsContext.restoreGraphicsState()
  }

  let extent = base.extent
  let grain = CIFilter(name: "CIRandomGenerator")!.outputImage!.cropped(to: extent)
    .applyingFilter("CIColorMatrix", parameters: [
      "inputRVector": CIVector(x: 0.03, y: 0, z: 0, w: 0), "inputGVector": CIVector(x: 0.03, y: 0, z: 0, w: 0),
      "inputBVector": CIVector(x: 0.03, y: 0, z: 0, w: 0), "inputAVector": CIVector(x: 0, y: 0, z: 0, w: 0),
      "inputBiasVector": CIVector(x: -0.015, y: -0.015, z: -0.015, w: 0)])

  var img = blur(reflections, 0.8).composited(over: base)
  img = add(ambient, img)
  img = add(blur(beams, 6), img)
  img = add(blur(dust(true), 1.5), img)
  img = add(dust(false), img)
  img = add(blur(flare, 4), img)
  img = add(blur(pools, 2.5), img)
  img = add(blur(edge(3, 0.6), 3), img)
  img = add(edge(0.8, 0.95), img)
  img = add(blur(arrow(9, 8, 0, 1), 9), img)
  img = add(blur(arrow(5, 4.5, 0, 1), 2.5), img)
  img = add(arrow(3.4, 2.4, 0.1, 1), img)
  img = add(arrow(1.5, 1, 1, 0.75), img)            // белое горячее ядро
  img = vignette.composited(over: img)
  img = add(blur(plates(true), 9), img)
  img = plates(false).composited(over: img)
  img = caption.composited(over: img)
  img = add(grain, img)

  // Считаем в P3 как есть, без перевода в линейное: свечения складываются, как в редакторе.
  let ctx = CIContext(options: [.workingColorSpace: NSNull(), .workingFormat: CIFormat.RGBAh])
  return ctx.createCGImage(img, from: extent, format: .RGBA8, colorSpace: p3)!
}

func rep(_ scale: CGFloat) -> NSBitmapImageRep {
  S = scale
  let r = NSBitmapImageRep(cgImage: render())
  r.size = NSSize(width: W, height: H)          // размер в точках: у Retina-копии 144 dpi
  return r
}

let out = root.appendingPathComponent("src-tauri/dmg/background.tiff")
let reps = [rep(1), rep(2)]
try! FileManager.default.createDirectory(at: out.deletingLastPathComponent(), withIntermediateDirectories: true)
try! NSBitmapImageRep.tiffRepresentationOfImageReps(in: reps, using: .lzw, factor: 0)!.write(to: out)
print("фон: \(out.path)")

// Предпросмотр: Retina-фон, значки и подписи на местах из tauri.conf.json, видимая часть окна.
if CommandLine.arguments.count > 1 {
  let s: CGFloat = 2, visibleH: CGFloat = 400
  let g = CGContext(data: nil, width: Int(W * s), height: Int(visibleH * s), bitsPerComponent: 8, bytesPerRow: 0,
                    space: p3, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  g.draw(reps[1].cgImage!, in: CGRect(x: 0, y: (visibleH - H) * s, width: W * s, height: H * s))
  g.translateBy(x: 0, y: visibleH * s)
  g.scaleBy(x: s, y: -s)
  NSGraphicsContext.current = NSGraphicsContext(cgContext: g, flipped: true)
  for (icon, p, name) in [(appIcon, appAt, "StreamDeck"), (folderIcon, dropAt, "Applications")] {
    icon.draw(in: CGRect(x: p.x - 64, y: p.y - 64, width: 128, height: 128), from: .zero, operation: .sourceOver,
              fraction: 1, respectFlipped: true, hints: nil)
    let label = NSAttributedString(string: name, attributes: [.font: labelFont, .foregroundColor: NSColor.black])
    let size = label.size()
    label.draw(at: CGPoint(x: p.x - size.width / 2, y: labelY - size.height / 2))
  }
  let png = NSBitmapImageRep(cgImage: g.makeImage()!).representation(using: .png, properties: [:])!
  try! png.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
  print("предпросмотр: \(CommandLine.arguments[1])")
}
