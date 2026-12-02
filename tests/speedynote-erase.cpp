#include <QCoreApplication>
#include <QFile>
#include <QJsonDocument>
#include <QTextStream>
#include <cmath>

#include "source/layers/VectorLayer.h"

int main(int argc, char* argv[]) {
    QCoreApplication app(argc, argv);
    if (argc != 2) return 2;
    QFile file(QString::fromUtf8(argv[1]));
    if (!file.open(QIODevice::ReadOnly)) return 3;
    auto page = QJsonDocument::fromJson(file.readAll()).object();
    for (auto source : page["layers"].toArray()) {
        auto layer = VectorLayer::fromJson(source.toObject());
        if (layer.strokes().isEmpty()) continue;
        if (layer.strokes().front().points.isEmpty()) return 4;
        const auto id = layer.strokes().front().id;
        auto point = layer.strokes().front().points.front();
        if (!layer.strokesAtPoint(point.pos, 5.0).contains(id)) return 4;
        auto count = layer.strokes().size();
        if (!layer.removeStroke(id) || layer.strokes().size() != count - 1) return 5;
        auto reloaded = VectorLayer::fromJson(layer.toJson());
        if (reloaded.strokesAtPoint(point.pos, 5.0).contains(id)) return 6;
        QTextStream(stdout) << "SpeedyNote reader and eraser: " << count << " -> "
            << reloaded.strokes().size() << " strokes, pressure " << point.pressure << Qt::endl;
        return 0;
    }
    return 7;
}
