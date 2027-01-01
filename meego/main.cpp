// OSM Karte for MeeGo Harmattan (Nokia N9/N950).
//
// The UI is QML 1 with the Harmattan components. Everything that goes to
// the network runs through osm-dienst (Rust, own OpenSSL: the device's
// Qt 4.7 cannot do TLS 1.2), the map tiles too (through 127.0.0.1). QML
// reaches it through the context property "Dienst" (src/Dienst.h), and
// phone services through "System" (src/System.h).
//
//   osmkarte              the app
//   osmkarte --gps-test   prints what the positioning delivers for 2 min

#include <QApplication>
#include <QDateTime>
#include <QDeclarativeContext>
#include <QDeclarativeEngine>
#include <QDeclarativeExpression>
#include <QDeclarativeItem>
#include <QDeclarativeView>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QInputContext>
#include <QPixmap>
#include <QInputContextFactory>
#include <QStringList>
#include <QTime>
#include <QTimer>
#include <QGeoPositionInfoSource>
#include <QMeeGoGraphicsSystemHelper>
#include <cstdio>

#include "src/Dienst.h"
#include "src/System.h"

QTM_USE_NAMESPACE

// Harmattan writes the session bus address here; a process started over
// ssh does not inherit it.
static void sitzungsBusSetzen()
{
    if (!qgetenv("DBUS_SESSION_BUS_ADDRESS").isEmpty())
        return;
    QFile f(QLatin1String("/tmp/session_bus_address.user"));
    if (!f.open(QIODevice::ReadOnly))
        return;
    const QStringList zeilen = QString::fromLatin1(f.readAll()).split(QLatin1Char('\n'));
    for (int i = 0; i < zeilen.size(); ++i) {
        const QString z = zeilen.at(i);
        const int p = z.indexOf(QLatin1String("DBUS_SESSION_BUS_ADDRESS="));
        if (p < 0)
            continue;
        QString wert = z.mid(p + 25).trimmed();
        if (wert.endsWith(QLatin1Char(';')))
            wert.chop(1);
        if (wert.length() > 1 && (wert.at(0) == QLatin1Char('"') || wert.at(0) == QLatin1Char('\''))
                && wert.at(wert.length() - 1) == wert.at(0))
            wert = wert.mid(1, wert.length() - 2);
        if (!wert.isEmpty())
            qputenv("DBUS_SESSION_BUS_ADDRESS", wert.toLatin1());
        return;
    }
}

// --gps-test: what does the positioning deliver? For finding out why
// there is no fix (credential, settings, receiver).
class GpsTest : public QObject
{
    Q_OBJECT
public:
    GpsTest() : m_quelle(QGeoPositionInfoSource::createDefaultSource(this)) {}
    bool starten()
    {
        if (!m_quelle) {
            std::printf("gps-test: no position source (QtLocation plugin missing?)\n");
            return false;
        }
        std::printf("gps-test: source %s, supported methods %d\n",
                    m_quelle->metaObject()->className(), int(m_quelle->supportedPositioningMethods()));
        QGeoPositionInfo l = m_quelle->lastKnownPosition();
        std::printf("gps-test: last known: %s\n", l.isValid()
                    ? qPrintable(QString("%1 %2 at %3").arg(l.coordinate().latitude(), 0, 'f', 5)
                                 .arg(l.coordinate().longitude(), 0, 'f', 5).arg(l.timestamp().toString(Qt::ISODate)))
                    : "none");
        connect(m_quelle, SIGNAL(positionUpdated(QGeoPositionInfo)), this, SLOT(position(QGeoPositionInfo)));
        connect(m_quelle, SIGNAL(updateTimeout()), this, SLOT(zeitAus()));
        m_quelle->setPreferredPositioningMethods(QGeoPositionInfoSource::AllPositioningMethods);
        m_quelle->setUpdateInterval(2000);
        m_quelle->startUpdates();
        std::printf("gps-test: started, waiting up to 120 s (the GPS icon should appear now)\n");
        std::fflush(stdout);
        return true;
    }
private slots:
    void position(const QGeoPositionInfo &i)
    {
        std::printf("gps-test: %s  %.5f %.5f  accuracy %s m\n",
                    qPrintable(QDateTime::currentDateTime().toString("hh:mm:ss")),
                    i.coordinate().latitude(), i.coordinate().longitude(),
                    i.hasAttribute(QGeoPositionInfo::HorizontalAccuracy)
                    ? qPrintable(QString::number(qRound(i.attribute(QGeoPositionInfo::HorizontalAccuracy)))) : "?");
        std::fflush(stdout);
    }
    void zeitAus()
    {
        std::printf("gps-test: %s  updateTimeout (no fix yet)\n",
                    qPrintable(QDateTime::currentDateTime().toString("hh:mm:ss")));
        std::fflush(stdout);
    }
private:
    QGeoPositionInfoSource *m_quelle;
};

