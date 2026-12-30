//! Compile the macOS bridge. Keep this list explicit so tests and local
//! experiments can never be linked into a release by directory discovery.
const SOURCES: &[&str] = &[
    "AnnotationFocus.m",
    "Bridge.m",
    "Capture.m",
    "Desktop.m",
    "Dialogs.m",
    "InlineText.m",
    "OCRSelection.m",
    "Sample.m",
    "ScrollCapture.m",
    "ScrollFrames.m",
    "Text.m",
    "Vision.m",
    "VisionWorker.m",
    "desktop/PickerProbe.m",
    "desktop/PinController.m",
    "desktop/PinView.m",
    "desktop/KeyChord.m",
    "desktop/Shortcuts.m",
    "desktop/ShortcutList.m",
    "desktop/ShortcutSettings.m",
    "desktop/StatusIcon.m",
];

const FRAMEWORKS: &[&str] = &[
    "Foundation",
    "AppKit",
    "Carbon",
    "CoreFoundation",
    "CoreGraphics",
    "CoreText",
    "CoreMedia",
    "CoreVideo",
    "CoreImage",
    "ImageIO",
    "IOSurface",
    "UniformTypeIdentifiers",
    "ScreenCaptureKit",
    "VideoToolbox",
    "Vision",
    "QuartzCore",
];

fn main() {
    // Build scripts run on the host. Only the target determines which
    // native libraries the application will link.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    // This includes the shared ABI header and the private headers under desktop/.
    println!("cargo:rerun-if-changed=native/macos");
    let mut native = cc::Build::new();
    native
        .include("native/macos")
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .flag("-mmacosx-version-min=14.0");
    for source in SOURCES {
        native.file(format!("native/macos/{source}"));
    }
    if std::env::var_os("CARGO_FEATURE_VISUAL_TEST").is_some() {
        println!("cargo:rerun-if-changed=tests/visual_input.m");
        native.file("tests/visual_input.m");
    }
    native.compile("snaprust_mac");
    for name in FRAMEWORKS {
        println!("cargo:rustc-link-lib=framework={name}");
    }
}
