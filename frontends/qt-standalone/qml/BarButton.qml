import QtQuick
import QtQuick.Controls.Fusion
import brewx

// The toolbar button. It never takes the keyboard focus: Space and Enter belong to the game.
Button {
    id: control

    property string tip: ""
    property string shortcut: ""
    // Drawn with a border: a button standing alone in a panel, not in a bar.
    property bool outlined: false

    focusPolicy: Qt.NoFocus
    hoverEnabled: true
    leftPadding: 12
    rightPadding: 12
    topPadding: 6
    bottomPadding: 6

    ToolTip.visible: hovered && tip.length > 0
    ToolTip.delay: 500
    ToolTip.text: shortcut.length > 0 ? tip + "   " + shortcut : tip

    contentItem: Label {
        text: control.text
        font: control.font
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        color: !control.enabled ? Theme.faint
             : control.highlighted ? Theme.ink
             : control.checked ? Theme.accentLight : Theme.text
    }

    background: Rectangle {
        implicitHeight: 30
        implicitWidth: 30
        radius: Theme.radius
        color: control.highlighted
               ? (control.down ? Theme.accent : control.hovered ? Theme.accentLight : Theme.accent)
               : control.down ? Theme.panel3
               : control.checked ? Theme.accentDim
               : control.hovered && control.enabled ? Theme.panel2 : "transparent"
        border.width: (control.checked || control.outlined) && !control.highlighted ? 1 : 0
        border.color: control.checked ? Theme.accent : Theme.line
    }
}
