#include "System.h"

#include <QDBusConnection>
#include <QFile>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QVariantMap>
#ifndef OK_PC
#include <QSystemScreenSaver>
QTM_USE_NAMESPACE
#endif

System::System(QObject *parent) : QObject(parent), m_schoner(0) {}

System::~System()
{
    wachHalten(false);
}

void System::wachHalten(bool an)
{
#ifndef OK_PC
    // QSystemScreenSaver inhibits for as long as the object lives
    if (an && !m_schoner) {
        QSystemScreenSaver *s = new QSystemScreenSaver(this);
        s->setScreenSaverInhibit();
        m_schoner = s;
    } else if (!an && m_schoner) {
        delete m_schoner;
        m_schoner = 0;
    }
#else
    Q_UNUSED(an);
#endif
}

QString System::driveBilder() const
{
    QString d = QString::fromLocal8Bit(qgetenv("OSMKARTE_DRIVE"));
    if (d.isEmpty())
        d = QLatin1String("/usr/lib/drive-qml/resources");
    if (!QFile::exists(d + QLatin1String("/maneuverArrows/6.png")))
        return QString();
    return QLatin1String("file://") + d + QLatin1Char('/');
}

void System::vibrieren()
{
    QDBusMessage m = QDBusMessage::createMethodCall(
        "com.nokia.NonGraphicFeedback1", "/com/nokia/NonGraphicFeedback1",
        "com.nokia.NonGraphicFeedback1", "Play");
    m << QString::fromLatin1("warning_tacticon") << QVariantMap();
    QDBusConnection::systemBus().asyncCall(m);
}
