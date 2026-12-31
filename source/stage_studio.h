// Studio shares the Program, destination IDs and automation gestures with Face.
// A layout pass without a Graphics object uses exactly the same hit regions.
enum class SK {
    none,
    dial,
    track,
    bar,
    toggle,
    cycle,
    action,
    layer,
    solo,
    fx,
    assign,
    synthTab,
    envTab,
    envNode,
    split,
    zone,
    key,
    pitch,
    point,
    fade,
    voice,
    vibrato,
    octave,
    option,
    page,
    less,
    more,
    step
};
struct StudioHit {
    SK kind = SK::none;
    int id = 0;
    SBox box;
};
enum StudioAction {
    source = 400,
    parts,
    lowerOct,
    upperOct,
    toggleSustain,
    toggleStick,
    softRelease,
    stringRes,
    pedalNoise,
    organMemoryButton,
    closeMic,
    oscMode,
    sampleMode,
    extMode,
    extSettings,
    oscType,
    oscCat,
    oscWave,
    arpSync,
    lfoSync,
    fastComp,
    delaySync,
    pingPong,
    analogDelay,
    tapDelay,
    globalFx,
    undoButton,
    redoButton,
    zonesButton,
    splitButton,
    doneSplit,
    bypassSplit,
    groupFx,
    stSection,
    stCopyLayer,
    stPasteLayer,
    stInitLayer,
    stInitSound,
    stSectionLoad,
    stSectionStore,
    stLayerStore,
    stScenePedal,
    stPedalTap,
    stClockTap,
    stKbs,
    stTransposeOn,
    stAllFxOff,
    stSyncBars,
    stPolyPerc,
    stExclude,
    stKbSync,
    stPatternOn,
    stFilterGroup,
    stLfoGroup,
    stArpGroup,
    stTempo,
    stTranspose,
    stBend,
    stPan,
    stLength,
    stPattern,
    stPickup,
    stAngle,
    stCopyProgram,
    stPasteProgram
};
enum StudioPage { stEffects, stLayerEdit, stProgramEdit, stArpEdit };
StudioPage stPage = stEffects;
File stInfoFile;
String stInfoSize;
void studioInfo() {
    if (studioPage() != stLayerEdit)
        return;
    auto file = pianoFile(focused);
    if (stInfoFile != file) {
        stInfoFile = file;
        stInfoSize = file == File{} ? String() : file.existsAsFile() ?
            String(librarySize(file) / 1048576., 2) + " MB" : String("File missing");
        repaint();
    }
}
StudioPage studioPage() const {
    return stPage == stArpEdit && !isSyn(focused) ? stLayerEdit : stPage;
}
void showStudioPage(StudioPage page) {
    stPage = page;
    stHot = {};
    setWantsKeyboardFocus(page != stEffects || morphLocked());
    if (page != stEffects && isShowing())
        grabKeyboardFocus();
    repaint();
}
// All panel positions are in the same 1200-unit space as the hardware strip.
// The main rack is twelve columns on an 83-unit pitch, with 12-unit insets.
static constexpr float rackX = 204, rackW = 984, layerRowH = 58, layerTop = 44;
static SBox stCell(SBox row, int i, int count, float gap = 8) {
    const float pitch = (row.getWidth() + gap) / count;
    return {row.getX() + i * pitch, row.getY(), pitch - gap, row.getHeight()};
}
static SBox stModule(int index) { return stCell({rackX, 44, rackW, 204}, index, 3, 12); }
static SBox stLayerRow(int j) { return {0, layerTop + j * layerRowH, 192, layerRowH}; }
static constexpr uint32 stBack = 0xff1c1d1f, stCard = 0xff2a2c2e, stLine = 0xff404243, stText = paper,
                        stSub = grey, stDim = 0xff858a90, stDark = 0xff101418, stCoral = 0xffff8562,
                        stGold = 0xffefbd78, stMint = 0xff81d6bb, stBlue = 0xff53d8ff, stLilac = 0xffb4d8eb;
