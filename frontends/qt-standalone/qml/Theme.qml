pragma Singleton
import QtQuick

// The brand colours, shared with the site (`site/style.css`) and the logo (`assets/`), and the
// measures every panel uses, so the components stay in step.
QtObject {
    readonly property color bg: "#0d0b09"
    readonly property color panel: "#17130f"
    readonly property color panel2: "#201a15"
    readonly property color panel3: "#2a221b"
    readonly property color line: "#33291f"
    readonly property color text: "#f3ede6"
    readonly property color muted: "#a99c8e"
    readonly property color faint: "#6f6358"
    readonly property color accent: "#ff8a1f"
    readonly property color accentLight: "#ffa53a"
    readonly property color accentDim: "#3b1e06"
    readonly property color ink: "#140a02"
    readonly property color danger: "#f0605a"
    readonly property color dangerDim: "#331311"
    readonly property color ok: "#6fcf73"

    readonly property int radius: 6
    readonly property int gap: 8
    readonly property int barHeight: 48

    // "monospace" is no family on Windows or macOS: Qt falls back to the proportional default.
    readonly property string mono: Qt.platform.os === "windows" ? "Consolas"
                                 : Qt.platform.os === "osx" ? "Menlo" : "monospace"
}
