// The `QObject`s written in Rust, the C++ glue and the `brewx` QML module. Qt 6 is found through
// `qmake6`, `qmake` or the `QMAKE` variable.
fn main() {
    use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

    const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

    let builder = CxxQtBuilder::new_qml_module(
        QmlModule::new("brewx")
            .qml_files([
                QmlFile::from("qml/Main.qml"),
                QmlFile::from("qml/Theme.qml").singleton(true),
                QmlFile::from("qml/BarButton.qml"),
                QmlFile::from("qml/Chip.qml"),
                QmlFile::from("qml/UpdateBanner.qml"),
                QmlFile::from("qml/GameIcon.qml"),
                QmlFile::from("qml/LibraryGrid.qml"),
                QmlFile::from("qml/LibraryList.qml"),
                QmlFile::from("qml/LibraryView.qml"),
                QmlFile::from("qml/GameView.qml"),
                QmlFile::from("qml/DetailsPanel.qml"),
                QmlFile::from("qml/DetailsDialog.qml"),
                QmlFile::from("qml/KeysPopup.qml"),
            ])
            .depend("QtQuick"),
    );
    // qmlcachegen turns QML expressions into C++ that keeps their strings as UTF-8; without
    // `/utf-8` MSVC reads that source as the ANSI code page, and "Resolução" reaches the screen as
    // "ResoluÃ§Ã£o". GCC and Clang already assume UTF-8.
    // SAFETY: only adds a compiler flag; no include path or define the bridge relies on changes.
    let builder = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        unsafe {
            builder.cc_builder(|cc| {
                cc.flag("/utf-8");
            })
        }
    } else {
        builder
    };
    builder
        .files([
            "src/bridge.rs",
            "src/screen.rs",
            "src/update.rs",
            "src/icon.rs",
        ])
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
    // program runs. `winresource` is a build dependency only on Windows hosts, so the code that
    // names it must not exist elsewhere: a runtime check alone still fails to compile on Linux.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../../assets/brewx.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/brewx.ico");
        if let Err(error) = res.compile() {
            println!("cargo:warning=sem ícone no executável: {error}");
        }
    }
}
