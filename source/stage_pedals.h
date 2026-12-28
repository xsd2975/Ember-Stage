// Face. Each number selects a visible field. Page steps through individual
// assignments on the last page, where the dial edits the highlighted one.
using PS = Piano::PedalSettings;
int pedalPage = 0, pedalField = 0;
unsigned pedalRevision = 0;
bool pedalDisplayChanged() {
    if (programDial != ProgramDial::pedals && !(view == settingsView && settingsTab == pedalsTab))
        return false;
    const auto now = p.pedals.changes.load();
    return std::exchange(pedalRevision, now) != now;
}
void pedalMenu() {
    exitProgramUI();
    programDial = ProgramDial::pedals;
    pedalPage = pedalField = 0;
    flashTop.clear();
    view = p.view = 1;
    if (panelLeft() > 2630.f || panelLeft() + span < 3260.f)
        p.scroll = 3600;
    repaint();
}
static constexpr int ctrlFunction = PS::count, swellFunction = PS::count + 1;
int pedalSetting(int page, int col) const {
    static constexpr int fields[][4] = {{PS::ctrlType, ctrlFunction, PS::ctrlGain, -1},
                                        {PS::swellType, swellFunction, PS::swellGain, -1},
                                        {PS::sustainType, PS::sustainRight, PS::tp1Left, PS::tp1Mid},
                                        {PS::tp2Left, PS::tp2Mid, PS::tp2Right, -1},
                                        {PS::rotorType, PS::rotorFunc, -1, -1},
                                        {PS::footType, PS::footA, PS::footB, -1}};
    if (page == 6) {
        const int overview[] = {ctrlFunction, swellFunction, PS::sustainRight, PS::tp2Left, PS::tp2Mid,
                                PS::tp2Right, PS::rotorFunc, PS::footA,        PS::footB};
        return overview[col];
    }
    if (col >= 4 || (page == 2 && col >= 2 && p.pedals.v[PS::sustainType] != 2) ||
        (page == 5 && col == 2 && p.pedals.v[PS::footType] < 2))
        return -1;
    return fields[page][col];
}
void pedalAction(int id, int delta) {
    flashTop.clear();
    if (id == 142 || id == 143) {
        if (pedalPage == 6 && (id == 143 || pedalField > 0))
            pedalField = jlimit(0, 8, pedalField + (id == 142 ? -1 : 1));
        else {
            pedalPage = jlimit(0, 6, pedalPage + (id == 142 ? -1 : 1));
            pedalField = 0;
        }
    } else if (id >= 146 && id <= 153 && pedalSetting(pedalPage, id - 146) >= 0)
        pedalField = id - 146;
    else if (id == 141 && delta) {
        changePedal(pedalSetting(pedalPage, pedalField), delta);
    }
    repaint();
}
void changePedal(int field, int delta) {
    if (field >= PS::count) {
        int i = field == ctrlFunction ? 7 : 8;
        p.sound[i] = jlimit(0, Piano::soundRange[i], p.sound[i].load() + delta);
    } else if (field >= 0) {
        auto &v = p.pedals.v[field];
        v = jlimit(PS::minimum(field), PS::maximum[field], v.load() + delta);
    }
}
String pedalValue(int field) const {
    if (field >= PS::count) {
        int k = field == ctrlFunction ? 7 : 8;
        return soundValue(k, p.sound[k]);
    }
    if (field < 0)
        return "-";
    int v = p.pedals.v[field];
    static constexpr const char *expr[] = {"Nord EP", "Roland", "Yamaha", "Korg", "Fatar", "Nord SP-2"};
    static constexpr const char *types[] = {"Nord SP-1", "Nord SP-2", "Nord TP-1", "Normally Open",
                                            "Normally Closed"};
    static constexpr const char *right[] = {"Sustain", "Sus + Rot Hold", "Sus + Rot Toggle"};
    static constexpr const char *foot[] = {"Single Open", "Single Closed", "Dual Open", "Dual Closed"};
    static constexpr const char *actions[] = {"",
                                              "Panel Assigned",
                                              "Scene Hold",
                                              "Scene Toggle",
                                              "Pump",
                                              "Mst Clk Tap",
                                              "Synth Vibrato",
                                              "Program Up",
                                              "Program Down",
                                              "Rotor Hold",
                                              "Rotor Toggle",
                                              "Control"};
    switch (field) {
    case PS::ctrlType:
    case PS::swellType:
        return expr[v];
    case PS::ctrlGain:
    case PS::swellGain:
        return String(v + 1) + " / 10";
    case PS::sustainType:
        return types[v];
    case PS::sustainRight:
    case PS::tp2Right:
        return right[v];
    case PS::rotorType:
        return types[v ? v + 2 : 0];
    case PS::rotorFunc:
        return v ? "Rotor Hold" : "Rotor Toggle";
    case PS::footType:
        return foot[v];
    default:
        if (!v)
            return field == PS::tp1Left || field == PS::tp2Left ? "Una Corda" : "Sostenuto";
        return actions[v];
    }
}
void paintPedals(Graphics &g) {
    static constexpr const char *titles[] = {"CONTROL", "SWELL",   "SUSTAIN", "TRIPLE 2",
                                             "ROTOR",   "FOOT SW", "OVERVIEW"};
    static constexpr const char *labels[][4] = {
        {"Type", "Func", "Gain", ""}, {"Type", "Func", "Gain", ""}, {"Type", "Right", "Left", "Mid"},
        {"Left", "Mid", "Right", ""}, {"Type", "Func", "", ""},     {"Type", "Sw A", "Sw B", ""}};
    static constexpr const char *overview[] = {"Ctrl",  "Swell", "Sus",  "Left", "Mid",
                                               "Right", "Rotor", "Sw A", "Sw B"};
    static constexpr int cc[] = {11, 4, 64, 67, 66, 70, 65, 26, 27};
    int i = pedalPage == 6   ? pedalField
            : pedalPage == 2 ? jmax(2, 1 + pedalField)
            : pedalPage == 3 ? 3 + pedalField
            : pedalPage == 4 ? 6
            : pedalPage == 5 ? jmax(7, 6 + pedalField)
                             : pedalPage;
    const int reading = p.pedals.meter[i];
    const int level = reading < 0 ? -1 : reading & 127;
    Graphics::ScopedSaveState state(g);
    g.addTransform(AffineTransform::translation(2865.f, 518.f));
    g.reduceClipRegion(0, 0, 277, 143);
    g.fillAll(Colour(0xff050c10));
    constexpr uint32 blue = 0xffb9ddee, white = 0xffebf6ff;
    label(g, {7, 0, 176, 29}, String(pedalPage + 1) + "/7  " + titles[pedalPage], 23, blue,
          Justification::centredLeft);
    label(g, {183, 0, 86, 29}, level < 0 ? String("--") : String(roundToInt(100.f * level / 127)) + "%", 23,
          white, Justification::centredRight);
    g.setColour(Colour(0xff263e48));
    g.fillRect(8, 31, 261, 5);
    g.setColour(Colour(blue));
    g.fillRect(8, 31, jmax(0, level) * 261 / 127, 5);
    if (pedalPage == 6) {
        label(g, {6, 40, 265, 30}, String(overview[i]) + "    CC " + String(cc[i]), 24, blue);
        label(g, {6, 70, 265, 44}, pedalValue(pedalSetting(6, i)), 33, white);
        label(g, {6, 114, 265, 27}, "<  Page    " + String(i + 1) + " / 9    Page  >", 21, blue);
        return;
    }
    label(g, {6, 41, 265, 42}, pedalValue(pedalSetting(pedalPage, pedalField)), 32, white);
    label(g, {6, 82, 265, 24}, "MIDI CC " + String(cc[i]), 20, blue);
    int columns = 1;
    while (columns < 4 && pedalSetting(pedalPage, columns) >= 0)
        ++columns;
    float w = 270.f / columns;
    for (int j = 0; j < columns; ++j) {
        Rectangle<float> box(4 + j * w, 110, w - 2, 30);
        if (j == pedalField) {
            g.setColour(Colour(blue));
            g.fillRect(box);
        }
        label(g, box, labels[pedalPage][j], 21, j == pedalField ? 0xff061217 : blue);
    }
}
