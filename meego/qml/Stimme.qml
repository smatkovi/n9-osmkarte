import QtQuick 1.1
import QtMultimediaKit 1.1

// Plays the recorded sentences. In a file of its own, behind a Loader: the
// PC probe has no QtMultimediaKit.
Item {
    function sagen(datei) {
        ton.stop()
        ton.source = datei
        ton.play()
    }
    Audio { id: ton }
}
