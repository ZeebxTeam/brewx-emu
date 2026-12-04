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
    height: 720
    minimumWidth: 760
    minimumHeight: 480
    visible: true
    title: window.hasGame ? screen.game + " \u2014 brewx" : "brewx"
    color: Theme.bg

    palette {
        window: Theme.panel
        windowText: Theme.text
        base: Theme.bg
        alternateBase: Theme.panel
        text: Theme.text
        button: Theme.panel2
        buttonText: Theme.text
        light: "#3d3127"
        midlight: "#30271f"
        mid: Theme.panel3
        dark: "#080605"
        shadow: "#000000"
        highlight: Theme.accent
        highlightedText: Theme.ink
        placeholderText: Theme.faint
        link: Theme.accentLight
        toolTipBase: Theme.panel2
        toolTipText: Theme.text
    }

    // Path given on the command line (`brewx-qt <path>`): opened right away.
    property string initialPath: ""
    // `--screenshot <png>`: saves the window after `screenshotDelay` ms and exits.
    property string screenshotPath: ""
    property int screenshotDelay: 300

    // The package opened last (even if it failed): what "Reiniciar" and the report use.
    property string currentPath: ""
    property bool paused: false
    property string report: ""
    property string logMessage: ""
    readonly property bool hasGame: screen.game.length > 0
    readonly property bool fullScreen: window.visibility === Window.FullScreen
    // What F11 goes back to: a maximized window stays maximized.
    property int restoreVisibility: Window.Windowed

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

    // Survives between sessions (~/.config/brewx/brewx.conf on Linux).
    Settings {
        id: settings
        property string romsFolder: ""
        property bool showLibrary: true
        property bool showDetails: true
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

    readonly property string romsFolder: settings.romsFolder.length > 0
                                         ? localPath(settings.romsFolder) : ""

    function scanRoms() {
        library.games = romsFolder.length > 0 ? JSON.parse(inspector.scan(romsFolder)) : []
    }

    function setRomsFolder(folder) {
        settings.romsFolder = folder
        scanRoms()
    }

    function inspect() {
        report = currentPath.length > 0
                ? inspector.inspect(currentPath, details.versionIndex, details.resolutionIndex)
                : "Nenhum jogo escolhido.\n\nEscolha um na biblioteca, use Abrir (Ctrl+O) ou "
                  + "arraste um .mod, .mif, .zip ou uma pasta para a janela."
    }

    function openPath(path) {
        if (path.length === 0)
            return
        currentPath = path
        paused = false
        logMessage = ""
        inspect()
        screen.open(path, details.versionIndex, details.resolutionIndex)
        playFocus()
    }

    function restart() {
        openPath(currentPath)
    }

    function toggleLog() {
        logMessage = screen.toggleLog(details.logFilter)
        if (screen.logging)
            settings.showDetails = true
    }

    function toggleFullScreen() {
        if (fullScreen) {
            window.visibility = restoreVisibility
        } else {
            restoreVisibility = window.visibility
            window.showFullScreen()
        }
        playFocus()
    }

    // The keyboard belongs to the game unless a field asked for it.
    function playFocus() {
        screen.forceActiveFocus()
    }

    function iconFor(path) {
        const entry = library.games.find(g => g.path === path)
        return entry ? entry.icon : ""
    }

    Component.onCompleted: {
        scanRoms()
        if (initialPath.length > 0)
            openPath(initialPath)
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

    // The frontend loop: ~60 steps per second while a game runs. Pausing just stops it; the
    // tick caps the time it catches up on, so the game resumes where it was.
    Timer {
        interval: 16
        repeat: true
        running: screen.running && !window.paused
        onTriggered: screen.tick()
    }

    Shortcut { sequences: [StandardKey.Open]; onActivated: fileDialog.open() }
    Shortcut {
        sequence: "Ctrl+P"
        enabled: screen.running
        onActivated: window.paused = !window.paused
    }
    Shortcut {
        sequence: "Ctrl+R"
        enabled: window.currentPath.length > 0
        onActivated: window.restart()
    }
    Shortcut { sequence: "F11"; onActivated: window.toggleFullScreen() }
    Shortcut {
        sequence: "Ctrl+L"
        enabled: screen.running || screen.logging
        onActivated: window.toggleLog()
    }
    Shortcut {
        sequences: [StandardKey.Find]
        onActivated: {
            settings.showLibrary = true
            library.focusSearch()
        }
    }
    Shortcut { sequence: "Ctrl+B"; onActivated: settings.showLibrary = !settings.showLibrary }
    Shortcut { sequence: "Ctrl+I"; onActivated: settings.showDetails = !settings.showDetails }
    Shortcut { sequence: "Ctrl+K"; onActivated: keysPopup.open() }

    FolderDialog {
        id: romsDialog
        title: "Pasta de ROMs"
        currentFolder: window.romsFolder.length > 0 ? window.fileUrl(window.romsFolder) : ""
        onAccepted: window.setRomsFolder(window.localPath(selectedFolder))
    }

    FileDialog {
        id: fileDialog
        title: "Abrir jogo"
        nameFilters: ["Jogos BREW (*.mod *.mif *.zip)", "Todos os arquivos (*)"]
        currentFolder: window.romsFolder.length > 0 ? window.fileUrl(window.romsFolder) : ""
        onAccepted: window.openPath(window.localPath(selectedFile))
    }

    FolderDialog {
        id: gameFolderDialog
        title: "Abrir pasta de um jogo"
        currentFolder: window.romsFolder.length > 0 ? window.fileUrl(window.romsFolder) : ""
        onAccepted: window.openPath(window.localPath(selectedFolder))
    }

    KeysPopup {
        id: keysPopup
        onClosed: window.playFocus()
    }

    Pane {
        id: page
        anchors.fill: parent
        padding: 0
        background: Rectangle { color: Theme.bg }

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            UpdateBanner {
                Layout.fillWidth: true
                visible: !window.updateDismissed && !window.fullScreen
                         && (window.updateState.busy || window.updateState.available
                             || window.updateState.error)
                info: window.updateState
                onInstall: updater.install()
                onDismiss: window.updateDismissed = true
            }

            // The top bar.
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: Theme.barHeight
                visible: !window.fullScreen
                color: Theme.panel

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    spacing: Theme.gap

                    Image {
                        source: "../icons/brewx-64.png"
                        Layout.preferredWidth: 26
                        Layout.preferredHeight: 26
                        mipmap: true
                    }
                    Label {
                        Layout.rightMargin: 12
                        textFormat: Text.StyledText
                        text: "brew<font color='" + Theme.accent + "'>x</font>"
                        font.bold: true
                        font.pointSize: 14
                    }
                    BarButton {
                        text: "Biblioteca"
                        checkable: true
                        checked: settings.showLibrary
                        shortcut: "Ctrl+B"
                        tip: "Mostra ou esconde a lista de jogos"
                        onToggled: settings.showLibrary = checked
                    }

                    Item { Layout.fillWidth: true }

                    BarButton {
                        id: openButton
                        text: "Abrir  \u25be"
                        highlighted: true
                        tip: "Abre um jogo fora da biblioteca"
                        onClicked: openMenu.open()

                        Menu {
                            id: openMenu
                            y: openButton.height + 4
                            onClosed: window.playFocus()
                            MenuItem { text: "Arquivo\u2026  (Ctrl+O)"; onTriggered: fileDialog.open() }
                            MenuItem { text: "Pasta de um jogo\u2026"; onTriggered: gameFolderDialog.open() }
                            MenuSeparator {}
                            MenuItem { text: "Pasta de ROMs\u2026"; onTriggered: romsDialog.open() }
                        }
                    }
                    BarButton {
                        text: "Teclas"
                        shortcut: "Ctrl+K"
                        tip: "Como o teclado vira o teclado do aparelho"
                        onClicked: keysPopup.open()
                    }
                    BarButton {
                        text: "Detalhes"
                        checkable: true
                        checked: settings.showDetails
                        shortcut: "Ctrl+I"
                        tip: "Configuração, detecção e log"
                        onToggled: settings.showDetails = checked
                    }
                }

                Rectangle {
                    anchors.bottom: parent.bottom
                    width: parent.width
                    height: 1
                    color: Theme.line
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                LibraryPanel {
                    id: library
                    Layout.preferredWidth: 270
                    Layout.fillHeight: true
                    visible: settings.showLibrary && !window.fullScreen
                    current: window.currentPath
                    folder: window.romsFolder
                    onGameChosen: (path) => window.openPath(path)
                    onChooseFolder: romsDialog.open()
                    onRescan: window.scanRoms()
                    onDone: window.playFocus()
                }
                Rectangle {
                    Layout.fillHeight: true
                    Layout.preferredWidth: 1
                    color: Theme.line
                    visible: library.visible
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 0

                    // The stage: the game, or what to do when there is none.
                    Rectangle {
                        id: stage
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        gradient: Gradient {
                            GradientStop { position: 0; color: "#0b0907" }
                            GradientStop { position: 1; color: "#000000" }
                        }

                        GameScreen {
                            id: screen
                            anchors.fill: parent
                            anchors.margins: window.fullScreen ? 0 : 16
                            focus: true
                            Keys.onPressed: (event) => {
                                if (!event.isAutoRepeat && screen.keyEvent(event.key, true))
                                    event.accepted = true
                            }
                            Keys.onReleased: (event) => {
                                if (!event.isAutoRepeat && screen.keyEvent(event.key, false))
                                    event.accepted = true
                            }
                            TapHandler { onTapped: window.playFocus() }
                        }

                        // Nothing open yet.
                        ColumnLayout {
                            anchors.centerIn: parent
                            width: Math.min(parent.width - 48, 420)
                            visible: !window.hasGame && screen.problem.length === 0
                            spacing: 10

                            Image {
                                Layout.alignment: Qt.AlignHCenter
                                Layout.preferredWidth: 112
                                Layout.preferredHeight: 112
                                Layout.bottomMargin: 8
                                source: "../icons/brewx-256.png"
                                mipmap: true
                                opacity: 0.9
                            }
                            Label {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                text: "Escolha um jogo para começar"
                                font.pointSize: 14
                                font.bold: true
                            }
                            Label {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                wrapMode: Text.WordWrap
                                color: Theme.muted
                                text: library.games.length > 0
                                      ? "Clique em um título da biblioteca, ou arraste um .mod, "
                                        + ".mif, .zip ou uma pasta para esta janela."
                                      : "Escolha a pasta onde ficam seus jogos, ou arraste um "
                                        + ".mod, .mif, .zip ou uma pasta para esta janela."
                            }
                            RowLayout {
                                Layout.alignment: Qt.AlignHCenter
                                Layout.topMargin: 6
                                spacing: Theme.gap
                                BarButton {
                                    visible: window.romsFolder.length === 0
                                    highlighted: true
                                    text: "Escolher pasta de ROMs\u2026"
                                    onClicked: romsDialog.open()
                                }
                                BarButton {
                                    highlighted: window.romsFolder.length > 0
                                    text: "Abrir arquivo\u2026"
                                    onClicked: fileDialog.open()
                                }
                            }
                        }

                        // The package did not open.
                        Rectangle {
                            anchors.centerIn: parent
                            width: Math.min(parent.width - 48, 480)
                            height: failed.implicitHeight + 32
                            visible: !window.hasGame && screen.problem.length > 0
                            radius: 10
                            color: Theme.dangerDim
                            border.color: Theme.danger

                            ColumnLayout {
                                id: failed
                                anchors.fill: parent
                                anchors.margins: 16
                                spacing: 8
                                Label {
                                    text: "Não foi possível abrir o jogo"
                                    font.bold: true
                                    font.pointSize: 11
                                }
                                Label {
                                    Layout.fillWidth: true
                                    wrapMode: Text.WrapAnywhere
                                    text: screen.problem
                                    color: Theme.text
                                }
                                Label {
                                    Layout.fillWidth: true
                                    elide: Text.ElideMiddle
                                    text: window.currentPath
                                    color: Theme.muted
                                    font.pointSize: 8
                                }
                                RowLayout {
                                    Layout.alignment: Qt.AlignRight
                                    BarButton {
                                        text: "Ver detalhes"
                                        visible: !settings.showDetails
                                        onClicked: settings.showDetails = true
                                    }
                                    BarButton {
                                        text: "Tentar de novo"
                                        highlighted: true
                                        onClicked: window.restart()
                                    }
                                }
                            }
                        }

                        // Paused: the frame stays, dimmed.
                        Rectangle {
                            anchors.fill: parent
                            visible: window.paused && screen.running
                            color: "#b0000000"
                            ColumnLayout {
                                anchors.centerIn: parent
                                spacing: 6
                                Label {
                                    Layout.alignment: Qt.AlignHCenter
                                    text: "Pausado"
                                    font.pointSize: 20
                                    font.bold: true
                                }
                                Label {
                                    Layout.alignment: Qt.AlignHCenter
                                    text: "Clique ou Ctrl+P para continuar"
                                    color: Theme.muted
                                }
                            }
                            TapHandler {
                                onTapped: {
                                    window.paused = false
                                    window.playFocus()
                                }
                            }
                        }

                        // The game halted: its last frame stays visible above this.
                        Rectangle {
                            anchors.horizontalCenter: parent.horizontalCenter
                            anchors.bottom: parent.bottom
                            anchors.bottomMargin: 24
                            width: Math.min(parent.width - 48, 560)
                            height: halted.implicitHeight + 24
                            visible: window.hasGame && !screen.running && screen.problem.length > 0
                            radius: 10
                            color: Theme.dangerDim
                            border.color: Theme.danger

                            RowLayout {
                                id: halted
                                anchors.fill: parent
                                anchors.margins: 12
                                spacing: 12
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 2
                                    Label { text: "O jogo parou"; font.bold: true }
                                    Label {
                                        Layout.fillWidth: true
                                        wrapMode: Text.WrapAnywhere
                                        maximumLineCount: 3
                                        elide: Text.ElideRight
                                        text: screen.problem
                                        color: Theme.muted
                                        font.pointSize: 8
                                    }
                                }
                                BarButton {
                                    text: "Reiniciar"
                                    highlighted: true
                                    onClicked: window.restart()
                                }
                            }
                        }

                        // Something is being dragged over the window.
                        Rectangle {
                            anchors.fill: parent
                            anchors.margins: 12
                            visible: dropArea.containsDrag
                            radius: 12
                            color: "#cc0d0b09"
                            border.width: 2
                            border.color: Theme.accent
                            Label {
                                anchors.centerIn: parent
                                text: "Solte para abrir"
                                font.pointSize: 16
                                font.bold: true
                                color: Theme.accentLight
                            }
                        }
                    }

                    // The open game: what it is and what can be done with it.
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.preferredHeight: Theme.barHeight
                        visible: window.hasGame && !window.fullScreen
                        color: Theme.panel

                        Rectangle { width: parent.width; height: 1; color: Theme.line }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 12
                            anchors.rightMargin: 8
                            spacing: Theme.gap

                            Image {
                                Layout.preferredWidth: 24
                                Layout.preferredHeight: 24
                                visible: status === Image.Ready
                                source: window.iconFor(window.currentPath)
                                fillMode: Image.PreserveAspectFit
                                smooth: false
                            }
                            Label {
                                Layout.maximumWidth: 260
                                text: screen.game
                                elide: Text.ElideRight
                                font.bold: true
                            }
                            Chip { text: "BREW " + screen.brew }
                            Chip { text: screen.resolution }
                            Chip {
                                text: !screen.running ? "Parado"
                                    : window.paused ? "Pausado" : "Rodando"
                                dot: !screen.running ? Theme.danger
                                   : window.paused ? Theme.accentLight : Theme.ok
                            }
                            Chip {
                                visible: screen.logging
                                text: "Gravando log"
                                dot: Theme.danger
                            }

                            Item { Layout.fillWidth: true }

                            BarButton {
                                text: window.paused ? "Continuar" : "Pausar"
                                enabled: screen.running
                                shortcut: "Ctrl+P"
                                tip: window.paused ? "Continua o jogo" : "Congela o jogo"
                                onClicked: window.paused = !window.paused
                            }
                            BarButton {
                                text: "Reiniciar"
                                shortcut: "Ctrl+R"
                                tip: "Abre o jogo de novo"
                                onClicked: window.restart()
                            }
                            BarButton {
                                text: "Tela cheia"
                                shortcut: "F11"
                                tip: "Só o jogo, na tela inteira"
                                onClicked: window.toggleFullScreen()
                            }
                        }
                    }
                }

                Rectangle {
                    Layout.fillHeight: true
                    Layout.preferredWidth: 1
                    color: Theme.line
                    visible: details.visible
                }
                DetailsPanel {
                    id: details
                    Layout.preferredWidth: 330
                    Layout.fillHeight: true
                    visible: settings.showDetails && !window.fullScreen
                    versionModel: inspector.versionOptions()
                    resolutionModel: inspector.resolutionOptions()
                    report: window.report
                    hasPackage: window.currentPath.length > 0
                    running: screen.running
                    logging: screen.logging
                    logMessage: window.logMessage
                    onSettingsChanged: window.inspect()
                    onRestartRequested: window.restart()
                    onLogToggled: window.toggleLog()
                    onDone: window.playFocus()
                }
            }

            // The status bar.
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 28
                visible: !window.fullScreen
                color: Theme.panel

                Rectangle { width: parent.width; height: 1; color: Theme.line }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 6
                    spacing: Theme.gap

                    Label {
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                        font.pointSize: 8
                        color: screen.logging ? Theme.accentLight : Theme.faint
                        text: screen.logging
                              ? "\u25cf Gravando log em " + screen.logPath
                              : window.hasGame
                                ? "Setas, Enter = OK, Backspace = voltar, F1/F2 = soft keys, "
                                  + "0\u20139 * #  \u00b7  Ctrl+K mostra todas as teclas"
                                : "Arraste um jogo para a janela  \u00b7  Ctrl+K mostra as teclas"
                    }
                    Label {
                        visible: window.updateState.build.length > 0
                        color: Theme.faint
                        font.pointSize: 8
                        text: "build " + window.updateState.build
                    }
                    BarButton {
                        text: "Verificar atualizações"
                        visible: updater.automatic()
                        font.pointSize: 8
                        topPadding: 2
                        bottomPadding: 2
                        onClicked: {
                            window.updateDismissed = false
                            updater.check()
                        }
                    }
                }
            }
        }
    }

    DropArea {
        id: dropArea
        anchors.fill: parent
        onDropped: (drop) => {
            if (drop.hasUrls)
                window.openPath(window.localPath(drop.urls[0]))
        }
    }
}
