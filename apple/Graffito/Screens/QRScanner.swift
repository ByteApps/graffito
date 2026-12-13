import SwiftUI
import AVFoundation
import Vision
#if os(iOS)
import VisionKit
#endif

/// Live camera preview decoding QR codes with Vision. The decoded text goes to
/// the shell as the import field's value (`ViewInput.ImportText` plus the
/// `ImportChanged` action), the same path as typing or pasting, because the
/// shell's own camera actions are no-ops in real mode (Contract 5, "Not carried
/// over yet"). Single-frame QR only: animated UR sequences need the shell's UR
/// decoder, which the contract does not expose.
@MainActor @Observable
final class QRScanSession: NSObject {
    enum State: Equatable { case idle, starting, running, dataScanner, denied, unavailable, fixture, failed }
    private(set) var state: State = .idle
    /// Why the scanner could not start (shown instead of a blank preview).
    private(set) var errorMessage: String?
    let session = AVCaptureSession()
    @ObservationIgnored private let queue = DispatchQueue(label: "graffito.qr-scan")
    @ObservationIgnored private var onCode: ((String) -> Void)?
    @ObservationIgnored private var delivered = false
    /// Set by `stop()`: a start that is still awaiting the permission prompt
    /// must not bring the camera up afterwards.
    @ObservationIgnored private var cancelled = false

    /// `live` false = a test fixture: nothing touches the camera (no permission
    /// prompt on a test machine).
    func start(live: Bool, onCode: @escaping (String) -> Void) async {
        self.onCode = onCode
        cancelled = false
        guard live else { state = .fixture; return }
        guard AVCaptureDevice.default(for: .video) != nil else { state = .unavailable; return }
        state = .starting
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: break
        case .notDetermined:
            let granted = await AVCaptureDevice.requestAccess(for: .video)
            guard !cancelled, !Task.isCancelled else { state = .idle; return }
            if !granted { state = .denied; return }
        default: state = .denied; return
        }
        guard !cancelled, !Task.isCancelled else { state = .idle; return }
        #if os(iOS)
        // The system scanner (VisionKit) where this device has it: it brings
        // its own preview, focus, guidance and highlighting.
        if DataScannerViewController.isSupported, DataScannerViewController.isAvailable {
            state = .dataScanner
            return
        }
        #endif
        guard configure() else { state = .unavailable; return }
        let s = session
        queue.async { s.startRunning() }
        state = .running
    }

    /// The system scanner reported that it could not start.
    func failed(_ message: String) {
        guard !cancelled else { return }
        errorMessage = message
        state = .failed
    }

    func stop() {
        cancelled = true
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
        guard !delivered, !cancelled else { return }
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
/// VisionKit's scanner, QR codes only. Hands the first payload to the session.
private struct SystemScanner: UIViewControllerRepresentable {
    let onCode: (String) -> Void
    let onFailure: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onCode: onCode) }
    func makeUIViewController(context: Context) -> DataScannerViewController {
        let vc = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])], qualityLevel: .balanced,
            recognizesMultipleItems: false, isHighFrameRateTrackingEnabled: false,
            isPinchToZoomEnabled: true, isGuidanceEnabled: true, isHighlightingEnabled: true)
        vc.delegate = context.coordinator
        do { try vc.startScanning() } catch {
            let reason = (error as? DataScannerViewController.ScanningUnavailable).map { "\($0)" } ?? error.localizedDescription
            DispatchQueue.main.async { onFailure("The scanner could not start (\(reason)). Paste the key instead.") }
        }
        return vc
    }
    func updateUIViewController(_ vc: DataScannerViewController, context: Context) {}
    static func dismantleUIViewController(_ vc: DataScannerViewController, coordinator: Coordinator) { vc.stopScanning() }

    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let onCode: (String) -> Void
        init(onCode: @escaping (String) -> Void) { self.onCode = onCode }
        func dataScanner(_ scanner: DataScannerViewController, didAdd addedItems: [RecognizedItem], allItems: [RecognizedItem]) {
            for item in addedItems {
                if case .barcode(let code) = item, let text = code.payloadStringValue, !text.isEmpty { onCode(text); return }
            }
        }
    }
}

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

/// The scan sheet: a navigation stack with an inline title and a toolbar
/// Cancel (Esc on a Mac), the preview and a hint.
struct QRScannerSheet: View {
    let live: Bool
    let onCode: (String) -> Void
    let onCancel: () -> Void
    @State private var scan = QRScanSession()

    var body: some View {
        NavigationStack {
            VStack(spacing: 16) {
                ZStack {
                    RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color.black)
                    preview
                }
                .aspectRatio(1, contentMode: .fit)
                .frame(maxWidth: 360)
                .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).stroke(Color.secondary.opacity(0.4), lineWidth: 1))
                Text("Hold steady and fill the frame.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                Spacer(minLength: 0)
            }
            .padding()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .navigationTitle("Scan QR code")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", role: .cancel) { scan.stop(); onCancel() }
                        .keyboardShortcut(.cancelAction)
                        .driverID("ui.cancel-scan")
                }
            }
        }
        .driverAction("ui.cancel-scan") { scan.stop(); onCancel() }
        #if os(macOS)
        .frame(width: 440, height: 520)
        #endif
        .task { await scan.start(live: live) { code in scan.stop(); onCode(code) } }
        .onDisappear { scan.stop() }
    }

    @ViewBuilder private var preview: some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        #if os(iOS)
        if scan.state == .dataScanner {
            SystemScanner(onCode: { code in Task { @MainActor in scan.found(code) } },
                          onFailure: { scan.failed($0) }).clipShape(shape)
        } else if scan.state == .running {
            PreviewLayer(session: scan.session).clipShape(shape)
        } else {
            Text(message).foregroundStyle(.white.opacity(0.85)).multilineTextAlignment(.center).padding()
        }
        #else
        if scan.state == .running {
            PreviewLayer(session: scan.session).clipShape(shape)
        } else {
            Text(message).foregroundStyle(.white.opacity(0.85)).multilineTextAlignment(.center).padding()
        }
        #endif
    }

    private var message: String {
        switch scan.state {
        case .idle, .starting: "Starting the camera…"
        case .running, .dataScanner: ""
        case .denied: "Camera access is off. Allow it for Graffito in system Settings, or paste the key instead."
        case .unavailable: "No camera is available on this device. Paste the key instead."
        case .fixture: "The camera preview is off in test launches."
        case .failed: scan.errorMessage ?? "The scanner could not start. Paste the key instead."
        }
    }
}
