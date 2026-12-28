// Stage 88 lower panel. Keep the UI layer indices stable for automation and file drops.
using MixBox = Rectangle<float>;
bool dockSound = false, dockZones = false;
int mixHover = -1;
void mixHoverAt(int id) {
    if (mixHover != id) {
        mixHover = id;
        repaint(getLocalBounds().withTop(int(getHeight() * 444.f / 672)));
    }
}
float mixPeak[7]{};
static MixBox mixerStrip(int i) { return {6.f + 146 * sprites[i], 424, 146, 196}; }
static MixBox artistBox(int i) { return {mixerStrip(i).getX() + 8, 429, 26, 24}; }
static MixBox artistTrack(int i) { return {mixerStrip(i).getX() + 15, 495, 32, 81}; }
static MixBox miniKeys(int i) { return {mixerStrip(i).getX() + 10, 592, 126, 20}; }
static MixBox mixerSource(int i) { return {mixerStrip(i).getX() + 9, 456, 128, 24}; }
static MixBox mixerTab(bool zones) { return {zones ? 1041.f : 1121.f, 584, 72, 28}; }
static Point<float> dockDial(int i) { return i ? Point<float>(104.f + (i - 1) * 206, 516) : Point<float>(1092, 515); }
float mixerFaderY(int i) const {
    auto b = artistTrack(i);
    return b.getBottom() - b.getHeight() * p.level(i).load() * .01f;
}
void showDock(bool sound, bool zones) {
    mixHover = -1;
    dockSound = sound;
    dockZones = zones;
    zoneDrag = -1;
    setWantsKeyboardFocus(sound || zones || morphLocked());
    if ((sound || zones) && isShowing())
        grabKeyboardFocus();
    repaint();
}
void mixerMeters() {
    bool dirty = false;
    auto read = [&](float &v, std::atomic<float> &peak) {
        float next = jmax(v * .82f, peak.exchange(0.f, std::memory_order_relaxed));
        if (next < .001f)
            next = 0;
        dirty |= next != v;
        v = next;
    };
    for (int i = 0; i < 7; ++i)
        read(mixPeak[i], p.layerPeak[i]);
    for (int i = 0; i < 2; ++i)
        read(stPeak[i], p.studioPeak[i]);
    if (dirty && !dockZones)
        repaint(getLocalBounds().withTop(int(getHeight() * 476.f / 672)));
}
void mixerSolo(int i) {
    if (p.solo == i)
        p.solo = -1;
    else if (p.artistPanel().kinds[i]) {
        focusLayer(i);
        p.solo = i;
    }
}
enum MixAction { mixSolo = 70, mixFocus = 80, mixSource = 90, mixLower = 100, mixRaise = 110,
                 mixKeys = 120, mixSplit = 130, mixSound };
