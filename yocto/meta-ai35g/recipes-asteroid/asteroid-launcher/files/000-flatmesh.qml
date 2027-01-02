import QtQuick
import Nemo.Configuration
import org.asteroid.controls 1.0

Item {
    anchors.fill: parent

    ConfigurationValue {
        id: ai35gAnimatedBackground
        key: "/org/asteroidos/settings/ai35g-animated-background"
        defaultValue: false
    }

    FlatMesh {
        anchors.fill: parent
        animated: ai35gAnimatedBackground.value
        outerColor: bgOuterColor
        centerColor: bgCenterColor
    }
}
