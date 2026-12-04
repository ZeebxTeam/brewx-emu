import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Layouts
import brewx

// The handset keypad on the keyboard, and the emulator's own shortcuts.
Popup {
    id: popup

    modal: true
    dim: true
    anchors.centerIn: Overlay.overlay
    padding: 20
    width: 520

    background: Rectangle {
        radius: 10
        color: Theme.panel
        border.color: Theme.line
    }

    component KeyCap: Rectangle {
        property alias text: capLabel.text
        implicitWidth: Math.max(28, capLabel.implicitWidth + 14)
        implicitHeight: 24
        radius: 4
        color: Theme.panel3
        border.color: Theme.line
        Label {
            id: capLabel
            anchors.centerIn: parent
            font.family: Theme.mono
            font.pointSize: 8
        }
    }

    component Entry: RowLayout {
        property var keys: []
        property string action: ""
        spacing: 4
        Layout.fillWidth: true
        Repeater {
            model: parent.keys
            KeyCap { required property string modelData; text: modelData }
        }
        Label {
            Layout.fillWidth: true
            Layout.leftMargin: 8
            text: parent.action
            color: Theme.muted
            elide: Text.ElideRight
        }
    }

    contentItem: ColumnLayout {
        spacing: 14

        Label {
            text: "Teclas"
            font.bold: true
            font.pointSize: 13
        }

        GridLayout {
            Layout.fillWidth: true
            columns: 2
            columnSpacing: 24
            rowSpacing: 8

            Label { text: "Aparelho"; color: Theme.accentLight; font.bold: true; Layout.columnSpan: 2 }
            Entry { keys: ["↑", "↓", "←", "→"]; action: "Direcional" }
            Entry { keys: ["Enter", "Espaço"]; action: "OK (select)" }
            Entry { keys: ["Backspace", "Esc"]; action: "Voltar (clear)" }
            Entry { keys: ["F1", "F2"]; action: "Soft keys" }
            Entry { keys: ["0…9", "*", "#"]; action: "Teclado numérico" }
            Item { Layout.fillWidth: true }

            Label {
                text: "Emulador"
                color: Theme.accentLight
                font.bold: true
                Layout.columnSpan: 2
                Layout.topMargin: 6
            }
            Entry { keys: ["Ctrl+O"]; action: "Abrir arquivo" }
            Entry { keys: ["Ctrl+P"]; action: "Pausar / continuar" }
            Entry { keys: ["Ctrl+R"]; action: "Reiniciar o jogo" }
            Entry { keys: ["F11"]; action: "Tela cheia" }
            Entry { keys: ["Ctrl+F"]; action: "Buscar na biblioteca" }
            Entry { keys: ["Ctrl+B"]; action: "Mostrar a biblioteca" }
            Entry { keys: ["Ctrl+I"]; action: "Mostrar os detalhes" }
            Entry { keys: ["Ctrl+L"]; action: "Gravar log" }
        }

        BarButton {
            Layout.alignment: Qt.AlignRight
            text: "Fechar"
            onClicked: popup.close()
        }
    }
}