// The upper synth display and the mixer use light ink on graphite.
static constexpr uint32 stLamp = 0xffff6946, stLCD = 0xffc4eafb, stGlass = 0xff03090c;
struct StudioFinish {
    uint32 panel, bus, strip, print, secondary, rule, accent, scope;
    bool dark;
};
StudioFinish studioFinish(int layer) const {
    if (isSyn(layer))
        return {0xff12191a, 0xff21282a, 0xff161c1e, 0xffe1eceb, 0xffadbcbc, 0xff414d50, stMint, stLCD, true};
    if (layer < 2)
        return {0xffdbdad4, 0xffcecdc7, 0xffbabbb6, 0xff222427, 0xff545653, 0xffaaa9a5, 0xffb7361e, 0xfff4b47a, false};
    switch (editRead(layerBits[layer] + 9, 3)) {
    case 1: // Vox, red case and dark fascia
        return {0xff342829, 0xff2a2526, 0xff8f3027, 0xfffff6eb, 0xffe2d2c9, 0xff785855, 0xffff9a76, 0xffffa98a, true};
    case 2: // Farfisa
        return {0xffeadfc9, 0xffdfd0b4, 0xffcbb995, 0xff28231d, 0xff635445, 0xffb4a181, 0xffac301e, 0xffffc494, false};
    case 3:
    case 4: // Pipe
        return {0xff394147, 0xff2c3339, 0xff1b2228, 0xfff4f2e8, 0xffc5cbd1, 0xff636e74, 0xffffd397, 0xffefdfba, true};
    default: // B3 and B3 Bass
        return {0xff492f24, 0xff362720, 0xff241c19, 0xfffff0d3, 0xffddc4a5, 0xff805d45, 0xffffb257, 0xffffcb85, true};
    }
}
static uint32 studioColour(int i) { return isSyn(i) ? stMint : i < 2 ? stCoral : stGold; }
static constexpr int studioLayers[] = {3, 4, 0, 1, 2, 5, 6};
bool stSplitOpen = false;
static SBox studioLane(int r) { return {0, 192.f + 35 * r, 1187, 32}; }
int studioPoint(int j) const { return jmin(11, 1 + editRead(44 + 4 * j, 4)); }
int studioFade(int j) const { return jmin(2, editRead(56 + 2 * j, 2)); }
float studioEdge(int j) const { return studioKey(Piano::points[studioPoint(j)]).getX(); }
bool studioPointValid(int j, int point) const {
    for (int k = 0; k < 3; ++k)
        if (k != j && editRead(41 + k, 1) && (k < j ? point <= studioPoint(k) : point >= studioPoint(k)))
            return false;
    return true;
}
// Mirrors stage::Program::gains before layer/scene mute. Disabled points merge adjacent zones.
float studioGain(int i, int note) const {
    float rest = 1, gain = 0;
    int firstZone = 0;
    for (int j = 0; j <= 3; ++j) {
        float upper = 0;
        if (j < 3) {
            if (!editRead(41 + j, 1))
                continue;
            int delta = note - Piano::points[studioPoint(j)], width = 6 * studioFade(j);
            float mix = width ? jlimit(0.f, 1.f, .5f + delta / (2.f * width)) : (delta >= 0 ? 1.f : 0.f);
            upper = jmin(rest, mix);
        }
        if (edit.io.zones[i] & (((1 << (j + 1)) - 1) & (15 << firstZone)))
            gain += rest - upper;
        firstZone = j + 1;
        rest = upper;
    }
    return gain;
}
void toggleStudioSplit() {
    stSplitOpen = !stSplitOpen;
    stHot = {};
    setWantsKeyboardFocus(stSplitOpen || stPage != stEffects || morphLocked());
    if (getWantsKeyboardFocus() && isShowing())
        grabKeyboardFocus();
    repaint();
}
int studioLayerAt(Point<float> a) const {
    for (int i = 0; i < 7; ++i)
        if ((stSplitOpen ? studioLane(i) : stLayerRow(i)).contains(a))
            return studioLayers[i];
    return -1;
}

