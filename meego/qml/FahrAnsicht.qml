import QtQuick 1.1
import "karte.js" as K
import "nav.js" as N

// The view while under way, laid out like Nokia Drive on the N9: turn bar,
// map in the direction of travel with the position below the middle, street
// strip, and speed and distance at the bottom (left in landscape).
Item {
    id: ansicht

    property variant fort: null          // N.fortschritt(...)
    property variant schritt: null       // the step ahead
    property variant schrittJetzt: null  // the step we are on (street name)
    property string art: "rad"
    property bool neuBerechnung: false
    property bool angekommen: false
    property string zielName: ""
    property bool gps: false
    property real lat: 0
    property real lon: 0
    property real richtung: -1           // from the movement, degrees
    property real tempo: 0               // m/s
    property bool dreiD: true
    property string kachelBasis: ""
    property string ebene: "osm"
    property string drive: ""            // folder of Drive's pictures or ""

    signal menue()
    signal karteAngetippt()
    signal wiederholen()

    property bool quer: width > height
    property bool aufRoute: !!fort && fort.abweichung < (art === "auto" ? 30 : 20)

    // ------------------------------------------------------ zoom by speed
    // separate limits for getting faster and slower, or it would flicker
    property int stufe: 0
    property variant grenzen: art === "auto" ? [15, 35, 60, 85, 115] : (art === "rad" ? [12, 25] : [9])
    property variant zooms: art === "auto" ? [18, 17, 17, 16, 15, 14] : (art === "rad" ? [18, 17, 16] : [18, 17])
    onTempoChanged: {
        var v = tempo * 3.6, s = Math.min(stufe, zooms.length - 1)
        while (s < grenzen.length && v > grenzen[s]) ++s
        while (s > 0 && v < grenzen[s - 1] * 0.75) --s
        stufe = s
    }
    onArtChanged: stufe = 0
    onStufeChanged: folgen(true)

    // ------------------------------------------------ following the position
    property real kurs: 0
    property real gezeichnetBei: -1e9
    Behavior on kurs { RotationAnimation { duration: 700; direction: RotationAnimation.Shortest } }

    // On the route the picture glides from one position to the next along
    // the line; away from it, it jumps with the positions.
    property real weg: 0
    NumberAnimation { id: gleiten; target: ansicht; property: "weg"; duration: 1050 }
    onWegChanged: if (visible && aufRoute) zeigen(N.punktBei(weg), N.kursBei(weg))

    onFortChanged: folgen(false)
    onLatChanged: if (!fort) folgen(false)
    onVisibleChanged: if (visible) { gezeichnetBei = -1e9; folgen(true) } else gleiten.stop()
    onWidthChanged: folgen(true)

    function folgen(neu) {
        if (!visible || (lat === 0 && lon === 0)) return
        var z = zooms[Math.min(stufe, zooms.length - 1)]
        if (!aufRoute) {
            gleiten.stop()
            if (neu || karte.zoom !== z) karte.zentrieren(lat, lon, z)
            zeigen([lat, lon], richtung)
        } else {
            if (neu || karte.zoom !== z) karte.zentrieren(fort.punkt[0], fort.punkt[1], z)
            gleiten.stop()
            if (neu || Math.abs(fort.entlang - weg) > 80) {
                weg = fort.entlang
                zeigen(fort.punkt, fort.kurs)
            } else {
                gleiten.to = fort.entlang
                gleiten.start()
            }
        }
        if (fort && Math.abs(fort.entlang - gezeichnetBei) > 400) linieZeichnen()
    }
    function zeigen(p, k) {
        karte.schieben(p[0], p[1])
        // a new target restarts the turning: only for a visible change
        if (k >= 0 && Math.abs(((k - zielKurs + 540) % 360) - 180) > 3) { zielKurs = k; kurs = k }
    }
    property real zielKurs: -1000
    function linieZeichnen() {
        gezeichnetBei = fort ? fort.entlang : -1e9
        var p = fort ? N.ausschnitt(fort.entlang, 600, art === "auto" ? 5000 : 2200, 130) : []
        karte.linien = p.length > 1 ? [{ farbe: "#5784BB", breite: 16, punkte: p }] : []
    }
    function neueRoute() { gezeichnetBei = -1e9; folgen(true) }

    // ---------------------------------------------------------------- map
    Item {
        id: kartenFeld
        clip: true
        anchors {
            top: parent.top; topMargin: ansicht.quer ? 60 : 110
            left: parent.left; leftMargin: ansicht.quer ? 210 : 0
            right: parent.right
            bottom: parent.bottom; bottomMargin: ansicht.quer ? 0 : 130
        }
        property real px: width / 2
        property real py: height * 2 / 3
        property real neigung: ansicht.dreiD ? 38 : 0
        // how far one sees up to the upper edge, and half the width there
        property real tief: blickweite(py, neigung)
        function blickweite(y, grad) {
            var w = grad * Math.PI / 180, si = Math.sin(w), co = Math.cos(w)
            return y / Math.max(0.2, co - y * si / 1024)
        }
        property real breit: (width / 2) * (1 + tief * Math.sin(neigung * Math.PI / 180) / 1024)
        property int seite: 2 * Math.ceil(Math.sqrt(tief * tief + breit * breit))

        Rectangle { anchors.fill: parent; color: "#e8e6e1" }
        Karte {
            id: karte
            eingebettet: true
            width: kartenFeld.seite
            height: kartenFeld.seite
            x: kartenFeld.px - width / 2
            y: kartenFeld.py - height / 2
            kachelBasis: ansicht.visible ? ansicht.kachelBasis : ""
            ebene: ansicht.ebene
            sparsam: true        // labels twice as large, a quarter of the tiles
            transform: [
                Rotation { origin.x: karte.width / 2; origin.y: karte.height / 2; angle: -ansicht.kurs },
                Rotation {
                    origin.x: karte.width / 2; origin.y: karte.height / 2
                    axis { x: 1; y: 0; z: 0 }
                    angle: kartenFeld.neigung
                }
            ]
        }

        // own position: always in the same place, pointing up
        Item {
            x: kartenFeld.px; y: kartenFeld.py
            Image {
                x: -width / 2; y: -height / 2
                source: "pfeile/position.png"
                opacity: ansicht.gps ? 1 : 0.5
                smooth: true
            }
        }
        MouseArea { anchors.fill: parent; onClicked: ansicht.karteAngetippt() }

        // street strip; red without GPS
        Rectangle {
            id: streifen
            x: -1; width: parent.width + 2; height: 52
            anchors { bottom: parent.bottom; bottomMargin: -2 }
            color: ansicht.gps ? "#b3ffffff" : "#cc9b0311"
            border { width: 2; color: "#c4c4c4" }
            Text {
                anchors { left: parent.left; leftMargin: 12; right: rechts.left; rightMargin: 10; verticalCenter: parent.verticalCenter }
                text: !ansicht.gps ? "GPS wird gesucht …"
                      : (ansicht.schrittJetzt && ansicht.schrittJetzt.strasse ? ansicht.schrittJetzt.strasse
                         : (ansicht.fort ? "Ankunft " + K.uhr(ansicht.fort.restZeit) : ""))
                color: ansicht.gps ? "#333333" : "white"
                font.pixelSize: 30; elide: Text.ElideRight
            }
            Text {
                id: rechts
                anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter }
                visible: ansicht.gps && !!ansicht.fort
                text: {
                    if (!ansicht.fort) return ""
                    var h = ansicht.fort.restAuf
                    var t = h !== null && h !== undefined ? "↑ " + h + " m" : ""
                    if (ansicht.schrittJetzt && ansicht.schrittJetzt.strasse)
                        t += (t ? "  ·  " : "") + "an " + K.uhr(ansicht.fort.restZeit)
                    return t
                }
                color: "#333333"; font.pixelSize: 24
            }
        }
        Text {
            anchors { left: parent.left; bottom: streifen.top; margins: 3 }
            text: ansicht.ebene === "topo" ? "© OpenStreetMap-Mitwirkende, SRTM | © OpenTopoMap (CC-BY-SA)" : "© OpenStreetMap-Mitwirkende"
            color: "#555555"; font.pixelSize: 12
        }
    }

    // ----------------------------------------------------------- turn bar
    Item {
        id: leiste
        width: parent.width
        height: ansicht.quer ? 170 : 110
        property color grund: ansicht.gps ? "#114E86" : "#919191"
        property color schrift: ansicht.gps ? "#F5F5F5" : "#d7d7d7"
        property variant weg: teilen(ansicht.fort ? ansicht.fort.bis : -1)

        Rectangle {
            id: pfeilFeld
            width: ansicht.quer ? 210 : 130
            height: parent.height
            color: leiste.grund
            Item {
                width: 96; height: 96; clip: true
                anchors.horizontalCenter: parent.horizontalCenter
                y: ansicht.quer ? 12 : 7
                Image {
                    visible: !ansicht.neuBerechnung
                    source: (ansicht.drive !== "" ? ansicht.drive + "maneuverArrows/" : "pfeile/")
                            + (ansicht.angekommen ? 43 : N.bild(ansicht.schritt)) + ".png"
                    opacity: ansicht.gps ? 1 : 0.6
                    onStatusChanged: if (status === Image.Error && ansicht.drive !== "") source = "pfeile/" + N.bild(ansicht.schritt) + ".png"
                }
                Item {       // new route: dots going round
                    visible: ansicht.neuBerechnung
                    anchors.centerIn: parent
                    width: 72; height: 72
                    Repeater {
                        model: 8
                        Rectangle {
                            width: 14; height: 14; radius: 7; smooth: true
                            x: 29 + 29 * Math.sin(index * Math.PI / 4); y: 29 - 29 * Math.cos(index * Math.PI / 4)
                            color: "white"; opacity: 0.2 + index * 0.1
                        }
                    }
                    NumberAnimation on rotation { running: ansicht.neuBerechnung && ansicht.visible; from: 0; to: 360; duration: 1000; loops: Animation.Infinite }
                }
            }
            Row {
                visible: ansicht.quer
                anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 2 }
                spacing: 6
                Text { id: wegQuer; text: leiste.weg[0]; color: leiste.schrift; font.pixelSize: 40 }
                Text { text: leiste.weg[1]; color: leiste.schrift; font.pixelSize: 24; anchors.baseline: wegQuer.baseline }
            }
        }
        Rectangle {
            anchors { left: pfeilFeld.right; right: parent.right; top: parent.top }
            height: ansicht.quer ? 60 : parent.height
            color: leiste.grund
            Text {
                y: ansicht.quer ? 5 : 8
                width: parent.width - 12
                horizontalAlignment: ansicht.quer ? Text.AlignHCenter : Text.AlignLeft
                elide: Text.ElideRight
                color: leiste.schrift
                font.pixelSize: ansicht.quer ? 38 : 34
                text: ansicht.angekommen ? "Ziel erreicht"
                      : (ansicht.neuBerechnung ? "Neue Route …"
                         : (ansicht.schritt ? (ansicht.schritt.art === "ziel" ? (ansicht.zielName || "Ziel")
                                               : (ansicht.schritt.strasse || ansicht.kurz(ansicht.schritt.text))) : ""))
            }
            Row {
                visible: !ansicht.quer && !ansicht.angekommen
                y: 46
                spacing: 8
                Text { id: wegHoch; text: leiste.weg[0]; color: leiste.schrift; font.pixelSize: 54 }
                Text { text: leiste.weg[1]; color: leiste.schrift; font.pixelSize: 28; anchors.baseline: wegHoch.baseline }
            }
        }
        MouseArea {
            width: parent.width; height: ansicht.quer ? 60 : parent.height
            onClicked: ansicht.wiederholen()
        }
        MouseArea { width: pfeilFeld.width; height: parent.height; onClicked: ansicht.wiederholen() }
    }

    // without a street name: the instruction, short enough for one line
    function kurz(t) {
        return t.replace(/ abbiegen$/, "").replace(/^Im Kreisverkehr die (\d+)\. Ausfahrt nehmen$/, "$1. Ausfahrt")
    }

    // number and unit apart, rounded the way one reads it on the move
    function teilen(m) {
        if (m < 0) return ["–", "m"]
        if (m < 20) return ["" + Math.round(m), "m"]
        if (m < 1000) return ["" + (m < 300 ? Math.round(m / 10) * 10 : Math.round(m / 50) * 50), "m"]
        return [(m < 20000 ? (m / 1000).toFixed(1).replace(".", ",") : "" + Math.round(m / 1000)), "km"]
    }

    // ---------------------------------------------------------- dashboard
    Item {
        id: tafel
        anchors { left: parent.left; bottom: parent.bottom }
        width: ansicht.quer ? 210 : parent.width
        height: ansicht.quer ? parent.height - 170 : 130
        clip: true
        Rectangle { anchors.fill: parent; gradient: Gradient {
            GradientStop { position: 0; color: "#3a3a3a" } GradientStop { position: 1; color: "#1e1e1e" } } }
        Image {
            visible: ansicht.drive !== "" && !ansicht.quer
            width: parent.width; height: parent.height
            source: visible ? ansicht.drive + "assistancePortraitBG.png" : ""
        }
        Feld {
            id: strecke
            quer: ansicht.quer
            x: 0
            y: ansicht.quer ? tempoFeld.height : 0
            width: ansicht.quer ? parent.width : parent.width * 0.32
            height: ansicht.quer ? parent.height * 0.37 : parent.height
            property variant w: ansicht.teilen(ansicht.fort ? ansicht.fort.rest : -1)
            wert: w[0]; einheit: w[1]
        }
        Feld {
            id: tempoFeld
            quer: ansicht.quer
            x: ansicht.quer ? 0 : strecke.width
            y: 0
            width: ansicht.quer ? parent.width : parent.width * 0.45
            height: ansicht.quer ? parent.height * 0.37 : parent.height
            wert: "" + Math.round(Math.max(0, ansicht.tempo) * 3.6); einheit: "km/h"
        }
        Item {
            id: menueFeld
            x: ansicht.quer ? 0 : strecke.width + tempoFeld.width
            y: ansicht.quer ? strecke.y + strecke.height : 0
            width: parent.width - x
            height: parent.height - y
            Rectangle { anchors.fill: parent; color: "#114E86"; visible: menueMaus.pressed }
            Column {
                anchors.centerIn: parent
                spacing: 7
                Repeater { model: 3; Rectangle { width: 40; height: 7; radius: 2; color: "#F5F5F5" } }
            }
            MouseArea { id: menueMaus; anchors.fill: parent; onClicked: ansicht.menue() }
        }
        // the lines between the three fields
        Rectangle { visible: !ansicht.quer; x: strecke.width; width: 1; height: parent.height; color: "#111111" }
        Rectangle { visible: !ansicht.quer; x: strecke.width + 1; width: 1; height: parent.height; color: "#4a4a4a" }
        Rectangle { visible: !ansicht.quer; x: menueFeld.x; width: 1; height: parent.height; color: "#111111" }
        Rectangle { visible: !ansicht.quer; x: menueFeld.x + 1; width: 1; height: parent.height; color: "#4a4a4a" }
        Rectangle { visible: ansicht.quer; y: strecke.y; height: 1; width: parent.width; color: "#4a4a4a" }
        Rectangle { visible: ansicht.quer; y: menueFeld.y; height: 1; width: parent.width; color: "#4a4a4a" }
    }
}
