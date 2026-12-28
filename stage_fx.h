// Layer Effects, Stage 4 manual pp. 48-53. Included inside Face.
// Number the buses in program order. Organ A and B share bus 0, which
// also holds the canonical Delay/Comp/Reverb settings while Global is on.
static constexpr int fxBytes[] = {130, 222, 277, 660, 715, 770};
static constexpr int fxKnobs[] = {2, 33, 69, 100, 188, 157, 150, 143, 136, 234, 328, 293, 224, 364};
static constexpr int fxSwitches[] = {0, 68, 135, 232, 223, 363};
static constexpr const char *fxNames[] = {"Mod 1", "Mod 2", "Amp / EQ", "Delay", "Comp", "Reverb"};
bool fxPianoGroup = false, fxSynthGroup = false;
double fxLastTap = 0.;
int fxTapBus = -1;

int fxBus() const {
    static constexpr int buses[] = {1, 2, 3, 0, 0, 4, 5};
    return buses[jlimit(0, 6, focused)];
}
static int fxGlobalBit(int bit) {
    return bit < 223 || bit > 400 ? -1 : bit < 232 ? 79 : bit < 363 ? 80 : 81;
}
bool fxGlobal(int bit) const {
    int flag = fxGlobalBit(bit);
    return flag >= 0 && editRead(flag, 1);
}
bool fxLinked(int bus) const {
    return Piano::MidiMap::linkedFx(fxBus(), bus, uiFocus());
}
String fxTarget(int bit) const {
    static constexpr const char *names[] = {"Organ A+B", "Piano A", "Piano B",
                                            "Synth A",   "Synth B", "Synth C"};
    if (fxGlobal(bit))
        return "Global";
    if (fxBus() >= 3 && fxSynthGroup)
        return "Synth Group";
    if ((fxBus() == 1 || fxBus() == 2) && fxPianoGroup)
        return "Piano Group";
    return names[fxBus()];
}
int fxRead(int bit, int width = 1) const {
    return editRead(8 * fxBytes[fxGlobal(bit) ? 0 : fxBus()] + bit, width);
}
void fxWrite(int bit, int width, int value) {
    bool all = fxGlobal(bit);
    for (int bus = 0; bus < 6; ++bus)
        if (all || fxLinked(bus))
            editWrite(8 * fxBytes[bus] + bit, width, value);
}
// Copy the named fields and their Morph targets. Leave reserved bits intact.
void fxCopy() {
    struct Range {
        int begin, end;
    };
    constexpr Range ranges[] = {{0, 219}, {223, 232}, {232, 272}, {293, 363}, {363, 401}, {405, 409}};
    for (auto range : ranges) {
        if (fxGlobal(range.begin))
            continue;
        for (int bit = range.begin; bit < range.end; bit += 16) {
            int width = jmin(16, range.end - bit);
            int value = fxRead(bit, width);
            for (int bus = 0; bus < 6; ++bus)
                if (fxLinked(bus))
                    editWrite(8 * fxBytes[bus] + bit, width, value);
        }
    }
}
String fxSummary() const {
    if (!editRead(347, 1))
        return "FX bypass";
    static constexpr const char *shortNames[] = {"M1", "M2", "EQ", "Dly", "Cmp", "Rev"};
    StringArray active;
    for (int i = 0; i < 6; ++i)
        if (fxRead(fxSwitches[i]))
            active.add(shortNames[i]);
    return active.isEmpty() ? String("Dry") : active.joinIntoString(" ");
}

// Same 14-bit tempo encoding and interpolation as artist_delay::seconds.
static constexpr float fxTimes[] = {1415.5f, 1250,   1071.3f, 909,    750,    681.9f, 625,    576.9f, 540.5f,
                                    521.7f,  504.2f, 487.8f,  472.4f, 458,    444.4f, 431.6f, 410.9f, 389.6f,
                                    365.9f,  333.3f, 306.1f,  267.8f, 227.3f, 178.6f, 150,    129.3f, 108.7f,
                                    83.4f,   57.7f,  44.1f,   34.1f,  25.9f,  20};