int mixerAt(Point<float> a) const {
    if (mixerTab(true).contains(a))
        return mixSplit;
    if (mixerTab(false).contains(a))
        return mixSound;
    if (dockSound)
        return -1;
    for (int i = 0; i < 7; ++i) {
        auto s = mixerStrip(i);
        if (!s.contains(a))
            continue;
        float x = a.x - s.getX();
        if (a.y < 455)
            return x < 35 ? 40 + i : x > 110 ? mixSolo + i : mixFocus + i;
        if (a.y < 483)
            return mixSource + i;
        if (a.y >= 588)
            return mixKeys + i;
        if (artistTrack(i).expanded(4, 10).contains(a))
            return 47 + i;
        if (x >= 75 && x <= 137 && a.y >= 545 && a.y < 578)
            return (x < 106 ? mixLower : mixRaise) + i;
    }
    return -1;
}
void mixerAction(int id) {
    if (!p.programReady() || p.generation != generation)
        return;
    if (id == mixSound)
        return showDock(!dockSound, false);
    if (id == mixSplit)
        return showDock(false, true);
    recorded = false;
    int i = id % 10;
    if (id - i == mixSolo)
        mixerSolo(i);
    else {
        if (!p.artistPanel().kinds[i])
            p.solo = -1;
        focusLayer(i);
        switch (id - i) {
        case mixKeys: return showDock(false, true);
        case mixSource:
            if (isSyn(i) && editRead(layerBits[i], 1))
                openLayerLibrary(layerSection(i), true, false);
            else
                pickSound(i);
            break;
        case mixLower:
        case mixRaise:
            octave(i, id - i == mixLower ? -1 : 1);
            commitPatch();
            break;
        }
    }
    repaint();
}
void mixerWheel(Point<float> a, float d) {
    if (!d || !p.programReady())
        return;
    syncEditor();
    if (generation != p.generation)
        return;
    recorded = false;
    int step = d > 0 ? 1 : -1;
    if (dockZones)
        return zoneWheel(a, step);
    int id = mixerAt(a);
    if (id >= 47 && id < 54 && p.artistPanel().kinds[id - 47]) {
        int i = id - 47;
        focusLayer(i);
        onModel = false;
        grip = 0;
        slider = id;
        slide({a.x, mixerFaderY(i) - step * artistTrack(i).getHeight() * .02f});
        finishAutomation();
        slider = -1;
    } else if (int k = knob(a); k >= 0 && k < 6) {
        auto *q = p.knobs[k];
        q->beginChangeGesture();
        setMacro(k, jlimit(0.f, 1.f, q->get() + .01f * step));
        q->endChangeGesture();
    }
    repaint();
}
#include "stage_zones.h"
static void mixMeter(Graphics &g, float x, float bottom, float v, int count) {
    float dB = Decibels::gainToDecibels(v, -60.f);
    stFill(g, {x - 2, bottom - 5 * count, 11, 5.f * count + 2}, 0xff0e1114, 2);
    for (int j = 0; j < count; ++j) {
        float threshold = -60.f + 60.f * j / (count - 1);
        stFill(g, {x, bottom - 3 - 5 * j, 7, 3},
               v >= .001f && dB >= threshold ? (j == count - 1 ? 0xffff6654 : threshold >= -9 ? 0xffffca67 : 0xff89df9a)
                                             : 0xff282f30);
    }
}
void mixDial(Graphics &g, int i) {
    auto c = dockDial(i);
    float x = c.x, y = c.y, v = p.knobs[i]->get(), size = i ? 82.f : 68.f;
    tile(g, shadowAtlas, 16 + i, roundToInt(x), roundToInt(y), int(size * 2), int(size * 2));
    paintDockDial(g, i, v, x, y, size);
    for (int j = 0; j <= 20; ++j) {
        float t = (j - 10) * .23562f, r = size / 2 + 1;
        g.setColour(Colour(j <= v * 20 ? 0xffff926b : 0xff64666c));
        g.drawLine(x + r * std::sin(t), y - r * std::cos(t), x + (r + 4) * std::sin(t),
                   y - (r + 4) * std::cos(t), 1.5f);
    }
    label(g, {x - 49, i ? 438.f : 431.f, 98, 24}, i ? String(names[i]).toUpperCase() : "MASTER", 16);
    label(g, {x - 44, i ? 573.f : 553.f, 88, 22}, String(roundToInt(v * 100)), 17, grey);
}
void mixStrip(Graphics &g, int i, bool on, bool loaded) {
    auto b = mixerStrip(i);
    float x = b.getX();
    uint32 col = studioColour(i);
    if (focused == i)
        stFill(g, b, 0x0bffffff);
    stFill(g, {x, 424, 146, 2}, focused == i ? col : 0xff45484d);
    stFill(g, {x + 145, 430, 1, 183}, 0xff101216);
    auto power = artistBox(i);
    stFill(g, power.reduced(2, 2), 0xff14161a, 3);
    g.setColour(Colour(on ? col : stDim));
    Path icon;
    icon.addCentredArc(x + 21, 442, 6, 6, 0, .57f, 5.71f, true);
    g.strokePath(icon, PathStrokeType(1.6f));
    g.fillRect(x + 20, 433.f, 2.f, 8.f);
    bool showLevel = loaded && (slider == 47 + i || mixHover == 47 + i);
    label(g, {x + 34, 429, 76, 24}, showLevel ? String(p.level(i).load()) + "%" : String(partName[i]),
          16, on || focused == i || showLevel ? col : grey);
    auto solo = MixBox(x + 114, 431, 22, 20);
    stFill(g, solo, p.solo == i ? 0xffffc76a : 0xff181b1f, 3);
    label(g, solo, "S", 14, p.solo == i ? stDark : grey);
    auto source = mixerSource(i);
    stFill(g, source, mixHover == mixSource + i ? 0xff24313a : 0xff0d1216, 3);
    label(g, source.reduced(6, 0).withTrimmedRight(10), loaded ? soundName(i) : "Select sound", 14,
          loaded ? 0xffdfebef : stDim, Justification::centredLeft);
    g.setColour(Colour((uint32)grey));
    Path arrow;
    arrow.addTriangle(x + 123, 466, x + 131, 466, x + 127, 470);
    g.fillPath(arrow);
    auto track = artistTrack(i);
    float cx = track.getCentreX(), cy = mixerFaderY(i);
    for (int k = 0; k <= 10; k++) {
        float y = track.getY() + .1f * k * track.getHeight();
        float w = k % 5 ? 5.f : 9.f;
        stFill(g, {cx - 8 - w, y, w, 1}, 0xff797e85);
        stFill(g, {cx + 8, y, w, 1}, 0xff797e85);
    }
    stFill(g, track.withSizeKeepingCentre(6, 87), 0xff080a0c, 3);
    if (loaded && morphLocked()) {
        int end = meterValue(meterLevelBase(i, p.level(i).load()), levelsAt[i] + 7, 8, 127);
        float dest = track.getBottom() - track.getHeight() * end / 127.f;
        stFill(g, track.expanded(3, 9), 0x3853d8ff, 6);
        stFill(g, {cx - 2, jmin(dest, cy), 4, std::abs(dest - cy)}, stBlue);
        stFill(g, {cx - 10, dest - 1, 20, 2}, stBlue);
    }
    tile(g, shadowAtlas, 9 + sprites[i], roundToInt(cx), roundToInt(cy), 158, 158);
    tile(g, caps, 9 + sprites[i], roundToInt(cx), roundToInt(cy), 158, 158);
    mixMeter(g, x + 55, 578, mixPeak[i], 17);
    int oct = (editRead(layerBits[i] + (isSyn(i) ? 54 : 4), 4) + 8) % 16 - 8;
    label(g, {x + 76, 495, 60, 18}, "OCTAVE", 13, grey);
    label(g, {x + 76, 515, 60, 24}, (oct > 0 ? "+" : "") + String(oct), 21);
    cap(g, {x + 78, 548, 25, 23}, "-", false);
    cap(g, {x + 109, 548, 25, 23}, "+", false);
    auto keys = miniKeys(i);
    stFill(g, keys.expanded(1), mixHover == mixKeys + i ? stBlue : 0xff0d1014, 1);
    for (int k = 0; k <= 1; ++k)
        for (int n = 21, white = 0; n <= 108; ++n) {
            bool sharp = black(n);
            if (sharp == (k != 0)) {
                float gain = zonesEnabled() ? studioGain(i, n) : 1.f;
                bool active = on && (p.lights[n] || held == n) && gain > 0;
                auto fill = Colour(0xff393d43).interpolatedWith(Colour(col), gain * (on ? .90f : .25f));
                if (sharp)
                    fill = fill.darker(2.f);
                g.setColour(active ? Colours::white : fill);
                float w = keys.getWidth() / 52;
                g.fillRect(keys.getX() + white * w - (sharp ? .65f : 0.f), keys.getY(),
                           sharp ? 1.35f : w - .34f, sharp ? 12.f : 20.f);
            }
            white += !sharp;
        }
}
void paintDock(Graphics &g, int mask) {
    g.setGradientFill(ColourGradient(Colour(0xff303338), 0, 424, Colour(0xff17191d), 0, 620, false));
    g.fillRect(0, 424, 1200, 196);
    if (dockZones)
        return paintZones(g, mask);
    if (dockSound) {
        for (int i = 1; i < 6; ++i)
            mixDial(g, i);
    } else {
        auto panel = p.artistPanel();
        for (int i = 0; i < 7; ++i)
            mixStrip(g, i, mask & (1 << i), panel.kinds[i] != 0);
    }
    stFill(g, {1028, 424, 172, 196}, 0x45000000);
    mixDial(g, 0);
    for (int c = 0; c < 2; ++c) {
        float x = 1150.f + c * 16;
        mixMeter(g, x, 566, stPeak[c], 21);
        label(g, {x - 6, 433, 19, 21}, c ? "R" : "L", 14, grey);
    }
    cap(g, mixerTab(true), "Split", zonesEnabled());
    cap(g, mixerTab(false), dockSound ? "Mixer" : "Sound", dockSound);
}