int studioFx = 5, studioSynth = 0, studioEnv = 2;
StudioHit stDrag, stHot;
int stClosedMorph = -1;
Time stMorphExitTime;
int stStart = 0, stGeneration = 0, stFocus = 0, stParam = -1;
float stPeak[2]{};
void studioMeters() {
    for (int i = 0; i < 2; ++i) {
        float next = jmax(stPeak[i] - .055f, p.studioPeak[i].exchange(0.f, std::memory_order_relaxed));
        if (stPeak[i] != next) {
            stPeak[i] = next;
            repaint(getLocalBounds()
                        .withTop(roundToInt(getHeight() * 497.f / 672))
                        .withHeight(roundToInt(getHeight() * 58.f / 672)));
        }
    }
}
static void stTextAt(Graphics &g, SBox b, String s, float h, uint32 c, int align = Justification::centred,
                     bool bold = false) {
    g.setColour(Colour(c));
    g.setFont(FontOptions("Bahnschrift", h, bold ? Font::bold : Font::plain));
    g.drawFittedText(s, b.toNearestInt(), Justification(align), 1, .82f);
}
static void stFill(Graphics &g, SBox b, uint32 c, float r = 0) {
    g.setColour(Colour(c));
    if (r)
        g.fillRoundedRectangle(b, r);
    else
        g.fillRect(b);
}
static SBox studioKey(int n) {
    int w = 0;
    for (int k = 21; k < n; ++k)
        if (!black(k))
            ++w;
    float x = 108.f + w * 20.75f;
    return black(n) ? SBox(x - 6.4f, 528, 12.8f, 53) : SBox(x, 528, 20.75f, 87);
}
static int studioNote(Point<float> a) {
    if (a.y < 528 || a.y >= 615)
        return -1;
    for (int k = 1; k >= 0; --k)
        for (int n = 21; n <= 108; ++n)
            if (black(n) == bool(k) && studioKey(n).contains(a))
                return n;
    return -1;
}
void studioTouch(Point<float> a) {
    int n = studioNote(a);
    if (n == held)
        return;
    if (held >= 0)
        p.keyboard.noteOff(1, held, 0);
    held = n;
    if (n >= 0)
        p.keyboard.noteOn(1, n, jlimit(.15f, 1.f, .18f + .84f * (a.y - 528) / studioKey(n).getHeight()));
}
bool studioRateControl(int id) const {
    return id == 206 || (id == 204 && fxRead(64, 4) / 2 != 3 && fxRead(64, 4) != 9);
}
bool studioHot(SK kind, int id) const {
    const auto &active = stDrag.kind == SK::none ? stHot : stDrag;
    return active.kind == kind && active.id == id;
}
String studioCaption(SK kind, int id, const String &name) const {
    if (!studioHot(kind, id))
        return name;
    if (kind == SK::pitch)
        return String(roundToInt((p.stick.load() - 8192) * 100.f / 8192)) + "%";
    if (kind == SK::bar && id >= 88 && id <= 96)
        return String(roundToInt(menuValue(id) * 8.f / 127));
    return studioReadout(id, menuValue(id));
}
// Nominal phase increments in artist_mod and artist_mod2. Spin shows its target speed.
float studioModHz(int id, int raw) const {
    const double unit = raw / 127., clock = 21701.171875 / 4294967296.;
    double step = 0;
    if (id == 204) {
        const int mode = fxRead(64, 4);
        if (mode == 4 || mode == 5)
            step = raw ? std::floor(900 * std::exp2(raw / 12.5)) * 512 : 0;
        else
            step = 12800 + 16384 * raw;
    } else {
        switch (fxRead(131, 4)) {
        case 0:
            step = 10191.48 + 2439541.5 * std::pow(unit, 4);
            break;
        case 1:
            step = 6400 + 256 * (raw * raw / 4);
            break;
        case 2:
        case 3:
            step = 19790.84 + 2355176.84 * unit * unit;
            break;
        case 4:
            step = 12800 + 4096 * raw;
            break;
        case 5:
            step = 98956.5 + 1484355.1 * unit * unit;
            break;
        case 6:
        case 7:
            step = 12800 + 512 * (raw * raw / 4);
            break;
        case 8:
        case 9:
            step = 12800 + 512 * raw;
            break;
        default:
            step = 138539. + 1108319. * unit;
            break;
        }
    }
    return float(std::round(step) * clock);
}
#include "stage_studio_motion.h"