static float fxMillis(int value) {
    int i = jmin(31, value / 512);
    float frac = (jmin(value, 127 * 128) - i * 512) / (i == 31 ? 384.f : 512.f);
    return fxTimes[i] + frac * (fxTimes[i + 1] - fxTimes[i]);
}
void fxTap() {
    double now = Time::getMillisecondCounterHiRes();
    float ms = float(now - fxLastTap);
    int bus = fxGlobal(232) ? 0 : fxBus();
    bool valid = fxTapBus == bus && ms >= 20 && ms <= fxTimes[0];
    fxTapBus = bus;
    fxLastTap = now;
    if (!valid) {
        flash("Delay Tempo", "Tap again", fxTarget(232));
        return;
    }
    int i = 0;
    while (i < 31 && ms < fxTimes[i + 1])
        ++i;
    float frac = (fxTimes[i] - ms) / (fxTimes[i] - fxTimes[i + 1]);
    fxWrite(233, 1, 0);
    fxWrite(234, 14, i * 512 + roundToInt(frac * (i == 31 ? 384 : 512)));
    flash("Delay Tempo", String(roundToInt(ms)) + " ms", fxTarget(232));
}
static int fxEq(int n) {
    return jlimit(-60, 60, n < 64 ? n : n - 128);
}
bool fxCanSync() const {
    int mode = fxRead(64, 4);
    return mode <= 3 || mode == 8 || mode == 10 || mode == 11;
}
String fxDisplay(int id, int n, String &title, int delayValue) const {
    String value;
    bool eq = id >= 210 && id <= 212;
    int amp = fxRead(405, 4);
    bool filter = amp == 8 || amp == 9;
    float v = n / 127.f;
    if (id == 211 && filter) {
        title = "Resonance";
        value = String((n + 60) / 12.f, 1);
    } else if (eq) {
        value = String(n * .25f, 2) + " dB";
    } else if (id == 209) {
        float hz = v <= .5f ? 200.f * std::pow(5.f, v * 2) : 1000.f * std::pow(6.85f, v * 2 - 1);
        if (filter) {
            title = "Cutoff";
            hz = (amp == 8 ? 1045.f : 900.f) * std::exp2((n - 64) / 12.f);
        }
        value = String(roundToInt(hz)) + " Hz";
    } else if (id == 213) {
        static constexpr const char *divs[] = {"1/2",  "1/4D",  "1/2T", "1/4S",  "1/4",  "1/8D",
                                               "1/4T", "1/8S",  "1/8",  "1/16D", "1/8T", "1/16S",
                                               "1/16", "1/16T", "1/32", "1/32T", "1/64"};
        value = fxRead(233) ? String(divs[n * 17 / 128]) : String(fxMillis(delayValue), 1) + " ms";
    } else if (id == 204 && fxCanSync() && fxRead(1)) {
        static constexpr const char *divs[] = {"4/1", "4/1T", "2/1", "2/1T", "1/1",  "1/1T",  "1/2", "1/2T",
                                               "1/4", "1/4T", "1/8", "1/8T", "1/16", "1/16T", "1/32"};
        value = divs[n * 15 / 128];
    } else {
        if (id == 204 && fxRead(64, 4) / 2 == 3)
            title = "A-Wah Sens";
        value = String(v * 10, 1);
    }
    return value;
}
void fxKnob(int id, int delta) {
    int bit = fxKnobs[id - 204];
    if (shifted && (id == 204 || id == 213 || id == 216)) {
        if (id == 204 && !fxCanSync()) {
            flash("Mod 1", "Free only", fxTarget(bit));
            return;
        }
        int flag = id == 204 ? 1 : id == 213 ? 233 : 231;
        if (delta)
            fxWrite(flag, 1, delta > 0);
        flash(id == 204   ? "Mod 1 Clock"
              : id == 213 ? "Delay Clock"
                          : "Comp Fast",
              fxRead(flag) ? "On" : "Off", fxTarget(bit));
        return;
    }
    static constexpr const char *titles[] = {"Mod 1 Rate",  "Mod 1 Amount", "Mod 2 Rate",     "Mod 2 Amount",
                                             "Drive",       "Mid Freq",     "Bass",           "Mid",
                                             "Treble",      "Delay Tempo",  "Delay Feedback", "Delay Mix",
                                             "Comp Amount", "Reverb Mix"};
    String title = titles[id - 204], value;
    int raw = fxRead(bit, 7);
    bool eq = id >= 210 && id <= 212;
    int n = eq ? jlimit(-60, 60, fxEq(raw) + delta) : jlimit(0, 127, raw + delta);
    if (delta)
        fxWrite(bit, 7, n & 127);
    value = fxDisplay(id, n, title, fxRead(234, 14));
    flash(title, value, fxTarget(bit));
}
void fxSelect(int id) {
    // The two Mod selectors and Reverb pair each type with its variation.
    // Delay Effects includes Off. Amp variations only exist for cabinets.
    static constexpr const char *names[][6] = {{"A-Pan", "Tremolo", "Ring Mod", "A-Wah", "Wah", "Pump"},
                                               {"Phaser", "Flanger", "Chorus", "Vibe", "Ensemble", "Spin"},
                                               {"Spring", "Booth", "Room", "Stage", "Hall", "Cathedral"},
                                               {"Off", "Ensemble", "Vibe", "Chorus", "Flam", "Space"}};
    if (id == 223) {
        static constexpr const char *amps[] = {"EQ",    "Twin",      "Twin Var",  "JC",    "JC Var",
                                               "Small", "Small Var", "To Rotary", "LP 24", "HP 24"};
        constexpr int next[] = {1, 3, 3, 5, 5, 7, 7, 8, 9, 0};
        int n = jmin(9, fxRead(405, 4));
        if (!shifted)
            n = next[n];
        else if (n >= 1 && n <= 6)
            n += (n & 1) ? 1 : -1;
        fxWrite(405, 4, n);
        flash("Amp / EQ", amps[n], fxTarget(405));
        return;
    }
    int i = id == 221 ? 0 : id == 222 ? 1 : id == 224 ? 2 : 3;
    constexpr int bits[] = {64, 131, 397, 359};
    int bit = bits[i], n = fxRead(bit, 4) % 12;
    if (!shifted)
        n = (n + 2) % 12;
    else if (id != 225 || n >= 2)
        n ^= 1;
    fxWrite(bit, 4, n);
    String text = names[i][n / 2];
    if ((n & 1) && (id != 225 || n >= 2))
        text += id == 224 && n >= 6 ? " Chorale" : id == 221 && n >= 8 ? " Ped" : " Var";
    flash(id == 225 ? "Delay Effects" : id == 224 ? "Reverb" : fxNames[i], text, fxTarget(bit));
}
void fxAction(int id, int delta) {
    if (id >= 204 && id <= 217) {
        fxKnob(id, delta);
        return;
    }
    if (delta || id == 203)
        return;
    if (id == 199) {
        editWrite(347, 1, !editRead(347, 1));
        flash("Layer Effects", editRead(347, 1) ? "On" : "Bypass");
    } else if (id == 200 && shifted) {
        remember();
        // All FX Off also silences layers temporarily hidden by Global.
        for (auto &fx : edit.localFx)
            for (auto &layer : fx.values)
                layer[0] &= 0x7f;
        for (int base : fxBytes)
            for (int bit : fxSwitches)
                editWrite(8 * base + bit, 1, 0);
        flash("All FX Off", "All layers");
    } else if (id >= 200 && id <= 202) {
        int bus = fxBus();
        if (id == 200)
            focused = focused == 4 ? 4 : 3;
        else if (id == 201)
            focused = shifted ? pnoLayer : bus == 1 ? 1 : 0;
        else if (id == 202)
            focused = shifted ? synUI() : bus == 3 ? 5 : bus == 4 ? 6 : 2;
        // The two organ layers already share one bus. Shift+Organ must
        // never change the Synth group (manual p. 48).
        if (shifted && id != 200) {
            remember();
            auto &group = id == 201 ? fxPianoGroup : fxSynthGroup;
            group = !group;
            if (group)
                fxCopy();
        }
        flash("FX Focus", fxTarget(0), fxSummary());
    } else if ((id >= 218 && id <= 220) || (id >= 228 && id <= 230)) {
        int i = id <= 220 ? id - 218 : id - 225;
        int bit = fxSwitches[i];
        if (shifted && i >= 3) {
            int flag = fxGlobalBit(bit);
            remember();
            Piano::MidiMap::linkFx(edit, flag, uiFocus());
            editWrite(flag, 1, !editRead(flag, 1));
            flash(fxNames[i], fxGlobal(bit) ? "Global" : "Layer", fxTarget(bit));
        } else {
            fxWrite(bit, 1, !fxRead(bit));
            flash(fxNames[i], fxRead(bit) ? "On" : "Off", fxTarget(bit));
        }
    } else if (id >= 221 && id <= 225) {
        fxSelect(id);
    } else if ((id == 226 || id == 227) && shifted) {
        int bit = id == 226 ? 325 : 324;
        fxWrite(bit, 1, !fxRead(bit));
        flash(id == 226 ? "Ping Pong" : "Analog", fxRead(bit) ? "On" : "Off", fxTarget(bit));
    } else if (id == 227) {
        fxTap();
    } else if (id == 226 || id == 231) {
        constexpr const char *filters[] = {"Off", "Low Pass", "High Pass", "Band Pass"};
        constexpr const char *colours[] = {"Normal", "Dark", "Bright"};
        int bit = id == 226 ? 326 : 395;
        int n = (fxRead(bit, 2) + 1) % (id == 226 ? 4 : 3);
        fxWrite(bit, 2, n);
        flash(id == 226 ? "Delay Filter" : "Reverb Tone", id == 226 ? filters[n] : colours[n], fxTarget(bit));
    }
}

