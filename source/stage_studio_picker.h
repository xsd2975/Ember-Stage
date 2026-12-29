// Direct selection for banks that would otherwise require many encoder turns.
int stPicker = 0, stPickerGeneration = 0, stPickerFocus = 0;
static bool studioHasList(int id) {
    return (id >= oscType && id <= oscWave) || (id >= 221 && id <= 225) || id == 110;
}
static String studioModel(int id, int code) {
    static constexpr const char *paired[][6] = {{"Auto pan", "Tremolo", "Ring mod", "Auto wah", "Wah", "Pump"},
                                                {"Phaser", "Flanger", "Chorus", "Vibe", "Ensemble", "Spin"},
                                                {"Spring", "Booth", "Room", "Stage", "Hall", "Cathedral"},
                                                {"Clean", "Ensemble", "Vibe", "Chorus", "Flam", "Space"}};
    if (id == 110) {
        static constexpr const char *organs[] = {"B3", "Vox", "Farfisa", "Pipe 1", "Pipe 2", "B3 Bass"};
        return organs[jlimit(0, 5, code)];
    }
    if (id == 223) {
        static constexpr const char *amps[] = {"Equalizer", "Twin",      "Twin Var",  "JC",    "JC Var",
                                               "Small",     "Small Var", "To rotary", "LP 24", "HP 24"};
        return amps[jlimit(0, 9, code)];
    }
    int group = id == 221 ? 0 : id == 222 ? 1 : id == 224 ? 2 : 3;
    String name = paired[group][jlimit(0, 5, code / 2)];
    if ((code & 1) && !(id == 225 && code == 1))
        name += id == 224 && code >= 6 ? " Chorale" : id == 221 && code >= 8 ? " Ped" : " Var";
    return name;
}
void studioClosePicker() {
    stPicker = 0;
    stHot = {};
    setWantsKeyboardFocus(morphLocked() || stPage != stEffects);
    repaint();
}
bool studioPickerValid() const {
    return stPicker && stPickerGeneration == generation && stPickerFocus == Piano::encodeFocus(uiFocus()) &&
           (stPicker < oscType || (synP(0) && !synP(80)));
}
void studioPick(int id, int step, bool absolute = false) {
    if (id >= oscType && id <= oscWave) {
        int type = synV(2, 2), cat = synV(7, 3);
        int index = id - oscType;
        int n = index == 0 ? 4 : index == 1 ? (type ? 5 : 8) : synCategory(type, cat).count;
        int v = index == 0 ? type : index == 1 ? cat : synV(11, 6);
        const ScopedValueSetter<int> page(synPage, 190);
        synEncoder(index, (absolute ? step : (v + step + n) % n) - v);
        return;
    }
    auto *d = Piano::destination(id);
    if (!d || !d->field())
        return;
    auto field = Piano::MidiMap::resolve(*d->field(), edit, uiFocus());
    if (field.limit <= 0)
        return;
    int count = field.limit + 1;
    if (id == 128) {
        auto meta = pianoMeta(pnoLayer);
        count = meta.kind == 4 ? 8 : meta.type == 2 && meta.v6 ? 6 : 4;
    }
    int index = absolute ? step : (editRead(field.offset, field.width) + count + step) % count;
    if (id == 277 && !absolute)
        index = synDelayStep(step, true);
    if (id == 225 && index == 1)
        index = step > 0 ? 2 : 0;
    setPanelValue(id, (index * 127 + field.limit / 2) / field.limit);
}
StudioHit studioPickerLayout(Graphics *g, Point<float> at) {
    const int id = stPicker;
    if (!studioPickerValid())
        return {};
    const bool osc = id >= oscType && id <= oscWave;
    const int type = synV(2, 2), cat = synV(7, 3);
    int n = 0, current = 0;
    String title;
    if (osc) {
        n = id == oscType ? 4 : id == oscCat ? (type ? 5 : 8) : synCategory(type, cat).count;
        current = id == oscType ? type : id == oscCat ? cat : synV(11, 6);
        title = id == oscType  ? "OSCILLATOR"
                : id == oscCat ? "CATEGORY"
                               : "WAVEFORM   /   " + String(synCategory(type, cat).name);
    } else {
        auto *d = Piano::destination(id);
        auto f = Piano::MidiMap::resolve(*d->field(), edit, uiFocus());
        current = editRead(f.offset, f.width);
        n = f.limit + 1 - (id == 225);
        title = String(d->name).toUpperCase();
    }
    const int cols = n > 30 ? 5 : n > 14 ? 3 : n > 6 ? 2 : 1, rows = (n + cols - 1) / cols;
    const float width = cols > 3 ? 155.f : 194.f, w = width * cols + 24, h = rows * 31.f + 58;
    const float x = jlimit(12.f, 1188.f - w,
                           (osc         ? 230.f
                            : id == 110 ? 480.f
                                        : 439.f)),
                y = osc || id == 110 ? 74.f : 435.f - h;
    const uint32 colour = osc ? stMint : id == 110 ? stGold : stLilac;
    if (g) {
        stFill(*g, {0, 0, 1200, 620}, 0x74080a11);
        stFill(*g, {x - 1, y - 1, w + 2, h + 2}, 0xff575a68, 7);
        stFill(*g, {x, y, w, h}, stCard, 6);
        stTextAt(*g, {x + 17, y + 4, w - 54, 36}, title, 16, colour, Justification::centredLeft, true);
        stTextAt(*g, {x + w - 45, y + 4, 39, 36}, "Esc", 14, stSub);
    }
    StudioHit result;
    for (int i = 0; i < n; ++i) {
        int code = i + (id == 225 && i > 0);
        SBox b(x + 12 + width * (i / rows), y + 44 + 31 * (i % rows), width - 3, 29);
        if (b.contains(at))
            result = {SK::option, code, b};
        if (!g)
            continue;
        String s = id == oscType   ? String(synTypeNames[code])
                   : id == oscCat  ? String(synCategory(type, code).name)
                   : id == oscWave ? synWave(code)
                                   : studioModel(id, code);
        bool active = code == current, hot = stHot.kind == SK::option && stHot.id == code;
        stFill(*g, b, hot ? 0xff40434f : active ? Colour(colour).withAlpha(.17f).getARGB() : 0xff1b1d24, 3);
        stTextAt(*g, b.reduced(10, 0), s, 16, active ? colour : stText, Justification::centredLeft, active);
    }
    return result;
}
