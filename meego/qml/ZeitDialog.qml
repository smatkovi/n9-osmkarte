import QtQuick 1.1
import com.nokia.meego 1.0
import com.nokia.extras 1.1

// Leave or arrive at a time: today, or tomorrow when it has passed.
TimePickerDialog {
    id: uhrDialog
    property bool ankunft: false
    titleText: ankunft ? "Ankunft um" : "Abfahrt um"
    acceptButtonText: "OK"
    rejectButtonText: "Abbrechen"
    fields: DateTime.Hours | DateTime.Minutes
    function zeigen(an) {
        ankunft = an
        var d = seite.oevZeit > 0 ? new Date(seite.oevZeit * 1000) : new Date()
        hour = d.getHours(); minute = d.getMinutes()
        open()
    }
    onAccepted: {
        var d = new Date()
        d.setHours(hour); d.setMinutes(minute); d.setSeconds(0)
        if (d.getTime() < new Date().getTime() - 30 * 60000)
            d.setTime(d.getTime() + 86400000)
        seite.oevZeitSetzen(d.getTime() / 1000, ankunft)
    }
}
