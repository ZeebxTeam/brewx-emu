// The `QObject`s written in Rust, the C++ glue and the `brewx` QML module. Qt 6 is found through
// `qmake6`, `qmake` or the `QMAKE` variable.
fn main() {
    use cxx_qt_build::{CxxQtBuilder, QmlModule};

    const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

    CxxQtBuilder::new_qml_module(
        QmlModule::new("brewx")
            .qml_files(["qml/Main.qml"])
            .depend("QtQuick"),
    )
    .files(["src/bridge.rs", "src/screen.rs", "src/update.rs", "src/icon.rs"])
    .include_dir("cpp")
    // The header goes in for moc: `FrameItem` has `Q_OBJECT`.
    .cpp_files(["cpp/frame.h", "cpp/frame.cpp", "cpp/app_icon.cpp"])
    // Served at `qrc:/qt/qml/brewx/icons/…`: the window icon and the logo in the interface.
    .qrc_resources(ICON_SIZES.map(|size| format!("icons/brewx-{size}.png")))
    .qt_module("Quick")
    // Qt Qml requires Network on macOS.
    .qt_module("Network")
    .build();
    println!("cargo:rerun-if-changed=cpp/frame.h");
    println!("cargo:rerun-if-changed=cpp/frame.cpp");
    println!("cargo:rerun-if-changed=cpp/app_icon.h");
    println!("cargo:rerun-if-changed=cpp/app_icon.cpp");

    // The icon Explorer shows for `brewx-qt.exe`; the window icon above only exists once the
    // program runs.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../../assets/brewx.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/brewx.ico");
        if let Err(error) = res.compile() {
            println!("cargo:warning=sem ícone no executável: {error}");
        }
    }
}
