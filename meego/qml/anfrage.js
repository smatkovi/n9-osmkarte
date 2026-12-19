// Requests to osm-dienst with a callback per request (only main.qml loads this).
var rueck = {}

function frage(befehl, werte, rueckruf) {
    var id = Dienst.anfrage(befehl, JSON.stringify(werte || {}))
    if (rueckruf)
        rueck[id] = rueckruf
    return id
}

function antwort(id, ok, daten) {
    var r = rueck[id]
    if (!r)
        return
    delete rueck[id]
    var wert
    try { wert = JSON.parse(daten) } catch (e) { wert = "Unlesbare Antwort"; ok = false }
    r(ok, wert)
}
