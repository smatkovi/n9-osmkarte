#ifndef SYSTEM_H
#define SYSTEM_H

// Small phone services for QML ("System"): keep the screen on while
// navigating, a short buzz before a turn.
#include <QObject>
#include <QString>

class QObject;

class System : public QObject
{
    Q_OBJECT
public:
    explicit System(QObject *parent = 0);
    ~System();
    // true: the screen does not blank (navigation); false: normal again
    Q_INVOKABLE void wachHalten(bool an);
    // a short vibration through ngfd (event warning_tacticon)
    Q_INVOKABLE void vibrieren();
    // Nokia Drive's pictures on this phone as a file:// folder with a
    // trailing slash, empty without Drive. They are only read from there
    // and not part of this app.
    Q_INVOKABLE QString driveBilder() const;
private:
    QObject *m_schoner;
};

#endif
