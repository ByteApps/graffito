import SwiftUI
import AVFoundation
import Vision

/// Live camera preview decoding QR codes with Vision. The decoded text goes to
/// the shell as the import field's value (`ViewInput.ImportText` plus the
/// `ImportChanged` action), the same path as typing or pasting, because the
/// shell's own camera actions are no-ops in real mode (Contract 5, "Not carried
/// over yet"). Single-frame QR only: animated UR sequences need the shell's UR
/// decoder, which the contract does not expose.
@MainActor @Observable
final class QRScanSession: NSObject {
    enum State: Equatable { case idle, starting, running, denied, unavailable, fixture }
    private(set) var state: State = .idle
    let session = AVCaptureSession()
    @ObservationIgnored private let queue = DispatchQueue(label: "graffito.qr-scan")
    @ObservationIgnored private var onCode: ((String) -> Void)?
    @ObservationIgnored private var delivered = false

    /// `live` false = a test fixture: nothing touches the camera (no permission
    /// prompt on a test machine).
    func start(live: Bool, onCode: @escaping (String) -> Void) async {
        self.onCode = onCode
        guard live else { state = .fixture; return }
        guard AVCaptureDevice.default(for: .video) != nil else { state = .unavailable; return }
        state = .starting
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: break
        case .notDetermined:
            if await !AVCaptureDevice.requestAccess(for: .video) { state = .denied; return }
        default: state = .denied; return
        }
        guard configure() else { state = .unavailable; return }
        let s = session
        queue.async { s.startRunning() }
        state = .running
    }

    func stop() {
        let s = session
        queue.async { if s.isRunning { s.stopRunning() } }
        onCode = nil
    }

    private func configure() -> Bool {
        session.beginConfiguration()
        defer { session.commitConfiguration() }
        guard session.inputs.isEmpty,
              let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) else { return !session.inputs.isEmpty }
        session.addInput(input)
        let output = AVCaptureVideoDataOutput()
        output.alwaysDiscardsLateVideoFrames = true
        output.setSampleBufferDelegate(self, queue: queue)
        guard session.canAddOutput(output) else { return false }
        session.addOutput(output)
        return true
    }

    fileprivate func found(_ text: String) {
        guard !delivered else { return }
        delivered = true
        onCode?(text)
    }
}

extension QRScanSession: AVCaptureVideoDataOutputSampleBufferDelegate {
    nonisolated func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard let buffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        let request = VNDetectBarcodesRequest()
        request.symbologies = [.qr]
        try? VNImageRequestHandler(cvPixelBuffer: buffer, options: [:]).perform([request])
        guard let text = request.results?.compactMap(\.payloadStringValue).first, !text.isEmpty else { return }
        Task { @MainActor in self.found(text) }
    }
}

#if os(iOS)
private struct PreviewLayer: UIViewRepresentable {
    let session: AVCaptureSession
    final class V: UIView { override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self } }
    func makeUIView(context: Context) -> V {
        let v = V()
        (v.layer as! AVCaptureVideoPreviewLayer).session = session
        (v.layer as! AVCaptureVideoPreviewLayer).videoGravity = .resizeAspectFill
        return v
    }
    func updateUIView(_ uiView: V, context: Context) {}
}
#else
private struct PreviewLayer: NSViewRepresentable {
    let session: AVCaptureSession
    func makeNSView(context: Context) -> NSView {
        let v = NSView()
        v.wantsLayer = true
        let l = AVCaptureVideoPreviewLayer(session: session)
        l.videoGravity = .resizeAspectFill
        l.frame = v.bounds
        l.autoresizingMask = [.layerWidthSizable, .layerHeightSizable]
        v.layer = l
        return v
    }
    func updateNSView(_ nsView: NSView, context: Context) {}
}
#endif

/// The scan sheet: preview, hint, Cancel.
struct QRScannerSheet: View {
    let live: Bool
    let onCode: (String) -> Void
    let onCancel: () -> Void
    @State private var scan = QRScanSession()

    var body: some View {
        VStack(spacing: 16) {
            Text("Scan a QR code")
                .font(.headline)
                .accessibilityAddTraits(.isHeader)
            ZStack {
                RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color.black)
                if scan.state == .running { PreviewLayer(session: scan.session).clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous)) }
                else { Text(message).foregroundStyle(.white.opacity(0.85)).multilineTextAlignment(.center).padding() }
            }
            .aspectRatio(1, contentMode: .fit)
            .frame(maxWidth: 360)
            .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).stroke(Color.bitcoinOrange, lineWidth: 2))
            Text("Hold steady and fill the frame.")
                .font(.footnote)
                .foregroundStyle(.secondary)
            Button(role: .cancel) { scan.stop(); onCancel() } label: {
                Text("Cancel").frame(minWidth: 160, minHeight: 32)
            }
            .secondaryButton()
            .controlSize(.large)
            .driverID("ui.cancel-scan")
        }
        .padding()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        #if os(macOS)
        .frame(width: 440, height: 520)
        #endif
        .task { await scan.start(live: live) { code in scan.stop(); onCode(code) } }
        .onDisappear { scan.stop() }
    }

    private var message: String {
        switch scan.state {
        case .idle, .starting: "Starting the camera…"
        case .running: ""
        case .denied: "Camera access is off. Allow it for Graffito in system Settings, or paste the key instead."
        case .unavailable: "No camera is available on this device. Paste the key instead."
        case .fixture: "The camera preview is off in test fixtures."
        }
    }
}