// --probe STEPS...: drives the app from the command line, for tests on the
// phone:  wait:MS   js:EXPRESSION   shot:FILE.png   fps (since the last one)
class Probe : public QObject
{
    Q_OBJECT
public:
    Probe(QDeclarativeView *v, const QStringList &s) : m_v(v), m_s(s), m_bilder(0)
    {
        v->viewport()->installEventFilter(this);
        m_zeit.start();
        QTimer::singleShot(1500, this, SLOT(weiter()));
    }
    bool eventFilter(QObject *, QEvent *e)
    {
        if (e->type() == QEvent::Paint)
            ++m_bilder;
        return false;
    }
private slots:
    void weiter()
    {
        int warten = 30;
        if (m_s.isEmpty()) {
            qApp->quit();
            return;
        }
        const QString s = m_s.takeFirst();
        if (s.startsWith(QLatin1String("wait:"))) {
            warten = s.mid(5).toInt();
        } else if (s.startsWith(QLatin1String("js:"))) {
            QDeclarativeExpression x(QDeclarativeEngine::contextForObject(m_v->rootObject()), m_v->rootObject(), s.mid(3));
            const QVariant r = x.evaluate();
            std::printf("probe: %s => %s\n", qPrintable(s.mid(3, 60)),
                        qPrintable(x.hasError() ? x.error().toString() : r.toString()));
        } else if (s.startsWith(QLatin1String("shot:"))) {
            std::printf("probe: shot %d\n", int(QPixmap::grabWindow(m_v->winId()).save(s.mid(5))));
        } else if (s == QLatin1String("fps")) {
            std::printf("probe: %.1f frames/s\n", m_bilder * 1000.0 / qMax(1, m_zeit.elapsed()));
            m_bilder = 0;
            m_zeit.restart();
        }
        std::fflush(stdout);
        QTimer::singleShot(warten, this, SLOT(weiter()));
    }
private:
    QDeclarativeView *m_v;
    QStringList m_s;
    int m_bilder;
    QTime m_zeit;
};

int main(int argc, char *argv[])
{
    sitzungsBusSetzen();
    if (argc > 1 && QString::fromLatin1(argv[1]) == QLatin1String("--gps-test")) {
        QCoreApplication app(argc, argv);
        GpsTest t;
        if (!t.starten())
            return 1;
        QTimer::singleShot(120000, &app, SLOT(quit()));
        return app.exec();
    }

    QApplication app(argc, argv);
    // without it the virtual keyboard stays away when the N950's hardware
    // keyboard is closed: a bare QApplication picks no input context
    if (QInputContext *ic = QInputContextFactory::create(QLatin1String("MInputContext"), &app))
        app.setInputContext(ic);
    app.setApplicationName(QLatin1String("osmkarte"));
    app.setOrganizationName(QLatin1String("osmkarte"));

    // relative to the program: /opt/osmkarte/bin/osmkarte -> /opt/osmkarte
    const QString wurzel = QDir(QFileInfo(QCoreApplication::applicationFilePath())
                                .absolutePath() + QLatin1String("/..")).absolutePath();

    Dienst dienst(wurzel + QLatin1String("/bin/osm-dienst"));
    System system;

    QDeclarativeView view;
    // Drawing goes to the GPU (SGX530, OpenGL ES 2): Harmattan's Qt runs the
    // "meego" graphics system in the foreground. With GL, repainting the
    // whole view is cheaper than tracking dirty regions, and the view does
    // not need to save painter state between items.
    const QString gs = QMeeGoGraphicsSystemHelper::runningGraphicsSystemName();
    std::fprintf(stderr, "osmkarte: graphics system %s\n", qPrintable(gs));
    if (gs == QLatin1String("meego") || gs == QLatin1String("opengl"))
        view.setViewportUpdateMode(QGraphicsView::FullViewportUpdate);
    view.setOptimizationFlags(QGraphicsView::DontSavePainterState);
    view.setAttribute(Qt::WA_OpaquePaintEvent);
    view.setAttribute(Qt::WA_NoSystemBackground);
    view.viewport()->setAttribute(Qt::WA_OpaquePaintEvent);
    view.viewport()->setAttribute(Qt::WA_NoSystemBackground);
    view.engine()->rootContext()->setContextProperty(QLatin1String("Dienst"), &dienst);
    view.engine()->rootContext()->setContextProperty(QLatin1String("System"), &system);
    view.setResizeMode(QDeclarativeView::SizeRootObjectToView);
    view.setSource(QUrl::fromLocalFile(wurzel + QLatin1String("/qml/main.qml")));
    view.showFullScreen();
    const QStringList args = app.arguments();
    if (args.size() > 2 && args.at(1) == QLatin1String("--probe"))
        new Probe(&view, args.mid(2));
    return app.exec();
}

#include "main.moc"
