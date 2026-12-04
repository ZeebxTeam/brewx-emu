import QtCore
import QtQuick
// Fusion, not the platform style: the native Windows and macOS styles ignore the palette.
import QtQuick.Controls.Fusion
import QtQuick.Dialogs
import QtQuick.Layouts
import brewx

// Two screens in one window, as in zeebx-emu: the library, and the game on its own once one is
// chosen. Back to the library closes the game.
ApplicationWindow {
    id: window
    width: 1100
    height: 720
    minimumWidth: 720
    minimumHeight: 480
    visible: true
    title: window.playing && screen.game.length > 0 ? screen.game + " \u2014 brewx" : "brewx"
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

    // The game screen is in front. It stays there when a restart fails, so the error shows
    // where the game was.
    property bool playing: false
    // The package opened last: what "Reiniciar" opens again.
    property string currentPath: ""
    property bool paused: false
    property string logMessage: ""
    // Why the last game chosen in the library did not open.
    property string libraryMessage: ""
    // The selectors' indices (0 is automatic), shared by the details beside the game and the
    // library's details dialog.
    property int versionIndex: 0
    property int resolutionIndex: 0
    readonly property var versionOptions: inspector.versionOptions()
    readonly property var resolutionOptions: inspector.resolutionOptions()

    readonly property alias screen: gameView.screen
    readonly property bool fullScreen: window.visibility === Window.FullScreen
    // What leaving full screen goes back to: a maximized window stays maximized.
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
        // 0 grid, 1 list.
        property int libraryView: 0
        property bool showDetails: false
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
    property var games: []

    function scanRoms() {
        games = romsFolder.length > 0 ? JSON.parse(inspector.scan(romsFolder)) : []
    }

    function setRomsFolder(folder) {
        settings.romsFolder = folder
        scanRoms()
    }

    // The library's icon for what was opened: the `.mod` itself, or the folder it is in when
    // the game came from the command line or a drop.
    function iconFor(path) {
        const norm = p => p.replace(/\\/g, "/").replace(/\/$/, "").toLowerCase()
        const wanted = norm(path)
        const entry = games.find(g => norm(g.path) === wanted
                                      || norm(g.path).startsWith(wanted + "/"))
        return entry ? entry.icon : ""
    }

    function openPath(path) {
        if (path.length === 0)
            return
        currentPath = path
        paused = false
        logMessage = ""
        libraryMessage = ""
        screen.open(path, versionIndex, resolutionIndex)
        if (screen.game.length > 0) {
            playing = true
        } else if (!playing) {
            // From the library, a package that does not open does not leave it.
            libraryMessage = "Não foi possível abrir " + path + ": " + screen.problem
            screen.close()
        }
        focusCurrent()
    }

    function restart() {
        openPath(currentPath)
    }

    function closeGame() {
        if (!playing)
            return
        screen.close()
        paused = false
        playing = false
        if (fullScreen)
            window.visibility = restoreVisibility
        focusCurrent()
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
        focusCurrent()
    }

    // The keyboard goes to the game while playing, to the games' grid or list otherwise.
    function focusCurrent() {
        if (playing)
            gameView.takeFocus()
        else
            library.focusView()
    }

    Component.onCompleted: {
        scanRoms()
        if (initialPath.length > 0)
            openPath(initialPath)
        else
            focusCurrent()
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
        running: window.playing && screen.running && !window.paused
        onTriggered: screen.tick()
    }

    Shortcut { sequences: [StandardKey.Open]; onActivated: fileDialog.open() }
    Shortcut {
        sequences: [StandardKey.Find]
        enabled: !window.playing
        onActivated: library.focusSearch()
    }
    Shortcut {
        sequences: ["Ctrl+W"]
        enabled: window.playing
        onActivated: window.closeGame()
    }
    Shortcut {
        sequence: "Ctrl+P"
        enabled: window.playing && screen.running
        onActivated: window.paused = !window.paused
    }
    Shortcut {
        sequence: "Ctrl+R"
        enabled: window.playing
        onActivated: window.restart()
    }
    Shortcut { sequence: "F11"; onActivated: window.toggleFullScreen() }
    Shortcut {
        sequence: "Ctrl+L"
        enabled: window.playing && (screen.running || screen.logging)
        onActivated: window.toggleLog()
    }
    Shortcut {
        sequence: "Ctrl+I"
        enabled: window.playing
        onActivated: settings.showDetails = !settings.showDetails
    }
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
        onClosed: window.focusCurrent()
    }

    DetailsDialog {
        id: detailsDialog
        onPlay: (path) => window.openPath(path)
        onClosed: window.focusCurrent()

        DetailsPanel {
            anchors.fill: parent
            versionModel: window.versionOptions
            resolutionModel: window.resolutionOptions
            versionIndex: window.versionIndex
            resolutionIndex: window.resolutionIndex
            report: detailsDialog.visible
                    ? inspector.inspect(detailsDialog.path, window.versionIndex, window.resolutionIndex)
                    : ""
            onVersionPicked: (index) => window.versionIndex = index
            onResolutionPicked: (index) => window.resolutionIndex = index
        }
    }

    Pane {
        id: page
        anchors.fill: parent
        padding: 0
        background: Rectangle { color: Theme.bg }

        LibraryView {
            id: library
            anchors.fill: parent
            visible: !window.playing
            games: window.games
            folder: window.romsFolder
            viewMode: settings.libraryView
            message: window.libraryMessage
            updateState: window.updateState
            updateDismissed: window.updateDismissed
            canUpdate: updater.automatic()
            onPlay: (path) => window.openPath(path)
            onDetails: (path, title) => {
                detailsDialog.path = path
                detailsDialog.title = title
                detailsDialog.open()
            }
            onChooseFolder: romsDialog.open()
            onOpenFile: fileDialog.open()
            onOpenGameFolder: gameFolderDialog.open()
            onRescan: window.scanRoms()
            onViewModeChosen: (mode) => {
                settings.libraryView = mode
                library.focusView()
            }
            onDismissMessage: window.libraryMessage = ""
            onInstall: updater.install()
            onDismissUpdate: window.updateDismissed = true
            onCheckUpdates: {
                window.updateDismissed = false
                updater.check()
            }
        }

        GameView {
            id: gameView
            anchors.fill: parent
            visible: window.playing
            icon: window.iconFor(window.currentPath)
            paused: window.paused
            fullScreen: window.fullScreen
            showSide: settings.showDetails
            onBack: window.closeGame()
            onRestart: window.restart()
            onTogglePause: {
                window.paused = !window.paused
                gameView.takeFocus()
            }
            onToggleFullScreen: window.toggleFullScreen()
            onToggleSide: {
                settings.showDetails = !settings.showDetails
                gameView.takeFocus()
            }
            onShowKeys: keysPopup.open()

            DetailsPanel {
                id: details
                anchors.fill: parent
                inGame: true
                versionModel: window.versionOptions
                resolutionModel: window.resolutionOptions
                versionIndex: window.versionIndex
                resolutionIndex: window.resolutionIndex
                report: window.currentPath.length > 0
                        ? inspector.inspect(window.currentPath, window.versionIndex, window.resolutionIndex)
                        : ""
                running: screen.running
                logging: screen.logging
                logMessage: window.logMessage
                onVersionPicked: (index) => window.versionIndex = index
                onResolutionPicked: (index) => window.resolutionIndex = index
                onRestartRequested: window.restart()
                onLogToggled: window.toggleLog()
                onDone: gameView.takeFocus()
            }
        }

        // Something is being dragged over the window: dropping it plays it, from either screen.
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
                text: "Solte para jogar"
                font.pointSize: 16
                font.bold: true
                color: Theme.accentLight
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
