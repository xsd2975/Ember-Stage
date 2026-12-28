// Fixed cast shadows, switch poses and separately lit dial angles.
#include "dial_frames.h"
Image dialFrames = ImageCache::getFromMemory(BinaryData::dial_frames_png, BinaryData::dial_frames_pngSize);
Image dockFrames = ImageCache::getFromMemory(BinaryData::dock_frames_png, BinaryData::dock_frames_pngSize);
void paintDockDial(Graphics &g, int i, float v, float x, float y, float size) {
    int cell = dockCell(i, (v - .5f) * 270.f);
    Image tile = dockFrames.getClippedImage({cell % 20 * 160, cell / 20 * 160, 160, 160});
    g.setOpacity(1.f);
    g.drawImage(tile, Rectangle<float>(x - size / 2, y - size / 2, size, size));
}
bool arpRange(int id) const {
    return id == 194 && synP(128, 2) != 2;
}
static int changeRange(int value, int delta) {
    return 8 * jlimit(0, 12, jlimit(0, 12, value / 8) + delta);
}
// OSC ENV AMT spans -60..60, while a full Morph spans 127 steps.
static int dialMorphDelta(int id, int field) {
    int delta = field - 127;
    return id == 182 ? roundToInt(delta * 120.f / 127.f) : delta;
}
Image panelParts =
    ImageCache::getFromMemory(BinaryData::panel_controls_png, BinaryData::panel_controls_pngSize);
float encoderAngle[5]{};
static int encoderIndex(int id) {
    return id == 127 ? 0 : id == 141 ? 1 : id >= 170 && id <= 172 ? id - 168 : -1;
}
float dialAngle(int id) const {
    if (int idx = encoderIndex(id); idx >= 0)
        return encoderAngle[idx];
    float unit = 0.f;
    if (id == 97)
        unit = p.knobs[0]->get();
    else if (id == 98)
        unit = p.drive.load() / 127.f;
    else if (generation == 0)
        return 0.f;
    else {
        const bool fx = id >= 204;
        int bit = fx ? fxKnobs[id - 204] : synKnobBit(synKnobIndex(id));
        int raw = fx ? fxRead(bit, 7) : editRead(bit, 7);
        bool eq = id >= 210 && id <= 212;
        int n = eq ? fxEq(raw) : id == 182 ? synSigned(raw, 7) : raw;
        if (assignMorph >= 0 && !eq && id != 192 && id != 216) {
            int offset = bit + (id == 213 ? 14 : 7) + 8 * assignMorph;
            n += dialMorphDelta(id, fx ? fxRead(offset, 8) : editRead(offset, 8));
        }
        if (arpRange(id))
            return degreesToRadians(-112.f + 14.25f * jlimit(0, 12, n / 8));
        unit = eq || id == 182 ? .5f + n / 120.f : n / 127.f;
    }
    return degreesToRadians((jlimit(0.f, 1.f, unit) - .5f) * (id == 97 || id == 194 ? 270.f : 258.f));
}
int panelFrame(int id) const {
    return dialCell(id, radiansToDegrees(dialAngle(id)));
}
void paintPanelParts(Graphics &g, bool shadows) {
    const auto clip = g.getClipBounds();
    constexpr int side = 144;
    g.setOpacity(1.f);
    for (int id = 97; id < 232; ++id) {
        const float x = centres[id][0], y = centres[id][1];
        if (x + 72 < clip.getX() || x - 72 > clip.getRight() ||
            std::find(std::begin(faders), std::end(faders), id) != std::end(faders))
            continue;
        const bool dial = isDial(id);
        if (dial && !shadows) {
            int cell = panelFrame(id);
            auto tile = dialFrames.getClippedImage({cell % 32 * 80, cell / 32 * 80, 80, 80});
            g.drawImageTransformed(tile, AffineTransform::translation(x - 40.f, y - 40.f));
            continue;
        }
        const int pass = (shadows ? 1 : 0) + (!dial && id == activeId ? 2 : 0);
        const int cell = id - 97 + pass * 144;
        auto tile = panelParts.getClippedImage({cell % 16 * side, cell / 16 * side, side, side});
        g.drawImageTransformed(tile, AffineTransform::translation(x - 72.f, y - 72.f));
    }
}
