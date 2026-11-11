// Offline AudioUnit host for plugins pedalboard cannot scan (Waves shells). Opens the effect by its
// component code, so the shell never enumerates its hundreds of plugins. Opening a Waves unit takes
// ~20 s, so the unit stays open: each stdin line "IN.wav OUT.wav" renders one file and prints "ok".
// Build: swiftc -O tools/auhost.swift -o target/auhost
// Run:   target/auhost SUBTYPE MANU [sr=48000] [param_address=value ...]   (then lines on stdin)
//        target/auhost SUBTYPE MANU [param=value ...] --params   (prints parameters, exits)
import AVFoundation

func fourcc(_ s: String) -> OSType { s.utf8.reduce(0) { $0 << 8 | OSType($1) } }

let a = CommandLine.arguments
let desc = AudioComponentDescription(componentType: kAudioUnitType_Effect, componentSubType: fourcc(a[1]),
                                     componentManufacturer: fourcc(a[2]), componentFlags: 0, componentFlagsMask: 0)
var unit: AVAudioUnit?
let sem = DispatchSemaphore(value: 0)
AVAudioUnit.instantiate(with: desc, options: []) { u, e in
    unit = u
    if let e { FileHandle.standardError.write("instantiate: \(e)\n".data(using: .utf8)!) }
    sem.signal()
}
sem.wait()
guard let unit else { exit(1) }
let params = unit.auAudioUnit.parameterTree?.allParameters ?? []
for kv in a.dropFirst(3) where kv != "--params" && !kv.hasPrefix("sr=") {
    let parts = kv.split(separator: "=", maxSplits: 1).map(String.init)
    guard let p = params.first(where: { String($0.address) == parts[0] }), let v = Float(parts[1])
    else { fatalError("no parameter \(kv)") }
    p.value = v
}
if a.contains("--params") {
    for p in params where !p.displayName.hasPrefix("VCA") {
        print("\(p.address)\t\(p.displayName)\t\(p.value)\t\(p.string(fromValue: nil))")
    }
    exit(0)
}

let sr = a.first { $0.hasPrefix("sr=") }.flatMap { Double($0.dropFirst(3)) } ?? 48000
let fmt = AVAudioFormat(standardFormatWithSampleRate: sr, channels: 2)!
let engine = AVAudioEngine()
let player = AVAudioPlayerNode()
engine.attach(player)
engine.attach(unit)
engine.connect(player, to: unit, format: fmt)
engine.connect(unit, to: engine.mainMixerNode, format: fmt)
try engine.enableManualRenderingMode(.offline, format: fmt, maximumFrameCount: 512)
try engine.start()
let buf = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 512)!

func render(_ inPath: String, _ outPath: String) throws {
    let input = try AVAudioFile(forReading: URL(fileURLWithPath: inPath))
    precondition(input.processingFormat == fmt, "input must be stereo float at sr= (default 48000)")
    unit.auAudioUnit.reset()
    player.scheduleFile(input, at: nil)
    player.play()
    defer { player.stop() }
    // Scoped so the file is closed (and its header written) before "ok" is printed.
    let out = try AVAudioFile(forWriting: URL(fileURLWithPath: outPath), settings: fmt.settings,
                              commonFormat: .pcmFormatFloat32, interleaved: false)
    var left = AVAudioFrameCount(input.length)
    while left > 0 {
        let n = min(512, left)
        guard try engine.renderOffline(n, to: buf) == .success else { fatalError("render failed") }
        try out.write(from: buf)
        left -= n
    }
}

print("ready")
fflush(stdout)
while let line = readLine() {
    let f = line.split(separator: " ").map(String.init)
    try render(f[0], f[1])
    print("ok")
    fflush(stdout)
}