String studioReadout(int id, int v) const {
    if (id >= 275 && id <= 277)
        return synVibReadout(id);
    if (id >= 260 && id <= 268)
        return synTime(v, (id - 260) % 3);
    if (id == 180 || id == 191)
        return synRate(id == 180, v);
    if (arpRange(id))
        return String(1. + jmin(12, v / 8) * .25, 2) + " oct";
    if (id == 184 && synV(210, 3) == 3)
        return String(roundToInt(19.5 * std::exp2(v / 127. * 10.6))) + " Hz";
    if (id == 183) {
        int k = jmax(0, v - 117);
        float hz = float(281.25 * std::exp2((v - 52 + .06 * k * k) / 12.));
        return hz < 1000 ? String(roundToInt(hz)) + " Hz" : String(hz * .001f, 2) + " kHz";
    }
    if (id == 273 || id == 274)
        return synNumber(id == 273 ? synSigned(synV(55, 6), 6) : synSigned(synV(48, 7), 7)) +
               (id == 273 ? " st" : " ct");
    if (id == 182)
        return String(roundToInt((v - 64) * 60.f / (v < 64 ? 64 : 63)) / 6.f, 1);
    if (id == 209 || (id >= 210 && id <= 213) || (id == 204 && fxCanSync() && fxRead(1))) {
        String title;
        int n = id >= 210 && id <= 212 ? fxEq(fxRead(fxKnobs[id - 204], 7)) : v;
        return fxDisplay(id, n, title, editEndpoint(213) ? v * 128 : fxRead(234, 14));
    }
    if (studioRateControl(id)) {
        double hz = studioModHz(id, v);
        return String(hz, hz >= 100 ? 0 : 2) + " Hz";
    }
    if (id == 192 && !v)
        return "Off";
    if (id == 282 || id == 280 || id == 281)
        return String(v);
    return String(roundToInt(v * 100.f / 127)) + "%";
}
void studioDial(Graphics &g, SBox b, float value, float base, const StudioFinish &finish, bool hot, bool bipolar) {
    auto c = b.getCentre();
    const float r = b.getWidth() * .5f - 2.f;
    auto angle = [](float v) { return (v - .5f) * MathConstants<float>::pi * 1.5f; };
    auto arc = [&](float from, float to, float radius, float width, uint32 colour) {
        if (std::abs(from - to) < .001f)
            return;
        Path ring;
        ring.addCentredArc(c.x, c.y, radius, radius, 0, angle(jmin(from, to)), angle(jmax(from, to)), true);
        g.setColour(Colour(colour));
        g.strokePath(ring, PathStrokeType(width, PathStrokeType::curved, PathStrokeType::rounded));
    };
    bool morph = base >= 0;
    if (morph)
        studioHalo(g, b, true);
    // Etched scale with a continuous paint line and a fixed centre mark.
    for (int i = 0; i <= 20; ++i) {
        float a = angle(i * .05f);
        g.setColour(Colour(i % 5 ? finish.rule : finish.secondary));
        g.drawLine({c.getPointOnCircumference(r - 2, a),
                    c.getPointOnCircumference(r + (i % 5 ? 0.f : 2.f), a)}, i % 5 ? .9f : 1.3f);
    }
    if (morph)
        arc(base, value, r + 2, 2, 0xff009cec);
    arc(bipolar ? .5f : 0.f, value, r - 4, 2.2f, morph ? stBlue : finish.accent);
    auto face = b.reduced(9);
    g.setColour(Colour(0x36000000));
    g.fillEllipse(face.translated(0, 1.8f));
    g.setColour(Colour(hot ? 0xff383b3e : 0xff191b1d));
    g.fillEllipse(face);
    g.setColour(Colour(0xff515456));
    g.drawEllipse(face.reduced(1.4f), .8f);
    auto a = angle(value);
    g.setColour(Colour(morph ? stBlue : 0xfffffdf3));
    g.drawLine({c.getPointOnCircumference((r - 7) * .43f, a), c.getPointOnCircumference(r - 7, a)}, 2.2f);
}

