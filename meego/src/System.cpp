#include "System.h"

#include <QDBusConnection>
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

void System::vibrieren()
{
    QDBusMessage m = QDBusMessage::createMethodCall(
        "com.nokia.NonGraphicFeedback1", "/com/nokia/NonGraphicFeedback1",
        "com.nokia.NonGraphicFeedback1", "Play");
    m << QString::fromLatin1("warning_tacticon") << QVariantMap();
    QDBusConnection::systemBus().asyncCall(m);
}
