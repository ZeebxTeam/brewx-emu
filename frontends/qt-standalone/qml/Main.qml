import QtCore
import QtQuick
// Fusion, not the platform style: the native Windows and macOS styles ignore the palette.
import QtQuick.Controls.Fusion
import QtQuick.Dialogs
import QtQuick.Layouts
import brewx

ApplicationWindow {
    id: window
    width: 1200
    height: 680
    visible: true
    title: "brewx"

    // The brand colours, shared with the site (`site/style.css`) and the logo (`assets/`).
    readonly property color orange: "#ff8a1f"
    readonly property color orangeLight: "#ffa53a"
    readonly property color ink: "#0d0b09"

    palette {
        window: "#14110e"
        windowText: "#f3ede6"
        base: "#0a0806"
        alternateBase: "#17130f"
        text: "#f3ede6"
        button: "#241d17"
        buttonText: "#f3ede6"
        light: "#3d3127"
        midlight: "#30271f"
        mid: "#2a221b"
        dark: "#080605"
        shadow: "#000000"
        highlight: window.orange
        highlightedText: "#140a02"
        placeholderText: "#8a7d70"
        link: window.orangeLight
        toolTipBase: "#241d17"
        toolTipText: "#f3ede6"
    }

    // Path given on the command line (`brewx-qt <path>`): opened right away.
    property string initialPath: ""
    // `--screenshot <png>`: saves the window after `screenshotDelay` ms and exits.
    property string screenshotPath: ""
    property int screenshotDelay: 300

    Inspector { id: inspector }
    Updater { id: updater }

    // Filled by the polling timer below: `{ build, remote, status, available, busy, error, quit }`.
    property var updateState: ({ build: "", remote: "", status: "", available: false,
                                 busy: false, error: false, quit: false })
    // "Agora não" hides the banner until the next launch: the nightly stays available in the
    // background, and the button in the footer can still install it.
    property bool updateDismissed: false

    // The worker thread reports through `poll`; a signal would need a queued connection to reach
    // this thread, and 400 ms is invisible next to a download.
    Timer {
        interval: 400
        repeat: true
        running: true
        onTriggered: {
            const state = JSON.parse(updater.poll())
            window.updateState = state
            if (state.quit)
                Qt.quit()
        }
    }

    // The ROM folder survives between sessions (~/.config/brewx/brewx.conf on Linux).
    Settings {
        id: settings
        property string romsFolder: ""
    }

    // A local path from a `file:` URL. Windows URLs are `file:///E:/roms`: dropping only the
    // scheme leaves `/E:/roms`, which no file API accepts. Also applied to the stored folder,
    // so a value saved in that shape still works.
    function localPath(url) {
        const path = decodeURIComponent(url.toString().replace(/^file:\/\//, ""))
        return /^\/[A-Za-z]:/.test(path) ? path.substring(1) : path
    }

    function fileUrl(path) {
        const slashed = path.replace(/\\/g, "/")
        return "file://" + (slashed.startsWith("/") ? "" : "/") + slashed
    }

    function scanRoms() {
        games.model = settings.romsFolder.length > 0
                ? JSON.parse(inspector.scan(localPath(settings.romsFolder)))
                : []
    }

    function setRomsFolder(folder) {
        settings.romsFolder = folder
        scanRoms()
    }

    FolderDialog {
        id: folderDialog
        title: "Pasta de ROMs"
        currentFolder: settings.romsFolder.length > 0 ? window.fileUrl(window.localPath(settings.romsFolder)) : ""
        onAccepted: window.setRomsFolder(window.localPath(selectedFolder))
    }

    function inspect() {
        if (pathField.text.length === 0) {
            report.text = "Informe um .mod, .mif, .zip ou uma pasta, ou arraste-o para a janela."
            return
        }
        report.text = inspector.inspect(pathField.text, versionBox.currentIndex, resolutionBox.currentIndex)
    }

    function openGame() {
        inspect()
        screen.open(pathField.text, versionBox.currentIndex, resolutionBox.currentIndex)
        screen.forceActiveFocus()
    }

    Component.onCompleted: {
        scanRoms()
        pathField.text = initialPath
        if (initialPath.length > 0)
            openGame()
        else
            inspect()
        if (screenshotPath.length > 0)
            shotTimer.start()
        if (updater.automatic())
            updater.check()
    }

    Timer {
        id: shotTimer
        interval: window.screenshotDelay
        // The window's `contentItem` has no QML engine and refuses `grabToImage`; the `Pane` has one.
        onTriggered: page.grabToImage(result => {
            result.saveToFile(window.screenshotPath)
            Qt.quit()
        })
    }

    // The frontend loop: ~60 steps per second while a game is open.
    Timer {
        interval: 16
        repeat: true
        running: screen.running
        onTriggered: screen.tick()
    }

    DropArea {
        anchors.fill: parent
        onDropped: (drop) => {
            if (drop.hasUrls) {
                pathField.text = window.localPath(drop.urls[0])
                window.openGame()
            }
        }
    }

    Pane {
        id: page
        anchors.fill: parent

        ColumnLayout {
            anchors.fill: parent
            spacing: 8

            Rectangle {
                Layout.fillWidth: true
                visible: !window.updateDismissed
                         && (window.updateState.busy || window.updateState.available
                             || window.updateState.error)
                implicitHeight: visible ? 44 : 0
                radius: 4
                color: "#3b1e06"
                border.color: window.orange

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8
                    Label {
                        Layout.fillWidth: true
                        elide: Text.ElideRight
                        text: window.updateState.status
                    }
                    Button {
                        text: "Atualizar"
                        highlighted: true
                        visible: window.updateState.available && !window.updateState.busy
                        onClicked: updater.install()
                    }
                    Button {
                        text: "Agora não"
                        visible: window.updateState.available && !window.updateState.busy
                        onClicked: window.updateDismissed = true
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Image {
                    source: "../icons/brewx-64.png"
                    Layout.preferredWidth: 28
                    Layout.preferredHeight: 28
                    mipmap: true
                }
                Label {
                    Layout.rightMargin: 8
                    textFormat: Text.StyledText
                    text: "brew<font color='" + window.orange + "'>x</font>"
                    font.bold: true
                    font.pointSize: 14
                }
                TextField {
                    id: pathField
                    Layout.fillWidth: true
                    placeholderText: "Caminho do jogo (.mod, .mif, .zip ou pasta)"
                    onAccepted: window.openGame()
                }
                ComboBox {
                    id: versionBox
                    Layout.preferredWidth: 140
                    model: inspector.versionOptions()
                    onActivated: window.inspect()
                }
                ComboBox {
                    id: resolutionBox
                    Layout.preferredWidth: 130
                    model: inspector.resolutionOptions()
                    onActivated: window.inspect()
                }
                Button {
                    text: "Abrir"
                    highlighted: true
                    onClicked: window.openGame()
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 8

                ColumnLayout {
                    Layout.preferredWidth: 240
                    Layout.maximumWidth: 240
                    Layout.fillHeight: true
                    spacing: 4

                    RowLayout {
                        Layout.fillWidth: true
                        TextField {
                            id: romsField
                            Layout.fillWidth: true
                            placeholderText: "Pasta de ROMs"
                            text: settings.romsFolder
                            onAccepted: window.setRomsFolder(text)
                        }
                        Button {
                            text: "…"
                            implicitWidth: 32
                            onClicked: folderDialog.open()
                        }
                    }

                    Label {
                        Layout.fillWidth: true
                        font.pointSize: 8
                        opacity: 0.7
                        text: games.count + " jogo(s)"
                    }

                    ListView {
                        id: games
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        model: []
                        ScrollBar.vertical: ScrollBar {}

                        delegate: ItemDelegate {
                            required property var modelData
                            width: ListView.view.width
                            highlighted: pathField.text === modelData.path
                            contentItem: RowLayout {
                                spacing: 8
                                Image {
                                    Layout.preferredWidth: 32
                                    Layout.preferredHeight: 32
                                    source: modelData.icon
                                    fillMode: Image.PreserveAspectFit
                                    smooth: false
                                    asynchronous: true
                                    // Sem ícone: a inicial do título.
                                    Label {
                                        anchors.centerIn: parent
                                        visible: parent.status !== Image.Ready
                                        text: modelData.title.charAt(0).toUpperCase()
                                        font.bold: true
                                    }
                                }
                                Label {
                                    Layout.fillWidth: true
                                    text: modelData.title
                                    elide: Text.ElideRight
                                }
                            }
                            onClicked: {
                                pathField.text = modelData.path
                                window.openGame()
                            }
                        }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    color: "black"

                    // Under the game: only seen while nothing is open.
                    Image {
                        anchors.centerIn: parent
                        visible: !screen.running
                        source: "../icons/brewx-256.png"
                        width: 160
                        height: 160
                        mipmap: true
                        opacity: 0.35
                    }

                    GameScreen {
                        id: screen
                        anchors.fill: parent
                        focus: true
                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_L && (event.modifiers & Qt.ControlModifier)) {
                                report.text = screen.toggleLog(logFilter.text)
                                event.accepted = true
                                return
                            }
                            if (!event.isAutoRepeat && screen.keyEvent(event.key, true))
                                event.accepted = true
                        }
                        Keys.onReleased: (event) => {
                            if (!event.isAutoRepeat && screen.keyEvent(event.key, false))
                                event.accepted = true
                        }
                        TapHandler { onTapped: screen.forceActiveFocus() }
                    }
                }

                ScrollView {
                    Layout.preferredWidth: 320
                    Layout.fillHeight: true
                    TextArea {
                        id: report
                        readOnly: true
                        wrapMode: TextEdit.NoWrap
                        font.family: "monospace"
                        font.pointSize: 8
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Label {
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    text: screen.status.length > 0
                          ? screen.status + "   ·   setas, Enter = OK, Backspace = voltar, F1/F2 = soft keys, 0-9 * #"
                          : "Nenhum jogo aberto"
                }
                TextField {
                    id: logFilter
                    Layout.preferredWidth: 160
                    font.pointSize: 8
                    placeholderText: "filtro de log (vazio ou * = tudo)"
                }
                Button {
                    text: screen.logging ? "Parar log" : "Log"
                    font.pointSize: 8
                    enabled: screen.running
                    onClicked: report.text = screen.toggleLog(logFilter.text)
                    ToolTip.visible: hovered
                    ToolTip.text: "Grava as mensagens do jogo e as chamadas de API em um arquivo (Ctrl+L)"
                }
                Label {
                    opacity: 0.6
                    font.pointSize: 8
                    text: "build " + window.updateState.build
                }
                Button {
                    text: "Verificar atualizações"
                    visible: updater.automatic()
                    font.pointSize: 8
                    onClicked: {
                        window.updateDismissed = false
                        updater.check()
                    }
                }
            }
        }
    }
}