#include "stage_studio_picker.h"
StudioHit studioLayout(Graphics *canvas, Point<float> at = {-1, -1}) {
    if (!canvas && stPicker)
        return studioPickerLayout(nullptr, at);
    StudioHit result;
    const int left = Justification::centredLeft, right = Justification::centredRight;
    auto hit = [&](SBox b, SK kind, int id) {
        if (b.contains(at))
            result = {kind, id, b};
        return studioHot(kind, id);
    };
    auto rect = [&](SBox b, uint32 colour, float radius = 0.f) {
        if (canvas)
            stFill(*canvas, b, colour, radius);
    };
    auto text = [&](SBox b, String s, float size = 15.f, uint32 colour = stText,
                    int align = Justification::centred, bool bold = false) {
        if (canvas)
            stTextAt(*canvas, b, s, size, colour, align, bold);
    };
    auto dot = [&](float x, float y, float r, uint32 c) {
        if (canvas) {
            canvas->setColour(Colour(c));
            canvas->fillEllipse(x - r, y - r, r * 2, r * 2);
        }
    };
    const int layer = focused;
    const auto finish = studioFinish(layer);
    bool plate = false;
    auto caret = [&](float x, float y, uint32 col) {
        if (!canvas)
            return;
        canvas->setColour(Colour(col));
        for (float dx : {-3.5f, 3.5f})
            canvas->drawLine(x + dx, y - 1.5f, x, y + 1.5f, 1.3f);
    };
    auto power = [&](SBox b, int id, uint32 c) {
        bool hot = hit(b, SK::toggle, id), on = menuValue(id) >= 64;
        if (!canvas)
            return;
        auto centre = b.getCentre();
        Path ring;
        ring.addCentredArc(centre.x, centre.y, 6, 6, 0, .65f, 5.63f, true);
        canvas->setColour(Colour(plate ? (hot || on ? finish.accent : finish.secondary) : hot ? stText : on ? c : stDim));
        canvas->strokePath(ring, PathStrokeType(1.6f));
        canvas->drawLine(centre.x, centre.y - 8, centre.x, centre.y, 1.7f);
    };
    auto button = [&](SBox b, String title, SK kind, int id, bool selected = false, uint32 col = stCoral) {
        const bool hot = hit(b, kind, id);
        if (!canvas)
            return;
        if ((kind == SK::assign && selected) || (kind == SK::toggle && editEndpoint(id)))
            studioHalo(*canvas, b);
        const bool list = (kind == SK::action || kind == SK::cycle) && studioHasList(id);
        const bool tab = kind == SK::envTab || kind == SK::synthTab || kind == SK::page ||
                         (kind == SK::action && id >= oscMode && id <= extMode);
        const bool solo = kind == SK::solo;
        const bool key = solo || kind == SK::point || kind == SK::fade ||
                         (kind == SK::action && (id == 500 || id == 501 || id == doneSplit));
        const bool lamp = kind == SK::toggle || (kind == SK::action &&
            (id == toggleSustain || id == toggleStick || id == zonesButton || id == globalFx ||
             id == groupFx || id == delaySync || id == analogDelay || id == pingPong ||
             id == closeMic || (id >= softRelease && id <= pedalNoise) || id == stSection ||
             id == stScenePedal || id == stPedalTap || id == stTransposeOn ||
             (id >= stPolyPerc && id <= stArpGroup)));
        uint32 fg = plate ? finish.print : stText, muted = plate ? finish.secondary : 0xffabadad;
        if (hot)
            rect(b, plate ? 0x24ffffff : 0x16ffffff, 2);
        if (tab) {
            if (selected)
                rect(b.reduced(9, 0).withTop(b.getBottom() - 2), col);
            text(b, title, 14, selected ? col : hot ? fg : muted, Justification::centred, selected);
            return;
        }
        if (key) {
            if (selected)
                rect(b.reduced(1), solo ? stGold : col, 2);
            else if (canvas && solo) {
                canvas->setColour(Colour(0xff505354));
                canvas->drawRoundedRectangle(b.reduced(2), 3, 1);
            }
            text(b, title, 14, selected ? stDark : hot ? fg : muted, Justification::centred, selected);
            return;
        }
        if (lamp || kind == SK::assign) {
            float x = b.getX() + 8, y = b.getCentreY();
            dot(x, y, 3.6f, plate && !finish.dark ? 0xff9d9d96 : 0xff101113);
            bool assigned = kind == SK::assign && canvas && hasMorphSource(id);
            dot(x, y, 2.6f, selected ? (plate ? finish.accent : col) : assigned ? stMint :
                 plate && !finish.dark ? 0xffc1c1b9 : 0xff505354);
            text(b.withTrimmedLeft(17), title, 14, selected || hot ? fg : muted, left, selected);
            return;
        }
        if (list || id == parts || id == source || id == fastComp || kind == SK::cycle) {
            rect(b.withTop(b.getBottom() - 1), plate ? finish.rule : stLine);
            caret(b.getRight() - 8, b.getCentreY(), muted);
            text(b.withTrimmedRight(17), title, plate ? 17 : 15, fg, left, plate);
            return;
        }
        if (selected)
            rect(b.reduced(5, 0).withTop(b.getBottom() - 2), plate ? finish.accent : col);
        text(b, title, 15, hot ? fg : selected ? (plate ? finish.accent : col) : (plate ? finish.print : 0xffd4d4cf));
    };
    auto track = [&](SBox b, int id, uint32 col) {
        bool hot = hit(b.expanded(4, 0), SK::track, id);
        if (b.expanded(4, 0).contains(at))
            result.box = b;
        if (!canvas)
            return;
        float y = b.getCentreY(), w = menuValue(id) * b.getWidth() / 127.f;
        if (editEndpoint(id)) {
            col = stBlue;
            studioHalo(*canvas, {b.getX() - 3, y - 5, b.getWidth() + 6, 10});
        }
        rect({b.getX(), y - 1.5f, b.getWidth(), 3}, 0xff101113, 1);
        if (w > 0)
            rect({b.getX(), y - 1, w, 2}, col);
        float x = b.getX() + w;
        rect({x - 4, y - 6, 8, 13}, 0xff121315, 1);
        rect({x - 3, y - 6, 6, 12}, hot ? stText : 0xffd4d4cd, 1);
    };
    auto dial = [&](SBox cell, int id, String title, float size) {
        bool hot = hit(cell, SK::dial, id);
        if (!canvas)
            return;
        int v = menuValue(id);
        bool morph = editEndpoint(id);
        float base = morph ? p.targetValue(*Piano::destination(id), uiFocus(), edit) / 127.f : -1.f;
        float top = cell.getY() + (cell.getHeight() - size - 22) * .5f;
        SBox face(cell.getCentreX() - size * .5f, top, size, size);
        studioDial(*canvas, face, v / 127.f, base, finish, hot,
                   id >= 210 && id <= 212 && !(id == 211 && fxRead(405, 4) >= 8));
        text({cell.getX(), face.getBottom() + 1, cell.getWidth(), 20}, studioCaption(SK::dial, id, title), 14,
             morph ? (finish.dark ? stBlue : 0xff005988) : hot ? finish.accent : finish.print);
    };
    auto choice = [&](SBox b, String title, String val, int id) {
        bool hot = hit(b, SK::cycle, id);
        if (hot)
            rect(b, 0x1cffffff);
        rect(b.withTop(b.getBottom() - 1), finish.rule);
        text(b.withWidth(b.getWidth() * .46f), title, 14, finish.secondary, left);
        text(b.withTrimmedRight(18).withTrimmedLeft(b.getWidth() * .45f), val, 15,
             hot ? finish.accent : finish.print, right, true);
        caret(b.getRight() - 6, b.getCentreY(), finish.secondary);
    };
    auto choiceOf = [](int v, std::initializer_list<const char *> values) {
        return String(*(values.begin() + jlimit(0, int(values.size()) - 1, v)));
    };
    auto heading = [&](SBox b, String s, uint32 c) {
        text(b, s, 13, plate ? finish.print : c, left, true);
    };
    uint32 accent = studioColour(layer);
    rect({0, 0, 1200, 620}, stBack);
    if (stSplitOpen) {
#include "stage_studio_split.h"
    } else {
#include "stage_studio_rack.h"
    }
    plate = false;
    rect({0, 448, 1200, 52}, 0xff232527);
    rect({0, 448, 1200, 1}, stLine);
    text({8, 460, 88, 28}, morphLocked() ? "LOCKED" : "MORPH", 13,
         morphLocked() ? stBlue : stSub, Justification::centred, true);
    for (int i = 0; i < 3; ++i) {
        float x = 104.f + 200 * i;
        button({x, 460, 92, 28}, studioCaption(SK::track, 131 + i, morphSources[i]), SK::assign, i,
               assignMorph == i, stBlue);
        track({x + 104, 460, 76, 28}, 131 + i, stBlue);
    }
    for (int i = 0; i < 2; ++i) {
        SBox b(720.f + i * 72, 460, 68, 28);
        String title = i ? "Redo" : "Undo";
        if (i ? canRedo() : canUndo())
            button(b, title, SK::action, i ? redoButton : undoButton);
        else {
            // Keep unavailable history actions on the same baseline.
            text(b, title, 15, stDim);
        }
    }
    for (float x : {698.f, 868.f})
        rect({x, 462, 1, 24}, stLine);
    text({872, 460, 72, 28}, studioCaption(SK::track, 97, "Master"), 15);
    track({956, 460, 108, 28}, 97, stCoral);

    for (int i = 0; i < 2; ++i) {
        float y = 466.f + i * 10;
        rect({1085, y, 98, 6}, stDark, 2);
        float gain = jlimit(0.f, 1.f, 1.f + Decibels::gainToDecibels(stPeak[i]) / 60.f);
        for (int k = 0; k < 25; ++k)
            rect({1085.f + k * 4, y, 3, 6}, gain <= k * .04f ? 0xff3b3e3e :
                 k > 22 ? stLamp : k > 18 ? stGold : stMint);
    }
    button({9, 504, 89, 22}, "Split", SK::action, splitButton, stSplitOpen || editRead(40, 1), accent);
    for (int i = 0; i < 2; ++i) {
        float x = 18.f + i * 45;
        SBox b(x, 536, 28, 58);
        hit(b, i ? SK::bar : SK::pitch, i ? 131 : 234);
        rect(b, stDark, 5);
        float v = i ? menuValue(131) / 127.f : stDrag.kind == SK::pitch ? stStart / 127.f : .5f;
        rect({x + 3, 582 - v * 44, 22, 10}, i ? stBlue : stSub, 3);
        text({x - 8, 596, 44, 18}, studioCaption(i ? SK::bar : SK::pitch, i ? 131 : 234, i ? "Mod" : "Bend"),
             14, stSub);
    }
    rect({108, 504, 1079, 23}, 0xff191b1c);
    float start = 108;
    int firstZone = 0, region = 0;
    // Match the merged zones in stage::Program::gains when boundaries are disabled.
    const int zoneCount = editRead(40, 1) ? 1 + std::popcount(unsigned(editRead(41, 3))) : 1;
    const int activeZones = edit.io.zones[layer];
    for (int j = 0; j <= 3; ++j) {
        if (j < 3 && (!editRead(40, 1) || !editRead(41 + j, 1)))
            continue;
        int point = j == 3 ? 0 : studioPoint(j);
        float edge = j == 3 ? 1187 : studioEdge(j);
        bool active = zoneCount == 1 || (activeZones & (((1 << (j + 1)) - 1) & (15 << firstZone)));
        if (edge > start) {
            SBox band(start, 503, edge - start, 24);
            if (zoneCount > 1 && hit(band.withTrimmedLeft(region ? 22 : 0).withTrimmedRight(point ? 22 : 0),
                                     SK::zone, 4 * layer + region))
                rect(band.reduced(region ? 22 : 0, 0), 0x18ffffff);
            rect({start, 524, edge - start, 3}, active ? accent : stLine);
            text({start, 503, edge - start, 21},
                 zoneCount == 1   ? "Full range"
                 : zoneCount == 2 ? (region ? "Upper" : "Lower")
                 : zoneCount == 3 ? (region == 0   ? "Lower"
                                     : region == 1 ? "Middle"
                                                   : "Upper")
                                  : String("Z") + String(region + 1),
                 13, active ? accent : stDim);
        }
        if (point) {
            SBox mark(edge - 22, 503, 44, 24);
            hit(mark, SK::split, j);
            rect(mark, accent, 3);
            text(mark, splitName(point), 13, stDark, Justification::centred, true);
        }
        start = edge;
        firstZone = j + 1;
        ++region;
    }
    if (canvas && canvas->clipRegionIntersects({0, 527, 1200, 93})) {
        for (int k = 0; k < 2; ++k)
            for (int n = 21; n <= 108; ++n)
                if (black(n) == bool(k)) {
                    auto b = studioKey(n).withTrimmedRight(.9f);
                    bool lit = p.lights[n].load() || held == n;
                    rect(b, lit ? accent : k ? 0xff0c0d12 : 0xffaaa9a7, 2);
                    if (!lit) {
                        canvas->setGradientFill(ColourGradient(Colour(k ? 0xff111218 : 0xffb9b9bb), 0, 528,
                                                               Colour(k ? 0xff30313a : 0xffeeede9), 0,
                                                               k ? 575.f : 552.f, false));
                        canvas->fillRoundedRectangle(b.withTrimmedBottom(k ? 4.f : 3.f), 2);
                    }
                    if (!k && n % 12 == 0 && p.octaveLabels)
                        text(b.withTop(592), "C" + String(n / 12 - 1), 12, 0xff484853);
                }
    } else if (int n = studioNote(at); !canvas && n >= 0)
        result = {SK::key, n, studioKey(n)};
    if (canvas && stPicker)
        studioPickerLayout(canvas, at);
    return result;
}
#include "stage_studio_input.h"