void paintFx(Graphics &g) {
    constexpr int amber = 0xffffbc5d;
    const int bus = fxBus();
    led(g, bus == 0 ? 1494.f : bus <= 2 ? 2452.f : 3581.f, 304, amber);
    constexpr int focusX[] = {4564, 4548, 4580, 4532, 4564, 4596};
    for (int i = 0; i < 6; ++i)
        if (fxLinked(i))
            led(g, float(focusX[i]), i == 0 ? 390.f : i <= 2 ? 529.f : 667.f, amber);
    if (editRead(347, 1))
        led(g, 4825, 301, red);
    constexpr int onX[] = {5043, 5043, 5043, 5333, 5082, 5333};
    constexpr int onY[] = {381, 535, 782, 607, 857, 857};
    for (int i = 0; i < 6; ++i)
        if (fxRead(fxSwitches[i]))
            led(g, float(onX[i]), float(onY[i]), red);
    for (int id = 204; id <= 217; ++id) {
        int bit = fxKnobs[id - 204];
        // The three eight-bit Morph offsets are centered at 127.
        if ((id >= 210 && id <= 212) || id == 216)
            continue;
        int start = bit + (id == 213 ? 14 : 7);
        if (fxRead(start, 8) != 127 || fxRead(start + 8, 8) != 127 || fxRead(start + 16, 8) != 127)
            led(g, centres[id][0] - 38, centres[id][1] + 49, green);
    }
    // Mask the example triangles printed in the baked skin, then light the
    // current selection in panel order (up the left, down the right).
    auto selector = [&](float x, float y, int choice) {
        g.setColour(Colour(0xff443f3d));
        g.fillRect(x - 15, y - 33, 30.f, 66.f);
        for (int i = 0; i < 6; ++i) {
            float sign = i < 3 ? -1.f : 1.f;
            float cy = y + (i < 3 ? 1 - i : i - 4) * 23.f;
            Path triangle;
            triangle.addTriangle(x + 3 * sign, cy - 7, x + 14 * sign, cy, x + 3 * sign, cy + 7);
            g.setColour(Colour(i == choice ? 0xffff7355 : 0xff332f2e));
            g.fillPath(triangle);
        }
    };
    int m1 = fxRead(64, 4), m2 = fxRead(131, 4), amp = fxRead(405, 4), room = fxRead(397, 4);
    selector(4929, 382, m1 / 2);
    selector(4929, 534, m2 / 2);
    selector(4948, 688, amp == 0 ? -1 : amp <= 6 ? (amp - 1) / 2 : amp - 4);
    selector(5367, 707, room / 2);
    auto lamp = [&](int x, int y, bool on) {
        if (on)
            led(g, float(x), float(y), red);
    };
    lamp(4877, 450, m1 & 1);
    lamp(4877, 602, m2 & 1);
    lamp(4896, 756, amp > 0 && amp <= 6 && !(amp & 1));
    lamp(5418, 775, room & 1);
    lamp(4656, 472, fxRead(1) && fxCanSync());
    lamp(4636, 666, fxRead(135) && fxRead(188, 7));
    lamp(5111, 486, fxRead(233));
    lamp(5353, 642, fxGlobal(232));
    lamp(5103, 891, fxGlobal(223));
    lamp(5353, 891, fxGlobal(363));
    int delay = fxRead(359, 4) / 2, filter = fxRead(326, 2);
    lamp(5253, 379, delay == 3 || delay == 4);
    lamp(5253, 403, delay == 2 || delay >= 4);
    lamp(5253, 426, delay == 1 || delay == 5);
    lamp(5218, 500, delay && (fxRead(359, 4) & 1));
    lamp(5370, 469, filter & 2);
    lamp(5370, 492, filter & 1);
    lamp(5422, 536, fxRead(325));
    lamp(5103, 611, fxRead(324));
    lamp(5103, 536,
         fxTapBus == (fxGlobal(232) ? 0 : bus) && Time::getMillisecondCounterHiRes() - fxLastTap < 120);
    lamp(5100, 804, fxRead(231));
    lamp(5222, 683, fxRead(395, 2) == 2);
    lamp(5222, 708, fxRead(395, 2) == 1);
}
