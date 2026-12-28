// Stage 4 manual pp. 11, 19-21, 39, 43. These graphs indicate settings,
// including Morph movement, and therefore remain visible between notes.
bool meterBright = true;
bool meterBlinkChanged(double now) {
    const int mask = p.layers[p.scene.load()].load();
    auto layered = [mask](int group) {
        const int active = mask & group;
        return (active & (active - 1)) != 0;
    };
    bool blink = bankMode == BankMode::store || p.solo >= 0 || layered(sectionMask(0)) ||
                 layered(sectionMask(2)) || layered(sectionMask(3));
    const bool next = !blink || (int64(now / 360.) & 1) == 0;
    const bool changed = next != meterBright;
    meterBright = next;
    return changed;
}

// Base positions are kept separate from the three controller offsets. During
// assignment preview just the selected source at its maximum travel.
int meterValue(int base, int bit, int width, int limit) const {
    int scaled = base * 127;
    for (int src = 0; src < 3; ++src) {
        int amount = assignMorph < 0 ? p.morph[src].load() : (assignMorph == src ? 127 : 0);
        scaled += amount * (editRead(bit + width * src, width) - limit);
    }
    return jlimit(0, limit, (scaled + 63) / 127);
}
int meterLevelBase(int i, int percent) const {
    // Match Piano::capture: the original 7-bit level can be more precise
    // than the percent shown on screen.
    int raw = editRead(levelsAt[i], 7);
    return (100 * raw + 63) / 127 == percent ? raw : (127 * percent + 50) / 100;
}
int faderLights(int i, int percent) const {
    // Bit zero is the bottom green segment. In Solo mode the other active
    // layers retain one segment, while the monitored layer blinks as a whole.
    int solo = p.solo.load();
    if (solo >= 0)
        return solo != i ? 1 : meterBright ? 0xfff : 0;
    int base = meterLevelBase(i, percent);
    int value = meterValue(base, levelsAt[i] + 7, 8, 127);
    return (1 << ((12 * value + 63) / 127)) - 1;
}
int drawbarLights(int bar, int base) const {
    // The adjacent silk reads 1 to 8 from the top down. Pulling a stop
    // towards the player increases the value. In Live all eight LEDs are off.
    return drawbarPattern(meterValue(base, organBits(orgLayer) + 36 + 19 * bar, 5, 8));
}

// Draw into the individual lens recesses on the baked plate. Keep the
// original edge shading and a small halo around each lit segment.
void meterLens(Graphics &g, float x, float y, bool stop, bool dim = false) const {
    const float w = stop ? 19.2f : 13.8f, h = stop ? 14.6f : 9.4f;
    Rectangle<float> lens(x - .5f * w, y - .5f * h, w, h);
    Colour colour(stop ? 0xffff5d49 : 0xffb7f04c);
    if (p.dimLeds)
        colour = colour.withMultipliedBrightness(.57f);
    g.setColour(colour.withAlpha(dim ? .07f : .18f));
    g.fillRoundedRectangle(lens.expanded(3.f), 3.f);
    g.setColour(colour.withAlpha(dim ? .36f : .9f));
    g.fillRoundedRectangle(lens, 1.6f);
    g.setColour(Colours::white.withAlpha((dim ? .05f : .19f) * (p.dimLeds ? .5f : 1.f)));
    g.fillRoundedRectangle(lens.reduced(w * .2f, h * .12f).translated(w * .1f, 0.f), 2.f);
}
template <class Part> void paintMeters(Graphics &g, const Part (&parts)[16], int mask) const {
    if (mask & (1 << (3 + orgLayer))) {
        for (int i = 0; i < 9; ++i) {
            int graph = drawbarLights(i, parts[i].v);
            for (int j = 0; j < 8; ++j)
                if (graph & (1 << j))
                    meterLens(g, centres[88 + i][0] + 40.1f, 586.1f + 23.77f * j, true);
        }
    }
    for (int i = 0; i < 7; ++i) {
        float x = centres[faders[i]][0];
        if (edit.auxEnabled && (edit.auxMask & (1 << i)))
            led(g, x + 60.5f, 571.f, red);
        if (!(mask & (1 << i)))
            continue;
        int group = mask & sectionMask(i);
        bool focusBlink = selected(i) == i && (group & (group - 1));
        led(g, x - 5.6f, 594.5f, focusBlink && !meterBright ? 0xff637138 : green);
        int graph = faderLights(i, parts[9 + i].v);
        int start = graph;
        if (assignMorph >= 0 && p.solo < 0) {
            int raw = meterLevelBase(i, parts[9 + i].v);
            start = (1 << ((12 * raw + 63) / 127)) - 1;
        }
        for (int j = 0; j < 12; ++j) {
            int bit = 1 << j;
            if ((start | graph) & bit) {
                // Both ends of the assignment stay legible even for reverse travel.
                bool dim = ((start ^ graph) & bit) && (start >> j) != 1 && (graph >> j) != 1;
                meterLens(g, x + 47.55f, 526.4f - 16.69f * j, false, dim);
            }
        }
    }
}
